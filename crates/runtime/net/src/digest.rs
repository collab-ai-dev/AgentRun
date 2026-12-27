//! The digests that name a binding: the composition digest of its restrictions and grants, and
//! the effective digest of the composition, the inspection profile, the node's deny set and the
//! network's DNS servers. A pair of a policy and a server list has kernel chains of its own.

use std::net::SocketAddr;

use agentrun_network_policy::{InspectionProfile, PolicyDigest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snafu::ensure;

use crate::error::{InvalidSettingSnafu, Result};

/// The most DNS servers a network names.
pub const MAX_DNS_SERVERS: usize = 3;

/// The composition digest: SHA-256 over `sandbox-network-composition`, a NUL, format 1, the
/// count and the sorted, deduplicated digests of the restrictions, one byte for whether grants
/// are present, and where they are the count and the sorted, deduplicated digests of the grants.
/// Counts are u32 big-endian; a digest is its 32 bytes.
pub fn composition_digest(
    restrictions: &[PolicyDigest],
    grants: Option<&[PolicyDigest]>,
) -> PolicyDigest {
    let mut hash = Sha256::new();
    hash.update(b"sandbox-network-composition\x00\x01");
    digests(&mut hash, restrictions);
    match grants {
        None => hash.update([0]),
        Some(grants) => {
            hash.update([1]);
            digests(&mut hash, grants);
        }
    }
    PolicyDigest::from_bytes(hash.finalize().into())
}

fn digests(hash: &mut Sha256, list: &[PolicyDigest]) {
    let mut sorted: Vec<&PolicyDigest> = list.iter().collect();
    sorted.sort_unstable();
    sorted.dedup();
    hash.update((sorted.len() as u32).to_be_bytes());
    for digest in sorted {
        hash.update(digest.as_bytes());
    }
}

/// A network's DNS servers, in the order the proxy asks them: one to three, none twice.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Vec<SocketAddr>", into = "Vec<SocketAddr>")]
pub struct DnsServers(Vec<SocketAddr>);

impl TryFrom<Vec<SocketAddr>> for DnsServers {
    type Error = crate::error::NetError;

    fn try_from(servers: Vec<SocketAddr>) -> Result<Self> {
        DnsServers::new(servers)
    }
}

impl From<DnsServers> for Vec<SocketAddr> {
    fn from(servers: DnsServers) -> Self {
        servers.0
    }
}

impl DnsServers {
    /// Checks a list: one to three servers, none twice, each an address and a port that can be
    /// asked. A server whose IPv4 address is written as a mapped IPv6 one is the IPv4 server.
    pub fn new(mut servers: Vec<SocketAddr>) -> Result<Self> {
        for server in &mut servers {
            *server = SocketAddr::new(server.ip().to_canonical(), server.port());
        }
        ensure!(
            (1..=MAX_DNS_SERVERS).contains(&servers.len()),
            InvalidSettingSnafu {
                reason: "a network names one to three DNS servers"
            }
        );
        for (index, server) in servers.iter().enumerate() {
            ensure!(
                !server.ip().is_unspecified() && server.port() != 0,
                InvalidSettingSnafu {
                    reason: format!("{server} is no address and port of a DNS server"),
                }
            );
            ensure!(
                !servers[..index].contains(server),
                InvalidSettingSnafu {
                    reason: format!("the DNS server {server} is named twice"),
                }
            );
        }
        Ok(DnsServers(servers))
    }

    /// The servers.
    pub fn servers(&self) -> &[SocketAddr] {
        &self.0
    }

    /// The canonical bytes: `1`, the count (u32 big-endian), then for each server in order its
    /// family tag (4 or 6), its address bytes and its port (u16 big-endian).
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + self.0.len() * 19);
        out.push(1);
        out.extend_from_slice(&(self.0.len() as u32).to_be_bytes());
        for server in &self.0 {
            match server {
                SocketAddr::V4(v4) => {
                    out.push(4);
                    out.extend_from_slice(&v4.ip().octets());
                }
                SocketAddr::V6(v6) => {
                    out.push(6);
                    out.extend_from_slice(&v6.ip().octets());
                }
            }
            out.extend_from_slice(&server.port().to_be_bytes());
        }
        out
    }
}

/// The bytes that stand for a network naming no servers: one zero byte, which no list's
/// canonical bytes begin with.
pub const NO_DNS_SERVERS: [u8; 1] = [0];

/// The effective digest: SHA-256 over `sandbox-effective-network`, a NUL, format 2, the
/// composition digest, one byte (1 where the profile inspects), the deny set's digest, and the
/// DNS servers' canonical bytes, or [`NO_DNS_SERVERS`] where the network names none.
pub fn effective_digest(
    composition: &PolicyDigest,
    profile: InspectionProfile,
    deny_set: &[u8; 32],
    servers: Option<&DnsServers>,
) -> PolicyDigest {
    let mut hash = Sha256::new();
    hash.update(b"sandbox-effective-network\x00\x02");
    hash.update(composition.as_bytes());
    hash.update([u8::from(profile.inspects())]);
    hash.update(deny_set);
    match servers {
        Some(servers) => hash.update(servers.canonical_bytes()),
        None => hash.update(NO_DNS_SERVERS),
    }
    PolicyDigest::from_bytes(hash.finalize().into())
}

/// A digest's 64 hexadecimal digits, as chain names carry it.
pub fn digest_hex(digest: &PolicyDigest) -> String {
    hex::encode(digest.as_bytes())
}

#[cfg(test)]
#[path = "digest.test.rs"]
mod tests;
