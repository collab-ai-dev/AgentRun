//! The node's randomness, mixed into the kernel's generator on each resume: 32 bytes written to
//! `/dev/random`, from which XNU reseeds at once (`/dev/urandom` refuses writes).

use std::io::Write;
use std::path::Path;

use agentrun_guest_wire::AgentError;

/// The device a write reseeds the kernel's generator through.
pub const RANDOM_DEVICE: &str = "/dev/random";

/// The bytes of `text`: 64 lowercase hex digits.
pub fn parse(text: &str) -> Result<[u8; 32], AgentError> {
    let refuse = || agentrun_agent_core::invalid("the entropy is 64 lowercase hex digits");
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return Err(refuse());
    }
    let nibble = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0u8; 32];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks_exact(2)) {
        let (high, low) = nibble(pair[0]).zip(nibble(pair[1])).ok_or_else(refuse)?;
        *byte = high << 4 | low;
    }
    Ok(bytes)
}

/// Writes `bytes` to the generator's device.
pub fn mix(device: &Path, bytes: &[u8; 32]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).open(device)?;
    file.write_all(bytes)
}

#[cfg(test)]
#[path = "entropy.test.rs"]
mod tests;
