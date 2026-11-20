//! Digital scale: HX711 load-cell ADC on a LILYGO T-QT Pro (ESP32-S3, 128x128).
//!
//! Button A (BOOT, GPIO0):  short = tare            long = set level zero
//!                          (during calibration: cancel)
//! Button B (GPIO47):       short = toggle g / oz   long = calibrate
//! A + B held 1 s:          set the target weight to the current load / clear it
//!
//! The scale tares itself at power-on. The calibration factor (counts per gram)
//! and the level zero are kept in flash.
//!
//! An optional MPU-6500/9250 on I2C drives a bubble level at the top of the
//! screen. Long-press A with the platform level to store that as zero.
//!
//! A KY-008 laser on GPIO38 follows the level (solid under 0.5 deg, slow
//! blink under 2 deg, off beyond) and flashes fast on overload or once the
//! load reaches the target weight.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

mod buttons;
mod config;
mod filter;
mod scale;
mod settings;
mod strbuf;
mod ui;

use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_backtrace as _;
use esp_hal::{
    Blocking,
    clock::CpuClock,
    delay::Delay,
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    i2c::master::{Config as I2cConfig, I2c},
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_storage::FlashStorage;
use log::{info, warn};
use northbloom_gfx::Canvas;
use northbloom_mpu6500::Mpu6500;
use northbloom_tqt_pro::{self as tqt_pro, Display, DisplayResources, Framebuffer, LCD_H, LCD_W};
use static_cell::StaticCell;

use crate::{
    buttons::{Button, Ev},
    config::*,
    filter::Filter,
    scale::{Mode, Scale},
    settings::Store,
};

esp_bootloader_esp_idf::esp_app_desc!();

type Hx711 = northbloom_hx711::Hx711<Input<'static>, Output<'static>, Delay>;
pub(crate) type Imu = Mpu6500<I2c<'static, Blocking>>;

pub(crate) fn now_ms() -> u64 {
    Instant::now().as_millis()
}

static SAMPLES: Channel<CriticalSectionRawMutex, Option<i32>, 8> = Channel::new();

/// Reads the HX711 forever; `None` means it didn't answer within 500 ms.
#[embassy_executor::task]
async fn hx_task(mut hx: Hx711) {
    loop {
        let s = with_timeout(Duration::from_millis(500), hx.read()).await;
        SAMPLES.send(s.ok().and_then(Result::ok)).await;
    }
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);

    // Settings
    let mut store = Store::new(FlashStorage::new(p.FLASH));
    if store.is_none() {
        warn!("no nvs partition: settings won't be kept");
    }
    let cfg = store.as_mut().and_then(|s| s.load()).unwrap_or_default();

    // Display
    static FB: StaticCell<Framebuffer> = StaticCell::new();
    let fb = FB.init([0; LCD_W * LCD_H]);
    let mut lcd = Display::new(
        DisplayResources {
            spi: p.SPI2,
            dma: p.DMA_CH0,
            sck: p.GPIO3,
            mosi: p.GPIO2,
            cs: p.GPIO5,
            dc: p.GPIO6,
            rst: p.GPIO1,
            backlight: p.GPIO10,
        },
        fb,
    );
    let mut canvas = Canvas::new(fb, LCD_W, LCD_H);

    // Inputs
    let (a, b) = tqt_pro::buttons(p.GPIO0, p.GPIO47);
    let (mut btn_a, mut btn_b) = (Button::new(a), Button::new(b));
    let hx = Hx711::new(
        // The pull-up reads "busy" instead of noise if the wire is off.
        Input::new(p.GPIO16, InputConfig::default().with_pull(Pull::Up)),
        Output::new(p.GPIO17, Level::Low, OutputConfig::default()),
        Delay::new(),
        HX_GAIN,
    )
    .unwrap(); // pin errors are Infallible
    info!(
        "HX711 DOUT=GPIO{HX_DOUT} SCK=GPIO{HX_SCK} gain {HX_GAIN:?}; factor {:.2} counts/g{}",
        cfg.factor,
        if cfg.factor != 0.0 { "" } else { " (not calibrated)" }
    );

    let imu = I2c::new(p.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(400)))
        .ok()
        .map(|i| i.with_sda(p.GPIO18).with_scl(p.GPIO48))
        .and_then(|i| Imu::new(i, &mut Delay::new()).ok());
    match &imu {
        Some(i) => info!("IMU: {} (WHO_AM_I 0x{:02x}) on SDA=GPIO{IMU_SDA} SCL=GPIO{IMU_SCL}", i.name(), i.whoami()),
        None => warn!("IMU not found on SDA=GPIO{IMU_SDA} SCL=GPIO{IMU_SCL}"),
    }

    let mut laser = Output::new(p.GPIO38, Level::Low, OutputConfig::default()); // KY-008 S pin, active high

    spawner.spawn(hx_task(hx).unwrap());

    let mut s = Scale {
        store,
        cfg,
        imu,
        grav: [0.0; 3],
        grav_valid: false,
        mode: Mode::Tare,
        no_device: false,
        clipped: false,
        show_oz: false,
        offset: 0.0,
        filt: Filter::new(),
        count: 0,
        boot_skip: 10,
        avg_n: 0,
        avg_sum: 0,
        cal_empty: 0,
        msg_text: "",
        msg_color: 0,
        msg_until: 0,
        target_g: None,
    };

    let mut next_draw = 0;
    let mut chord: Option<(u64, bool)> = None; // both buttons down: (since, fired)
    loop {
        while let Ok(sample) = SAMPLES.try_receive() {
            s.on_sample(sample);
        }
        s.imu_poll();
        let (mut a, mut b) = (btn_a.poll(), btn_b.poll());
        let now = now_ms();

        // A + B together: the single-button events are suppressed until both are up.
        if btn_a.down && btn_b.down && chord.is_none() {
            chord = Some((now, false));
            btn_a.long_fired = true; // no short/long events from this press
            btn_b.long_fired = true;
        }
        if let Some((since, fired)) = chord {
            a = Ev::None;
            b = Ev::None;
            if !fired && btn_a.down && btn_b.down && now - since >= CHORD_MS {
                chord = Some((since, true));
                s.toggle_target();
            }
            if !btn_a.down && !btn_b.down {
                chord = None;
            }
        }
        if a != Ev::None || b != Ev::None {
            s.on_button(a, b);
        }

        if s.mode == Mode::Message && now >= s.msg_until {
            s.mode = Mode::Weigh;
        }
        laser.set_level(if s.laser_on(now) { Level::High } else { Level::Low });
        if now >= next_draw {
            s.render(&mut canvas);
            lcd.flush(canvas.pixels());
            next_draw = now + REDRAW_MS;
        }
        Timer::after_millis(POLL_MS).await;
    }
}
