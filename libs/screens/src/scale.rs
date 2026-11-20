//! The scale: its screen, its buttons and its laser.
//!
//! Buttons, in [`Mode::Weigh`]: A short = tare, A long = set level zero,
//! B short = g / oz, B long = calibrate. While calibrating: B = next step,
//! A = cancel. The A + B chord (target weight) is the caller's, through
//! [`Scale::toggle_target`].

use core::fmt::Write;

use northbloom_gfx::{self as gfx, Canvas, StrBuf};
use northbloom_level::{Bands, Grade, Level};
use northbloom_ui::{Ev, draw_big_number, fmt_value, lamp, palette::*, progress};
use northbloom_weigh::{G_PER_OZ, Mode, Msg, Scale};

use crate::level::ring;

/// What the screen needs to know beyond the scale's state.
pub struct View {
    /// HX711 pins, for the "NO HX711" screen.
    pub hx_dout: u8,
    pub hx_sck: u8,
    pub bands: Bands,
}

/// Something the scale can't do itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Take the current gravity as level, save it and show the result.
    LevelZero,
}

/// Text and colour of a message.
pub fn message(m: Msg) -> (&'static str, u16) {
    match m {
        Msg::CalFailed => ("CAL FAILED", BAD),
        Msg::Saved => ("SAVED", OK),
        Msg::NotSaved => ("NOT SAVED", OK),
        Msg::Cancelled => ("CANCELLED", NEUTRAL),
        Msg::TargetOff => ("TARGET OFF", NEUTRAL),
        Msg::TargetSet => ("TARGET SET", OK),
        Msg::LoadFirst => ("LOAD FIRST", ACCENT),
        Msg::Calibrate => ("CALIBRATE", ACCENT),
        Msg::LevelSet => ("LEVEL SET", OK),
        Msg::NoImu => ("NO IMU", BAD),
    }
}

/// Applies button events to the scale.
pub fn on_buttons<const N: usize>(s: &mut Scale<N>, a: Ev, b: Ev, now_ms: u64) -> Option<Request> {
    let mut req = None;
    match s.mode() {
        Mode::Weigh => {
            if a == Ev::Short {
                s.tare();
            }
            if a == Ev::Long {
                req = Some(Request::LevelZero);
            }
            if b == Ev::Short {
                s.toggle_unit();
            }
            if b == Ev::Long {
                s.start_calibration();
            }
        }
        Mode::CalEmpty | Mode::CalLoad | Mode::CalEmptyAvg | Mode::CalLoadAvg => {
            if b == Ev::Short {
                s.cal_next();
            }
            if a == Ev::Short {
                s.cancel(now_ms);
            }
        }
        _ => {}
    }
    req
}

/// The target laser: in the weighing view it flashes fast (5 Hz) on overload
/// or once the target is reached, otherwise follows the level (solid when
/// level, 1 Hz when close, off beyond). Off during tare and calibration,
/// without a level, and without the ADC.
pub fn laser_on<const N: usize>(s: &Scale<N>, l: &Level, bands: &Bands, now_ms: u64) -> bool {
    if !s.is_weighing() {
        return false;
    }
    if s.alert() {
        return now_ms % 200 < 100; // 5 Hz alert
    }
    match l.tilt().map(|t| bands.grade(t)) {
        Some(Grade::Level) => true,
        Some(Grade::Close) => now_ms % 1000 < 500, // 1 Hz: close
        _ => false,
    }
}

/// Dots on a circle, lit clockwise from the top as samples come in, with a
/// brighter one leading.
fn tare_ring(c: &mut Canvas, cx: i32, cy: i32, done: i32, total: i32) {
    const R: f32 = 21.0;
    let total = total.max(1);
    for i in 0..total {
        let a = core::f32::consts::TAU * i as f32 / total as f32;
        let x = cx + libm::roundf(R * libm::sinf(a)) as i32;
        let y = cy - libm::roundf(R * libm::cosf(a)) as i32;
        let (r, col) = match i - done {
            ..0 => (2, ACCENT),
            0 => (3, WHITE),
            _ => (1, DARK),
        };
        c.disc(x, y, r, col);
    }
    c.text(cx - gfx::text_width("TARE", 1) / 2, cy - 3, "TARE", 1, DIM);
}

/// The whole scale screen. The level ring shows while `l` has a reading.
pub fn render<const N: usize>(c: &mut Canvas, s: &Scale<N>, l: &Level, v: &View) {
    let w = c.width();
    c.clear(0);

    if s.no_device() {
        c.text_centered(20, "NO HX711", 2, BAD);
        let mut buf = StrBuf::<24>::new();
        let _ = write!(buf, "DOUT GPIO{}", v.hx_dout);
        c.text_centered(52, buf.as_str(), 1, WHITE);
        let mut buf = StrBuf::<24>::new();
        let _ = write!(buf, "SCK  GPIO{}", v.hx_sck);
        c.text_centered(64, buf.as_str(), 1, WHITE);
        c.text_centered(92, "CHECK WIRING", 1, DIM);
        c.text_centered(104, "AND 3V3 / GND", 1, DIM);
        return;
    }

    let decimals = s.config().decimals;
    let (done, of) = s.progress();
    match s.mode() {
        Mode::Tare => {
            // Taring is short and needs nothing from the user, so it stays
            // inside the weighing layout: the number gives way to a ring of
            // dots, one per sample averaged, and the level stays visible.
            tare_ring(c, w / 2, 58, done, of);
            if l.is_valid() {
                ring(c, l, &v.bands, w / 2, 17);
            }
        }
        Mode::Weigh => {
            let stable = s.is_stable();
            if s.clipped() {
                c.text_centered(48, "OVERLOAD", 2, BAD);
            } else if let Some(g) = s.net_g() {
                let t = if s.show_oz() { fmt_value(g / G_PER_OZ, 2) } else { fmt_value(g, decimals) };
                draw_big_number(c, t.as_str(), 54, if stable { WHITE } else { DIM });
                let unit = if s.show_oz() { "OZ" } else { "G" };
                c.text(w - 8 - gfx::text_width(unit, 2), 84, unit, 2, ACCENT);
                lamp(c, 8, 88, stable);
                if l.is_valid() {
                    ring(c, l, &v.bands, w / 2, 17);
                }
            } else {
                c.text_centered(8, "NOT CALIBRATED", 1, ACCENT);
                draw_big_number(c, fmt_value(s.net_counts(), 0).as_str(), 58, WHITE);
                c.text_centered(84, "COUNTS", 1, DIM);
            }
            if let (Some(t), true) = (s.target_g(), s.is_calibrated()) {
                let val = if s.show_oz() { t / G_PER_OZ } else { t };
                let d = if s.show_oz() { 2 } else { decimals };
                let mut buf = StrBuf::<24>::new();
                let _ = write!(buf, "TARGET {} {}", fmt_value(val, d).as_str(), if s.show_oz() { "OZ" } else { "G" });
                let col = if s.target_reached() { GOOD } else { ACCENT };
                c.text_centered(118, buf.as_str(), 1, col);
            } else {
                let hint = if s.is_calibrated() { "A TARE   B UNIT" } else { "HOLD B: CALIBRATE" };
                c.text_centered(118, hint, 1, DARK);
            }
        }
        Mode::CalEmpty | Mode::CalEmptyAvg => {
            c.text_centered(8, "CALIBRATE 1/2", 1, ACCENT);
            c.text_centered(36, "EMPTY THE", 2, WHITE);
            c.text_centered(56, "SCALE", 2, WHITE);
            if s.mode() == Mode::CalEmpty {
                c.text_centered(90, "THEN PRESS B", 1, DIM);
            } else {
                progress(c, 90, done, of);
            }
            c.text_centered(118, "A CANCEL", 1, DARK);
        }
        Mode::CalLoad | Mode::CalLoadAvg => {
            c.text_centered(8, "CALIBRATE 2/2", 1, ACCENT);
            c.text_centered(30, "PLACE", 2, WHITE);
            let mut buf = StrBuf::<24>::new();
            let _ = write!(buf, "{} G", s.config().cal_mass_g);
            c.text_centered(52, buf.as_str(), 3, ACCENT);
            if s.mode() == Mode::CalLoad {
                c.text_centered(90, "THEN PRESS B", 1, DIM);
            } else {
                progress(c, 90, done, of);
            }
            c.text_centered(118, "A CANCEL", 1, DARK);
        }
        Mode::Message => {
            if let Some(m) = s.message() {
                let (text, col) = message(m);
                c.text_centered(52, text, 2, col);
            }
        }
    }
}
