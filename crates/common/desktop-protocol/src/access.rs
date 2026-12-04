//! What a browser needs to open one desktop through the gateway: the gateway's access, carried in
//! the first frame, and the launch data the page receives in its URL fragment.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use snafu::ensure;

use crate::bounds::{MAX_FIRST_FRAME_BYTES, MAX_LAUNCH_FRAGMENT_BYTES};
use crate::codec::{self, Bounded};
use crate::error::{MalformedSnafu, Result, TooLargeSnafu};
use crate::grant::CertificatePin;
use crate::secret::Secret;

/// What the gateway needs to reach one desktop: the sandbox, its owner's data-plane endpoint, a
/// connect ticket for it, and the pin of the guest's RDP listener. It travels as JSON in the first
/// frame's `proxy_auth`, and holds a ticket: it is never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopProxyAccess {
    /// The sandbox.
    pub sandbox_id: String,
    /// Its owner's data-plane endpoint.
    pub data_plane_endpoint: String,
    /// A connect ticket for the sandbox; a secret.
    pub connect_ticket: Secret,
    /// The SHA-256 of the guest's RDP listener certificate.
    pub certificate_sha256: CertificatePin,
}

impl std::fmt::Debug for DesktopProxyAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopProxyAccess")
            .field("sandbox_id", &self.sandbox_id)
            .field("data_plane_endpoint", &self.data_plane_endpoint)
            .field("connect_ticket", &self.connect_ticket)
            .field("certificate_sha256", &self.certificate_sha256)
            .finish()
    }
}

impl Bounded for DesktopProxyAccess {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

const ACCESS: &str = "a desktop proxy access";

impl DesktopProxyAccess {
    /// Decodes an access from a first frame's `proxy_auth`.
    pub fn decode(text: &str) -> Result<Self> {
        codec::decode(ACCESS, text.as_bytes(), MAX_FIRST_FRAME_BYTES)
    }

    /// Encodes the access as a first frame's `proxy_auth`.
    pub fn encode(&self) -> Result<Secret> {
        let bytes = codec::encode(ACCESS, self, MAX_FIRST_FRAME_BYTES)?;
        // JSON is UTF-8.
        String::from_utf8(bytes).map(Secret::new).map_err(|_| {
            MalformedSnafu {
                what: ACCESS,
                reason: "its JSON is not UTF-8".to_string(),
            }
            .build()
        })
    }
}

/// What the gateway's page receives to open one desktop: the access, the RDP login, and when the
/// ticket expires (Unix seconds). It holds a ticket and a password: it is never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserDesktop {
    /// The gateway's access.
    pub access: DesktopProxyAccess,
    /// The RDP login.
    pub username: String,
    /// The RDP password; it stays in the browser's protocol client.
    pub password: Secret,
    /// When the connect ticket expires, in Unix seconds.
    pub ticket_expires_at: i64,
}

impl std::fmt::Debug for BrowserDesktop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserDesktop")
            .field("access", &self.access)
            .field("username", &self.username)
            .field("password", &self.password)
            .field("ticket_expires_at", &self.ticket_expires_at)
            .finish()
    }
}

impl Bounded for BrowserDesktop {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

const LAUNCH: &str = "a launch fragment";

impl BrowserDesktop {
    /// The URL fragment (without `#`) that carries this launch data to the page: unpadded
    /// base64url of its JSON.
    pub fn to_fragment(&self) -> Result<Secret> {
        let mut json = codec::encode(LAUNCH, self, MAX_LAUNCH_FRAGMENT_BYTES)?;
        let fragment = URL_SAFE_NO_PAD.encode(&json);
        json.fill(0);
        ensure!(
            fragment.len() <= MAX_LAUNCH_FRAGMENT_BYTES,
            TooLargeSnafu {
                what: LAUNCH,
                limit: MAX_LAUNCH_FRAGMENT_BYTES,
                actual: fragment.len(),
            }
        );
        Ok(Secret::new(fragment))
    }

    /// The launch data a URL fragment carries; a leading `#` is ignored.
    pub fn from_fragment(fragment: &str) -> Result<Self> {
        let fragment = fragment.strip_prefix('#').unwrap_or(fragment);
        ensure!(
            fragment.len() <= MAX_LAUNCH_FRAGMENT_BYTES,
            TooLargeSnafu {
                what: LAUNCH,
                limit: MAX_LAUNCH_FRAGMENT_BYTES,
                actual: fragment.len(),
            }
        );
        let mut json = URL_SAFE_NO_PAD.decode(fragment).map_err(|error| {
            MalformedSnafu {
                what: LAUNCH,
                reason: format!("it is not unpadded base64url: {error}"),
            }
            .build()
        })?;
        let decoded = codec::decode(LAUNCH, &json, MAX_LAUNCH_FRAGMENT_BYTES);
        json.fill(0);
        decoded
    }

    /// Whether the ticket has expired at `now` (Unix seconds).
    pub fn expired_at(&self, now: i64) -> bool {
        now >= self.ticket_expires_at
    }
}

#[cfg(test)]
#[path = "access.test.rs"]
mod tests;
