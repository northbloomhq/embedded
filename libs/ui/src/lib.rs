//! Pieces every screen uses: the colour palette, small widgets and buttons
//! with short and long presses. No hardware: buttons take a pin level and a
//! time, widgets take a [`Canvas`] and size themselves from its width.

#![no_std]

mod button;

use core::fmt::Write;

use libm::round;
use northbloom_gfx::{self as gfx, Canvas, StrBuf};

pub use button::{Button, Chord, Ev};

/// Colours in panel wire order (see [`gfx::rgb`]).
pub mod palette {
    use northbloom_gfx::rgb;

    pub const WHITE: u16 = rgb(255, 255, 255);
    pub const DIM: u16 = rgb(110, 110, 110);
    pub const DARK: u16 = rgb(60, 60, 60);
    pub const ACCENT: u16 = rgb(255, 200, 40);
    pub const GOOD: u16 = rgb(64, 220, 96);
    pub const BAD: u16 = rgb(255, 64, 64);
    /// Messages that confirm something.
    pub const OK: u16 = rgb(64, 255, 96);
    /// Messages that only inform.
    pub const NEUTRAL: u16 = rgb(160, 160, 160);
}

use palette::*;

/// A 4 px bar across the screen with 6 px margins, filled to `value / full`.
pub fn bar(c: &mut Canvas, y: i32, value: i32, full: i32, color: u16) {
    let w = c.width() - 12;
    c.rect(6, y, w, 4, DARK);
    if full > 0 {
        c.rect(6, y, (w * value.clamp(0, full)) / full, 4, color);
    }
}

/// A 6 px square: green when on, dark when off.
pub fn lamp(c: &mut Canvas, x: i32, y: i32, on: bool) {
    c.rect(x, y, 6, 6, if on { GOOD } else { DARK });
}

/// A 6 px progress bar across the screen with 12 px margins.
pub fn progress(c: &mut Canvas, y: i32, done: i32, total: i32) {
    let w = c.width() - 24;
    c.rect(12, y, w, 6, DARK);
    if total > 0 {
        c.rect(12, y, w * done.clamp(0, total) / total, 6, ACCENT);
    }
}

/// `v` rounded to `decimals` places, never "-0.0".
pub fn fmt_value(v: f64, decimals: i32) -> StrBuf<24> {
    let q = libm::pow(10.0, decimals as f64);
    let mut r = round(v * q) / q;
    if r == 0.0 {
        r = 0.0; // no "-0.0"
    }
    let mut buf = StrBuf::new();
    let _ = write!(buf, "{:.*}", decimals as usize, r);
    buf
}

/// 7-segment text centred on `cy`, in the largest size that fits the width.
pub fn draw_big_number(c: &mut Canvas, s: &str, cy: i32, color: u16) {
    let w = c.width();
    let mut t = 4;
    while t > 1 && gfx::seg_width(s, t) > w - 6 {
        t -= 1;
    }
    c.seg((w - gfx::seg_width(s, t)) / 2, cy - 9 * t / 2, s, t, color);
}
