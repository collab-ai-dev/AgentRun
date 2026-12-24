//! `OwnerResolution`: how a replica turns a sandbox ID into its owner.
//!
//! 1. The tenant in the ID must be the caller's; another tenant's sandbox is `404`.
//! 2. The local view, then the shared directory: a routable hint whose node is in the node table
//!    is the candidate, and proves itself only when its node answers. A node that says "not held"
//!    has the hint dropped by version, and resolution goes on from step 3.
//! 3. The node the ID's tag names, bounded by `tag_question_timeout_ms`; a run it holds is the
//!    owner and is published to the directory. A node this replica may not call is unavailable,
//!    never "not held".
//! 4. The anchor.
//!
//! Steps 3 and 4 run once per sandbox per replica at a time (singleflight). Only a node's control
//! API, by a decoded answer, or the anchor can make a sandbox absent. Of a tag that names no node
//! of the table, [`NodeRegistry::tag_node`] says whether the table is new enough to prove it.

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::{Entry, Hint, HintState, Owner, Version, Warm};
use agentrun_error::PublicCode;
use agentrun_identity::{SandboxId, TenantId};
use agentrun_internal_api::models::{
    ArchivedAnchor, InternalErrorCode, NodeSandboxLifecycle, NodeSandboxRecord, SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use http::{Method, StatusCode};
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::derived::Derived;
use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, REPLICA_METRICS, ResolutionStep};
use crate::nodes::{NodeClient, NodeEntry, NodeTable};
use crate::registry::{NodeRegistry, TagNode};
use crate::store::{StoreClient, decode_reply, refusal_of};

/// Where a sandbox is.
#[derive(Clone, Debug)]
pub enum Resolved {
    /// The node that holds the run, with the record it answered.
    Node {
        node: Arc<NodeEntry>,
        record: Arc<NodeSandboxRecord>,
    },
    /// Archived: its checkpoint has no owner node.
    Archived(Arc<ArchivedAnchor>),
}

/// Why a sandbox has no owner to route to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// No such sandbox for this tenant.
    NotFound,
    /// A tombstone, or the ended row of the node that ended the run.
    Gone,
    /// The owner cannot be reached now.
    OwnerUnavailable(String),
    /// A restore of the sandbox is pending.
    Restoring,
}

impl Unresolved {
    /// The public refusal.
    pub fn error(&self) -> ApiError {
        match self {
            Unresolved::NotFound => ApiError::refused(PublicCode::NotFound, "no such sandbox"),
            Unresolved::Gone => ApiError::refused(PublicCode::Gone, "the sandbox ended"),
            Unresolved::OwnerUnavailable(why) => {
                tracing::info!(reason = %why, "the owner is unavailable");
                ApiError::refused(
                    PublicCode::OwnerUnavailable,
                    crate::error::generic_message(PublicCode::OwnerUnavailable),
                )
            }
            Unresolved::Restoring => ApiError::refused(
                PublicCode::Restoring,
                crate::error::generic_message(PublicCode::Restoring),
            ),
        }
    }
}

/// What a node said of a sandbox.
#[derive(Clone, Debug)]
pub enum Asked {
    /// It holds the run.
    Holds(Arc<NodeSandboxRecord>),
    /// Its ended row says the run ended there.
    Ended,
    /// It does not hold it.
    NotHeld,
    /// No decoded answer.
    Unavailable(String),
}

/// The identity text of an instance, as directory owners name it.
pub fn instance_text(instance: &agentrun_identity::Uuid) -> String {
    instance.to_string()
}

/// What a node's read answer says of `sandbox` at `node`.
pub fn judge(node: &NodeEntry, sandbox: &SandboxId, record: NodeSandboxRecord) -> Asked {
    let sandbox_text = sandbox.to_string();
    if record.sandbox_id != sandbox_text
        || record.owner.node_id != node.node_id.as_str()
        || record.owner.instance_uid != node.instance
    {
        return Asked::NotHeld;
    }
    match record.state {
        NodeSandboxLifecycle::TerminalLocal => {
            if record.ended_here == Some(true) {
                Asked::Ended
            } else {
                Asked::NotHeld
            }
        }
        NodeSandboxLifecycle::Warm => Asked::NotHeld,
        _ => Asked::Holds(Arc::new(record)),
    }
}

/// Asks `node` for its record of `sandbox`, within `timeout`.
pub async fn ask(
    client: &NodeClient,
    node: &NodeEntry,
    sandbox: &SandboxId,
    timeout: Duration,
) -> Asked {
    let path = InternalPath::new("/internal/v1/sandboxes")
        .segment(sandbox)
        .query("tenant_id", sandbox.tenant());
    let reply = match client.send(node, Method::GET, &path, None, timeout).await {
        Ok(reply) => reply,
        Err(error) => return Asked::Unavailable(error.to_string()),
    };
    if reply.status.is_success() {
        return match decode_reply::<NodeSandboxRecord>(node.peer(), &reply) {
            Ok(record) => judge(node, sandbox, record),
            Err(error) => Asked::Unavailable(error.to_string()),
        };
    }
    let refusal = refusal_of(node.peer(), &reply);
    match (reply.status, refusal.peer_code()) {
        (StatusCode::NOT_FOUND, Some(InternalErrorCode::NotFound)) => Asked::NotHeld,
        (StatusCode::GONE, Some(InternalErrorCode::Gone)) => Asked::Ended,
        _ => Asked::Unavailable(refusal.to_string()),
    }
}

/// The directory entry of a run a node holds.
pub fn entry_of(node: &NodeEntry, record: &NodeSandboxRecord) -> Option<Entry> {
    let state = match record.state {
        NodeSandboxLifecycle::PausedLocalReady | NodeSandboxLifecycle::Archiving => {
            HintState::Paused
        }
        NodeSandboxLifecycle::CreatingFromArtifact | NodeSandboxLifecycle::Resuming => {
            HintState::Restoring
        }
        NodeSandboxLifecycle::TerminalLocal | NodeSandboxLifecycle::Warm => return None,
        _ => HintState::Running,
    };
    Some(Entry {
        sandbox_id: record.sandbox_id.clone(),
        data_plane_address: node.data_plane_address.clone(),
        state,
        // A node's row names its stock key until a take hands it over.
        warm: record.warm_key.as_ref().map(|_| Warm::Idle),
        version: Version {
            tenancy: record.tenancy.parse().ok()?,
            owner: Owner {
                node_id: node.node_id.to_string(),
                instance: instance_text(&node.instance),
            },
            seq: record.seq.parse().ok()?,
        },
    })
}

/// What the tag node said.
enum TagSaid {
    NotHeld,
    Unavailable(String),
    /// No registered node bears the tag.
    NoNode,
}

/// The sandboxes found absent a moment ago: a client that asks again and again for one no node
/// can have made costs the store one read a second.
#[derive(Debug, Default)]
struct Absent {
    until_ns: Mutex<AHashMap<SandboxId, u64>>,
}

impl Absent {
    /// The most sandboxes remembered.
    const MAX: usize = 4_096;
    /// How long each is, in nanoseconds.
    const FOR_NS: u64 = 1_000_000_000;

    fn holds(&self, sandbox: &SandboxId, now_ns: u64) -> bool {
        self.until_ns
            .lock()
            .get(sandbox)
            .is_some_and(|until| now_ns < *until)
    }

    fn insert(&self, sandbox: SandboxId, now_ns: u64) {
        let mut absent = self.until_ns.lock();
        if absent.len() >= Self::MAX {
            absent.retain(|_, until| now_ns < *until);
            if absent.len() >= Self::MAX {
                absent.clear();
            }
        }
        absent.insert(sandbox, now_ns.saturating_add(Self::FOR_NS));
    }
}

/// The owner resolver of a replica.
#[derive(Debug)]
pub struct OwnerResolution {
    registry: Arc<NodeRegistry>,
    client: Arc<NodeClient>,
    store: Arc<StoreClient>,
    derived: Arc<Derived>,
    clock: Arc<dyn Clock>,
    tag_timeout: Duration,
    flights: FlightGroup<SandboxId, std::result::Result<Resolved, Unresolved>>,
    absent: Absent,
}

impl OwnerResolution {
    /// A resolver over the replica's node registry, node client, store client and derived state.
    pub fn new(
        registry: Arc<NodeRegistry>,
        client: Arc<NodeClient>,
        store: Arc<StoreClient>,
        derived: Arc<Derived>,
        clock: Arc<dyn Clock>,
        tag_timeout: Duration,
    ) -> Self {
        OwnerResolution {
            registry,
            client,
            store,
            derived,
            clock,
            tag_timeout,
            flights: FlightGroup::new(),
            absent: Absent::default(),
        }
    }

    /// The node registry.
    pub fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    /// The node table.
    pub fn nodes(&self) -> &Arc<NodeTable> {
        self.registry.table()
    }

    /// Publishes the run a node holds to the local view and the directory writer.
    pub fn publish(&self, node: &NodeEntry, record: &NodeSandboxRecord) {
        if let Some(entry) = entry_of(node, record)
            && let Err(error) = self.derived.publish(entry)
        {
            tracing::warn!(error = ?error, "a directory entry is refused");
        }
    }

    /// States what this replica's view of the directory holds.
    pub fn note_directory(&self) {
        let view = self.derived.view();
        for (gauge, count) in [
            (&REPLICA_METRICS.directory_entries, view.snapshot().len()),
            (&REPLICA_METRICS.directory_owners, view.owners()),
        ] {
            gauge.set(i64::try_from(count).unwrap_or(i64::MAX));
        }
    }

    /// Drops a hint of `node` by the version of `record`, or every hint of `sandbox` at `version`.
    pub fn forget(&self, sandbox: &SandboxId, version: Version) {
        self.derived.remove(sandbox, version);
    }

    /// Resolves the owner of `sandbox` for `caller`.
    pub async fn resolve(&self, caller: TenantId, sandbox: SandboxId) -> Result<Resolved> {
        self.resolve_inner(caller, sandbox).await.map_err(|why| {
            API_METRICS
                .owner_resolutions_total
                .with(ResolutionStep::Unresolved)
                .inc();
            why.error()
        })
    }

    async fn resolve_inner(
        &self,
        caller: TenantId,
        sandbox: SandboxId,
    ) -> std::result::Result<Resolved, Unresolved> {
        if sandbox.tenant() != caller {
            return Err(Unresolved::NotFound);
        }
        let view = self.nodes().view();
        if !view.is_loaded() {
            return Err(Unresolved::OwnerUnavailable(
                "the node table is not loaded".to_owned(),
            ));
        }
        let (hint, step) = match self.derived.lookup(&sandbox).await {
            Hint::Local(entry) => (Some(entry), ResolutionStep::LocalView),
            Hint::Shared(entry) => (Some(entry), ResolutionStep::Directory),
            Hint::None => (None, ResolutionStep::TagNode),
        };
        if let Some(entry) = hint {
            let node = agentrun_identity::Uuid::parse(&entry.version.owner.instance)
                .ok()
                .and_then(|instance| view.incarnation(&entry.version.owner.node_id, &instance))
                .cloned();
            if let Some(node) = node {
                match ask(&self.client, &node, &sandbox, self.tag_timeout).await {
                    Asked::Holds(record) => {
                        API_METRICS.owner_resolutions_total.with(step).inc();
                        return Ok(Resolved::Node { node, record });
                    }
                    Asked::Ended => {
                        self.forget(&sandbox, entry.version);
                        return Err(Unresolved::Gone);
                    }
                    Asked::NotHeld => self.forget(&sandbox, entry.version),
                    Asked::Unavailable(why) => {
                        tracing::debug!(sandbox = %sandbox, reason = %why, "a hinted node did not answer");
                    }
                }
            }
        }
        self.flights
            .run(sandbox, || self.tag_and_anchor(sandbox))
            .await
    }

    async fn tag_and_anchor(
        &self,
        sandbox: SandboxId,
    ) -> std::result::Result<Resolved, Unresolved> {
        if self.absent.holds(&sandbox, self.clock.monotonic_ns()) {
            return Err(Unresolved::NotFound);
        }
        let said = match self.registry.tag_node(&sandbox).await {
            TagNode::Node(node) => match ask(&self.client, &node, &sandbox, self.tag_timeout).await
            {
                Asked::Holds(record) => {
                    self.publish(&node, &record);
                    API_METRICS
                        .owner_resolutions_total
                        .with(ResolutionStep::TagNode)
                        .inc();
                    return Ok(Resolved::Node { node, record });
                }
                Asked::Ended => return Err(Unresolved::Gone),
                Asked::NotHeld => TagSaid::NotHeld,
                Asked::Unavailable(why) => TagSaid::Unavailable(why),
            },
            TagNode::NotCallable(node) => TagSaid::Unavailable(format!(
                "node {node} is registered, and this replica's configuration does not admit its \
                 incarnation"
            )),
            TagNode::Unknown => TagSaid::NoNode,
            TagNode::Behind => {
                return Err(Unresolved::OwnerUnavailable(
                    "the node table may be older than the sandbox's node".to_owned(),
                ));
            }
        };
        let anchor = self
            .store
            .anchor(&sandbox)
            .await
            .map_err(|error| Unresolved::OwnerUnavailable(error.to_string()))?;
        let resolved = match anchor {
            None => match said {
                TagSaid::NotHeld => Err(Unresolved::NotFound),
                TagSaid::NoNode => {
                    self.absent.insert(sandbox, self.clock.monotonic_ns());
                    Err(Unresolved::NotFound)
                }
                TagSaid::Unavailable(why) => Err(Unresolved::OwnerUnavailable(why)),
            },
            Some(SandboxAnchor::DeletedAnchor(_)) => Err(Unresolved::Gone),
            Some(SandboxAnchor::ArchivedAnchor(archived)) => {
                Ok(Resolved::Archived(Arc::new(archived)))
            }
            Some(SandboxAnchor::ActiveAnchor(active)) => {
                if active.pending.is_some() {
                    return Err(Unresolved::Restoring);
                }
                let view = self.nodes().view();
                let Some(node) = view
                    .incarnation(&active.owner.node_id, &active.owner.instance_uid)
                    .cloned()
                else {
                    return Err(Unresolved::OwnerUnavailable(
                        "the anchor's owner is not in the node table".to_owned(),
                    ));
                };
                match ask(&self.client, &node, &sandbox, self.tag_timeout).await {
                    Asked::Holds(record) => {
                        self.publish(&node, &record);
                        Ok(Resolved::Node { node, record })
                    }
                    Asked::Ended => Err(Unresolved::Gone),
                    Asked::NotHeld | Asked::Unavailable(_) => Err(Unresolved::OwnerUnavailable(
                        "the anchor's owner does not answer for the run".to_owned(),
                    )),
                }
            }
        };
        if resolved.is_ok() {
            API_METRICS
                .owner_resolutions_total
                .with(ResolutionStep::Anchor)
                .inc();
        }
        resolved
    }
}

#[cfg(test)]
#[path = "owner.test.rs"]
mod tests;
