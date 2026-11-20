//! The scale's settings as one small record with a magic and a checksum, at
//! a fixed offset in flash. Written against `embedded-storage`, so finding
//! the offset (a partition, a sector) is the firmware's job.
//!
//! Layout, little-endian, 24 bytes:
//!
//! | Offset | What |
//! |---|---|
//! | 0 | magic `0x3153_5154` ("TQS1") |
//! | 4 | calibration factor, `f32` counts per gram, 0 = not calibrated |
//! | 8 | level zero, three `f32` |
//! | 20 | FNV-1a of bytes 0..20 |
//!
//! `tqt-scale` and `tqt-lab` share it, so a calibration made with either
//! loads in the other.

#![no_std]

use embedded_storage::Storage;

const MAGIC: u32 = 0x3153_5154; // "TQS1"
const LEN: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Counts per gram; 0 = not calibrated.
    pub factor: f32,
    /// Normalised gravity vector that reads as level.
    pub level: [f32; 3],
}

impl Default for Settings {
    fn default() -> Self {
        Self { factor: 0.0, level: [0.0, 0.0, 1.0] }
    }
}

fn check(b: &[u8]) -> u32 {
    // FNV-1a
    b.iter().fold(0x811c_9dc5u32, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

impl Settings {
    pub fn to_bytes(&self) -> [u8; LEN] {
        let mut b = [0u8; LEN];
        b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        b[4..8].copy_from_slice(&self.factor.to_le_bytes());
        for (i, v) in self.level.iter().enumerate() {
            b[8 + 4 * i..12 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        let c = check(&b[..20]);
        b[20..24].copy_from_slice(&c.to_le_bytes());
        b
    }

    /// `None` unless the magic, the checksum and every number are good.
    pub fn from_bytes(b: &[u8; LEN]) -> Option<Self> {
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        if word(0) != MAGIC || word(20) != check(&b[..20]) {
            return None;
        }
        let f = |i: usize| f32::from_bits(word(i));
        let s = Settings { factor: f(4), level: [f(8), f(12), f(16)] };
        let ok = s.factor.is_finite() && s.level.iter().all(|v| v.is_finite());
        ok.then_some(s)
    }
}

/// The record at `offset` in `flash`.
pub struct Store<F> {
    flash: F,
    offset: u32,
}

impl<F: Storage> Store<F> {
    pub fn new(flash: F, offset: u32) -> Self {
        Self { flash, offset }
    }

    pub fn load(&mut self) -> Option<Settings> {
        let mut b = [0u8; LEN];
        self.flash.read(self.offset, &mut b).ok()?;
        Settings::from_bytes(&b)
    }

    /// `Storage::write` erases as needed (read-modify-write of the sector).
    pub fn save(&mut self, s: &Settings) -> bool {
        self.flash.write(self.offset, &s.to_bytes()).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_fixed() {
        let s = Settings { factor: 1.5, level: [0.0, 0.0, 1.0] };
        let b = s.to_bytes();
        assert_eq!(b[0..4], [0x54, 0x51, 0x53, 0x31]); // "TQS1"
        assert_eq!(b[4..8], 1.5f32.to_le_bytes());
        assert_eq!(b[16..20], 1.0f32.to_le_bytes());
        assert_eq!(Settings::from_bytes(&b), Some(s));
    }

    #[test]
    fn rejects_damage() {
        let mut b = Settings::default().to_bytes();
        b[5] ^= 1;
        assert_eq!(Settings::from_bytes(&b), None);
        assert_eq!(Settings::from_bytes(&[0xFF; LEN]), None); // erased flash
    }
}
