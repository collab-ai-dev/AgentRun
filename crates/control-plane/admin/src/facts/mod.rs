//! The reap master's view of the nodes: one fact stream per admitted incarnation, held only while
//! this process holds the tenure. What the master round and the warm controller read of it:
//! contact evidence, each node's roster and drain progress, its idle warm stock, probes on the
//! held stream, and a dial of a node that has none ([`stream::StreamFacts`] in production).

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{NodeInstanceKey, NodeRecord};

pub mod dial;
#[cfg(any(test, feature = "test-support"))]
pub mod script;
pub mod stream;

pub use dial::Dialled;

/// A node incarnation as the facts name it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeIdentity {
    /// The node.
    pub node_id: String,
    /// Its incarnation.
    pub instance_uid: agentrun_identity::Uuid,
}

impl NodeIdentity {
    /// The identity of a registry row.
    pub fn of(record: &NodeRecord) -> Self {
        NodeIdentity {
            node_id: record.instance.node_id.clone(),
            instance_uid: record.instance.instance_uid,
        }
    }

    /// The identity of a wire key.
    pub fn of_key(key: &NodeInstanceKey) -> Self {
        NodeIdentity {
            node_id: key.node_id.clone(),
            instance_uid: key.instance_uid,
        }
    }

    /// The wire key of this identity.
    pub fn key(&self) -> NodeInstanceKey {
        NodeInstanceKey {
            node_id: self.node_id.clone(),
            instance_uid: self.instance_uid,
        }
    }
}

/// A sandbox's lifecycle state as a roster states it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RosterState {
    Creating,
    Restoring,
    Running,
    Snapshotting,
    Pausing,
    Paused,
    Resuming,
    Forking,
    RollingBack,
    Killing,
    Archiving,
    Quarantined,
    /// Idle warm stock.
    Warm,
    /// A state number this worker does not know.
    Other(u8),
}

impl RosterState {
    /// The state of a roster entry's number.
    pub fn of(number: u8) -> Self {
        match number {
            1 => RosterState::Creating,
            2 => RosterState::Restoring,
            3 => RosterState::Running,
            4 => RosterState::Snapshotting,
            5 => RosterState::Pausing,
            6 => RosterState::Paused,
            7 => RosterState::Resuming,
            8 => RosterState::Forking,
            9 => RosterState::RollingBack,
            10 => RosterState::Killing,
            11 => RosterState::Archiving,
            13 => RosterState::Quarantined,
            14 => RosterState::Warm,
            other => RosterState::Other(other),
        }
    }

    /// Whether a run in this state shows that the start which made it finished.
    pub fn shows_finished_restore(self) -> bool {
        match self {
            RosterState::Running
            | RosterState::Snapshotting
            | RosterState::Pausing
            | RosterState::Paused
            | RosterState::Forking
            | RosterState::RollingBack
            | RosterState::Archiving => true,
            RosterState::Creating
            | RosterState::Restoring
            | RosterState::Resuming
            | RosterState::Killing
            | RosterState::Quarantined
            | RosterState::Warm
            | RosterState::Other(_) => false,
        }
    }

    /// The state's text, as the deadline mirror records it.
    pub fn as_str(self) -> &'static str {
        match self {
            RosterState::Creating => "creating",
            RosterState::Restoring => "restoring",
            RosterState::Running => "running",
            RosterState::Snapshotting => "snapshotting",
            RosterState::Pausing => "pausing",
            RosterState::Paused => "paused",
            RosterState::Resuming => "resuming",
            RosterState::Forking => "forking",
            RosterState::RollingBack => "rolling_back",
            RosterState::Killing => "killing",
            RosterState::Archiving => "archiving",
            RosterState::Quarantined => "quarantined",
            RosterState::Warm => "warm",
            RosterState::Other(_) => "other",
        }
    }
}

/// One sandbox of a node's roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterSandbox {
    /// The sandbox ID.
    pub sandbox_id: String,
    /// Its tenant.
    pub tenant_id: String,
    /// Its tenancy.
    pub tenancy: u64,
    /// Its run, where it has one.
    pub execution: Option<agentrun_identity::Uuid>,
    /// Its state.
    pub state: RosterState,
    /// Its bucketed expiry in Unix milliseconds; `None` where the node states none.
    pub expires_at_ms: Option<i64>,
    /// Whether its birth tag is the reporting node's own.
    pub own_tag: bool,
}

/// How far a node's drain is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Drain {
    /// Admission is open.
    #[default]
    Open,
    /// Admission is closed and sandboxes remain.
    Draining,
    /// Admission is closed and nothing placed remains.
    Empty,
}

/// Idle warm stock of one tenant and key on one node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarmHolding {
    /// The tenant.
    pub tenant_id: String,
    /// The warm key.
    pub key: String,
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// The age of the oldest ready stock, as the node counts it.
    pub oldest_ready_age_secs: Option<u64>,
}

/// What this process's stream knows of one node incarnation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    /// The incarnation.
    pub node: NodeIdentity,
    /// The stream's opening inventory named this incarnation: only then is it evidence.
    pub verified: bool,
    /// The stream delivered its inventory, a full report and a roster reset.
    pub open: bool,
    /// Which of this process's streams this is. A node whose control process started again is
    /// heard on another one, and holds nothing that it was told before.
    pub stream: u64,
    /// When this process last received a frame (its wall clock).
    pub last_frame_ms: Option<i64>,
    /// When the last state report arrived (its wall clock).
    pub report_ms: Option<i64>,
    /// The node's beat.
    pub beat_ms: i64,
    /// The node's drain.
    pub drain: Drain,
    /// The node's roster, once a reset arrived. The same one until a change of it arrives, so who
    /// kept the last one sees by the pointer that nothing changed.
    pub roster: Option<Arc<Vec<RosterSandbox>>>,
    /// The node's idle warm stock.
    pub warm: Arc<Vec<WarmHolding>>,
}

impl NodeView {
    /// Whether the stream is open and spoke within three beats of `now_ms`.
    pub fn live(&self, now_ms: i64) -> bool {
        self.verified
            && self.open
            && self
                .last_frame_ms
                .is_some_and(|at| now_ms.saturating_sub(at) <= self.beat_ms.saturating_mul(3))
    }

    /// The roster, when it is complete and fresh at `now_ms`.
    pub fn fresh_roster(&self, now_ms: i64) -> Option<&[RosterSandbox]> {
        if self.live(now_ms) {
            self.roster.as_ref().map(|roster| roster.as_slice())
        } else {
            None
        }
    }
}

/// What a probe on a held stream found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// The node answered at `at_ms`.
    Answered {
        /// When the answer arrived.
        at_ms: i64,
    },
    /// The node did not answer on a verified stream until the time was over: evidence of
    /// unreachability.
    Unreachable,
    /// No verified stream is held: no evidence either way.
    NoStream,
}

/// The reap master's facts.
pub trait FactView: Send + Sync + 'static {
    /// Holds streams to exactly these admitted incarnations, dialling new ones and cancelling
    /// any whose incarnation left the list.
    fn watch(&self, nodes: &[NodeRecord]);

    /// Every watched node's view. It costs a pointer for a node of which nothing changed.
    fn views(&self) -> Vec<NodeView>;

    /// Probes a node on its held stream: sends an acknowledgement and waits up to `timeout`
    /// for the next frame.
    fn probe(&self, node: &NodeIdentity, timeout: Duration) -> impl Future<Output = Probe> + Send;

    /// Dials a node that this process holds no stream of, on a connection of its own, for at most
    /// `within`.
    fn dial(&self, node: &NodeRecord, within: Duration) -> impl Future<Output = Dialled> + Send;

    /// When this process last received a frame of a watched node (its wall clock).
    fn heard_at(&self, node: &NodeIdentity) -> Option<i64>;

    /// Closes every stream: the tenure ended.
    fn release(&self);
}
