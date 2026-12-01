//! Pure launch planning and admission.
//!
//! - [`Charge`], [`ChargePolicy`]: what a sandbox costs the capacity ledger, by its state.
//! - [`Sellable`]: what a node sells, derived once at start from its host and settings.
//! - [`CapacityLedger`]: one ledger for every start, offer, hold and step: committed, offered,
//!   admitting and exiting room against one ceiling.
//! - [`HostMemoryAdmission`]: every start that brings guest memory onto the host reserves a share
//!   of the host's measured available memory.
//! - [`RestoreGate`]: the bound on the restores a node holds.
//! - [`plan`] and [`LaunchPlan`]: ranked candidates and named rejections of a start.
//! - [`LaunchLedger`] and [`HostObjects`]: the host objects a start consumes, and their limits.
//! - [`HostPressure`]: the worst of three readings, on four levels, with hysteresis.
//! - [`WarmCeiling`]: the share of what the node sells that warm stock may hold.
//! - [`Refusal`]: the closed, typed refusals a node answers with.
//!
//! Nothing here performs I/O, reads a clock or spawns anything: every reading and every
//! instant is a parameter.

#![forbid(unsafe_code)]

mod charge;
mod error;
mod host_memory;
mod ledger;
mod ownership;
mod plan;
mod pressure;
mod refusal;
mod restore_gate;
mod sellable;
mod start_gate;
mod warm;

pub use charge::{
    Charge, ChargePolicy, ChargedState, MIB, MILLICORES_PER_VCPU, OVERCOMMIT_SCALE, Overcommit,
    Overhead, Resource, SandboxDemand, Shortfall,
};
pub use error::{LaunchError, Result};
pub use host_memory::{
    HOST_MEMORY_SHORT, HostMemoryAdmission, HostMemorySettings, MemoryReading, MemoryReservation,
};
pub use ledger::{
    AdmissionId, AdmitConditions, CapacityLedger, LEDGER_SHORT, LedgerView, OfferKind,
    StepAdmission,
};
pub use ownership::{
    BINDINGS_MISMATCH, HostObject, HostObjects, LEDGER_EXHAUSTED, LaunchLease, LaunchLedger,
    ObjectShortfall,
};
pub use plan::{
    BackendFit, BackendProfile, Candidate, Dimension, LaunchPlan, MemoryBackend, MemoryBacking,
    MemorySources, NO_LAUNCH_PLAN, NodeFacts, PlanConditions, Planes, Rejection, RejectionReason,
    RemotePlanes, Resolution, RootMode, RootRealization, RootSources, StartKind, plan,
    plan_input_gone,
};
pub use pressure::{
    Addition, FALL_MARGIN_PPM, HostPressure, LevelChange, MEMORY_REPORT_STEPS, PressureThresholds,
    level_text,
};
pub use refusal::{
    COMMIT_REPLAY_TTL_MS, PreAdmissionClass, Refusal, RefusalCode, RefusalPhase, RefusalSubject,
    SCHEDULER_MEMORY_MAX_MS, SchedulerMemory,
};
pub use restore_gate::{
    ChildEntry, ChildTicket, GateEntry, GatePlace, Handoff, RESTORE_GATE_FULL, RestoreGate,
};
pub use sellable::{
    ComponentRequests, GuestVolume, HostFacts, MAX_SANDBOXES_LIMIT, NODE_RESERVE_MAX_MIB, PPM,
    Sellable, SellableSettings, VolumeRole,
};
pub use start_gate::{ArchivedRestore, StartAttempt, check_start};
pub use warm::WarmCeiling;

/// The host pressure level, from the scheduling vocabulary.
pub use agentrun_scheduling::PressureLevel;
