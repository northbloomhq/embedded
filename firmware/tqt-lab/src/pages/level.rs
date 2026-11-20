//! LEVEL: a big bubble and the tilt in degrees. Hold A to take the current
//! position as level (shared with the scale's ring and laser).

use core::fmt::Write;

use northbloom_gfx::{Canvas, StrBuf};
use northbloom_level::Level;
use northbloom_screens::{
    level::Bubble,
    scale::{Request, message},
};
use northbloom_ui::{Ev, palette::*};
use northbloom_weigh::Msg;

use crate::config::*;

pub fn on_buttons(a: Ev, _b: Ev) -> Option<Request> {
    (a == Ev::Long).then_some(Request::LevelZero)
}

/// `msg` replaces the tilt line while it is set.
pub fn render(c: &mut Canvas, l: &Level, msg: Option<Msg>) {
    let w = c.width();
    c.clear(0);

    if !l.is_valid() {
        c.text_centered(28, "NO IMU", 2, BAD);
        let mut buf = StrBuf::<24>::new();
        let _ = write!(buf, "SDA GPIO{I2C_SDA}");
        c.text_centered(56, buf.as_str(), 1, WHITE);
        let mut buf = StrBuf::<24>::new();
        let _ = write!(buf, "SCL GPIO{I2C_SCL}");
        c.text_centered(68, buf.as_str(), 1, WHITE);
        c.text_centered(96, "PLUG IN ANY TIME", 1, DIM);
        return;
    }

    // ~7 px per degree: the bubble reaches the ring at about 5 degrees.
    let b = Bubble { cx: w / 2, cy: 50, r: 44, br: 8, px_per_g: 400.0 };
    let col = b.draw(c, l, &LEVEL);
    match msg {
        Some(m) => {
            let (text, col) = message(m);
            c.text_centered(100, text, 2, col);
        }
        None => {
            let mut buf = StrBuf::<16>::new();
            let _ = write!(buf, "{:.2} DEG", l.tilt_deg());
            c.text_centered(100, buf.as_str(), 2, col);
        }
    }
    c.text_centered(118, "HOLD A: SET ZERO", 1, DARK);
}
