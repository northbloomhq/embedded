//! Tasks that own the sensors and publish what they read. The main loop only
//! ever takes the latest value, so a slow or missing sensor never blocks it.
//!
//! The IMU and the ADS1115 share I2C0 through blocking `I2cDevice`s: each
//! transfer locks the bus inside a closure, so no borrow lives across an
//! await and a task waiting on a conversion leaves the bus to the other.

use core::{
    cell::RefCell,
    sync::atomic::{AtomicU32, Ordering},
};

use embassy_embedded_hal::shared_bus::blocking::i2c::I2cDevice;
use embassy_sync::{
    blocking_mutex::{
        Mutex,
        raw::{CriticalSectionRawMutex, NoopRawMutex},
    },
    channel::Channel,
    signal::Signal,
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::{
    Blocking,
    delay::Delay,
    gpio::{Input, Output},
    i2c::master::I2c,
};
use log::{info, warn};
use northbloom_ads1115::{Ads1115, Mux};
use northbloom_mpu6500::Mpu6500;

use crate::config::*;

/// One executor runs every task, so the bus lock needs no critical section.
pub type Bus = Mutex<NoopRawMutex, RefCell<I2c<'static, Blocking>>>;
pub type BusDevice = I2cDevice<'static, NoopRawMutex, I2c<'static, Blocking>>;
pub type Hx711 = northbloom_hx711::Hx711<Input<'static>, Output<'static>, Delay>;
type Adc = Ads1115<BusDevice>;

/// HX711 samples; `None` means it didn't answer within 500 ms.
pub static SAMPLES: Channel<CriticalSectionRawMutex, Option<i32>, 8> = Channel::new();
/// Latest acceleration in g; `None` once the IMU stops answering.
pub static ACCEL: Signal<CriticalSectionRawMutex, Option<[f32; 3]>> = Signal::new();
/// Latest ADS1115 readings.
pub static ADC: Signal<CriticalSectionRawMutex, AdcReadings> = Signal::new();
/// When the sound module's digital output last changed; 0 = never.
static SOUND_EDGE_MS: AtomicU32 = AtomicU32::new(0);

/// One pass over the ADS1115 channels; all `None` while it doesn't answer.
#[derive(Clone, Copy, Default)]
pub struct AdcReadings {
    /// Voltage on the light channel.
    pub light_mv: Option<i32>,
    /// Peak-to-peak swing of the sound module's analog output.
    pub sound_pp_mv: Option<i32>,
    /// Middle of that swing: the module's resting level.
    pub sound_mid_mv: Option<i32>,
    /// Potentiometer wiper.
    pub knob_mv: Option<i32>,
}

fn now_ms32() -> u32 {
    Instant::now().as_millis() as u32
}

/// Whether the sound lamp is lit: the DO pin changed within the last
/// `SOUND_LAMP_MS`.
pub fn sound_lamp() -> bool {
    let edge = SOUND_EDGE_MS.load(Ordering::Relaxed);
    edge != 0 && now_ms32().wrapping_sub(edge) < SOUND_LAMP_MS
}

/// Reads the HX711 forever.
#[embassy_executor::task]
pub async fn hx_task(mut hx: Hx711) {
    loop {
        let s = with_timeout(Duration::from_millis(500), hx.read()).await;
        SAMPLES.send(s.ok().and_then(Result::ok)).await;
    }
}

/// The DO pulses are far shorter than a loop pass, so catch them by
/// interrupt. Either edge counts: which level means "loud" varies by module.
#[embassy_executor::task]
pub async fn sound_task(mut pin: Input<'static>) {
    loop {
        pin.wait_for_any_edge().await;
        SOUND_EDGE_MS.store(now_ms32().max(1), Ordering::Relaxed);
        // A badly set threshold makes DO chatter; don't let that hog the CPU.
        Timer::after_millis(5).await;
    }
}

/// Finds the IMU, reads it, and looks for it again whenever it goes quiet,
/// so it can be plugged in and out while running.
#[embassy_executor::task]
pub async fn imu_task(bus: BusDevice) {
    let mut first = true;
    loop {
        // An empty bus costs one NACK per address; the 10 ms blocking delay
        // inside only runs once a chip has answered.
        let mut imu = match Mpu6500::new(bus.clone(), &mut Delay::new()) {
            Ok(i) => i,
            Err(_) => {
                if first {
                    warn!("IMU not found on SDA=GPIO{I2C_SDA} SCL=GPIO{I2C_SCL}; looking every {IMU_RETRY_MS} ms");
                    first = false;
                }
                Timer::after_millis(IMU_RETRY_MS).await;
                continue;
            }
        };
        first = false;
        info!("IMU: {} (WHO_AM_I 0x{:02x})", imu.name(), imu.whoami());
        let mut fails = 0;
        while fails < IMU_MAX_FAILS {
            match imu.read_accel() {
                Ok(a) => {
                    fails = 0;
                    ACCEL.signal(Some(a));
                }
                Err(_) => fails += 1,
            }
            Timer::after_millis(IMU_POLL_MS).await;
        }
        warn!("IMU stopped answering");
        ACCEL.signal(None);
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

/// Light, a burst of sound samples and the knob, about every 50 ms. The
/// ADS1115 needs no setup, so a chip plugged in later just starts answering.
#[embassy_executor::task]
pub async fn adc_task(bus: BusDevice) {
    let mut adc = Adc::new(bus, ADC_ADDR, ADC_GAIN, ADC_RATE);
    let mut ok = true;
    loop {
        let mut r = AdcReadings { light_mv: sample_mv(&mut adc, LIGHT_CH).await, ..Default::default() };
        if r.light_mv.is_some() {
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for _ in 0..SOUND_SAMPLES {
                let Some(mv) = sample_mv(&mut adc, SOUND_CH).await else { break };
                lo = lo.min(mv);
                hi = hi.max(mv);
            }
            if hi >= lo {
                r.sound_pp_mv = Some(hi - lo);
                r.sound_mid_mv = Some((hi + lo) / 2);
            }
            r.knob_mv = sample_mv(&mut adc, KNOB_CH).await;
        } else {
            Timer::after_millis(50).await; // nothing there; don't spin
        }
        if r.light_mv.is_some() != ok {
            ok = r.light_mv.is_some();
            if ok { info!("ADS1115 answering") } else { warn!("ADS1115 not answering") }
        }
        ADC.signal(r);
    }
}
