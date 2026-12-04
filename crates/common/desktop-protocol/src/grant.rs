//! Grants and certificate pins: what a client saves before it opens a desktop, and what it checks
//! before it sends a credential.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use snafu::ensure;

use crate::codec::{hex, is_lower_hex, parse_hex};
use crate::error::{Error, MalformedSnafu, Result};
use crate::secret::Secret;

/// The ID of one desktop grant: 32 lowercase hexadecimal digits (128 bits).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GrantId(String);

impl GrantId {
    /// The digits of a grant ID.
    pub const DIGITS: usize = 32;

    /// Parses a grant ID.
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(
            is_lower_hex(text, Self::DIGITS),
            MalformedSnafu {
                what: "a grant ID",
                reason: "it is not 32 lowercase hexadecimal digits".to_string(),
            }
        );
        Ok(GrantId(text.to_string()))
    }

    /// The grant ID that `bytes`, drawn from a secure source by the caller, spell.
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        GrantId(hex(&bytes))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GrantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for GrantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GrantId({})", self.0)
    }
}

impl FromStr for GrantId {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        GrantId::parse(text)
    }
}

impl Serialize for GrantId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for GrantId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        GrantId::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A desktop account's password: `Aa1!` and 64 lowercase hexadecimal digits (256 bits), so that it
/// meets every complexity rule a Windows image may set. Never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct DesktopPassword(Secret);

impl DesktopPassword {
    /// What every password starts with.
    pub const PREFIX: &'static str = "Aa1!";

    /// Parses a password.
    pub fn parse(text: &str) -> Result<Self> {
        let valid = text
            .strip_prefix(Self::PREFIX)
            .is_some_and(|digits| is_lower_hex(digits, 64));
        ensure!(
            valid,
            MalformedSnafu {
                what: "a desktop password",
                reason: "it is not `Aa1!` and 64 lowercase hexadecimal digits".to_string(),
            }
        );
        Ok(DesktopPassword(Secret::new(text)))
    }

    /// The password that `entropy`, drawn from a secure source by the caller, spells.
    pub fn from_entropy(entropy: [u8; 32]) -> Self {
        let mut text = String::with_capacity(68);
        text.push_str(Self::PREFIX);
        text.push_str(&hex(&entropy));
        DesktopPassword(Secret::new(text))
    }

    /// The password's text, for the one place that sends it.
    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

impl fmt::Debug for DesktopPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DesktopPassword(<redacted>)")
    }
}

impl Serialize for DesktopPassword {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DesktopPassword {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Secret::deserialize(deserializer)?;
        DesktopPassword::parse(text.expose()).map_err(serde::de::Error::custom)
    }
}

/// A desktop login for one sandbox. The client saves it before it asks for setup, and a retry
/// reuses it; one grant owns one local desktop account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopGrant {
    /// The sandbox the grant is for.
    pub sandbox_id: String,
    /// The grant's ID.
    pub grant_id: GrantId,
    /// The account's password; a secret, never logged.
    pub password: DesktopPassword,
}

/// The SHA-256 of a desktop listener's TLS certificate (its DER bytes), which every client checks
/// before it sends a credential. Its text is 64 lowercase hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CertificatePin([u8; 32]);

impl CertificatePin {
    /// Parses a pin's text.
    pub fn parse(text: &str) -> Result<Self> {
        parse_hex::<32>("a certificate SHA-256", text).map(CertificatePin)
    }

    /// The pin of the certificate whose DER bytes are `der`.
    pub fn of_certificate(der: &[u8]) -> Self {
        CertificatePin(Sha256::digest(der).into())
    }

    /// Whether `der` is the pinned certificate.
    pub fn matches(&self, der: &[u8]) -> bool {
        *self == CertificatePin::of_certificate(der)
    }

    /// The digest.
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The pin's text.
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }
}

impl From<[u8; 32]> for CertificatePin {
    fn from(digest: [u8; 32]) -> Self {
        CertificatePin(digest)
    }
}

impl fmt::Display for CertificatePin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for CertificatePin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CertificatePin({})", self.to_hex())
    }
}

impl FromStr for CertificatePin {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        CertificatePin::parse(text)
    }
}

impl Serialize for CertificatePin {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for CertificatePin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        CertificatePin::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "grant.test.rs"]
mod tests;
