//! Scale state: taring, calibration, zero tracking, level and target.

use libm::{acosf, fabs, sqrtf};
use log::{info, warn};
use northbloom_hx711::{RAW_MAX, RAW_MIN};

use crate::{
    Imu,
    buttons::Ev,
    config::*,
    filter::Filter,
    now_ms,
    settings::{Settings, Store},
    ui::{C_ACCENT, C_BAD, C_NEUTRAL, C_OK},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Tare,
    Weigh,
    CalEmpty,
    CalEmptyAvg,
    CalLoad,
    CalLoadAvg,
    Message,
}

pub struct Scale {
    pub store: Option<Store>,
    pub cfg: Settings,
    pub imu: Option<Imu>,
    pub grav: [f32; 3], // low-passed, normalised
    pub grav_valid: bool,

    pub mode: Mode,
    pub no_device: bool,
    pub clipped: bool,
    pub show_oz: bool,
    pub offset: f64, // raw counts at zero; fractional so zero tracking can creep
    pub filt: Filter,
    pub count: u32,
    pub boot_skip: u32,

    pub avg_n: i32,
    pub avg_sum: i64,
    pub cal_empty: i32,

    pub msg_text: &'static str,
    pub msg_color: u16,
    pub msg_until: u64,

    pub target_g: Option<f64>,
}

impl Scale {
    pub fn factor(&self) -> f64 {
        self.cfg.factor as f64
    }

    pub fn save(&mut self) -> bool {
        self.store.as_mut().is_some_and(|s| s.save(&self.cfg))
    }

    pub fn start_avg(&mut self, m: Mode) {
        self.mode = m;
        self.avg_n = 0;
        self.avg_sum = 0;
    }

    pub fn show_message(&mut self, text: &'static str, color: u16) {
        self.msg_text = text;
        self.msg_color = color;
        self.msg_until = now_ms() + 1500;
        self.mode = Mode::Message;
    }

    // ---- Bubble level: gravity relative to the stored "level" vector.

    pub fn imu_poll(&mut self) {
        let Some(a) = self.imu.as_mut().and_then(|i| i.read_accel().ok()) else { return };
        let n = sqrtf(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
        if !(0.5..=1.5).contains(&n) {
            return; // being moved; ignore
        }
        for (g, a) in self.grav.iter_mut().zip(a) {
            let a = a / n;
            *g = if self.grav_valid { *g + 0.1 * (a - *g) } else { a };
        }
        self.grav_valid = true;
    }

    pub fn tilt_deg(&self) -> f32 {
        let (g, r) = (&self.grav, &self.cfg.level);
        let n = sqrtf(g[0] * g[0] + g[1] * g[1] + g[2] * g[2]);
        let d = ((g[0] * r[0] + g[1] * r[1] + g[2] * r[2]) / n).min(1.0);
        acosf(d).to_degrees()
    }

    /// Bubble offset in screen axes (x right, y down), in g (~rad).
    /// The IMU is mounted rotated 90 degrees.
    pub fn tilt_screen(&self) -> (f32, f32) {
        let ax = self.grav[0] - self.cfg.level[0];
        let ay = self.grav[1] - self.cfg.level[1];
        (ay, ax)
    }

    pub fn level_zero(&mut self) {
        if self.imu.is_none() || !self.grav_valid {
            self.show_message("NO IMU", C_BAD);
            return;
        }
        self.cfg.level = self.grav;
        let l = self.cfg.level;
        info!("level zero: {:.4} {:.4} {:.4}", l[0], l[1], l[2]);
        let msg = if self.save() { "LEVEL SET" } else { "NOT SAVED" };
        self.show_message(msg, C_OK);
    }

    // ---- Weighing

    pub fn jump_threshold(&self) -> f64 {
        if self.factor() != 0.0 { (fabs(self.factor()) * 2.0).max(500.0) } else { 5000.0 } // ~2 g
    }

    pub fn is_stable(&self) -> bool {
        let lim = if self.factor() != 0.0 {
            (fabs(self.factor()) * 4.0 * libm::pow(10.0, -DECIMALS as f64)).max(200.0)
        } else {
            1000.0
        };
        self.filt.n == FILTER_LEN && (self.filt.spread() as f64) < lim
    }

    /// Auto-zero tracking: while stable and within ZERO_TRACK_MG of zero, pull
    /// the zero toward the reading, at most 0.5 g/s. Real loads are left alone.
    pub fn zero_track(&mut self) {
        const GAIN: f64 = 0.2;
        const MAX_G_PER_S: f64 = 0.5;
        let f = self.factor();
        if f == 0.0 || self.clipped || !self.is_stable() {
            return;
        }
        let net = self.filt.mean() - self.offset;
        if fabs(net / f) * 1000.0 > ZERO_TRACK_MG {
            return;
        }
        let max = fabs(f) * MAX_G_PER_S / 10.0; // ~10 samples/s
        self.offset += (net * GAIN).clamp(-max, max);
    }

    pub fn on_sample(&mut self, s: Option<i32>) {
        let Some(raw) = s else {
            if !self.no_device {
                warn!("no data from HX711 (DOUT={HX_DOUT} SCK={HX_SCK})");
            }
            self.no_device = true;
            return;
        };
        if self.no_device {
            info!("HX711 answering");
            self.no_device = false;
            self.filt.reset();
        }

        self.clipped = raw >= RAW_MAX || raw <= RAW_MIN;
        let v = self.filt.despike(raw);
        let jump = self.jump_threshold();
        self.filt.push(v, jump);
        if self.mode == Mode::Weigh {
            self.zero_track();
        }

        self.count += 1;
        if self.count.is_multiple_of(10) {
            let net = self.filt.mean() - self.offset;
            let f = self.factor();
            info!(
                "raw {}  net {:.0}  {} {:.2} g  tilt {:.2} deg",
                raw,
                net,
                if f != 0.0 { "" } else { "(uncalibrated)" },
                if f != 0.0 { net / f } else { 0.0 },
                if self.grav_valid { self.tilt_deg() } else { -1.0 }
            );
        }

        // The HX711's first conversions after power-up are off (~400 ms
        // settling), so the power-on tare skips the first second of samples.
        if self.mode == Mode::Tare && self.boot_skip > 0 {
            self.boot_skip -= 1;
            return;
        }

        if !matches!(self.mode, Mode::Tare | Mode::CalEmptyAvg | Mode::CalLoadAvg) {
            return;
        }
        self.avg_sum += v as i64;
        self.avg_n += 1;
        if self.avg_n < AVG_SAMPLES {
            return;
        }
        let avg = (self.avg_sum / self.avg_n as i64) as i32;
        match self.mode {
            Mode::Tare => {
                self.offset = avg as f64;
                self.filt.reset();
                info!("tare: offset {:.0}", self.offset);
                self.mode = Mode::Weigh;
            }
            Mode::CalEmptyAvg => {
                self.cal_empty = avg;
                self.mode = Mode::CalLoad;
            }
            _ => {
                let f = (avg - self.cal_empty) as f32 / CAL_MASS_G as f32;
                info!("calibration: empty {}, loaded {}, {:.2} counts/g", self.cal_empty, avg, f);
                if f.abs() < 1.0 {
                    self.show_message("CAL FAILED", C_BAD); // no load seen
                } else {
                    self.cfg.factor = f;
                    self.offset = self.cal_empty as f64;
                    self.filt.reset();
                    let msg = if self.save() { "SAVED" } else { "NOT SAVED" };
                    self.show_message(msg, C_OK);
                }
            }
        }
    }

    pub fn on_button(&mut self, a: Ev, b: Ev) {
        match self.mode {
            Mode::Weigh => {
                if a == Ev::Short {
                    self.start_avg(Mode::Tare);
                }
                if a == Ev::Long {
                    self.level_zero();
                }
                if b == Ev::Short {
                    self.show_oz = !self.show_oz;
                }
                if b == Ev::Long {
                    self.mode = Mode::CalEmpty;
                }
            }
            Mode::CalEmpty | Mode::CalLoad | Mode::CalEmptyAvg | Mode::CalLoadAvg => {
                if b == Ev::Short && self.mode == Mode::CalEmpty {
                    self.start_avg(Mode::CalEmptyAvg);
                } else if b == Ev::Short && self.mode == Mode::CalLoad {
                    self.start_avg(Mode::CalLoadAvg);
                }
                if a == Ev::Short {
                    self.show_message("CANCELLED", C_NEUTRAL);
                }
            }
            _ => {}
        }
    }

    // ---- Target weight and laser

    pub fn net_g(&self) -> Option<f64> {
        let f = self.factor();
        (f != 0.0).then(|| (self.filt.mean() - self.offset) / f)
    }

    pub fn toggle_target(&mut self) {
        if self.mode != Mode::Weigh {
            return;
        }
        if self.target_g.take().is_some() {
            info!("target cleared");
            self.show_message("TARGET OFF", C_NEUTRAL);
            return;
        }
        match self.net_g() {
            Some(g) if g >= 1.0 && !self.clipped => {
                self.target_g = Some(g);
                info!("target {g:.1} g");
                self.show_message("TARGET SET", C_OK);
            }
            Some(_) => self.show_message("LOAD FIRST", C_ACCENT),
            None => self.show_message("CALIBRATE", C_ACCENT),
        }
    }

    pub fn target_reached(&self) -> bool {
        // Half a display step of tolerance, so it fires as the reading shows the target.
        let half_step = 0.5 * libm::pow(10.0, -DECIMALS as f64);
        matches!((self.target_g, self.net_g()), (Some(t), Some(g)) if g >= t - half_step)
    }

    pub fn laser_on(&self, now: u64) -> bool {
        if !matches!(self.mode, Mode::Weigh | Mode::Message) || self.no_device {
            return false;
        }
        if self.clipped || self.target_reached() {
            return now % 200 < 100; // 5 Hz alert
        }
        if self.imu.is_none() || !self.grav_valid {
            return false;
        }
        let t = self.tilt_deg();
        if t < LEVEL_OK_DEG {
            true
        } else if t < LEVEL_WARN_DEG {
            now % 1000 < 500 // 1 Hz: close
        } else {
            false
        }
    }
}
