//! Whether bytes are all zero.

/// What is compared with at once.
static ZEROS: [u8; 64 << 10] = [0; 64 << 10];

/// Whether every byte of `bytes` is zero. A comparison of two slices is the platform's own, which
/// takes many bytes at a step, where a loop that looks at each byte takes one.
pub fn is_zero(bytes: &[u8]) -> bool {
    bytes
        .chunks(ZEROS.len())
        .all(|part| ZEROS.get(..part.len()) == Some(part))
}

#[cfg(test)]
#[path = "zero.test.rs"]
mod tests;
