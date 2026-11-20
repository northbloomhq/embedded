//! A 3-sample median drops single-sample spikes, then a moving average smooths.
//! A large step clears the average so the reading follows a new load at once.

use libm::fabs;

use crate::config::FILTER_LEN;

pub struct Filter {
    med: [i32; 3],
    med_n: usize,
    ring: [i32; FILTER_LEN],
    pub n: usize,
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

impl Filter {
    pub const fn new() -> Self {
        Self { med: [0; 3], med_n: 0, ring: [0; FILTER_LEN], n: 0, i: 0 }
    }

    pub fn reset(&mut self) {
        self.med_n = 0;
        self.n = 0;
        self.i = 0;
    }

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

    pub fn spread(&self) -> i32 {
        let r = &self.ring[..self.n];
        match (r.iter().min(), r.iter().max()) {
            (Some(lo), Some(hi)) => hi - lo,
            _ => 0,
        }
    }

    pub fn push(&mut self, v: i32, jump: f64) {
        if self.n > 0 && fabs(v as f64 - self.mean()) > jump {
            self.n = 0;
            self.i = 0;
        }
        self.ring[self.i] = v;
        self.i = (self.i + 1) % FILTER_LEN;
        if self.n < FILTER_LEN {
            self.n += 1;
        }
    }
}
