//! SCALE: the tqt-scale screen and buttons, from `northbloom-screens`.

use northbloom_gfx::Canvas;
use northbloom_level::Level;
use northbloom_screens::scale::{self as screen, Request, View};
use northbloom_ui::Ev;

use crate::{Scale, config::*};

const VIEW: View = View { hx_dout: HX_DOUT, hx_sck: HX_SCK, bands: LEVEL };

pub fn render(c: &mut Canvas, s: &Scale, l: &Level) {
    screen::render(c, s, l, &VIEW);
}

pub fn on_buttons(s: &mut Scale, a: Ev, b: Ev, now_ms: u64) -> Option<Request> {
    screen::on_buttons(s, a, b, now_ms)
}
