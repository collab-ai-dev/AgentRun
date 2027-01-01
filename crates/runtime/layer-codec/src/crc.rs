//! CRC32C in upstream OverlayBD's raw form.

pub use agentrun_artifact_format::crc32c_raw;

/// The seed of a ZFile block's and frame's CRC32C.
pub const BLOCK_SALT: u32 = 100_007;
