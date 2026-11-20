//! Sensor bench: shows what a handful of hobby sensor modules report, live.
//!
//! - Photoresistor module (KY-018 style) on ADS1115 A0: light, as a voltage
//! - Sound module (KY-037 style): AO on ADS1115 A1 as peak-to-peak level,
//!   DO on GPIO37 as a "heard something" lamp
//! - IR obstacle module (FC-51) OUT on GPIO39: near / clear
//!
//! The ADS1115 sits on I2C (SDA GPIO18, SCL GPIO48). Everything runs from
//! 3.3 V. Modules that are not connected show as such; nothing has to be
//! present for the rest to work.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

use core::{
    fmt::Write,
    sync::atomic::{AtomicU32, Ordering},
};

use embassy_executor::Spawner;
use embassy_time::{Instant, Timer};
use esp_backtrace as _;
use esp_hal::{
    Blocking,
    clock::CpuClock,
    gpio::{Input, InputConfig, Pull},
    i2c::master::{Config as I2cConfig, I2c},
    time::Rate,
    timer::timg::TimerGroup,
};
use log::{info, warn};
use northbloom_ads1115::{Address, Ads1115, Gain, Mux, Rate as AdcRate};
use northbloom_gfx::{Canvas, StrBuf};
use northbloom_tqt_pro::{Display, DisplayResources, Framebuffer, LCD_H, LCD_W, rgb};
use static_cell::StaticCell;

esp_bootloader_esp_idf::esp_app_desc!();

// Wiring, for the log; the pins themselves are claimed in `main`.
const I2C_SDA: u8 = 18;
const I2C_SCL: u8 = 48;
const SOUND_DO: u8 = 37;
const IR_OUT: u8 = 39;
const LIGHT_CH: Mux = Mux::A0;
const SOUND_CH: Mux = Mux::A1;

/// Supply the modules divide down from, for the bars.
const SUPPLY_MV: i32 = 3300;
/// Sound level that fills the bar. These modules have no amplifier on the
/// analog output: a clap nearby is tens of millivolts, not hundreds.
const SOUND_FULL_MV: i32 = 100;
/// Samples of the sound output per screen update (about 1.3 ms each).
const SOUND_SAMPLES: usize = 32;
/// How long the lamp stays lit after the sound module's DO pin changes.
const SOUND_LAMP_MS: u32 = 300;

const C_WHITE: u16 = rgb(255, 255, 255);
const C_DIM: u16 = rgb(110, 110, 110);
const C_DARK: u16 = rgb(60, 60, 60);
const C_ACCENT: u16 = rgb(255, 200, 40);
const C_GOOD: u16 = rgb(64, 220, 96);
const C_BAD: u16 = rgb(255, 64, 64);

const W: i32 = LCD_W as i32;

type Adc = Ads1115<I2c<'static, Blocking>>;

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

/// When the sound module's digital output last changed; 0 = never.
static SOUND_EDGE_MS: AtomicU32 = AtomicU32::new(0);

/// The DO pulses are far shorter than a screen update, so catch them by
/// interrupt. Either edge counts: which level means "loud" varies by module.
#[embassy_executor::task]
async fn sound_task(mut pin: Input<'static>) {
    loop {
        pin.wait_for_any_edge().await;
        SOUND_EDGE_MS.store(now_ms().max(1), Ordering::Relaxed);
        // A badly set threshold makes DO chatter; don't let that hog the CPU.
        Timer::after_millis(5).await;
    }
}

/// One conversion in millivolts, or `None` if the ADC does not answer.
async fn sample_mv(adc: &mut Adc, mux: Mux) -> Option<i32> {
    adc.start(mux).ok()?;
    Timer::after_micros(adc.rate().conversion_us() as u64).await;
    for _ in 0..10 {
        if adc.is_ready().ok()? {
            let raw = adc.result().ok()?;
            return Some(adc.to_microvolts(raw) / 1000);
        }
        Timer::after_micros(200).await;
    }
    None
}

#[derive(Clone, Copy)]
struct Readings {
    /// Voltage on the light channel.
    light_mv: Option<i32>,
    /// Peak-to-peak swing of the sound module's analog output.
    sound_pp_mv: Option<i32>,
    sound_lamp: bool,
    near: bool,
}

fn bar(c: &mut Canvas, y: i32, value: i32, full: i32, color: u16) {
    let w = W - 12;
    c.rect(6, y, w, 4, C_DARK);
    c.rect(6, y, (w * value.clamp(0, full)) / full, 4, color);
}

fn render(c: &mut Canvas, r: &Readings) {
    c.clear(0);
    let mut buf = StrBuf::<16>::new();

    c.text(6, 4, "LIGHT", 1, C_DIM);
    match r.light_mv {
        Some(mv) => {
            let _ = write!(buf, "{}.{:02} V", mv / 1000, mv.rem_euclid(1000) / 10);
            c.text(6, 15, buf.as_str(), 2, C_WHITE);
            bar(c, 33, mv, SUPPLY_MV, C_ACCENT);
        }
        None => c.text(6, 15, "NO ADC", 2, C_BAD),
    }

    c.text(6, 46, "SOUND", 1, C_DIM);
    c.rect(W - 12, 46, 6, 6, if r.sound_lamp { C_GOOD } else { C_DARK });
    match r.sound_pp_mv {
        Some(mv) => {
            let mut buf = StrBuf::<16>::new();
            let _ = write!(buf, "{mv} MV");
            c.text(6, 57, buf.as_str(), 2, C_WHITE);
            bar(c, 75, mv, SOUND_FULL_MV, C_GOOD);
        }
        None => c.text(6, 57, "NO ADC", 2, C_BAD),
    }

    c.text(6, 88, "PROXIMITY", 1, C_DIM);
    let (text, color) = if r.near { ("NEAR", C_ACCENT) } else { ("CLEAR", C_DIM) };
    c.text(6, 99, text, 2, color);
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    esp_println::logger::init_logger_from_env();
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);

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

    // Pull-ups keep unconnected inputs quiet: the IR module pulls OUT low
    // when something is near, so a missing module reads "clear".
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let ir = Input::new(p.GPIO39, pull_up);
    spawner.spawn(sound_task(Input::new(p.GPIO37, pull_up)).unwrap());

    // 4.096 V full scale covers the 3.3 V supply; 860 SPS is the fastest the
    // chip goes, which is what the sound level wants.
    let mut adc = I2c::new(p.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(400)))
        .ok()
        .map(|i| i.with_sda(p.GPIO18).with_scl(p.GPIO48))
        .map(|i| Ads1115::new(i, Address::Gnd, Gain::Fs4V096, AdcRate::Sps860));
    info!("ADS1115 on SDA=GPIO{I2C_SDA} SCL=GPIO{I2C_SCL}; sound DO=GPIO{SOUND_DO}, IR OUT=GPIO{IR_OUT}");

    let mut adc_ok = true;
    let mut frames = 0u32;
    // Loud moments are much shorter than the gap between log lines, so the
    // log reports the loudest one since the last line.
    let mut sound_peak_mv = 0;
    let mut sound_rest_mv = None;
    loop {
        let mut light_mv = None;
        let mut sound_pp_mv = None;
        if let Some(adc) = adc.as_mut() {
            light_mv = sample_mv(adc, LIGHT_CH).await;
            if light_mv.is_some() {
                let (mut lo, mut hi) = (i32::MAX, i32::MIN);
                for _ in 0..SOUND_SAMPLES {
                    let Some(mv) = sample_mv(adc, SOUND_CH).await else { break };
                    lo = lo.min(mv);
                    hi = hi.max(mv);
                }
                if hi >= lo {
                    sound_pp_mv = Some(hi - lo);
                    sound_peak_mv = sound_peak_mv.max(hi - lo);
                    sound_rest_mv = Some((hi + lo) / 2);
                }
            } else {
                Timer::after_millis(50).await; // nothing there; don't spin
            }
        } else {
            Timer::after_millis(50).await;
        }
        if light_mv.is_some() != adc_ok {
            adc_ok = light_mv.is_some();
            if adc_ok { info!("ADS1115 answering") } else { warn!("ADS1115 not answering") }
        }

        let edge = SOUND_EDGE_MS.load(Ordering::Relaxed);
        let r = Readings {
            light_mv,
            sound_pp_mv,
            sound_lamp: edge != 0 && now_ms().wrapping_sub(edge) < SOUND_LAMP_MS,
            near: ir.is_low(),
        };

        frames += 1;
        if frames.is_multiple_of(20) {
            info!(
                "light {:?} mV  sound peak p-p {} mV around {:?} mV  DO lamp {}  ir {}",
                r.light_mv,
                sound_peak_mv,
                sound_rest_mv,
                r.sound_lamp,
                if r.near { "near" } else { "clear" }
            );
            sound_peak_mv = 0;
        }

        render(&mut canvas, &r);
        lcd.flush(canvas.pixels());
    }
}
