//! CRC32C (Castagnoli), as every format of the platform has it.
//!
//! One function for all: the kernel folds with carry-less multiplication where the CPU offers it,
//! chosen when the program runs, and its values are those of any other CRC32C.

use crc_fast::{CrcAlgorithm, Digest};

/// CRC32C of `data` in its standard form: chunk records, bitmaps.
pub fn crc32c(data: &[u8]) -> u32 {
    crc_fast::crc32_iscsi(data)
}

/// The standard CRC32C of what has the standard CRC32C `crc`, followed by `data`.
pub fn crc32c_append(crc: u32, data: &[u8]) -> u32 {
    !crc32c_raw(!crc, data)
}

/// CRC32C started from `seed` as its internal state, with no final complement: the form of the
/// layer formats. The standard CRC32C of `data` is `!crc32c_raw(!0, data)`.
pub fn crc32c_raw(seed: u32, data: &[u8]) -> u32 {
    let mut digest = Digest::new_with_init_state(CrcAlgorithm::Crc32Iscsi, u64::from(seed));
    digest.update(data);
    // The state is 32 bits wide in the low half, and `finalize` complements it.
    !(digest.finalize() as u32)
}

#[cfg(test)]
#[path = "crc.test.rs"]
mod tests;
