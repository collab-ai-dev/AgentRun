//! Resize of a running sandbox's vCPUs and memory, within its boot shape.
//!
//! A grow is refused while the node drains or host pressure is above normal, reserves its added
//! memory against the host, and commits the row at the target size with its operation `prepared`
//! and in doubt through the admitted-step path, so the charge rises before the host's bounds do;
//! then the driver moves the host and the VMM and the guest onlines what it was given. A shrink is
//! written only once it is done, at the size the guest reached. Only an applied resize replays its
//! record; any other runs again.

use std::time::{Duration, Instant};

use agentrun_domain::Size;
use agentrun_error::Disposition;
use agentrun_identity::SandboxId;
use agentrun_launch::Addition;
use agentrun_node_store::{OperationDraft, OperationPhase, SandboxEntry, WriterUse};
use agentrun_vmm_driver::{Driver, ResizeRequest as DriverResize};

use crate::engine::{
    Access, Core, Engine, ErrorRecord, FenceReason, LiveVm, OperationRequest, applied, begin,
    failed, in_doubt,
};
use crate::entry::{Command, ResizeOutcome, ResizeRequest, check_accepts, check_run, live_row};
use crate::error::{EngineError, Result};

impl<D: Driver + 'static> Engine<D> {
    /// Resizes a running sandbox.
    pub fn resize(&self, sandbox: SandboxId, request: ResizeRequest) -> Result<ResizeOutcome> {
        let core = &self.core;
        core.check_alive()?;
        core.admit_operation(agentrun_artifact_format::GuestOperation::Resize)?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let mutation = request.mutation;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            if !entry.in_flight() && entry.record.phase == OperationPhase::Applied {
                let row = live_row(core, sandbox)?;
                return Ok(ResizeOutcome {
                    reached: row.record.size,
                    sandbox: self.view(row),
                });
            }
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Resize)?;
        check_run(&entry, mutation.run)?;
        if let Some(limits) = request.limits
            && limits.flows() != entry.record.limits().flows()
        {
            return Err(EngineError::invalid(
                "a resize changes no limit of flows: they are the create's, and no vCPU's",
            ));
        }
        let current = entry.record.size;
        let target = Size::new(
            request.vcpus.unwrap_or(current.vcpus()),
            request.mem_mib.unwrap_or(current.mem_mib()),
        )
        .map_err(|error| EngineError::invalid(error.to_string()))?;
        core.settings
            .sizes
            .check("the resize's target", target.vcpus(), target.mem_mib())?;
        let boot = entry.record.boot_shape;
        // A boot that only grows gives memory back by a pause of its filesystem alone and a
        // resume that names the size: a conflict with what it runs as, whatever the size asked,
        // where a size no boot of its shape could run at is refused below as unsupported.
        if target.mem_mib() < current.mem_mib()
            && boot.mem_resize().is_some()
            && !boot.mem_movable()
        {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "a resize to a smaller memory of a boot that only grows: pause it filesystem_only \
                 and resume it at the size",
            ));
        }
        boot.check(target)
            .map_err(|error| EngineError::Unsupported {
                what: error.to_string(),
                location: snafu::location!(),
            })?;
        let grows = target.vcpus() > current.vcpus() || target.mem_mib() > current.mem_mib();
        let shrinks = target.vcpus() < current.vcpus() || target.mem_mib() < current.mem_mib();
        if grows && shrinks {
            return Err(EngineError::invalid(
                "a resize that grows one resource and shrinks the other is sent as two",
            ));
        }
        let bound = request
            .budget
            .unwrap_or(core.settings.resize_bound)
            .min(core.settings.resize_bound);
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Resize {
                from: current,
                target,
            },
            Some(mutation.digest),
        )?;
        let Some(live) = core.live.take(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let answer = if grows {
            grow(
                core,
                &entry,
                &operation,
                &live,
                target,
                request.limits,
                bound,
            )
        } else {
            shrink(
                core,
                &entry,
                &operation,
                &live,
                target,
                request.limits,
                bound,
            )
        };
        core.file(sandbox, live);
        let row = answer?;
        Ok(ResizeOutcome {
            reached: row.record.size,
            sandbox: self.view(row),
        })
    }
}

fn grow<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    operation: &OperationDraft,
    live: &LiveVm<D::Vm>,
    target: Size,
    limits: Option<agentrun_domain::SandboxLimits>,
    bound: Duration,
) -> Result<std::sync::Arc<SandboxEntry>> {
    let sandbox = entry.sandbox_id;
    let operation_id = operation.operation_id;
    if core.fence.has(FenceReason::Drain) {
        return Err(EngineError::refused(agentrun_launch::Refusal::capacity(
            "the node drains: no sandbox grows",
        )));
    }
    core.pressure
        .lock()
        .admits(Addition::Grow)
        .map_err(EngineError::refused)?;
    let added_mib = target.mem_mib().saturating_sub(entry.record.size.mem_mib());
    let reservation = if added_mib > 0 {
        let level = core.pressure.lock().level();
        Some(
            core.host_memory
                .reserve(
                    agentrun_domain::SandboxClass::LatencySensitive,
                    level,
                    added_mib,
                )
                .map_err(EngineError::refused)?,
        )
    } else {
        None
    };
    let mut charged = entry.to_draft();
    charged.record.size = target;
    charged.updated_at_ms = core.now_ms();
    let prepared = in_doubt(operation, OperationPhase::Prepared);
    let row = match core.commit_admitted(
        &operation_id,
        WriterUse::Step,
        charged,
        std::slice::from_ref(&prepared),
    ) {
        Ok(Ok(row)) => row,
        Ok(Err(refusal)) => {
            give_back(core, reservation.as_ref());
            return Err(EngineError::refused(refusal));
        }
        Err(error) => {
            give_back(core, reservation.as_ref());
            return Err(error);
        }
    };
    let deadline = Instant::now() + bound;
    let resized = core.driver.resize(
        operation_id,
        &live.vm,
        DriverResize {
            target,
            deadline,
            limits,
        },
    );
    let reached = match resized {
        Ok(resized) => resized.reached,
        Err(error) if error.disposition() == Disposition::NotApplied => {
            give_back(core, reservation.as_ref());
            let error = EngineError::Driver {
                operation: "resize",
                source: error,
                location: snafu::location!(),
            };
            let mut back = row.to_draft();
            back.record.size = entry.record.size;
            back.updated_at_ms = core.now_ms();
            let record = failed(
                operation,
                Disposition::NotApplied,
                &ErrorRecord::of(&error),
                core.now_ms(),
            )?;
            core.commit(
                &operation_id,
                WriterUse::Step,
                sandbox,
                Some(back),
                &[record],
                None,
            )?;
            return Err(error);
        }
        Err(error) => {
            // The larger charge stays; the operation stays in doubt and runs again.
            if let Some(reservation) = &reservation {
                core.host_memory.guest_ready(reservation);
            }
            return Err(EngineError::Driver {
                operation: "resize",
                source: error,
                location: snafu::location!(),
            });
        }
    };
    if let Some(reservation) = &reservation {
        core.host_memory.guest_ready(reservation);
    }
    if let Some(target_of) = core.target(entry, live.backend_id, live.generation)
        && let Err(error) = core.guest.apply_size(
            &target_of,
            reached.vcpus(),
            reached
                .mem_mib()
                .saturating_sub(entry.record.boot_shape.boot_mem_mib()),
            deadline,
        )
    {
        return Err(EngineError::ambiguous(format!(
            "the guest of {sandbox} did not online its grown size: {error}"
        )));
    }
    let mut done_row = row.to_draft();
    done_row.record.size = reached;
    done_row.updated_at_ms = core.now_ms();
    let done = applied(
        &prepared,
        Some(serde_json::json!({ "vcpus": reached.vcpus(), "mem_mib": reached.mem_mib() })),
        core.now_ms(),
    );
    core.commit(
        &operation_id,
        WriterUse::Step,
        sandbox,
        Some(done_row),
        &[done],
        None,
    )?
    .ok_or_else(|| EngineError::invalid("a resize wrote no row"))
}

fn shrink<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    operation: &OperationDraft,
    live: &LiveVm<D::Vm>,
    target: Size,
    limits: Option<agentrun_domain::SandboxLimits>,
    bound: Duration,
) -> Result<std::sync::Arc<SandboxEntry>> {
    let sandbox = entry.sandbox_id;
    let operation_id = operation.operation_id;
    let deadline = Instant::now() + bound;
    if let Some(target_of) = core.target(entry, live.backend_id, live.generation)
        && let Err(error) = core.guest.apply_size(
            &target_of,
            target.vcpus(),
            target
                .mem_mib()
                .saturating_sub(entry.record.boot_shape.boot_mem_mib()),
            deadline,
        )
    {
        tracing::warn!(%sandbox, %error, "the guest did not offline ahead of a shrink");
    }
    let resized = core
        .driver
        .resize(
            operation_id,
            &live.vm,
            DriverResize {
                target,
                deadline,
                limits,
            },
        )
        .map_err(|error| EngineError::Driver {
            operation: "resize",
            source: error,
            location: snafu::location!(),
        })?;
    let mut row = entry.to_draft();
    row.record.size = resized.reached;
    row.updated_at_ms = core.now_ms();
    let done = applied(
        operation,
        Some(serde_json::json!({
            "vcpus": resized.reached.vcpus(),
            "mem_mib": resized.reached.mem_mib(),
        })),
        core.now_ms(),
    );
    core.commit(
        &operation_id,
        WriterUse::Step,
        sandbox,
        Some(row),
        &[done],
        None,
    )?
    .ok_or_else(|| EngineError::invalid("a resize wrote no row"))
}

fn give_back<D: Driver + 'static>(
    core: &Core<D>,
    reservation: Option<&agentrun_launch::MemoryReservation>,
) {
    if let Some(reservation) = reservation {
        core.host_memory.give_back(reservation);
    }
}
