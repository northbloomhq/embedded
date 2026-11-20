//! Weighing with a load-cell ADC: filtering, power-on tare, tare, two-step
//! calibration, auto-zero tracking, stability, a target weight and grams /
//! ounces.
//!
//! Hardware-free: feed it raw samples with [`Scale::on_sample`] (`None` when
//! the ADC did not answer) and the current time, call the action methods
//! from whatever input there is, and read the state back to draw it. Saving
//! the calibration is the caller's business: [`Scale::on_sample`] hands the
//! new factor back when calibration finishes.

#![no_std]

mod filter;

use libm::fabs;
use log::info;

pub use filter::Filter;

pub const G_PER_OZ: f64 = 28.349523125;

/// Tuning. Values in the firmware's `config.rs`.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Reference mass for calibration, in grams.
    pub cal_mass_g: i32,
    /// Decimals shown in grams. Also sets the stability limit and the
    /// target tolerance (half a display step).
    pub decimals: i32,
    /// Auto-zero tracking pulls the zero along while the load is within this.
    pub zero_track_mg: f64,
    /// Samples averaged for tare and for each calibration step.
    pub avg_samples: i32,
    /// Raw readings at or beyond these mean the ADC is clipping (overload).
    pub raw_min: i32,
    pub raw_max: i32,
    /// Samples dropped before the power-on tare, while the ADC settles.
    pub boot_skip: u32,
    /// How long a message stays up.
    pub message_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Tare,
    Weigh,
    /// Waiting for the user to empty the platform.
    CalEmpty,
    CalEmptyAvg,
    /// Waiting for the user to place the reference mass.
    CalLoad,
    CalLoadAvg,
    Message,
}

/// Transient messages. Some come from the scale itself, the rest from the
/// firmware (saving, the level) through [`Scale::show_message`] so that they
/// show in the same place. The UI picks text and colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    CalFailed,
    Saved,
    NotSaved,
    Cancelled,
    TargetOff,
    TargetSet,
    LoadFirst,
    Calibrate,
    LevelSet,
    NoImu,
}

/// `N` is the length of the moving average.
pub struct Scale<const N: usize> {
    cfg: Config,
    /// Counts per gram; 0 = not calibrated.
    factor: f32,

    mode: Mode,
    no_device: bool,
    clipped: bool,
    show_oz: bool,
    offset: f64, // raw counts at zero; fractional so zero tracking can creep
    filt: Filter<N>,
    count: u32,
    last_raw: i32,
    boot_skip: u32,

    avg_n: i32,
    avg_sum: i64,
    cal_empty: i32,

    msg: Msg,
    msg_until: u64,

    target_g: Option<f64>,
}

impl<const N: usize> Scale<N> {
    /// Starts with the power-on tare. `factor` is the saved calibration (0 = none).
    pub fn new(cfg: Config, factor: f32) -> Self {
        Self {
            cfg,
            factor,
            mode: Mode::Tare,
            no_device: false,
            clipped: false,
            show_oz: false,
            offset: 0.0,
            filt: Filter::new(),
            count: 0,
            last_raw: 0,
            boot_skip: cfg.boot_skip,
            avg_n: 0,
            avg_sum: 0,
            cal_empty: 0,
            msg: Msg::Cancelled,
            msg_until: 0,
            target_g: None,
        }
    }

    // ---- State

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn factor(&self) -> f32 {
        self.factor
    }

    pub fn is_calibrated(&self) -> bool {
        self.factor != 0.0
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The message on screen, while [`Mode::Message`].
    pub fn message(&self) -> Option<Msg> {
        (self.mode == Mode::Message).then_some(self.msg)
    }

    /// The ADC stopped answering.
    pub fn no_device(&self) -> bool {
        self.no_device
    }

    /// The last sample was at the ADC's limit.
    pub fn clipped(&self) -> bool {
        self.clipped
    }

    pub fn show_oz(&self) -> bool {
        self.show_oz
    }

    /// Valid samples seen so far.
    pub fn samples(&self) -> u32 {
        self.count
    }

    pub fn last_raw(&self) -> i32 {
        self.last_raw
    }

    /// Averaging progress during tare and calibration: (done, of).
    pub fn progress(&self) -> (i32, i32) {
        (self.avg_n, self.cfg.avg_samples)
    }

    /// Filtered reading minus the zero, in counts.
    pub fn net_counts(&self) -> f64 {
        self.filt.mean() - self.offset
    }

    /// Filtered reading in grams, if calibrated.
    pub fn net_g(&self) -> Option<f64> {
        let f = self.factor as f64;
        (f != 0.0).then(|| self.net_counts() / f)
    }

    pub fn target_g(&self) -> Option<f64> {
        self.target_g
    }

    pub fn target_reached(&self) -> bool {
        // Half a display step of tolerance, so it fires as the reading shows the target.
        let half_step = 0.5 * libm::pow(10.0, -self.cfg.decimals as f64);
        matches!((self.target_g, self.net_g()), (Some(t), Some(g)) if g >= t - half_step)
    }

    /// The filtered reading has settled.
    pub fn is_stable(&self) -> bool {
        let f = fabs(self.factor as f64);
        let lim = if f != 0.0 { (f * 4.0 * libm::pow(10.0, -self.cfg.decimals as f64)).max(200.0) } else { 1000.0 };
        self.filt.is_full() && (self.filt.spread() as f64) < lim
    }

    /// Showing a reading (or a message over one) from a working ADC.
    pub fn is_weighing(&self) -> bool {
        matches!(self.mode, Mode::Weigh | Mode::Message) && !self.no_device
    }

    /// Overload, or the target weight is reached.
    pub fn alert(&self) -> bool {
        self.clipped || self.target_reached()
    }

    // ---- Input

    /// One ADC sample, or `None` if the ADC did not answer. Returns the new
    /// factor (counts per gram) when a calibration has just finished; the
    /// caller saves it and shows [`Msg::Saved`] or [`Msg::NotSaved`].
    pub fn on_sample(&mut self, s: Option<i32>, now_ms: u64) -> Option<f32> {
        let Some(raw) = s else {
            self.no_device = true;
            return None;
        };
        if self.no_device {
            self.no_device = false;
            self.filt.reset();
        }

        self.last_raw = raw;
        self.clipped = raw >= self.cfg.raw_max || raw <= self.cfg.raw_min;
        let v = self.filt.despike(raw);
        let jump = self.jump_threshold();
        self.filt.push(v, jump);
        if self.mode == Mode::Weigh {
            self.zero_track();
        }
        self.count += 1;

        // The ADC's first conversions after power-up are off, so the
        // power-on tare skips a few samples.
        if self.mode == Mode::Tare && self.boot_skip > 0 {
            self.boot_skip -= 1;
            return None;
        }

        if !matches!(self.mode, Mode::Tare | Mode::CalEmptyAvg | Mode::CalLoadAvg) {
            return None;
        }
        self.avg_sum += v as i64;
        self.avg_n += 1;
        if self.avg_n < self.cfg.avg_samples {
            return None;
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
                let f = (avg - self.cal_empty) as f32 / self.cfg.cal_mass_g as f32;
                info!("calibration: empty {}, loaded {}, {:.2} counts/g", self.cal_empty, avg, f);
                if f.abs() < 1.0 {
                    self.show_message(Msg::CalFailed, now_ms); // no load seen
                } else {
                    self.factor = f;
                    self.offset = self.cal_empty as f64;
                    self.filt.reset();
                    self.mode = Mode::Weigh;
                    return Some(f);
                }
            }
        }
        None
    }

    /// Ends a message whose time is up. Call regularly.
    pub fn tick(&mut self, now_ms: u64) {
        if self.mode == Mode::Message && now_ms >= self.msg_until {
            self.mode = Mode::Weigh;
        }
    }

    pub fn show_message(&mut self, msg: Msg, now_ms: u64) {
        self.msg = msg;
        self.msg_until = now_ms + self.cfg.message_ms;
        self.mode = Mode::Message;
    }

    /// Zero on the current load. Only while weighing.
    pub fn tare(&mut self) {
        if self.mode == Mode::Weigh {
            self.start_avg(Mode::Tare);
        }
    }

    /// Grams / ounces. Only while weighing.
    pub fn toggle_unit(&mut self) {
        if self.mode == Mode::Weigh {
            self.show_oz = !self.show_oz;
        }
    }

    /// Step 1 of calibration: ask for an empty platform. Only while weighing.
    pub fn start_calibration(&mut self) {
        if self.mode == Mode::Weigh {
            self.mode = Mode::CalEmpty;
        }
    }

    /// The user confirms the current calibration step.
    pub fn cal_next(&mut self) {
        match self.mode {
            Mode::CalEmpty => self.start_avg(Mode::CalEmptyAvg),
            Mode::CalLoad => self.start_avg(Mode::CalLoadAvg),
            _ => {}
        }
    }

    /// Abandons a calibration in progress.
    pub fn cancel(&mut self, now_ms: u64) {
        if matches!(self.mode, Mode::CalEmpty | Mode::CalLoad | Mode::CalEmptyAvg | Mode::CalLoadAvg) {
            self.show_message(Msg::Cancelled, now_ms);
        }
    }

    /// Sets the target to the current load, or clears it. Only while weighing.
    pub fn toggle_target(&mut self, now_ms: u64) {
        if self.mode != Mode::Weigh {
            return;
        }
        if self.target_g.take().is_some() {
            info!("target cleared");
            self.show_message(Msg::TargetOff, now_ms);
            return;
        }
        match self.net_g() {
            Some(g) if g >= 1.0 && !self.clipped => {
                self.target_g = Some(g);
                info!("target {g:.1} g");
                self.show_message(Msg::TargetSet, now_ms);
            }
            Some(_) => self.show_message(Msg::LoadFirst, now_ms),
            None => self.show_message(Msg::Calibrate, now_ms),
        }
    }

    // ---- Internals

    fn start_avg(&mut self, m: Mode) {
        self.mode = m;
        self.avg_n = 0;
        self.avg_sum = 0;
    }

    fn jump_threshold(&self) -> f64 {
        let f = self.factor as f64;
        if f != 0.0 { (fabs(f) * 2.0).max(500.0) } else { 5000.0 } // ~2 g
    }

    /// Auto-zero tracking: while stable and within `zero_track_mg` of zero,
    /// pull the zero toward the reading, at most 0.5 g/s. Real loads are
    /// left alone.
    fn zero_track(&mut self) {
        const GAIN: f64 = 0.2;
        const MAX_G_PER_S: f64 = 0.5;
        let f = self.factor as f64;
        if f == 0.0 || self.clipped || !self.is_stable() {
            return;
        }
        let net = self.net_counts();
        if fabs(net / f) * 1000.0 > self.cfg.zero_track_mg {
            return;
        }
        let max = fabs(f) * MAX_G_PER_S / 10.0; // ~10 samples/s
        self.offset += (net * GAIN).clamp(-max, max);
    }
}

#[cfg(test)]
mod tests;
