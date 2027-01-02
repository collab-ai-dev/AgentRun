//! ublk devices: how the remote process gets a device for a start without paying the driver's
//! host-wide add on the start's path, keeps the devices it adds from outliving it unseen, serves
//! their requests, and takes them back after a restart.
//!
//! - [`DeviceShape`] and [`DiskShape`]: a device's queues and disk, and the parameters it
//!   publishes ([`DeviceSettings`] holds the process's shapes).
//! - [`DeviceCapabilities`]: what the process uses of the driver, decided once at its start.
//! - [`DeviceMark`] and [`MarkFile`]: each process's proof that it lives, and the sweep's
//!   verdicts ([`sweep_verdict`]).
//! - [`DeviceStock`]: the stocks of added, unstarted devices of each shape and their refill
//!   policy; [`HostRoom`]: the host's count against the driver's limit.
//! - [`DeviceTurns`]: starts before stops, deletions and refills.
//! - [`ControlCommands`] and the steps over it: [`add_device`], [`start_device`] (with its
//!   `ENOMEM` retries), [`recover_device`] (recovery by a new remote process), [`teardown`];
//!   [`ControlClient`], the commands encoded as the driver takes them over a [`ControlCall`],
//!   and [`ControlThread`], the process's one control ring on a thread of its own, over any
//!   [`ControlRingOps`].
//! - [`QueueState`]: a queue's tags; [`map_request`] and [`serve`]: a request carried to the
//!   device's [`BlockBacking`] ([`SourceBacking`] over a byte source), bound or fenced in a
//!   [`BackendSlot`].
//! - [`QueueThread`], a ring thread serving any number of queues over any [`QueueRing`], and
//!   [`RingThreads`], those of a process.
//! - [`ServedDevice`], a device brought up, served and taken down, its nodes found through
//!   [`DeviceNodes`] ([`KernelNodes`] on a host).
//! - Linux only: the kernel's rings under both threads; the read-ahead and elevator calls.

#![forbid(unsafe_code)]

mod control;
mod error;
mod features;
mod identity;
mod lifecycle;
mod mark;
mod metrics;
mod queue;
mod refusal;
mod request;
mod rings;
mod room;
mod served;
mod shape;
mod slots;
mod spares;
mod stock;
mod turns;
#[cfg(target_os = "linux")]
mod uring;
mod wake;
mod worker;

pub use control::{ControlCall, ControlClient, ControlRingOps, ControlThread, Reply, ThreadCall};
pub use error::{Result, UblkError};
pub use features::{DeviceCapabilities, says_no_driver};
pub use identity::{
    DiskIdentity, RECOVERY_QUIESCE_MARGIN, REQUEST_TIMEOUT, disk_identity, in_flight,
    opened_sequence, quiesce_wait,
};
pub use lifecycle::{
    Clock, ControlCommands, RECOVERY_BUSY_STEP, RECOVERY_BUSY_WAIT, RECOVERY_QUIESCE_STEP,
    Recovery, RecoveryReport, START_ENOMEM_RETRIES, START_ENOMEM_STEP, StartReport, StartSteps,
    SystemClock, TeardownReport, add_device, delete_device, recover_device, set_parameters,
    start_device, teardown, wait_quiesced,
};
pub use mark::{
    DeviceMark, HeldMarks, MARK_LOCK_ATTEMPTS, MARK_LOCK_GAP, MarkFile, MarkState, MarkView,
    MayDelete, ObservedDevice, SWEEP_RETRIES, SWEEP_RETRY_GAP, SweepVerdict, list_devices,
    node_is_gone, probe_mark, sweep_verdict, take_mark,
};
pub use metrics::{
    DeviceFailure, ElevatorOutcome, METRICS, ReadPath, ReadStep, StockShape, ThreadKind,
    UblkMetrics,
};
pub use queue::{QueueState, TagEvent, TagState, command_token, split_token};
pub use request::{
    Answer, BackendSlot, BlockBacking, Bound, Detached, Handed, IoOp, IoRequest, SourceBacking,
    detach, errno, is_large_read, large_last, map_request, serve,
};
pub use rings::RingThreads;
pub use room::{
    CLASS_DIR, HostRoom, LIMIT_PATH, LOW_MARGIN, MIN_RESERVE, RECOUNT_EVERY, count_devices,
    read_limit,
};
pub use served::{DeviceNodes, KernelNodes, QUEUE_JOIN_WAIT, ServedDevice, Unmade};
pub use shape::{
    DeviceSettings, DeviceShape, DiskShape, IMAGE_READ_AHEAD_KIB, MEMORY_READ_AHEAD_KIB,
    READ_AHEAD_AGAIN, SECTOR,
};
pub use slots::{BlockFile, reserve_block_slots};
pub use spares::{SPARE_BYTES, SPARES, SpareShard, Spares};
pub use stock::{DeviceStock, RefillContext, RefillDecision, StockPolicy};
pub use turns::{DeviceTurns, MAX_STOPS, StartGuard, StopTurn, TURN_WAIT};
#[cfg(target_os = "linux")]
pub use uring::{HeldReadAhead, switch_elevator};
pub use worker::{
    Arming, Descriptors, DeviceHealth, Failures, INLINE_BUDGET, MapDescriptors, QueueEnd,
    QueueHandle, QueueRing, QueueSpec, QueueThread, ReadPool,
};
