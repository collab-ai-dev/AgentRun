//! The forwarded metadata the public ingress seals and owner ingress opens.
//!
//! The proxy and every owner share one 32-byte key. The proxy writes four headers, each exactly
//! once: the client address, the scheme, the issue time in decimal Unix seconds, and the
//! signature, the unpadded base64url of an HMAC-SHA256 over ten fields in this order, each as an
//! 8-byte big-endian length then its bytes, with no separator:
//!
//! 1. the version tag `agentrun-forwarded-v1`;
//! 2. the issue time, as decimal text;
//! 3. the client address;
//! 4. the scheme, `http` or `https`;
//! 5. the sandbox ID;
//! 6. the port, in decimal;
//! 7. the method;
//! 8. the path and query as forwarded (after `cap` is removed);
//! 9. the `Host` header's value, or empty;
//! 10. the ticket the proxy verified.
//!
//! The owner refuses a set whose time is more than the bound from its own clock in either
//! direction, or whose signature is wrong.

use std::any::Any;
use std::fmt;

use agentrun_error::{
    DataPlaneCode, ErrorExt, HttpStatus, PublicCode, StatusCode, stack_trace_debug,
};
use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use snafu::{Location, OptionExt, Snafu, ensure};
use subtle::ConstantTimeEq;

use crate::error::{ForwardingKeysSnafu, InvalidForwardingKeySnafu, KeyError};
use crate::text::{B64U_32_LEN, Decimal, decode_32, encode_32, parse_decimal};

/// The header of the client address.
pub const FORWARDED_FOR_HEADER: &str = "x-agentrun-forwarded-for";

/// The query parameter in which a client may give its ticket. The public ingress takes it out.
pub const CAP_QUERY: &str = "cap";

/// The header of the scheme.
pub const FORWARDED_PROTO_HEADER: &str = "x-agentrun-forwarded-proto";

/// The header of the issue time.
pub const FORWARDED_AT_HEADER: &str = "x-agentrun-forwarded-at";

/// The header of the signature.
pub const FORWARDED_SIGNATURE_HEADER: &str = "x-agentrun-forwarded-signature";

/// The first field of every signature's input.
pub const FORWARDED_VERSION_TAG: &str = "agentrun-forwarded-v1";

/// How far a set's time may be from the owner's clock unless configured otherwise, in seconds.
pub const DEFAULT_FORWARDED_MAX_AGE_SECS: u32 = 30;

/// A refusal of forwarded metadata. Every one is answered `invalid_ingress_request`: the request
/// did not come, as it is, from a public ingress that holds the key.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum ForwardedError {
    #[snafu(display("the forwarded {field} is malformed"))]
    Malformed {
        field: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the forwarded metadata was issued at {at}, more than {max_age_secs} s from now ({now})"
    ))]
    OutOfTime {
        at: i64,
        now: i64,
        max_age_secs: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the forwarded metadata's signature does not verify"))]
    BadMac {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ForwardedError {
    /// The data-plane code owner ingress answers this refusal with.
    pub const fn data_plane_code(&self) -> DataPlaneCode {
        DataPlaneCode::InvalidIngressRequest
    }
}

impl ErrorExt for ForwardedError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    }

    fn http_status(&self) -> HttpStatus {
        self.data_plane_code().status()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The key the proxy and every owner share. It is kept keyed, so each signature costs only the
/// fields' own hashing.
#[derive(Clone)]
pub struct ForwardingKey {
    keyed: Hmac<Sha256>,
}

impl ForwardingKey {
    /// The key of these 32 bytes.
    pub fn new(key: &[u8; 32]) -> Self {
        // A key shorter than the hash's block is zero-padded to the block by HMAC itself, so the
        // padded block is the same key.
        let mut block = [0u8; 64];
        block[..32].copy_from_slice(key);
        ForwardingKey {
            keyed: <Hmac<Sha256> as KeyInit>::new(&block.into()),
        }
    }

    /// The key of the text of a key file: 32 bytes as unpadded base64url, any surrounding
    /// whitespace ignored.
    pub fn from_key_text(text: &str) -> Result<Self, KeyError> {
        let key = decode_32(text.trim().as_bytes()).context(InvalidForwardingKeySnafu)?;
        Ok(ForwardingKey::new(&key))
    }
}

impl fmt::Debug for ForwardingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForwardingKey(..)")
    }
}

/// Which key of an owner's file sealed a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SealedBy {
    /// The first key, or the only one.
    First,
    /// The second key: a proxy has not changed to the first one yet.
    Second,
}

/// The keys an owner opens forwarded metadata with, the newer one first. Both are valid while a
/// cell changes its key: the owners take the new one first, then each proxy, and the old one goes
/// when nothing is sealed with it any more.
#[derive(Clone, Debug)]
pub struct ForwardingKeys {
    first: ForwardingKey,
    second: Option<ForwardingKey>,
}

impl ForwardingKeys {
    /// The keys of a key file's text: one or two lines, each 32 bytes as unpadded base64url. Blank
    /// lines are ignored; the same key twice is refused, for one of them is a mistake.
    pub fn from_key_text(text: &str) -> Result<Self, KeyError> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let first = lines.next().context(ForwardingKeysSnafu {
            found: "the file is empty",
        })?;
        let second = lines.next();
        ensure!(
            lines.next().is_none(),
            ForwardingKeysSnafu {
                found: "the file has more than two lines"
            }
        );
        ensure!(
            second != Some(first),
            ForwardingKeysSnafu {
                found: "both lines are the same key"
            }
        );
        Ok(ForwardingKeys {
            first: ForwardingKey::from_key_text(first)?,
            second: second.map(ForwardingKey::from_key_text).transpose()?,
        })
    }
}

/// The one key of a cell that is not changing it.
impl From<ForwardingKey> for ForwardingKeys {
    fn from(key: ForwardingKey) -> Self {
        ForwardingKeys {
            first: key,
            second: None,
        }
    }
}

/// The scheme the client used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForwardedScheme {
    Http,
    Https,
}

impl ForwardedScheme {
    /// The scheme of a header's text: exactly `http` or `https`.
    pub fn parse(text: &str) -> Result<Self, ForwardedError> {
        match text {
            "http" => Ok(ForwardedScheme::Http),
            "https" => Ok(ForwardedScheme::Https),
            _ => MalformedSnafu { field: "scheme" }.fail(),
        }
    }

    /// The scheme's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ForwardedScheme::Http => "http",
            ForwardedScheme::Https => "https",
        }
    }
}

impl fmt::Display for ForwardedScheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The text of a signature: 43 characters of unpadded base64url, held inline.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ForwardedSignature([u8; B64U_32_LEN]);

impl ForwardedSignature {
    /// The signature as header text.
    pub fn as_str(&self) -> &str {
        // Only base64url characters are ever stored.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for ForwardedSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for ForwardedSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ForwardedSignature({})", self.as_str())
    }
}

/// The ten signed fields of one forwarded request, borrowed from the request.
#[derive(Clone, Copy)]
pub struct ForwardedMetadata<'a> {
    /// The issue time, Unix seconds.
    pub at: i64,
    /// The client address, as the proxy writes it.
    pub client: &'a str,
    /// The scheme the client used.
    pub scheme: ForwardedScheme,
    /// The sandbox ID's text, as the route names it.
    pub sandbox_id: &'a str,
    /// The port.
    pub port: u16,
    /// The method.
    pub method: &'a str,
    /// The path and query as forwarded, after `cap` is removed.
    pub path: &'a str,
    /// The `Host` header's value, empty when the request has none.
    pub host: &'a str,
    /// The ticket the proxy verified.
    pub ticket: &'a str,
}

impl ForwardedMetadata<'_> {
    /// The issue time of a header's text: decimal digits with no sign and no leading zero.
    pub fn parse_at(text: &str) -> Result<i64, ForwardedError> {
        parse_decimal(text.as_bytes()).context(MalformedSnafu {
            field: "issue time",
        })
    }

    /// The HMAC-SHA256 over the ten fields.
    pub fn mac(&self, key: &ForwardingKey) -> [u8; 32] {
        let at = Decimal::new(self.at);
        let port = Decimal::new(i64::from(self.port));
        let fields: [&[u8]; 10] = [
            FORWARDED_VERSION_TAG.as_bytes(),
            at.as_bytes(),
            self.client.as_bytes(),
            self.scheme.as_str().as_bytes(),
            self.sandbox_id.as_bytes(),
            port.as_bytes(),
            self.method.as_bytes(),
            self.path.as_bytes(),
            self.host.as_bytes(),
            self.ticket.as_bytes(),
        ];
        let mut mac = key.keyed.clone();
        for field in fields {
            mac.update(&(field.len() as u64).to_be_bytes());
            mac.update(field);
        }
        mac.finalize().into_bytes().into()
    }

    /// The signature header's text.
    pub fn sign(&self, key: &ForwardingKey) -> ForwardedSignature {
        ForwardedSignature(encode_32(&self.mac(key)))
    }

    /// Whether `signature` (the header's text) seals these fields under one of `keys`, with the time
    /// within `max_age_secs` of `now` in either direction, and under which.
    pub fn verify(
        &self,
        keys: &ForwardingKeys,
        signature: &str,
        now: i64,
        max_age_secs: u32,
    ) -> Result<SealedBy, ForwardedError> {
        ensure!(
            now.abs_diff(self.at) <= u64::from(max_age_secs),
            OutOfTimeSnafu {
                at: self.at,
                now,
                max_age_secs,
            }
        );
        let presented =
            decode_32(signature.as_bytes()).context(MalformedSnafu { field: "signature" })?;
        let sealed = |key: &ForwardingKey| bool::from(self.mac(key).ct_eq(&presented));
        if sealed(&keys.first) {
            return Ok(SealedBy::First);
        }
        ensure!(keys.second.as_ref().is_some_and(sealed), BadMacSnafu);
        Ok(SealedBy::Second)
    }
}

impl fmt::Debug for ForwardedMetadata<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The ticket is a credential and never prints.
        f.debug_struct("ForwardedMetadata")
            .field("at", &self.at)
            .field("client", &self.client)
            .field("scheme", &self.scheme)
            .field("sandbox_id", &self.sandbox_id)
            .field("port", &self.port)
            .field("method", &self.method)
            .field("path", &self.path)
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "forwarded.test.rs"]
mod tests;
