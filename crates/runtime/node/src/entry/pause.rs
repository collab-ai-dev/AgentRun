//! Local pause on the node, and the run of a pause that a node's own pause and recovery share.
//!
//! A pause journals itself with the row still `running` (the shard's first hold, "accepted"),
//! runs the guest's `before_checkpoint` hook, commits `pausing` (the second hold, "stop"), closes
//! egress and detaches mounts, has the VMM write the checkpoint and stay paused, and seals in two
//! steps: the node database records the checkpoint, then the shard commits `paused` with the
//! operation (the third hold, "seal"), which decides the step.
//!
//! The VMM ends between the two. Until the checkpoint is recorded, the VM alone holds the guest: a
//! step that fails gives it its pages and disks back and it runs on ([`take_back`]). Once it is
//! recorded the checkpoint is the sandbox, and no failure ends the row.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::GuestOperation;
use agentrun_error::{Disposition, ErrorExt};
use agentrun_guest_wire::operations::ReclaimStep;
use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_mounts::CaptureKind;
use agentrun_node_store::{
    NodeState, OperationDraft, OperationPhase, SandboxEntry, SnapshotRecord, WriterUse,
};
use agentrun_vmm_driver::{Capture, CaptureRequest, Driver, MemoryForm};
use snafu::ResultExt;

use crate::engine::{
    Access, CHECKPOINT_KIND, Core, Engine, ErrorRecord, Intent, LiveVm, OperationRequest, advance,
    applied, begin, failed, replay,
};
use crate::entry::capture::{
    CaptureFate, Captured, capture_dirs, checkpoint_record, fate, in_doubt_error, place,
    prepare_staging, remove_checkpoint, unmake_checkpoint,
};
use crate::entry::{
    Command, NO_DEADLINE, PauseRequest, SandboxView, check_accepts, check_run, live_row,
};
use crate::error::{EngineError, NotCapturableSnafu, Result};
use crate::kp;
use crate::ledger::{Reserved, Writes};
use crate::metrics::{CaptureStep, HandoffUnstopped, METRICS};
use crate::subsystems::{Cut, GuestError, GuestTarget, HookOutcome, HookPoint};

/// The room for the VMM's state, the manifest and the other small files of a checkpoint.
const SMALL_FILES: u64 = 64 << 20;

/// A pause to run: what its journal entry keeps.
#[derive(Clone, Debug)]
pub(crate) struct PauseRun {
    pub operation: OperationDraft,
    pub artifact_id: ArtifactId,
    pub directory: PathBuf,
    pub staging: PathBuf,
    pub drop_page_cache: bool,
    pub hook_timeout_ms: Option<u64>,
    pub own: bool,
    pub archive: Option<crate::entry::archive::ArchivePlan>,
    pub handoff: Option<Box<crate::engine::HandoffRecord>>,
    /// For a pause because nobody uses the sandbox: when its last session had closed, zero for
    /// none. Its journal entry keeps it not: a restart runs a pause again whose row says so, and
    /// a session that is open by then was ended with the guest.
    pub unused_since_ms: Option<i64>,
}

impl PauseRun {
    /// The pause a journal entry keeps.
    pub(crate) fn of(operation: &agentrun_node_store::OperationEntry) -> Result<PauseRun> {
        match OperationRequest::of(operation)? {
            OperationRequest::Pause {
                drop_page_cache,
                hook_timeout_ms,
                own,
                artifact_id,
                directory,
                archive,
                handoff,
                ..
            } => {
                let directory = PathBuf::from(directory);
                let staging = staging_of(&directory);
                Ok(PauseRun {
                    operation: operation.to_draft(),
                    artifact_id,
                    directory,
                    staging,
                    drop_page_cache,
                    hook_timeout_ms,
                    own,
                    archive,
                    handoff,
                    unused_since_ms: None,
                })
            }
            _ => Err(EngineError::ambiguous(format!(
                "operation {} is not a pause",
                operation.operation_id
            ))),
        }
    }

    pub(crate) fn id(&self) -> OperationId {
        self.operation.operation_id
    }
}

/// The staging directory of a final checkpoint directory.
/// Refuses to carry the checkpoint `snapshot` off this node where it keeps the sandbox's scratch
/// disks: they are no part of what an archive or a move carries, and would stay behind.
pub(crate) fn check_portable(snapshot: &SnapshotRecord, what: &str) -> Result<()> {
    if snapshot.keeps_scratch {
        return Err(EngineError::Unsupported {
            what: format!(
                "{what} of a checkpoint that keeps its scratch disks, which restore on this node alone: resume the sandbox first"
            ),
            location: snafu::location!(),
        });
    }
    Ok(())
}

pub(crate) fn staging_of(directory: &std::path::Path) -> PathBuf {
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    directory.with_file_name(agentrun_chains::names::staging_name(&name))
}

impl<D: Driver + 'static> Engine<D> {
    /// Pauses a running sandbox: a checkpoint sealed on this node. An archived pause seals the
    /// same way and owes its operation the archive, which starts at once.
    pub fn pause(&self, sandbox: SandboxId, request: PauseRequest) -> Result<SandboxView> {
        let plan = request
            .archived
            .then_some(crate::entry::archive::ArchivePlan {
                owner: crate::entry::archive::ArchiveOwner::Operation,
                delay_secs: 0,
            });
        self.pause_archived(sandbox, request, plan)
    }

    /// Pauses a running sandbox that owes the archive `plan` (an archived pause, or the node's
    /// own archive after the tenant's delay): its record is written with the checkpoint's. A
    /// node with no control store refuses an archive.
    pub fn pause_archived(
        &self,
        sandbox: SandboxId,
        request: PauseRequest,
        plan: Option<crate::entry::archive::ArchivePlan>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        if request.filesystem_only {
            core.admit_operation(GuestOperation::DiskSnapshot)?;
        }
        if plan.is_some() {
            core.admit_operation(GuestOperation::Archive)?;
        }
        // The guest trims its disks before the lock: the capture holds none of what it deleted.
        crate::entry::trim::trim_before_capture(core, sandbox, request.mutation.operation_id);
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let mutation = request.mutation;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            replay(&entry)?;
            let row = core.row_any(&sandbox)?;
            return row
                .map(|row| self.view(row))
                .ok_or_else(|| EngineError::NotFound {
                    sandbox,
                    location: snafu::location!(),
                });
        }
        if plan.is_some() && !core.archives.available() {
            return Err(EngineError::Unsupported {
                what: "an archived pause or an archive delay needs a control plane to commit to"
                    .into(),
                location: snafu::location!(),
            });
        }
        let entry = live_row(core, sandbox)?;
        if entry.state == NodeState::Paused {
            // An archived pause of a paused sandbox starts its archive, or takes over the one its
            // node owes.
            if let (Some(plan), Some(snapshot)) = (plan, &entry.record.snapshot)
                && !crate::entry::archive::taken_over(core, sandbox, &plan, mutation.operation_id)?
            {
                crate::entry::versioned::keeps_the_disk(&entry, CaptureKind::Archive, true)?;
                if let Err(reason) = core.mounts.capturable(sandbox, CaptureKind::Archive) {
                    return NotCapturableSnafu { sandbox, reason }.fail();
                }
                check_portable(snapshot, "an archive")?;
                let row = crate::entry::archive::archive_row(
                    sandbox,
                    snapshot.artifact_id,
                    mutation.operation_id,
                    entry.record.tenancy.0,
                    plan,
                    None,
                    core.now_ms(),
                )?;
                core.store
                    .node()
                    .write(WriterUse::StepRecords, |txn| txn.put_archive(&row))
                    .context(crate::error::StoreSnafu)?;
                core.archive_tasks.sealed(&row, core.now_ms());
            }
            return Ok(self.view(entry));
        }
        if entry.state == NodeState::Archiving
            && let Some(plan) = &plan
            && crate::entry::archive::taken_over(core, sandbox, plan, mutation.operation_id)?
        {
            return Ok(self.view(entry));
        }
        check_accepts(core, &entry, Command::Pause)?;
        check_run(&entry, mutation.run)?;
        if request.filesystem_only {
            let kind = CaptureKind::DiskPause;
            crate::entry::versioned::keeps_the_disk(&entry, kind, plan.is_some())?;
        }
        core.admit_capture_disk("a pause", sandbox, entry.record.execution_generation)?;
        let mut run = prepare_pause(
            core,
            &entry,
            CaptureKind::UserPause,
            mutation.operation_id,
            Some(mutation.digest),
            request.drop_page_cache,
            request.hook_timeout_ms,
            false,
            plan,
            None,
        )?;
        if request.filesystem_only {
            crate::entry::disk_pause::keep_disks_alone(&mut run)?;
        }
        let journaled = core.journal(WriterUse::Step, &run.operation, None)?;
        if journaled.is_replay() {
            replay(journaled.entry())?;
        }
        kp::kp_p1(&run.id());
        let paused = run_pause(core, &entry, &run)?;
        Ok(self.view(paused))
    }
}

/// Checks a running row can be captured and names its pause: the checkpoint's artifact and
/// directory, and the archive it owes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_pause<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    capture: CaptureKind,
    operation: OperationId,
    digest: Option<agentrun_identity::SemanticDigest>,
    drop_page_cache: bool,
    hook_timeout_ms: Option<u64>,
    own: bool,
    archive: Option<crate::entry::archive::ArchivePlan>,
    handoff: Option<Box<crate::engine::HandoffRecord>>,
) -> Result<PauseRun> {
    let sandbox = entry.sandbox_id;
    if entry.state != NodeState::Running {
        return Err(EngineError::conflict(sandbox, entry.state, "pause"));
    }
    // No capture loses a disk that keeps versions, or takes the sandbox from their node.
    crate::entry::versioned::keeps_the_disk(entry, capture, archive.is_some())?;
    // A checkpoint that is archived leaves this node, whoever asked the pause.
    let archived = archive.is_some().then_some(CaptureKind::Archive);
    for capture in std::iter::once(capture).chain(archived) {
        if let Err(reason) = core.mounts.capturable(sandbox, capture) {
            return NotCapturableSnafu { sandbox, reason }.fail();
        }
    }
    let Some((backend, _)) = core.live.filed(&sandbox) else {
        return Err(EngineError::recovering(format!(
            "sandbox {sandbox}: the node does not hold its VM"
        )));
    };
    let artifact_id = ArtifactId::archive(sandbox, entry.record.tenancy.0, operation);
    let (directory, staging) = capture_dirs(
        core,
        sandbox,
        entry.record.execution_generation,
        backend,
        operation,
    );
    let request = OperationRequest::Pause {
        filesystem_only: false,
        drop_page_cache,
        hook_timeout_ms,
        own,
        artifact_id,
        directory: directory.display().to_string(),
        generation: entry.record.execution_generation.0,
        archive,
        handoff: handoff.clone(),
    };
    Ok(PauseRun {
        operation: begin(operation, sandbox, &request, digest)?,
        artifact_id,
        directory,
        staging,
        drop_page_cache,
        hook_timeout_ms,
        own,
        archive,
        handoff,
        unused_since_ms: None,
    })
}

/// The bound of a capture's `before_checkpoint` hook.
pub(crate) fn hook_bound<D: Driver + 'static>(
    core: &Core<D>,
    hook_timeout_ms: Option<u64>,
    own: bool,
) -> Duration {
    let asked = hook_timeout_ms
        .map(Duration::from_millis)
        .unwrap_or(core.settings.hook_bound)
        .min(core.settings.hook_bound);
    if own {
        asked.min(core.settings.own_pause_hook_wait)
    } else {
        asked
    }
}

/// Why a capture ends at its `before_checkpoint` hook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HookAbort {
    /// The hook aborted.
    ByGuest {
        /// What the guest said.
        reason: String,
        /// The hook asks, at an expiry, for a pause of the disks alone in place of the kill.
        disks_alone_at_expiry: bool,
    },
    /// Nobody waits for the capture any more: its sandbox is being killed, or its start is
    /// cancelled.
    Cut,
}

impl HookAbort {
    /// The error of the capture of `sandbox` that it ends.
    pub(crate) fn into_error(self, sandbox: SandboxId) -> EngineError {
        match self {
            HookAbort::ByGuest {
                reason,
                disks_alone_at_expiry,
            } => EngineError::HookAborted {
                sandbox,
                reason,
                disks_alone_at_expiry,
                location: snafu::location!(),
            },
            HookAbort::Cut => EngineError::conflict(sandbox, NodeState::Killing, "a capture"),
        }
    }
}

/// Runs the guest's `before_checkpoint` hook where the row says the guest holds one: `Err` with
/// the abort where it aborted. A capture given no time for its hook (the disk-only pause an
/// expiry's abort falls back to) runs none. A kill of the sandbox aborts it without its answer.
pub(crate) fn before_checkpoint<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    target: &GuestTarget,
    operation: OperationId,
    bound: Duration,
) -> std::result::Result<(), HookAbort> {
    let cut = || core.haste.cuts(&entry.sandbox_id);
    before_checkpoint_unless(core, entry, target, operation, bound, &cut)
}

/// [`before_checkpoint`] of a guest whose answer nobody waits for once `cut` says so.
pub(crate) fn before_checkpoint_unless<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    target: &GuestTarget,
    operation: OperationId,
    bound: Duration,
    cut: &dyn Fn() -> bool,
) -> std::result::Result<(), HookAbort> {
    if !entry.record.before_checkpoint || bound.is_zero() {
        return Ok(());
    }
    // What the guest is told of the capture before comes to its end first.
    let until = Instant::now() + bound;
    if !core.counterparts.wait(&entry.sandbox_id, until, cut) {
        if cut() {
            return Err(HookAbort::Cut);
        }
        tracing::warn!(sandbox = %entry.sandbox_id, "the guest still goes on from its last capture: its before_checkpoint is not run");
        return Ok(());
    }
    let bound = until.saturating_duration_since(Instant::now());
    let key = format!("{operation}:{}", HookPoint::BeforeCheckpoint.as_str());
    let (guest, target) = (Arc::clone(&core.guest), target.clone());
    let ran = crate::engine::haste::unless(&entry.sandbox_id, cut, move || {
        guest.run_hook(&target, HookPoint::BeforeCheckpoint, &key, bound)
    });
    let Some(ran) = ran else {
        return Err(HookAbort::Cut);
    };
    match ran {
        Ok(HookOutcome::Aborted {
            reason,
            disks_alone_at_expiry,
        }) => Err(HookAbort::ByGuest {
            reason,
            disks_alone_at_expiry,
        }),
        Ok(_) => Ok(()),
        Err(error) => {
            tracing::warn!(sandbox = %entry.sandbox_id, %error, "before_checkpoint had no answer");
            Ok(())
        }
    }
}

/// Tells the guest of `target` that it runs on after the capture of `operation`, whatever came of
/// that: its `after_restore` hook runs with the reason `source_resumed`, where the guest holds a
/// `before_checkpoint` hook and so prepared. Only one that runs is told, with its network and its
/// mounts back: a guest whose VM ended or is in doubt is nobody's to tell, and one that is being
/// killed is not told either.
///
/// Nobody waits for it but the sandbox's next capture ([`crate::engine::counterparts`]).
pub(crate) fn goes_on<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
) {
    let sandbox = target.sandbox_id;
    let runs = core.live.filed(&sandbox) == Some((target.backend_id, target.generation))
        && core
            .row(&sandbox)
            .is_some_and(|row| row.state == NodeState::Running && row.record.before_checkpoint);
    if !runs || core.haste.cuts(&sandbox) {
        return;
    }
    let bound = core.settings.after_restore_bound;
    let (guest, target) = (Arc::clone(&core.guest), target.clone());
    let counterparts = Arc::clone(&core.counterparts);
    let tell = move || {
        let key = format!("{operation}:{}", HookPoint::SourceResumed.as_str());
        let ran = std::panic::AssertUnwindSafe(|| {
            guest.run_hook(&target, HookPoint::SourceResumed, &key, bound)
        });
        // The next capture waits for the end of this, whichever it is.
        let ran = std::panic::catch_unwind(ran);
        counterparts.ends(&sandbox);
        match ran {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                tracing::warn!(%sandbox, %error, "source_resumed had no answer");
            }
            Err(_) => tracing::error!(%sandbox, "source_resumed ended in a panic"),
        }
    };
    core.counterparts.begins(sandbox);
    let thread = std::thread::Builder::new().name("engine-tell".to_owned());
    if let Err(error) = thread.spawn(tell.clone()) {
        tracing::warn!(%sandbox, %error, "no thread to tell a guest that it runs on: its call waits");
        tell();
    }
}

/// Ends the capture `operation` of a row that is `running`, before anything of its guest is
/// closed: the guest runs on, and the operation ends with `error`, not applied.
pub(crate) fn never_stopped<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    operation: &OperationDraft,
    error: &EngineError,
) -> Result<()> {
    let record = failed(
        operation,
        Disposition::NotApplied,
        &ErrorRecord::of(error),
        core.now_ms(),
    )?;
    core.commit(
        &operation.operation_id,
        WriterUse::Step,
        entry.sandbox_id,
        Some(entry.to_draft()),
        &[record],
        None,
    )?;
    Ok(())
}

/// Ends the pause `run` with `error` before its row says `pausing`: the rounds of a move go back
/// where there are any (`after_rounds`), the guest runs on in its VM, which is filed, and the
/// operation ends, not applied. Every such end goes through here: one that left its operation
/// open would have it run again at the next start of the process, long after its caller was
/// refused.
fn ends_unstopped<D: Driver + 'static>(
    core: &Core<D>,
    entry: &Arc<SandboxEntry>,
    run: &PauseRun,
    after_rounds: bool,
    failure: HandoffUnstopped,
    error: EngineError,
) -> EngineError {
    let sandbox = entry.sandbox_id;
    if after_rounds {
        core.live.with(&sandbox, |live| {
            crate::entry::rounds::stop_does_not_come(core, run, live);
        });
    }
    let error = if entry.state == NodeState::Pausing {
        // A restart runs a pause again whose network and mounts were closed before it.
        match core.live.take(&sandbox) {
            Some(live) => {
                runs_on(core, entry, &run.operation, live, error).unwrap_or_else(|store| store)
            }
            None => error,
        }
    } else {
        if let Err(refused) = never_stopped(core, entry, &run.operation, &error) {
            tracing::warn!(%sandbox, error = %refused, "the end of a pause that did not stop its guest is not written");
        }
        error
    };
    crate::entry::handoff::tell_rounds_failure(core, entry, run, failure);
    error
}

/// What a pause holds of the node's disks from before its guest stops until its row is written.
pub(crate) struct Room<'a> {
    reserved: Reserved<'a>,
    /// The guest's memory in bytes, and the file that takes it; none for a pause of the disks
    /// alone.
    memory: Option<(u64, MemoryFile)>,
}

/// The file that a capture writes the guest's memory to.
enum MemoryFile {
    /// The writer of its chain, open since before the capture, which gives it another name.
    Layer(std::fs::File),
    /// An image of this name in the checkpoint.
    Image(String),
}

impl MemoryFile {
    /// The bytes that it takes on its filesystem, of a capture whose checkpoint is `checkpoint`.
    fn bytes(&self, checkpoint: &Path) -> Option<u64> {
        let meta = match self {
            MemoryFile::Layer(layer) => layer.metadata(),
            MemoryFile::Image(name) => std::fs::metadata(checkpoint.join(name)),
        };
        Some(std::os::unix::fs::MetadataExt::blocks(&meta.ok()?) * 512)
    }
}

impl Room<'_> {
    /// The pause placed and recorded its checkpoint: its memory and its folds are in what each
    /// filesystem counts as used, and only small files come after them.
    fn written(&mut self, checkpoint: &Path) {
        self.reserved.written();
        let Some((held, file)) = &self.memory else {
            return;
        };
        let Some(written) = file.bytes(checkpoint) else {
            return;
        };
        METRICS.pause_memory_reserved_bytes_total.add(*held);
        METRICS.pause_memory_written_bytes_total.add(written);
        if let Some(permille) = written.saturating_mul(1_000).checked_div(*held) {
            METRICS.pause_memory_written_permille.observe(permille);
        }
    }
}

/// Holds what the pause `run` of the running guest of `entry` may write, on every filesystem at
/// once or on none: the guest's memory once, where its driver writes it, the maps of its disks
/// and the folds of the hold, and room for the small files. Where one has no room, the idle
/// memory images on it make way; the pause is refused where that is not enough.
fn reserve_room<'a, D: Driver + 'static>(
    core: &'a Core<D>,
    entry: &SandboxEntry,
    run: &PauseRun,
    generation: agentrun_identity::ExecutionGeneration,
) -> Result<Room<'a>> {
    let sandbox = entry.sandbox_id;
    let chains = core
        .assembly
        .chain_writes(sandbox, generation)
        .map_err(|error| Core::<D>::subsystem("assembly", "measure a run's chains", error))?;
    let memory = if run.filesystem_only() {
        0
    } else {
        entry.record.size.mem_mib() << 20
    };
    let layered = core.assembly.memory_form(sandbox, generation) == MemoryForm::Layered;
    let mut writes = vec![Writes {
        dir: run.directory.clone(),
        bytes: SMALL_FILES + if layered { 0 } else { memory },
        rest: SMALL_FILES,
    }];
    if let Some(dir) = chains.dir {
        writes.push(Writes {
            dir,
            bytes: chains.seals + chains.folds + if layered { memory } else { 0 },
            rest: 0,
        });
    }
    let reserved = core.ledger.reserve(&writes).or_else(|short| {
        for short in &short {
            let evicted = core.flat.evict(short.device, short.missing);
            tracing::info!(%sandbox, dir = %short.dir.display(), missing = short.missing, evicted = evicted.bytes,
                "a pause has no room on a disk; idle memory images make way");
        }
        core.ledger.reserve(&writes)
    });
    match reserved {
        Ok(reserved) => {
            let file = if layered {
                let writer = chains.memory.as_deref();
                let writer = writer.and_then(|writer| std::fs::File::open(writer).ok());
                writer.map(MemoryFile::Layer)
            } else {
                chains.image.map(MemoryFile::Image)
            };
            Ok(Room {
                reserved,
                memory: file.filter(|_| memory > 0).map(|file| (memory, file)),
            })
        }
        Err(short) => {
            METRICS.pauses_without_room_total.inc();
            let first = short.into_iter().next();
            let mib = |bytes: u64| bytes.div_ceil(1 << 20);
            Err(EngineError::NoRoom {
                what: "a pause",
                dir: first
                    .as_ref()
                    .map_or_else(String::new, |short| short.dir.display().to_string()),
                asked_mib: first.as_ref().map_or(0, |short| mib(short.asked)),
                missing_mib: first.as_ref().map_or(0, |short| mib(short.missing)),
                location: snafu::location!(),
            })
        }
    }
}

/// The rounds of the move `run` over the VM `live`.
fn rounds_of_a_move<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    run: &PauseRun,
    live: &LiveVm<D::Vm>,
) -> crate::entry::rounds::RoundsOutcome {
    let sandbox = entry.sandbox_id;
    // Before the first round, which sends the disks' files as they are then.
    let made = core.assembly.make_room_for_a_move(sandbox, live.generation);
    if let Err(error) = made {
        tracing::warn!(%sandbox, %error, "a guest's disk chains keep their depth for its move");
    }
    crate::entry::rounds::run_rounds(core, entry, run, live)
}

/// Steps 8 to 14 of a pause of a row that is `running` (or `pausing`, where recovery runs the
/// pause again), under the caller's lock. Answers the paused row. A guest that was asked to
/// prepare and runs on is told so, whichever step failed.
pub(crate) fn run_pause<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    run: &PauseRun,
) -> Result<Arc<SandboxEntry>> {
    let mut hooked = None;
    let paused = pause_steps(core, entry, run, &mut hooked);
    if paused.is_err()
        && let Some(target) = &hooked
    {
        goes_on(core, target, run.id());
    }
    paused
}

/// [`run_pause`], which leaves in `hooked` the guest that was asked to prepare.
fn pause_steps<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    run: &PauseRun,
    hooked: &mut Option<GuestTarget>,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = entry.sandbox_id;
    let operation = run.id();
    let unheld =
        || EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"));
    let moves = run.handoff.as_ref().is_some_and(|handoff| handoff.running);
    if moves {
        crate::entry::capture_mounts::flush_ahead(core, sandbox);
    }

    // A running handoff's rounds, with the row still `running` and the application at work. They
    // last for seconds to minutes: the VM stays filed, so its guest is measured and probed, and
    // the lock is lent, so its deadline, its labels and its network policy may change. The row is
    // read again after them.
    let rounds = match moves {
        true => {
            let _lent = core.locks.lend(sandbox);
            core.live
                .with(&sandbox, |live| rounds_of_a_move(core, entry, run, live))
                .ok_or_else(unheld)?
        }
        false => crate::entry::rounds::RoundsOutcome::None,
    };
    let read_again = match moves {
        true => Some(crate::entry::live_row(core, sandbox)?),
        false => None,
    };
    let entry = read_again.as_ref().unwrap_or(entry);
    // The VM stays filed until its guest prepared: it is measured and probed meanwhile, and its
    // exit is noted.
    let ends = |after_rounds, failure, error| {
        ends_unstopped(core, entry, run, after_rounds, failure, error)
    };
    let source_failed = HandoffUnstopped::SourceFailed;
    let Some((backend, generation)) = core.live.filed(&sandbox) else {
        return Err(ends(false, source_failed, unheld()));
    };
    let Some(target) = core.target(entry, backend, generation) else {
        let error = EngineError::invalid("a running row names no execution");
        return Err(ends(false, source_failed, error));
    };
    if let Some((reason, failure)) = rounds.unstopped() {
        let error = NotCapturableSnafu { sandbox, reason }.build();
        return Err(ends(false, failure, error));
    }
    let after_rounds = matches!(rounds, crate::entry::rounds::RoundsOutcome::Taken { .. });
    let bound = hook_bound(core, run.hook_timeout_ms, run.own);
    let asks = entry.record.before_checkpoint && !bound.is_zero();
    if asks && entry.state == NodeState::Pausing {
        // The process before this one asked it, and closed its network and its mounts.
        *hooked = Some(target.clone());
    }

    // The room for all that the pause writes, held while its guest still runs: a disk that fills
    // under a stopped guest costs it a stop for nothing. It comes before the hook, for a full
    // disk would have the application prepare for nothing.
    let mut room = reserve_room(core, entry, run, generation)
        .map_err(|error| ends(after_rounds, source_failed, error))?;

    // From here on the application is quiet, so nothing that takes long comes after its hook.
    if asks {
        *hooked = Some(target.clone());
    }
    if let Err(abort) = before_checkpoint(core, entry, &target, operation, bound) {
        let error = abort.into_error(sandbox);
        return Err(ends(after_rounds, HandoffUnstopped::HookAborted, error));
    }
    if run.leaves_node() && !moves {
        crate::entry::capture_mounts::flush_ahead(core, sandbox);
    }

    // Step 9: `pausing`, the operation checkpointing. A pause of the disks alone records the
    // guest's environment in the boot record its cold boot applies.
    let mut pausing = entry.to_draft();
    pausing.state = NodeState::Pausing;
    pausing.updated_at_ms = core.now_ms();
    // The guest runs: its last rollback, whose end the store refused, is over.
    if std::mem::take(&mut pausing.record.runs_again) {
        pausing.record.snapshot = None;
    }
    if run.filesystem_only() && entry.state == NodeState::Running {
        crate::entry::disk_pause::refresh_boot_record(
            core,
            &target,
            operation,
            &mut pausing.record,
        )
        .map_err(|error| ends(after_rounds, source_failed, error))?;
    }
    let checkpointing = advance(&run.operation, OperationPhase::Checkpointing);
    // The last that is asked while the guest runs: until the row says `pausing`, whoever comes to
    // an idle sandbox waits for the end of its pause.
    let held = crate::entry::idle_hold::hold(core, sandbox, run)
        .map_err(|error| ends(after_rounds, source_failed, error))?;
    // From here on the VM is this pause's alone.
    let Some(live) = core.live.take(&sandbox) else {
        return Err(ends(after_rounds, source_failed, unheld()));
    };
    let committed = core.commit(
        &operation,
        WriterUse::Step,
        sandbox,
        Some(pausing),
        std::slice::from_ref(&checkpointing),
        None,
    );
    let pausing = match committed {
        Ok(Some(row)) => row,
        refused => {
            core.file(sandbox, live);
            let error = (refused.err())
                .unwrap_or_else(|| EngineError::invalid("a pausing commit wrote no row"));
            return Err(ends(after_rounds, source_failed, error));
        }
    };
    if let Some(held) = held {
        held.pauses();
    }

    // Step 10: the guest's unmounts and the write-back of its other live mounts, its workload
    // stopped, while the network still reaches their servers; the admission closed and egress
    // held, memory shed. A capture that may leave this node or this memory (an
    // archive, a move, the disks alone) drops the scratch disks.
    let cut = Cut::Pause {
        drops_scratch: run.drops_scratch(),
    };
    let written = crate::entry::capture_mounts::unmount(core, &target, &live.vm, &operation, cut)
        .and_then(|()| crate::entry::capture_mounts::hold(core, &target, &pausing, &operation))
        .and_then(|()| match run.leaves_node() {
            true => crate::entry::capture_mounts::flush(core, &pausing),
            false => Ok(()),
        });
    if let Err(error) = written {
        let disposition = crate::entry::capture_mounts::disposition_of(&error);
        return Err(capture_failed(
            core,
            &pausing,
            &checkpointing,
            Some(live),
            disposition,
            error,
        )?);
    }
    // The live mounts' servers stay until the capture is taken: a guest that runs on from one
    // that failed finds each where it was.
    let prepared = crate::entry::admit::cut_admission(core, &operation, sandbox).and_then(|_| {
        core.network
            .close_egress(sandbox)
            .map_err(|error| Core::<D>::subsystem("network", "close egress", error))
    });
    // A pause of the disks alone freezes the guest's filesystems instead: it keeps no page
    // cache. A guest that does not shed its memory is captured as it is: the shed only makes
    // the capture smaller.
    let disks_alone = run.filesystem_only();
    let prepared = match prepared {
        Ok(_) if disks_alone => {
            crate::entry::disk_pause::quiesce(core, &target, operation).map(drop)
        }
        prepared => prepared.map(drop),
    };
    if disks_alone {
        // Frozen, or synced.
    } else if prepared.is_ok() && !after_rounds {
        // After rounds no reclaim runs: the rounds copied the page cache already, and a sync
        // would write it again into the stop's disk layer.
        let mut steps = core.settings.reclaim_steps.clone();
        if run.drop_page_cache && !steps.contains(&ReclaimStep::DropCaches) {
            steps.push(ReclaimStep::DropCaches);
        }
        shed(core, &target, &steps);
    }
    if let Err(error) = prepared {
        return Err(runs_on(core, &pausing, &checkpointing, live, error)?);
    }

    // Step 11: the VMM writes the checkpoint and stays paused; a pause of the disks alone stops the
    // VM, its disks sealed, and writes no memory.
    if disks_alone {
        return crate::entry::disk_pause::seal_disks_alone(
            core,
            &pausing,
            &checkpointing,
            run,
            live,
            &target,
            &mut room,
        );
    }
    if let Err(error) = prepare_staging(&run.staging) {
        return Err(runs_on(core, &pausing, &checkpointing, live, error)?);
    }
    kp::kp_p2(&operation);
    let backend = live.backend_id;
    let generation = live.generation;
    if run.handoff.as_ref().is_some_and(|handoff| handoff.running) {
        return crate::entry::handoff::hold_at_stop(
            core,
            &pausing,
            &checkpointing,
            run,
            live,
            &mut room,
        );
    }
    // A VMM that dies meanwhile keeps its layout until the seal took the disks.
    let _release = core.hold_release(backend);
    let memory = core.assembly.memory_form(sandbox, generation);
    let discards = core.assembly.memory_discards(sandbox, generation);
    let checkpointed = core.driver.checkpoint(
        operation,
        &live.vm,
        CaptureRequest {
            dir: &run.staging,
            memory,
            discards: discards.as_deref(),
            deadline: Instant::now() + core.settings.hook_bound,
        },
    );
    let capture = match checkpointed {
        Ok(capture) => capture,
        Err(error) => {
            let disposition = error.disposition();
            let error = EngineError::Driver {
                operation: "checkpoint",
                source: error,
                location: snafu::location!(),
            };
            return Err(capture_failed(
                core,
                &pausing,
                &checkpointing,
                Some(live),
                disposition,
                error,
            )?);
        }
    };
    kp::kp_p3(&operation);
    seal_and_end(
        core,
        &pausing,
        &checkpointing,
        run,
        live,
        capture,
        &mut room,
    )
}

/// Steps 12 to 14 of a pause whose VM is stopped with its capture staged: the checkpoint placed,
/// its disks retained and recorded, then the VM ended, then the row `paused`. Where a step before
/// the record fails the guest runs on.
pub(crate) fn seal_and_end<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    checkpointing: &OperationDraft,
    run: &PauseRun,
    live: LiveVm<D::Vm>,
    mut capture: Capture,
    room: &mut Room<'_>,
) -> Result<Arc<SandboxEntry>> {
    capture.dir = run.directory.clone();
    capture.drops_scratch = run.drops_scratch();
    let captured = Captured {
        capture,
        directory: run.directory.clone(),
        format: core.driver.restore_format_key(),
        stopped: None,
    };
    let recorded = match place_and_record(core, pausing, run, &captured, room) {
        Ok(recorded) => recorded,
        Err(error) => {
            return Err(take_back(
                core,
                pausing,
                checkpointing,
                run,
                live,
                &captured.capture,
                error,
            )?);
        }
    };
    let backend = live.backend_id;
    end_recorded(core, pausing.sandbox_id, run.id(), live);
    commit_pause(core, pausing, run, &captured, recorded, Some(backend))
}

/// Steps 12 and 13: the staged capture takes its final name, and is recorded under it.
pub(crate) fn place_and_record<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    run: &PauseRun,
    captured: &Captured,
    room: &mut Room<'_>,
) -> Result<Recorded> {
    place(&run.staging, &run.directory)?;
    let recorded = record_pause(core, pausing, run, captured)?;
    room.written(&run.directory);
    Ok(recorded)
}

/// Ends the VM of a pause whose checkpoint is recorded. Nothing undoes the pause from here: a VMM
/// that its `SIGKILL` could not reach stays paused, its disks sealed, and its handle is kept until
/// its exit.
pub(crate) fn end_recorded<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
    live: LiveVm<D::Vm>,
) {
    if let Err((handle, error)) = core.kill_vm(operation, live) {
        tracing::error!(%sandbox, %error, "the VM of a recorded pause did not end; it stays paused");
        if let Some(live) = handle {
            core.live.outlive(live);
        }
    }
    release_servers(core, sandbox);
}

/// Takes a pause back whose checkpoint was not recorded: the guest gets its pages and its disks
/// back and runs on, what was made of the checkpoint goes, and the row returns to `running` with
/// the operation `not_applied`. A VM that cannot take these back stays paused with its files,
/// which hold all of the guest, and its row is quarantined.
pub(crate) fn take_back<D: Driver + 'static>(
    core: &Core<D>,
    pausing: &Arc<SandboxEntry>,
    checkpointing: &OperationDraft,
    run: &PauseRun,
    live: LiveVm<D::Vm>,
    capture: &Capture,
    error: EngineError,
) -> Result<EngineError> {
    let sandbox = pausing.sandbox_id;
    let operation = run.id();
    tracing::warn!(%sandbox, %error, "a pause's checkpoint was not recorded; its guest runs on");
    METRICS.pauses_taken_back_total.inc();
    let mut taken = capture.clone();
    // A placed capture took its staging directory's name with it.
    if std::fs::symlink_metadata(&run.staging).is_ok() {
        taken.dir = run.staging.clone();
    }
    unmake_checkpoint(core, &taken.dir);
    if let Err(kept) = core.driver.resume_held(operation, &live.vm, &taken) {
        tracing::error!(%sandbox, error = %kept, "a pause's guest could not be given back");
        let disposition = match kept.disposition() {
            Disposition::Gone => Disposition::Gone,
            _ => Disposition::Indeterminate,
        };
        return capture_failed(core, pausing, checkpointing, Some(live), disposition, error);
    }
    if let Err(error) = core.assembly.ran_again(sandbox, live.generation) {
        // The guest runs; its next capture finds no open writer and is refused.
        tracing::warn!(%sandbox, %error, "no memory writer stands for the next capture");
    }
    if let Err(error) = remove_checkpoint(core, operation, &taken.dir) {
        tracing::warn!(%sandbox, %error, "the files of a pause that was taken back stay for the sweep");
    }
    if run.filesystem_only()
        && let Some(target) = core.target(pausing, live.backend_id, live.generation)
    {
        crate::entry::disk_pause::thaw(core, &target, operation);
    }
    runs_on(core, pausing, checkpointing, live, error)
}

/// Releases the live mounts' servers of a sandbox whose pause capture stopped its VM; one the
/// plane could not release is left to reconciliation, and the pause seals all the same.
pub(crate) fn release_servers<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) {
    if let Err(error) = core.mounts.release_servers(sandbox) {
        tracing::warn!(%sandbox, %error,
            "the live mounts' servers of a paused sandbox were not released");
    }
}

/// What a pause recorded of its checkpoint, for the commit of its row.
pub(crate) struct Recorded {
    disk_chain: Option<serde_json::Value>,
    memory_form: &'static str,
    memory_base: Option<ArtifactId>,
    archive: Option<agentrun_node_store::ArchiveRow>,
    sealing: agentrun_node_store::SealGuard,
}

/// Asks the store for `write` until it stands, for as many attempts as a seal has.
pub(crate) fn attempted<D: Driver + 'static, T>(
    core: &Core<D>,
    mut write: impl FnMut() -> Result<T>,
) -> Result<T> {
    let attempts = core.settings.seal_attempts.max(1);
    let mut attempt = 1;
    loop {
        match write() {
            Err(error) if attempt < attempts && error.is_retryable() => {
                attempt += 1;
                std::thread::sleep(core.settings.seal_retry_gap);
            }
            written => return written,
        }
    }
}

/// Step 12: the checkpoint's disks are retained under its hold, and the node database records it.
/// A failure leaves no record; the caller decides what becomes of the VM and the files.
pub(crate) fn record_pause<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    run: &PauseRun,
    captured: &Captured,
) -> Result<Recorded> {
    let sandbox = pausing.sandbox_id;
    let operation = run.id();
    let disk_chain = core
        .assembly
        .seal(sandbox, &captured.capture)
        .map_err(|error| {
            Core::<D>::subsystem("start assembly", "retain a capture's disks", error)
        })?;
    let memory_form = if run.filesystem_only() {
        crate::entry::disk_pause::FILESYSTEM_ONLY
    } else {
        "image"
    };
    let mut record = checkpoint_record(
        pausing,
        core.policies.as_ref(),
        operation,
        captured,
        disk_chain.clone(),
    )?;
    memory_form.clone_into(&mut record.memory_form);
    if run.filesystem_only() {
        record.memory_base = None;
        record.envd = None;
    }
    let archive = run
        .archive
        .map(|plan| {
            crate::entry::archive::archive_row(
                sandbox,
                run.artifact_id,
                operation,
                pausing.record.tenancy.0,
                plan,
                run.handoff.as_deref().map(|handoff| {
                    let mut handoff = handoff.clone();
                    let stopped = captured.stopped.map(|stopped| stopped.elapsed());
                    let stopped = stopped.map_or(0, |lasts| lasts.as_millis());
                    handoff.stopped_at_ms = core
                        .now_ms()
                        .saturating_sub(i64::try_from(stopped).unwrap_or(0));
                    // The paused row runs no deadline: the commit carries this one.
                    handoff.running_deadline_ms = handoff
                        .running
                        .then_some(pausing.record.deadline_ms)
                        .filter(|deadline| *deadline != NO_DEADLINE);
                    handoff
                }),
                core.now_ms(),
            )
        })
        .transpose()?;
    let sealing = attempted(core, || {
        crate::entry::capture::record_checkpoint_with(
            core,
            run.artifact_id,
            CHECKPOINT_KIND,
            &record,
            &operation,
            archive.as_ref(),
        )
    })?;
    kp::kp_p4(&operation);
    Ok(Recorded {
        disk_chain,
        memory_form,
        memory_base: record.memory_base,
        archive,
        sealing,
    })
}

/// Step 14: the shard commits `paused` with no deadline and the operation; what the row gives up
/// stays charged to its VMM until the VMM exited. A commit that keeps failing leaves the row
/// `pausing` over its recorded checkpoint, which the node's next start commits.
pub(crate) fn commit_pause<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    run: &PauseRun,
    captured: &Captured,
    recorded: Recorded,
    exiting: Option<agentrun_identity::BackendId>,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = pausing.sandbox_id;
    let operation = run.id();
    let Recorded {
        disk_chain,
        memory_form,
        memory_base,
        archive,
        sealing,
    } = recorded;
    let now = core.now_ms();
    let mut paused = pausing.to_draft();
    paused.state = NodeState::Paused;
    paused.updated_at_ms = now;
    paused.record.backend_id = None;
    paused.record.deadline_ms = NO_DEADLINE;
    paused.record.memory_base = memory_base;
    paused.record.snapshot = Some(SnapshotRecord {
        artifact_id: run.artifact_id,
        directory: captured.directory.display().to_string(),
        memory_form: memory_form.to_owned(),
        disk_chain: disk_chain.and_then(agentrun_node_store::Section::new),
        memory_chain: None,
        keeps_scratch: !run.drops_scratch() && crate::engine::scratch_mib_of(&paused.record) > 0,
    });
    let done = applied(
        &run.operation,
        Some(serde_json::json!({ "artifact_id": run.artifact_id.to_string() })),
        now,
    );
    let permit = core.store.background_permit();
    let committed = attempted(core, || {
        core.commit(
            &operation,
            WriterUse::Seal,
            sandbox,
            Some(paused.clone()),
            std::slice::from_ref(&done),
            Some(Intent {
                admission: None,
                exiting,
            }),
        )
    });
    drop(permit);
    drop(sealing);
    let paused = committed
        .inspect_err(|error| {
            tracing::error!(%sandbox, %error, "a pause's row was not committed; its checkpoint is recorded, and the next start of the node commits it");
        })?
        .ok_or_else(|| EngineError::invalid("a seal wrote no row"))?;
    kp::kp_p5(&operation);
    if let Some(archive) = &archive {
        core.archive_tasks.sealed(archive, core.now_ms());
    }
    core.probes.lock().remove(&sandbox);
    core.own_pauses.lock().remove(&sandbox);
    Ok(paused)
}

/// A step before the VMM call failed with the guest running: egress and mounts go back, and the
/// row returns to `running` with the operation `not_applied`.
pub(crate) fn runs_on<D: Driver + 'static>(
    core: &Core<D>,
    pausing: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    live: LiveVm<D::Vm>,
    error: EngineError,
) -> Result<EngineError> {
    let sandbox = pausing.sandbox_id;
    let target = core.target(pausing, live.backend_id, live.generation);
    let _ = core.network.open_egress(sandbox);
    // The run goes on after its network closed: another admission, another mark, forwarding
    // its live mounts' servers, which the guest mounts again with what else it unmounted.
    crate::entry::capture_mounts::mount_again(
        core,
        pausing,
        target.as_ref(),
        &live.vm,
        &operation.operation_id,
        true,
    );
    // Its workload runs on once its mounts stand again.
    if let Some(target) = &target {
        crate::entry::capture_mounts::release(core, target, &operation.operation_id);
    }
    core.file(sandbox, live);
    let mut running = pausing.to_draft();
    running.state = NodeState::Running;
    running.updated_at_ms = core.now_ms();
    let record = failed(
        operation,
        Disposition::NotApplied,
        &ErrorRecord::of(&error),
        core.now_ms(),
    )?;
    core.commit(
        &operation.operation_id,
        WriterUse::Step,
        sandbox,
        Some(running),
        &[record],
        None,
    )?;
    Ok(error)
}

/// The capture failure table at the VMM call.
pub(crate) fn capture_failed<D: Driver + 'static>(
    core: &Core<D>,
    capturing: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    handle: Option<LiveVm<D::Vm>>,
    disposition: Disposition,
    error: EngineError,
) -> Result<EngineError> {
    let sandbox = capturing.sandbox_id;
    let now = core.now_ms();
    match fate(disposition) {
        CaptureFate::RunsOn => match handle {
            Some(live) => runs_on(core, capturing, operation, live, error),
            None => quarantine(core, capturing, operation, None, disposition, &error),
        },
        CaptureFate::Gone => {
            if let Some(live) = handle {
                core.file(sandbox, live);
            }
            quarantine(core, capturing, operation, None, Disposition::Gone, &error)
        }
        CaptureFate::InDoubt => {
            let backend = handle
                .as_ref()
                .map(|live| live.backend_id)
                .or(capturing.record.backend_id);
            if let Some(live) = handle {
                core.file(sandbox, live);
            }
            let _ = now;
            quarantine(core, capturing, operation, backend, disposition, &error)
        }
    }
}

fn quarantine<D: Driver + 'static>(
    core: &Core<D>,
    capturing: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    backend: Option<agentrun_identity::BackendId>,
    disposition: Disposition,
    error: &EngineError,
) -> Result<EngineError> {
    let sandbox = capturing.sandbox_id;
    // The row and the answer say only that the outcome is unknown: what the VMM did is told here
    // or nowhere.
    tracing::error!(%sandbox, %disposition, ?error, "a capture's VM is gone or in doubt: quarantined");
    let mut draft = capturing.to_draft();
    draft.state = NodeState::Quarantined;
    draft.updated_at_ms = core.now_ms();
    draft.record.backend_id = backend;
    let record = failed(
        operation,
        Disposition::Indeterminate,
        &in_doubt_error(sandbox),
        core.now_ms(),
    )?;
    core.commit(
        &operation.operation_id,
        WriterUse::Step,
        sandbox,
        Some(draft),
        &[record],
        None,
    )?;
    Ok(in_doubt_error(sandbox).to_error(operation.operation_id))
}

/// Asks the guest to do `steps`, which shed its memory, before a capture. One that does not, or not
/// in time, is captured all the same: a memory capture keeps the page cache, and the shed only
/// makes it smaller. Answers whether the guest's agent knows such steps at all.
pub(crate) fn shed<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    steps: &[ReclaimStep],
) -> bool {
    use agentrun_guest_wire::operations::ReclaimResult;
    if steps.is_empty() || !core.guest_profile().reclaim {
        return false;
    }
    let sandbox = target.sandbox_id;
    let budget = core.settings.reclaim_step_budget;
    match core.guest.prepare_capture(target, steps, budget) {
        Ok(steps) => {
            for step in &steps {
                let labels = CaptureStep::of(step.step, Some(step.outcome));
                METRICS.capture_steps_total.with(labels).inc();
                if step.outcome != ReclaimResult::Ran {
                    tracing::info!(%sandbox, step = ?step.step, outcome = ?step.outcome, "a step of the guest before its capture did not end");
                }
            }
            (steps.iter()).any(|step| step.outcome != ReclaimResult::Unsupported)
        }
        Err(error) => {
            for step in steps {
                let labels = CaptureStep::of(*step, None);
                METRICS.capture_steps_total.with(labels).inc();
            }
            tracing::info!(%sandbox, %error, "the guest did not shed memory before its capture");
            !matches!(error, GuestError::Unsupported { .. })
        }
    }
}

#[cfg(test)]
#[path = "pause.test.rs"]
pub(crate) mod tests;
