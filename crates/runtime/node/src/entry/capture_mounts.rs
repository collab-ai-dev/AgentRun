//! The guest's unmounts before a capture and its mounts again after one it runs on from.
//!
//! - Each live mount under `detach_on_pause` is unmounted strictly while the network still
//!   reaches its server, before the admission closes; the capture's release then stops the
//!   servers. A snapshot has every live mount unmounted so, whatever its policy: another sandbox
//!   may start from it, which these servers do not answer.
//! - A pause that keeps live mounts (`remount_on_resume`) has the guest stop its workload and
//!   write back what it stored in them, also before the admission closes ([`hold`]). The workload
//!   stays stopped: the seed of the restore lets it run, or [`release`] where the guest runs on.
//! - Before a capture that may leave this node, the live mounts' servers send their stores all they
//!   hold ([`flush_ahead`], [`flush`]).
//! - Each scratch disk a capture drops (an archived pause, a move, a pause of the disks alone, a
//!   snapshot a fork restores) is unmounted strictly; the guest flushes it and parks its path
//!   on an empty read-only `tmpfs`, so a write in the gap fails.
//! - Each live filesystem (virtio-fs) is unmounted strictly by the guest, then its device is
//!   detached and the VMM waits until the guest gave it up; the run that goes on from the
//!   capture has each device attached again and the guest mount it again. A restore of a
//!   checkpoint taken so attaches each device to the restored VM ([`attach_filesystems`]).
//! - A busy mount refuses the capture as `not_capturable` (`live_fs_busy`, naming the holders the
//!   guest named), with the guest running on: what was unmounted is mounted again. A capture that
//!   fails after the unmounts, and a snapshot, has the guest mount them again too: the live
//!   mounts from their servers (acquired again where the capture released them, the admission
//!   forwarding their new ports), the scratch disks from the devices their unmount named.
//! - A detach whose rollback fails leaves the guest without a filesystem it had: the outcome is
//!   indeterminate ([`disposition_of`]), and the capture quarantines the sandbox.
//! - A checkpoint that dropped the scratch disks names them: each restore of it (on this node or
//!   another, a fork's child) lays each fresh over its base, and its guest mounts it with its
//!   declared root again ([`restore_mounts`], [`restored_blocks`]).

use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_guest_wire::operations::{BlockFilesystem, MountBlockRequest, UnmountBlockRequest};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_mounts::declaration::ScratchFs;
use agentrun_mounts::{Declaration, RemountGeneration, ScratchShape, SourceKind};
use agentrun_node_store::SandboxEntry;
use agentrun_vmm_driver::{Capture, Driver};
use agentrun_vmm_ir::VmDescription;

use crate::engine::Core;
use crate::entry::admit::{Forwards, reopen_admission_with};
use crate::entry::network_mend::OwedMounts;
use crate::error::{EngineError, GuestNotReadySnafu, NotCapturableSnafu, Result};
use crate::metrics::{PHASES, PhaseLabel};
use crate::subsystems::{
    Cut, GuestError, GuestTarget, LiveMounts, MountRefusal, MountedLive, NetworkPlane,
};

/// The bound on the guest's unmounts before a capture, and on its mounts again after one.
pub(crate) const MOUNTS_BOUND: Duration = Duration::from_secs(30);

/// No new session of a sandbox reaches its guest while this is held: one that started a program
/// in a guest without its mounts would write beside them, or keep the empty directory open.
pub(crate) struct SessionsHeld<'a> {
    network: &'a dyn NetworkPlane,
    sandbox: SandboxId,
}

impl Drop for SessionsHeld<'_> {
    fn drop(&mut self) {
        self.network.let_sessions(self.sandbox);
    }
}

/// Holds the new sessions of `sandbox` where a capture with `cut` has its guest unmount anything.
/// A guest that keeps all it has is stopped for milliseconds, which its sessions wait.
pub(crate) fn hold_sessions<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    cut: Cut,
) -> Option<SessionsHeld<'_>> {
    let parts = !core.mounts.capture_unmounts(sandbox, cut).is_empty()
        || !core.mounts.checkpoint_filesystems(sandbox).is_empty();
    parts.then(|| {
        let network = &*core.network;
        network.hold_sessions(sandbox);
        SessionsHeld { network, sandbox }
    })
}

/// Has the guest unmount, before a capture of `target`, each live mount and scratch disk that
/// `cut` leaves out of it. A refusal mounts again what
/// was unmounted and answers `not_capturable`; the guest runs on. The scratch disks' mounts
/// are held for [`mount_again`].
pub(crate) fn unmount<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
    operation: &OperationId,
    cut: Cut,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let plan = core.mounts.capture_unmounts(sandbox, cut);
    let filesystems = core.mounts.checkpoint_filesystems(sandbox);
    if plan.is_empty() && filesystems.is_empty() {
        return Ok(());
    }
    let deadline = Instant::now() + MOUNTS_BOUND;
    let key = operation.to_string();
    let generation = RemountGeneration::new(target.tenancy, target.generation).wire();
    if !plan.live.is_empty()
        && let Err(error) = core
            .guest
            .unmount_live(target, &key, generation, &plan.live, deadline)
    {
        // The guest may have unmounted some before the busy one: each is mounted again.
        mount_again_now(core, target, vm, operation);
        return NotCapturableSnafu {
            sandbox,
            reason: format!("{}: {error}", not_unmounted(&error)),
        }
        .fail();
    }
    if !filesystems.is_empty() {
        // A rollback attaches again what was detached: each socket is lent as at an attach.
        let sockets = sockets_of(&filesystems);
        let devices = agentrun_mounts::checkpoint::DriverFsDevices {
            driver: &core.driver,
            vm,
            operation: *operation,
            epoch: core.identity.process_epoch(),
            sockets: &sockets,
        };
        let guest = GuestFilesystems {
            core,
            target,
            key: &key,
            deadline,
        };
        match agentrun_mounts::checkpoint::detach_live_filesystems(&devices, &guest, &filesystems) {
            Ok(()) => core.mounts.hold_detached(sandbox, filesystems),
            Err(error) => {
                // What was detached is attached again and mounted. A rollback that fails left
                // the guest without a filesystem it had: indeterminate, and the capture
                // quarantines the sandbox.
                mount_again_now(core, target, vm, operation);
                if matches!(error, agentrun_mounts::MountError::Indeterminate { .. }) {
                    tracing::error!(%sandbox, %error, "a live filesystem's detach was not rolled back");
                    return Err(EngineError::ambiguous(format!(
                        "sandbox {sandbox}: a live filesystem's detach was not rolled back: {error}"
                    )));
                }
                return NotCapturableSnafu {
                    sandbox,
                    reason: format!("live_fs_busy: {error}"),
                }
                .fail();
            }
        }
    }
    let mut parked = Vec::with_capacity(plan.scratch.len());
    let asked = Instant::now();
    for disk in &plan.scratch {
        let request = UnmountBlockRequest {
            generation: target.generation.0,
            name: disk.name.to_string(),
        };
        match core.guest.unmount_block(target, &key, &request, deadline) {
            Ok(Some(device)) => parked.push(MountBlockRequest {
                generation: target.generation.0,
                name: disk.name.to_string(),
                device,
                guest_path: disk.guest_path.as_str().to_owned(),
                fs: match disk.fs {
                    ScratchFs::Ext4 => BlockFilesystem::Ext4,
                    ScratchFs::Xfs => BlockFilesystem::Xfs,
                },
                // Its root was set when the disk was fresh.
                root: None,
            }),
            // The guest never mounted it.
            Ok(None) => {}
            Err(error) => {
                core.mounts.hold_remounts(sandbox, parked);
                mount_again_now(core, target, vm, operation);
                return NotCapturableSnafu {
                    sandbox,
                    reason: format!(
                        "{}: scratch disk `{}`: {error}",
                        not_unmounted(&error),
                        disk.name
                    ),
                }
                .fail();
            }
        }
    }
    if !plan.scratch.is_empty() {
        PHASES.observe(PhaseLabel::ScratchUnmount, asked.elapsed());
    }
    core.mounts.hold_remounts(sandbox, parked);
    Ok(())
}

/// Why the guest did not unmount what a capture asked it to: something holds it, as the guest
/// says, or the guest gave no answer.
fn not_unmounted(error: &GuestError) -> &'static str {
    match error {
        GuestError::Unanswered { .. } | GuestError::Cancelled => "live_fs_not_unmounted",
        _ => "live_fs_busy",
    }
}

/// The bound of one request that lets a held workload run on, and how often it is sent.
const RELEASE_BOUND: Duration = Duration::from_secs(5);
const RELEASE_TRIES: u32 = 3;

/// Has the guest of `target` stop its workload and write back what it stored in the live mounts
/// that a capture of `entry` keeps, while the network still reaches their servers: a page that a
/// process stored through a shared mapping reaches its server only then, and after the restore
/// another server answers, which cannot take it. A sandbox with no such mount is asked nothing. A
/// guest that did not write all of it back is not captured: it runs on, and the caller releases
/// it ([`release`]).
pub(crate) fn hold<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    entry: &SandboxEntry,
    operation: &OperationId,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let paths = core.mounts.kept_writable(sandbox);
    if paths.is_empty() {
        return Ok(());
    }
    let asked = Instant::now();
    let budget = hold_budget(core, entry);
    let held = core
        .guest
        .hold_workload(target, &operation.to_string(), &paths, budget);
    if let Err(error) = held {
        return NotCapturableSnafu {
            sandbox,
            reason: format!("live_fs_not_written_back: {error}"),
        }
        .fail();
    }
    PHASES.observe(PhaseLabel::WorkloadHold, asked.elapsed());
    Ok(())
}

/// The time the servers have to send their stores what they hold while the guest still runs.
const FLUSH_AHEAD: Duration = Duration::from_secs(30);

/// Has the live mounts' servers send their stores what they hold before a capture that may leave
/// this node, while the guest still runs: [`flush`] then finds little left. It may fail: `flush`
/// judges.
pub(crate) fn flush_ahead<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) {
    let ahead = core
        .mounts
        .flush_servers(sandbox, Instant::now() + FLUSH_AHEAD);
    if let Err(error) = ahead {
        tracing::info!(%sandbox, %error, "the live mounts' servers did not send what they hold ahead of a capture");
    }
}

/// Has the live mounts' servers send their stores everything they hold, once the guest of a
/// capture that may leave this node writes no more. The next run may start on another node, whose
/// servers read the stores alone: a store that lacks a change would show it older files. Such a
/// capture is refused, and the guest runs on.
pub(crate) fn flush<D: Driver + 'static>(core: &Core<D>, entry: &SandboxEntry) -> Result<()> {
    let sandbox = entry.sandbox_id;
    let deadline = Instant::now() + hold_budget(core, entry);
    let reason = match core.mounts.flush_servers(sandbox, deadline) {
        Ok(0) => return Ok(()),
        Ok(owed) => {
            format!("live_fs_not_stored: the stores of its live mounts lack {owed} changes")
        }
        Err(error) => format!("live_fs_not_stored: {error}"),
    };
    NotCapturableSnafu { sandbox, reason }.fail()
}

/// The time that a paused sandbox which is to leave this node gives its stores.
const STORES_ASKED: Duration = Duration::from_secs(10);

/// Refuses for now that paused `sandbox` leaves this node, while the store of a live mount lacks
/// a change: its pause stayed here and did not wait for the stores, whose servers may still send.
pub(crate) fn stores_hold<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) -> Result<()> {
    let reason = match core
        .mounts
        .stores_lack(sandbox, Instant::now() + STORES_ASKED)
    {
        Ok(0) => return Ok(()),
        Ok(lacking) => format!("the stores of its live mounts lack {lacking} changes"),
        Err(error) => format!("the stores of its live mounts were not asked: {error}"),
    };
    Err(EngineError::ArchiveSettling {
        sandbox,
        reason,
        location: snafu::location!(),
    })
}

/// Lets the workload of a guest that runs on from a capture run again, where [`hold`] may have
/// stopped it: also where its answer was lost.
pub(crate) fn release<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: &OperationId,
) {
    let sandbox = target.sandbox_id;
    if core.mounts.kept_writable(sandbox).is_empty() {
        return;
    }
    for left in (0..RELEASE_TRIES).rev() {
        // Each try is a request of its own: the agent answers a key it knows from memory.
        let key = format!("{operation}:{left}");
        match core.guest.release_workload(target, &key, RELEASE_BOUND) {
            Ok(_) => return,
            Err(error) if left > 0 => {
                tracing::warn!(%sandbox, %error, "a held workload was not released: it is asked again");
            }
            Err(error) => {
                tracing::error!(%sandbox, %error, "the workload of a guest that runs on may stand still: no release was answered");
            }
        }
    }
}

/// How long the hold of `entry`'s workload may take: the budget its live filesystem names, at
/// most the node's maximum, else the node's.
fn hold_budget<D: Driver + 'static>(core: &Core<D>, entry: &SandboxEntry) -> Duration {
    crate::entry::slots::mounts_of(entry)
        .and_then(|mounts| mounts.hold_budget_ms)
        .map_or(core.settings.workload_hold_budget, |ms| {
            Duration::from_millis(u64::from(ms)).min(core.settings.workload_hold_budget_max)
        })
}

/// Refuses a create whose hold may take longer than this node waits: another node may. A run
/// that started elsewhere is held within this node's maximum instead.
pub(crate) fn check_hold_budget<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    mounts: &LiveMounts,
) -> Result<()> {
    let most = core.settings.workload_hold_budget_max;
    match mounts.hold_budget_ms {
        Some(ms) if Duration::from_millis(u64::from(ms)) > most => {
            let reason = format!(
                "live_fs.hold_budget_ms is {ms}, and this node holds a workload for {} ms at most",
                most.as_millis()
            );
            let provider = None;
            let refusal = MountRefusal::Infeasible { provider, reason };
            Err(crate::entry::create::mount_refusal(sandbox, refusal))
        }
        _ => Ok(()),
    }
}

/// The disposition of a capture [`unmount`] refused: `indeterminate` where a live filesystem's
/// detach was not rolled back (the guest lost a filesystem it had, so the sandbox is
/// quarantined), `not_applied` where the guest runs on with its mounts.
pub(crate) fn disposition_of(error: &EngineError) -> Disposition {
    if matches!(error, EngineError::Ambiguous { .. }) {
        Disposition::Indeterminate
    } else {
        Disposition::NotApplied
    }
}

/// Has the guest of a capture that unmounted nothing of the servers' (a refusal before the
/// release) mount its live mounts and parked scratch disks again.
fn mount_again_now<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
    operation: &OperationId,
) {
    attach_again(core, target, vm, operation);
    let sandbox = target.sandbox_id;
    let mounted = servers_again(core, sandbox, operation, target.tenancy, target.generation);
    // Each ask is one of its own: the run goes on under this operation as well, and asks again.
    let key = format!("{operation}:refused");
    give_again(core, target, operation, &key, mounted.as_ref());
}

/// The live mounts of the run of `sandbox` that goes on at `generation`: their servers, acquired
/// again where the capture released them. None where they were not, which is owed to the guest.
fn servers_again<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: &OperationId,
    tenancy: agentrun_identity::Tenancy,
    generation: agentrun_identity::ExecutionGeneration,
) -> Option<MountedLive> {
    let set_up = core
        .mounts
        .set_up_live(sandbox, *operation, tenancy, generation);
    set_up
        .inspect_err(|error| {
            tracing::warn!(%sandbox, %error, "a run that goes on did not set its live mounts up again: it is tried again");
            let live = OwedMounts {
                live: true,
                ..OwedMounts::default()
            };
            core.network_mends.owe_mounts(sandbox, live);
        })
        .ok()
}

/// Has the guest of `target`, which runs on, mount what a capture had it unmount: the live mounts
/// of `mounted` once its network serves them, and the parked scratch disks. What it does not
/// mount now is owed to it, and it is asked again until it has it.
fn give_again<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: &OperationId,
    key: &str,
    mounted: Option<&MountedLive>,
) {
    let sandbox = target.sandbox_id;
    let blocks = core.mounts.take_remounts(sandbox);
    let all: &[_] = mounted.map_or(&[], |mounted| &mounted.guest);
    if all.is_empty() && blocks.is_empty() {
        return;
    }
    let live = served_mounts(core, sandbox, operation, all);
    let mut owed = OwedMounts {
        live: live.len() != all.len(),
        ..OwedMounts::default()
    };
    if !live.is_empty() || !blocks.is_empty() {
        let asked = Instant::now();
        let deadline = asked + MOUNTS_BOUND;
        let given = core
            .guest
            .mount_again(target, key, live, &blocks, deadline)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                // Live mounts the guest was not asked for are not its mounts yet.
                if owed.live {
                    return Ok(());
                }
                let activated = core.mounts.activate(sandbox);
                activated.map_err(|error| error.to_string())
            });
        match given {
            Ok(()) if !blocks.is_empty() => {
                PHASES.observe(PhaseLabel::ScratchMount, asked.elapsed());
            }
            Ok(()) => {}
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a guest that runs on did not mount its mounts again: it is asked again");
                owed.live |= !live.is_empty();
                owed.scratch = !blocks.is_empty();
            }
        }
    }
    core.network_mends.owe_mounts(sandbox, owed);
}

/// The live mounts of `live` the guest can be asked for now: all of them once the run's network
/// serves them, and none where it does not, which the log names. Its scratch disks do not hang
/// on that.
fn served_mounts<'a, D: Driver + 'static>(
    core: &Core<D>,
    sandbox: agentrun_identity::SandboxId,
    operation: &OperationId,
    live: &'a [agentrun_mounts::live::GuestLiveMount],
) -> &'a [agentrun_mounts::live::GuestLiveMount] {
    if live.is_empty() {
        return live;
    }
    let deadline = Instant::now() + MOUNTS_BOUND;
    match crate::entry::admit::await_served(core, operation, sandbox, deadline) {
        Ok(()) => live,
        Err(error) => {
            tracing::warn!(%sandbox, %error, "a guest that runs on is not asked for its live mounts");
            &[]
        }
    }
}

/// After a capture the guest of `entry` runs on from: its live mounts set up again, an admission
/// that forwards to them where the capture may have `closed` the one it had, and the guest's
/// mounts again of them and of the parked scratch disks.
pub(crate) fn mount_again<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    target: Option<&GuestTarget>,
    vm: &D::Vm,
    operation: &OperationId,
    closed: bool,
) {
    let sandbox = entry.sandbox_id;
    // The live filesystems first: their devices attached again, the guest mounting each.
    match target {
        Some(target) => attach_again(core, target, vm, operation),
        None => {
            if !core.mounts.take_detached(sandbox).is_empty() {
                tracing::error!(%sandbox, "a run that goes on names no execution: its live filesystems stay detached");
            }
        }
    }
    let generation = target.map_or(entry.record.execution_generation, |t| t.generation);
    let mounted = servers_again(core, sandbox, operation, entry.record.tenancy, generation);
    let forwards: &[_] = mounted.as_ref().map_or(&[], |mounted| &mounted.forwards);
    // A capture refused before it closed the admission left it as it was: every connection of
    // the guest goes on.
    if closed && !still_admitted(core, sandbox, generation.0, forwards) {
        let forwards = Forwards::To(forwards);
        let opened = reopen_admission_with(core, operation, entry, generation.0, forwards);
        if let Err(error) = opened {
            tracing::warn!(%sandbox, %error, "a run that goes on was not admitted again: it is tried again");
            let reason = error.to_string();
            core.network_mends
                .owe_network(sandbox, reason, OwedMounts::default());
        }
    }
    match target {
        Some(target) => {
            let key = operation.to_string();
            give_again(core, target, operation, &key, mounted.as_ref());
        }
        None => {
            tracing::warn!(%sandbox, "a run that goes on names no execution: its guest keeps its mounts parked");
        }
    }
}

/// The mounts a snapshot of `sandbox` has its guest unmount.
pub(crate) fn cut_from<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) -> OwedMounts {
    let plan = core.mounts.capture_unmounts(sandbox, Cut::Source);
    OwedMounts {
        live: !plan.live.is_empty(),
        scratch: !plan.scratch.is_empty(),
        ..OwedMounts::default()
    }
}

/// Whether the admission of the run of `sandbox` at `generation` stands open and forwards to
/// `forwards`.
fn still_admitted<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    generation: u64,
    forwards: &[(u16, u16)],
) -> bool {
    let standing = crate::entry::admit::standing(core, &sandbox);
    matches!(
        standing,
        Ok(Some((agentrun_net::AdmissionPhase::Open, admission)))
            if admission.generation == generation && admission.forwards == forwards
    )
}

/// The guest's mounts of the scratch disks that a capture of the run in `vm` parked, from the
/// drives they were mounted from. Their roots were set when the disks were fresh.
pub(crate) fn parked_blocks<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    vm: &D::Vm,
    generation: u64,
) -> Vec<MountBlockRequest> {
    let mut blocks = restored_blocks(core, sandbox, vm, generation);
    for block in &mut blocks {
        block.root = None;
    }
    blocks
}

/// Attaches again the live filesystems a capture of the run at `target` detached, and has the
/// guest mount each again. A failure leaves the guest without a filesystem it had, which the
/// log names.
fn attach_again<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
    operation: &OperationId,
) {
    let detached = core.mounts.take_detached(target.sandbox_id);
    if detached.is_empty() {
        return;
    }
    // A daemon serves one connection: the detach ended it.
    if let Err(error) = core.mounts.rebind_filesystems(target.sandbox_id) {
        tracing::error!(sandbox = %target.sandbox_id, %error, "a live filesystem's daemon was not started again");
    }
    if let Err(error) = attach(core, target, vm, operation, &detached) {
        tracing::error!(sandbox = %target.sandbox_id, %error, "a live filesystem was not attached and mounted again");
    }
}

/// Attaches each live filesystem of `filesystems` to `vm`, each socket lent from the path the
/// node's exporter serves, and has the guest of `target` mount each again.
fn attach<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
    operation: &OperationId,
    filesystems: &[agentrun_mounts::checkpoint::LiveFilesystem],
) -> std::result::Result<(), agentrun_mounts::MountError> {
    let sockets = sockets_of(filesystems);
    let devices = agentrun_mounts::checkpoint::DriverFsDevices {
        driver: &core.driver,
        vm,
        operation: *operation,
        epoch: core.identity.process_epoch(),
        sockets: &sockets,
    };
    let key = operation.to_string();
    let guest = GuestFilesystems {
        core,
        target,
        key: &key,
        deadline: Instant::now() + MOUNTS_BOUND,
    };
    agentrun_mounts::checkpoint::reattach_live_filesystems(&devices, &guest, filesystems)
}

/// Each live filesystem's socket, observed at the path the node's exporter serves, by tag.
fn sockets_of(
    filesystems: &[agentrun_mounts::checkpoint::LiveFilesystem],
) -> Vec<(String, agentrun_vmm_driver::EndpointOwner)> {
    filesystems
        .iter()
        .filter_map(|fs| {
            agentrun_vmm_driver::EndpointOwner::from_path(
                format!("filesystem {}", fs.device.tag),
                agentrun_vmm_driver::EndpointKind::Socket,
                fs.device.socket.as_path(),
            )
            .inspect_err(|error| {
                tracing::warn!(tag = %fs.device.tag, %error, "a filesystem's socket was not observed");
            })
            .ok()
            .map(|owner| (fs.device.tag.clone(), owner))
        })
        .collect()
}

/// A restore of a checkpoint whose capture detached the run's live filesystems: the restored
/// VM holds none of their devices, so each is attached and the guest of `target` mounts it.
pub(crate) fn attach_filesystems<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
    operation: &OperationId,
) -> std::result::Result<(), agentrun_mounts::MountError> {
    let filesystems = core.mounts.checkpoint_filesystems(target.sandbox_id);
    if filesystems.is_empty() {
        return Ok(());
    }
    attach(core, target, vm, operation, &filesystems)
}

/// The guest's mount of each scratch disk of the VM `vm` restores: the device of its drive in
/// the restored layout, its filesystem, and the owner and mode of its fresh root. A disk the
/// checkpoint dropped is fresh over its base, where the guest's parked path takes it again; one
/// the checkpoint kept the guest holds mounted already, which its agent answers as mounted.
pub(crate) fn restored_scratch<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: agentrun_identity::SandboxId,
    vm: &D::Vm,
    scratch: &[agentrun_mounts::GuestScratch],
    generation: u64,
) -> Vec<MountBlockRequest> {
    if scratch.is_empty() {
        return Vec::new();
    }
    let Some(laid) = core.driver.vm_description(vm) else {
        tracing::warn!(%sandbox, "a restored VM describes no drive: its scratch disks stay parked");
        return Vec::new();
    };
    let template_disks = laid
        .spec()
        .data_disks
        .iter()
        .filter(|disk| !disk.scratch)
        .count();
    crate::entry::create::scratch_mounts(&laid, template_disks, scratch, generation)
}

/// After a restore of the run's own checkpoint: the guest of `target` mounts each scratch disk
/// from the restored VM's drive (what a capture parked is no longer held), before its live
/// mounts. A disk it does not mount fails the run: its path would stay parked, empty and
/// read-only, with nothing to say so.
pub(crate) fn mount_restored_scratch<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    vm: &D::Vm,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    // The devices a capture's unmount named belong to the VM that ended.
    core.mounts.take_remounts(sandbox);
    let scratch = core.mounts.capture_unmounts(sandbox, Cut::Source).scratch;
    let blocks = restored_scratch(core, sandbox, vm, &scratch, target.generation.0);
    if blocks.len() != scratch.len() {
        return GuestNotReadySnafu {
            sandbox,
            reason: format!(
                "its VM describes {} drives of its {} scratch disks",
                blocks.len(),
                scratch.len()
            ),
        }
        .fail();
    }
    if blocks.is_empty() {
        return Ok(());
    }
    let asked = Instant::now();
    let deadline = asked + MOUNTS_BOUND;
    for block in &blocks {
        core.guest
            .mount_block(target, block, deadline)
            .map_err(|error| {
                GuestNotReadySnafu {
                    sandbox,
                    reason: format!("scratch disk `{}`: {error}", block.name),
                }
                .build()
            })?;
    }
    PHASES.observe(PhaseLabel::ScratchMount, asked.elapsed());
    Ok(())
}

/// The scratch disks a capture of `entry` dropped, which its checkpoint names: none where it
/// kept them or the run had none.
pub(crate) fn dropped_scratch(entry: &SandboxEntry, capture: &Capture) -> Option<Vec<Declaration>> {
    if !capture.drops_scratch {
        return None;
    }
    let mut scratch: Vec<Declaration> = crate::entry::slots::mounts_of(entry)?
        .mounts
        .into_iter()
        .filter(|declaration| declaration.kind() == SourceKind::Ephemeral)
        .collect();
    scratch.sort_by(|a, b| a.name().cmp(b.name()));
    (!scratch.is_empty()).then_some(scratch)
}

/// The mounts a restore of the checkpoint whose VM is `saved` starts with: the scratch disks
/// the start names (a restore on another node or of an archive names its record's), or else
/// those the checkpoint's capture dropped (`dropped`; a fork's child, a create from the
/// checkpoint), beside the start's live mounts. The checkpoint's drives carry each disk, fresh
/// over its base: the disks named must be exactly its scratch drives, in name order and of
/// their sizes, or the restore is refused before any side effect. A checkpoint that `kept` its
/// disks needs none named: its memory has them mounted. Answers the mounts where they change.
pub(crate) fn restore_mounts(
    mounts: &LiveMounts,
    dropped: Option<&[Declaration]>,
    kept: bool,
    saved: &VmDescription,
) -> Result<Option<LiveMounts>> {
    let named: Vec<&Declaration> = mounts
        .mounts
        .iter()
        .filter(|declaration| declaration.kind() == SourceKind::Ephemeral)
        .collect();
    let taken = named.is_empty() && dropped.is_some_and(|dropped| !dropped.is_empty());
    let mut disks = if taken {
        dropped.unwrap_or_default().iter().collect()
    } else {
        named
    };
    disks.sort_by(|a, b| a.name().cmp(b.name()));
    let drives: Vec<u64> = saved
        .spec()
        .data_disks
        .iter()
        .filter(|disk| disk.scratch)
        .map(|disk| disk.size_bytes)
        .collect();
    if disks.is_empty() && (drives.is_empty() || kept) {
        return Ok(None);
    }
    let sizes: Vec<u64> = disks
        .iter()
        .map(|declaration| {
            declaration
                .scratch()
                .and_then(|spec| ScratchShape::of(spec).ok())
                .map_or(0, |shape| shape.size_bytes())
        })
        .collect();
    if sizes != drives {
        let names: Vec<String> = disks
            .iter()
            .map(|declaration| declaration.name().to_string())
            .collect();
        return Err(EngineError::Unsupported {
            what: format!(
                "a restore whose scratch disks ({}) are not its checkpoint's {} scratch drives",
                names.join(", "),
                drives.len()
            ),
            location: snafu::location!(),
        });
    }
    Ok(taken.then(|| LiveMounts {
        mounts: mounts
            .mounts
            .iter()
            .cloned()
            .chain(disks.into_iter().cloned())
            .collect(),
        live_fs: mounts.live_fs,
        hold_budget_ms: mounts.hold_budget_ms,
    }))
}

/// The guest's mount of each scratch disk of a restore's VM `vm`, from the drive the
/// checkpoint laid fresh over its base, with its declared root: what the start of a restore
/// has the guest mount after readiness.
pub(crate) fn restored_blocks<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: agentrun_identity::SandboxId,
    vm: &D::Vm,
    generation: u64,
) -> Vec<MountBlockRequest> {
    let scratch = core.mounts.capture_unmounts(sandbox, Cut::Source).scratch;
    restored_scratch(core, sandbox, vm, &scratch, generation)
}

/// The guest's steps around a checkpoint of its live filesystems, over the agent link.
struct GuestFilesystems<'a, D: Driver + 'static> {
    core: &'a Core<D>,
    target: &'a GuestTarget,
    key: &'a str,
    deadline: Instant,
}

impl<D: Driver + 'static> GuestFilesystems<'_, D> {
    fn one(
        tag: &str,
        guest_path: &agentrun_domain::GuestPath,
        read_only: bool,
    ) -> [agentrun_mounts::plane::GuestFilesystem; 1] {
        [agentrun_mounts::plane::GuestFilesystem {
            tag: tag.to_owned(),
            guest_path: guest_path.clone(),
            read_only,
        }]
    }
}

impl<D: Driver + 'static> agentrun_mounts::checkpoint::GuestFilesystems
    for GuestFilesystems<'_, D>
{
    fn unmount(
        &self,
        tag: &str,
        guest_path: &agentrun_domain::GuestPath,
    ) -> std::result::Result<(), agentrun_mounts::checkpoint::GuestUnmount> {
        // The read-only flag does not take part in an unmount.
        self.core
            .guest
            .unmount_filesystems(
                self.target,
                self.key,
                &Self::one(tag, guest_path, false),
                self.deadline,
            )
            .map_err(|error| {
                agentrun_mounts::checkpoint::GuestUnmount::Busy(vec![error.to_string()])
            })
    }

    fn wait_absent(&self, _tag: &str) -> std::result::Result<(), agentrun_error::BoxError> {
        // The driver's detach returns once the VMM no longer lists the device, which it drops
        // only once the guest gave it up.
        Ok(())
    }

    fn mount(
        &self,
        tag: &str,
        guest_path: &agentrun_domain::GuestPath,
        read_only: bool,
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        self.core
            .guest
            .remount_filesystems(
                self.target,
                self.key,
                &Self::one(tag, guest_path, read_only),
                self.deadline,
            )
            .map_err(|error| {
                agentrun_error::BoxError::new(crate::EngineError::invalid(error.to_string()))
            })
    }
}

#[cfg(test)]
#[path = "capture_mounts.test.rs"]
mod tests;
