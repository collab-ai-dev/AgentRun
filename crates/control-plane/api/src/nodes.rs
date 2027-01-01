//! A node as a replica knows it, and the node control client.
//!
//! The client calls a node's control routes with the cell's control token for that node, each verb
//! within its deadline class, and reads a replay from the node's `Idempotency-Replayed` header.
//! The table of the nodes is [`crate::registry`]'s.

use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::NodeCapability;
use agentrun_identity::{NodeId, NodeTag};
use agentrun_internal_api::models::NodeRecord;
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::validate::Validated;
use agentrun_scheduling::NodeKind;
use ahash::AHashMap;
use arc_swap::ArcSwap;
use http::{Method, StatusCode};
use serde::de::DeserializeOwned;
use tokio::sync::Semaphore;

use crate::addresses::origin_of;
use crate::answer::IDEMPOTENCY_REPLAYED;
use crate::error::{ApiError, Peer, Result};
pub use crate::registry::{NodeTable, NodeView};
use crate::store::{decode_reply, refusal_of};
use crate::transport::{PeerReply, PeerRequest, PeerTransport};

/// Reads, patch, a fork source's seal, a release of an artifact, export reads, warm listing.
pub const FAST: Duration = Duration::from_secs(15);

/// The longest a connection that is opened ahead takes, and how many are opened at a time.
const OPEN: Duration = Duration::from_secs(2);
const OPENS: usize = 32;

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
    /// The name of the network link it gives its guests, where it gives one.
    pub guest_link: Option<String>,
    /// The kind of virtualization its restore format names, where it names one.
    pub kind: Option<NodeKind>,
    /// The CPU templates it presents: its current one first, then the others it qualifies for.
    pub cpu_templates: Vec<String>,
    /// The memory it sells, in bytes.
    pub memory_bytes: u64,
    /// Whether it takes the disk of a guest that runs on, apart from its memory.
    pub captures_disks: bool,
    /// What its guests are: which operations they take.
    pub guests: &'static agentrun_artifact_format::GuestProfile,
    /// Whether it builds toolkit images.
    pub builds_toolkits: bool,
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
            control_origin: origin_of(&record.control_address).ok()?.as_str().to_owned(),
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
            guest_link: (record.restore_format.as_ref()).and_then(|f| f.guest_link.clone()),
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
            guests: crate::guests::profile_among(&record.capabilities),
            captures_disks: record
                .capabilities
                .contains(&NodeCapability::DiskCapture.to_string()),
            builds_toolkits: record
                .capabilities
                .contains(&NodeCapability::ToolkitBuild.to_string()),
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
    opens: Semaphore,
}

impl NodeClient {
    /// A client presenting the control tokens of `admissions`.
    pub fn new(transport: Arc<dyn PeerTransport>, admissions: Arc<NodeAdmissions>) -> Self {
        NodeClient {
            transport,
            admissions: ArcSwap::new(admissions),
            opens: Semaphore::new(OPENS),
        }
    }

    /// Opens the kept connection to the control routes of `node`, so that the first kill, pause or
    /// read it is sent waits for no handshake. Its health answer needs no token and tells nothing
    /// here; where nothing answers, the first call dials again.
    pub async fn open(&self, node: &NodeEntry) {
        let Ok(_place) = self.opens.acquire().await else {
            return;
        };
        let probe = PeerRequest::new(Method::GET, &InternalPath::new("/livez"), OPEN);
        if let Err(no) = self.transport.send(&node.control_origin, probe).await {
            tracing::debug!(node = %node.node_id, reason = %no, "no connection opened ahead");
        }
    }

    /// Takes the admissions of a configuration.
    pub fn set_admissions(&self, admissions: Arc<NodeAdmissions>) {
        self.admissions.store(admissions);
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
        answer_of(node, &reply)
    }
}

/// What a success of `node` says.
pub fn answer_of<T: Validated + DeserializeOwned>(
    node: &NodeEntry,
    reply: &PeerReply,
) -> Result<NodeAnswer<T>> {
    Ok(NodeAnswer {
        status: reply.status,
        replayed: replayed(reply),
        body: decode_reply(node.peer(), reply)?,
    })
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
