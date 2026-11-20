//! Bubble level: gravity low-passed from accelerometer samples, tilt measured
//! against a stored "level" vector.
//!
//! Hardware-free: feed it samples in g with [`Level::on_accel`]. The zero is
//! the caller's to keep: [`Level::set_zero`] returns the vector to store and
//! [`Level::new`] takes it back.

#![no_std]

use libm::{acosf, sqrtf};

/// A sensor axis, as seen from the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    NegX,
    NegY,
}

impl Axis {
    fn pick(self, v: [f32; 3]) -> f32 {
        match self {
            Axis::X => v[0],
            Axis::Y => v[1],
            Axis::NegX => -v[0],
            Axis::NegY => -v[1],
        }
    }
}

/// Which sensor axis moves the bubble along the screen's x (right) and y (down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Axes {
    pub x: Axis,
    pub y: Axis,
}

impl Axes {
    pub const IDENTITY: Self = Self { x: Axis::X, y: Axis::Y };
    /// The scale's mounting: the IMU board sits rotated 90 degrees, so its
    /// y runs along the screen's x and its x along the screen's y.
    pub const SWAPPED: Self = Self { x: Axis::Y, y: Axis::X };
}

impl Default for Axes {
    fn default() -> Self {
        Self::SWAPPED
    }
}

/// Tilt thresholds, in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Bands {
    /// Under this counts as level.
    pub ok_deg: f32,
    /// Under this counts as close.
    pub warn_deg: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Level,
    Close,
    Off,
}

impl Bands {
    pub fn grade(&self, tilt_deg: f32) -> Grade {
        if tilt_deg < self.ok_deg {
            Grade::Level
        } else if tilt_deg < self.warn_deg {
            Grade::Close
        } else {
            Grade::Off
        }
    }
}

pub struct Level {
    grav: [f32; 3], // low-passed, normalised
    valid: bool,
    reference: [f32; 3],
    axes: Axes,
}

impl Level {
    /// Low-pass weight of each new sample.
    const ALPHA: f32 = 0.1;

    /// `reference`: the normalised gravity vector that reads as level, as
    /// returned by [`set_zero`](Self::set_zero) (`[0, 0, 1]` = sensor flat).
    pub const fn new(reference: [f32; 3], axes: Axes) -> Self {
        Self { grav: [0.0; 3], valid: false, reference, axes }
    }

    /// One accelerometer sample in g. Samples whose magnitude is outside
    /// 0.5..1.5 g are dropped: the thing is being moved, not tilted.
    pub fn on_accel(&mut self, a: [f32; 3]) {
        let n = sqrtf(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
        if !(0.5..=1.5).contains(&n) {
            return;
        }
        for (g, a) in self.grav.iter_mut().zip(a) {
            let a = a / n;
            *g = if self.valid { *g + Self::ALPHA * (a - *g) } else { a };
        }
        self.valid = true;
    }

    /// Forget the gravity estimate, e.g. when the sensor goes away.
    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    /// Whether a sample has been seen since start or [`invalidate`](Self::invalidate).
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    pub fn gravity(&self) -> [f32; 3] {
        self.grav
    }

    pub fn reference(&self) -> [f32; 3] {
        self.reference
    }

    /// Angle between gravity and the reference. Meaningless until [`is_valid`](Self::is_valid).
    pub fn tilt_deg(&self) -> f32 {
        let (g, r) = (&self.grav, &self.reference);
        let n = sqrtf(g[0] * g[0] + g[1] * g[1] + g[2] * g[2]);
        let d = ((g[0] * r[0] + g[1] * r[1] + g[2] * r[2]) / n).min(1.0);
        acosf(d).to_degrees()
    }

    /// The tilt, if there is one to give.
    pub fn tilt(&self) -> Option<f32> {
        self.valid.then(|| self.tilt_deg())
    }

    /// Bubble offset in screen axes (x right, y down), in g (~rad).
    pub fn tilt_screen(&self) -> (f32, f32) {
        let d = [self.grav[0] - self.reference[0], self.grav[1] - self.reference[1], 0.0];
        (self.axes.x.pick(d), self.axes.y.pick(d))
    }

    /// Takes the current gravity as level and returns it for storing, or
    /// `None` if there is no estimate yet.
    pub fn set_zero(&mut self) -> Option<[f32; 3]> {
        self.valid.then(|| {
            self.reference = self.grav;
            self.reference
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilt_against_the_zero() {
        let mut l = Level::new([0.0, 0.0, 1.0], Axes::SWAPPED);
        assert_eq!(l.tilt(), None);
        let s = libm::sinf(2f32.to_radians());
        l.on_accel([s, 0.0, sqrtf(1.0 - s * s)]);
        assert!((l.tilt().unwrap() - 2.0).abs() < 0.01);
        // Sensor x tilt moves the bubble along the screen's y on this mount.
        let (x, y) = l.tilt_screen();
        assert!(x.abs() < 1e-6 && y > 0.0);
        let zero = l.set_zero().unwrap();
        assert!(l.tilt_deg() < 0.01);
        assert_eq!(Level::new(zero, Axes::SWAPPED).reference(), zero);
    }

    #[test]
    fn ignores_motion_and_forgets_on_loss() {
        let mut l = Level::new([0.0, 0.0, 1.0], Axes::IDENTITY);
        l.on_accel([0.0, 0.0, 2.0]); // being moved
        assert!(!l.is_valid());
        l.on_accel([0.0, 0.0, 1.0]);
        assert!(l.is_valid());
        l.invalidate();
        assert_eq!(l.set_zero(), None);
    }
}
