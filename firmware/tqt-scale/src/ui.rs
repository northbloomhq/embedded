//! Screens.

use core::fmt::Write;

use libm::{round, sqrtf};
use northbloom_gfx::{self as gfx, Canvas};
use northbloom_tqt_pro::{LCD_W, rgb};

use crate::{
    config::*,
    scale::{Mode, Scale},
    strbuf::StrBuf,
};

pub const C_WHITE: u16 = rgb(255, 255, 255);
pub const C_DIM: u16 = rgb(110, 110, 110);
pub const C_DARK: u16 = rgb(60, 60, 60);
pub const C_ACCENT: u16 = rgb(255, 200, 40);
pub const C_GOOD: u16 = rgb(64, 220, 96);
pub const C_BAD: u16 = rgb(255, 64, 64);
// Message colours
pub const C_OK: u16 = rgb(64, 255, 96);
pub const C_NEUTRAL: u16 = rgb(160, 160, 160);

const G_PER_OZ: f64 = 28.349523125;
const W: i32 = LCD_W as i32;

impl Scale {
    fn draw_progress(&self, c: &mut Canvas, y: i32) {
        let w = (W - 24) * self.avg_n / AVG_SAMPLES;
        c.rect(12, y, W - 24, 6, C_DARK);
        c.rect(12, y, w, 6, C_ACCENT);
    }

    /// A ring with a centre mark; the bubble moves toward the high side.
    fn draw_level(&self, c: &mut Canvas, cx: i32, cy: i32) {
        const R: i32 = 13;
        const BR: i32 = 4;
        const PX_PER_G: f32 = 230.0; // ~4 px per degree
        let t = self.tilt_deg();
        let (sx, sy) = self.tilt_screen();
        let (mut px, mut py) = (sx * PX_PER_G, sy * PX_PER_G);
        let m = sqrtf(px * px + py * py);
        let lim = (R - BR) as f32;
        if m > lim {
            px *= lim / m;
            py *= lim / m;
        }
        let col = if t < LEVEL_OK_DEG {
            C_GOOD
        } else if t < LEVEL_WARN_DEG {
            C_ACCENT
        } else {
            C_BAD
        };
        c.ring(cx, cy, R, 1, col);
        c.ring(cx, cy, BR + 1, 1, C_DARK);
        c.disc(cx + libm::roundf(px) as i32, cy + libm::roundf(py) as i32, BR, col);

        let mut buf = StrBuf::<8>::new();
        let _ = write!(buf, "{t:.1}");
        c.text(cx + R + 6, cy - 3, buf.as_str(), 1, col);
    }

    pub fn render(&self, c: &mut Canvas) {
        c.clear(0);

        if self.no_device {
            c.text_centered(20, "NO HX711", 2, C_BAD);
            let mut buf = StrBuf::<24>::new();
            let _ = write!(buf, "DOUT GPIO{HX_DOUT}");
            c.text_centered(52, buf.as_str(), 1, C_WHITE);
            let mut buf = StrBuf::<24>::new();
            let _ = write!(buf, "SCK  GPIO{HX_SCK}");
            c.text_centered(64, buf.as_str(), 1, C_WHITE);
            c.text_centered(92, "CHECK WIRING", 1, C_DIM);
            c.text_centered(104, "AND 3V3 / GND", 1, C_DIM);
            return;
        }

        match self.mode {
            Mode::Tare => {
                c.text_centered(40, "TARE", 3, C_ACCENT);
                self.draw_progress(c, 76);
            }
            Mode::Weigh => {
                let f = self.factor();
                let stable = self.is_stable();
                let net = self.filt.mean() - self.offset;
                if self.clipped {
                    c.text_centered(48, "OVERLOAD", 2, C_BAD);
                } else if f == 0.0 {
                    c.text_centered(8, "NOT CALIBRATED", 1, C_ACCENT);
                    draw_big_number(c, fmt_value(net, 0).as_str(), 58, C_WHITE);
                    c.text_centered(84, "COUNTS", 1, C_DIM);
                } else {
                    let g = net / f;
                    let s = if self.show_oz { fmt_value(g / G_PER_OZ, 2) } else { fmt_value(g, DECIMALS) };
                    draw_big_number(c, s.as_str(), 54, if stable { C_WHITE } else { C_DIM });
                    let unit = if self.show_oz { "OZ" } else { "G" };
                    c.text(W - 8 - gfx::text_width(unit, 2), 84, unit, 2, C_ACCENT);
                    c.rect(8, 88, 6, 6, if stable { C_GOOD } else { C_DARK }); // stability lamp
                    if self.imu.is_some() && self.grav_valid {
                        self.draw_level(c, W / 2, 17);
                    }
                }
                if let (Some(t), false) = (self.target_g, f == 0.0) {
                    let v = if self.show_oz { t / G_PER_OZ } else { t };
                    let d = if self.show_oz { 2 } else { DECIMALS };
                    let mut buf = StrBuf::<24>::new();
                    let _ =
                        write!(buf, "TARGET {} {}", fmt_value(v, d).as_str(), if self.show_oz { "OZ" } else { "G" });
                    let col = if self.target_reached() { C_GOOD } else { C_ACCENT };
                    c.text_centered(118, buf.as_str(), 1, col);
                } else {
                    let hint = if f != 0.0 { "A TARE   B UNIT" } else { "HOLD B: CALIBRATE" };
                    c.text_centered(118, hint, 1, C_DARK);
                }
            }
            Mode::CalEmpty | Mode::CalEmptyAvg => {
                c.text_centered(8, "CALIBRATE 1/2", 1, C_ACCENT);
                c.text_centered(36, "EMPTY THE", 2, C_WHITE);
                c.text_centered(56, "SCALE", 2, C_WHITE);
                if self.mode == Mode::CalEmpty {
                    c.text_centered(90, "THEN PRESS B", 1, C_DIM);
                } else {
                    self.draw_progress(c, 90);
                }
                c.text_centered(118, "A CANCEL", 1, C_DARK);
            }
            Mode::CalLoad | Mode::CalLoadAvg => {
                c.text_centered(8, "CALIBRATE 2/2", 1, C_ACCENT);
                c.text_centered(30, "PLACE", 2, C_WHITE);
                let mut buf = StrBuf::<24>::new();
                let _ = write!(buf, "{CAL_MASS_G} G");
                c.text_centered(52, buf.as_str(), 3, C_ACCENT);
                if self.mode == Mode::CalLoad {
                    c.text_centered(90, "THEN PRESS B", 1, C_DIM);
                } else {
                    self.draw_progress(c, 90);
                }
                c.text_centered(118, "A CANCEL", 1, C_DARK);
            }
            Mode::Message => {
                c.text_centered(52, self.msg_text, 2, self.msg_color);
            }
        }
    }
}

fn fmt_value(v: f64, decimals: i32) -> StrBuf<24> {
    let q = libm::pow(10.0, decimals as f64);
    let mut r = round(v * q) / q;
    if r == 0.0 {
        r = 0.0; // no "-0.0"
    }
    let mut buf = StrBuf::new();
    let _ = write!(buf, "{:.*}", decimals as usize, r);
    buf
}

/// Largest 7-segment size whose text fits the screen width.
fn draw_big_number(c: &mut Canvas, s: &str, cy: i32, color: u16) {
    let mut t = 4;
    while t > 1 && gfx::seg_width(s, t) > W - 6 {
        t -= 1;
    }
    c.seg((W - gfx::seg_width(s, t)) / 2, cy - 9 * t / 2, s, t, color);
}
