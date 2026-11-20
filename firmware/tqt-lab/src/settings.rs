//! Settings kept in the first sector of the `nvs` partition, as the record
//! in `northbloom-settings`. Not ESP-IDF NVS format, so firmware that uses
//! real NVS on the same partition will not see these (and will overwrite them).
//!
//! `firmware/tqt-scale/src/settings.rs` is the same file: finding the partition
//! is esp-specific, so it stays out of `libs/`, and it is too small for a
//! crate of its own.

use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType, read_partition_table,
};
use esp_storage::FlashStorage;
pub use northbloom_settings::Settings;

pub type Store = northbloom_settings::Store<FlashStorage<'static>>;

/// The store at the start of the `nvs` partition, if the table has one.
pub fn open(mut flash: FlashStorage<'static>) -> Option<Store> {
    let mut pt = [0u8; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(&mut flash, &mut pt).ok()?;
    let part = table.find_partition(PartitionType::Data(DataPartitionSubType::Nvs)).ok()??;
    let offset = part.offset();
    Some(Store::new(flash, offset))
}
