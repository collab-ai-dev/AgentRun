//! Transport-independent scheduling vocabulary and state machines, and the pure replayable policy.
//!
//! - [`NodeKind`] and [`VirtRequirement`]: the kinds of node and a tenant's requirement.
//! - [`Turn`] and [`Round`]: the engine's turn and its admission round, with their bounds.
//! - [`FairShare`], [`FairKey`] and [`TenantTerms`]: the fairness's values, compared exactly.
//! - [`AdmissionGrant`]: one admission of one operation.
//! - [`WaitTicket`]: an operation queued at a node for an offer.
//! - [`Candidate`]: a node's standing and rank for one create.
//! - [`FaultScore`]: a decaying fault level with its trip and gate.
//! - [`ApproximateQuota`]: the O(1) quota acquire.
//! - [`OperationState`]: the placed operation's state machine.
//! - [`FairScheduler`]: weighted DRF with guarantees and bounded backfill, with its reference
//!   decision; [`DeficitRoundRobin`]: places shared evenly among keys with work.
//! - [`assess`], [`Selector`], [`SampleWalk`], [`spread_places`]: candidate analysis, ranking,
//!   and the nodes a create and a census look at.
//! - [`RefusalMemory`] and [`FaultEntry`]: what a replica remembers of each node's refusals and
//!   faults; [`RejectionCode`] and [`NodeErrorCode`]: a node's typed answers.
//! - [`ShapePressure`] and [`mechanism`]: acquisition pressure and the path a grant takes.
//! - [`ResourceDescriptor`] and [`standard_catalog`]: the resource catalog both ends build.
//!
//! Nothing here performs I/O, awaits, or reads a clock: every instant is a parameter.

#![forbid(unsafe_code)]

mod acquisition;
mod analysis;
mod candidate;
mod catalog;
mod drr;
mod error;
mod evidence;
mod fair;
mod fairness;
mod fault;
mod grant;
mod name;
mod node;
mod operation;
mod quota;
mod refusal;
mod resource;
mod settings;
pub mod shared_map;
mod ticket;
mod turn;
mod value;

pub use acquisition::{
    CENSUS_NODES, CENSUS_WHOLE_BELOW_FEASIBLE, CENSUS_WHOLE_BELOW_IMMEDIATE, Census, HIGH_HOLD_MS,
    HOLDERS_WITHIN, LARGE_WITHIN, MAX_TRACKED_SHAPES, Mechanism, MechanismInput, Need, Pressure,
    RECOVERY_HOLD_MS, RECOVERY_OBSERVATIONS, REFUSAL_WEIGHT_PPM, Reach, SHAPE_IDLE_MS,
    ShapePressure, Signals, TICKETS_WITHIN, mechanism, reach,
};
pub use analysis::{
    Assessment, BestOf, CreateDemand, Holding, HoldingFlags, HostCpu, HostMemory, Infeasibility,
    LOCALITY_BUCKET_LIMIT, MountProvider, NodeContext, NodeSnapshot, NodeTraits, RestoreFormat,
    SampleWalk, Selection, Selector, StockKey, Unmet, WarmStock, assess, fill_rank, no_room_rank,
    ranks_whole_list, settled_by_traits, shape_digest, spread_places, unmet_constraint,
    unmet_trait, workload_digest,
};
pub use catalog::{
    AccountingPolicy, AllocationModel, CATALOG_PROFILE_REVISION, MIB, ResourceDescriptor,
    ResourceUnit, catalog_agrees, disagreement, standard_catalog, standard_meanings,
};
pub use drr::{DeficitRoundRobin, DrrItem, Served};
pub use evidence::{Answer, FaultEntry, MAX_SUBJECT_SCORES, TAKE_BUSY_RETRY_AFTER_MS};
pub use refusal::{
    NodeErrorCode, NodeRevisions, REFUSAL_MEMORY_MS, Refusal, RefusalMemory, RefusalQuery,
    RejectionCode, RejectionPhase, RememberedCode, ShapeDigest, Subject, WARM_CEILING_MS,
    WorkloadDigest,
};

pub use candidate::{
    AttemptSummary, Candidate, MemoryDistance, RANK_WHOLE_LIST_AT_MOST, RankKey, RefusalWeight,
    SAMPLE_IMMEDIATE, SELECTOR_KEEP, Score, Standing, TemplateDistance, Unplaced, stable_tie,
};
pub use error::{Result, SchedulingError};
pub use fair::{CancelOutcome, Decision, EnqueueRefusal, FairScheduler, QueuedCreate, RoundGrants};
pub use fairness::{
    FIT_SCAN_LIMIT, FairKey, FairShare, PPM, Ratio, Share, TenantLoad, TenantStanding, TenantTerms,
    Weight,
};
pub use fault::{
    BUSY_BAND_FLOOR, BUSY_HOLD_MAX_MS, BUSY_HOLD_MIN_MS, FaultBand, FaultEvent, FaultScore, Gate,
    HALF_LIFE_MS, LEVEL_ONE, NONE_BELOW, TRIAL_SPACING_MS, TRIP_AT,
};
pub use grant::{AdmissionGeneration, AdmissionGrant};
pub use node::{KindAvailability, NodeKind, PressureLevel, VirtRequirement};
pub use operation::{
    AttemptKnowledge, ChargeEvent, ChargePhase, FailureClass, OperationState, RetryDecision,
};
pub use quota::{ApproximateQuota, QuotaDecision, QuotaMode, RedisDegrade, TokenBucket};
pub use resource::{
    DISK, MAX_RESOURCE_NAME_LEN, MEMORY, NATIVE_NETWORK_SLOTS, ResourceMeaning, ResourceName,
    ResourceVector, SANDBOX, VCPU,
};
pub use settings::PlacementSettings;
pub use shared_map::SharedMap;
pub use ticket::{
    MountDemand, PlacementConstraints, TicketArrival, TicketTerminalReason, WaitTicket,
    WaitTicketParts,
};
pub use turn::{
    DEFAULT_ROUND_INTERVAL_MS, FORGET_TERMINAL_AFTER_MS, MAX_ANSWERS_PER_TURN, MAX_WAITING_RESULTS,
    NODE_MAILBOX_CAPACITY, QUEUE_LOAD_LIMIT, READINESS_ROUND_INTERVALS, RECONCILE_PER_ROUND, Round,
    RoundStep, Turn, Wake, engine_ready,
};
pub use value::{
    DomainId, MAX_DOMAIN_ID_LEN, MAX_WARM_KEY_TEXT_LEN, NodeKey, UnixMs, WarmKey, WarmKeyText,
};
