//! The guest's unmounts before a capture and its mounts again after one it runs on from.
//!
//! - Each live mount under `detach_on_pause` is unmounted strictly while the network still
//!   reaches its server, before the admission closes; the capture's release then stops the
//!   servers.
//! - Each scratch disk a capture drops (an archived pause, a move, a pause of the disks alone, a
//!   snapshot a fork restores) is unmounted strictly; the guest flushes it and parks its path
//!   on an empty read-only `tmpfs`, so a write in the gap fails.
//! - A busy mount refuses the capture as `not_capturable` (`live_fs_busy`, naming the holders the
//!   guest named), with the guest running on: what was unmounted is mounted again. A capture that
//!   fails after the unmounts, and a snapshot, has the guest mount them again too: the live
//!   mounts from their servers (acquired again where the capture released them, the admission
//!   forwarding their new ports), the scratch disks from the devices their unmount named.

use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{BlockFilesystem, MountBlockRequest, UnmountBlockRequest};
use agentrun_identity::OperationId;
use agentrun_mounts::RemountGeneration;
use agentrun_mounts::declaration::ScratchFs;
use agentrun_node_store::SandboxEntry;
use agentrun_vmm_driver::Driver;

use crate::engine::Core;
use crate::error::{NotCapturableSnafu, Result};
use crate::subsystems::GuestTarget;

/// The bound on the guest's unmounts before a capture, and on its mounts again after one.
pub(crate) const MOUNTS_BOUND: Duration = Duration::from_secs(30);

/// Has the guest unmount, before a capture of `target`, each live mount under
/// `detach_on_pause` and, where `drops_scratch`, each scratch disk. A refusal mounts again what
/// was unmounted and answers `not_capturable`; the guest runs on. The scratch disks' mounts
/// are held for [`mount_again`].
pub(crate) fn unmount<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: &OperationId,
    drops_scratch: bool,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let plan = core.mounts.capture_unmounts(sandbox, drops_scratch);
    if plan.is_empty() {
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
        mount_again_now(core, target, operation);
        return NotCapturableSnafu {
            sandbox,
            reason: format!("live_fs_busy: {error}"),
        }
        .fail();
    }
    let mut parked = Vec::with_capacity(plan.scratch.len());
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
                mount_again_now(core, target, operation);
                return NotCapturableSnafu {
                    sandbox,
                    reason: format!("live_fs_busy: scratch disk `{}`: {error}", disk.name),
                }
                .fail();
            }
        }
    }
    core.mounts.hold_remounts(sandbox, parked);
    Ok(())
}

/// Has the guest of a capture that unmounted nothing of the servers' (a refusal before the
/// release) mount its live mounts and parked scratch disks again.
fn mount_again_now<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: &OperationId,
) {
    let blocks = core.mounts.take_remounts(target.sandbox_id);
    let live = core
        .mounts
        .set_up_live(
            target.sandbox_id,
            *operation,
            target.tenancy,
            target.generation,
        )
        .map(|mounted| mounted.guest)
        .unwrap_or_default();
    if live.is_empty() && blocks.is_empty() {
        return;
    }
    let deadline = Instant::now() + MOUNTS_BOUND;
    if let Err(error) =
        core.guest
            .mount_again(target, &operation.to_string(), &live, &blocks, deadline)
    {
        tracing::warn!(sandbox = %target.sandbox_id, %error, "a guest did not mount again what a refused capture unmounted");
    }
}

/// After a capture the guest of `entry` runs on from: its live mounts set up again (their
/// servers acquired again where the capture released them), the admission reopened with their
/// forwards, and the guest's mounts again of them and of the parked scratch disks.
pub(crate) fn mount_again<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    target: Option<&GuestTarget>,
    operation: &OperationId,
    reopen: bool,
) {
    let sandbox = entry.sandbox_id;
    let generation = target.map_or(entry.record.execution_generation, |t| t.generation);
    let mounted = core
        .mounts
        .set_up_live(sandbox, *operation, entry.record.tenancy, generation)
        .unwrap_or_else(|error| {
            tracing::warn!(%sandbox, %error, "a run that goes on did not set its live mounts up again");
            crate::subsystems::MountedLive::default()
        });
    if reopen {
        let forwards = (!mounted.forwards.is_empty()).then_some(mounted.forwards.as_slice());
        if let Err(error) = crate::entry::admit::reopen_admission_with(
            core,
            operation,
            entry,
            generation.0,
            forwards,
        ) {
            tracing::warn!(%sandbox, %error, "a run that goes on was not admitted again");
        }
    }
    let blocks = core.mounts.take_remounts(sandbox);
    if mounted.guest.is_empty() && blocks.is_empty() {
        return;
    }
    let Some(target) = target else {
        tracing::warn!(%sandbox, "a run that goes on names no execution: its guest keeps its mounts parked");
        return;
    };
    let deadline = Instant::now() + MOUNTS_BOUND;
    let mounted_again = core
        .guest
        .mount_again(
            target,
            &operation.to_string(),
            &mounted.guest,
            &blocks,
            deadline,
        )
        .map_err(|error| error.to_string())
        .and_then(|()| {
            core.mounts
                .activate(sandbox)
                .map_err(|error| error.to_string())
        });
    if let Err(error) = mounted_again {
        tracing::warn!(%sandbox, %error, "a guest that runs on did not mount its mounts again");
    }
}

#[cfg(test)]
#[path = "capture_mounts.test.rs"]
mod tests;
