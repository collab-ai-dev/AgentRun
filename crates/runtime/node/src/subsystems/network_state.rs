//! What a node's native network holds, as an operator reads it: answered from memory, so that it
//! takes none of the kernel's locks, which a slow node may be waiting for.

use agentrun_identity::SandboxId;
use serde::Serialize;

/// The state of a native network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NetworkState {
    /// The namespace of the node's hub.
    pub hub: String,
    /// The end of the hub's uplink in the host's own namespace.
    pub uplink: String,
    /// Where the slots are.
    pub stock: StockState,
    /// How many starts came to their slot in each way, since the process began.
    pub taken: TakenSlots,
    /// The subnets of the transit pools.
    pub addresses: AddressState,
    /// What removes what slots left in the kernel.
    pub sweep: SweepState,
}

/// Where the slots of a node are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StockState {
    /// The ready slots that the refill builds up to.
    pub target: usize,
    /// Ready.
    pub ready: usize,
    /// Being built or recycled now.
    pub building: usize,
    /// An earlier process's, their queues to be attached.
    pub attaching: usize,
    /// With pooled VMM processes.
    pub pooled: usize,
    /// Held by runs.
    pub held: usize,
    /// Released, and not yet recycled.
    pub released: usize,
    /// Waiting to be destroyed.
    pub doomed: usize,
    /// Links that no slot accounts for, waiting to be removed.
    pub strays: usize,
    /// Starts that wait for a slot.
    pub waiting: usize,
}

/// How starts came to their slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TakenSlots {
    /// A ready one at once.
    pub ready: u64,
    /// One that was stocked while the start waited.
    pub waited: u64,
    /// One that the start built itself.
    pub built: u64,
    /// None by its deadline.
    pub refused: u64,
}

/// The subnets of the transit pools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AddressState {
    /// Held by a slot.
    pub in_use: u64,
    /// Given back, and waiting for the sweep.
    pub sweeping: u64,
    /// Swept, and waiting until no late packet can reach their next holder.
    pub cooling: u64,
    /// Free.
    pub free: u64,
}

/// The sweep of retired slots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SweepState {
    /// What waits for a pass.
    pub waiting: usize,
    /// How long the oldest of it waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oldest_secs: Option<u64>,
    /// What the kernel did not delete, and is not given out again.
    pub apart: usize,
    /// The last pass; none before the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<SweepPassState>,
}

/// A pass of the sweep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SweepPassState {
    /// How long ago it ended.
    pub ended_secs_ago: u64,
    /// How long it took.
    pub took_ms: u64,
    /// The slots' leavings that it took.
    pub taken: usize,
    /// Those of them that it did not remove.
    pub left: usize,
}

/// A slot that a run holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldSlotState {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// Its run.
    pub run: u64,
    /// The TAP in the hub.
    pub tap: String,
    /// The connection tracking zone.
    pub zone: u16,
    /// The subnet's number in the transit pools.
    pub subnet: u32,
    /// The run's admissions that no worker confirmed retired.
    pub admissions: usize,
    /// The VMMs that hold its queue.
    pub vmms: usize,
}
