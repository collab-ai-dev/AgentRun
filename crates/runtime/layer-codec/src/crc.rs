//! CRC32C in upstream OverlayBD's raw form.

/// The seed of a ZFile block's and frame's CRC32C.
pub const BLOCK_SALT: u32 = 100_007;

/// CRC32C (Castagnoli) started from `seed` as its internal state, with no final complement.
/// The standard CRC32C of `data` is `!crc32c_raw(!0, data)`.
pub fn crc32c_raw(seed: u32, data: &[u8]) -> u32 {
    // `crc32c_append` complements its argument into the state and the state into its answer.
    !crc32c::crc32c_append(!seed, data)
}

#[cfg(test)]
#[path = "crc.test.rs"]
mod tests;
