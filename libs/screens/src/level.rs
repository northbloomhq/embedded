//! Bubble-level drawings.

use core::fmt::Write;

use libm::{roundf, sqrtf};
use northbloom_gfx::{Canvas, StrBuf};
use northbloom_level::{Bands, Grade, Level};
use northbloom_ui::palette::*;

pub fn grade_color(g: Grade) -> u16 {
    match g {
        Grade::Level => GOOD,
        Grade::Close => ACCENT,
        Grade::Off => BAD,
    }
}

/// A ring with a centre mark and a bubble that moves toward the high side.
pub struct Bubble {
    pub cx: i32,
    pub cy: i32,
    /// Ring radius.
    pub r: i32,
    /// Bubble radius.
    pub br: i32,
    /// Bubble travel per g of tilt (~per radian); clamped to the ring.
    pub px_per_g: f32,
}

impl Bubble {
    /// Returns the colour used, for anything drawn alongside.
    pub fn draw(&self, c: &mut Canvas, l: &Level, bands: &Bands) -> u16 {
        let (sx, sy) = l.tilt_screen();
        let (mut px, mut py) = (sx * self.px_per_g, sy * self.px_per_g);
        let m = sqrtf(px * px + py * py);
        let lim = (self.r - self.br) as f32;
        if m > lim {
            px *= lim / m;
            py *= lim / m;
        }
        let col = grade_color(bands.grade(l.tilt_deg()));
        c.ring(self.cx, self.cy, self.r, 1, col);
        c.ring(self.cx, self.cy, self.br + 1, 1, DARK);
        c.disc(self.cx + roundf(px) as i32, self.cy + roundf(py) as i32, self.br, col);
        col
    }
}

/// The small ring at the top of the scale screen, with the tilt beside it.
pub fn ring(c: &mut Canvas, l: &Level, bands: &Bands, cx: i32, cy: i32) {
    const R: i32 = 13;
    let b = Bubble { cx, cy, r: R, br: 4, px_per_g: 230.0 }; // ~4 px per degree
    let col = b.draw(c, l, bands);
    let mut buf = StrBuf::<8>::new();
    let _ = write!(buf, "{:.1}", l.tilt_deg());
    c.text(cx + R + 6, cy - 3, buf.as_str(), 1, col);
}
