//! Shared text helpers: decimal and hexadecimal parts, and serde through a type's one spelling.

use snafu::ResultExt;

use crate::error::{IdentitySnafu, Result, invalid};

/// Parses u64 text (decimal, no sign, no leading zero except for `0`).
pub(crate) fn parse_u64(what: &'static str, text: &str) -> Result<u64> {
    agentrun_identity::parse_u64_text(what, text).context(IdentitySnafu { what })
}

/// Parses u32 text with the u64 text rules.
pub(crate) fn parse_u32(what: &'static str, text: &str) -> Result<u32> {
    let value = parse_u64(what, text)?;
    u32::try_from(value).or_else(|_| invalid(what, "the value does not fit 32 bits"))
}

/// Parses exactly `2 * N` lower-case hexadecimal digits.
pub(crate) fn parse_hex<const N: usize>(what: &'static str, text: &str) -> Result<[u8; N]> {
    if text.len() != 2 * N {
        return invalid(what, "a digest has another length");
    }
    if !text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return invalid(what, "a digest holds a character other than 0-9 and a-f");
    }
    let mut out = [0u8; N];
    hex::decode_to_slice(text, &mut out)
        .or_else(|_| invalid(what, "a digest holds a character other than 0-9 and a-f"))?;
    Ok(out)
}

/// Implements serde for a type through its `Display` and `parse`, so its one spelling is the only
/// one a decoder accepts.
macro_rules! text_serde {
    ($name:ident) => {
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
                $name::parse(&text).map_err(serde::de::Error::custom)
            }
        }
    };
}

pub(crate) use text_serde;
