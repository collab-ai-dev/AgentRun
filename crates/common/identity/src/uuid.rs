//! UUIDs in their one spelling: 32 lower-case hexadecimal digits, no hyphens.

use std::fmt;
use std::str::FromStr;

use crate::error::{Refusal, Result, refuse};

/// 16 bytes in the RFC 9562 layout.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Uuid([u8; 16]);

impl Uuid {
    /// The UUID of these bytes.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Uuid(bytes)
    }

    /// The UUID's 16 bytes, big-endian.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// The version nibble (byte 6, high four bits).
    pub const fn version(&self) -> u8 {
        self.0[6] >> 4
    }

    /// A random UUIDv7 with the current time as its hint.
    pub fn now_v7() -> Self {
        Uuid(*uuid::Uuid::now_v7().as_bytes())
    }

    /// The time hint of a UUIDv7 layout, in Unix milliseconds. A time hint orders identities
    /// and keeps store keys local; no admission, retention, fencing or lateness decision reads
    /// it. Bytes with the version nibble alone are another layout, whose first bytes are no time.
    pub fn time_hint_ms(&self) -> Option<u64> {
        const VARIANT: u8 = 0b10;
        if self.version() != 7 || self.0[8] >> 6 != VARIANT {
            return None;
        }
        let mut t = [0u8; 8];
        t[2..8].copy_from_slice(&self.0[0..6]);
        Some(u64::from_be_bytes(t))
    }

    /// Parses UUID text, refusing hyphens, braces and upper case.
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_kind("UUID", text)
    }

    pub(crate) fn parse_kind(kind: &'static str, text: &str) -> Result<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 32 {
            return refuse(kind, Refusal::InvalidLength);
        }
        let mut out = [0u8; 16];
        for (i, pair) in bytes.chunks_exact(2).enumerate() {
            let (Some(hi), Some(lo)) = (hex_digit(pair[0]), hex_digit(pair[1])) else {
                return refuse(kind, Refusal::InvalidCharacter);
            };
            out[i] = (hi << 4) | lo;
        }
        Ok(Uuid(out))
    }
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Uuid {
    type Err = crate::IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        Uuid::parse(text)
    }
}

/// Defines an identity that is a UUID in UUID text, with an optional required version.
macro_rules! uuid_identity {
    ($(#[$meta:meta])* $name:ident, $kind:literal, $version:expr) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(crate::uuid::Uuid);

        impl $name {
            /// The identity of this UUID. The caller vouches for the UUID's version.
            pub const fn from_uuid(uuid: crate::uuid::Uuid) -> Self {
                $name(uuid)
            }

            /// The UUID.
            pub const fn uuid(&self) -> crate::uuid::Uuid {
                self.0
            }

            /// The UUID's 16 bytes.
            pub const fn as_bytes(&self) -> &[u8; 16] {
                self.0.as_bytes()
            }

            /// Parses the identity's UUID text.
            pub fn parse(text: &str) -> crate::error::Result<Self> {
                let uuid = crate::uuid::Uuid::parse_kind($kind, text)?;
                let required: Option<u8> = $version;
                if let Some(version) = required
                    && uuid.version() != version
                {
                    return crate::error::refuse($kind, crate::error::Refusal::InvalidVersion);
                }
                Ok($name(uuid))
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::IdentityError;

            fn from_str(text: &str) -> crate::error::Result<Self> {
                $name::parse(text)
            }
        }

        crate::uuid::text_serde!($name);
    };
}

pub(crate) use uuid_identity;

/// Implements serde for a type through its `Display` and `parse`, so its one spelling is the
/// only one a decoder accepts.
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

text_serde!(Uuid);

#[cfg(test)]
#[path = "uuid.test.rs"]
mod tests;
