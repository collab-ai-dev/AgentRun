//! The node table a replica routes by, and the node control client.
//!
//! The table holds the admitted incarnations the store registered and the configuration admits: a
//! node's tag, its control and data-plane addresses. It is an immutable snapshot behind an atomic
//! pointer; one writer builds the next. The client calls a node's control routes with the cell's
//! control token for that node, each verb within its deadline class, and reads a replay from the
//! node's `Idempotency-Replayed` header.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeId, NodeTag};
use agentrun_internal_api::models::{NodeRecord, NodeRegistrySnapshot};
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use agentrun_scheduling::NodeKind;
use ahash::AHashMap;
use arc_swap::ArcSwap;
use http::{Method, StatusCode};
use serde::de::DeserializeOwned;

use crate::answer::IDEMPOTENCY_REPLAYED;
use crate::error::{ApiError, Peer, Result};
use crate::store::{decode_reply, refusal_of};
use crate::transport::{PeerReply, PeerRequest, PeerTransport};

/// Reads, patch, a fork source's seal, a release of an artifact, export reads, warm listing.
pub const FAST: Duration = Duration::from_secs(15);

/// A sentry dump.
pub const GUEST_READ: Duration = Duration::from_secs(45);

/// Resize, kill, touch and the other mutations of a VM.
pub const VM_WORK: Duration = Duration::from_secs(180);

/// The time a node has for a resize. A guest that gives memory back slowly has it end here, so the
/// node answers the size reached while the caller still waits.
pub const RESIZE_BUDGET: Duration = Duration::from_secs(30);

/// The longest application restart a resume may wait for.
pub const APPLICATION_RESTART_MAX: Duration = Duration::from_millis(1_860_000);

/// The hook wait of a pause that names none.
pub const DEFAULT_HOOK_WAIT: Duration = Duration::from_millis(600_000);

/// A pause's deadline: VM work plus the hook wait plus 10 s.
pub fn pause_deadline(hook_timeout_ms: Option<u64>) -> Duration {
    VM_WORK
        + hook_timeout_ms
            .map(Duration::from_millis)
            .unwrap_or(DEFAULT_HOOK_WAIT)
        + Duration::from_secs(10)
}

/// A resume's deadline when it restarts the application.
pub const RESUME_RESTARTING: Duration =
    Duration::from_millis(180_000 + APPLICATION_RESTART_MAX.as_millis() as u64);

/// One admitted node incarnation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeEntry {
    /// The node.
    pub node_id: NodeId,
    /// The admitted incarnation.
    pub instance: agentrun_identity::Uuid,
    /// The tag its sandbox IDs carry.
    pub tag: NodeTag,
    /// The origin of its control routes.
    pub control_origin: String,
    /// Its data-plane address.
    pub data_plane_address: String,
    /// Its fact (and placement) address.
    pub fact_address: Option<String>,
    /// Its remote process's peer endpoint, where it serves one.
    pub peer: Option<StatedPeer>,
    /// The restore format it reads, where it stated one: its family and revision.
    pub restore_format: Option<(String, u64)>,
    /// The kind of virtualization its restore format names, where it names one.
    pub kind: Option<NodeKind>,
    /// The CPU templates it presents: its current one first, then the others it qualifies for.
    pub cpu_templates: Vec<String>,
    /// The memory it sells, in bytes.
    pub memory_bytes: u64,
}

/// A node's peer endpoint as its registration stated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatedPeer {
    /// The endpoint's ID.
    pub endpoint_id: String,
    /// The addresses a peer dials.
    pub direct_addresses: Vec<String>,
}

impl NodeEntry {
    /// The entry of a registry record, or `None` when the record is malformed.
    pub fn of_record(record: &NodeRecord) -> Option<Self> {
        Some(NodeEntry {
            node_id: NodeId::parse(&record.instance.node_id).ok()?,
            instance: record.instance.instance_uid,
            tag: NodeTag::parse(&record.node_tag).ok()?,
            control_origin: origin_of(&record.control_address),
            data_plane_address: record.data_plane_address.clone(),
            fact_address: record.fact_address.clone(),
            peer: record.peer.as_ref().map(|peer| StatedPeer {
                endpoint_id: peer.endpoint_id.clone(),
                direct_addresses: peer.direct_addresses.clone(),
            }),
            restore_format: record
                .restore_format
                .as_ref()
                .map(|f| (f.family.clone(), f.revision)),
            kind: record
                .restore_format
                .as_ref()
                .and_then(|format| kind_of(format.virt)),
            cpu_templates: std::iter::once(record.cpu.current_template.clone())
                .chain(
                    record
                        .cpu
                        .qualified_templates
                        .iter()
                        .filter(|t| **t != record.cpu.current_template)
                        .cloned(),
                )
                .collect(),
            memory_bytes: record.allocatable.get("memory").copied().unwrap_or(0),
        })
    }

    /// The peer the entry names.
    pub fn peer(&self) -> Peer {
        Peer::Node(self.node_id.to_string())
    }
}

/// The kind of node a restore format's `virt` names.
pub fn kind_of(virt: Option<agentrun_internal_api::models::Virt>) -> Option<NodeKind> {
    virt.map(|virt| match virt {
        agentrun_internal_api::models::Virt::Hardware => NodeKind::Hardware,
        agentrun_internal_api::models::Virt::Pvm => NodeKind::Pvm,
    })
}

/// The origin of a control address: an address with a scheme as it is, `host:port` over TLS.
pub fn origin_of(address: &str) -> String {
    if address.starts_with("http://") || address.starts_with("https://") {
        address.trim_end_matches('/').to_owned()
    } else {
        format!("https://{address}")
    }
}

/// One snapshot of the node table.
#[derive(Debug, Default)]
pub struct NodeView {
    loaded: bool,
    revision: u64,
    generation: u64,
    by_id: AHashMap<NodeId, Arc<NodeEntry>>,
    by_tag: AHashMap<NodeTag, NodeId>,
}

impl NodeView {
    /// Whether a registry snapshot has been installed.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// The registry revision installed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many snapshots the table installed before this one.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// A node by ID.
    pub fn get(&self, node: &NodeId) -> Option<&Arc<NodeEntry>> {
        self.by_id.get(node)
    }

    /// The node incarnation `(node, instance)`, if it is the admitted one.
    pub fn incarnation(
        &self,
        node: &str,
        instance: &agentrun_identity::Uuid,
    ) -> Option<&Arc<NodeEntry>> {
        let id = NodeId::parse(node).ok()?;
        self.by_id
            .get(&id)
            .filter(|entry| entry.instance == *instance)
    }

    /// The node a tag names.
    pub fn by_tag(&self, tag: &NodeTag) -> Option<&Arc<NodeEntry>> {
        self.by_tag.get(tag).and_then(|id| self.by_id.get(id))
    }

    /// Every node, by ID.
    pub fn nodes(&self) -> impl Iterator<Item = &Arc<NodeEntry>> {
        self.by_id.values()
    }

    /// The number of nodes.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether the table holds no node.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

/// The incarnations the configuration admits, with the tokens of each.
#[derive(Clone, Debug, Default)]
pub struct NodeAdmissions {
    admitted: AHashMap<NodeId, Admission>,
}

#[derive(Clone)]
struct Admission {
    instance: agentrun_identity::Uuid,
    control_token: Arc<str>,
}

impl std::fmt::Debug for Admission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the token.
        f.debug_struct("Admission")
            .field("instance", &self.instance)
            .finish_non_exhaustive()
    }
}

impl NodeAdmissions {
    /// No admitted node.
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits `instance` of `node`, presenting `control_token` to it.
    pub fn admit(
        &mut self,
        node: NodeId,
        instance: agentrun_identity::Uuid,
        control_token: Arc<str>,
    ) {
        self.admitted.insert(
            node,
            Admission {
                instance,
                control_token,
            },
        );
    }

    /// The admitted incarnation of a node.
    pub fn instance(&self, node: &NodeId) -> Option<agentrun_identity::Uuid> {
        self.admitted.get(node).map(|a| a.instance)
    }

    /// The control token of a node's admitted incarnation.
    pub fn control_token(
        &self,
        node: &NodeId,
        instance: &agentrun_identity::Uuid,
    ) -> Option<Arc<str>> {
        self.admitted
            .get(node)
            .filter(|a| a.instance == *instance)
            .map(|a| Arc::clone(&a.control_token))
    }
}

/// The node table: one writer installs the next snapshot whole.
#[derive(Debug, Default)]
pub struct NodeTable {
    view: ArcSwap<NodeView>,
}

impl NodeTable {
    /// A table that is not loaded.
    pub fn new() -> Self {
        Self::default()
    }

    /// The current snapshot.
    pub fn view(&self) -> Arc<NodeView> {
        self.view.load_full()
    }

    /// Installs a registry snapshot: the registered, admitted incarnations the configuration
    /// admits, each tag naming one node.
    pub fn install(&self, snapshot: &NodeRegistrySnapshot, admissions: &NodeAdmissions) {
        let generation = self.view.load().generation + 1;
        let mut view = NodeView {
            loaded: true,
            revision: snapshot.revision,
            generation,
            ..NodeView::default()
        };
        for record in &snapshot.nodes {
            if !record.admitted {
                continue;
            }
            let Some(entry) = NodeEntry::of_record(record) else {
                tracing::warn!(node = %record.instance.node_id, "a registry record does not parse");
                continue;
            };
            if admissions.instance(&entry.node_id) != Some(entry.instance) {
                continue;
            }
            if let Some(holder) = view.by_tag.get(&entry.tag)
                && *holder != entry.node_id
            {
                tracing::warn!(tag = %entry.tag, "two nodes carry one tag; the first is kept");
                continue;
            }
            view.by_tag.insert(entry.tag, entry.node_id.clone());
            view.by_id.insert(entry.node_id.clone(), Arc::new(entry));
        }
        self.view.store(Arc::new(view));
    }
}

/// A node's answer to a verb.
#[derive(Clone, Debug)]
pub struct NodeAnswer<T> {
    /// The status: `200`, or `202` for a verb that runs on.
    pub status: StatusCode,
    /// The body.
    pub body: T,
    /// Whether the node replayed an earlier request of the operation.
    pub replayed: bool,
}

/// The node control client.
#[derive(Debug)]
pub struct NodeClient {
    transport: Arc<dyn PeerTransport>,
    admissions: ArcSwap<NodeAdmissions>,
}

impl NodeClient {
    /// A client presenting the control tokens of `admissions`.
    pub fn new(transport: Arc<dyn PeerTransport>, admissions: NodeAdmissions) -> Self {
        NodeClient {
            transport,
            admissions: ArcSwap::from_pointee(admissions),
        }
    }

    /// Installs the admissions a reload read.
    pub fn set_admissions(&self, admissions: NodeAdmissions) {
        self.admissions.store(Arc::new(admissions));
    }

    /// The admitted incarnations.
    pub fn admissions(&self) -> Arc<NodeAdmissions> {
        self.admissions.load_full()
    }

    /// Sends one call to a node and answers its reply as it is.
    pub async fn send(
        &self,
        node: &NodeEntry,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
        deadline: Duration,
    ) -> Result<PeerReply> {
        let token = self
            .admissions
            .load()
            .control_token(&node.node_id, &node.instance)
            .ok_or_else(|| ApiError::Unreachable {
                peer: node.peer(),
                sent: false,
                reason: "the incarnation is not admitted".to_owned(),
                location: snafu::location!(),
            })?;
        let mut request = PeerRequest::new(method, path, deadline).bearer(token);
        if let Some(body) = body {
            request = request.json(body);
        }
        self.transport
            .send(&node.control_origin, request)
            .await
            .map_err(|no| ApiError::Unreachable {
                peer: node.peer(),
                sent: no.sent(),
                reason: no.to_string(),
                location: snafu::location!(),
            })
    }

    /// One verb whose success answers `T`; a non-success answer is the node's refusal.
    pub async fn verb<T: Validated + DeserializeOwned>(
        &self,
        node: &NodeEntry,
        method: Method,
        path: &InternalPath,
        body: Option<Vec<u8>>,
        deadline: Duration,
    ) -> Result<NodeAnswer<T>> {
        let reply = self.send(node, method, path, body, deadline).await?;
        if !reply.status.is_success() {
            return Err(refusal_of(node.peer(), &reply));
        }
        Ok(NodeAnswer {
            status: reply.status,
            replayed: replayed(&reply),
            body: decode_reply(node.peer(), &reply)?,
        })
    }
}

/// Whether a reply replays an earlier request.
pub fn replayed(reply: &PeerReply) -> bool {
    reply
        .headers
        .get(IDEMPOTENCY_REPLAYED)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"true"))
}

#[cfg(test)]
#[path = "nodes.test.rs"]
mod tests;
