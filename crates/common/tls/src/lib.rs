//! Mutual TLS for the internal hops.
//!
//! - **One identity per process** ([`HopIdentity`]): a certificate, its key (a secret file:
//!   regular, at most 16 KiB, no group or other permission, opened without following a symbolic
//!   link) and the CA its peers' certificates chain to. Every listener and connector of the
//!   process shares it; a reload installs the new configurations whole. [`keep_identities`] reloads
//!   at `SIGHUP` and when a file changed, so a renewed certificate needs no restart. Every
//!   connection is TLS 1.3, with ring as the only provider.
//! - **Listeners** ([`HopListener`]) serve one [`ListenerMode`]: `loopback-cleartext` (refused at
//!   start on another address), `trusted-proxy`, `permissive` (TLS or cleartext, told apart by
//!   the first byte) or `tls`. A peer certificate is required or checked where presented
//!   ([`PeerCertificates`]). Handshakes run in tasks of their own, 256 at once with 10 s each;
//!   at most 1,024 handshaken connections wait; an accept error backs off 50 ms. ALPN offers
//!   `h2` then `http/1.1`; session tickets are stateless.
//! - **Dials** ([`DialMode`]): cleartext goes to a loopback address, or where the operator says
//!   that something on the path encrypts it; a URL that says neither is refused at start.
//! - **Peers that state their own address** ([`PeerGuard`]): a node says at its registration where
//!   it is, and the cell's credentials follow it there. [`AddressRule`] says which addresses that
//!   may be, asked of what the name resolved to as the connection is made, and the certificate may
//!   have to carry the node's name.
//! - **Pooled connectors** ([`PooledConnector`], [`GrpcChannel`]): kept HTTP/2 connections,
//!   pinged idle every 20 s, closed after 600 s unused, resumed from session tickets, so no
//!   request waits for a handshake. Every connection sets `TCP_NODELAY`.
//! - **Caller roles** ([`CallerRole`]): the role a caller's token names, and whether the
//!   transport of its connection ([`HopPeer`]) can carry it. Checking the token is not this
//!   crate's business, nor are the peer transport's raw keys.

#![forbid(unsafe_code)]

mod accept;
mod age;
mod connector;
mod der;
mod dial;
mod error;
mod identity;
mod listener;
mod metrics;
mod peer;
mod renew;
mod role;
mod shared;
#[cfg(test)]
#[path = "support.test.rs"]
mod support;
mod validity;

pub use connector::{
    BoxError, ConnectorSettings, GrpcChannel, HopClientStream, HopConnector, PooledConnector,
};
pub use dial::DialMode;
pub use error::Error;
pub use identity::{
    CLIENT_ALPN, HopIdentity, IdentityFiles, PeerCertificates, Reloaded, SERVER_ALPN,
    read_secret_file,
};
pub use listener::{HopConnection, HopListener, HopStream, ListenerMode, ListenerSettings};
pub use metrics::{HandshakeResult, METRICS, RenewalResult, TlsMetrics, register_metrics};
pub use peer::{
    AddressRule, GuardedConnector, GuardedResolver, HopOrigin, NODE_NAME, PeerDemand, PeerGuard,
    StatedNodes,
};
pub use renew::{LOOK_EVERY, keep_identities};
pub use role::{CallerRole, HopPeer, Transport};
pub use shared::{
    CONNECTION_WINDOW, HEAD_BYTES, HEAD_HEADERS, HOP_HEAD_BYTES, HOP_HEADERS, MAX_PENDING_RESETS,
    MAX_STREAMS, SEND_BUFFER, STREAM_WINDOW, SharedEnd, header_bytes,
};
pub use validity::Validity;
