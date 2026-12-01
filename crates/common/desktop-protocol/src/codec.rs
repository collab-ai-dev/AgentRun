//! What every JSON frame shares: a size bound before parsing, a strict parse (unknown fields and
//! duplicate fields refused), the frame's own bounds after it, and lowercase hexadecimal.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use snafu::{ResultExt, ensure};

use crate::error::{JsonSnafu, MalformedSnafu, Result, TooLargeSnafu};

/// The checks a frame's type makes beyond what its JSON shape says.
pub(crate) trait Bounded {
    /// Checks the frame's bounds.
    fn check(&self) -> Result<()>;
}

/// A field that must be present and may be `null`: serde would otherwise take a missing
/// `Option` as `None`.
pub(crate) fn required<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

/// Decodes `bytes` as `T` of at most `limit` bytes and checks its bounds.
pub(crate) fn decode<T: DeserializeOwned + Bounded>(
    what: &'static str,
    bytes: &[u8],
    limit: usize,
) -> Result<T> {
    ensure!(
        bytes.len() <= limit,
        TooLargeSnafu {
            what,
            limit,
            actual: bytes.len(),
        }
    );
    let value: T = serde_json::from_slice(bytes).context(JsonSnafu { what })?;
    value.check()?;
    Ok(value)
}

/// Checks `value`'s bounds and encodes it as at most `limit` bytes of JSON.
pub(crate) fn encode<T: Serialize + Bounded>(
    what: &'static str,
    value: &T,
    limit: usize,
) -> Result<Vec<u8>> {
    value.check()?;
    let bytes = serde_json::to_vec(value).context(JsonSnafu { what })?;
    ensure!(
        bytes.len() <= limit,
        TooLargeSnafu {
            what,
            limit,
            actual: bytes.len(),
        }
    );
    Ok(bytes)
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// The lowercase hexadecimal text of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

/// The value of one lowercase hexadecimal digit.
fn nibble(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

/// Whether `text` is exactly `len` lowercase hexadecimal digits.
pub(crate) fn is_lower_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|byte| nibble(byte).is_some())
}

/// The `N` bytes that `text`, `2 * N` lowercase hexadecimal digits, spells.
pub(crate) fn parse_hex<const N: usize>(what: &'static str, text: &str) -> Result<[u8; N]> {
    let digits = text.as_bytes();
    ensure!(
        digits.len() == 2 * N,
        MalformedSnafu {
            what,
            reason: format!("it is {} characters, not {}", digits.len(), 2 * N),
        }
    );
    let mut out = [0u8; N];
    for (slot, pair) in out.iter_mut().zip(digits.chunks_exact(2)) {
        match (nibble(pair[0]), nibble(pair[1])) {
            (Some(high), Some(low)) => *slot = (high << 4) | low,
            _ => {
                return MalformedSnafu {
                    what,
                    reason: "it is not lowercase hexadecimal".to_string(),
                }
                .fail();
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "codec.test.rs"]
mod tests;
