//! Wiring and tuning. Pin numbers here are for log and screen text; the pins
//! themselves are claimed in `main`.

use northbloom_ads1115::{Address, Gain, Mux, Rate};
use northbloom_level::{Axes, Bands};

// ---- Pins

pub const HX_DOUT: u8 = 16;
pub const HX_SCK: u8 = 17;
pub const I2C_SDA: u8 = 18;
pub const I2C_SCL: u8 = 48;
pub const LASER: u8 = 38;
pub const SOUND_DO: u8 = 37;
pub const IR_OUT: u8 = 39;
pub const PAGE_BTN: u8 = 36;

// ---- Scale (same as tqt-scale, which shares the saved calibration)

pub const HX_GAIN: northbloom_hx711::Gain = northbloom_hx711::Gain::A128;
/// Moving-average length.
pub const FILTER_LEN: usize = 8;
pub const WEIGH: northbloom_weigh::Config = northbloom_weigh::Config {
    cal_mass_g: 77, // reference mass for calibration
    decimals: 1,    // shown in grams
    zero_track_mg: 500.0,
    avg_samples: 16, // for tare and calibration
    raw_min: northbloom_hx711::RAW_MIN,
    raw_max: northbloom_hx711::RAW_MAX,
    boot_skip: 10, // ~1 s at 10 SPS: the HX711 settles for ~400 ms after power-up
    message_ms: 1500,
};

// ---- Level

pub const LEVEL: Bands = Bands { ok_deg: 0.5, warn_deg: 2.0 };
/// The IMU is mounted rotated 90 degrees, as on the scale.
pub const LEVEL_AXES: Axes = Axes::SWAPPED;
pub const IMU_POLL_MS: u64 = 20;
/// While no IMU answers, look for one this often (it may be plugged in later).
pub const IMU_RETRY_MS: u64 = 1000;
/// Failed reads in a row before the IMU counts as gone.
pub const IMU_MAX_FAILS: u8 = 5;

// ---- ADS1115

pub const ADC_ADDR: Address = Address::Gnd;
/// 4.096 V full scale covers the 3.3 V supply.
pub const ADC_GAIN: Gain = Gain::Fs4V096;
/// The fastest the chip goes, which is what the sound level wants.
pub const ADC_RATE: Rate = Rate::Sps860;
pub const LIGHT_CH: Mux = Mux::A0;
pub const SOUND_CH: Mux = Mux::A1;
pub const KNOB_CH: Mux = Mux::A2;
/// Supply the modules and the knob divide down from.
pub const SUPPLY_MV: i32 = 3300;
/// Sound level that fills the bar. These modules have no amplifier on the
/// analog output: a clap nearby is tens of millivolts, not hundreds.
pub const SOUND_FULL_MV: i32 = 100;
/// Samples of the sound output per reading (about 1.4 ms each).
pub const SOUND_SAMPLES: usize = 32;
/// How long the lamp stays lit after the sound module's DO pin changes.
pub const SOUND_LAMP_MS: u32 = 300;

// ---- Knob page selection

/// Wiper voltages where one page's zone ends and the next begins, measured
/// with the knob at a third and two thirds of its travel. Not equal steps:
/// on the bench the reading rises linearly to about 2.33 V at 70 % of the
/// turn and stays there (cause not found), so the last edge sits below that.
pub const KNOB_EDGES_MV: [i32; 2] = [1140, 2100];
/// Hysteresis around zone edges: the knob must be this far into a new zone.
pub const KNOB_HYST_MV: i32 = 100;
/// Readings in a row (one per ~50 ms) the new zone must hold before it counts,
/// so a missing or floating input does not flip pages.
pub const KNOB_STABLE: u8 = 4;

// ---- Timing

pub const LONG_PRESS_MS: u64 = 1500;
pub const CHORD_MS: u64 = 1000;
pub const POLL_MS: u64 = 20;
pub const REDRAW_MS: u64 = 100;
pub const LOG_MS: u64 = 1000;
/// How long the LEVEL page shows the result of setting the zero.
pub const LEVEL_MSG_MS: u64 = 1500;
