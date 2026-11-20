//! Wiring and tuning. Pin numbers here are for log and screen text; the pins
//! themselves are claimed in `main`.

pub const HX_DOUT: u8 = 16;
pub const HX_SCK: u8 = 17;
pub const HX_GAIN: northbloom_hx711::Gain = northbloom_hx711::Gain::A128;
pub const IMU_SDA: u8 = 18;
pub const IMU_SCL: u8 = 48;

/// Reference mass for calibration.
pub const CAL_MASS_G: i32 = 77;
/// Decimals shown in grams.
pub const DECIMALS: i32 = 1;
pub const FILTER_LEN: usize = 8;
/// Auto-zero tracking window.
pub const ZERO_TRACK_MG: f64 = 500.0;
/// Samples averaged for tare and calibration.
pub const AVG_SAMPLES: i32 = 16;

pub const LONG_PRESS_MS: u64 = 1500;
pub const CHORD_MS: u64 = 1000;
pub const POLL_MS: u64 = 20;
pub const REDRAW_MS: u64 = 100;

pub const LEVEL_OK_DEG: f32 = 0.5;
pub const LEVEL_WARN_DEG: f32 = 2.0;
