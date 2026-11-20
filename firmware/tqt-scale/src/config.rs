//! Wiring and tuning. Pin numbers here are for log and screen text; the pins
//! themselves are claimed in `main`.

use northbloom_level::{Axes, Bands};

pub const HX_DOUT: u8 = 16;
pub const HX_SCK: u8 = 17;
pub const HX_GAIN: northbloom_hx711::Gain = northbloom_hx711::Gain::A128;
pub const IMU_SDA: u8 = 18;
pub const IMU_SCL: u8 = 48;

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

pub const LONG_PRESS_MS: u64 = 1500;
pub const CHORD_MS: u64 = 1000;
pub const POLL_MS: u64 = 20;
pub const REDRAW_MS: u64 = 100;

pub const LEVEL: Bands = Bands { ok_deg: 0.5, warn_deg: 2.0 };
/// The IMU is mounted rotated 90 degrees.
pub const LEVEL_AXES: Axes = Axes::SWAPPED;
