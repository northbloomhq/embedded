//! Settings kept in the first sector of the `nvs` partition as one small
//! record with a magic and checksum. Not ESP-IDF NVS format, so firmware that
//! uses real NVS on the same partition will not see these (and will overwrite them).

use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType, read_partition_table,
};
use esp_storage::FlashStorage;

const MAGIC: u32 = 0x3153_5154; // "TQS1"
const LEN: usize = 24;

#[derive(Clone, Copy)]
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

pub struct Store {
    flash: FlashStorage<'static>,
    offset: u32,
}

fn check(b: &[u8]) -> u32 {
    // FNV-1a
    b.iter().fold(0x811c_9dc5u32, |h, &x| (h ^ x as u32).wrapping_mul(0x0100_0193))
}

impl Store {
    pub fn new(mut flash: FlashStorage<'static>) -> Option<Self> {
        let mut pt = [0u8; PARTITION_TABLE_MAX_LEN];
        let table = read_partition_table(&mut flash, &mut pt).ok()?;
        let part = table.find_partition(PartitionType::Data(DataPartitionSubType::Nvs)).ok()??;
        let offset = part.offset();
        Some(Self { flash, offset })
    }

    pub fn load(&mut self) -> Option<Settings> {
        let mut b = [0u8; LEN];
        self.flash.read(self.offset, &mut b).ok()?;
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        if word(0) != MAGIC || word(20) != check(&b[..20]) {
            return None;
        }
        let f = |i: usize| f32::from_bits(word(i));
        let s = Settings { factor: f(4), level: [f(8), f(12), f(16)] };
        let ok = s.factor.is_finite() && s.level.iter().all(|v| v.is_finite());
        ok.then_some(s)
    }

    pub fn save(&mut self, s: &Settings) -> bool {
        let mut b = [0u8; LEN];
        b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        b[4..8].copy_from_slice(&s.factor.to_le_bytes());
        for (i, v) in s.level.iter().enumerate() {
            b[8 + 4 * i..12 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        let c = check(&b[..20]);
        b[20..24].copy_from_slice(&c.to_le_bytes());
        self.flash.write(self.offset, &b).is_ok()
    }
}
