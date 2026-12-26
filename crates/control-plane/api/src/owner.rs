//! `OwnerResolution`: how a replica turns a sandbox ID into its owner.
//!
//! 1. The tenant in the ID must be the caller's; another tenant's sandbox is `404`.
//! 2. The local view, then the shared directory: a routable hint whose node is in the node table
//!    says where to ask, or where to send a verb. It is no fact: the node judges. A node that says
//!    "not held" has the hint dropped by version, and resolution goes on from step 3.
//! 3. The node the ID's tag names, a guess, bounded by `tag_question_timeout_ms`; a run it holds
//!    is the owner and is published to the directory. A node this replica may not call is
//!    unavailable, never "not held".
//! 4. The anchor. Where there is none, only the node of step 3 can hold the run: an answer that it
//!    still owes is waited for, up to [`OWNER_PATIENCE`].
//!
//! Steps 3 and 4 take the word of the node that step 2 tried. They run once per sandbox and such
//! node per replica at a time (singleflight).
//!
//! That a sandbox is absent or over needs a proof: a node's control API, by a decoded answer, or
//! the anchor. A node that is silent, not in the table or not admitted proves nothing, and neither
//! does a table that a node's own answer shows to be old: that is `503`, with a [`Doubt`]. Of a tag
//! that names no node of the table, [`NodeRegistry::tag_node`] says whether the table is new enough
//! to prove it.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::{Entry, Hint, HintState, Owner, Version, Warm};
use agentrun_error::PublicCode;
use agentrun_identity::{SandboxId, TenantId};
use agentrun_internal_api::models::{
    ActiveAnchor, ArchivedAnchor, DeletedReason, InternalErrorCode, NodeSandboxLifecycle,
    NodeSandboxRecord, SandboxAnchor,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use http::{Method, StatusCode};
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::derived::Derived;
use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, Doubt, REPLICA_METRICS, ResolutionStep};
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
    /// A restore of it is pending: the anchor names the node that is to hold it, and no node's
    /// answer proves that it does.
    Restoring(Arc<ActiveAnchor>),
}

impl Resolved {
    /// Whether the sandbox is on its way to a node.
    pub fn is_restoring(&self) -> bool {
        match self {
            Resolved::Restoring(_) => true,
            Resolved::Node { record, .. } => {
                record.state == NodeSandboxLifecycle::CreatingFromArtifact
            }
            Resolved::Archived(_) => false,
        }
    }
}

/// The refusal of whoever needs the node of a sandbox whose restore is pending.
pub fn restoring() -> ApiError {
    ApiError::refused(
        PublicCode::Restoring,
        crate::error::generic_message(PublicCode::Restoring),
    )
}

/// What stands past the hints: the word of the node that a sandbox's tag names, then its anchor.
#[derive(Clone, Debug)]
pub enum Found {
    /// The node that made it holds the run.
    Held {
        node: Arc<NodeEntry>,
        record: Arc<NodeSandboxRecord>,
    },
    /// The run ended at the node that made it; with the row that says so, where it answered one.
    Ended {
        node: Arc<NodeEntry>,
        record: Option<Arc<NodeSandboxRecord>>,
    },
    /// That node does not hold it, or cannot be asked, and this is its anchor.
    Anchored(Arc<SandboxAnchor>),
    /// There is no such sandbox: with the node that a create of it would still reach.
    Absent(Option<Arc<NodeEntry>>),
}

/// Why a sandbox has no owner to route to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// No such sandbox for this tenant.
    NotFound,
    /// A tombstone, or the ended row of the node that ended the run.
    Gone,
    /// The tombstone of a sandbox that ended with its host.
    HostLost,
    /// Nobody can say now where it is, or its owner does not answer.
    OwnerUnavailable(Doubt),
    /// The node that its anchor names does not answer or is not in the table, and the anchor
    /// holds a replica of it, committed at this time.
    Replicated { doubt: Doubt, at_ms: i64 },
}

impl Unresolved {
    /// The public refusal.
    pub fn error(&self) -> ApiError {
        match self {
            Unresolved::NotFound => ApiError::refused(PublicCode::NotFound, "no such sandbox"),
            Unresolved::Gone => ApiError::refused(PublicCode::Gone, "the sandbox ended"),
            Unresolved::HostLost => ApiError::refused(
                PublicCode::Gone,
                "the sandbox ended: the machine that ran it was lost",
            ),
            Unresolved::OwnerUnavailable(doubt) => owner_unavailable(*doubt),
            Unresolved::Replicated { doubt, at_ms } => {
                owner_unavailable(*doubt).with_replicated_at(*at_ms)
            }
        }
    }
}

#[track_caller]
fn owner_unavailable(doubt: Doubt) -> ApiError {
    tracing::info!(reason = ?doubt, "the owner is unavailable");
    API_METRICS.owner_unavailable_total.with(doubt).inc();
    ApiError::refused(
        PublicCode::OwnerUnavailable,
        crate::error::generic_message(PublicCode::OwnerUnavailable),
    )
}

/// What a node said of a sandbox.
#[derive(Clone, Debug)]
pub enum Asked {
    /// It holds the run.
    Holds(Arc<NodeSandboxRecord>),
    /// The run ended there, as its ended row says.
    Ended(Option<Arc<NodeSandboxRecord>>),
    /// It does not hold it.
    NotHeld,
    /// It answered as a later incarnation than the node table names: the table is behind, and
    /// follows the registry within a second.
    Behind,
    /// No decoded answer.
    Unavailable(String),
}

/// The identity text of an instance, as directory owners name it.
pub fn instance_text(instance: &agentrun_identity::Uuid) -> String {
    instance.to_string()
}

/// What a node's read answer says of `sandbox` at `node`.
pub fn judge(node: &NodeEntry, sandbox: &SandboxId, record: NodeSandboxRecord) -> Asked {
    if record.sandbox_id != sandbox.to_string() || record.owner.node_id != node.node_id.as_str() {
        return Asked::NotHeld;
    }
    // An ended row outlives the process that wrote it, and the node states its present
    // incarnation in it: whichever the table names, the sandbox is over.
    if record.state == NodeSandboxLifecycle::TerminalLocal && record.ended_here == Some(true) {
        return Asked::Ended(Some(Arc::new(record)));
    }
    // A later boot has the higher instance.
    match record.owner.instance_uid.cmp(&node.instance) {
        Ordering::Greater => Asked::Behind,
        Ordering::Less => Asked::NotHeld,
        Ordering::Equal => match record.state {
            NodeSandboxLifecycle::TerminalLocal | NodeSandboxLifecycle::Warm => Asked::NotHeld,
            _ => Asked::Holds(Arc::new(record)),
        },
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
        (StatusCode::GONE, Some(InternalErrorCode::Gone)) => Asked::Ended(None),
        _ => Asked::Unavailable(refusal.to_string()),
    }
}

/// The directory entry of a run a node holds.
pub fn entry_of(node: &NodeEntry, record: &NodeSandboxRecord) -> Option<Entry> {
    let state = match record.state {
        NodeSandboxLifecycle::PausedLocalReady | NodeSandboxLifecycle::Archiving => {
            HintState::Paused
        }
        // A guest that still boots takes no more traffic than one whose memory still loads.
        NodeSandboxLifecycle::Creating
        | NodeSandboxLifecycle::CreatingFromArtifact
        | NodeSandboxLifecycle::Resuming => HintState::Restoring,
        NodeSandboxLifecycle::Running
        | NodeSandboxLifecycle::Snapshotting
        | NodeSandboxLifecycle::Pausing
        | NodeSandboxLifecycle::Forking
        | NodeSandboxLifecycle::RollingBack
        | NodeSandboxLifecycle::Killing
        | NodeSandboxLifecycle::Quarantined => HintState::Running,
        NodeSandboxLifecycle::TerminalLocal | NodeSandboxLifecycle::Warm => return None,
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

/// The node a hint names, which has not said yet that it holds the run.
#[derive(Clone, Debug)]
pub struct Hinted {
    /// The node.
    pub node: Arc<NodeEntry>,
    version: Version,
    step: ResolutionStep,
}

/// The node incarnation a request has turned to already, and what came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tried {
    /// It said that it does not hold the run.
    Disowned(agentrun_identity::Uuid),
    /// It did not answer.
    Unreached(agentrun_identity::Uuid),
}

impl Tried {
    fn instance(self) -> agentrun_identity::Uuid {
        let (Tried::Disowned(instance) | Tried::Unreached(instance)) = self;
        instance
    }
}

/// The refusal of a sandbox with no owner to route to, counted.
pub(crate) fn unresolved(why: Unresolved) -> ApiError {
    API_METRICS
        .owner_resolutions_total
        .with(ResolutionStep::Unresolved)
        .inc();
    why.error()
}

/// How long a node that an anchor names has for its answer.
pub(crate) const OWNER_PATIENCE: Duration = Duration::from_secs(1);

/// What the tag proves where the anchor says nothing.
enum Birth {
    /// The node it names does not hold the run.
    Disowned(Arc<NodeEntry>),
    /// No registered node bears it.
    NoNode,
    /// Nothing.
    Doubt(Doubt),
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
    /// One lookup past the hints for each sandbox and node left out of it.
    flights: FlightGroup<(SandboxId, Option<Tried>), std::result::Result<Resolved, Unresolved>>,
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

    /// Publishes what `node` says that it runs to the local view and the directory writer, as far as
    /// its word goes: the ID of a run that it made bears its tag, and a run that was restored there
    /// is led to it already. Whoever has read the anchor calls [`Self::publish_anchored`].
    pub fn publish(&self, node: &NodeEntry, record: &NodeSandboxRecord) {
        let Some(entry) = entry_of(node, record) else {
            return;
        };
        let Ok(sandbox) = SandboxId::parse(&entry.sandbox_id) else {
            return;
        };
        let Version { tenancy, owner, .. } = &entry.version;
        let vouched = if *tenancy == 0 {
            sandbox.tag() == node.tag
        } else {
            let view = self.derived.view().snapshot();
            view.find(&sandbox)
                .is_some_and(|held| held.tenancy() == *tenancy && *held.owner() == *owner)
        };
        if vouched {
            self.lead_to(entry);
        } else {
            tracing::debug!(%sandbox, node = %node.node_id, tenancy, "a node's word alone leads nobody to it");
        }
    }

    /// Publishes a run at `node`, which the anchor names as its owner at `tenancy`.
    pub(crate) fn publish_anchored(
        &self,
        node: &NodeEntry,
        record: &NodeSandboxRecord,
        tenancy: &str,
    ) {
        if record.tenancy == tenancy
            && let Some(entry) = entry_of(node, record)
        {
            self.lead_to(entry);
        }
    }

    fn lead_to(&self, entry: Entry) {
        if let Err(error) = self.derived.publish(entry) {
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

    /// The node a hint names for `sandbox`, which nobody has asked yet: the first to be asked, or
    /// to get a verb that it then judges itself.
    pub async fn hinted(&self, caller: TenantId, sandbox: &SandboxId) -> Result<Option<Hinted>> {
        self.hint_of(caller, sandbox).await.map_err(unresolved)
    }

    /// Whether callers were led to the run that the pending restore of `active` makes: the directory
    /// names it, as one that serves. It may have done work since that only its node knows of.
    pub(crate) async fn was_handed_out(&self, sandbox: &SandboxId, active: &ActiveAnchor) -> bool {
        let is_the_run = |owner: &Owner| {
            owner.node_id == active.owner.node_id
                && owner.instance == instance_text(&active.owner.instance_uid)
        };
        match self.derived.lookup(sandbox, is_the_run).await {
            Hint::Local(entry) | Hint::Shared(entry) => {
                is_the_run(&entry.version.owner)
                    && active.tenancy.parse() == Ok(entry.version.tenancy)
                    && entry.state != HintState::Restoring
            }
            Hint::None => false,
        }
    }

    async fn hint_of(
        &self,
        caller: TenantId,
        sandbox: &SandboxId,
    ) -> std::result::Result<Option<Hinted>, Unresolved> {
        if sandbox.tenant() != caller {
            return Err(Unresolved::NotFound);
        }
        let view = self.nodes().view();
        if !view.is_loaded() {
            return Err(Unresolved::OwnerUnavailable(Doubt::TableUnread));
        }
        let known = |owner: &Owner| {
            agentrun_identity::Uuid::parse(&owner.instance)
                .is_ok_and(|instance| view.incarnation(&owner.node_id, &instance).is_some())
        };
        let (entry, step) = match self.derived.lookup(sandbox, known).await {
            Hint::Local(entry) => (entry, ResolutionStep::LocalView),
            Hint::Shared(entry) => (entry, ResolutionStep::Directory),
            Hint::None => return Ok(None),
        };
        let owner = &entry.version.owner;
        let node = agentrun_identity::Uuid::parse(&owner.instance)
            .ok()
            .and_then(|instance| view.incarnation(&owner.node_id, &instance));
        Ok(node.map(|node| Hinted {
            node: Arc::clone(node),
            version: entry.version,
            step,
        }))
    }

    /// Notes that the hinted node answered for the run.
    pub fn held(&self, hinted: &Hinted) {
        API_METRICS.owner_resolutions_total.with(hinted.step).inc();
    }

    /// Drops a hint that its node disowned, or whose run is over; the node is then left out of
    /// the lookup that goes on.
    pub fn disowned(&self, sandbox: &SandboxId, hinted: Hinted) -> Tried {
        self.forget(sandbox, hinted.version);
        Tried::Disowned(hinted.node.instance)
    }

    /// What the refusal of a verb by the node a hint named means for the request: where the node
    /// disowns the run, or received nothing, the lookup goes on without that node. Every other
    /// refusal is the answer: the verb may have run there, so no other node may get it.
    pub fn refused(&self, sandbox: &SandboxId, hinted: Hinted, error: ApiError) -> Result<Tried> {
        let instance = hinted.node.instance;
        if let ApiError::Unreachable { sent: false, .. } = &error {
            tracing::debug!(%sandbox, %error, "a hinted node was not reached");
            return Ok(Tried::Unreached(instance));
        }
        match error.peer_code() {
            Some(InternalErrorCode::NotFound) => Ok(self.disowned(sandbox, hinted)),
            Some(InternalErrorCode::Gone) => {
                self.forget(sandbox, hinted.version);
                Err(error)
            }
            _ => Err(error),
        }
    }

    /// Resolves the owner of `sandbox` for `caller`: the hinted node has `patience` for its answer.
    pub async fn resolve(
        &self,
        caller: TenantId,
        sandbox: SandboxId,
        patience: Duration,
    ) -> Result<Resolved> {
        let hinted = self.hinted(caller, &sandbox).await?;
        let Some(hinted) = hinted else {
            return self.past_hints(sandbox, None).await;
        };
        let instance = hinted.node.instance;
        let tried = match ask(&self.client, &hinted.node, &sandbox, patience).await {
            Asked::Holds(record) => {
                self.held(&hinted);
                return Ok(Resolved::Node {
                    node: hinted.node,
                    record,
                });
            }
            Asked::Behind => {
                return Err(unresolved(Unresolved::OwnerUnavailable(Doubt::TableBehind)));
            }
            Asked::Ended(_) => {
                self.forget(&sandbox, hinted.version);
                return Err(unresolved(Unresolved::Gone));
            }
            Asked::NotHeld => self.disowned(&sandbox, hinted),
            Asked::Unavailable(why) => {
                tracing::debug!(%sandbox, reason = %why, "a hinted node did not answer");
                Tried::Unreached(instance)
            }
        };
        self.past_hints(sandbox, Some(tried)).await
    }

    /// Resolves the owner of `sandbox`, a sandbox of the caller's, from the node its tag names and
    /// from its anchor. The node that was `tried` is taken at its word.
    pub async fn past_hints(&self, sandbox: SandboxId, tried: Option<Tried>) -> Result<Resolved> {
        self.flights
            .run((sandbox, tried), || self.tag_and_anchor(sandbox, tried))
            .await
            .map_err(unresolved)
    }

    async fn tag_and_anchor(
        &self,
        sandbox: SandboxId,
        tried: Option<Tried>,
    ) -> std::result::Result<Resolved, Unresolved> {
        match self.place(sandbox, tried).await? {
            Found::Held { node, record } => Ok(Resolved::Node { node, record }),
            Found::Ended { .. } => Err(Unresolved::Gone),
            Found::Absent(_) => Err(Unresolved::NotFound),
            Found::Anchored(anchor) => {
                let resolved = self.owner_of(sandbox, &anchor, tried).await;
                if resolved.is_ok() {
                    API_METRICS
                        .owner_resolutions_total
                        .with(ResolutionStep::Anchor)
                        .inc();
                }
                resolved
            }
        }
    }

    /// What stands past the hints of `sandbox`, a sandbox of the caller's. The node that was
    /// `tried` is taken at its word.
    pub(crate) async fn place(
        &self,
        sandbox: SandboxId,
        tried: Option<Tried>,
    ) -> std::result::Result<Found, Unresolved> {
        if self.absent.holds(&sandbox, self.clock.monotonic_ns()) {
            return Ok(Found::Absent(None));
        }
        let tried_at = |node: &NodeEntry| tried.filter(|tried| tried.instance() == node.instance);
        let mut owed = None;
        let mut birth = match self.registry.tag_node(&sandbox).await {
            TagNode::Node(node) => match tried_at(&node) {
                Some(Tried::Disowned(_)) => Birth::Disowned(node),
                Some(Tried::Unreached(_)) => Birth::Doubt(Doubt::BirthNodeSilent),
                None => {
                    let asked = Arc::clone(&node);
                    let patience = self.tag_timeout.max(OWNER_PATIENCE);
                    let mut question =
                        Box::pin(
                            async move { ask(&self.client, &asked, &sandbox, patience).await },
                        );
                    match tokio::time::timeout(self.tag_timeout, &mut question).await {
                        Ok(answer) => match self.heard(sandbox, node, answer) {
                            Ok(found) => return Ok(found),
                            Err(birth) => birth,
                        },
                        Err(_) => {
                            owed = Some((node, question));
                            Birth::Doubt(Doubt::BirthNodeSilent)
                        }
                    }
                }
            },
            TagNode::NotCallable(_) => Birth::Doubt(Doubt::NotAdmitted),
            TagNode::Unknown => Birth::NoNode,
            TagNode::Behind => return Err(Unresolved::OwnerUnavailable(Doubt::TableBehind)),
        };
        let mut anchor = self.anchor_of(sandbox).await?;
        if anchor.is_none()
            && let Some((node, question)) = owed
        {
            birth = match self.heard(sandbox, node, question.await) {
                Ok(found) => return Ok(found),
                Err(birth) => birth,
            };
            // A run is anchored before it leaves its node, which it may have done since.
            if matches!(birth, Birth::Disowned(_)) {
                anchor = self.anchor_of(sandbox).await?;
            }
        }
        match (anchor, birth) {
            (Some(anchor), _) => Ok(Found::Anchored(Arc::new(anchor))),
            (None, Birth::Disowned(node)) => Ok(Found::Absent(Some(node))),
            (None, Birth::NoNode) => {
                self.absent.insert(sandbox, self.clock.monotonic_ns());
                Ok(Found::Absent(None))
            }
            (None, Birth::Doubt(doubt)) => Err(Unresolved::OwnerUnavailable(doubt)),
        }
    }

    /// What `answer` of `node`, which the tag of `sandbox` names, settles; else what it leaves open.
    fn heard(
        &self,
        sandbox: SandboxId,
        node: Arc<NodeEntry>,
        answer: Asked,
    ) -> std::result::Result<Found, Birth> {
        match answer {
            Asked::Holds(record) => {
                self.publish(&node, &record);
                API_METRICS
                    .owner_resolutions_total
                    .with(ResolutionStep::TagNode)
                    .inc();
                Ok(Found::Held { node, record })
            }
            Asked::Ended(record) => Ok(Found::Ended { node, record }),
            Asked::NotHeld => Err(Birth::Disowned(node)),
            Asked::Behind => Err(Birth::Doubt(Doubt::TableBehind)),
            Asked::Unavailable(why) => {
                tracing::debug!(%sandbox, reason = %why, "a tag node did not answer");
                Err(Birth::Doubt(Doubt::BirthNodeSilent))
            }
        }
    }

    async fn anchor_of(
        &self,
        sandbox: SandboxId,
    ) -> std::result::Result<Option<SandboxAnchor>, Unresolved> {
        self.store.anchor(&sandbox).await.map_err(|error| {
            tracing::info!(%sandbox, %error, "an anchor was not read");
            Unresolved::OwnerUnavailable(Doubt::AnchorUnread)
        })
    }

    /// Where `anchor` says that its sandbox is.
    async fn owner_of(
        &self,
        sandbox: SandboxId,
        anchor: &SandboxAnchor,
        tried: Option<Tried>,
    ) -> std::result::Result<Resolved, Unresolved> {
        match anchor {
            SandboxAnchor::DeletedAnchor(tombstone) => Err(match tombstone.reason {
                DeletedReason::HostLost => Unresolved::HostLost,
                DeletedReason::Killed | DeletedReason::Expired => Unresolved::Gone,
            }),
            SandboxAnchor::ArchivedAnchor(archived) => {
                Ok(Resolved::Archived(Arc::new(archived.clone())))
            }
            SandboxAnchor::ActiveAnchor(active) => {
                if active.pending.is_some() {
                    return Ok(Resolved::Restoring(Arc::new(active.clone())));
                }
                let doubt = |doubt| {
                    Err(match &active.replica {
                        Some(replica) => Unresolved::Replicated {
                            doubt,
                            at_ms: replica.committed_at,
                        },
                        None => Unresolved::OwnerUnavailable(doubt),
                    })
                };
                let view = self.nodes().view();
                let owner = view
                    .incarnation(&active.owner.node_id, &active.owner.instance_uid)
                    .cloned();
                let Some(node) = owner else {
                    return doubt(Doubt::OwnerNotInTable);
                };
                if tried == Some(Tried::Unreached(node.instance)) {
                    return doubt(Doubt::OwnerSilent);
                }
                // A node that disowned the run before the anchor was read is asked again: the run
                // may have been restored there in between.
                match ask(&self.client, &node, &sandbox, OWNER_PATIENCE).await {
                    Asked::Holds(record) => {
                        self.publish_anchored(&node, &record, &active.tenancy);
                        Ok(Resolved::Node { node, record })
                    }
                    Asked::Ended(_) => Err(Unresolved::Gone),
                    // The run is over, and its tombstone was not written: the very incarnation the
                    // anchor names says so.
                    Asked::NotHeld => Err(Unresolved::NotFound),
                    // That incarnation is gone, and its sandboxes are being recovered.
                    Asked::Behind => doubt(Doubt::TableBehind),
                    Asked::Unavailable(_) => doubt(Doubt::OwnerSilent),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "owner.test.rs"]
mod tests;
