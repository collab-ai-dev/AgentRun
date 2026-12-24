//! The errors of tickets, keys and issue.
//!
//! A refusal of a presented ticket is a [`TicketError`]; each one names the data-plane code an
//! ingress answers with, so the ingress maps nothing itself.

use std::any::Any;
use std::fmt;

use agentrun_error::{
    DataPlaneCode, ErrorExt, HttpStatus, PublicCode, StatusCode, stack_trace_debug,
};
use snafu::{Location, Snafu};

use crate::key::KeyId;

/// Why a token is not a well-formed ticket. Every one is answered `invalid_capability`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Malformation {
    /// The token is longer than 8 KiB.
    Oversize,
    /// The token is not `atk1.<payload>.<signature>`.
    Shape,
    /// A part is not unpadded base64url in its one spelling.
    Encoding,
    /// The payload is not one UTF-8 JSON object, or names a claim twice.
    Json,
    /// The payload has a claim the claims version does not define.
    UnknownClaim,
    /// `kid` is missing or not 1 to 128 characters of `[A-Za-z0-9._-]`.
    KeyId,
    /// `sandbox_id` is missing or not a sandbox ID.
    SandboxId,
    /// `tenant` is missing or not the tenant the sandbox ID encodes.
    Tenant,
    /// `profile` is missing or names no profile.
    Profile,
    /// A port on a `connect` ticket, none on an `ingress` ticket, or one outside 1 to 65535.
    Port,
    /// `iat` or `exp` is missing or not an integer of 64 bits.
    Time,
}

impl Malformation {
    /// The malformation's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Malformation::Oversize => "oversize",
            Malformation::Shape => "shape",
            Malformation::Encoding => "encoding",
            Malformation::Json => "json",
            Malformation::UnknownClaim => "unknown_claim",
            Malformation::KeyId => "kid",
            Malformation::SandboxId => "sandbox_id",
            Malformation::Tenant => "tenant",
            Malformation::Profile => "profile",
            Malformation::Port => "port",
            Malformation::Time => "time",
        }
    }
}

impl fmt::Display for Malformation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which part of a request a valid ticket does not cover. Every one is answered
/// `capability_scope_denied`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScopeMismatch {
    /// The ticket names another sandbox.
    Sandbox,
    /// The ticket's profile does not allow the operation.
    Profile,
    /// The ticket names another port.
    Port,
}

impl ScopeMismatch {
    /// The mismatch's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ScopeMismatch::Sandbox => "sandbox",
            ScopeMismatch::Profile => "profile",
            ScopeMismatch::Port => "port",
        }
    }
}

impl fmt::Display for ScopeMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A refusal of a presented ticket.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum TicketError {
    #[snafu(display("the ticket is malformed: {reason}"))]
    Malformed {
        reason: Malformation,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket's claims version is not 1"))]
    UnsupportedVersion {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("no ticket key has the key ID {kid}"))]
    UnknownKey {
        kid: KeyId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket's signature does not verify under the key {kid}"))]
    BadSignature {
        kid: KeyId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket expired at {exp}; now {now}, clock skew {skew_secs} s"))]
    Expired {
        exp: i64,
        now: i64,
        skew_secs: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the ticket does not cover the request: another {reason}"))]
    ScopeDenied {
        reason: ScopeMismatch,
        #[snafu(implicit)]
        location: Location,
    },
}

impl TicketError {
    /// The data-plane code an ingress answers this refusal with.
    pub const fn data_plane_code(&self) -> DataPlaneCode {
        match self {
            TicketError::Malformed { .. }
            | TicketError::UnknownKey { .. }
            | TicketError::BadSignature { .. } => DataPlaneCode::InvalidCapability,
            TicketError::UnsupportedVersion { .. } => DataPlaneCode::UnsupportedCapabilityVersion,
            TicketError::Expired { .. } => DataPlaneCode::CapabilityExpired,
            TicketError::ScopeDenied { .. } => DataPlaneCode::CapabilityScopeDenied,
        }
    }

    /// The malformation, if the token is not a well-formed ticket.
    pub const fn malformation(&self) -> Option<Malformation> {
        match self {
            TicketError::Malformed { reason, .. } => Some(*reason),
            _ => None,
        }
    }

    /// The scope mismatch, if a valid ticket does not cover the request.
    pub const fn scope_mismatch(&self) -> Option<ScopeMismatch> {
        match self {
            TicketError::ScopeDenied { reason, .. } => Some(*reason),
            _ => None,
        }
    }
}

impl ErrorExt for TicketError {
    fn status_code(&self) -> StatusCode {
        match self.data_plane_code() {
            DataPlaneCode::CapabilityScopeDenied => {
                StatusCode::Public(PublicCode::Forbidden.answer())
            }
            _ => StatusCode::Public(PublicCode::Unauthenticated.answer()),
        }
    }

    fn http_status(&self) -> HttpStatus {
        self.data_plane_code().status()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A refusal of key material or of a key set: a configuration that a start or a reload refuses.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum KeyError {
    #[snafu(display("a ticket key ID is 1 to 128 characters of [A-Za-z0-9._-]"))]
    InvalidKeyId {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "the public key of {kid} is not 32 bytes of unpadded base64url naming a usable Ed25519 key"
    ))]
    InvalidPublicKey {
        kid: KeyId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a ticket seed is 32 bytes of unpadded base64url"))]
    InvalidSeed {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a forwarded metadata key is 32 bytes of unpadded base64url"))]
    InvalidForwardingKey {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display(
        "a forwarded metadata key file holds one key, or the new one and below it the old one: {found}"
    ))]
    ForwardingKeys {
        found: &'static str,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("two ticket keys have the key ID {kid}"))]
    DuplicateKeyId {
        kid: KeyId,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a ticket key set holds at least one key"))]
    NoKeys {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a ticket key set holds at most {max} keys, not {count}"))]
    TooManyKeys {
        count: usize,
        max: usize,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for KeyError {
    fn status_code(&self) -> StatusCode {
        // Key material is configuration: a refusal is the server's fault, never the caller's.
        StatusCode::Public(PublicCode::Internal.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A refusal to issue a ticket.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum IssueError {
    #[snafu(display("a ticket of this kind lives {min_secs} to 86400 seconds, not {ttl_secs}"))]
    Lifetime {
        ttl_secs: u32,
        min_secs: u32,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("a ticket names a port from 1 to 65535"))]
    Port {
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("port 49983 is the SDK daemon's: an ingress ticket opens it"))]
    DaemonPort {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for IssueError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
