//! The data-plane ticket and the forwarded metadata the public ingress authenticates.
//!
//! A ticket is `atk1.<payload>.<signature>`: the unpadded base64url of the canonical JSON claims
//! and of an Ed25519 signature over exactly those payload bytes, at most 8 KiB in all. It is the
//! one offline-verifiable credential of the data plane: it names one sandbox and a profile
//! ([`TicketKind`]), never a node, a run or an epoch, so it survives every move of its sandbox.
//!
//! - [`TicketIssuer`] signs tickets with an Ed25519 seed under a key ID ([`KeyId`]).
//! - [`OfflineVerifier`] checks a token against a [`KeySet`] of public halves ([`IssuerKey`]),
//!   in a fixed order, and remembers the tickets that passed in a bounded table, so a repeated
//!   token costs a digest and a lookup instead of a signature check.
//! - [`ForwardedMetadata`] is what the public ingress seals for owner ingress: an HMAC-SHA256
//!   over ten length-prefixed fields under a shared [`ForwardingKey`]. The owner opens it with
//!   [`ForwardingKeys`], one or, while the cell changes its key, two.
//!
//! Every refusal carries the data-plane code an ingress answers with
//! ([`TicketError::data_plane_code`], [`ForwardedError::data_plane_code`]). No function here
//! reads a clock: the time is always a parameter, in Unix seconds.

#![forbid(unsafe_code)]

mod cache;
mod claims;
mod clock;
mod error;
mod forwarded;
mod issuer;
mod key;
mod text;
mod ticket;
mod verifier;

#[cfg(test)]
#[path = "fuzz.test.rs"]
mod fuzz;

pub use clock::now_secs;
pub use error::{IssueError, KeyError, Malformation, ScopeMismatch, TicketError};
pub use forwarded::{
    CAP_QUERY, DEFAULT_FORWARDED_MAX_AGE_SECS, FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER,
    FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER, FORWARDED_VERSION_TAG, ForwardedError,
    ForwardedMetadata, ForwardedScheme, ForwardedSignature, ForwardingKey, ForwardingKeys,
    SealedBy,
};
pub use issuer::{
    CONNECT_TTL_DEFAULT_SECS, INGRESS_TTL_DEFAULT_SECS, IssuedTicket, PORT_TTL_DEFAULT_SECS,
    PORT_TTL_MIN_SECS, SDK_DAEMON_PORT, TTL_MAX_SECS, TicketIssuer,
};
pub use key::{IssuerKey, KID_MAX_LEN, KeyId, KeySet};
pub use ticket::{Access, CLAIMS_VERSION, TOKEN_MAX_LEN, TOKEN_PREFIX, Ticket, TicketKind};
pub use verifier::{
    CACHE_BUCKETS, CACHE_WAYS, CACHEABLE_TOKEN_MAX_LEN, DEFAULT_CLOCK_SKEW_SECS, OfflineVerifier,
    Passed,
};
