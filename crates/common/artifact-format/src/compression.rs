//! How an object's data is compressed, by its name: `lz4`, `zstd:N` or `none`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{FormatError, Result, invalid};

/// The compression of a disk layer's or a memory generation's data, spelled `lz4`, `zstd:N`
/// (N from 1 to 22) or `none`. Each has one spelling: a text that names one in another way is
/// refused, so where the text is part of a key, one compression is one key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Compression {
    /// A ZFile of LZ4 blocks, each with its CRC32C: a disk layer's default.
    #[default]
    Lz4,
    /// A ZFile of zstd blocks at a level from 1 to 22, each with its CRC32C.
    Zstd(u8),
    /// As it is.
    None,
}

impl Compression {
    /// A memory generation's default: zstd at level 1.
    pub const MEMORY_DEFAULT: Compression = Compression::Zstd(1);

    /// A memory generation's default, for a record that names none.
    pub const fn memory_default() -> Compression {
        Compression::MEMORY_DEFAULT
    }

    /// Parses the one spelling of a compression.
    pub fn parse(text: &str) -> Result<Self> {
        let named = match text {
            "lz4" => Some(Compression::Lz4),
            "none" => Some(Compression::None),
            other => (other.strip_prefix("zstd:"))
                .and_then(|level| level.parse().ok())
                .filter(|level| (1..=22).contains(level))
                .map(Compression::Zstd),
        };
        match named {
            Some(compression) if compression.to_string() == text => Ok(compression),
            _ => invalid(
                "a compression",
                format!("`{text}` is none of `lz4`, `zstd:N` (N from 1 to 22) and `none`"),
            ),
        }
    }
}

impl fmt::Display for Compression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Compression::Lz4 => f.write_str("lz4"),
            Compression::Zstd(level) => write!(f, "zstd:{level}"),
            Compression::None => f.write_str("none"),
        }
    }
}

impl FromStr for Compression {
    type Err = FormatError;

    fn from_str(text: &str) -> Result<Self> {
        Compression::parse(text)
    }
}

impl TryFrom<String> for Compression {
    type Error = FormatError;

    fn try_from(text: String) -> Result<Self> {
        Compression::parse(&text)
    }
}

impl From<Compression> for String {
    fn from(compression: Compression) -> String {
        compression.to_string()
    }
}

#[cfg(test)]
#[path = "compression.test.rs"]
mod tests;
