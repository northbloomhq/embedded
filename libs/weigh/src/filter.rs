//! A 3-sample median drops single-sample spikes, then a moving average of `N`
//! smooths. A large step clears the average so the reading follows a new load
//! at once.

use libm::fabs;

pub struct Filter<const N: usize> {
    med: [i32; 3],
    med_n: usize,
    ring: [i32; N],
    n: usize,
    i: usize,
}

fn median3(mut a: i32, mut b: i32, c: i32) -> i32 {
    if a > b {
        core::mem::swap(&mut a, &mut b);
    }
    if b > c {
        b = c;
    }
    a.max(b)
}

impl<const N: usize> Filter<N> {
    pub const fn new() -> Self {
        Self { med: [0; 3], med_n: 0, ring: [0; N], n: 0, i: 0 }
    }

    pub fn reset(&mut self) {
        self.med_n = 0;
        self.n = 0;
        self.i = 0;
    }

    /// Samples in the average, up to `N`.
    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn is_full(&self) -> bool {
        self.n == N
    }

    /// Median of the last three raw samples (the sample itself until there are three).
    pub fn despike(&mut self, raw: i32) -> i32 {
        self.med[self.med_n % 3] = raw;
        self.med_n += 1;
        if self.med_n < 3 { raw } else { median3(self.med[0], self.med[1], self.med[2]) }
    }

    pub fn mean(&self) -> f64 {
        if self.n == 0 {
            return 0.0;
        }
        let sum: i64 = self.ring[..self.n].iter().map(|&v| v as i64).sum();
        sum as f64 / self.n as f64
    }

    /// Max minus min of the samples in the average.
    pub fn spread(&self) -> i32 {
        let r = &self.ring[..self.n];
        match (r.iter().min(), r.iter().max()) {
            (Some(lo), Some(hi)) => hi - lo,
            _ => 0,
        }
    }

    /// Adds `v`; first empties the average if `v` is more than `jump` from it.
    pub fn push(&mut self, v: i32, jump: f64) {
        if self.n > 0 && fabs(v as f64 - self.mean()) > jump {
            self.n = 0;
            self.i = 0;
        }
        self.ring[self.i] = v;
        self.i = (self.i + 1) % N;
        if self.n < N {
            self.n += 1;
        }
    }
}

impl<const N: usize> Default for Filter<N> {
    fn default() -> Self {
        Self::new()
    }
}
