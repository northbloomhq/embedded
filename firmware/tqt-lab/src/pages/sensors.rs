//! SENSORS: light, sound and proximity, laid out as on tqt-bench.

use core::fmt::Write;

use northbloom_gfx::{Canvas, StrBuf};
use northbloom_ui::{bar, lamp, palette::*};

use crate::{config::*, sensors::AdcReadings};

pub fn render(c: &mut Canvas, r: &AdcReadings, sound_lamp: bool, near: bool) {
    let w = c.width();
    c.clear(0);

    c.text(6, 4, "LIGHT", 1, DIM);
    match r.light_mv {
        Some(mv) => {
            let mut buf = StrBuf::<16>::new();
            let _ = write!(buf, "{}.{:02} V", mv / 1000, mv.rem_euclid(1000) / 10);
            c.text(6, 15, buf.as_str(), 2, WHITE);
            bar(c, 33, mv, SUPPLY_MV, ACCENT);
        }
        None => c.text(6, 15, "NO ADC", 2, BAD),
    }

    c.text(6, 46, "SOUND", 1, DIM);
    lamp(c, w - 12, 46, sound_lamp);
    match r.sound_pp_mv {
        Some(mv) => {
            let mut buf = StrBuf::<16>::new();
            let _ = write!(buf, "{mv} MV");
            c.text(6, 57, buf.as_str(), 2, WHITE);
            bar(c, 75, mv, SOUND_FULL_MV, GOOD);
        }
        None => c.text(6, 57, "NO ADC", 2, BAD),
    }

    c.text(6, 88, "PROXIMITY", 1, DIM);
    let (text, color) = if near { ("NEAR", ACCENT) } else { ("CLEAR", DIM) };
    c.text(6, 99, text, 2, color);
}
