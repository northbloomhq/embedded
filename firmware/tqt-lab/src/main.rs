//! Everything at once on a LILYGO T-QT Pro: the scale, a bubble level, and
//! light, sound and proximity sensors, on three pages.
//!
//! Page button (GPIO36):  short = next page
//! Knob (ADS1115 A2):     one zone per page; turning into another zone shows it
//! Buttons A and B:       go to the page shown (see the README)
//!
//! Sensors are read by their own tasks and published through embassy-sync;
//! the loop here owns all state, polls the buttons, drives the laser and
//! redraws about ten times a second. Any sensor can be missing or plugged in
//! later. This file only wires pins to tasks and to the shell.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

mod config;
mod pages;
mod sensors;
mod settings;
mod shell;

use core::cell::RefCell;

use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::Mutex;
use embassy_time::{Instant, Timer};
use esp_backtrace as _;
use esp_hal::{
    clock::CpuClock,
    delay::Delay,
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    i2c::master::{Config as I2cConfig, I2c, SoftwareTimeout},
    time::{Duration, Rate},
    timer::timg::TimerGroup,
};
use esp_storage::FlashStorage;
use log::{info, warn};
use northbloom_gfx::Canvas;
use northbloom_tqt_pro::{self as tqt_pro, Display, DisplayResources, Framebuffer, LCD_H, LCD_W};
use static_cell::StaticCell;

use crate::{
    config::*,
    sensors::{ACCEL, ADC, Bus, BusDevice, Hx711, SAMPLES},
    shell::{Pins, Shell},
};

esp_bootloader_esp_idf::esp_app_desc!();

pub type Scale = northbloom_weigh::Scale<FILTER_LEN>;

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);

    // Settings: the same record as tqt-scale, so its calibration carries over.
    let mut store = settings::open(FlashStorage::new(p.FLASH));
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

    // Buttons and digital sensors. Pull-ups keep unconnected inputs quiet:
    // the IR module pulls OUT low when something is near, so a missing module
    // reads "clear"; the page button shorts to GND.
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let (pin_a, pin_b) = tqt_pro::buttons(p.GPIO0, p.GPIO47);
    let pin_page = Input::new(p.GPIO36, pull_up);
    let ir = Input::new(p.GPIO39, pull_up);
    spawner.spawn(sensors::sound_task(Input::new(p.GPIO37, pull_up)).unwrap());
    let mut laser = Output::new(p.GPIO38, Level::Low, OutputConfig::default()); // KY-008 S pin, active high

    // Load cell
    let hx = Hx711::new(
        // The pull-up reads "busy" instead of noise if the wire is off.
        Input::new(p.GPIO16, pull_up),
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
    spawner.spawn(sensors::hx_task(hx).unwrap());

    // I2C: IMU and ADS1115 share it. The software timeout bounds a transfer
    // on a bus held low by a half-plugged module; without it a blocking
    // transfer can wait on the hardware for good.
    let i2c_cfg = I2cConfig::default()
        .with_frequency(Rate::from_khz(400))
        .with_software_timeout(SoftwareTimeout::Transaction(Duration::from_millis(10)));
    match I2c::new(p.I2C0, i2c_cfg) {
        Ok(i2c) => {
            static BUS: StaticCell<Bus> = StaticCell::new();
            let bus = BUS.init(Mutex::new(RefCell::new(i2c.with_sda(p.GPIO18).with_scl(p.GPIO48))));
            spawner.spawn(sensors::imu_task(BusDevice::new(bus)).unwrap());
            spawner.spawn(sensors::adc_task(BusDevice::new(bus)).unwrap());
        }
        Err(e) => warn!("I2C setup failed ({e:?}): no IMU, no ADC"),
    }
    info!(
        "I2C SDA=GPIO{I2C_SDA} SCL=GPIO{I2C_SCL}; laser GPIO{LASER}, sound DO GPIO{SOUND_DO}, IR OUT GPIO{IR_OUT}, \
         page button GPIO{PAGE_BTN}"
    );

    let mut shell = Shell::new(store, cfg);
    let mut next_draw = 0;
    loop {
        while let Ok(raw) = SAMPLES.try_receive() {
            shell.on_sample(raw, now_ms());
        }
        if let Some(a) = ACCEL.try_take() {
            shell.on_accel(a);
        }
        if let Some(r) = ADC.try_take() {
            shell.on_adc(r);
        }
        let now = now_ms();
        let pins = Pins {
            a: pin_a.is_low(),
            b: pin_b.is_low(),
            page: pin_page.is_low(),
            near: ir.is_low(),
            sound_lamp: sensors::sound_lamp(),
        };
        shell.on_pins(&pins, now);
        shell.tick(now);
        laser.set_level(if shell.laser_on(now) { Level::High } else { Level::Low });
        if now >= next_draw {
            shell.render(&mut canvas);
            lcd.flush(canvas.pixels());
            next_draw = now + REDRAW_MS;
        }
        shell.log(now);
        Timer::after_millis(POLL_MS).await;
    }
}
