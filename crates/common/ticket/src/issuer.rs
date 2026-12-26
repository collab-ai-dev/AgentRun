//! Issue: claims written as canonical JSON and signed with an Ed25519 seed.

use std::fmt;
use std::num::NonZeroU16;

use agentrun_identity::SandboxId;
use base64::Engine as _;
use ed25519_dalek::{Signer, SigningKey};
use snafu::{OptionExt, ensure};

use crate::error::{
    DaemonPortSnafu, InvalidSeedSnafu, IssueError, KeyError, LifetimeSnafu, PortSnafu,
};
use crate::key::{IssuerKey, KeyId};
use crate::text::{B64U, decode_32, encode_32};
use crate::ticket::{TOKEN_PREFIX, Ticket, TicketKind};

/// The lifetime of a `connect` ticket unless configured otherwise, in seconds.
pub const CONNECT_TTL_DEFAULT_SECS: u32 = 300;

/// The lifetime of an `ingress` ticket whose request names none, in seconds.
pub const INGRESS_TTL_DEFAULT_SECS: u32 = 300;

/// The lifetime of a `port` ticket whose request names none, in seconds: a working day.
pub const PORT_TTL_DEFAULT_SECS: u32 = 28_800;

/// The shortest lifetime of a `port` ticket, in seconds.
pub const PORT_TTL_MIN_SECS: u32 = 60;

/// The longest lifetime of any ticket, in seconds.
pub const TTL_MAX_SECS: u32 = 86_400;

/// The SDK daemon's port of a guest. An HTTP origin of its own serves it, which checks each
/// request; no ticket opens a raw stream to this port alone.
pub const SDK_DAEMON_PORT: u16 = 49_983;

fn check_ttl(ttl_secs: u32, min_secs: u32) -> Result<u32, IssueError> {
    ensure!(
        (min_secs..=TTL_MAX_SECS).contains(&ttl_secs),
        LifetimeSnafu { ttl_secs, min_secs }
    );
    Ok(ttl_secs)
}

/// Signs tickets with one Ed25519 seed under its key ID.
///
/// Issuing reads no owner and no store: the caller has checked that its tenant owns the
/// sandbox, which the sandbox ID alone tells.
pub struct TicketIssuer {
    kid: KeyId,
    signing: SigningKey,
    connect_ttl_secs: u32,
}

impl TicketIssuer {
    /// The issuer of this 32-byte seed under `kid`, with the default `connect` lifetime.
    pub fn new(kid: KeyId, seed: &[u8; 32]) -> Self {
        TicketIssuer {
            kid,
            signing: SigningKey::from_bytes(seed),
            connect_ttl_secs: CONNECT_TTL_DEFAULT_SECS,
        }
    }

    /// The issuer of the text of a seed file: the 32-byte seed as unpadded base64url, any
    /// surrounding whitespace ignored.
    pub fn from_seed_text(kid: KeyId, text: &str) -> Result<Self, KeyError> {
        let seed = decode_32(text.trim().as_bytes()).context(InvalidSeedSnafu)?;
        Ok(TicketIssuer::new(kid, &seed))
    }

    /// The text of a seed file holding `seed`: what [`TicketIssuer::from_seed_text`] reads.
    pub fn seed_text(seed: &[u8; 32]) -> String {
        String::from_utf8_lossy(&encode_32(seed)).into_owned()
    }

    /// The issuer with another `connect` lifetime, 1 to 86,400 seconds.
    pub fn with_connect_ttl_secs(self, ttl_secs: u32) -> Result<Self, IssueError> {
        Ok(TicketIssuer {
            connect_ttl_secs: check_ttl(ttl_secs, 1)?,
            ..self
        })
    }

    /// The key ID tickets name.
    pub fn kid(&self) -> &KeyId {
        &self.kid
    }

    /// The lifetime of a `connect` ticket, in seconds.
    pub fn connect_ttl_secs(&self) -> u32 {
        self.connect_ttl_secs
    }

    /// The public half under the key ID: what every verifier must list.
    pub fn issuer_key(&self) -> IssuerKey {
        IssuerKey::from_verifying_key(self.kid, self.signing.verifying_key())
    }

    /// A `connect` ticket for `sandbox_id`, issued at `now` (Unix seconds) and living the
    /// configured `connect` lifetime.
    pub fn issue_connect(&self, sandbox_id: SandboxId, now: i64) -> IssuedTicket {
        let exp = now.saturating_add(i64::from(self.connect_ttl_secs));
        self.sign(TicketKind::Connect, sandbox_id, now, exp)
    }

    /// An `ingress` ticket for one port of `sandbox_id`, issued at `now` (Unix seconds). It
    /// lives `ttl_secs`, 1 to 86,400, or 300 seconds when the request names none.
    pub fn issue_ingress(
        &self,
        sandbox_id: SandboxId,
        port: u16,
        ttl_secs: Option<u32>,
        now: i64,
    ) -> Result<IssuedTicket, IssueError> {
        let port = NonZeroU16::new(port).context(PortSnafu)?;
        let ttl_secs = check_ttl(ttl_secs.unwrap_or(INGRESS_TTL_DEFAULT_SECS), 1)?;
        let exp = now.saturating_add(i64::from(ttl_secs));
        Ok(self.sign(TicketKind::Ingress { port }, sandbox_id, now, exp))
    }

    /// A `port` ticket for a raw stream to one port of `sandbox_id`, issued at `now` (Unix
    /// seconds). It lives `ttl_secs`, 60 to 86,400, or 28,800 seconds when the request names none.
    pub fn issue_port(
        &self,
        sandbox_id: SandboxId,
        port: u16,
        ttl_secs: Option<u32>,
        now: i64,
    ) -> Result<IssuedTicket, IssueError> {
        ensure!(port != SDK_DAEMON_PORT, DaemonPortSnafu);
        let port = NonZeroU16::new(port).context(PortSnafu)?;
        let ttl_secs = ttl_secs.unwrap_or(PORT_TTL_DEFAULT_SECS);
        let ttl_secs = check_ttl(ttl_secs, PORT_TTL_MIN_SECS)?;
        let exp = now.saturating_add(i64::from(ttl_secs));
        Ok(self.sign(TicketKind::Port { port }, sandbox_id, now, exp))
    }

    /// Signs exactly these claims: `iat` and `exp` are taken as given.
    pub fn sign(
        &self,
        kind: TicketKind,
        sandbox_id: SandboxId,
        iat: i64,
        exp: i64,
    ) -> IssuedTicket {
        let ticket = Ticket::new(self.kid, kind, sandbox_id, iat, exp);
        let payload = ticket.canonical_claims();
        let signature = self.signing.sign(&payload).to_bytes();
        let mut token =
            String::with_capacity(TOKEN_PREFIX.len() + payload.len() * 4 / 3 + 4 + 1 + 86);
        token.push_str(TOKEN_PREFIX);
        B64U.encode_string(&payload, &mut token);
        token.push('.');
        B64U.encode_string(signature, &mut token);
        IssuedTicket { token, ticket }
    }
}

impl fmt::Debug for TicketIssuer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the seed.
        f.debug_struct("TicketIssuer")
            .field("key", &self.issuer_key())
            .field("connect_ttl_secs", &self.connect_ttl_secs)
            .finish_non_exhaustive()
    }
}

/// A signed ticket: the token a client presents and the claims it carries.
#[derive(Clone)]
pub struct IssuedTicket {
    token: String,
    ticket: Ticket,
}

impl IssuedTicket {
    /// The token, `atk1.<payload>.<signature>`.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The claims.
    pub fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    /// The expiry, Unix seconds.
    pub fn expires_at(&self) -> i64 {
        self.ticket.expires_at()
    }

    /// The token, by value.
    pub fn into_token(self) -> String {
        self.token
    }
}

impl fmt::Debug for IssuedTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The token is a credential: only its claims print.
        f.debug_struct("IssuedTicket")
            .field("ticket", &self.ticket)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "issuer.test.rs"]
mod tests;
