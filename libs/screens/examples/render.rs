//! Draws the scale's screens on a PC: one PPM image per screen.
//!
//! No hardware and no HAL. Each state is reached the way the firmware reaches
//! it, by feeding samples to `northbloom-weigh` and `northbloom-level`, and
//! the pixels come from the same `scale::render` the firmware calls.
//!
//! Run it from outside the workspace, like the host tests (see the README):
//!
//! ```sh
//! (cd / && cargo +esp run --manifest-path "$OLDPWD/Cargo.toml" --target x86_64-unknown-linux-gnu \
//!     -p northbloom-screens --example render -- "$OLDPWD/target/screens")
//! ```

use std::{env, fs, io, path::Path};

use northbloom_gfx::Canvas;
use northbloom_level::{Axes, Bands, Level};
use northbloom_screens::scale::{self, View};
use northbloom_weigh::{Config, Scale};

/// The T-QT Pro's panel.
const W: usize = 128;
const H: usize = 128;

/// As in `firmware/tqt-scale/src/config.rs`.
const CFG: Config = Config {
    cal_mass_g: 77,
    decimals: 1,
    zero_track_mg: 500.0,
    avg_samples: 16,
    raw_min: -0x80_0000,
    raw_max: 0x7F_FFFF,
    boot_skip: 10,
    message_ms: 1500,
};
const VIEW: View = View { hx_dout: 16, hx_sck: 17, bands: Bands { ok_deg: 0.5, warn_deg: 2.0 } };

/// Made up for the pictures: the raw reading of the empty platform and the
/// counts per gram a calibration would have found.
const EMPTY: i32 = 84_000;
const FACTOR: f32 = 420.0;

type Scale8 = Scale<8>;

fn raw(grams: f64) -> i32 {
    EMPTY + (grams * FACTOR as f64) as i32
}

fn feed(s: &mut Scale8, grams: f64, samples: i32) {
    for _ in 0..samples {
        s.on_sample(Some(raw(grams)), 0);
    }
}

/// A scale past its power-on tare with `grams` on it and the reading settled.
/// `factor` is the saved calibration (0 = none).
fn weighing(factor: f32, grams: f64) -> Scale8 {
    let mut s = Scale8::new(CFG, factor);
    feed(&mut s, 0.0, CFG.boot_skip as i32 + CFG.avg_samples);
    feed(&mut s, grams, 12);
    s
}

/// A level that has seen the sensor tilted by `deg`.
fn tilted(deg: f32) -> Level {
    let mut l = Level::new([0.0, 0.0, 1.0], Axes::SWAPPED);
    let t = deg.to_radians();
    l.on_accel([0.6 * t.sin(), -0.8 * t.sin(), t.cos()]);
    l
}

/// The framebuffer holds RGB565 with the bytes swapped (`northbloom_gfx::rgb`).
fn rgb888(px: u16) -> [u8; 3] {
    let c = px.swap_bytes();
    let (r, g, b) = ((c >> 11) as u8, (c >> 5) as u8 & 0x3F, c as u8 & 0x1F);
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
}

fn save(dir: &Path, name: &str, s: &Scale8, l: &Level) -> io::Result<()> {
    let mut fb = vec![0u16; W * H];
    let mut c = Canvas::new(&mut fb, W, H);
    scale::render(&mut c, s, l, &VIEW);

    let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
    ppm.extend(c.pixels().iter().flat_map(|&px| rgb888(px)));
    fs::write(dir.join(name).with_extension("ppm"), ppm)
}

fn main() -> io::Result<()> {
    let dir = env::args().nth(1).unwrap_or_else(|| "screens".into());
    let dir = Path::new(&dir);
    fs::create_dir_all(dir)?;

    let level = tilted(0.2);
    let close = tilted(1.3);
    let no_imu = Level::new([0.0, 0.0, 1.0], Axes::SWAPPED);

    // A settled reading on a level platform.
    save(dir, "weigh", &weighing(FACTOR, 123.4), &level)?;

    // A tare under way: nine of its sixteen samples are in.
    let mut s = weighing(FACTOR, 123.4);
    s.tare();
    feed(&mut s, 123.4, 9);
    save(dir, "tare", &s, &level)?;

    // The target weight set on 250 g and reached, platform a little off level.
    let mut s = weighing(FACTOR, 250.0);
    s.toggle_target(0);
    s.tick(CFG.message_ms);
    save(dir, "target", &s, &close)?;

    // The same target with part of the load taken off again.
    feed(&mut s, 180.0, 12);
    save(dir, "target-short", &s, &close)?;

    // Calibration, step 1: waiting for the empty platform.
    let mut s = weighing(FACTOR, 0.0);
    s.start_calibration();
    save(dir, "calibrate-1", &s, &level)?;

    // Calibration, step 2: the reference mass is on and being averaged.
    s.cal_next();
    feed(&mut s, 0.0, CFG.avg_samples);
    s.cal_next();
    feed(&mut s, CFG.cal_mass_g as f64, 10);
    save(dir, "calibrate-2", &s, &level)?;

    // Never calibrated: raw counts and the hint to calibrate, no IMU fitted.
    save(dir, "not-calibrated", &weighing(0.0, 30.0), &no_imu)?;

    // The ADC at its limit.
    let mut s = weighing(FACTOR, 123.4);
    s.on_sample(Some(CFG.raw_max), 0);
    save(dir, "overload", &s, &level)?;

    // The ADC not answering.
    let mut s = weighing(FACTOR, 123.4);
    s.on_sample(None, 0);
    save(dir, "no-hx711", &s, &level)?;

    println!("wrote 9 screens to {}", dir.display());
    Ok(())
}
