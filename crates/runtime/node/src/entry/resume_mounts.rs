//! What the guest of a resumed run gets before the run is announced.
//!
//! A resume, a rollback's restore and a restart's finish of either all go this way, in this
//! order: its live mounts' servers, and the network admission that forwards to them
//! ([`connect`]); the devices of the guest's live filesystems; its scratch disks; and, once the
//! egress worker serves the admission, the guest's live mounts and, where it may lack them, its
//! toolkit mounts and its exports; last, for a memory that was restored, its `after_restore`
//! hook, which finds all of that. A memory is restored after its network was admitted: its guest
//! runs on at once, with the connections it was about to make. The run is committed `running`
//! after all of it and never before, so a caller that is told of it finds its volumes there. A
//! failure announces nothing: the VM of a resume made now is ended and its
//! sandbox stays paused on its checkpoint ([`give_back`]); that of a run a restart adopted is
//! quarantined, since its guest may have written for as long as the node was down.

use std::time::Instant;

use agentrun_guest_wire::operations::HookPoints;
use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId};
use agentrun_mounts::MountError;
use agentrun_node_store::SandboxEntry;
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Patience};
use crate::entry::admit::{Forwards, await_served, close_admission, reopen_admission_with};
use crate::entry::capture_mounts::{MOUNTS_BOUND, attach_filesystems, mount_restored_scratch};
use crate::entry::network_mend::OwedMounts;
use crate::entry::toolkits::{EXPORT_PORT, ToolkitStart, row_toolkits};
use crate::error::{GuestNotReadySnafu, Result};
use crate::metrics::{PHASES, PhaseLabel};
use crate::restore::{guest_failure, hook_aborted, run_after_restore};
use crate::subsystems::{GuestTarget, MountedLive};

/// Where the guest of a resumed run comes from, which says what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resumed<'a> {
    /// Its memory was restored now: it holds the toolkit mounts of its capture, and live mounts
    /// of servers that are gone at an earlier generation. With the hooks that the guest said it
    /// holds.
    Restored(Option<HookPoints>),
    /// It booted over its checkpoint's disks: it holds no mount.
    Booted,
    /// A restart adopted it: the process that restored it may have had it mount some, or none.
    /// Its live mounts are asked for under this key, which no earlier process used.
    Adopted(&'a str),
}

/// What a run of a paused sandbox has before its guest asks for it: the servers of its live
/// mounts, and its admission.
pub(crate) struct Connected<'a> {
    row: &'a SandboxEntry,
    operation: OperationId,
    mounted: MountedLive,
    toolkits: ToolkitStart,
    /// Why its network stays closed, and what it is owed once one opens.
    closed: Option<(String, OwedMounts)>,
}

/// Gives the run of `row` at `generation` what it reaches the outside by: the servers of its
/// live mounts, acquired again after the capture released them, at the run's remount generation,
/// and then its admission, which forwards to them.
pub(crate) fn connect<'a, D: Driver + 'static>(
    core: &Core<D>,
    row: &'a SandboxEntry,
    operation: OperationId,
    generation: ExecutionGeneration,
    resumed: Resumed<'_>,
) -> Result<Connected<'a>> {
    let sandbox = row.sandbox_id;
    // What an earlier run of it was owed ended with that run.
    core.network_mends.done(&sandbox);
    let mounted = core
        .mounts
        .set_up_live(sandbox, operation, row.record.tenancy, generation)
        .map_err(|error| Core::<D>::subsystem("mount plane", "set up live mounts", error))?;
    let toolkits = match resumed {
        Resumed::Restored(_) => ToolkitStart::default(),
        Resumed::Booted | Resumed::Adopted(_) => row_toolkits(row).unwrap_or_default(),
    };
    let mut connected = Connected {
        row,
        operation,
        mounted,
        toolkits,
        closed: None,
    };
    let forwards = Forwards::To(&connected.mounted.forwards);
    let opened = reopen_admission_with(core, &operation, row, generation.0, forwards);
    match opened {
        Ok(_) => {}
        // A sandbox whose policy was revoked while it was paused comes back with its network
        // closed, and its live mounts and exports wait for the update that opens another. Its
        // toolkits cannot wait: the application that starts with them needs them.
        Err(error @ crate::EngineError::PolicyRevoked { .. })
            if connected.toolkits.guest_mounts().is_empty() =>
        {
            tracing::info!(%sandbox, %error, "a run goes on with its network closed");
            let owed = OwedMounts {
                live: !connected.mounted.guest.is_empty(),
                exports: !connected.toolkits.exports.is_empty(),
                ..OwedMounts::default()
            };
            connected.closed = Some((error.to_string(), owed));
        }
        // A guest that a restart adopted runs already, and is not given up for one refusal.
        Err(error) if !connected.asks() && matches!(resumed, Resumed::Adopted(_)) => {
            tracing::warn!(%sandbox, %error, "an adopted run was not admitted: it is tried again");
            connected.closed = Some((error.to_string(), OwedMounts::default()));
        }
        // A run that starts now does not start without its network, which its caller would take
        // for a guest that is cut off: it stays paused, and is resumed again.
        Err(error) => return Err(error),
    }
    Ok(connected)
}

/// Connects the run of `row` whose guest answers in `vm` already, and gives the guest the rest.
pub(crate) fn set_up<D: Driver + 'static>(
    core: &Core<D>,
    row: &SandboxEntry,
    operation: &OperationId,
    target: &GuestTarget,
    vm: &D::Vm,
    resumed: Resumed<'_>,
    patience: Patience<'_>,
) -> Result<()> {
    patience.check(row.sandbox_id)?;
    connect(core, row, *operation, target.generation, resumed)?
        .give(core, target, vm, resumed, patience)
}

impl Connected<'_> {
    /// Whether the guest mounts something that it reaches through its network's listeners.
    fn asks(&self) -> bool {
        !self.mounted.guest.is_empty()
            || !self.toolkits.guest_mounts().is_empty()
            || !self.toolkits.exports.is_empty()
    }

    /// Gives the guest of `target`, which runs in `vm`, what its run needs. A start that is
    /// cancelled goes on to no further step.
    pub(crate) fn give<D: Driver + 'static>(
        self,
        core: &Core<D>,
        target: &GuestTarget,
        vm: &D::Vm,
        resumed: Resumed<'_>,
        patience: Patience<'_>,
    ) -> Result<()> {
        let asks = self.asks();
        let Connected {
            row,
            operation,
            mounted,
            toolkits,
            closed,
        } = self;
        let (sandbox, operation) = (row.sandbox_id, &operation);
        let toolkit_mounts = toolkits.guest_mounts();
        let is_closed = closed.is_some();
        // Owed from now on: the run is there.
        if let Some((reason, owed)) = closed {
            core.network_mends.owe_network(sandbox, reason, owed);
        }
        // A restored VM may hold none of its live filesystems' devices: its capture detached
        // them.
        attach_filesystems(core, target, vm, operation)
            .map_err(|error| filesystem_failure(sandbox, &error))?;
        mount_restored_scratch(core, target, vm)?;
        patience.check(sandbox)?;
        if asks && !is_closed {
            let by = Instant::now() + MOUNTS_BOUND;
            await_served(core, operation, sandbox, by)?;
            patience.check(sandbox)?;
            if !mounted.guest.is_empty() {
                match resumed {
                    Resumed::Adopted(key) => {
                        core.guest
                            .mount_live_of_new_servers(target, key, &mounted.guest, by)
                    }
                    Resumed::Restored(_) | Resumed::Booted => {
                        core.guest.mount_live(target, &mounted.guest, by)
                    }
                }
                .map_err(|error| guest_failure(sandbox, error))?;
                core.mounts.activate(sandbox).map_err(|error| {
                    Core::<D>::subsystem("mount plane", "activate live mounts", error)
                })?;
            }
            if !toolkit_mounts.is_empty() {
                core.guest
                    .mount_toolkits(target, EXPORT_PORT, &toolkit_mounts, by)
                    .map_err(|error| guest_failure(sandbox, error))?;
            }
        }
        patience.check(sandbox)?;
        // The exports the sandbox had are there again before it is called running.
        let by = Instant::now() + MOUNTS_BOUND;
        let key = OperationId::new_create().to_string();
        crate::entry::exports::place(core, target, &toolkits, &key, !is_closed, by)?;
        let holds = match resumed {
            Resumed::Restored(hooks) => {
                crate::engine::holds_after_restore(hooks, row.record.after_restore)
            }
            Resumed::Booted => false,
            // The guest answers from memory where an earlier process had it run the hook.
            Resumed::Adopted(_) => {
                row.record.after_restore && !crate::entry::disk_pause::is_cold(row)
            }
        };
        if holds {
            let asked = Instant::now();
            let most = core.settings.after_restore_bound;
            let bound = crate::restore::hook_wait(most, patience.until)
                .ok_or_else(|| super::create::out_of_time(sandbox))?;
            let cut = || patience.cancel.is_set();
            let ran = run_after_restore(core, target, operation, bound, &cut);
            PHASES.observe(PhaseLabel::CreateAfterRestore, asked.elapsed());
            patience.check(sandbox)?;
            ran.map_err(|reason| hook_aborted(sandbox, reason))?;
        }
        Ok(())
    }
}

/// A live filesystem the guest does not have: with its VM still to be ended or quarantined by the
/// caller, it is the start that failed, and another may succeed.
fn filesystem_failure(sandbox: SandboxId, error: &MountError) -> crate::EngineError {
    GuestNotReadySnafu {
        sandbox,
        reason: format!("its live filesystems were not attached: {error}"),
    }
    .build()
}

/// Gives back what [`connect`] took for a run that did not start and whose VM ended: its live
/// mounts' servers and its admission. The paused sandbox keeps its count of live mounts, and the
/// next resume acquires them again.
pub(crate) fn give_back<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: &OperationId,
) {
    if let Err(error) = close_admission(core, operation, sandbox) {
        tracing::warn!(%sandbox, %error, "the admission of a run that did not start was not closed");
    }
    crate::entry::pause::release_servers(core, sandbox);
}

#[cfg(test)]
#[path = "resume_mounts.test.rs"]
mod tests;
