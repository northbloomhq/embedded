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
//!
//! The weighing, the level and the screens live in `libs/`; this file wires
//! them to the pins, the flash and the clock.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

mod config;
mod settings;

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
use northbloom_level::Level as Bubble;
use northbloom_mpu6500::Mpu6500;
use northbloom_screens::scale::{self as screen, Request, View};
use northbloom_tqt_pro::{self as tqt_pro, Display, DisplayResources, Framebuffer, LCD_H, LCD_W};
use northbloom_ui::{Button, Chord, Ev};
use northbloom_weigh::Msg;
use static_cell::StaticCell;

use crate::{
    config::*,
    settings::{Settings, Store},
};

esp_bootloader_esp_idf::esp_app_desc!();

type Hx711 = northbloom_hx711::Hx711<Input<'static>, Output<'static>, Delay>;
type Imu = Mpu6500<I2c<'static, Blocking>>;
type Scale = northbloom_weigh::Scale<FILTER_LEN>;

fn now_ms() -> u64 {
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

fn save(store: &mut Option<Store>, cfg: &Settings) -> bool {
    store.as_mut().is_some_and(|s| s.save(cfg))
}

/// One HX711 sample into the scale, with the log lines and the flash save
/// when a calibration finishes.
fn on_sample(s: &mut Scale, bubble: &Bubble, store: &mut Option<Store>, cfg: &mut Settings, raw: Option<i32>) {
    let now = now_ms();
    let was_missing = s.no_device();
    let factor = s.on_sample(raw, now);
    match (was_missing, s.no_device()) {
        (false, true) => warn!("no data from HX711 (DOUT={HX_DOUT} SCK={HX_SCK})"),
        (true, false) => info!("HX711 answering"),
        _ => {}
    }
    if let Some(raw) = raw
        && s.samples().is_multiple_of(10)
    {
        let net = s.net_counts();
        info!(
            "raw {}  net {:.0}  {} {:.2} g  tilt {:.2} deg",
            raw,
            net,
            if s.is_calibrated() { "" } else { "(uncalibrated)" },
            s.net_g().unwrap_or(0.0),
            bubble.tilt().unwrap_or(-1.0)
        );
    }
    if let Some(f) = factor {
        cfg.factor = f;
        let msg = if save(store, cfg) { Msg::Saved } else { Msg::NotSaved };
        s.show_message(msg, now);
    }
}

/// Takes the current gravity as level and keeps it in flash.
fn level_zero(s: &mut Scale, bubble: &mut Bubble, store: &mut Option<Store>, cfg: &mut Settings) {
    let now = now_ms();
    let Some(l) = bubble.set_zero() else {
        s.show_message(Msg::NoImu, now);
        return;
    };
    cfg.level = l;
    info!("level zero: {:.4} {:.4} {:.4}", l[0], l[1], l[2]);
    let msg = if save(store, cfg) { Msg::LevelSet } else { Msg::NotSaved };
    s.show_message(msg, now);
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);

    // Settings
    let mut store = settings::open(FlashStorage::new(p.FLASH));
    if store.is_none() {
        warn!("no nvs partition: settings won't be kept");
    }
    let mut cfg = store.as_mut().and_then(|s| s.load()).unwrap_or_default();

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
    let (pin_a, pin_b) = tqt_pro::buttons(p.GPIO0, p.GPIO47);
    let (mut btn_a, mut btn_b) = (Button::new(LONG_PRESS_MS), Button::new(LONG_PRESS_MS));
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

    let mut imu = I2c::new(p.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(400)))
        .ok()
        .map(|i| i.with_sda(p.GPIO18).with_scl(p.GPIO48))
        .and_then(|i| Imu::new(i, &mut Delay::new()).ok());
    match &imu {
        Some(i) => info!("IMU: {} (WHO_AM_I 0x{:02x}) on SDA=GPIO{IMU_SDA} SCL=GPIO{IMU_SCL}", i.name(), i.whoami()),
        None => warn!("IMU not found on SDA=GPIO{IMU_SDA} SCL=GPIO{IMU_SCL}"),
    }

    let mut laser = Output::new(p.GPIO38, Level::Low, OutputConfig::default()); // KY-008 S pin, active high

    spawner.spawn(hx_task(hx).unwrap());

    let mut s = Scale::new(WEIGH, cfg.factor);
    let mut bubble = Bubble::new(cfg.level, LEVEL_AXES);
    let view = View { hx_dout: HX_DOUT, hx_sck: HX_SCK, bands: LEVEL };

    let mut next_draw = 0;
    let mut chord = Chord::new(CHORD_MS); // A + B: the single-button events are suppressed until both are up
    loop {
        while let Ok(sample) = SAMPLES.try_receive() {
            on_sample(&mut s, &bubble, &mut store, &mut cfg, sample);
        }
        if let Some(a) = imu.as_mut().and_then(|i| i.read_accel().ok()) {
            bubble.on_accel(a);
        }
        let now = now_ms();
        let (mut a, mut b) = (btn_a.poll(pin_a.is_low(), now), btn_b.poll(pin_b.is_low(), now));
        if chord.poll(&mut btn_a, &mut btn_b, &mut a, &mut b, now) {
            s.toggle_target(now);
        }
        if (a != Ev::None || b != Ev::None) && screen::on_buttons(&mut s, a, b, now) == Some(Request::LevelZero) {
            level_zero(&mut s, &mut bubble, &mut store, &mut cfg);
        }

        s.tick(now);
        laser.set_level(if screen::laser_on(&s, &bubble, &LEVEL, now) { Level::High } else { Level::Low });
        if now >= next_draw {
            screen::render(&mut canvas, &s, &bubble, &view);
            lcd.flush(canvas.pixels());
            next_draw = now + REDRAW_MS;
        }
        Timer::after_millis(POLL_MS).await;
    }
}
