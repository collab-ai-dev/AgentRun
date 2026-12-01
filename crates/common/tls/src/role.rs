//! Who calls an internal hop, and what the transport proves of a connection.

use std::fmt;
use std::net::SocketAddr;
use std::str::FromStr;

use rustls::pki_types::CertificateDer;

use crate::error::{Error, InvalidRoleSnafu};

/// How a connection reached its listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transport {
    /// Cleartext, on a loopback listener, behind a trusted proxy, or a permissive listener's
    /// cleartext peer.
    Cleartext,
    /// TLS 1.3.
    Tls,
}

/// What the transport knows of a connection's peer.
#[derive(Clone, PartialEq, Eq)]
pub struct HopPeer {
    /// The peer's address.
    pub address: SocketAddr,
    /// How it reached the listener.
    pub transport: Transport,
    /// The peer's leaf certificate, present only where it chained to the CA.
    pub certificate: Option<CertificateDer<'static>>,
    /// The protocol ALPN chose.
    pub alpn: Option<Vec<u8>>,
}

impl HopPeer {
    /// A cleartext peer.
    pub fn cleartext(address: SocketAddr) -> Self {
        Self {
            address,
            transport: Transport::Cleartext,
            certificate: None,
            alpn: None,
        }
    }

    /// Whether the peer presented a certificate that chains to the CA.
    pub fn has_certificate(&self) -> bool {
        self.certificate.is_some()
    }

    /// Whether ALPN chose HTTP/2.
    pub fn speaks_h2(&self) -> bool {
        self.alpn.as_deref() == Some(b"h2".as_slice())
    }
}

impl fmt::Debug for HopPeer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopPeer")
            .field("address", &self.address)
            .field("transport", &self.transport)
            .field("certificate", &self.certificate.is_some())
            .field("alpn", &self.alpn.as_deref().map(String::from_utf8_lossy))
            .finish()
    }
}

/// The role a caller of an internal hop plays: the bearer token, ticket or metadata it presents
/// names the role, and the transport decides whether a connection can carry it.
///
/// A platform role travels over mutual TLS: on a TLS connection it needs a peer certificate that
/// chains to the CA. A tenant needs none. A cleartext connection carries any role, because the
/// operator chose a transport that proves nothing (a loopback listener or a trusted proxy).
/// Checking the token itself is not the transport's business.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallerRole {
    /// A tenant's bearer or E2B key, or a capability ticket.
    Tenant,
    /// An operator on a node's admin routes.
    NodeAdmin,
    /// A node calling the cell: registration, archive commits, handoffs, peer discovery, policy
    /// sync.
    NodeIdentity,
    /// The cell calling a node: verbs, the fact stream, the placement channel.
    NodeControl,
    /// The public ingress: the node table and owner resolution.
    DataPlane,
    /// The warm controller's routes.
    WarmController,
    /// Migrations and evacuations.
    Migrator,
    /// A metrics scraper.
    MetricsScraper,
    /// An operator on the API servers.
    Operator,
    /// An API server calling the control store.
    StoreApiServer,
    /// The admin worker calling the control store.
    StoreAdminWorker,
    /// The collector calling the control store.
    StoreCollector,
    /// A metrics scraper of the control store.
    StoreScraper,
    /// The control store's admin role.
    StoreAdmin,
    /// The public ingress forwarding to an owner ingress.
    ForwardedMetadata,
}

impl CallerRole {
    /// Every role.
    pub const ALL: [CallerRole; 15] = [
        CallerRole::Tenant,
        CallerRole::NodeAdmin,
        CallerRole::NodeIdentity,
        CallerRole::NodeControl,
        CallerRole::DataPlane,
        CallerRole::WarmController,
        CallerRole::Migrator,
        CallerRole::MetricsScraper,
        CallerRole::Operator,
        CallerRole::StoreApiServer,
        CallerRole::StoreAdminWorker,
        CallerRole::StoreCollector,
        CallerRole::StoreScraper,
        CallerRole::StoreAdmin,
        CallerRole::ForwardedMetadata,
    ];

    /// The role's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            CallerRole::Tenant => "tenant",
            CallerRole::NodeAdmin => "node_admin",
            CallerRole::NodeIdentity => "node_identity",
            CallerRole::NodeControl => "node_control",
            CallerRole::DataPlane => "data_plane",
            CallerRole::WarmController => "warm_controller",
            CallerRole::Migrator => "migrator",
            CallerRole::MetricsScraper => "metrics_scraper",
            CallerRole::Operator => "operator",
            CallerRole::StoreApiServer => "store_api_server",
            CallerRole::StoreAdminWorker => "store_admin_worker",
            CallerRole::StoreCollector => "store_collector",
            CallerRole::StoreScraper => "store_scraper",
            CallerRole::StoreAdmin => "store_admin",
            CallerRole::ForwardedMetadata => "forwarded_metadata",
        }
    }

    /// Whether the role is a platform process's, which travels over mutual TLS.
    pub const fn is_platform(self) -> bool {
        !matches!(self, CallerRole::Tenant)
    }

    /// Whether a connection from `peer` can carry this role.
    pub fn admitted(self, peer: &HopPeer) -> bool {
        match peer.transport {
            Transport::Cleartext => true,
            Transport::Tls => !self.is_platform() || peer.has_certificate(),
        }
    }
}

impl fmt::Display for CallerRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CallerRole {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        CallerRole::ALL
            .into_iter()
            .find(|role| role.as_str() == text)
            .ok_or_else(|| InvalidRoleSnafu { value: text }.build())
    }
}

#[cfg(test)]
#[path = "role.test.rs"]
mod tests;
