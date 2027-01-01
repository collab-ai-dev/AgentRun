//! A ticket's claims, its profiles, and what each profile allows.

use std::num::NonZeroU16;

use agentrun_identity::{SandboxId, TenantId};
use snafu::ensure;

use crate::error::{ScopeDeniedSnafu, ScopeMismatch, TicketError};
use crate::key::KeyId;
use crate::text::Decimal;

/// The text every token starts with.
pub const TOKEN_PREFIX: &str = "atk1.";

/// The longest token, in bytes.
pub const TOKEN_MAX_LEN: usize = 8 * 1024;

/// The claims version this crate writes and accepts.
pub const CLAIMS_VERSION: u64 = 1;

/// A ticket's profile: what of its sandbox it reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TicketKind {
    /// The agent stream, every port, and a desktop guest's screen and pointer.
    Connect,
    /// One port through the ingress.
    Ingress {
        /// The one port.
        port: NonZeroU16,
    },
    /// A raw stream to one guest port and nothing else: what a browser's desktop link or a
    /// forwarded port needs.
    Port {
        /// The one port.
        port: NonZeroU16,
    },
}

impl TicketKind {
    /// The profile's name in the claims.
    pub const fn profile(self) -> &'static str {
        match self {
            TicketKind::Connect => "connect",
            TicketKind::Ingress { .. } => "ingress",
            TicketKind::Port { .. } => "port",
        }
    }

    /// The port an `ingress` or a `port` ticket names.
    pub const fn port(self) -> Option<u16> {
        match self {
            TicketKind::Connect => None,
            TicketKind::Ingress { port } | TicketKind::Port { port } => Some(port.get()),
        }
    }
}

/// What a data-plane request does with its sandbox: the operation a ticket must allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// The agent stream (`connect`).
    Agent,
    /// A raw stream to a guest port (`connect`, any port; `port`, that port only).
    PortStream(u16),
    /// A desktop guest's screen (`connect`).
    Screen,
    /// A desktop guest's pointer (`connect`).
    Pointer,
    /// The elements and keys of a desktop guest's applications (`connect`).
    Accessibility,
    /// HTTP or WebSocket to one port through the ingress (`ingress`, for that port only).
    Ingress(u16),
}

/// The claims of a ticket that verified, or that an issuer signed.
///
/// A ticket holds no secret: the token that carries it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    kid: KeyId,
    kind: TicketKind,
    sandbox_id: SandboxId,
    iat: i64,
    exp: i64,
}

impl Ticket {
    pub(crate) const fn new(
        kid: KeyId,
        kind: TicketKind,
        sandbox_id: SandboxId,
        iat: i64,
        exp: i64,
    ) -> Self {
        Ticket {
            kid,
            kind,
            sandbox_id,
            iat,
            exp,
        }
    }

    /// The ID of the key that signed the ticket.
    pub const fn kid(&self) -> &KeyId {
        &self.kid
    }

    /// The profile.
    pub const fn kind(&self) -> TicketKind {
        self.kind
    }

    /// The port an `ingress` or a `port` ticket names.
    pub const fn port(&self) -> Option<u16> {
        self.kind.port()
    }

    /// The one sandbox the ticket grants.
    pub const fn sandbox_id(&self) -> &SandboxId {
        &self.sandbox_id
    }

    /// The tenant, which is always the tenant its sandbox ID encodes.
    pub const fn tenant(&self) -> TenantId {
        self.sandbox_id.tenant()
    }

    /// The issue time, Unix seconds. It is kept for audit and refuses nothing.
    pub const fn issued_at(&self) -> i64 {
        self.iat
    }

    /// The expiry, Unix seconds.
    pub const fn expires_at(&self) -> i64 {
        self.exp
    }

    /// Whether the ticket is refused as expired at `now`: past `exp` plus the clock skew.
    pub fn is_expired(&self, now: i64, clock_skew_secs: u32) -> bool {
        i128::from(now) > i128::from(self.exp) + i128::from(clock_skew_secs)
    }

    /// The seconds from `now` to `exp`, zero once passed: the life of a cookie that carries the
    /// ticket.
    pub fn remaining_secs(&self, now: i64) -> u64 {
        u64::try_from(i128::from(self.exp) - i128::from(now)).unwrap_or(0)
    }

    /// Whether the ticket covers a request: the same sandbox, an operation its profile allows,
    /// and its port where it names one.
    pub fn authorize(&self, sandbox_id: &SandboxId, access: Access) -> Result<(), TicketError> {
        ensure!(
            self.sandbox_id == *sandbox_id,
            ScopeDeniedSnafu {
                reason: ScopeMismatch::Sandbox
            }
        );
        match (self.kind, access) {
            (
                TicketKind::Connect,
                Access::Agent
                | Access::PortStream(_)
                | Access::Screen
                | Access::Pointer
                | Access::Accessibility,
            ) => Ok(()),
            (TicketKind::Ingress { port }, Access::Ingress(wanted))
            | (TicketKind::Port { port }, Access::PortStream(wanted)) => {
                ensure!(
                    port.get() == wanted,
                    ScopeDeniedSnafu {
                        reason: ScopeMismatch::Port
                    }
                );
                Ok(())
            }
            _ => ScopeDeniedSnafu {
                reason: ScopeMismatch::Profile,
            }
            .fail(),
        }
    }

    /// The claims as canonical JSON: keys sorted by byte value, no whitespace, integers in plain
    /// decimal. These are the bytes an issuer signs.
    pub fn canonical_claims(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(192 + self.kid.as_str().len());
        self.write_claims(&mut out);
        out
    }

    /// Appends the canonical JSON of the claims. No value needs escaping: the key ID, the
    /// profile, the sandbox ID and the tenant are all of `[A-Za-z0-9._-]`.
    pub(crate) fn write_claims(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"{\"exp\":");
        out.extend_from_slice(Decimal::new(self.exp).as_bytes());
        out.extend_from_slice(b",\"iat\":");
        out.extend_from_slice(Decimal::new(self.iat).as_bytes());
        out.extend_from_slice(b",\"kid\":\"");
        out.extend_from_slice(self.kid.as_str().as_bytes());
        out.push(b'"');
        if let Some(port) = self.kind.port() {
            out.extend_from_slice(b",\"port\":");
            out.extend_from_slice(Decimal::new(i64::from(port)).as_bytes());
        }
        out.extend_from_slice(b",\"profile\":\"");
        out.extend_from_slice(self.kind.profile().as_bytes());
        out.extend_from_slice(b"\",\"sandbox_id\":\"");
        out.extend_from_slice(self.sandbox_id.to_string().as_bytes());
        out.extend_from_slice(b"\",\"tenant\":\"");
        out.extend_from_slice(self.sandbox_id.tenant().as_ascii());
        out.extend_from_slice(b"\",\"ver\":1}");
    }
}

// The writer spells the claims version as the literal `1`.
const _: () = assert!(CLAIMS_VERSION == 1);

#[cfg(test)]
#[path = "ticket.test.rs"]
mod tests;
