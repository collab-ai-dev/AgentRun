//! Kill points: the boundaries of the node's operations where a test ends the control process.
//!
//! Each named boundary is one function of its own, `kp_<group><n>(operation)`, marked
//! `#[inline(never)]`, whose body keeps its argument observable and does nothing else. A harness
//! stops a debug build of the same source at the function with a debugger and sends `SIGKILL`.
//! Every commit of a lifecycle step also passes [`before_commit`] and [`after_commit`], so a crash
//! can be placed at every commit point of every operation. No fault hook is compiled outside the
//! crate's own tests: there, a test arms a hook of its thread that ends the operation where it
//! stands, as a `SIGKILL` would, by unwinding with [`Crash`] and running no further step.
//!
//! A debugger stops the process at a point by its symbol. Each body names its point: functions
//! with equal bodies are one function to the optimizer, and one breakpoint would stand at all.

use agentrun_identity::{OperationId, SandboxId};

/// Where an operation stands when a kill point is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Point {
    /// A named boundary of the kill point table.
    Named(&'static str),
    /// Just before a commit of a step.
    BeforeCommit,
    /// Just after a commit of a step.
    AfterCommit,
}

macro_rules! kill_points {
    ($($(#[$meta:meta])* $name:ident => $label:literal;)*) => {
        $(
            $(#[$meta])*
            #[inline(never)]
            pub(crate) fn $name(operation: &OperationId) {
                std::hint::black_box(($label, operation));
                reached(Point::Named($label), operation);
            }
        )*
    };
}

kill_points! {
    /// Create, before the admitting transaction.
    kp_cr1 => "CR1";
    /// Create, after the `creating` commit.
    kp_cr2 => "CR2";
    /// Create, after the driver's `create` returned.
    kp_cr3 => "CR3";
    /// Create, after the `running` commit.
    kp_cr4 => "CR4";
    /// Create or restore, after the start took its VMM process and before a file names it.
    kp_cr5 => "CR5";
    /// Pause, after the shard commit of the accepted operation.
    kp_p1 => "P1";
    /// Pause, at the entry of the driver's `checkpoint`.
    kp_p2 => "P2";
    /// Pause, at the return of the driver's `checkpoint`.
    kp_p3 => "P3";
    /// Pause, after the node database commit of the seal.
    kp_p4 => "P4";
    /// Pause, after the seal's shard commit.
    kp_p5 => "P5";
    /// Snapshot, at the entry of the driver's `snapshot`.
    kp_s1 => "S1";
    /// Snapshot, at the return of the driver's `snapshot`.
    kp_s2 => "S2";
    /// Local resume, after the `resuming` commit.
    kp_rs2 => "RS2";
    /// Kill, after the `killing` commit.
    kp_k1 => "K1";
    /// Take, before the `running` and take commit.
    kp_t1 => "T1";
    /// Take, after the `running` and take commit.
    kp_t2 => "T2";
    /// Take of a disk version, its row in the journal, before its disks are cut.
    kp_dv1 => "DV1";
    /// Take of a disk version, its disks cut, before the version is recorded.
    kp_dv2 => "DV2";
    /// Take of a disk version, the version recorded, before its row is closed.
    kp_dv3 => "DV3";
    /// Restore of a checkpoint not held locally, after its closure was fetched and before the
    /// admitting transaction.
    kp_rr1 => "RR1";
    /// Frozen stock build, at the entry of the driver's `checkpoint`.
    kp_fz1 => "FZ1";
    /// Frozen stock build, at the return of the driver's `checkpoint`, before the seal commit.
    kp_fz2 => "FZ2";
    /// Take of frozen stock, after the resume journal's commit and before a VM starts.
    kp_ft1 => "FT1";
    /// Publication job, before the step its row owes is ordered of the remote process.
    kp_pj1 => "PJ1";
    /// Publication job, after the step answered and before the row records its outcome.
    kp_pj2 => "PJ2";
    /// Publication job, after the row recorded the step's outcome and before the remote process
    /// is told to forget it.
    kp_pj3 => "PJ3";
    /// Handoff target, after the inbound hold is held.
    kp_h1 => "H1";
    /// Handoff source, a round of the rounds while the guest runs, at the entry of the driver's
    /// `take_round`.
    kp_h2 => "H2";
    /// Handoff source, the VM held and sealed, the commit not sent.
    kp_h3 => "H3";
    /// Handoff source, the commit sent and its answer not yet acted on.
    kp_h4 => "H4";
    /// Handoff source, the abandon sent and its answer not yet acted on.
    kp_h5 => "H5";
    /// Handoff source, a decoded `committed`, before the local commit.
    kp_hc => "HC";
    /// Handoff source, the rollback's archive row gone, before the guest runs again.
    kp_hr => "HR";
    /// Replica round, the commit sent and its answer not yet acted on.
    kp_rp1 => "RP1";
    /// Replica release, before it is sent.
    kp_rp2 => "RP2";
    /// Template publication, the cut row written, before the guest is frozen.
    kp_tp1 => "TP1";
    /// Template publication, the guest frozen and its vCPUs paused, before the cut.
    kp_tp2 => "TP2";
    /// Template publication, the cut taken, before the vCPUs resume and the guest thaws.
    kp_tp3 => "TP3";
    /// Template publication, the cut row discharged and the chain pinned and on record, before the
    /// encode.
    kp_tp4 => "TP4";
    /// Template publication, every image uploaded, before the outcome is answered.
    kp_tp5 => "TP5";
    /// Network policy update, the kernel staged, before the worker prepares.
    kp_np1 => "NP1";
    /// Network policy update, the kernel committed, before the replacement is recorded.
    kp_np2 => "NP2";
    /// Network policy update, the worker published, before the outcome is recorded.
    kp_np3 => "NP3";
    /// Export, the row's commit made, before the worker's table and the guest.
    kp_x1 => "X1";
    /// Memory encode, its objects written, before the select transaction.
    kp_e1 => "E1";
    /// Memory encode, after the select committed, before the artifact install.
    kp_e2 => "E2";
    /// Memory encode, the artifact projection installed, before the sandbox install.
    kp_e3 => "E3";
    /// Memory encode, the sandbox projection installed, before the row is finished.
    kp_e4 => "E4";
}

/// Points of work that is no operation of its own: a test's hook sees each under a fresh
/// operation ID.
macro_rules! kill_points_of_a_sandbox {
    ($($(#[$meta:meta])* $name:ident => $label:literal;)*) => {
        $(
            $(#[$meta])*
            #[inline(never)]
            pub(crate) fn $name(sandbox: &SandboxId) {
                std::hint::black_box(($label, sandbox));
                #[cfg(test)]
                reached(Point::Named($label), &OperationId::new_create());
            }
        )*
    };
}

kill_points_of_a_sandbox! {
    /// Restart, inventory: a discovered VMM of the sandbox before the driver adopts it.
    kp_ad1 => "AD1";
    /// Compaction of a sandbox's versions, a fold written, before it is placed in the store.
    kp_cf1 => "CF1";
    /// Compaction, the fold placed in the store, before the running VM stands on it.
    kp_cf2 => "CF2";
    /// Upload of a version, the chain of the upload written, before the version is written as
    /// durable.
    kp_du1 => "DU1";
}

/// Just before a commit of a step of `operation`.
#[inline(never)]
pub(crate) fn before_commit(operation: &OperationId) {
    std::hint::black_box(("before", operation));
    reached(Point::BeforeCommit, operation);
}

/// Just after a commit of a step of `operation`.
#[inline(never)]
pub(crate) fn after_commit(operation: &OperationId) {
    std::hint::black_box(("after", operation));
    reached(Point::AfterCommit, operation);
}

/// The unwind payload of a crash a test placed at a kill point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crash;

#[cfg(not(test))]
#[inline(always)]
fn reached(_point: Point, _operation: &OperationId) {}

#[cfg(test)]
fn reached(point: Point, operation: &OperationId) {
    if hook::crashes_at(point, operation) {
        std::panic::resume_unwind(Box::new(Crash));
    }
}

/// The hook a test arms on its own thread.
#[cfg(test)]
pub(crate) mod hook {
    use std::cell::RefCell;

    use agentrun_identity::OperationId;

    use super::Point;

    type Hook = Box<dyn FnMut(Point, &OperationId) -> bool>;

    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// Arms `hook` on this thread: it sees every kill point the thread reaches, and a point it
    /// answers `true` for crashes the operation there.
    pub(crate) fn arm(hook: impl FnMut(Point, &OperationId) -> bool + 'static) {
        HOOK.with(|cell| *cell.borrow_mut() = Some(Box::new(hook)));
    }

    /// Disarms this thread's hook.
    pub(crate) fn disarm() {
        HOOK.with(|cell| *cell.borrow_mut() = None);
    }

    pub(super) fn crashes_at(point: Point, operation: &OperationId) -> bool {
        HOOK.with(|cell| {
            let mut hook = cell.borrow_mut();
            match hook.as_mut() {
                Some(hook) => hook(point, operation),
                None => false,
            }
        })
    }
}
