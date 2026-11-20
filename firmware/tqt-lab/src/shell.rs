//! Everything the main loop owns: the scale, the level, the settings, the
//! latest sensor readings, the buttons and which page is shown. The scale
//! state machine, zero tracking and the laser run whatever the page; only
//! A/B events and the drawing go to the page in front.

use log::{info, warn};
use northbloom_gfx::Canvas;
use northbloom_level::Level;
use northbloom_screens::scale::{self as screen, Request};
use northbloom_ui::{Button, Chord, Ev, palette::*};
use northbloom_weigh::Msg;

use crate::{
    Scale,
    config::*,
    pages,
    sensors::AdcReadings,
    settings::{Settings, Store},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Scale,
    Sensors,
    Level,
}

impl Page {
    const ALL: [Page; 3] = [Page::Scale, Page::Sensors, Page::Level];

    fn index(self) -> usize {
        self as usize
    }

    fn next(self) -> Page {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }
}

/// Picks a page from the potentiometer: `KNOB_EDGES_MV` cuts its range into
/// one zone per page. A new zone counts only once the reading is `KNOB_HYST_MV` past the
/// edge and has stayed there for `KNOB_STABLE` readings, so a knob resting on
/// an edge, a noisy wiper or a floating input don't flip pages.
const _: () = assert!(KNOB_EDGES_MV.len() + 1 == Page::ALL.len());

struct Knob {
    /// Zone last settled in; `None` until the first settles.
    zone: Option<i32>,
    candidate: i32,
    count: u8,
}

impl Knob {
    const fn new() -> Self {
        Self { zone: None, candidate: -1, count: 0 }
    }

    /// The new zone when the knob has settled in one. That includes the
    /// first reading after power-on, so the page shown starts out matching
    /// the knob. A missing knob floats near 0.4 V, which is the first page.
    fn on_mv(&mut self, mv: Option<i32>) -> Option<usize> {
        let Some(mv) = mv else {
            self.count = 0;
            return None;
        };
        let z = KNOB_EDGES_MV.iter().filter(|&&e| mv >= e).count() as i32;
        let clear = match self.zone {
            None => true,
            Some(cur) if z == cur => false,
            Some(cur) if z > cur => mv - KNOB_EDGES_MV[z as usize - 1] >= KNOB_HYST_MV,
            Some(_) => KNOB_EDGES_MV[z as usize] - mv >= KNOB_HYST_MV,
        };
        if !clear {
            self.count = 0;
            return None;
        }
        if z != self.candidate {
            self.candidate = z;
            self.count = 0;
        }
        self.count += 1;
        if self.count < KNOB_STABLE {
            return None;
        }
        self.count = 0;
        self.zone = Some(z);
        Some(z as usize)
    }
}

/// Raw pin states, read by `main`.
pub struct Pins {
    pub a: bool,
    pub b: bool,
    pub page: bool,
    pub near: bool,
    pub sound_lamp: bool,
}

pub struct Shell {
    page: Page,
    knob: Knob,
    btn_a: Button,
    btn_b: Button,
    btn_page: Button,
    chord: Chord,
    scale: Scale,
    level: Level,
    store: Option<Store>,
    cfg: Settings,
    adc: AdcReadings,
    near: bool,
    sound_lamp: bool,
    /// Result of setting the zero from the LEVEL page, and until when.
    level_msg: Option<(Msg, u64)>,
    /// Loud moments are much shorter than the gap between log lines, so the
    /// log reports the loudest one since the last line.
    sound_peak_mv: i32,
    next_log: u64,
}

impl Shell {
    pub fn new(store: Option<Store>, cfg: Settings) -> Self {
        Self {
            page: Page::Scale,
            knob: Knob::new(),
            btn_a: Button::new(LONG_PRESS_MS),
            btn_b: Button::new(LONG_PRESS_MS),
            btn_page: Button::new(LONG_PRESS_MS),
            chord: Chord::new(CHORD_MS),
            scale: Scale::new(WEIGH, cfg.factor),
            level: Level::new(cfg.level, LEVEL_AXES),
            store,
            cfg,
            adc: AdcReadings::default(),
            near: false,
            sound_lamp: false,
            level_msg: None,
            sound_peak_mv: 0,
            next_log: 0,
        }
    }

    fn save(&mut self) -> bool {
        self.store.as_mut().is_some_and(|s| s.save(&self.cfg))
    }

    /// One HX711 sample into the scale, with the flash save when a
    /// calibration finishes.
    pub fn on_sample(&mut self, raw: Option<i32>, now: u64) {
        let s = &mut self.scale;
        let was_missing = s.no_device();
        let factor = s.on_sample(raw, now);
        match (was_missing, s.no_device()) {
            (false, true) => warn!("no data from HX711 (DOUT={HX_DOUT} SCK={HX_SCK})"),
            (true, false) => info!("HX711 answering"),
            _ => {}
        }
        if let Some(f) = factor {
            self.cfg.factor = f;
            let msg = if self.save() { Msg::Saved } else { Msg::NotSaved };
            self.scale.show_message(msg, now);
        }
    }

    /// A reading from the IMU task; `None` when the IMU went away.
    pub fn on_accel(&mut self, a: Option<[f32; 3]>) {
        match a {
            Some(a) => self.level.on_accel(a),
            None => self.level.invalidate(),
        }
    }

    pub fn on_adc(&mut self, r: AdcReadings) {
        self.adc = r;
        if let Some(mv) = r.sound_pp_mv {
            self.sound_peak_mv = self.sound_peak_mv.max(mv);
        }
        if let Some(z) = self.knob.on_mv(r.knob_mv) {
            self.show(Page::ALL[z]);
        }
    }

    fn show(&mut self, page: Page) {
        if page != self.page {
            self.page = page;
            // A press that started on the old page doesn't land on the new one.
            self.btn_a.suppress();
            self.btn_b.suppress();
        }
    }

    /// Takes the current gravity as level and keeps it in flash.
    fn level_zero(&mut self) -> Msg {
        let Some(l) = self.level.set_zero() else { return Msg::NoImu };
        self.cfg.level = l;
        info!("level zero: {:.4} {:.4} {:.4}", l[0], l[1], l[2]);
        if self.save() { Msg::LevelSet } else { Msg::NotSaved }
    }

    pub fn on_pins(&mut self, p: &Pins, now: u64) {
        self.near = p.near;
        self.sound_lamp = p.sound_lamp;
        if self.btn_page.poll(p.page, now) == Ev::Short {
            self.show(self.page.next());
        }

        let (mut a, mut b) = (self.btn_a.poll(p.a, now), self.btn_b.poll(p.b, now));
        // Polled on every page so A + B never reaches a page as two presses.
        let chord = self.chord.poll(&mut self.btn_a, &mut self.btn_b, &mut a, &mut b, now);
        match self.page {
            Page::Scale => {
                if chord {
                    self.scale.toggle_target(now);
                }
                if (a != Ev::None || b != Ev::None)
                    && pages::scale::on_buttons(&mut self.scale, a, b, now) == Some(Request::LevelZero)
                {
                    let msg = self.level_zero();
                    self.scale.show_message(msg, now);
                }
            }
            Page::Level => {
                if pages::level::on_buttons(a, b) == Some(Request::LevelZero) {
                    let msg = self.level_zero();
                    self.level_msg = Some((msg, now + LEVEL_MSG_MS));
                }
            }
            Page::Sensors => {}
        }
    }

    pub fn tick(&mut self, now: u64) {
        self.scale.tick(now);
        if self.level_msg.is_some_and(|(_, until)| now >= until) {
            self.level_msg = None;
        }
    }

    pub fn laser_on(&self, now: u64) -> bool {
        screen::laser_on(&self.scale, &self.level, &LEVEL, now)
    }

    pub fn render(&self, c: &mut Canvas) {
        match self.page {
            Page::Scale => pages::scale::render(c, &self.scale, &self.level),
            Page::Sensors => pages::sensors::render(c, &self.adc, self.sound_lamp, self.near),
            Page::Level => pages::level::render(c, &self.level, self.level_msg.map(|(m, _)| m)),
        }
        page_dots(c, self.page);
    }

    /// One line about once a second.
    pub fn log(&mut self, now: u64) {
        if now < self.next_log {
            return;
        }
        self.next_log = now + LOG_MS;
        let s = &self.scale;
        let a = &self.adc;
        info!(
            "[{:?}] raw {} net {:.0} {} {:.2} g  tilt {:.2} deg  light {:?} mV  sound peak p-p {} mV around {:?} mV  \
             DO lamp {}  ir {}  knob {:?} mV",
            self.page,
            s.last_raw(),
            s.net_counts(),
            if s.is_calibrated() { "" } else { "(uncalibrated)" },
            s.net_g().unwrap_or(0.0),
            self.level.tilt().unwrap_or(-1.0),
            a.light_mv,
            self.sound_peak_mv,
            a.sound_mid_mv,
            self.sound_lamp,
            if self.near { "near" } else { "clear" },
            a.knob_mv,
        );
        self.sound_peak_mv = 0;
    }
}

/// 3 px squares in the top right corner, the current page lit. Every page
/// leaves that corner empty, the scale screen included.
fn page_dots(c: &mut Canvas, page: Page) {
    const SIZE: i32 = 3;
    const STEP: i32 = 5;
    let n = Page::ALL.len() as i32;
    let x0 = c.width() - 2 - (n - 1) * STEP - SIZE;
    for (i, p) in Page::ALL.iter().enumerate() {
        c.rect(x0 + i as i32 * STEP, 2, SIZE, SIZE, if *p == page { ACCENT } else { DARK });
    }
}
