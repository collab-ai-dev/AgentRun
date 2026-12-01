//! The container ID: 1 to 1,024 bytes of `[A-Za-z0-9_+.-]`, not `.` or `..`, so that no ID names a
//! path outside the state directory.

use crate::error::{Error, usage};

/// The longest ID, in bytes.
pub const MAX_ID: usize = 1024;

/// Checks a container ID; a bad one is a usage error.
pub fn check_id(id: &str) -> Result<(), Error> {
    if is_valid_id(id) {
        Ok(())
    } else {
        Err(usage(format!("invalid container id \"{id}\"")))
    }
}

/// Whether `id` is a container ID.
pub fn is_valid_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len())
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
}

#[cfg(test)]
#[path = "id.test.rs"]
mod tests;
