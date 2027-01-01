//! The records of reads from one named peer: an explicit import of a closure, a document or
//! objects fetched from a handoff's source, and the seed of holders a restore is told. These
//! cross the channel as JSON and carry no version of their own.

use std::net::SocketAddr;
use std::time::Duration;

use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, OperationId, TenantId};
use serde::{Deserialize, Serialize};

/// The most addresses a named peer states.
pub const MAX_SOURCE_ADDRESSES: usize = 32;
/// The most objects an import takes.
pub const MAX_IMPORT_OBJECTS: u32 = 65_536;
/// The deepest closure an import walks.
pub const MAX_IMPORT_DEPTH: u32 = 1_024;
/// The most document bytes an import takes.
pub const MAX_IMPORT_DOCUMENT_BYTES: u64 = 16 << 20;
/// The furthest ahead an import's deadline may be.
pub const MAX_IMPORT_AHEAD: Duration = Duration::from_secs(30 * 60);
/// The permanent marker a cancel writes in an import's attempt directory: no request of the
/// attempt runs past it.
pub const IMPORT_CANCELLED: &str = "cancelled";

/// One named peer: its endpoint, its incarnation and the addresses it is dialed at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedPeer {
    pub endpoint: String,
    pub instance: String,
    pub addresses: Vec<SocketAddr>,
}

/// What an import may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportLimits {
    pub objects: u32,
    pub bytes: u64,
    pub document_bytes: u64,
    pub depth: u32,
}

/// `import_peer`: import a closure from one named peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerImport {
    pub attempt: OperationId,
    /// This node's instance key, as the peer authorizes it.
    pub holder: String,
    pub artifact: ArtifactId,
    pub manifest: ContentDigest,
    pub root: ObjectDigest,
    pub source: NamedPeer,
    /// No other holder is left to try: a busy answer of this one is waited out until the deadline.
    #[serde(default)]
    pub sole_source: bool,
    pub limits: ImportLimits,
    pub deadline_unix_millis: u64,
}

impl PeerImport {
    /// Why the import is refused before a worker is admitted, if it is.
    pub fn refusal(&self, now_unix_millis: u64) -> Option<String> {
        if self.deadline_unix_millis <= now_unix_millis {
            return Some("the import's deadline is not in the future".into());
        }
        let ahead = self.deadline_unix_millis - now_unix_millis;
        if u128::from(ahead) > MAX_IMPORT_AHEAD.as_millis() {
            return Some("the import's deadline is more than 30 minutes ahead".into());
        }
        let limits = &self.limits;
        if limits.objects == 0 || limits.objects > MAX_IMPORT_OBJECTS {
            return Some(format!("{} objects is outside 1 to 65,536", limits.objects));
        }
        if limits.bytes == 0 {
            return Some("an import of 0 bytes".into());
        }
        if limits.depth == 0 || limits.depth > MAX_IMPORT_DEPTH {
            return Some(format!("a depth of {} is outside 1 to 1,024", limits.depth));
        }
        if limits.document_bytes == 0 || limits.document_bytes > MAX_IMPORT_DOCUMENT_BYTES {
            return Some(format!(
                "{} document bytes is outside 1 byte to 16 MiB",
                limits.document_bytes
            ));
        }
        source_refusal(&self.source)
    }
}

fn source_refusal(source: &NamedPeer) -> Option<String> {
    if source.addresses.is_empty() {
        return Some("the source names no address".into());
    }
    if source.addresses.len() > MAX_SOURCE_ADDRESSES {
        return Some(format!(
            "the source names {} addresses, more than 32",
            source.addresses.len()
        ));
    }
    None
}

/// `cancel_peer_import`: fence one import.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelPeerImport {
    pub attempt: OperationId,
    pub holder: String,
}

/// `peer_imported`: how an import ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerImported {
    pub attempt: OperationId,
    pub artifact: ArtifactId,
    pub manifest: ContentDigest,
    pub root: ObjectDigest,
    pub objects: u32,
    pub bytes: u64,
    /// Payload taken from the peer, documents included.
    pub fetched_bytes: u64,
}

/// `fetch_peer_document`: one document whole from one named peer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerDocumentFetch {
    pub holder: String,
    pub source: NamedPeer,
    pub digest: ObjectDigest,
    pub maximum_bytes: u64,
    pub deadline_unix_millis: u64,
}

impl PeerDocumentFetch {
    /// Why the fetch is refused before it asks the peer, if it is.
    pub fn refusal(&self) -> Option<String> {
        if self.maximum_bytes == 0 || self.maximum_bytes > MAX_IMPORT_DOCUMENT_BYTES {
            return Some(format!(
                "a ceiling of {} bytes is outside 1 byte to 16 MiB",
                self.maximum_bytes
            ));
        }
        source_refusal(&self.source)
    }
}

/// One object of a peer fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizedDigest {
    pub digest: ObjectDigest,
    pub size: u64,
}

/// `fetch_peer_objects`: objects one named peer holds, into the hydration store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerObjectsFetch {
    pub holder: String,
    pub source: NamedPeer,
    pub tenant: TenantId,
    /// The document of the objects' chain.
    pub manifest: ContentDigest,
    pub objects: Vec<SizedDigest>,
    pub deadline_unix_millis: u64,
}

impl PeerObjectsFetch {
    /// Why the fetch is refused before it asks the peer, if it is.
    pub fn refusal(&self) -> Option<String> {
        if self.objects.is_empty() || self.objects.len() > MAX_IMPORT_OBJECTS as usize {
            return Some(format!(
                "{} objects is outside 1 to 65,536",
                self.objects.len()
            ));
        }
        source_refusal(&self.source)
    }
}

/// `peer_fetched`: what fetching objects from a peer came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerFetched {
    /// The named objects the hydration store holds complete.
    pub objects: Vec<ObjectDigest>,
    pub bytes: u64,
    pub fetched_bytes: u64,
    /// Why the named objects are not all among them, where they are not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

/// One holder of a seed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedPeer {
    pub endpoint: String,
    pub node_instance: String,
    pub direct_addresses: Vec<SocketAddr>,
}

impl SeedPeer {
    fn refusal(&self) -> Option<String> {
        if !is_endpoint_id(&self.endpoint) {
            return Some("a peer whose endpoint is not 64 lowercase hexadecimal digits".into());
        }
        let addresses = self.direct_addresses.len();
        if addresses == 0 || addresses > MAX_SOURCE_ADDRESSES {
            return Some(format!("a peer of {addresses} addresses, not 1 to 32"));
        }
        None
    }
}

/// Whether `id` spells an endpoint's ID: its public key in lowercase hex.
pub fn is_endpoint_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The record of the remote process's peer endpoint, in the node's run directory: written once
/// its provider's listener is bound, so the control process states the endpoint to its cell.
pub const PEER_ENDPOINT_RECORD: &str = "remote.peer-endpoint.json";

/// `remote.peer-endpoint.json`: the endpoint's ID and the address its listener is bound at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerEndpointRecord {
    /// The endpoint's ID: its Ed25519 public key in lowercase hex.
    pub endpoint: String,
    /// The bound address; an unspecified IP serves every address of the host.
    pub bound: SocketAddr,
}

/// `seed_peers`: the nodes that hold what a restore is about to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerSeed {
    /// 1 to 8 manifest or chain-document digests.
    pub digests: Vec<ObjectDigest>,
    /// 1 to 8 holders.
    pub peers: Vec<SeedPeer>,
    /// Unix seconds, at most 125 s after it is told.
    pub expires_at: u64,
}

impl PeerSeed {
    /// Why the seed fails its check, if it does.
    pub fn refusal(&self, now_unix_secs: u64) -> Option<String> {
        if self.digests.is_empty() || self.digests.len() > 8 {
            return Some(format!("{} digests is outside 1 to 8", self.digests.len()));
        }
        if self.peers.is_empty() || self.peers.len() > 8 {
            return Some(format!("{} peers is outside 1 to 8", self.peers.len()));
        }
        if self.expires_at <= now_unix_secs {
            return Some("the seed has expired".into());
        }
        if self.expires_at - now_unix_secs > 125 {
            return Some("the seed expires more than 125 s ahead".into());
        }
        self.peers.iter().find_map(SeedPeer::refusal)
    }
}
