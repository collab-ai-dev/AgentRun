//! Create by boot and create by restore, on the node.
//!
//! A create is one phase: the caller states a budget and gets a ready sandbox or a typed error.
//! Nothing durable is written before the start is planned and admitted; the admitting
//! transaction reads the cancel records, takes the start's room under the ledger and writes the
//! `creating` (or `restoring`) row; the commitment point is the `running` commit. A start that
//! fails once its VM may exist kills it, and ends the row where the kill is proven, quarantining
//! it otherwise.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::{BootShape, SandboxLimits};
use agentrun_guest_wire::handshake::READINESS_CHECK_BOUND;
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, ExecutionId, OperationId, Tenancy,
};
use agentrun_launch::{
    Addition, Charge, GateEntry, Refusal, RefusalCode, RefusalSubject, SandboxDemand, StartAttempt,
    StartKind as PlanStart, check_start,
};
use agentrun_node_store::{
    ChargeClass, LifecycleRecord, NodeState, RowDraft, SandboxEntry, SandboxRecord, Section,
    ServedFrom, StartKind, StartRecord, WriterUse,
};
use agentrun_vmm_driver::validate::check_description;
use agentrun_vmm_driver::{
    CreateRequest as DriverCreate, Driver, NetworkAttachment, StartRequest, StartSteps, Vm,
};
use agentrun_vmm_ir::{HostProofs, VmDescription};
use snafu::ResultExt;

use crate::engine::{
    Access, AttemptGuard, CheckpointRecord, Core, Engine, Entered, LiveVm, Patience, RestorePlace,
    RootfsSection, StartGuard, Starts, TimingSection, decode, section, timing,
};
use crate::entry::admit::{
    TakenProcess, await_served, claim_pooled, close_admission, end_admission, lend_network,
    network_section, open_admission,
};
use crate::entry::memory_start::MemoryStart;
use crate::entry::warm::WarmSpec;
use crate::entry::{
    CreateOutcome, CreateRequest, StartOptions, StartSource, ended_draft, running_deadline,
};
use crate::error::{
    AmbiguousSnafu, EndedSnafu, EngineError, Result, StaleInstanceSnafu, StoreSnafu,
};
use crate::guest_settings::{GuestSettings, RunStart};
use crate::kp;
use crate::metrics::{
    OperationLabel, PhaseLabel, Timeline, record_bound, record_ready, record_steps,
};
use crate::restore::{RestoreFailure, RestoreInput, guest_failure, hook_aborted, restore_vm};
use crate::service_guest::BindFor;
use crate::subsystems::{GuestTarget, MountRefusal, MountedLive, ResolvedTemplate};

/// What the admitting transaction found.
enum Admit {
    Admitted(Arc<SandboxEntry>),
    Cancelled,
    Exists,
    Refused(Refusal),
}

/// A start admitted: its row, how it began, and what it binds beside its request.
struct Admitted<'a> {
    entry: Arc<SandboxEntry>,
    operation: OperationId,
    admitted_at: Instant,
    options: &'a StartOptions,
    /// The environment the start delivered, which the running commit records.
    environment: parking_lot::Mutex<Option<crate::entry::environment::EnvironmentView>>,
    /// What a boot over the run's disks starts again, which the running commit records.
    boot: parking_lot::Mutex<Option<crate::entry::disk_pause::BootRecord>>,
    /// Why the run's network stays closed: it was restored under a policy revoked meanwhile.
    closed: parking_lot::Mutex<Option<String>>,
    /// What the restored checkpoint says its guest was started with.
    carried: Option<crate::entry::disk_pause::BootRecord>,
    /// The SDK daemon the start brought up: the running commit records its run, and it is
    /// watched on its session from then on.
    envd: parking_lot::Mutex<Option<crate::envd::Brought>>,
}

/// How a start that may have a VM failed.
enum StartFailed<V> {
    /// No VM of the start runs.
    NotStarted(EngineError),
    /// A VM may run.
    InDoubt {
        vm: Option<LiveVm<V>>,
        error: EngineError,
    },
}

impl<D: Driver + 'static> Engine<D> {
    /// Creates a sandbox by a boot of a template or a restore of a checkpoint, and answers it
    /// ready.
    pub fn create(&self, request: CreateRequest) -> Result<CreateOutcome> {
        self.create_with(&request, None, &StartOptions::default())
    }

    /// Creates a sandbox that binds `options` beside its request: live mounts set up through
    /// the mount plane and mounted by the guest, and native egress admitted under the request's
    /// network.
    pub fn create_with_options(
        &self,
        request: CreateRequest,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.create_with(&request, None, &options)
    }

    /// A create that binds `options` beside its request. Where the node accepted it for its
    /// placement operation, it starts in the room held for it.
    pub fn create_placed(
        &self,
        request: CreateRequest,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.create_with(&request, None, &options)
    }

    /// A create, or a build of warm stock where `warm` names its key.
    pub(crate) fn create_with(
        &self,
        request: &CreateRequest,
        warm: Option<&WarmSpec>,
        options: &StartOptions,
    ) -> Result<CreateOutcome> {
        crate::entry::capture_mounts::check_hold_budget(
            &self.core,
            request.sandbox_id,
            &options.mounts,
        )?;
        self.create_in(request, warm, options, None)
    }

    /// A create whose caller entered the registry of attempts for it already.
    pub(crate) fn create_entered(
        &self,
        request: &CreateRequest,
        options: &StartOptions,
        attempt: &AttemptGuard,
    ) -> Result<CreateOutcome> {
        self.create_in(request, None, options, Some(attempt))
    }

    fn create_in(
        &self,
        request: &CreateRequest,
        warm: Option<&WarmSpec>,
        options: &StartOptions,
        held: Option<&AttemptGuard>,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let span = tracing::debug_span!(
            target: "perf",
            "create",
            sandbox = %request.sandbox_id,
            attempts = tracing::field::Empty
        );
        let _span = span.enter();
        let (operation, from) = match &request.source {
            StartSource::Template { reference } => {
                (OperationLabel::TemplateCreate, reference.clone())
            }
            StartSource::Checkpoint { artifact_id } => {
                let operation = match (options.fork_child, &options.archived) {
                    (true, _) => OperationLabel::ForkChild,
                    (false, Some(_)) => OperationLabel::ArchivedResume,
                    (false, None) => OperationLabel::CheckpointCreate,
                };
                (operation, artifact_id.to_string())
            }
            StartSource::Startup { template } => (OperationLabel::StartupCreate, template.clone()),
        };
        let operation = warm.map_or(operation, |_| OperationLabel::WarmBuild);
        let mut timeline = timing::timeline(operation);
        let created = self.create_timed(request, warm, options, held, &mut timeline);
        let begun = PhaseLabel::CreatingCommit;
        if warm.is_some() {
            // A build of stock keeps nobody waiting: how long it takes is no news.
            timing::recorded(timeline, begun, &created);
        } else {
            let sandbox = Some(request.sandbox_id);
            timing::ended(core, timeline, sandbox, &from, begun, &created);
        }
        created
    }

    fn create_timed(
        &self,
        request: &CreateRequest,
        warm: Option<&WarmSpec>,
        options: &StartOptions,
        held: Option<&AttemptGuard>,
        timeline: &mut Timeline<'_>,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        let received = Instant::now();
        if let Some(target) = request.target_instance
            && target != core.identity.instance()
        {
            return StaleInstanceSnafu.fail();
        }
        if request.budget.is_zero() || request.budget > core.settings.max_create_budget {
            return Err(EngineError::invalid(
                "the budget is above 0 and at most the node's longest create budget",
            ));
        }
        // A boot starts its application once, with this create's environment: what a restart is
        // asked for. A template that declares none has nothing to start again.
        if options.restart_application
            && let StartSource::Template { reference } = &request.source
            && options.start.is_none()
            && self.template_start(reference).is_none()
        {
            return Err(EngineError::invalid(
                "restart_application: the template declares no application",
            ));
        }
        let admitted = self.admit_create(request, warm, options)?;
        let options = admitted.as_ref().unwrap_or(options);
        if let Some(not_after) = request.not_after_ms
            && core.now_ms() > not_after
        {
            return Err(EngineError::refused(Refusal::new(
                RefusalCode::RequestDeadlineExceeded,
                "the attempt's not_after passed at its receipt",
            )));
        }
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        let sandbox = request.sandbox_id;
        let deadline = received + request.budget;
        let entered;
        let attempt = match held {
            Some(attempt) => attempt,
            None => match core.attempts.enter(sandbox, Starts::First, deadline) {
                Entered::Mine(attempt) => {
                    entered = attempt;
                    &entered
                }
                Entered::Joined(join) => {
                    join.wait(deadline);
                    return match self.dedup(request, options)? {
                        Some(outcome) => Ok(outcome),
                        None => Err(EngineError::recovering(format!(
                            "the attempt of {sandbox} still runs"
                        ))),
                    };
                }
            },
        };
        let _lock = core.lock(sandbox, Access::Mutate)?;
        // While a create runs, hydration passes gather the sandboxes that start.
        let _running = core.hydration.create_running();
        // The refills make way for a create, and not for a build of stock.
        let _hot = warm.is_none().then(|| crate::entry::HotWork::begin(core));
        if let Some(outcome) = self.dedup(request, options)? {
            return Ok(outcome);
        }
        let _activity = core.store.activity().begin();
        let started = Started {
            attempt,
            received,
            warm,
            options,
        };
        let created = match &request.source {
            StartSource::Template { reference } => {
                self.create_boot(request, reference, &started, timeline)
            }
            StartSource::Checkpoint { artifact_id } => {
                self.create_restore(request, *artifact_id, &started, timeline)
            }
            StartSource::Startup { template } => {
                self.startup_artifact(template).and_then(|artifact_id| {
                    self.create_restore(request, artifact_id, &started, timeline)
                })
            }
        };
        if created.is_ok() {
            // A start of a template, or of a checkpoint, keeps its hot data from going idle.
            core.hydration.started(match &request.source {
                StartSource::Template { reference } => reference.clone(),
                StartSource::Checkpoint { artifact_id } => artifact_id.to_string(),
                StartSource::Startup { template } => template.clone(),
            });
        }
        let error = match created {
            Ok(outcome) => return Ok(outcome),
            Err(error) => error,
        };
        let left = core.row_any(&sandbox);
        let runs_none = |row: &Option<_>| {
            row.as_ref()
                .is_none_or(|entry: &Arc<SandboxEntry>| entry.state == NodeState::Ended)
        };
        if !options.is_empty() {
            // A start that left no run gives back what it bound; a quarantined one keeps its
            // mounts until its kill.
            if left.as_ref().map_or(true, runs_none) {
                let operation = request
                    .placement_operation_id
                    .unwrap_or_else(OperationId::new_create);
                self.release_bound(sandbox, &operation);
            }
        }
        // The row was written before anything of the start: where it is gone or ended, nothing
        // of it runs, whatever step failed. A row that cannot be read leaves the outcome open.
        Err(if left.as_ref().is_ok_and(runs_none) {
            error.with_nothing_left()
        } else {
            error
        })
    }

    /// Gives back the live mounts and the admission a start that left no run bound.
    fn release_bound(&self, sandbox: agentrun_identity::SandboxId, operation: &OperationId) {
        let core = &self.core;
        if let Err(error) = end_admission(core, operation, sandbox) {
            tracing::warn!(%sandbox, %error, "a failed start's admission was not closed");
        }
        if let Err(error) = core.mounts.release(sandbox) {
            tracing::warn!(%sandbox, %error, "a failed start's mounts were not released");
        }
    }

    /// Step 6, for mounts: what `start` may carry, each provider registered and with room.
    fn admit_mounts(
        &self,
        sandbox: agentrun_identity::SandboxId,
        start: agentrun_mounts::StartKind,
        lifecycle: &crate::LifecyclePolicy,
        options: &StartOptions,
    ) -> Result<()> {
        let unattended = lifecycle.unattended(options.replica_period_secs);
        (self.core.mounts)
            .admit_live(sandbox, start, &options.mounts, unattended)
            .map_err(|refusal| mount_refusal(sandbox, refusal))
    }

    /// Step 6, for toolkits: the mounts checked again (no warm stock build names one, and the
    /// guest needs an open native network), then each image held before the admission.
    pub(crate) fn admit_toolkits(
        &self,
        options: &StartOptions,
        stock: bool,
        slots: &agentrun_domain::MountSlots,
        budget: Duration,
    ) -> Result<()> {
        let toolkits = &options.toolkits;
        if toolkits.is_empty() {
            return Ok(());
        }
        if stock {
            return Err(EngineError::invalid(
                "warm stock is built with no toolkit mount and no export path",
            ));
        }
        if options.network.is_none() || self.core.network.gateway().is_none() {
            return Err(EngineError::Unsupported {
                what:
                    "a toolkit mount or an export path where the guest has no open native network"
                        .to_owned(),
                location: snafu::location!(),
            });
        }
        let live: Vec<String> = options
            .mounts
            .mounts
            .iter()
            .map(|declaration| declaration.guest_path().as_str().to_owned())
            .collect();
        toolkits.check(
            live.iter().map(String::as_str).chain(
                slots
                    .as_slice()
                    .iter()
                    .filter_map(|slot| slot.guest_path().map(|path| path.as_str())),
            ),
        )?;
        self.hold_start_toolkits(toolkits, budget)
    }

    /// Step 11, for live mounts: their rows, their servers, armed for the run.
    fn set_up_mounts(&self, admitted: &Admitted<'_>) -> Result<MountedLive> {
        if admitted.options.mounts.is_empty() {
            return Ok(MountedLive::default());
        }
        let entry = &admitted.entry;
        self.core
            .mounts
            .set_up_live(
                entry.sandbox_id,
                admitted.operation,
                entry.record.tenancy,
                entry.record.execution_generation,
            )
            .map_err(|error| Core::<D>::subsystem("mount plane", "set up live mounts", error))
    }

    /// Step 11, for the network: the run at `generation` admitted under its binding, with the
    /// forwards of `mounted`. Stock that does not run under its network is bound to its policy
    /// with no admission, so no gate opens and a take under that policy finds its chains
    /// written; a slot the kernel leaves denied is no stock.
    fn admit_network(
        &self,
        admitted: &Admitted<'_>,
        generation: u64,
        mounted: &MountedLive,
        warm: Option<&WarmSpec>,
    ) -> Result<()> {
        let core = &self.core;
        let options = admitted.options;
        let sandbox = admitted.entry.sandbox_id;
        let Some(binding) = &options.network else {
            return Ok(());
        };
        if warm.is_some_and(|warm| !warm.network_open) {
            let bound = core.bind_withheld(sandbox, generation, binding);
            return bound.map_err(|error| EngineError::Recorded {
                operation: admitted.operation,
                code: agentrun_error::InternalCode::NetworkUnavailable,
                message: format!("the stock {sandbox} was not bound to its policy: {error}"),
                retryable: true,
                location: snafu::location!(),
            });
        }
        let opened = open_admission(
            core,
            &admitted.operation,
            sandbox,
            generation,
            binding,
            &mounted.forwards,
            options.toolkits.table().as_deref(),
        );
        match opened {
            // A restore brings a sandbox back that exists already: under a policy that was
            // revoked meanwhile it comes back with its network closed.
            Err(error @ EngineError::PolicyRevoked { .. })
                if options.archived.is_some() && options.toolkits.guest_mounts().is_empty() =>
            {
                tracing::info!(%sandbox, %error, "a restored run goes on with its network closed");
                *admitted.closed.lock() = Some(error.to_string());
                Ok(())
            }
            opened => opened.map(drop),
        }
    }

    /// The network of a guest that booted: nothing it runs asked for one before its agent
    /// answered.
    #[allow(clippy::result_large_err)]
    fn admit_booted(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        mounted: &MountedLive,
        warm: Option<&WarmSpec>,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        let networked = admitted.options.network.is_some();
        let admit = networked.then(|| timeline.begin(PhaseLabel::NetworkAdmit));
        let given = self.admit_network(admitted, live.generation.0, mounted, warm);
        if let Some(admit) = admit {
            timeline.end_nested(admit);
        }
        match given {
            Ok(()) => Ok(live),
            Err(error) => Err(self.end_failed(admitted, live, error)),
        }
    }

    /// Closes the admission of a start that failed, before its row says so: whoever watches the
    /// rows gives the slot back at that commit. A cut the kernel refuses leaves the record
    /// `closing`, which is no reason to keep the row.
    fn close_network(&self, admitted: &Admitted<'_>, runs_none: bool) {
        if admitted.options.network.is_none() {
            return;
        }
        let (core, operation) = (&self.core, &admitted.operation);
        let sandbox = admitted.entry.sandbox_id;
        let closed = match runs_none {
            true => end_admission(core, operation, sandbox),
            false => close_admission(core, operation, sandbox),
        };
        if let Err(error) = closed {
            tracing::warn!(%sandbox, %error, "a failed start's admission was not closed");
        }
    }

    /// Step 17 beyond the readiness of a guest whose network is admitted: its live mounts, and
    /// last what the start runs: the environment, the hooks and the application, of the
    /// template's start or of the boot record that came with a checkpoint's disks.
    #[allow(clippy::result_large_err)]
    fn bind_start(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        mounted: &MountedLive,
        warm: Option<&WarmSpec>,
        attempt: &AttemptGuard,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        let core = &self.core;
        let deadline = attempt.deadline();
        let sandbox = admitted.entry.sandbox_id;
        let options = admitted.options;
        // The live mounts straddle the scratch disks: they are timed in two pieces around them
        // and recorded once, so the scratch disks are not counted twice.
        let mounts_at = Instant::now();
        // At the readiness barrier, each live filesystem by its tag.
        if !mounted.guest_filesystems.is_empty() {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            if let Err(error) = core.guest.mount_filesystems(
                &target,
                live.generation.0,
                &mounted.guest_filesystems,
                deadline,
            ) {
                let error = guest_failure(sandbox, error);
                return Err(self.end_failed(admitted, live, error));
            }
        }
        let mounts_took = mounts_at.elapsed();
        // After readiness, each scratch disk first, from the drive its boot attached.
        if !mounted.blocks.is_empty() {
            let scratch = timeline.begin(PhaseLabel::CreateScratchMount);
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            for block in &mounted.blocks {
                if let Err(error) = core.guest.mount_block(&target, block, deadline) {
                    let error = guest_failure(sandbox, error);
                    return Err(self.end_failed(admitted, live, error));
                }
            }
            timeline.end_nested(scratch);
        }
        let mounts_at = Instant::now();
        // A boot of a template with mount slots places a placeholder at each slot's path,
        // before the live mounts that bind some of them.
        let started = &admitted.entry.record.start;
        let placeholders: Vec<String> = match started.template_version.as_deref() {
            Some(reference) if started.kind == agentrun_node_store::StartKind::Boot => {
                let configured = self.template_slots(reference);
                configured
                    .placeholders()
                    .chain(admitted.options.slots.placeholders())
                    .map(ToString::to_string)
                    .collect()
            }
            _ => Vec::new(),
        };
        if !placeholders.is_empty() {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            if let Err(error) = core
                .guest
                .place_placeholders(&target, &placeholders, deadline)
            {
                let error = guest_failure(sandbox, error);
                return Err(self.end_failed(admitted, live, error));
            }
        }
        let toolkit_mounts = options.toolkits.guest_mounts();
        let revoked = admitted.closed.lock().take();
        let closed = revoked.is_some();
        if let Some(reason) = revoked {
            let owed = crate::entry::network_mend::OwedMounts {
                live: !mounted.guest.is_empty(),
                exports: !options.toolkits.exports.is_empty(),
                ..Default::default()
            };
            core.network_mends.owe_network(sandbox, reason, owed);
            core.revocations.owe(sandbox);
        }
        // What the guest mounts through its network's listeners waits for them.
        if !closed
            && (!mounted.guest.is_empty()
                || !toolkit_mounts.is_empty()
                || !options.toolkits.exports.is_empty())
            && let Err(error) = await_served(core, &admitted.operation, sandbox, deadline)
        {
            return Err(self.end_failed(admitted, live, error));
        }
        if !closed && !mounted.guest.is_empty() {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            if let Err(error) = core.guest.mount_live(&target, &mounted.guest, deadline) {
                let error = guest_failure(sandbox, error);
                return Err(self.end_failed(admitted, live, error));
            }
            if let Err(error) = core.mounts.activate(sandbox) {
                let error = Core::<D>::subsystem("mount plane", "activate live mounts", error);
                return Err(self.end_failed(admitted, live, error));
            }
        }
        // After the live mounts: the toolkit mounts, then the export path with the exports that
        // came with a checkpoint.
        if !options.toolkits.is_empty() {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            if !toolkit_mounts.is_empty()
                && let Err(error) = core.guest.mount_toolkits(
                    &target,
                    crate::entry::toolkits::EXPORT_PORT,
                    &toolkit_mounts,
                    deadline,
                )
            {
                let error = guest_failure(sandbox, error);
                return Err(self.end_failed(admitted, live, error));
            }
            let key = admitted.operation.to_string();
            let placed = crate::entry::exports::place(
                core,
                &target,
                &options.toolkits,
                &key,
                !closed,
                deadline,
            );
            if let Err(error) = placed {
                return Err(self.end_failed(admitted, live, error));
            }
        }
        if !mounted.guest_filesystems.is_empty()
            || !placeholders.is_empty()
            || !mounted.guest.is_empty()
            || !options.toolkits.is_empty()
        {
            timeline.record_nested(
                PhaseLabel::CreateLiveMounts,
                mounts_took.saturating_add(mounts_at.elapsed()),
            );
        }
        // The boot record of a guest that booted over a checkpoint's disks. That guest holds
        // nothing of its run yet, as one that booted its template.
        let brought = admitted.boot.lock().clone();
        // A restored memory's `after_restore` hook, which finds the network and the mounts. Stock
        // owes it to its take.
        let restored = admitted.entry.record.start.kind == agentrun_node_store::StartKind::Restore
            && brought.is_none();
        let holds =
            crate::engine::holds_after_restore(live.hooks, admitted.entry.record.after_restore);
        if restored && warm.is_none() && holds {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            let most = core.settings.after_restore_bound;
            let Some(bound) = crate::restore::hook_wait(most, deadline) else {
                let error = out_of_time(sandbox);
                return Err(self.end_failed(admitted, live, error));
            };
            let hook = timeline.begin(PhaseLabel::CreateAfterRestore);
            let cut = || attempt.cancel_flag().is_set();
            let operation = &admitted.operation;
            let ran = crate::restore::run_after_restore(core, &target, operation, bound, &cut);
            timeline.end_nested(hook);
            if let Err(reason) = ran {
                let error = attempt.patience().check(sandbox).err();
                let error = error.unwrap_or_else(|| hook_aborted(sandbox, reason));
                return Err(self.end_failed(admitted, live, error));
            }
        }
        // A restore that replaces its application does so under the start's environment, which
        // the replacement delivers. A boot over disks launches it once, under that environment.
        let replaces = options.restart_application && restored;
        // A boot of a template whose start runs a command launches it once the environment is
        // delivered; the start's own environment is every sandbox's defaults beneath the
        // create's, stock's included.
        let boots = admitted.entry.record.start.kind == agentrun_node_store::StartKind::Boot;
        let carried = admitted.carried.as_ref();
        let start = options.start.clone().or_else(|| {
            let template = admitted.entry.record.start.template_version.as_deref();
            template
                .filter(|_| brought.is_none() && carried.is_none())
                .and_then(|reference| self.template_start(reference))
        });
        let mut environment = match &brought {
            Some(brought) => brought.environment.clone().unwrap_or_default(),
            None => start
                .as_ref()
                .filter(|_| boots)
                .map(crate::entry::register::start_environment)
                .unwrap_or_default(),
        };
        // Stock carries no tenant's environment or guard: its take delivers them. It runs under
        // its start's own map, which its application is launched with; the version stays the
        // guest's, so the row of stock records none and a take's delivery leaves none stale.
        if warm.is_some() {
            if !environment.is_empty() {
                let delivering = timeline.begin(PhaseLabel::CreateEnvironment);
                let Some(target) = target_of(core, &admitted.entry, &live) else {
                    return Err(self.end_failed(
                        admitted,
                        live,
                        EngineError::invalid("a started row names no execution"),
                    ));
                };
                if let Err(error) = crate::entry::environment::deliver_start(
                    core,
                    &target,
                    admitted.operation,
                    crate::subsystems::EnvironmentMode::Replace,
                    &environment,
                    deadline,
                ) {
                    return Err(self.end_failed(admitted, live, error));
                }
                timeline.end_nested(delivering);
            }
        } else {
            environment.extend(options.environment.clone());
        }
        if warm.is_none() && (!environment.is_empty() || options.early_kill.is_some() || replaces) {
            let delivering = timeline.begin(PhaseLabel::CreateEnvironment);
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            // The sandbox environment, the run's first revision, before the application. A
            // restored guest holds the map of its checkpoint, a startup checkpoint's that of the
            // template's start: it stays beneath the create's, as a boot delivers the two.
            let mode = match admitted.entry.record.start.kind {
                agentrun_node_store::StartKind::Restore if brought.is_none() => {
                    crate::subsystems::EnvironmentMode::Merge
                }
                _ => crate::subsystems::EnvironmentMode::Replace,
            };
            match crate::entry::environment::deliver_start(
                core,
                &target,
                admitted.operation,
                mode,
                &environment,
                deadline,
            ) {
                Ok(Some(delivered)) => {
                    environment = delivered.entries;
                    *admitted.environment.lock() = Some(delivered.view);
                }
                Ok(None) => {}
                Err(error) => return Err(self.end_failed(admitted, live, error)),
            }
            // A create that turns the memory guard's early kills off tells the ready guest.
            if let Some(early_kill) = options.early_kill {
                let bound = deadline.saturating_duration_since(Instant::now());
                if let Err(error) = core.guest.set_memory_guard(&target, early_kill, bound) {
                    let error = guest_failure(sandbox, error);
                    return Err(self.end_failed(admitted, live, error));
                }
            }
            timeline.end_nested(delivering);
            if replaces {
                let delivered = admitted.environment.lock().clone();
                let replaced = crate::entry::environment::replace_at_start(
                    core.guest.as_ref(),
                    &target,
                    admitted.operation,
                    delivered.as_ref(),
                    deadline,
                );
                if let Err(reason) = replaced {
                    let error = EngineError::StartFailed {
                        sandbox,
                        reason,
                        output: None,
                        location: snafu::location!(),
                    };
                    return Err(self.end_failed(admitted, live, error));
                }
            }
        }
        let known_start = brought
            .as_ref()
            .or(carried.filter(|_| options.start.is_none()));
        let (application, hooks) = match known_start {
            Some(known) => (known.application.clone(), known.hooks.clone()),
            None => {
                let declared = start
                    .as_ref()
                    .map(|start| {
                        let application = crate::entry::register::application_of(start)?;
                        Ok((application, crate::entry::register::hooks_of(start)?))
                    })
                    .transpose();
                match declared {
                    Ok(declared) => declared.unwrap_or_default(),
                    Err(error) => return Err(self.end_failed(admitted, live, error)),
                }
            }
        };
        // The boot record: the guest's whole map where the start knows it (a boot's, stock's
        // included, or what a restore answered once it took the create's), and the application and
        // the hooks that a boot over the disks starts again, a restored guest's too: a pause of its
        // disks alone drops the memory that holds them. Restored stock's map is its checkpoint's,
        // which no start knows. A boot over a checkpoint's disks brought its own.
        let known = boots || (warm.is_none() && !environment.is_empty());
        let mut boot = admitted.boot.lock();
        match boot.as_mut() {
            Some(brought) if !environment.is_empty() => {
                brought.environment = Some(environment.clone());
            }
            Some(_) => {}
            None => {
                *boot = Some(crate::entry::disk_pause::BootRecord {
                    environment: known.then(|| environment.clone()),
                    application: application.clone(),
                    hooks: hooks.clone(),
                });
            }
        }
        drop(boot);
        // A restored memory holds both already.
        let (application, hooks) = if boots || brought.is_some() {
            (application, hooks)
        } else {
            (None, None)
        };
        // A boot hands the hooks over before its start.
        if let Some(hooks) = hooks {
            let Some(target) = target_of(core, &admitted.entry, &live) else {
                return Err(self.end_failed(
                    admitted,
                    live,
                    EngineError::invalid("a started row names no execution"),
                ));
            };
            if let Err(error) = set_hooks(core, &target, admitted.operation, &hooks, deadline) {
                return Err(self.end_failed(admitted, live, error));
            }
        }
        // The last of a start: its application and, beside it, the template's SDK daemon.
        let run = crate::envd::EnvdRun::of(&admitted.entry.record);
        if application.is_none() && run.is_none() {
            return Ok(live);
        }
        let Some(target) = target_of(core, &admitted.entry, &live) else {
            return Err(self.end_failed(
                admitted,
                live,
                EngineError::invalid("a started row names no execution"),
            ));
        };
        let beside = application.is_some() && run.is_some();
        let waiting = attempt
            .cancel_flag()
            .or_exit(core.driver.when_ended(&live.vm));
        let patience = Patience {
            until: attempt.deadline(),
            cancel: &waiting,
        };
        let launch = || match &application {
            None => Ok(live),
            Some(application) => {
                match start_application(core, &target, admitted.operation, application, patience) {
                    Ok(()) => Ok(live),
                    Err(error) => Err(self.end_failed(admitted, live, error)),
                }
            }
        };
        // The daemon takes the map the start delivered, else (a restore that delivered none: a
        // fork child, a handoff, stock from a checkpoint) the one the restored guest holds.
        let start = &admitted.entry.record.start;
        let restored = start.kind == agentrun_node_store::StartKind::Restore;
        let defaults = if environment.is_empty() && restored {
            // Its daemon holds that map already where the checkpoint says so, and this start told
            // the guest nothing. A guest that booted over disks has none.
            let untouched = brought.is_none()
                && (warm.is_some() || (options.early_kill.is_none() && !replaces));
            let checkpoint = start.checkpoint.filter(|_| untouched && run.is_some());
            crate::envd::Defaults::Held {
                complete: checkpoint
                    .and_then(|artifact| load_checkpoint(core, &artifact).ok())
                    .and_then(|checkpoint| checkpoint.envd?.complete()),
            }
        } else {
            crate::envd::Defaults::Given(&environment)
        };
        let ask = crate::envd::BringUp {
            template: start.template_version.as_deref().unwrap_or_default(),
            defaults,
            start: match (warm, &admitted.options.archived) {
                (Some(_), _) => crate::metrics::EnvdStart::Warm,
                (None, Some(_)) => crate::metrics::EnvdStart::Resume,
                (None, None) => crate::metrics::EnvdStart::Create,
            },
            fresh: true,
            deadline,
        };
        let daemon = || {
            let before = run?;
            let cut = || waiting.is_cancelled();
            let (run, up) = crate::envd::bring_up_unless(&core.guest, &target, &before, &ask, &cut);
            Some((before, run, up))
        };
        let (live, brought) = if beside {
            crate::envd::beside(daemon, launch)?
        } else {
            (launch()?, daemon())
        };
        // A create (a fork child's included) whose daemon does not come up fails; a restore of an
        // existing sandbox (an archived resume, a handoff's target) keeps it with the route
        // closed, and the watch replaces the daemon once the row runs.
        *admitted.envd.lock() = match brought {
            None => None,
            Some((_, run, Ok(up))) => Some(crate::envd::Brought {
                run,
                session: Some(up.session),
            }),
            Some((_, _, Err(error))) if admitted.options.archived.is_none() => {
                let error = patience.check_guest(sandbox).err().unwrap_or(error);
                return Err(self.end_failed(admitted, live, error));
            }
            Some((before, tried, Err(error))) => {
                tracing::warn!(%sandbox, %error, "a restored sandbox's SDK daemon did not come up: its route stays closed");
                Some(crate::envd::Brought {
                    run: before.kept_after(&tried),
                    session: None,
                })
            }
        };
        Ok(live)
    }

    /// Records in `record` the SDK daemon's run a start asks for: the one that the sandbox ran
    /// where it was saved, else by its own start where it carries one, else by the start of the
    /// node-configured template it names. Refuses the start, before any work of its guest, where
    /// the daemon of `tools`, the drive that this guest boots or was booted from, cannot serve it.
    fn envd_of(
        &self,
        sandbox: agentrun_identity::SandboxId,
        options: &StartOptions,
        template: Option<&str>,
        tools: &agentrun_vmm_ir::ToolsDrive,
        record: &mut SandboxRecord,
    ) -> Result<()> {
        let run = if let Some(saved) = &options.envd {
            Some(crate::envd::EnvdRun::fresh(sandbox, saved.clone())?)
        } else {
            let start = options
                .start
                .clone()
                .or_else(|| template.and_then(|reference| self.template_start(reference)));
            crate::envd::EnvdRun::for_start(sandbox, start.as_ref())?
        };
        if let Some(run) = run {
            crate::envd::admit(tools, self.core.settings.has_data_plane)?;
            run.write(record)?;
        }
        Ok(())
    }

    /// A row for this ID answers from the row: a `running` or `warm` row of the same create is
    /// a replay; a row in any other state is a conflict. A fork's child that ran is a replay
    /// whatever it does by then, an archive or a move that took it from here included; one whose
    /// row ended here is over, since no delivery of a create starts an ended row again.
    pub(crate) fn dedup(
        &self,
        request: &CreateRequest,
        options: &StartOptions,
    ) -> Result<Option<CreateOutcome>> {
        let Some(entry) = self.core.row_any(&request.sandbox_id)? else {
            return Ok(None);
        };
        // An archived resume clears the terminal row an archive's commit left.
        if options.archived.is_some() && entry.state == NodeState::Ended {
            return Ok(None);
        }
        let same = entry.record.create_digest == Some(request.digest)
            || (request.placement_operation_id.is_some()
                && entry.placement_operation_id == request.placement_operation_id);
        // A finished restore answers its delivery again whatever its run does by then.
        let finished = entry.state.shows_finished_restore();
        let restored = options
            .archived
            .is_some_and(|lease| lease.tenancy == entry.record.tenancy && finished);
        let ended = options.fork_child && entry.state == NodeState::Ended;
        if ended && same && entry.record.ended_here == Some(true) {
            return Err(EndedSnafu {
                sandbox: entry.sandbox_id,
            }
            .build());
        }
        if (restored
            || ended
            || options.fork_child && finished
            || matches!(entry.state, NodeState::Running | NodeState::Warm)
            || crate::entry::warm::is_frozen_stock(&entry))
            && same
        {
            let served_from = entry.record.served_from.unwrap_or(ServedFrom::Template);
            return Ok(Some(CreateOutcome {
                sandbox: self.view(entry),
                served_from,
                replayed: true,
            }));
        }
        if !same {
            return Err(EngineError::IdempotencyConflict {
                operation: request
                    .placement_operation_id
                    .unwrap_or_else(OperationId::new_create),
                location: snafu::location!(),
            });
        }
        Err(EngineError::conflict(
            entry.sandbox_id,
            entry.state,
            "create",
        ))
    }

    fn create_boot(
        &self,
        request: &CreateRequest,
        reference: &str,
        started: &Started<'_>,
        timeline: &mut Timeline<'_>,
    ) -> Result<CreateOutcome> {
        let Started {
            attempt,
            received,
            warm,
            options,
        } = *started;
        let core = &self.core;
        let sandbox = request.sandbox_id;
        let operation = request
            .placement_operation_id
            .unwrap_or_else(OperationId::new_create);
        // Whether the template's files are here too, for a boot that stands on devices all the same.
        let mut whole = false;
        let (template, served) = match core.assembly.resolve_template(reference) {
            Ok(template) => {
                whole = true;
                let served = (warm.is_none())
                    .then(|| core.served_held_template(reference, options))
                    .flatten();
                (template, served)
            }
            Err(error) => {
                // Held at its head, it boots over the devices that serve it.
                let served = (warm.is_none() && self.boots_template(reference, options))
                    .then(|| core.served_template(reference))
                    .flatten()
                    .ok_or_else(|| {
                        EngineError::refused(
                            Refusal::new(
                                RefusalCode::NodeInfeasible,
                                format!("the template is not held here: {error}"),
                            )
                            .with_subject(RefusalSubject::Template(reference.to_owned())),
                        )
                    })?;
                (served.template, Some(served.closure))
            }
        };
        // What the devices read stays claimed until the run's own record of it does that: a copy
        // that a condemnation took is refused here.
        let _reading = match &served {
            Some(closure) => Some(
                core.reads
                    .admit(crate::engine::ObjectRead::of_closure(closure))?,
            ),
            None => None,
        };
        // A sentry guest on the node's own kernel boots only where the node's tools pairing serves
        // the sentry now (a restore keeps its snapshot's guest and is not checked).
        if template.spec.sentry
            && let Some(kit) = &core.settings.guest
            && let Err(why) = kit
                .for_start(template.spec.tools.envd.is_some())
                .as_deref()
                .unwrap_or(kit)
                .serves_sentry_on(template.kernel.as_ref())
        {
            return Err(EngineError::refused(
                Refusal::new(RefusalCode::NodeInfeasible, why)
                    .with_subject(RefusalSubject::Template(reference.to_owned())),
            ));
        }
        let size = request.size.unwrap_or(template.spec.size);
        if let Some(runtime) =
            (core.settings.guest_base.as_ref()).and_then(|base| base.root_runtime.as_ref())
        {
            runtime
                .admits_shape(size.vcpus(), size.mem_mib())
                .map_err(EngineError::invalid)?;
        }
        check_flows(core, request)?;
        // The class's ceilings fill the rates the create left out, and refuse one above them;
        // the row records the result, so a pause and a resume keep it.
        let limited;
        let request = match class_limits(core, request, size.vcpus())? {
            Some(limits) => {
                limited = CreateRequest {
                    limits,
                    ..request.clone()
                };
                &limited
            }
            None => request,
        };
        let boot = BootShape::at_create(size, request.vcpus_resize, request.mem_resize)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let sizes = core.settings.sizes;
        sizes.check("the guest", size.vcpus(), size.mem_mib())?;
        sizes.check(
            "the most the guest grows to",
            boot.vcpus_max(),
            boot.mem_max_mib().unwrap_or(size.mem_mib()),
        )?;
        // The disk of a firmware guest is its image's, whatever the placement charged for it: at
        // another size the end of its partition table would not lie at the disk's end.
        let disk_mib = match core.guest_profile().bootstrap.is_service() {
            true => template.disk_mib,
            false => SandboxDemand::root_disk_mib(template.disk_mib, request.disk_mib)
                .map_err(|error| EngineError::invalid(error.to_string()))?,
        };
        let mut spec = template.spec.clone();
        spec.boot = boot;
        spec.size = size;
        spec.cpu_template = core.cpu_templates.pinned;
        spec.limits = request.limits;
        spec.priority = request.class;
        // A start that binds a network on a node with a native one boots with its NIC; warm
        // stock built under its network with egress withheld takes it too.
        spec.nics = crate::entry::admit::guest_nics(
            core.network.as_ref(),
            options.network.as_ref(),
            crate::service_guest::is_service(&spec),
        );
        let preflight = VmDescription::new(spec.clone())
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        check_description(&preflight, core.driver.capabilities(), &HostProofs::ALL).map_err(
            |error| EngineError::Unsupported {
                what: error.to_string(),
                location: snafu::location!(),
            },
        )?;
        let settings = GuestSettings::of_start(
            RunStart::Boot,
            preflight.spec(),
            core.settings.trim_free_lists_secs,
            options.idle_reclaim,
        )?;
        // What the boot asks of disk versions is settled before the sandbox has a row; stock
        // keeps none.
        let disk_versions = match warm {
            Some(_) => {
                super::versioned::check_restore(options)?;
                None
            }
            None => {
                super::versioned::check_boot(core, sandbox, &template, &request.lifecycle, options)?
            }
        };
        let start = match warm {
            Some(_) => agentrun_mounts::StartKind::WarmStockBuild,
            None => agentrun_mounts::StartKind::Boot,
        };
        // A node-configured template's slots bind the create's live mounts; stock binds none.
        let mut slots = self.template_slots(reference);
        if warm.is_none() {
            super::slots::bind_slots(&slots, &options.mounts.mounts)?;
        }
        if slots.as_slice().is_empty() {
            slots.clone_from(&options.slots);
        }
        self.admit_mounts(sandbox, start, &request.lifecycle, options)?;
        self.admit_toolkits(options, warm.is_some(), &slots, request.budget)?;

        let now = core.now_ms();
        let mut record = new_record(
            core,
            request,
            size,
            boot,
            disk_mib,
            StartRecord {
                kind: StartKind::Boot,
                template_version: Some(template.reference.clone()),
                checkpoint: None,
            },
            &template_facts(&template),
            now,
            received,
        )?;
        record.archive_target = options.archive_target.clone();
        record.archive_after_secs = options.archive_after_secs;
        record.replica_period_secs = options.replica_period_secs;
        record.role = options.role;
        record.idle_reclaim = options.idle_reclaim;
        record.early_kill = options.early_kill;
        record.disk_versions = match &disk_versions {
            Some(kept) => section(kept)?,
            None => None,
        };
        self.envd_of(
            sandbox,
            options,
            Some(&template.reference),
            &template.spec.tools,
            &mut record,
        )?;
        record.diagnostics = options.diagnostics.as_ref().and_then(|ask| {
            crate::entry::diagnostics::DiagnosticsSection::of(
                ask,
                template.spec.sentry,
                request.class,
                &template.reference,
                disk_mib,
            )
        });
        let _building = self.reserve_warm(request, &record, warm)?;
        // The disk was judged when the node accepted the create.
        if !core.holds_accepted(&operation) {
            core.admit_disk("a create")?;
        }
        let mut guard = StartGuard::new(core);
        guard.hold_lease(
            core.plan_launch_of(PlanStart::Boot, size.mem_mib(), options.network.is_some())
                .map_err(EngineError::refused)?,
        );
        guard.hold_reservation(
            core.start_memory(&operation, request.class, size.mem_mib())
                .map_err(EngineError::refused)?,
        );
        kp::kp_cr1(&operation);
        let draft = RowDraft {
            sandbox_id: sandbox,
            placement_operation_id: request.placement_operation_id,
            take_operation_id: None,
            state: NodeState::Creating,
            updated_at_ms: now,
            record,
        };
        timeline.lap(PhaseLabel::Preflight);
        let admitted = self.admit(request, draft, operation, options)?;
        timeline.lap(PhaseLabel::CreatingCommit);
        kp::kp_cr2(&operation);
        let generation = admitted.entry.record.execution_generation;
        let mut mounted = match self.set_up_mounts(&admitted) {
            Ok(mounted) => mounted,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        timeline.lap(PhaseLabel::Mount);
        // The scratch disks' drives join the specification after the template's data disks, and
        // the live filesystems' devices after the template's.
        let template_disks = spec.data_disks.len();
        spec.data_disks.extend(mounted.data_disks.iter().cloned());
        spec.filesystems.extend(mounted.filesystems.iter().cloned());
        // A root that keeps versions is laid out as a chain of its own, and its guest keeps the
        // syncs of its overlay, so that a cut of the disk holds what the guest wrote back.
        spec.root_keeps_versions = disk_versions.as_ref().is_some_and(|kept| kept.root);

        // A NIC takes a stocked process born holding a slot's TAP queue, with that slot, where
        // the driver keeps one; else its slot's TAP queue and the hub are lent for the start,
        // and the start takes its VMM process with them. The disks are laid out in that
        // process's chain directory.
        let claimed = claim_pooled(core, &operation, sandbox, generation.0, &spec);
        kp::kp_cr5(&operation);
        let until = attempt.deadline();
        let lent = match lend_network(core, &operation, sandbox, generation.0, &spec, until) {
            Ok(lent) => lent,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        let network = match lent
            .as_ref()
            .map(|lent| lent.attachment(core.identity.process_epoch()))
        {
            None => NetworkAttachment::None,
            Some(Ok(network)) => network,
            Some(Err(error)) => {
                self.unwind_unborn(&admitted)?;
                return Err(EngineError::Driver {
                    operation: "lend the network",
                    source: error,
                    location: snafu::location!(),
                });
            }
        };
        timeline.lap(PhaseLabel::Network);
        if claimed.is_some() {
            timeline.say("process", "stocked");
        }
        let process = match claimed {
            Some(process) => process,
            None => match TakenProcess::take(
                core,
                operation,
                (sandbox, generation.0),
                &spec,
                &network,
                attempt.deadline(),
            ) {
                Ok(process) => process,
                Err(error) => {
                    self.unwind_unborn(&admitted)?;
                    return Err(error);
                }
            },
        };
        timeline.lap(PhaseLabel::VmmProcess);
        // A disk that begins as a version: the version is held from here until the run has its
        // links, and it is the one source of that disk.
        let base = (spec.data_disks.iter())
            .find(|disk| disk.keeps_versions)
            .map(|disk| disk.path.as_path().to_path_buf());
        let held = (|| {
            let data = core.hold_origin(
                sandbox,
                disk_versions.as_ref(),
                &template.reference,
                base.as_deref(),
                operation,
            )?;
            match core.hold_root_origin(
                sandbox,
                disk_versions.as_ref(),
                &template.reference,
                &spec,
                operation,
            ) {
                Ok(root) => Ok((root, data)),
                Err(error) => {
                    if let Some(data) = data {
                        data.done();
                    }
                    Err(error)
                }
            }
        })();
        let (root_origin, origin) = match held {
            Ok(held) => held,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        let laid_out = if let Some(closure) = &served {
            crate::METRICS.served_boots_total.inc();
            let files = whole.then(|| spec.clone());
            let laid =
                core.assembly
                    .lay_out_served_boot(sandbox, generation, closure, spec, process.id());
            match (laid, files) {
                (Err(error), Some(spec)) => {
                    tracing::warn!(%sandbox, template = %template.reference, %error, "a boot found no device that serves its template: it uses the files");
                    core.assembly
                        .lay_out_boot(sandbox, generation, &template, spec, process.id())
                }
                (laid, _) => laid,
            }
        } else if root_origin.is_some() || origin.is_some() {
            core.assembly.lay_out_boot_from(
                sandbox,
                generation,
                &template,
                spec,
                process.id(),
                crate::subsystems::BootVersions {
                    root: root_origin.as_ref().map(|origin| origin.source()),
                    data: origin.as_ref().map(|origin| origin.source()),
                },
            )
        } else {
            core.assembly
                .lay_out_boot(sandbox, generation, &template, spec, process.id())
        };
        if let Some(origin) = root_origin {
            origin.done();
        }
        if let Some(origin) = origin {
            origin.done();
        }
        let laid = match laid_out
            .map_err(|error| Core::<D>::subsystem("start assembly", "lay out a boot", error))
            .and_then(|spec| {
                VmDescription::new(spec).map_err(|error| EngineError::invalid(error.to_string()))
            }) {
            Ok(description) => description,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        timeline.lap(PhaseLabel::RootfsDeviceOrder);
        mounted.blocks = scratch_mounts(&laid, template_disks, &mounted.scratch, generation.0);
        let claim = match core
            .identity
            .sign_claim(sandbox, Some(sandbox.tenant()), generation.0)
        {
            Ok(claim) => claim,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        let vmm_at = Instant::now();
        let steps = StartSteps::new();
        let created = core.driver.create(
            operation,
            DriverCreate {
                start: StartRequest {
                    description: &laid,
                    owner: &claim,
                    template: &template.reference,
                    network_adapter_profile_version: template.network_adapter_profile_version,
                    network,
                    devices: Vec::new(),
                    deadline: attempt.deadline(),
                    process: process.id(),
                    steps: Some(&steps),
                },
                kernel: template.kernel.as_ref(),
                boot_args: &template.boot_args,
                boot_line: core.boot_line(laid.spec().priority),
            },
        );
        timeline.lap(PhaseLabel::Boot);
        record_steps(timeline, &steps);
        let vm = match created {
            Ok(vm) => vm,
            Err(error) => {
                let disposition = error.disposition();
                let error = EngineError::Driver {
                    operation: "create",
                    source: error,
                    location: snafu::location!(),
                };
                if disposition.may_release() {
                    process.left_no_vm();
                }
                return Err(match disposition {
                    agentrun_error::Disposition::NotApplied => {
                        self.unwind_unborn(&admitted)?;
                        error
                    }
                    agentrun_error::Disposition::Gone => {
                        self.unwind_unborn(&admitted)?;
                        AmbiguousSnafu {
                            what: format!("the create of {sandbox}: its VMM was gone"),
                            create: true,
                        }
                        .build()
                    }
                    _ => {
                        self.quarantine_start(
                            &admitted,
                            None,
                            "the VMM's create failed with the VM possibly applied",
                        )?;
                        AmbiguousSnafu {
                            what: format!("the create of {sandbox}"),
                            create: true,
                        }
                        .build()
                    }
                });
            }
        };
        kp::kp_cr3(&operation);
        core.launched(sandbox, generation, &vm, guard.hand_over());
        let live = LiveVm {
            backend_id: vm.backend_id(),
            generation,
            hooks: None,
            vm,
        };
        let guest_at = Instant::now();
        let finished = self.finish_start(
            &admitted, live, started, settings, &laid, &mounted, timeline,
        );
        let live = match finished {
            Ok(live) => live,
            Err(failure) => return Err(self.fail_start(&admitted, failure)?),
        };
        timeline.lap(PhaseLabel::CreateGuestSetup);
        let timing = TimingSection {
            admit_ms: millis(admitted.admitted_at.saturating_duration_since(received)),
            vmm_ms: millis(guest_at.saturating_duration_since(vmm_at)),
            guest_ms: millis(guest_at.elapsed()),
            total_ms: millis(received.elapsed()),
        };
        let ready = (ServedFrom::Template, timing);
        let outcome = self.commit_ready(&admitted, live, ready, warm, attempt);
        timeline.lap(last_commit(warm));
        outcome
    }

    fn create_restore(
        &self,
        request: &CreateRequest,
        artifact_id: ArtifactId,
        started: &Started<'_>,
        timeline: &mut Timeline<'_>,
    ) -> Result<CreateOutcome> {
        let Started {
            attempt,
            received,
            warm,
            options,
        } = *started;
        let core = &self.core;
        let sandbox = request.sandbox_id;
        let operation = request
            .placement_operation_id
            .unwrap_or_else(OperationId::new_create);
        let _place = match (options.place_held, options.fork_child) {
            (true, _) => None,
            (false, true) => {
                let until = received + request.budget;
                Some(RestorePlace::enter_child(&core.restore_gate, until))
            }
            (false, false) => Some(RestorePlace::enter(&core.restore_gate, GateEntry::Restore)),
        }
        .transpose()
        .map_err(EngineError::refused)?;
        if options.fork_child && !options.place_held {
            timeline.lap(PhaseLabel::GateWait);
        }
        let checkpoint = load_checkpoint(core, &artifact_id)?;
        if options.created_at_ms.is_none() {
            check_flows(core, request)?;
        }
        let limited;
        let request = match class_limits(core, request, checkpoint.size.vcpus())? {
            Some(limits) => {
                limited = CreateRequest {
                    limits,
                    ..request.clone()
                };
                &limited
            }
            None => request,
        };
        // A create from a checkpoint takes the checkpoint's toolkit mounts, export path and
        // exports at their indexes; a restore of a specification names the same itself.
        let taken;
        let options = match &checkpoint.toolkits {
            Some(toolkits) if options.toolkits.is_empty() => {
                taken = StartOptions {
                    toolkits: toolkits.clone(),
                    ..options.clone()
                };
                &taken
            }
            _ => options,
        };
        let directory = std::path::PathBuf::from(&checkpoint.directory);
        // A checkpoint of the disks alone is booted, not restored, and the boot launches the
        // application its boot record holds: a restart asked of one that holds none is refused
        // before anything is written.
        let disks = crate::entry::disk_pause::DiskCheckpoint::read(&directory);
        if options.restart_application
            && let Some(disks) = &disks
            && (disks.boot.as_ref()).is_none_or(|boot| boot.application.is_none())
        {
            return Err(EngineError::invalid(
                "a cold boot restarts no application: its template declares no start",
            ));
        }
        // A published closure the remote process serves is the chain its record names. A
        // checkpoint captured over such a closure carries the record too, but its memory is its
        // own: its chain is not the closure's.
        let fetched = crate::entry::remote::is_fetched_closure(&directory)
            .then(|| served_chain(&directory))
            .flatten();
        // A running handoff's held capture taken after rounds holds only the pages written since
        // their last set: its memory is whole only over the chain its publication sealed over
        // the rounds, never from its own file. A fetched closure of one is whole over the device
        // its served record names; one whose fetch laid the chain out whole records an image,
        // and one that carried the diff alone was refused at its fetch.
        let over_rounds = fetched.is_none()
            && (self.pending_parent(artifact_id)?.is_some()
                || crate::entry::rounds::is_diff_over_rounds(core, &directory));
        // The plan of the checkpoint's memory: a flat image of its whole chain where the node
        // holds one, leased at once. A checkpoint creates restore from is a base:
        // one restored with no image is wanted by the build.
        let chain = checkpoint
            .memory_chain
            .as_ref()
            .and_then(crate::entry::encode::identity_of)
            // A checkpoint whose publication made a chain of its own image is that chain: its
            // restores map the image the publication linked, and read its first reads ahead.
            .or_else(|| crate::entry::publish::own_chain(core, &artifact_id))
            // A diff over rounds is the chain its publication sealed: the rounds' generations
            // and the diff as the newest.
            .or_else(|| {
                over_rounds
                    .then(|| crate::entry::publish::sealed_chain(core, &artifact_id))
                    .flatten()
            })
            // A served closure's restores map an image decoded here, where one is.
            .or(fetched);
        let chain = match chain {
            None if over_rounds => self.chain_over_rounds(artifact_id)?,
            named => named,
        };
        // The part an inbound running handoff's rounds filled is sealed before the plan.
        if let Some(chain) = chain {
            core.checkpoint_chains.note(artifact_id, chain);
            crate::entry::round_part::finish(core, artifact_id, chain);
        }
        // A served closure may map its chain's newest generations from a part device of the
        // remote process: over an image of the older ones here, or over the device of a template
        // pushed here that holds them.
        let part_device = chain.is_some()
            && fetched == chain
            && core.assembly.lays_parts()
            && core.assembly.offers_remote();
        // Held from here on: what follows of the plan stands on it.
        let mut leased =
            core.plan_and_lease(&|| core.plan_flat_over(chain, part_device, Some(&directory)))?;
        let flat = leased.as_ref().map(|leased| &leased.offer);
        let template_part = match (flat, chain) {
            (None, Some(chain)) if part_device => core.template_part_device(chain),
            _ => None,
        };
        // A chain the restore maps from a device is wanted by the build: its image, or the
        // filled copy of its part over the image of its older generations.
        if let Some(chain) = chain
            && flat.is_none_or(|offer| offer.remote.is_some())
        {
            let tenant = request.sandbox_id.tenant();
            if over_rounds {
                core.flat_builds.note_whole(chain, tenant, &directory);
            } else {
                core.flat_builds.note_beside(chain, tenant, &directory);
            }
        }
        // A held chain over a part whose base was a device maps an image of the generations
        // below the part in the device's place, where one is offered.
        if leased.is_none() {
            leased = core.plan_and_lease(&|| core.plan_under_part(&directory))?;
        }
        let flat = leased.as_ref().map(|leased| &leased.offer);
        // A diff over rounds with no image of its chain would answer zeros for every page it
        // does not hold: the restore is refused before anything is admitted or a VMM taken, and
        // retryably, as the build makes the image the chain is wanted for above.
        if over_rounds && flat.is_none() {
            return Err(EngineError::ArtifactUnavailable {
                what: match chain {
                    Some(chain) => format!(
                        "the memory of checkpoint {artifact_id} is a diff over its rounds' chain \
                         {chain}, of which this node holds no image yet"
                    ),
                    None => format!(
                        "the memory of checkpoint {artifact_id} is a diff over its rounds, whose \
                         chain is not encoded yet"
                    ),
                },
                location: snafu::location!(),
            });
        }
        let Some(saved) = crate::restore::describe(core, &directory) else {
            return Err(EngineError::ArtifactUnavailable {
                what: format!("the files of checkpoint {artifact_id} are gone"),
                location: snafu::location!(),
            });
        };
        let carried = crate::entry::carried_start::read(&directory)?;
        // A restore of a served closure that would open a backing is refused at once while the
        // remote process's backings are withdrawn: placement chooses another node rather than
        // wait on it. One whose plan stands on what the node holds (an image and a filled part,
        // disks laid out) opens none and runs; a start that allows only a served disk keeps its
        // dependency on the remote process.
        if crate::entry::remote::is_fetched_closure(&directory)
            && directory.join(crate::subsystems::SERVED_CLOSURE).exists()
            && let Some(reason) = core.assembly.remote_withdrawn()
        {
            let mapped = flat.map(crate::flat::MappedImage::of);
            let planned = crate::flat::PlannedMemory {
                image: mapped.as_ref(),
                part: template_part.as_ref(),
                paged: None,
            };
            if !options.roots.assembled
                || core
                    .assembly
                    .restore_opens_backing(&directory, &saved, planned)
            {
                tracing::info!(
                    sandbox = %request.sandbox_id,
                    artifact_id = %artifact_id,
                    %reason,
                    "a restore of a served closure is refused: the remote process's backings are withdrawn"
                );
                return Err(EngineError::refused(Refusal::new(
                    RefusalCode::NodeFault,
                    format!("the remote process's backings are withdrawn: {reason}"),
                )));
            }
        }
        super::versioned::check_restore(options)?;
        // An ask that the checkpoint's guest cannot meet is refused before the sandbox has a row.
        GuestSettings::of_start(
            RunStart::Restore,
            saved.spec(),
            core.settings.trim_free_lists_secs,
            options.idle_reclaim,
        )?;
        // The scratch disks are the checkpoint's drives, fresh over their bases: those the start
        // names, or else those its capture dropped.
        let carrying;
        let options = match crate::entry::capture_mounts::restore_mounts(
            &options.mounts,
            checkpoint.scratch.as_deref(),
            (checkpoint.disk_chain.as_ref())
                .and_then(crate::subsystems::HeldChains::of)
                .is_some_and(|held| held.keeps_scratch()),
            &saved,
        )? {
            Some(mounts) => {
                carrying = StartOptions {
                    mounts,
                    ..options.clone()
                };
                &carrying
            }
            None => options,
        };
        let disk_mib = SandboxDemand::root_disk_mib(checkpoint.disk_mib, request.disk_mib)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let start = agentrun_mounts::StartKind::Restore;
        self.admit_mounts(sandbox, start, &request.lifecycle, options)?;
        self.admit_toolkits(
            options,
            warm.is_some(),
            &agentrun_domain::MountSlots::default(),
            request.budget,
        )?;
        let now = core.now_ms();
        let facts = TemplateFacts {
            identity: None,
            before_checkpoint: checkpoint.before_checkpoint,
            after_restore: checkpoint.after_restore,
            agent_wire: checkpoint.agent_wire,
            tools_image: Some(saved.spec().tools.image.digest.to_string()),
        };
        let mut record = new_record(
            core,
            request,
            checkpoint.size,
            checkpoint.boot_shape,
            disk_mib,
            StartRecord {
                kind: StartKind::Restore,
                template_version: checkpoint.template.clone(),
                checkpoint: Some(artifact_id),
            },
            &facts,
            now,
            received,
        )?;
        record.created_at_ms = options.created_at_ms.unwrap_or(now);
        record.memory_base = checkpoint.memory_base;
        // A checkpoint of the disks alone is booted, under this node's template.
        if disks.is_none() {
            record.cpu_template = checkpoint.cpu_template.clone();
        }
        record.archive_target = options.archive_target.clone();
        record.archive_after_secs = options.archive_after_secs;
        record.replica_period_secs = options.replica_period_secs;
        record.role = options.role;
        record.idle_reclaim = options.idle_reclaim;
        record.early_kill = options.early_kill;
        self.envd_of(
            sandbox,
            options,
            checkpoint.template.as_deref(),
            &saved.spec().tools,
            &mut record,
        )?;
        record.diagnostics = options.diagnostics.as_ref().and_then(|ask| {
            crate::entry::diagnostics::DiagnosticsSection::of(
                ask,
                false,
                request.class,
                checkpoint.template.as_deref().unwrap_or_default(),
                disk_mib,
            )
        });
        if let Some(lease) = &options.archived {
            record.tenancy = lease.tenancy;
            if let Some(execution) = lease.execution {
                record.execution_id = Some(execution);
            }
        }
        // A build of stock restored from a checkpoint owes its `after_restore` hook to the take.
        record.after_restore_owed = warm.is_some() && checkpoint.after_restore;
        let _building = self.reserve_warm(request, &record, warm)?;
        // The disk was judged when the node accepted the create.
        if !core.holds_accepted(&operation) {
            core.admit_disk("a create")?;
        }
        let mut guard = StartGuard::new(core);
        if let Some(leased) = leased {
            guard.hold_flat(leased.lease, leased.image);
        }
        guard.hold_lease(
            core.plan_launch_of(
                PlanStart::Restore,
                checkpoint.size.mem_mib(),
                options.network.is_some(),
            )
            .map_err(EngineError::refused)?,
        );
        guard.hold_reservation(
            core.start_memory(&operation, request.class, checkpoint.size.mem_mib())
                .map_err(EngineError::refused)?,
        );
        kp::kp_cr1(&operation);
        let draft = RowDraft {
            sandbox_id: sandbox,
            placement_operation_id: request.placement_operation_id,
            take_operation_id: None,
            state: NodeState::Restoring,
            updated_at_ms: now,
            record,
        };
        timeline.lap(PhaseLabel::Preflight);
        let mut admitted = self.admit(request, draft, operation, options)?;
        admitted.carried = carried;
        timeline.lap(PhaseLabel::CreatingCommit);
        kp::kp_cr2(&operation);
        let mut mounted = match self.set_up_mounts(&admitted) {
            Ok(mounted) => mounted,
            Err(error) => {
                self.unwind_unborn(&admitted)?;
                return Err(error);
            }
        };
        timeline.lap(PhaseLabel::Mount);
        let entry = &admitted.entry;
        let execution = entry
            .record
            .execution_id
            .unwrap_or_else(ExecutionId::new_v7);
        let template = checkpoint.template.clone().unwrap_or_default();
        let vmm_at = Instant::now();
        let generation = entry.record.execution_generation.0;
        let input = RestoreInput {
            sandbox,
            tenant: sandbox.tenant(),
            tenancy: entry.record.tenancy,
            operation,
            checkpoint: &directory,
            disk_chain: checkpoint.disk_chain.as_ref(),
            template: &template,
            generation: entry.record.execution_generation,
            execution,
            deadline: attempt.deadline(),
            cancel: attempt.cancel_flag(),
            class: Some(request.class),
            limits: Some(request.limits),
            part: template_part,
            artifact: Some(artifact_id),
            idle_reclaim: options.idle_reclaim,
            admit: &|| self.admit_network(&admitted, generation, &mounted, warm),
        };
        let line = (core.guest).hold_line(sandbox, entry.record.execution_generation);
        let restored = match &disks {
            Some(disks) => {
                let boot = crate::entry::disk_pause::ColdBoot {
                    row: entry,
                    operation,
                    checkpoint: disks,
                    directory: &directory,
                    execution,
                    patience: attempt.patience(),
                };
                // The start admits the guest's network and mounts after this, then applies the
                // boot record that came with the disks: nothing of the guest's own ran yet.
                let booted = crate::entry::disk_pause::boot_disks(core, &boot, guard);
                timeline.lap(PhaseLabel::Boot);
                booted.map(|booted| {
                    *admitted.boot.lock() = Some(booted.record);
                    booted.live
                })
            }
            None => restore_vm(core, &input, guard, timeline),
        };
        let live = match restored {
            Ok(live) => live,
            Err(RestoreFailure::NotStarted(error)) => {
                self.end_start(&admitted, &error)?;
                return Err(error);
            }
            Err(RestoreFailure::InDoubt { vm, error }) => {
                let backend = vm.as_ref().map(|live| live.backend_id);
                if let Some(live) = vm {
                    core.file(sandbox, live);
                }
                self.quarantine_start(&admitted, backend, "a restore's VM may run")?;
                return Err(in_doubt(sandbox, &error));
            }
        };
        kp::kp_cr3(&operation);
        // After readiness, the guest mounts each scratch disk from the restored drive.
        mounted.blocks = crate::entry::capture_mounts::restored_blocks(
            core,
            sandbox,
            &live.vm,
            entry.record.execution_generation.0,
        );
        let guest_at = Instant::now();
        let live = match &disks {
            None => live,
            Some(_) => match self.admit_booted(&admitted, live, &mounted, warm, timeline) {
                Ok(live) => live,
                Err(failure) => return Err(self.fail_start(&admitted, failure)?),
            },
        };
        let live = match self.bind_start(&admitted, live, &mounted, warm, attempt, timeline) {
            Ok(live) => live,
            Err(failure) => return Err(self.fail_start(&admitted, failure)?),
        };
        let live = match self.warm_ready(&admitted, live, warm) {
            Ok(live) => live,
            Err(failure) => return Err(self.fail_start(&admitted, failure)?),
        };
        let live = match self.check_attempt(&admitted, live, attempt) {
            Ok(live) => live,
            Err(failure) => return Err(self.fail_start(&admitted, failure)?),
        };
        drop(line);
        timeline.lap(PhaseLabel::CreateGuestSetup);
        let timing = TimingSection {
            admit_ms: millis(admitted.admitted_at.saturating_duration_since(received)),
            vmm_ms: millis(guest_at.saturating_duration_since(vmm_at)),
            guest_ms: millis(guest_at.elapsed()),
            total_ms: millis(received.elapsed()),
        };
        let ready = (ServedFrom::Snapshot, timing);
        let outcome = self.commit_ready(&admitted, live, ready, warm, attempt);
        timeline.lap(last_commit(warm));
        outcome
    }

    /// Step 8 for warm stock: no stock is built at elevated host pressure, and a build reserves
    /// room under the warm ceiling until it becomes stock or fails.
    fn reserve_warm(
        &self,
        request: &CreateRequest,
        record: &SandboxRecord,
        warm: Option<&WarmSpec>,
    ) -> Result<Option<crate::engine::BuildGuard<'_>>> {
        let Some(warm) = warm else {
            return Ok(None);
        };
        let core = &self.core;
        let charge = core.with_book(|book| book.charge_in(record, ChargeClass::Full));
        if core.pressure.lock().admits(Addition::WarmBuild).is_err() {
            return Err(EngineError::refused(Refusal::capacity(
                "the host's pressure builds no warm stock",
            )));
        }
        core.stock
            .reserve_build(
                request.sandbox_id,
                request.sandbox_id.tenant(),
                &warm.key,
                charge,
                &core.settings.ceiling,
                core.settings.warm_max_fraction,
            )
            .map(Some)
            .ok_or_else(|| {
                EngineError::refused(Refusal::new(
                    RefusalCode::WarmCeiling,
                    "idle and building warm stock would pass the warm ceiling",
                ))
            })
    }

    /// A build of stock: egress stays withheld unless the stock runs under its network, and the
    /// guest is probed once after its application is up.
    #[allow(clippy::result_large_err)]
    fn warm_ready(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        warm: Option<&WarmSpec>,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        let Some(warm) = warm else {
            return Ok(live);
        };
        let core = &self.core;
        let sandbox = admitted.entry.sandbox_id;
        if !warm.network_open
            && let Err(error) = core.network.close_egress(sandbox)
        {
            let error = Core::<D>::subsystem("network", "withhold a build's egress", error);
            return Err(self.end_failed(admitted, live, error));
        }
        let Some(target) = target_of(core, &admitted.entry, &live) else {
            return Err(self.end_failed(
                admitted,
                live,
                EngineError::invalid("a started row names no execution"),
            ));
        };
        if let Err(error) = core.guest.probe(&target, core.settings.warm_probe_bound) {
            let error = EngineError::WarmNotReady {
                sandbox,
                reason: format!("its probe failed: {error}"),
                location: snafu::location!(),
            };
            return Err(self.end_failed(admitted, live, error));
        }
        Ok(live)
    }

    /// Step 10: the admitting transaction. It reads the cancel records and the replay, checks
    /// the start's gate, takes the start's room under the ledger (the room held for the create
    /// where the node accepted it) and writes the row, once.
    fn admit<'a>(
        &self,
        request: &CreateRequest,
        mut draft: RowDraft,
        operation: OperationId,
        options: &'a StartOptions,
    ) -> Result<Admitted<'a>> {
        draft.record.network = network_section(options.network.as_ref())?;
        draft.record.mounts = super::slots::mounts_section(&options.mounts)?;
        charge_scratch(&mut draft.record, &options.mounts.mounts)?;
        let (toolkits, exports) = super::toolkits::sections_of(&options.toolkits)?;
        draft.record.toolkits = toolkits;
        draft.record.exports = exports;
        let core = &self.core;
        let sandbox = draft.sandbox_id;
        let charge: Charge =
            core.with_book(|book| book.charge_in(&draft.record, ChargeClass::Full));
        let prepared = agentrun_node_store::PreparedRow::new(draft).context(StoreSnafu)?;
        let conditions = core.conditions();
        let now = core.now_ms();
        let not_after = request
            .not_after_ms
            .and_then(|not_after| u64::try_from(not_after).ok());
        let mut admitted = false;
        let archived = options.archived;
        kp::before_commit(&operation);
        let written = core
            .store
            .shard_for(&sandbox)
            .write(WriterUse::Admission, |txn| {
                if txn.view().cancellation(&sandbox)?.is_some() {
                    return Ok(Admit::Cancelled);
                }
                // The terminal row an archive's commit left is cleared once the start is
                // admitted; any other row stands.
                let clear = match txn.row(&sandbox)? {
                    Some(row) if archived.is_some() && row.state == NodeState::Ended => true,
                    Some(_) => return Ok(Admit::Exists),
                    None => false,
                };
                let archived_restore = match archived {
                    Some(lease) => {
                        let fenced = txn
                            .view()
                            .restore_refusal(&sandbox)?
                            .is_some_and(|refusal| {
                                refusal.tenancy >= lease.tenancy && refusal.keep_until_ms >= now
                            });
                        Some(agentrun_launch::ArchivedRestore {
                            fenced_or_discarded: fenced,
                            lease_expires_unix_ms: u64::try_from(lease.lease_until_ms).unwrap_or(0),
                        })
                    }
                    None => None,
                };
                let gate = StartAttempt {
                    cancelled: false,
                    not_after_unix_ms: not_after,
                    fork_child_cancelled: false,
                    archived_restore,
                };
                if let Err(refusal) = check_start(&gate, u64::try_from(now).unwrap_or(0)) {
                    return Ok(Admit::Refused(refusal));
                }
                let admit = |book: &mut crate::engine::EngineBook| {
                    if book.holds_accepted(&operation) {
                        book.admit_accepted(&operation, sandbox, charge)
                    } else if let Some(migration) = options.inbound_hold {
                        let offer = OperationId::from_uuid(migration);
                        book.admit_held(&offer, sandbox, charge, conditions)
                    } else {
                        book.admit_start(sandbox, charge, conditions)
                    }
                };
                match Core::<D>::book_in(txn, admit) {
                    Some(Ok(_)) => admitted = true,
                    Some(Err(refusal)) => return Ok(Admit::Refused(refusal)),
                    None => {
                        return Ok(Admit::Refused(Refusal::new(
                            RefusalCode::NodeFault,
                            "the node store's book is not the engine's",
                        )));
                    }
                }
                if clear {
                    txn.delete_row(&sandbox)?;
                }
                if archived.is_some() {
                    // From here on the row says what became of the restore.
                    txn.delete_restore_attempt(&sandbox)?;
                }
                Ok(Admit::Admitted(txn.put_row(prepared)?))
            });
        if admitted && let Some(migration) = options.inbound_hold {
            self.take_inbound(migration);
        }
        let found = match written {
            Ok(found) => found,
            Err(error) => {
                if admitted {
                    core.with_book(|book| book.forget(&sandbox));
                }
                return Err(error).context(StoreSnafu);
            }
        };
        match found {
            Admit::Admitted(entry) => {
                kp::after_commit(&operation);
                Ok(Admitted {
                    entry,
                    operation,
                    admitted_at: Instant::now(),
                    options,
                    environment: parking_lot::Mutex::new(None),
                    boot: parking_lot::Mutex::new(None),
                    closed: parking_lot::Mutex::new(None),
                    carried: None,
                    envd: parking_lot::Mutex::new(None),
                })
            }
            Admit::Cancelled => Err(EngineError::Cancelled {
                sandbox,
                location: snafu::location!(),
            }),
            Admit::Exists => Err(EngineError::recovering(format!(
                "sandbox {sandbox} was written meanwhile"
            ))),
            Admit::Refused(refusal) => Err(EngineError::refused(refusal)),
        }
    }

    /// Steps 15 to 19 of a boot: the network to the VM, the guest's answer, the attempt checked
    /// once more.
    #[allow(clippy::result_large_err, clippy::too_many_arguments)]
    fn finish_start(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        started: &Started<'_>,
        settings: GuestSettings,
        laid: &VmDescription,
        mounted: &MountedLive,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        let core = &self.core;
        let attempt = started.attempt;
        let warm = started.warm;
        let sandbox = admitted.entry.sandbox_id;
        let activate = timeline.begin(PhaseLabel::CreateNetworkActivate);
        let handed = core.network.hand_over(sandbox);
        timeline.end_nested(activate);
        if let Err(error) = handed {
            let error = Core::<D>::subsystem("network", "hand the network over", error);
            return Err(self.end_failed(admitted, live, error));
        }
        let Some(target) = target_of(core, &admitted.entry, &live) else {
            return Err(self.end_failed(
                admitted,
                live,
                EngineError::invalid("a started row names no execution"),
            ));
        };
        timeline.lap(PhaseLabel::CreateResume);
        let _line = core.guest.hold_line(sandbox, target.generation);
        let waiting = attempt
            .cancel_flag()
            .or_exit(core.driver.when_ended(&live.vm));
        let hello = crate::subsystems::GuestHello {
            restore: None,
            settings,
        };
        let backend = core.driver.capabilities().backend;
        let expected = crate::subsystems::ready_expectation(laid, backend);
        let wait = core.answer_wait(laid.spec(), attempt.deadline());
        let ready = core
            .bind_service(laid.spec(), &target, BindFor::Boot, wait.until, &waiting)
            .and_then(|bound| {
                record_bound(timeline, bound.as_ref());
                core.guest
                    .wait_ready_timed(&target, hello, &expected, wait.until, &waiting)
            });
        let waited = timeline.lap(PhaseLabel::Readiness);
        match ready {
            Ok((_, parts)) => record_ready(timeline, waited, &parts),
            Err(error) => {
                let error = match (attempt.check(), error) {
                    (Err(attempt_error), _) => attempt_error,
                    (Ok(()), error) => core.answer_failure(sandbox, wait, error, &waiting),
                };
                return Err(self.end_failed(admitted, live, error));
            }
        }
        core.driver.guest_answered(&live.vm);
        let live = self.admit_booted(admitted, live, mounted, warm, timeline)?;
        let live = self.bind_start(admitted, live, mounted, warm, attempt, timeline)?;
        let live = self.android_ready(admitted, live, attempt, timeline)?;
        let live = self.warm_ready(admitted, live, warm)?;
        self.check_attempt(admitted, live, attempt)
    }

    /// The rest of an Android guest's boot, which goes on after its agent answered. It runs once the
    /// guest has its egress, without which an Android on IPv6 alone is never ready.
    #[allow(clippy::result_large_err)]
    fn android_ready(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        attempt: &AttemptGuard,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        let core = &self.core;
        if !core.settings.boots_android() {
            return Ok(live);
        }
        let Some(target) = target_of(core, &admitted.entry, &live) else {
            return Err(self.end_failed(
                admitted,
                live,
                EngineError::invalid("a started row names no execution"),
            ));
        };
        let waiting = attempt
            .cancel_flag()
            .or_exit(core.driver.when_ended(&live.vm));
        let boot = timeline.begin(PhaseLabel::CreateAndroidBoot);
        let waited = core.await_android(&target, attempt.deadline(), &waiting);
        timeline.end_nested(boot);
        match waited {
            Ok(()) => Ok(live),
            // An attempt that ended says why itself.
            Err(error) => {
                let error = attempt.check().err().unwrap_or(error);
                Err(self.end_failed(admitted, live, error))
            }
        }
    }

    /// Step 19: budget left and no cancel, under the lock.
    #[allow(clippy::result_large_err)]
    fn check_attempt(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        attempt: &AttemptGuard,
    ) -> std::result::Result<LiveVm<D::Vm>, StartFailed<D::Vm>> {
        match attempt.check() {
            Ok(()) => Ok(live),
            Err(error) => Err(self.end_failed(admitted, live, error)),
        }
    }

    fn end_failed(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        error: EngineError,
    ) -> StartFailed<D::Vm> {
        match self.core.end_vm(admitted.operation, live) {
            Ok(()) => StartFailed::NotStarted(error),
            Err((vm, kill)) => {
                tracing::error!(sandbox = %admitted.entry.sandbox_id, %kill, "a failed start's VM did not end");
                StartFailed::InDoubt { vm, error }
            }
        }
    }

    /// Settles a start that failed once its VM may have existed.
    fn fail_start(
        &self,
        admitted: &Admitted<'_>,
        failure: StartFailed<D::Vm>,
    ) -> Result<EngineError> {
        match failure {
            StartFailed::NotStarted(error) => {
                self.end_start(admitted, &error)?;
                tracing::info!(
                    sandbox = %admitted.entry.sandbox_id,
                    operation = %admitted.operation,
                    template = admitted.entry.record.start.template_version.as_deref(),
                    %error,
                    "a started guest is ended: its start failed"
                );
                Ok(error)
            }
            StartFailed::InDoubt { vm, error } => {
                let backend = vm.as_ref().map(|live| live.backend_id);
                if let Some(live) = vm {
                    self.core.file(admitted.entry.sandbox_id, live);
                }
                self.quarantine_start(admitted, backend, "a started VM would not die")?;
                Ok(in_doubt(admitted.entry.sandbox_id, &error))
            }
        }
    }

    /// A start unwound before any VM existed: its row goes, and with it its charge.
    fn unwind_unborn(&self, admitted: &Admitted<'_>) -> Result<()> {
        let core = &self.core;
        let sandbox = admitted.entry.sandbox_id;
        core.check_alive()?;
        if let Err(error) = core
            .assembly
            .unwind(sandbox, admitted.entry.record.execution_generation)
        {
            tracing::warn!(%sandbox, %error, "an unwound start's layout was not given back");
        }
        kp::before_commit(&admitted.operation);
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
            .context(StoreSnafu)?;
        kp::after_commit(&admitted.operation);
        Ok(())
    }

    /// A start whose VM was proven ended: the row ends with the start's cause. An archived
    /// restore's run never ran here: its row ends as the archive's commit left it, not ended
    /// here, so the sandbox stays archived on the checkpoint it restored from.
    fn end_start(&self, admitted: &Admitted<'_>, cause: &EngineError) -> Result<()> {
        let core = &self.core;
        let reason = crate::engine::ErrorRecord::of(cause).code;
        let ended_here = admitted.options.archived.is_none();
        self.close_network(admitted, true);
        let draft = ended_draft(&admitted.entry, Some(&reason), ended_here, core.now_ms())?;
        core.commit(
            &admitted.operation,
            WriterUse::Step,
            admitted.entry.sandbox_id,
            Some(draft),
            &[],
            None,
        )?;
        Ok(())
    }

    /// A start whose VM may run: the row is quarantined, naming the VMM where known.
    fn quarantine_start(
        &self,
        admitted: &Admitted<'_>,
        backend: Option<BackendId>,
        why: &str,
    ) -> Result<()> {
        let core = &self.core;
        tracing::error!(sandbox = %admitted.entry.sandbox_id, ?backend, why, "quarantined");
        // A guest that nobody controls keeps no network under a run that is reported failed. Its
        // slot stays with the row, until a kill proves its VMM ended.
        self.close_network(admitted, false);
        let mut draft = admitted.entry.to_draft();
        draft.state = NodeState::Quarantined;
        draft.updated_at_ms = core.now_ms();
        draft.record.backend_id = backend;
        draft.record.end_reason = Some(why.to_owned());
        core.commit(
            &admitted.operation,
            WriterUse::Step,
            admitted.entry.sandbox_id,
            Some(draft),
            &[],
            None,
        )?;
        Ok(())
    }

    /// Step 20: commits `running`, with the business TTL counted from this commit, and files
    /// the handle.
    fn commit_ready(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        ready: (ServedFrom, TimingSection),
        warm: Option<&WarmSpec>,
        attempt: &AttemptGuard,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        let sandbox = admitted.entry.sandbox_id;
        if let Some(warm) = warm.filter(|warm| warm.frozen) {
            return self.freeze(admitted, live, ready, warm, attempt);
        }
        let (served_from, timing) = ready;
        let now = core.now_ms();
        let mut draft = admitted.entry.to_draft();
        draft.state = NodeState::Running;
        draft.updated_at_ms = now;
        draft.record.backend_id = Some(live.backend_id);
        draft.record.display = core.shows_display(live.backend_id);
        live.note_hooks(&mut draft.record);
        draft.record.deadline_ms = admitted.options.deadline_ms.unwrap_or_else(|| {
            running_deadline(core, admitted.entry.record.lifecycle.ttl_secs, now)
        });
        draft.record.served_from = Some(served_from);
        // Where the guest's memory came from: what a handoff's first round lies over.
        let start = &admitted.entry.record.start;
        match (start.kind, start.checkpoint) {
            (StartKind::Boot, _) => MemoryStart::boot().write(&mut draft.record)?,
            (StartKind::Restore, Some(checkpoint)) => {
                MemoryStart::restored(checkpoint).write(&mut draft.record)?;
            }
            (StartKind::Restore, None) => draft.record.memory = None,
        }
        draft.record.timing = section(&timing)?;
        if let Some(environment) = admitted.environment.lock().take() {
            draft.record.environment = section(&environment)?;
        }
        if let Some(boot) = admitted.boot.lock().take() {
            boot.write(&mut draft.record)?;
        }
        let brought = admitted.envd.lock().take();
        if let Some(brought) = &brought {
            brought.run.write(&mut draft.record)?;
        }
        if let Some(warm) = warm {
            // Stock: `warm` with no business deadline, its readiness recorded.
            draft.state = NodeState::Warm;
            draft.record.deadline_ms = crate::entry::NO_DEADLINE;
            draft.record.warm = section(&crate::entry::warm::WarmSection {
                key: warm.key.clone(),
                ready_at_ms: now,
                network_open: warm.network_open,
                frozen: false,
            })?;
        }
        let backend_id = live.backend_id;
        // The handle is filed before the commit: a crash after it finds the VM by its claim.
        core.file(sandbox, live);
        let committed = core.commit(
            &admitted.operation,
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        );
        let entry = match committed {
            Ok(Some(entry)) => entry,
            Ok(None) => return Err(EngineError::invalid("a running commit wrote no row")),
            Err(error) => {
                // The VM stays filed; recovery settles the row.
                return Err(error);
            }
        };
        core.live.with_launch(&backend_id, |launch| {
            if let Some(reservation) = &launch.reservation {
                core.host_memory.guest_ready(reservation);
            }
        });
        // A running sandbox's daemon is watched; stock's is watched once taken.
        if entry.state == NodeState::Running {
            crate::envd::after_running(core, &entry, brought.and_then(|brought| brought.session));
        }
        if let Some(warm) = warm {
            let charge = core.with_book(|book| book.charge_of(&entry));
            core.stock
                .insert(sandbox, sandbox.tenant(), &warm.key, now, charge);
            crate::metrics::METRICS.warm_stock_built_total.inc();
        }
        kp::kp_cr4(&admitted.operation);
        Ok(CreateOutcome {
            sandbox: self.view(entry),
            served_from,
            replayed: false,
        })
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Runs the `before_checkpoint` hook of a frozen build's guest, which prepares its application
    /// as for any other capture. An abort ends the build, and so do its deadline and its cancel.
    fn prepare_to_freeze(
        &self,
        admitted: &Admitted<'_>,
        live: &LiveVm<D::Vm>,
        attempt: &AttemptGuard,
    ) -> Result<()> {
        let core = &self.core;
        let row = &admitted.entry;
        if !row.record.before_checkpoint {
            return Ok(());
        }
        let sandbox = row.sandbox_id;
        let target = target_of(core, row, live)
            .ok_or_else(|| EngineError::invalid("a started row names no execution"))?;
        let patience = attempt.patience();
        let bound = crate::restore::hook_wait(core.settings.hook_bound, patience.until)
            .ok_or_else(|| out_of_time(sandbox))?;
        let cut = || core.haste.cuts(&sandbox) || attempt.cancel_flag().is_set();
        let prepared = crate::entry::pause::before_checkpoint_unless(
            core,
            row,
            &target,
            admitted.operation,
            bound,
            &cut,
        );
        patience.check(sandbox)?;
        prepared.map_err(|abort| abort.into_error(sandbox))
    }

    /// A frozen build's preparation: the stock's guest, up and probed, runs its
    /// `before_checkpoint` hook and is captured into a local checkpoint, and one seal commit moves the `creating` (or `restoring`) row to `paused`
    /// frozen stock that owes its `after_restore` hook to the take. A crash before that commit
    /// leaves the row an interrupted create, which the restart ends.
    fn freeze(
        &self,
        admitted: &Admitted<'_>,
        live: LiveVm<D::Vm>,
        ready: (ServedFrom, TimingSection),
        warm: &WarmSpec,
        attempt: &AttemptGuard,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        let (served_from, timing) = ready;
        let sandbox = admitted.entry.sandbox_id;
        let operation = admitted.operation;
        let backend = live.backend_id;
        let generation = live.generation;
        if let Err(error) = self.prepare_to_freeze(admitted, &live, attempt) {
            let failure = self.end_failed(admitted, live, error);
            return Err(self.fail_start(admitted, failure)?);
        }
        let (directory, staging) =
            crate::entry::capture::capture_dirs(core, sandbox, generation, backend, operation);
        if let Err(error) = crate::entry::capture::prepare_staging(&staging) {
            let failure = self.end_failed(admitted, live, error);
            return Err(self.fail_start(admitted, failure)?);
        }
        kp::kp_fz1(&operation);
        // A VMM that dies meanwhile keeps its layout until the seal took the disks.
        let release = core.hold_release(backend);
        let discards = core.assembly.memory_discards(sandbox, generation);
        let sealed = core
            .driver
            .checkpoint(
                operation,
                &live.vm,
                agentrun_vmm_driver::CaptureRequest {
                    dir: &staging,
                    memory: core.assembly.memory_form(sandbox, generation),
                    discards: discards.as_deref(),
                    deadline: Instant::now() + core.settings.hook_bound,
                },
            )
            .map_err(|source| EngineError::Driver {
                operation: "checkpoint",
                source,
                location: snafu::location!(),
            })
            .and_then(|mut capture| {
                kp::kp_fz2(&operation);
                crate::entry::capture::place(&staging, &directory)?;
                capture.dir = directory.clone();
                core.assembly.seal(sandbox, &capture).map_err(|error| {
                    Core::<D>::subsystem("start assembly", "retain a capture's disks", error)
                })
            });
        let disk_chain = match sealed {
            Ok(chain) => chain,
            Err(error) => {
                // No checkpoint can be named: the build ends, and its VM with it.
                let failure = self.end_failed(admitted, live, error);
                drop(release);
                if let Err(error) =
                    crate::entry::capture::remove_checkpoint(core, operation, &directory)
                {
                    tracing::debug!(%sandbox, %error, "the files of a failed build stay for the sweep");
                }
                return Err(self.fail_start(admitted, failure)?);
            }
        };
        let mut draft = admitted.entry.to_draft();
        live.note_hooks(&mut draft.record);
        if let Err((handle, error)) = core.kill_vm(operation, live) {
            tracing::error!(%sandbox, %error, "the VM of a frozen build did not end; it stays paused");
            if let Some(live) = handle {
                core.live.outlive(live);
            }
        }
        drop(release);
        let now = core.now_ms();
        draft.state = NodeState::Paused;
        draft.updated_at_ms = now;
        draft.record.backend_id = None;
        draft.record.deadline_ms = crate::entry::NO_DEADLINE;
        draft.record.served_from = Some(served_from);
        draft.record.timing = section(&timing)?;
        draft.record.after_restore_owed = draft.record.after_restore;
        // The captured guest holds its daemon ready: the take routes it at once.
        if let Some(brought) = admitted.envd.lock().take() {
            brought.run.write(&mut draft.record)?;
        }
        draft.record.snapshot = Some(agentrun_node_store::SnapshotRecord {
            artifact_id: ArtifactId::archive(sandbox, admitted.entry.record.tenancy.0, operation),
            directory: directory.display().to_string(),
            memory_form: "image".to_owned(),
            disk_chain: disk_chain.and_then(Section::new),
            memory_chain: None,
            keeps_scratch: false,
        });
        draft.record.warm = section(&crate::entry::warm::WarmSection {
            key: warm.key.clone(),
            ready_at_ms: now,
            network_open: false,
            frozen: true,
        })?;
        let permit = core.store.background_permit();
        let committed = core.commit(
            &operation,
            WriterUse::Seal,
            sandbox,
            Some(draft),
            &[],
            Some(crate::engine::Intent {
                admission: None,
                exiting: Some(backend),
            }),
        );
        drop(permit);
        let entry = committed?.ok_or_else(|| EngineError::invalid("a freeze wrote no row"))?;
        let charge = core.with_book(|book| book.charge_of(&entry));
        core.stock
            .insert_frozen(sandbox, sandbox.tenant(), &warm.key, now, charge);
        crate::metrics::METRICS.warm_stock_built_total.inc();
        kp::kp_cr4(&operation);
        Ok(CreateOutcome {
            sandbox: self.view(entry),
            served_from,
            replayed: false,
        })
    }
}

/// The facts of what a start boots or restores that its row records.
struct TemplateFacts {
    identity: Option<serde_json::Value>,
    before_checkpoint: bool,
    after_restore: bool,
    agent_wire: u32,
    /// The tools image the guest runs, by digest: a guest runs one for its life, and a restored
    /// one runs that of the guest it was saved from.
    tools_image: Option<String>,
}

/// The limits a create runs under where its class sets ceilings: the create's own rates, each
/// rate it left out filled from the ceiling (per vCPU), and a refusal of a rate above one. None
/// where the class sets no rate (a managed node refuses class rates), so the create keeps its
/// own.
fn class_limits<D: Driver + 'static>(
    core: &Core<D>,
    request: &CreateRequest,
    vcpus: u32,
) -> Result<Option<SandboxLimits>> {
    let ceiling = &core.settings.classes.of(request.class).limits;
    if !ceiling.sets_a_rate() {
        return Ok(None);
    }
    capped_limits(ceiling, vcpus, &request.limits)
        .map(Some)
        .map_err(EngineError::invalid)
}

/// Refuses the limits of flows of a sandbox that `request` creates where one is above its class's
/// ceiling, or above what one sandbox can get of an egress worker: it would be promised what
/// nobody serves. A sandbox that was created before and starts here again keeps its own.
fn check_flows<D: Driver + 'static>(core: &Core<D>, request: &CreateRequest) -> Result<()> {
    let Some(asked) = request.limits.flows() else {
        return Ok(());
    };
    let class = &core.settings.classes.of(request.class).limits;
    let new = (class.new_flows_per_sec).unwrap_or(agentrun_domain::NEW_FLOWS_PER_SEC_MAX);
    let open = (class.open_flows).unwrap_or(core.settings.open_flows_max);
    for (name, asked, most) in [
        ("new_per_sec", asked.new_per_sec(), new),
        ("open", asked.open(), open),
    ] {
        if let Some(asked) = asked.filter(|asked| *asked > most) {
            return Err(EngineError::invalid(format!(
                "limits.flows.{name} {asked} is above {most}, the most on this node"
            )));
        }
    }
    Ok(())
}

/// The limits of a create that asked `asked` under the class ceiling `ceiling`, at `vcpus`: each
/// cap is the ceiling's rate times the vCPUs (at least one); an asked rate above its cap is
/// refused; each rate left out takes its cap. An asked rate keeps its bucket; a filled one takes
/// the ceiling's.
pub(crate) fn capped_limits(
    ceiling: &agentrun_node_config::ClassLimits,
    vcpus: u32,
    asked: &SandboxLimits,
) -> std::result::Result<SandboxLimits, String> {
    const MIB: u64 = 1 << 20;
    /// Bytes a second of one Mbit/s.
    const MBIT: u64 = 125_000;
    let per = u64::from(vcpus.max(1));
    let rate = |what: &str,
                asked: Option<agentrun_domain::TokenRate>,
                bytes_cap: Option<u64>,
                ops_cap: Option<u64>|
     -> std::result::Result<Option<agentrun_domain::TokenRate>, String> {
        let asked_bytes = asked.and_then(|rate| rate.bytes_per_sec());
        let asked_ops = asked.and_then(|rate| rate.operations_per_sec());
        let above = |value: Option<u64>, cap: Option<u64>| matches!((value, cap), (Some(value), Some(cap)) if value > cap);
        if above(asked_bytes, bytes_cap) || above(asked_ops, ops_cap) {
            return Err(format!(
                "limits.{what} is above the class's ceiling for {vcpus} vCPUs"
            ));
        }
        let bytes = asked_bytes.or(bytes_cap);
        let ops = asked_ops.or(ops_cap);
        if bytes.is_none() && ops.is_none() {
            return Ok(None);
        }
        let burst = asked.map_or(ceiling.burst_secs, |rate| rate.burst_secs());
        agentrun_domain::TokenRate::new(bytes, ops, burst)
            .map(Some)
            .map_err(|error| format!("limits.{what}: {error}"))
    };
    let cap = |per_vcpu: Option<u64>, unit: u64| {
        per_vcpu
            .map(|rate| {
                rate.checked_mul(unit)
                    .and_then(|rate| rate.checked_mul(per))
            })
            .map(|cap| cap.ok_or_else(|| format!("the class's rates overflow at {vcpus} vCPUs")))
            .transpose()
    };
    let disk = rate(
        "disk",
        asked.disk(),
        cap(ceiling.disk_mib_per_sec, MIB)?,
        cap(ceiling.disk_iops, 1)?,
    )?;
    let egress = rate(
        "egress",
        asked.egress(),
        cap(ceiling.egress_mbit_per_sec, MBIT)?,
        cap(ceiling.egress_packets_per_sec, 1)?,
    )?;
    Ok(SandboxLimits::new(disk, egress).with_flows(asked.flows()))
}

/// What a create's start carries beside its request.
#[derive(Clone, Copy)]
struct Started<'a> {
    attempt: &'a AttemptGuard,
    received: Instant,
    warm: Option<&'a WarmSpec>,
    options: &'a StartOptions,
}

/// The last phase of a create: the capture of a frozen warm build, else the `running` commit.
fn last_commit(warm: Option<&WarmSpec>) -> PhaseLabel {
    if warm.is_some_and(|warm| warm.frozen) {
        PhaseLabel::Capture
    } else {
        PhaseLabel::RunningCommit
    }
}

fn template_facts(template: &ResolvedTemplate) -> TemplateFacts {
    TemplateFacts {
        identity: template.identity.clone(),
        before_checkpoint: template.hooks.before_checkpoint,
        after_restore: template.hooks.after_restore,
        agent_wire: template.agent_wire,
        tools_image: Some(template.spec.tools.image.digest.to_string()),
    }
}

/// Records what the scratch disks among `mounts`, and the space of the row's disk versions,
/// charge the row beside its root.
fn charge_scratch(
    record: &mut SandboxRecord,
    mounts: &[agentrun_mounts::Declaration],
) -> Result<()> {
    let sizes = mounts
        .iter()
        .filter_map(|declaration| declaration.scratch())
        .map(|spec| spec.size_bytes);
    // The space of its disk versions stands beside the root too: what the rules name, else
    // the size of the disks that keep versions.
    let disk_mib = crate::engine::disk_mib_of(record);
    let versions = super::versioned::section_of(record)?
        .map(|kept| (kept.rules).space_bytes(kept.disks_bytes(disk_mib.saturating_mul(1 << 20))));
    let scratch_mib = agentrun_domain::beside_root_mib(sizes, versions).ok_or_else(|| {
        EngineError::invalid("the disks beside the root are larger than any volume")
    })?;
    if scratch_mib > 0 {
        record.rootfs = section(&RootfsSection {
            disk_mib,
            scratch_mib,
        })?;
    }
    Ok(())
}

/// The row of a new start.
#[allow(clippy::too_many_arguments)]
fn new_record<D: Driver + 'static>(
    core: &Core<D>,
    request: &CreateRequest,
    size: agentrun_domain::Size,
    boot: BootShape,
    disk_mib: u64,
    start: StartRecord,
    facts: &TemplateFacts,
    now_ms: i64,
    received: Instant,
) -> Result<SandboxRecord> {
    let budget_left = request.budget.saturating_sub(received.elapsed());
    let create_deadline =
        now_ms.saturating_add(i64::try_from(budget_left.as_millis()).unwrap_or(i64::MAX));
    let ttl_secs = request
        .lifecycle
        .ttl_secs
        .or((!core.settings.managed).then_some(core.settings.default_ttl_secs));
    Ok(SandboxRecord {
        tenant_id: request.sandbox_id.tenant(),
        labels: request.labels.clone(),
        metadata: request.metadata.clone(),
        created_at_ms: now_ms,
        tenancy: Tenancy::BIRTH,
        execution_id: Some(ExecutionId::new_v7()),
        execution_generation: ExecutionGeneration::FIRST,
        boot_shape: boot,
        size,
        start,
        memory_base: None,
        lifecycle: LifecycleRecord {
            ttl_secs,
            on_expiry: request.lifecycle.on_expiry,
            expiry_pause_kind: request.lifecycle.expiry_pause_kind.clone(),
            auto_resume: request.lifecycle.auto_resume,
            idle_timeout_secs: request.lifecycle.idle_timeout_secs,
        },
        deadline_ms: create_deadline,
        archive_target: None,
        archive_after_secs: None,
        replica_period_secs: None,
        diagnostics: None,
        early_kill: None,
        idle_reclaim: None,
        network: None,
        mounts: None,
        toolkits: None,
        exports: None,
        snapshot: None,
        warm: None,
        hooks: None,
        application: None,
        environment: None,
        runs_again: false,
        backend_id: None,
        display: false,
        end_reason: None,
        ended_here: None,
        commit_may_land: false,
        end_owed: None,
        served_from: None,
        timing: None,
        template_identity: facts.identity.clone().and_then(Section::new),
        agent_wire: facts.agent_wire,
        create_digest: Some(request.digest),
        memory: None,
        boot: None,
        remote_memory: None,
        rootfs: section(&RootfsSection {
            disk_mib,
            scratch_mib: 0,
        })?,
        rootfs_attachment: None,
        fs_attachments: None,
        scratch: None,
        live_fs: None,
        envd: None,
        placement_phase: None,
        before_checkpoint: facts.before_checkpoint,
        after_restore: facts.after_restore,
        after_restore_owed: false,
        cpu_template: core.cpu_templates.pinned.to_string(),
        tools_image: facts.tools_image.clone(),
        vcpus_max: boot.resizable().then_some(boot.vcpus_max()),
        mem_resize: boot.mem_resize(),
        class: Some(request.class),
        limits: (request.limits != SandboxLimits::UNLIMITED).then_some(request.limits),
        role: None,
        disk_versions: None,
    })
}

/// The checkpoint record of an artifact the node holds.
pub(crate) fn load_checkpoint<D: Driver + 'static>(
    core: &Core<D>,
    artifact_id: &ArtifactId,
) -> Result<CheckpointRecord> {
    let row = core
        .store
        .node()
        .read(|view| view.artifact(artifact_id))
        .context(StoreSnafu)?
        .ok_or_else(|| EngineError::ArtifactUnavailable {
            what: format!("checkpoint {artifact_id} is not held here"),
            location: snafu::location!(),
        })?;
    checkpoint_of_row(&row)
}

/// The checkpoint record an artifact row holds.
pub(crate) fn checkpoint_of_row(
    row: &agentrun_node_store::ArtifactRow,
) -> Result<CheckpointRecord> {
    let value: serde_json::Value = row.body.decode("artifacts").context(StoreSnafu)?;
    let section = Section::new(value).ok_or_else(|| EngineError::ArtifactUnavailable {
        what: format!("checkpoint {} records nothing", row.artifact_id),
        location: snafu::location!(),
    })?;
    decode(&section, "a checkpoint record")
}

/// The answer of a start of `sandbox` whose time is over before its guest's hook could run.
pub(crate) fn out_of_time(sandbox: agentrun_identity::SandboxId) -> EngineError {
    EngineError::BudgetExhausted {
        what: format!("no time is left for the hook of {sandbox}"),
        location: snafu::location!(),
    }
}

/// The guest target of a started VM.
pub(crate) fn target_of<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    live: &LiveVm<D::Vm>,
) -> Option<GuestTarget> {
    core.target(entry, live.backend_id, live.generation)
}

/// The answer of a create whose VM may run, whatever ended it: no other node may start it.
fn in_doubt(sandbox: agentrun_identity::SandboxId, error: &EngineError) -> EngineError {
    AmbiguousSnafu {
        what: format!("the create of {sandbox}, whose VM did not end after: {error}"),
        create: true,
    }
    .build()
}

/// The typed refusal of mounts. It names a provider only where the node does not serve it to
/// anyone, or has no room at it: placement keeps every create of that provider away.
pub(crate) fn mount_refusal(
    sandbox: agentrun_identity::SandboxId,
    refusal: MountRefusal,
) -> EngineError {
    match refusal {
        MountRefusal::NotCapturable { reason } => {
            crate::error::NotCapturableSnafu { sandbox, reason }.build()
        }
        MountRefusal::NoRoom { provider, reason } => EngineError::refused(
            Refusal::capacity(format!("a live mount's provider has no room: {reason}"))
                .with_subject(RefusalSubject::MountProvider(provider)),
        ),
        MountRefusal::Infeasible { provider, reason } => {
            let refusal = Refusal::new(
                RefusalCode::NodeInfeasible,
                format!("the mounts cannot be served here: {reason}"),
            );
            EngineError::refused(match provider {
                Some(provider) => refusal.with_subject(RefusalSubject::MountProvider(provider)),
                None => refusal,
            })
        }
        MountRefusal::Invalid { reason } => EngineError::invalid(reason),
        MountRefusal::Failed(error) => EngineError::Subsystem {
            subsystem: "mount plane",
            what: "admit live mounts",
            error,
            location: snafu::location!(),
        },
    }
}

fn millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Hands a boot's hooks to its guest under `<op>:hooks`, before the deadline.
pub(crate) fn set_hooks<D: Driver + 'static>(
    core: &Core<D>,
    target: &crate::subsystems::GuestTarget,
    operation: OperationId,
    hooks: &agentrun_guest_wire::operations::SetHooksRequest,
    deadline: Instant,
) -> Result<()> {
    let bound = deadline.saturating_duration_since(Instant::now());
    core.guest
        .set_hooks(target, &format!("{operation}:hooks"), hooks, bound)
        .map_err(|error| guest_failure(target.sandbox_id, error))
}

/// Launches a boot's application and waits for its readiness check: the probe every period,
/// within the readiness timeout and the start's deadline. An application that did not launch, or
/// that ended before its probe passed, fails the start then; one whose probe does not pass in
/// time fails it at the timeout.
pub(crate) fn start_application<D: Driver + 'static>(
    core: &Core<D>,
    target: &crate::subsystems::GuestTarget,
    operation: OperationId,
    application: &agentrun_guest_wire::operations::StartApplicationRequest,
    patience: Patience<'_>,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    patience.check(sandbox)?;
    let bound = patience.until.saturating_duration_since(Instant::now());
    let launched = core
        .guest
        .start_application(
            target,
            &format!("{operation}:start-application"),
            application,
            bound,
        )
        .map_err(|error| guest_failure(sandbox, error))?;
    if launched.phase == "failed" {
        return Err(EngineError::StartFailed {
            sandbox,
            reason: format!(
                "the application did not launch: {}",
                launched.failure.unwrap_or_default()
            ),
            output: launched.last_output,
            location: snafu::location!(),
        });
    }
    wait_ready(core, target, application, patience)
}

/// The first look at whether an application still runs, after a probe that did not pass; each
/// further one of the same period comes after twice the time.
const FIRST_LOOK: Duration = Duration::from_millis(50);
/// The longest between two such looks.
const LONGEST_LOOK: Duration = Duration::from_secs(1);

/// Waits for the readiness check of the guest's application: the probe every period, within the
/// readiness timeout and what `patience` allows, whose flag follows the guest's VMM. A probe that
/// does not pass in time fails the start, and so does an application or a VMM that ended
/// meanwhile, at once: nothing answers its probe again.
pub(crate) fn wait_ready<D: Driver + 'static>(
    core: &Core<D>,
    target: &crate::subsystems::GuestTarget,
    application: &agentrun_guest_wire::operations::StartApplicationRequest,
    patience: Patience<'_>,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let deadline = patience.until;
    let readiness = &application.readiness;
    let period = Duration::from_millis(u64::from(readiness.period_ms.max(1)));
    let timeout = Instant::now() + Duration::from_millis(u64::from(readiness.timeout_ms));
    let until = deadline.min(timeout);
    let mut last = "was not tried";
    loop {
        patience.check_guest(sandbox)?;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            // The start's own time is no fault of the application.
            if deadline < timeout {
                return Err(EngineError::BudgetExhausted {
                    what: format!("the application's last readiness check {last}"),
                    location: snafu::location!(),
                });
            }
            return Err(EngineError::StartFailed {
                sandbox,
                reason: format!("its readiness check did not pass in time: the last one {last}"),
                output: None,
                location: snafu::location!(),
            });
        }
        match core
            .guest
            .probe_application(target, application, left.min(READINESS_CHECK_BOUND))
        {
            Ok(true) => return Ok(()),
            Ok(false) => last = "did not pass",
            Err(crate::subsystems::GuestError::Unanswered { .. }) => last = "was not answered",
            Err(error) => return Err(guest_failure(sandbox, error)),
        }
        let next = until.min(Instant::now() + period);
        let mut look = FIRST_LOOK;
        loop {
            patience.check_guest(sandbox)?;
            still_runs(core, target, until)?;
            let left = next.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(look.min(left));
            look = (look * 2).min(LONGEST_LOOK);
        }
    }
}

/// Fails the start of an application that ended. A guest that does not answer is asked again.
fn still_runs<D: Driver + 'static>(
    core: &Core<D>,
    target: &crate::subsystems::GuestTarget,
    until: Instant,
) -> Result<()> {
    let bound = until
        .saturating_duration_since(Instant::now())
        .min(READINESS_CHECK_BOUND);
    if bound.is_zero() {
        return Ok(());
    }
    match core.guest.application(target, bound) {
        Ok(application) if application.phase == "failed" => Err(EngineError::StartFailed {
            sandbox: target.sandbox_id,
            reason: application.failure.unwrap_or_default(),
            output: application.last_output,
            location: snafu::location!(),
        }),
        _ => Ok(()),
    }
}

/// The memory chain the served closure in `directory` names, where it names one.
pub(crate) fn served_chain(
    directory: &std::path::Path,
) -> Option<agentrun_identity::ChainIdentity> {
    let closure = crate::subsystems::ServedClosure::read(directory).ok()??;
    let chain = closure.memory?;
    Some(agentrun_identity::ChainIdentity::from_bytes(
        *chain.document.as_bytes(),
    ))
}

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;

/// The guest's mount of each scratch disk of a boot: the device of the drive its data disk took
/// in `laid` (after the template's `template_disks`), its filesystem, and the owner and mode of
/// its fresh root.
pub(crate) fn scratch_mounts(
    laid: &VmDescription,
    template_disks: usize,
    scratch: &[agentrun_mounts::GuestScratch],
    generation: u64,
) -> Vec<agentrun_guest_wire::operations::MountBlockRequest> {
    use agentrun_guest_wire::operations::{BlockFilesystem, BlockRoot, MountBlockRequest};
    let layout = laid.layout();
    scratch
        .iter()
        .filter_map(|disk| {
            let position = template_disks + disk.data_disk;
            let drive = layout
                .drives()
                .iter()
                .find(|slot| slot.role == agentrun_vmm_ir::DriveRole::DataDisk { position })?;
            let root = (disk.owner.is_some() || disk.mode.is_some()).then(|| BlockRoot {
                owner: disk.owner.as_ref().map(|owner| owner.as_str().to_owned()),
                mode: disk.mode.map(|mode| u32::from(mode.bits())),
            });
            Some(MountBlockRequest {
                generation,
                name: disk.name.to_string(),
                device: drive.guest_path(),
                guest_path: disk.guest_path.as_str().to_owned(),
                fs: match disk.fs {
                    agentrun_mounts::declaration::ScratchFs::Ext4 => BlockFilesystem::Ext4,
                    agentrun_mounts::declaration::ScratchFs::Xfs => BlockFilesystem::Xfs,
                },
                root,
            })
        })
        .collect()
}
