//! Warm stock on the node: the build, the take with its fixed order, the probe, the warm kill,
//! the refill of the node's own profiles, and the index rebuilt at a restart.
//!
//! Stock is an ordinary sandbox of its tenant, built by the create's own steps with egress
//! withheld, probed once when its application is up and committed `warm` with no deadline. A
//! take moves it from idle to taken in the index, then under the sandbox's lock opens its
//! egress, runs the `after_restore` hook it owes, and commits `running` with the take's operation
//! in one write: before that write nothing of the stock changed; after it, the sandbox is the
//! caller's. A take of running stock needs no capacity admission and works at any pressure.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::SandboxClass;
use agentrun_error::{BoxError, Disposition};
use agentrun_identity::{
    BackendId, ExecutionId, InstanceId, OperationId, SandboxId, TenantId, Uuid,
};
use agentrun_launch::{GateEntry, Refusal, StartKind as PlanStart};
use agentrun_node_store::{
    LifecycleRecord, NodeState, OperationDraft, OperationKind, OperationPhase, SandboxEntry,
    ServedFrom, WriterUse,
};
use agentrun_vmm_driver::Driver;
use ahash::AHashSet;
use serde::{Deserialize, Serialize};
use snafu::{IntoError, ResultExt};

use crate::engine::{
    Access, Core, Engine, ErrorRecord, OperationRequest, Pick, RestorePlace, StartGuard,
    StockClaim, advance, applied, begin, decode, failed, next_generation, replay, section, timing,
};
use crate::entry::admit::{
    admission_of, await_served, close_admission, network_section, open_admission,
};
use crate::entry::resume::settle_failed_restore;
use crate::entry::{
    CreateOutcome, CreateRequest, EndRecord, LifecyclePolicy, StartOptions, end_run, end_run_as,
    running_deadline,
};
use crate::error::{EngineError, Result, StaleInstanceSnafu, StoreSnafu, TakeFailedSnafu};
use crate::guest_settings::GuestSettings;
use crate::kp;
use crate::metrics::{METRICS, NoWarmReason, OperationLabel, PhaseLabel, Timeline};
use crate::restore::{RestoreFailure, RestoreInput, describe, guest_failure, restore_vm};
use crate::subsystems::{CancelFlag, EnvironmentMode, MountRefusal, MountedLive};

/// How a take failed once it picked its stock.
enum TakeFailure {
    /// The stock goes back to the index, idle: a capacity failure.
    GiveBack(EngineError),
    /// The stock goes back to the index, idle: the take's live mounts found no room.
    NoRoom(EngineError),
    /// The taken sandbox is destroyed.
    Destroy(EngineError),
    /// The row was settled where it stands (quarantined): the index forgets it.
    Settled(EngineError),
}

/// The answer to a take whose stock is gone with it.
fn take_failed(sandbox: SandboxId, ended: bool, error: EngineError) -> EngineError {
    TakeFailedSnafu { sandbox, ended }.into_error(BoxError::new(error))
}

/// Counts a take that found no warm stock to serve it.
fn no_warm(reason: NoWarmReason) {
    METRICS.warm_no_warm_total.with(reason).inc();
}

/// Gives a take's stock back to the index, idle, its live mounts released: the take found no
/// room or no capacity for it.
fn give_stock_back<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    reason: NoWarmReason,
    error: EngineError,
) -> EngineError {
    no_warm(reason);
    if let Err(release) = core.mounts.release(sandbox) {
        tracing::warn!(%sandbox, %release, "a given-back take's mounts were not released");
    }
    core.stock.unclaim(&sandbox);
    error
}

/// The configuration intent that a take records before it changes what the guest runs under: its
/// environment, and with it its application where the take restarts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TakeIntent {
    take: OperationId,
}

/// Whether a row is prepared frozen stock: paused on its local checkpoint, frozen.
pub(crate) fn is_frozen_stock(entry: &SandboxEntry) -> bool {
    entry.state == NodeState::Paused
        && entry.take_operation_id.is_none()
        && entry.record.snapshot.is_some()
        && warm_section(entry).is_some_and(|warm| warm.frozen)
}

/// The stock key of a row of stock not yet taken; none for any other row.
pub(crate) fn stock_key(entry: &SandboxEntry) -> Option<String> {
    if entry.take_operation_id.is_some() {
        return None;
    }
    warm_section(entry)
        .map(|warm| warm.key)
        .filter(|key| !key.is_empty())
}

/// Whether a row is stock no take has handed to a caller yet: building, idle or frozen. It is
/// its tenant's sandbox, and no listing or read of the tenant's shows it.
pub fn is_stock(entry: &SandboxEntry) -> bool {
    stock_key(entry).is_some()
}

/// The `warm` section of a row, where it names one.
fn warm_section(entry: &SandboxEntry) -> Option<WarmSection> {
    let section = entry.record.warm.as_ref()?;
    decode::<WarmSection>(section, "a warm section").ok()
}

/// The class a restore of stock reserves host memory as: its checkpoint's.
fn request_class<D: Driver + 'static>(core: &Core<D>, directory: &std::path::Path) -> SandboxClass {
    describe(core, directory).map_or(SandboxClass::LatencySensitive, |saved| {
        saved.spec().priority
    })
}

/// The warm specification of a build of stock, booted or restored: a key, no request mount, and
/// never resizable. Frozen stock never opens its egress; a take does.
fn stock_spec(
    create: &CreateRequest,
    build: StockBuild,
    options: &StartOptions,
) -> Result<WarmSpec> {
    if build.key.is_empty() {
        return Err(EngineError::invalid("a warm key is not empty"));
    }
    if !options.mounts.is_empty() {
        return Err(EngineError::invalid("stock is built with no request mount"));
    }
    if create.vcpus_resize.is_some() || create.mem_resize.is_some() {
        return Err(EngineError::invalid("stock is never resizable"));
    }
    Ok(WarmSpec {
        key: build.key,
        network_open: build.network_open && !build.frozen,
        frozen: build.frozen,
    })
}

/// The most picks a take makes before it answers `no_warm`.
const MOST_PICKS: usize = 3;

/// What a build of stock carries beside its create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WarmSpec {
    pub key: String,
    pub network_open: bool,
    /// A frozen build: the stock is captured into a local checkpoint before it enters the index.
    pub frozen: bool,
}

/// The `warm` section of a row of stock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WarmSection {
    pub key: String,
    pub ready_at_ms: i64,
    #[serde(default)]
    pub network_open: bool,
    #[serde(default)]
    pub frozen: bool,
}

/// A build of warm stock: an ordinary create under a warm key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarmBuildRequest {
    /// The create: its sandbox, source, shape, class and limits; its labels and lifecycle are
    /// the take's to bind.
    pub create: CreateRequest,
    /// The warm key.
    pub key: String,
    /// The stock runs under its network with egress open.
    pub network_open: bool,
}

/// A take of warm stock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeRequest {
    /// The take's operation: a replay answers the sandbox it took.
    pub operation_id: OperationId,
    /// The incarnation the take targets.
    pub target_instance: Option<InstanceId>,
    /// The tenant.
    pub tenant: TenantId,
    /// The warm key.
    pub key: String,
    /// The sandbox a redeemed ready offer holds: the take considers only it.
    pub offered: Option<SandboxId>,
    /// The caller's budget.
    pub budget: Duration,
    /// The lifecycle policy the take binds; its TTL counts from the take.
    pub lifecycle: LifecyclePolicy,
    /// The tenant's labels.
    pub labels: BTreeMap<String, String>,
    /// The tenant's metadata.
    pub metadata: BTreeMap<String, String>,
    /// Restart the template's application with the caller's environment.
    pub restart_application: bool,
}

/// What a warm kill answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarmKillOutcome {
    /// The stock ended.
    Ended,
    /// A take holds it.
    Taken,
    /// A ready offer holds it.
    HeldForOffer,
    /// A probe or another kill claims it.
    Busy,
    /// No stock of the tenant has that ID.
    NotFound,
}

/// A profile of stock the node keeps by itself: `count` running sandboxes of `key` and
/// `frozen_count` frozen ones of `frozen_key`, each built from `create`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarmProfile {
    /// The warm key of its running stock.
    pub key: String,
    /// The running stock to keep, idle and building.
    pub count: usize,
    /// The warm key of its frozen stock; unused while `frozen_count` is 0.
    pub frozen_key: String,
    /// The frozen stock to keep, idle and building.
    pub frozen_count: usize,
    /// The create each build runs; its sandbox ID is minted anew for each.
    pub create: CreateRequest,
    /// The stock runs under its network.
    pub network_open: bool,
    /// What each build binds beside its create: the network its egress is admitted under. Stock
    /// is built with no request mount.
    pub options: StartOptions,
    /// The last build of the profile that failed.
    pub last_failure: Option<WarmFailure>,
}

/// The first wait after a build of a profile's stock whose guest failed; it doubles with each
/// further one up to [`REFILL_WAIT_MAX`].
const REFILL_WAIT_FIRST: Duration = Duration::from_secs(10);

/// The longest such wait.
const REFILL_WAIT_MAX: Duration = Duration::from_secs(600);

/// The tiers of the node's own profiles whose builds wait, by tenant and warm key: a guest whose
/// application or hook fails does so again, and each try starts a VM.
#[derive(Debug, Default)]
pub(crate) struct RefillWaits(ahash::AHashMap<(TenantId, String), RefillWait>);

/// The failures of a tier in a row, and until when it waits, Unix milliseconds.
#[derive(Debug, Default)]
struct RefillWait {
    failures: u32,
    until_ms: i64,
}

impl RefillWaits {
    /// Whether a build of `key` for `tenant` still waits at `now_ms`.
    fn waits(&self, tenant: TenantId, key: &str, now_ms: i64) -> bool {
        (self.0.get(&(tenant, key.to_owned()))).is_some_and(|wait| now_ms < wait.until_ms)
    }

    /// Notes how a build of `key` for `tenant` ended at `now_ms`. One that the node refused, or
    /// whose template it does not hold, started no guest and waits for nothing.
    fn note(&mut self, tenant: TenantId, key: &str, ended: Option<&EngineError>, now_ms: i64) {
        let of = (tenant, key.to_owned());
        match ended {
            None => {
                self.0.remove(&of);
            }
            Some(
                EngineError::HookAborted { .. }
                | EngineError::StartFailed { .. }
                | EngineError::GuestNotReady { .. }
                | EngineError::BudgetExhausted { .. },
            ) => {
                let wait = self.0.entry(of).or_default();
                let doubled = REFILL_WAIT_FIRST.saturating_mul(1 << wait.failures.min(6));
                wait.failures = wait.failures.saturating_add(1);
                wait.until_ms = now_ms.saturating_add(millis(doubled.min(REFILL_WAIT_MAX)));
            }
            Some(_) => {}
        }
    }

    /// Forgets the tiers that no profile keeps any more.
    fn keep(&mut self, profiles: &[WarmProfile]) {
        self.0.retain(|(tenant, key), _| {
            profiles.iter().any(|profile| {
                profile.create.sandbox_id.tenant() == *tenant
                    && (profile.key == *key || profile.frozen_key == *key)
            })
        });
    }
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// A build of a profile's stock that failed: the refusal's code, what it said, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarmFailure {
    /// The code of the failure, as the node's internal answers spell it.
    pub code: &'static str,
    /// What the failure said.
    pub message: String,
    /// When it failed, Unix milliseconds.
    pub at_ms: i64,
}

/// What a build of stock is: its warm key, whether it runs under its network with egress open,
/// and whether it is frozen into a local checkpoint before it enters the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockBuild {
    /// The warm key.
    pub key: String,
    /// The stock runs under its network with egress open.
    pub network_open: bool,
    /// The stock is captured into a local checkpoint once its application is up.
    pub frozen: bool,
}

/// What a round of the stock probe did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmProbeReport {
    /// Guests that were asked.
    pub asked: usize,
    /// Guests that answered.
    pub answered: usize,
    /// Stock destroyed: a failed probe, or idle stock ended at high pressure.
    pub destroyed: usize,
}

impl<D: Driver + 'static> Engine<D> {
    /// Builds warm stock: the steps of a boot or a restore with egress withheld, a probe once
    /// the application is up, and the `warm` commit with no deadline. Refused `warm_ceiling` past
    /// the warm ceiling and as capacity at elevated pressure.
    pub fn build_warm(&self, request: WarmBuildRequest) -> Result<CreateOutcome> {
        if request.key.is_empty() {
            return Err(EngineError::invalid("a warm key is not empty"));
        }
        let spec = WarmSpec {
            key: request.key,
            network_open: request.network_open,
            frozen: false,
        };
        self.create_with(
            &request.create,
            Some(&spec),
            &crate::entry::StartOptions::default(),
        )
    }

    /// Builds frozen stock: the steps of a build, then a local memory checkpoint of the guest
    /// once its application is up, committed `paused` as frozen stock in one seal commit that
    /// owes the take its `after_restore` hook. It enters the index only once prepared; a restart
    /// discards an unfinished build.
    pub fn build_frozen(&self, request: WarmBuildRequest) -> Result<CreateOutcome> {
        if request.key.is_empty() {
            return Err(EngineError::invalid("a warm key is not empty"));
        }
        let spec = WarmSpec {
            key: request.key,
            network_open: false,
            frozen: true,
        };
        self.create_with(&request.create, Some(&spec), &StartOptions::default())
    }

    /// Builds stock that binds `options` beside its create: the network its egress is admitted
    /// under where the stock runs under its own. Stock is built with no request mount.
    pub fn build_warm_with(
        &self,
        request: WarmBuildRequest,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        if request.key.is_empty() {
            return Err(EngineError::invalid("a warm key is not empty"));
        }
        if !options.mounts.is_empty() {
            return Err(EngineError::invalid("stock is built with no request mount"));
        }
        let spec = WarmSpec {
            key: request.key,
            network_open: request.network_open,
            frozen: false,
        };
        self.create_with(&request.create, Some(&spec), &options)
    }

    /// Builds stock as `build` says, of a template the node holds or, where `pull` names it, of
    /// a registered template pulled first; `options` binds the network the stock's egress is
    /// admitted under (withheld but where the stock runs under its network). Frozen stock never
    /// opens its egress; a take does. Stock is built with no request mount and is never
    /// resizable.
    pub fn build_stock(
        &self,
        create: CreateRequest,
        build: StockBuild,
        pull: Option<crate::entry::TemplatePull>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        let spec = stock_spec(&create, build, &options)?;
        match pull {
            Some(pull) => self.create_pulling_as(create, pull, Some(&spec), options),
            None => self.create_with(&create, Some(&spec), &options),
        }
    }

    /// Builds stock as `build` says by a restore of the published checkpoint `remote` (a
    /// registered template's startup checkpoint): the node that holds it restores it as it lies,
    /// any other fetches its closure first. The stock owes the checkpoint's `after_restore` hook
    /// to its take. Stock is built with no request mount, and is never resizable.
    pub fn build_stock_from_published(
        &self,
        create: CreateRequest,
        build: StockBuild,
        remote: crate::RemoteCheckpoint,
        disks: Vec<crate::RemoteDisk>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        let spec = stock_spec(&create, build, &options)?;
        self.create_from_published_as(create, remote, disks, Some(&spec), options)
    }

    /// Takes warm stock, in the take's fixed order.
    pub fn take(&self, request: TakeRequest) -> Result<CreateOutcome> {
        self.take_with(request, StartOptions::default())
    }

    /// Takes warm stock, binding `options` beside the request: the request's live mounts, the
    /// network its egress is admitted under, and the environment an application restart
    /// delivers. Running stock is handed over as it runs; frozen stock is restored first.
    pub fn take_with(&self, request: TakeRequest, options: StartOptions) -> Result<CreateOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let span = tracing::debug_span!(
            target: "perf",
            "take",
            operation = %request.operation_id,
            attempts = tracing::field::Empty
        );
        let _span = span.enter();
        let mut timeline = timing::timeline(OperationLabel::WarmTake);
        let taken = self.take_timed(&request, options, &mut timeline);
        let sandbox = (taken.as_ref().ok()).map(|taken| taken.sandbox.sandbox_id());
        let (from, begun) = (request.key.as_str(), PhaseLabel::TakePick);
        timing::ended(core, timeline, sandbox, from, begun, &taken);
        taken
    }

    fn take_timed(
        &self,
        request: &TakeRequest,
        options: StartOptions,
        timeline: &mut Timeline<'_>,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        // Stock has no disk that keeps versions.
        crate::entry::versioned::check_restore(&options)?;
        // Step 1: the incarnation.
        if let Some(target) = request.target_instance
            && target != core.identity.instance()
        {
            return StaleInstanceSnafu.fail();
        }
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        let operation = request.operation_id;
        // Step 2: a take already committed answers the sandbox it took, and one that lost its
        // stock its failure; a second delivery in flight is refused, retryably.
        if let Some(entry) = self.taken_by(&operation)? {
            return Ok(CreateOutcome {
                sandbox: self.view(entry),
                served_from: ServedFrom::Warm,
                replayed: true,
            });
        }
        let Some(_take) = core.stock.begin_take(operation) else {
            return Err(EngineError::refused(Refusal::busy(
                "a delivery of the take is in flight",
                1_000,
            )));
        };
        if let Some(entry) = self.taken_by(&operation)? {
            return Ok(CreateOutcome {
                sandbox: self.view(entry),
                served_from: ServedFrom::Warm,
                replayed: true,
            });
        }
        // One that failed and lost its stock answers that again: it picks no other.
        self.not_failed(&operation)?;
        // Step 3: validation; a request no stock satisfies costs nothing.
        if request.budget.is_zero() {
            return Err(EngineError::invalid("a take's budget is above 0"));
        }
        if options.network_unreached {
            no_warm(NoWarmReason::Network);
            return Err(EngineError::NoWarm {
                stock_held: false,
                location: snafu::location!(),
            });
        }
        let deadline = Instant::now() + request.budget;
        // A take's toolkit mounts are checked and their images held before any stock moves.
        self.admit_toolkits(
            &options,
            false,
            &agentrun_domain::MountSlots::default(),
            request.budget,
        )?;
        // An application restart takes a place of the restore gate, past which it is refused
        // as capacity.
        let _restart_place = if request.restart_application && !options.place_held {
            Some(
                RestorePlace::enter(&core.restore_gate, GateEntry::Take).map_err(|refusal| {
                    no_warm(NoWarmReason::Capacity);
                    EngineError::refused(refusal)
                })?,
            )
        } else {
            None
        };
        // Step 4: idle to taken, oldest first, at most three picks.
        let mut picks = 0;
        let (entry, _lock) = loop {
            picks += 1;
            if picks > MOST_PICKS {
                no_warm(NoWarmReason::Ended);
                return Err(EngineError::NoWarm {
                    stock_held: false,
                    location: snafu::location!(),
                });
            }
            let sandbox =
                match core
                    .stock
                    .pick(request.tenant, &request.key, operation, request.offered)
                {
                    Pick::Taken(sandbox) => sandbox,
                    Pick::StockHeld => {
                        return Err(EngineError::NoWarm {
                            stock_held: true,
                            location: snafu::location!(),
                        });
                    }
                    Pick::NoWarm(reason) => {
                        no_warm(reason);
                        return Err(EngineError::NoWarm {
                            stock_held: false,
                            location: snafu::location!(),
                        });
                    }
                };
            let lock = match core.lock(sandbox, Access::Mutate) {
                Ok(lock) => lock,
                Err(error) => {
                    core.stock.unclaim(&sandbox);
                    return Err(error);
                }
            };
            match core.row(&sandbox) {
                Some(entry)
                    if entry.record.tenant_id == request.tenant
                        && ((entry.state == NodeState::Warm
                            && core.live.filed(&sandbox).is_some())
                            || is_frozen_stock(&entry)) =>
                {
                    break (entry, lock);
                }
                _ => core.stock.remove(&sandbox),
            }
        };
        // A cancel is recorded before it looks for the take, and the pick is known before the
        // record is read: one of the two sees the other.
        if self.cancelled(request.tenant, operation)? {
            core.stock.unclaim(&entry.sandbox_id);
            return Err(EngineError::Cancelled {
                sandbox: entry.sandbox_id,
                location: snafu::location!(),
            });
        }
        timeline.lap(PhaseLabel::TakePick);
        // From here the sandbox is the caller's: a failure destroys it, but for a room or a
        // capacity failure, which gives the stock back.
        let sandbox = entry.sandbox_id;
        let admitted = self.admit_take_mounts(sandbox, &request.lifecycle, &options);
        let handed = admitted.and_then(|()| match is_frozen_stock(&entry) {
            true => self.thaw_stock(&entry, request, &options, deadline, timeline),
            false => self.hand_over_stock(&entry, request, &options, deadline, timeline),
        });
        match handed {
            Ok(outcome) => {
                core.stock.remove(&sandbox);
                METRICS.warm_takes_total.inc();
                Ok(outcome)
            }
            Err(TakeFailure::GiveBack(error)) => {
                // The room its mounts took goes back before another take may claim it.
                if let Err(error) = core.mounts.release(sandbox) {
                    tracing::warn!(%sandbox, %error, "the mounts of a take that gave its stock back were not released");
                }
                Err(give_stock_back(
                    core,
                    sandbox,
                    NoWarmReason::Capacity,
                    error,
                ))
            }
            Err(TakeFailure::NoRoom(error)) => {
                Err(give_stock_back(core, sandbox, NoWarmReason::Mounts, error))
            }
            Err(TakeFailure::Destroy(error)) => {
                METRICS.warm_take_failures_total.inc();
                let current = core.row(&sandbox).unwrap_or(entry);
                let ended = self.destroy_stock(&current, &operation, "take_failed", Some(&error));
                Err(take_failed(sandbox, ended, error))
            }
            Err(TakeFailure::Settled(error)) => {
                METRICS.warm_take_failures_total.inc();
                core.stock.remove(&sandbox);
                Err(take_failed(sandbox, false, error))
            }
        }
    }

    /// Step 5 for live mounts: each provider's room taken, before the stock moves. A take that
    /// finds none gives the stock back as it was.
    fn admit_take_mounts(
        &self,
        sandbox: SandboxId,
        lifecycle: &LifecyclePolicy,
        options: &StartOptions,
    ) -> std::result::Result<(), TakeFailure> {
        if options.mounts.is_empty() {
            return Ok(());
        }
        let admitted = self.core.mounts.admit_live(
            sandbox,
            agentrun_mounts::StartKind::Take,
            &options.mounts,
            lifecycle.unattended(options.replica_period_secs),
        );
        admitted.map_err(|refusal| match refusal {
            MountRefusal::Failed(error) => TakeFailure::Destroy(Core::<D>::subsystem(
                "mount plane",
                "admit a take's live mounts",
                error,
            )),
            MountRefusal::NotCapturable { reason } => {
                TakeFailure::NoRoom(crate::error::NotCapturableSnafu { sandbox, reason }.build())
            }
            refusal => TakeFailure::NoRoom(EngineError::refused(Refusal::capacity(format!(
                "a take's live mounts: {refusal}"
            )))),
        })
    }

    /// The admitted live mounts' servers acquired, for the run at `generation`.
    fn take_mounts(
        &self,
        entry: &SandboxEntry,
        operation: OperationId,
        options: &StartOptions,
        generation: agentrun_identity::ExecutionGeneration,
    ) -> Result<MountedLive> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if options.mounts.is_empty() {
            return Ok(MountedLive::default());
        }
        core.mounts
            .set_up_live(sandbox, operation, entry.record.tenancy, generation)
            .map_err(|error| {
                Core::<D>::subsystem("mount plane", "set up a take's live mounts", error)
            })
    }

    /// Step 5 for the network: the admission of the stock kept, where it is open under the
    /// take's own digest with no live mount and no toolkit; otherwise it is closed, and the
    /// take's network opens another.
    fn admit_take(
        &self,
        sandbox: SandboxId,
        operation: &OperationId,
        options: &StartOptions,
        mounted: &MountedLive,
        generation: agentrun_identity::ExecutionGeneration,
    ) -> Result<()> {
        let core = &self.core;
        let kept = admission_of(core, &sandbox)?
            .filter(|(phase, _, _, run)| {
                *phase == agentrun_net::AdmissionPhase::Open && *run == generation.0
            })
            .map(|(_, _, digest, _)| digest);
        let wanted = options.network.as_ref();
        let keep = mounted.forwards.is_empty()
            && options.toolkits.is_empty()
            && kept.is_some()
            && kept.as_deref() == wanted.map(|binding| binding.policy_digest.as_str());
        if keep {
            return Ok(());
        }
        // A cut refused leaves it closing: the open below refuses over it.
        close_admission(core, operation, sandbox)?;
        let Some(binding) = wanted else {
            return Ok(());
        };
        open_admission(
            core,
            operation,
            sandbox,
            generation.0,
            binding,
            &mounted.forwards,
            options.toolkits.table().as_deref(),
        )
        .map(drop)
    }

    /// Steps 5 and 6 under the sandbox's lock, the VM running and its network admitted: egress
    /// opened, the guest's live mounts, its memory guard, and then what this take alone may
    /// see, whose intent is recorded first: the caller's environment, the owed `after_restore`
    /// hook, and a restart of the application where the take asks for one.
    fn bind_take(
        &self,
        entry: &Arc<SandboxEntry>,
        request: &TakeRequest,
        options: &StartOptions,
        mounted: &MountedLive,
        deadline: Instant,
        how: TakenStock,
    ) -> std::result::Result<Arc<SandboxEntry>, TakeFailure> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = request.operation_id;
        let destroy = TakeFailure::Destroy;
        core.network.open_egress(sandbox).map_err(|error| {
            TakeFailure::Destroy(Core::<D>::subsystem(
                "network",
                "open a take's egress",
                error,
            ))
        })?;
        let Some((backend, generation)) = core.live.filed(&sandbox) else {
            return Err(destroy(EngineError::WarmNotReady {
                sandbox,
                reason: "the node holds no handle of its VM".to_owned(),
                location: snafu::location!(),
            }));
        };
        let Some(target) = core.target(entry, backend, generation) else {
            return Err(destroy(EngineError::invalid("stock names no execution")));
        };
        let toolkit_mounts = options.toolkits.guest_mounts();
        // What the guest mounts through its network's listeners waits for them.
        let exports = !options.toolkits.exports.is_empty();
        if !mounted.guest.is_empty() || !toolkit_mounts.is_empty() || exports {
            await_served(core, &operation, sandbox, deadline).map_err(destroy)?;
        }
        if !mounted.guest.is_empty() {
            core.guest
                .mount_live(&target, &mounted.guest, deadline)
                .map_err(|error| destroy(guest_failure(sandbox, error)))?;
            core.mounts.activate(sandbox).map_err(|error| {
                destroy(Core::<D>::subsystem(
                    "mount plane",
                    "activate a take's live mounts",
                    error,
                ))
            })?;
        }
        // The toolkit mounts after the live mounts, then the export path.
        if !toolkit_mounts.is_empty() {
            core.guest
                .mount_toolkits(
                    &target,
                    crate::entry::toolkits::EXPORT_PORT,
                    &toolkit_mounts,
                    deadline,
                )
                .map_err(|error| destroy(guest_failure(sandbox, error)))?;
        }
        let key = operation.to_string();
        crate::entry::exports::place(core, &target, &options.toolkits, &key, true, deadline)
            .map_err(destroy)?;
        // A take that names the memory guard tells the guest, which stock built with the
        // guest's default.
        if let Some(early_kill) = options.early_kill {
            let bound = deadline.saturating_duration_since(Instant::now());
            core.guest
                .set_memory_guard(&target, early_kill, bound)
                .map_err(|error| destroy(guest_failure(sandbox, error)))?;
        }
        // Stock was told never, or nothing, at its own start: a take that asks nothing says
        // nothing. Stock that the take restored was told by the restore.
        if let Some(ask) = options.idle_reclaim
            && how == TakenStock::Ran
        {
            let bound = deadline.saturating_duration_since(Instant::now());
            core.guest
                .tell_settings(&target, GuestSettings::of_take(ask), bound)
                .map_err(|error| destroy(guest_failure(sandbox, error)))?;
        }
        // Step 6: the owed `after_restore` hook, under the caller's environment.
        let said = core.live.with(&sandbox, |live| live.hooks).flatten();
        let owes =
            entry.record.after_restore_owed && crate::engine::holds_after_restore(said, true);
        let delivers = !options.environment.is_empty();
        if !owes && !delivers && !request.restart_application {
            return Ok(Arc::clone(entry));
        }
        // The configuration intent first: a restart finds stock with an unfinished intent and
        // discards it, for its guest may hold what another take must not see, or have run the
        // hook that it runs once.
        let mut intent = entry.to_draft();
        intent.updated_at_ms = core.now_ms();
        intent.record.application = section(&TakeIntent { take: operation }).map_err(destroy)?;
        let intended = core
            .commit(
                &operation,
                WriterUse::Step,
                sandbox,
                Some(intent),
                &[],
                None,
            )
            .map_err(destroy)?
            .ok_or_else(|| destroy(EngineError::invalid("a take's intent wrote no row")))?;
        // An application that is not replaced goes on as it is, as after a restore of a
        // checkpoint: what starts from now on, the hook first, sees the caller's variables over
        // those the stock runs under. One that is replaced takes them with its restart, so they
        // are delivered before only where a hook is to see them.
        let mut held = None;
        if owes || !request.restart_application {
            held = crate::entry::environment::deliver_start(
                core,
                &target,
                operation,
                EnvironmentMode::Merge,
                &options.environment,
                deadline,
            )
            .map_err(destroy)?
            .map(|delivered| delivered.entries);
        }
        if owes {
            let bound = crate::restore::hook_wait(core.settings.take_hook_bound, deadline)
                .ok_or_else(|| destroy(super::create::out_of_time(sandbox)))?;
            let cut = || core.haste.cuts(&sandbox);
            crate::restore::run_after_restore(core, &target, &operation, bound, &cut).map_err(
                |reason| {
                    destroy(EngineError::WarmNotReady {
                        sandbox,
                        reason,
                        location: snafu::location!(),
                    })
                },
            )?;
        }
        if request.restart_application {
            self.restart_with(&intended, request, options, &target, deadline)
                .map_err(destroy)?;
            held = None;
        } else if !delivers {
            return Ok(intended);
        }
        // The stock's ready SDK daemon takes the caller's environment as the guest now holds it.
        // Stock with no ready daemon asks its guest nothing more: one not ready is replaced
        // with the map the guest then holds.
        if !crate::envd::EnvdRun::of(&intended.record).is_some_and(|run| run.is_ready()) {
            return Ok(intended);
        }
        let held = match held {
            Some(entries) => Ok(entries),
            None => core
                .guest
                .set_environment(
                    &target,
                    &format!("{operation}:envd:defaults"),
                    &crate::subsystems::EnvironmentDelivery::read(),
                    deadline,
                )
                .map(|held| held.entries),
        };
        let taken = match held {
            Ok(entries) => crate::envd::deliver_defaults(
                core.guest.as_ref(),
                &target,
                &intended.record,
                &entries,
                deadline,
            ),
            Err(error) => crate::envd::Delivery::Refused(Box::new(EngineError::invalid(format!(
                "the guest's variables were not read: {error}"
            )))),
        };
        let crate::envd::Delivery::Refused(error) = taken else {
            return Ok(intended);
        };
        // A daemon that did not take it is replaced once the take runs, initialized with the map
        // the guest holds; its route stays closed until then.
        tracing::warn!(%sandbox, %error, "a take's SDK daemon did not take the caller's environment: it is replaced");
        let Some(closed) = crate::envd::closed_run(&intended.record) else {
            return Ok(intended);
        };
        let mut draft = intended.to_draft();
        draft.updated_at_ms = core.now_ms();
        closed.write(&mut draft.record).map_err(destroy)?;
        core.commit(&operation, WriterUse::Step, sandbox, Some(draft), &[], None)
            .map_err(destroy)?
            .ok_or_else(|| {
                destroy(EngineError::invalid(
                    "a take's closed SDK route wrote no row",
                ))
            })
    }

    /// Restarts the application of taken stock under the caller's environment over the map that the
    /// stock was booted under (its start's own, which its boot record holds): what a boot of the
    /// template delivers such a create.
    fn restart_with(
        &self,
        entry: &SandboxEntry,
        request: &TakeRequest,
        options: &StartOptions,
        target: &crate::subsystems::GuestTarget,
        deadline: Instant,
    ) -> Result<()> {
        let mut environment = crate::entry::disk_pause::BootRecord::of(&entry.record)?
            .and_then(|boot| boot.environment)
            .unwrap_or_default();
        environment.extend(options.environment.clone());
        let key = format!("{}:application", request.operation_id);
        (self.core.guest)
            .restart_application(target, &key, &environment, deadline)
            .map(drop)
            .map_err(|error| EngineError::WarmNotReady {
                sandbox: entry.sandbox_id,
                reason: format!("its application did not restart: {error}"),
                location: snafu::location!(),
            })
    }

    /// Step 7: `running` and the take's operation in one write; the run binds the take's labels,
    /// lifecycle, network and a TTL counted from the take. A take whose time is over is not
    /// written: whoever asked stopped looking for what it took, so nobody would own the run.
    fn commit_take(
        &self,
        entry: &Arc<SandboxEntry>,
        request: &TakeRequest,
        options: &StartOptions,
        restored: Option<(&OperationDraft, agentrun_identity::ExecutionId, BackendId)>,
        deadline: Instant,
    ) -> std::result::Result<CreateOutcome, TakeFailure> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if Instant::now() > deadline {
            return Err(TakeFailure::Destroy(EngineError::BudgetExhausted {
                what: "the take was ready after its time".to_owned(),
                location: snafu::location!(),
            }));
        }
        let operation = request.operation_id;
        let now = core.now_ms();
        let mut draft = entry.to_draft();
        draft.state = NodeState::Running;
        draft.updated_at_ms = now;
        draft.take_operation_id = Some(operation);
        draft.record.created_at_ms = now;
        draft.record.labels = request.labels.clone();
        draft.record.metadata = request.metadata.clone();
        let ttl_secs = request
            .lifecycle
            .ttl_secs
            .or((!core.settings.managed).then_some(core.settings.default_ttl_secs));
        draft.record.lifecycle = LifecycleRecord {
            ttl_secs,
            on_expiry: request.lifecycle.on_expiry,
            expiry_pause_kind: request.lifecycle.expiry_pause_kind.clone(),
            auto_resume: request.lifecycle.auto_resume,
            idle_timeout_secs: request.lifecycle.idle_timeout_secs,
        };
        draft.record.deadline_ms = running_deadline(core, ttl_secs, now);
        draft.record.after_restore_owed = false;
        // Stock that this take restored said which hooks it holds.
        core.live
            .with(&sandbox, |live| live.note_hooks(&mut draft.record));
        draft.record.application = None;
        // The take's environment is the guest's own: a pause of the disks alone reads it.
        if let Some(mut boot) =
            crate::entry::disk_pause::BootRecord::of(&draft.record).map_err(TakeFailure::Destroy)?
        {
            boot.environment = None;
            boot.write(&mut draft.record)
                .map_err(TakeFailure::Destroy)?;
        }
        draft.record.served_from = Some(ServedFrom::Warm);
        // A take's memory is the stock's: no handoff round lies over it until a capture.
        crate::entry::memory_start::MemoryStart::warm()
            .write(&mut draft.record)
            .map_err(TakeFailure::Destroy)?;
        draft.record.network =
            network_section(options.network.as_ref()).map_err(TakeFailure::Destroy)?;
        draft.record.mounts =
            super::slots::mounts_section(&options.mounts).map_err(TakeFailure::Destroy)?;
        let (toolkits, exports) =
            super::toolkits::sections_of(&options.toolkits).map_err(TakeFailure::Destroy)?;
        draft.record.toolkits = toolkits;
        draft.record.exports = exports;
        bind_protection(core, &mut draft.record, options);
        let mut records = Vec::new();
        if let Some((journal, execution, backend)) = restored {
            draft.record.execution_id = Some(execution);
            draft.record.backend_id = Some(backend);
            draft.record.display = core.shows_display(backend);
            draft.record.end_reason = None;
            records.push(applied(
                journal,
                Some(serde_json::json!({ "execution_id": execution.to_string() })),
                now,
            ));
        }
        kp::kp_t1(&operation);
        let committed = core
            .commit(
                &operation,
                WriterUse::Step,
                sandbox,
                Some(draft),
                &records,
                None,
            )
            .map_err(TakeFailure::Destroy)?
            .ok_or_else(|| {
                TakeFailure::Destroy(EngineError::invalid("a take's commit wrote no row"))
            })?;
        kp::kp_t2(&operation);
        if let Some((_, _, backend)) = restored {
            core.live.with_launch(&backend, |launch| {
                if let Some(reservation) = &launch.reservation {
                    core.host_memory.guest_ready(reservation);
                }
            });
        }
        // The stock's SDK daemon, ready since its build, is watched from the take on.
        crate::envd::after_running(core, &committed, None);
        Ok(CreateOutcome {
            sandbox: self.view(committed),
            served_from: ServedFrom::Warm,
            replayed: false,
        })
    }

    /// Steps 5 to 7 of a take of running stock, under the sandbox's lock.
    fn hand_over_stock(
        &self,
        entry: &Arc<SandboxEntry>,
        request: &TakeRequest,
        options: &StartOptions,
        deadline: Instant,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<CreateOutcome, TakeFailure> {
        let generation = entry.record.execution_generation;
        let (sandbox, operation) = (entry.sandbox_id, request.operation_id);
        let mounted = self
            .take_mounts(entry, operation, options, generation)
            .map_err(TakeFailure::Destroy)?;
        self.admit_take(sandbox, &operation, options, &mounted, generation)
            .map_err(TakeFailure::Destroy)?;
        timeline.lap(PhaseLabel::Mount);
        let ran = TakenStock::Ran;
        let bound = self.bind_take(entry, request, options, &mounted, deadline, ran)?;
        timeline.lap(PhaseLabel::CreateGuestSetup);
        let committed = self.commit_take(&bound, request, options, None, deadline);
        timeline.lap(PhaseLabel::RunningCommit);
        committed
    }

    /// A take of frozen stock: the stock's checkpoint restored under the restore gate, the
    /// take's operation journaled with the `resuming` commit before a VM starts, then the steps
    /// of a take of running stock. A capacity refusal gives the stock back; a restore that
    /// proves no VM runs leaves the checkpoint available; one in doubt quarantines the row.
    fn thaw_stock(
        &self,
        entry: &Arc<SandboxEntry>,
        request: &TakeRequest,
        options: &StartOptions,
        deadline: Instant,
        timeline: &mut Timeline<'_>,
    ) -> std::result::Result<CreateOutcome, TakeFailure> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = request.operation_id;
        let give_back = TakeFailure::GiveBack;
        let Some(snapshot) = entry.record.snapshot.clone() else {
            return Err(TakeFailure::Destroy(EngineError::WarmNotReady {
                sandbox,
                reason: "frozen stock names no checkpoint".to_owned(),
                location: snafu::location!(),
            }));
        };
        let directory = std::path::PathBuf::from(&snapshot.directory);
        let _place = (!options.place_held)
            .then(|| RestorePlace::enter(&core.restore_gate, GateEntry::Take))
            .transpose()
            .map_err(|refusal| give_back(EngineError::refused(refusal)))?;
        // The refills make way for a take that starts a VM.
        let _hot = crate::entry::HotWork::begin(core);
        let generation = next_generation(entry.record.execution_generation).map_err(give_back)?;
        let journal = begin(
            operation,
            sandbox,
            &OperationRequest::Resume {
                artifact_id: snapshot.artifact_id,
                generation: generation.0,
                restart_application: false,
            },
            None,
        )
        .map_err(give_back)?;
        let size = entry.record.size;
        let mut guard = StartGuard::new(core);
        guard.hold_lease(
            core.plan_launch(PlanStart::Restore, size.mem_mib())
                .map_err(|refusal| give_back(EngineError::refused(refusal)))?,
        );
        guard.hold_reservation(
            core.reserve_memory(request_class(core, &directory), size.mem_mib())
                .map_err(|refusal| give_back(EngineError::refused(refusal)))?,
        );
        timeline.lap(PhaseLabel::Preflight);
        let mut resuming = entry.to_draft();
        resuming.state = NodeState::Resuming;
        resuming.updated_at_ms = core.now_ms();
        resuming.record.execution_generation = generation;
        let restoring = advance(&journal, OperationPhase::Restoring);
        let resuming = match core
            .commit_admitted(
                &operation,
                WriterUse::Step,
                resuming,
                std::slice::from_ref(&restoring),
            )
            .map_err(give_back)?
        {
            Ok(row) => row,
            Err(refusal) => return Err(give_back(EngineError::refused(refusal))),
        };
        timeline.lap(PhaseLabel::CreatingCommit);
        kp::kp_ft1(&operation);
        let execution = ExecutionId::of_local_resume(operation);
        let cancel = CancelFlag::new();
        let template = resuming
            .record
            .start
            .template_version
            .clone()
            .unwrap_or_default();
        let taken = std::cell::OnceCell::new();
        let input = RestoreInput {
            sandbox,
            tenant: sandbox.tenant(),
            tenancy: resuming.record.tenancy,
            operation,
            checkpoint: &directory,
            disk_chain: crate::entry::resume::held_chains(&resuming.record),
            template: &template,
            generation,
            execution,
            deadline,
            cancel: &cancel,
            // Stock is sold as the default class.
            class: Some(SandboxClass::LatencySensitive),
            // The stock's build limits.
            limits: Some(resuming.record.limits()),
            part: None,
            artifact: (resuming.record.snapshot.as_ref()).map(|snapshot| snapshot.artifact_id),
            // The take's own: what the restore says needs no second connection.
            idle_reclaim: options.idle_reclaim,
            admit: &|| {
                let mounted = self.take_mounts(&resuming, operation, options, generation)?;
                self.admit_take(sandbox, &operation, options, &mounted, generation)?;
                let _ = taken.set(mounted);
                Ok(())
            },
        };
        let live = match restore_vm(core, &input, guard, timeline) {
            Ok(live) => live,
            Err(failure) => {
                let proven = matches!(failure, RestoreFailure::NotStarted(_));
                let error = settle_failed_restore(core, &resuming, &restoring, failure)
                    .map_err(TakeFailure::Settled)?;
                return Err(if proven {
                    // The checkpoint stays available: the stock goes back to the index.
                    TakeFailure::GiveBack(error)
                } else {
                    TakeFailure::Settled(error)
                });
            }
        };
        let backend = live.backend_id;
        core.file(sandbox, live);
        let mounted = taken.into_inner().unwrap_or_default();
        let restored = TakenStock::Restored;
        let bound = self.bind_take(&resuming, request, options, &mounted, deadline, restored)?;
        timeline.lap(PhaseLabel::CreateGuestSetup);
        let committed = self.commit_take(
            &bound,
            request,
            options,
            Some((&restoring, execution, backend)),
            deadline,
        );
        timeline.lap(PhaseLabel::RunningCommit);
        committed
    }

    /// Ends stock a take, a probe or a kill claimed; answers whether it ended. One whose end is
    /// not proven holds the node's memory still and is quarantined, since nothing looks for it
    /// among the stock again. `take` is the failure of the take that ends it, recorded under the
    /// take's operation in the same transaction.
    fn destroy_stock(
        &self,
        entry: &Arc<SandboxEntry>,
        operation: &OperationId,
        reason: &str,
        take: Option<&EngineError>,
    ) -> bool {
        self.try_destroy_stock(entry, operation, reason, take)
            .is_ok()
    }

    /// [`Engine::destroy_stock`], answering why the stock did not end.
    fn try_destroy_stock(
        &self,
        entry: &Arc<SandboxEntry>,
        operation: &OperationId,
        reason: &str,
        take: Option<&EngineError>,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        core.stock.remove(&sandbox);
        let take = take
            .map(|error| {
                let draft = begin(*operation, sandbox, &OperationRequest::Take, None)?;
                Ok::<_, EngineError>((draft, ErrorRecord::of(error)))
            })
            .transpose()?;
        let record = take
            .as_ref()
            .map(|(draft, error)| EndRecord::Failed(draft, error));
        let Err(error) = end_run_as(core, entry, operation, record, Some(reason), false, None)
        else {
            return Ok(());
        };
        tracing::error!(%sandbox, reason, %error, "stock did not end: quarantined");
        let mut quarantined = core.row(&sandbox).unwrap_or(Arc::clone(entry)).to_draft();
        quarantined.state = NodeState::Quarantined;
        quarantined.updated_at_ms = core.now_ms();
        quarantined.record.end_reason = Some(format!(
            "{reason}, and its end is in doubt: {}",
            crate::error::with_causes(&error)
        ));
        let committed = take
            .as_ref()
            .map(|(draft, error)| failed(draft, Disposition::NotApplied, error, core.now_ms()))
            .transpose()
            .and_then(|record| {
                core.commit(
                    operation,
                    WriterUse::Step,
                    sandbox,
                    Some(quarantined),
                    record.as_slice(),
                    None,
                )
            });
        if let Err(error) = committed {
            tracing::error!(%sandbox, %error, "stock that did not end was not quarantined");
        }
        Err(error)
    }

    /// Refuses a take of `operation` that failed before and lost its stock, with the failure it
    /// answered then.
    fn not_failed(&self, operation: &OperationId) -> Result<()> {
        for shard in self.core.store.shards() {
            let Some(entry) = shard.journal().get(operation).context(StoreSnafu)? else {
                continue;
            };
            // A take of frozen stock records its restore: one in doubt lost its stock, any other
            // failure gave it back.
            let lost = entry.record.kind == OperationKind::Take
                || entry.record.disposition == Some(Disposition::Indeterminate);
            let answer = replay(&entry);
            if entry.in_flight() {
                return answer.map(|_| ());
            }
            if let Err(error) = answer
                && lost
            {
                let sandbox = entry.record.sandbox_id;
                let ended = self
                    .core
                    .row(&sandbox)
                    .is_none_or(|row| row.state == NodeState::Ended);
                return Err(take_failed(sandbox, ended, error));
            }
        }
        Ok(())
    }

    /// Whether the operation was cancelled here: its cancel is kept under the sandbox a create
    /// of it would make.
    fn cancelled(&self, tenant: TenantId, operation: OperationId) -> Result<bool> {
        let core = &self.core;
        let attempt = SandboxId::create_attempt(
            tenant,
            operation,
            core.identity.instance(),
            core.identity.node_tag(),
        );
        core.store
            .shard_for(&attempt)
            .read(|view| Ok(view.cancellation(&attempt)?.is_some()))
            .context(StoreSnafu)
    }

    /// The row a committed take of `operation` took.
    pub(super) fn taken_by(
        &self,
        operation: &OperationId,
    ) -> Result<Option<std::sync::Arc<SandboxEntry>>> {
        for shard in self.core.store.shards() {
            if let Some(entry) = shard
                .read(|view| view.row_by_take(operation))
                .context(StoreSnafu)?
            {
                return Ok(self.core.row(&entry.sandbox_id));
            }
        }
        Ok(None)
    }

    /// A warm kill: ends `sandbox` only while it is idle stock of `tenant` that nothing claims.
    pub fn kill_warm(&self, tenant: TenantId, sandbox: SandboxId) -> Result<WarmKillOutcome> {
        let core = &self.core;
        core.check_alive()?;
        if sandbox.tenant() != tenant {
            return Ok(WarmKillOutcome::NotFound);
        }
        if core.stock.held_for(&sandbox).is_some() {
            return Ok(WarmKillOutcome::HeldForOffer);
        }
        match core.stock.claim(&sandbox, StockClaim::Kill) {
            Ok(()) => {}
            Err(Some(StockClaim::Take(_))) => return Ok(WarmKillOutcome::Taken),
            Err(Some(_)) => return Ok(WarmKillOutcome::Busy),
            Err(None) => return Ok(WarmKillOutcome::NotFound),
        }
        let _lock = match core.lock(sandbox, Access::Mutate) {
            Ok(lock) => lock,
            Err(error) => {
                core.stock.unclaim(&sandbox);
                return Err(error);
            }
        };
        let Some(entry) = core
            .row(&sandbox)
            .filter(|e| e.state == NodeState::Warm || is_frozen_stock(e))
        else {
            core.stock.remove(&sandbox);
            return Ok(WarmKillOutcome::NotFound);
        };
        self.try_destroy_stock(&entry, &OperationId::new_create(), "warm_retired", None)?;
        Ok(WarmKillOutcome::Ended)
    }

    /// Whether the take of `request` waits for a guest that comes up: stock that is frozen, or
    /// an application that starts again. It is then a start, and takes a place among them.
    pub fn take_starts_a_guest(&self, request: &TakeRequest) -> bool {
        request.restart_application || self.core.stock.is_frozen(request.tenant, &request.key)
    }

    /// One round of the stock probe, up to `until`: asks at most `most` idle guests that are due,
    /// the longest unasked first, and destroys what does not answer. At high host pressure it
    /// ends idle stock instead, for as long as the round lasts: stock costs no tenant anything.
    /// A round asks one guest even where its time is over, so that silent stock ends.
    pub fn probe_warm(&self, most: usize, until: Instant) -> WarmProbeReport {
        let core = &self.core;
        let mut report = WarmProbeReport::default();
        if core.check_alive().is_err() || core.gate.in_inventory() {
            return report;
        }
        let now = core.now_ms();
        if core.pressure.lock().ends_idle_stock() {
            for sandbox in core.stock.due_for_probe(now, 0, usize::MAX) {
                if self.end_idle(sandbox) {
                    report.destroyed += 1;
                }
                if Instant::now() >= until || !core.pressure.lock().ends_idle_stock() {
                    break;
                }
            }
            return report;
        }
        let period = i64::try_from(core.settings.warm_probe_period.as_millis()).unwrap_or(i64::MAX);
        for sandbox in core.stock.due_for_probe(now, period, most) {
            match self.probe_idle(sandbox, now) {
                Some(true) => report.answered += 1,
                Some(false) => report.destroyed += 1,
                None => {}
            }
            report.asked += 1;
            if Instant::now() >= until {
                break;
            }
        }
        report
    }

    /// Claims idle running stock for `claim` and answers its row; none where a take, an offer or
    /// an end was first.
    fn claim_idle(
        &self,
        sandbox: SandboxId,
        claim: StockClaim,
    ) -> Option<(Arc<SandboxEntry>, crate::engine::SandboxGuard)> {
        let core = &self.core;
        if !core.stock.claim_idle(&sandbox, claim) {
            return None;
        }
        let Ok(lock) = core.lock(sandbox, Access::Mutate) else {
            core.stock.unclaim(&sandbox);
            return None;
        };
        let row = core.row(&sandbox).filter(|e| e.state == NodeState::Warm);
        if row.is_none() {
            core.stock.remove(&sandbox);
        }
        row.map(|entry| (entry, lock))
    }

    /// Ends idle stock for its room; answers whether it ended.
    fn end_idle(&self, sandbox: SandboxId) -> bool {
        self.claim_idle(sandbox, StockClaim::Kill)
            .is_some_and(|(entry, _lock)| self.destroy_probed(&entry, "warm_pressure"))
    }

    /// Asks one guest of idle stock: whether it answered, or its stock was destroyed; none where
    /// it is no longer idle, or does not end.
    fn probe_idle(&self, sandbox: SandboxId, now: i64) -> Option<bool> {
        let core = &self.core;
        let (entry, _lock) = self.claim_idle(sandbox, StockClaim::Probe)?;
        let answered = core.live.filed(&sandbox).and_then(|(backend, generation)| {
            let target = core.target(&entry, backend, generation)?;
            METRICS.warm_probes_total.inc();
            Some(core.guest.probe(&target, core.settings.warm_probe_bound))
        });
        match answered {
            Some(Ok(())) => {
                core.stock.probed(&sandbox, now);
                return Some(true);
            }
            Some(Err(error)) => {
                tracing::warn!(%sandbox, %error, "a guest of stock failed its probe");
            }
            None => {}
        }
        self.destroy_probed(&entry, "warm_probe_failed")
            .then_some(false)
    }

    fn destroy_probed(&self, entry: &Arc<SandboxEntry>, reason: &str) -> bool {
        let ended = self.destroy_stock(entry, &OperationId::new_create(), reason, None);
        if ended {
            METRICS.warm_probe_destroyed_total.inc();
        }
        ended
    }

    /// States the node's warm stock in its gauges: idle stock no offer holds, stock being
    /// built, the tenants' keys any of it is of, and the takes in flight.
    pub fn note_warm_stock(&self) {
        let counts = self.core.stock.counts();
        let (ready, creating) = counts
            .iter()
            .fold((0_usize, 0_usize), |(ready, creating), (_, count)| {
                (ready + count.ready, creating + count.building)
            });
        let gauge = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
        METRICS.warm_ready.set(gauge(ready));
        METRICS.warm_creating.set(gauge(creating));
        METRICS.warm_keys.set(gauge(counts.len()));
        METRICS
            .warm_takes_in_flight
            .set(gauge(self.core.stock.takes_in_flight()));
    }

    /// The profiles of stock the node keeps by itself (a standalone node's own warm pools). A
    /// profile whose running key was kept before keeps its last failure.
    pub fn set_warm_profiles(&self, mut profiles: Vec<WarmProfile>) {
        let mut held = self.core.warm_profiles.lock();
        for profile in &mut profiles {
            if profile.last_failure.is_none() {
                profile.last_failure = held
                    .iter()
                    .find(|old| old.key == profile.key)
                    .and_then(|old| old.last_failure.clone());
            }
        }
        *held = profiles;
    }

    /// Now on the engine's wall clock, Unix milliseconds: the clock stock's `ready_at` reads.
    pub fn wall_clock_ms(&self) -> i64 {
        self.core.now_ms()
    }

    /// The profiles of stock the node keeps by itself, with each one's last failure.
    pub fn warm_profiles(&self) -> Vec<WarmProfile> {
        self.core.warm_profiles.lock().clone()
    }

    /// The size a boot of the template `reference` runs at when its create names none; none
    /// where the node holds no such template.
    pub fn template_size(&self, reference: &str) -> Option<agentrun_domain::Size> {
        self.core
            .assembly
            .resolve_template(reference)
            .ok()
            .map(|template| template.spec.size)
    }

    /// Builds the stock each profile lacks, one sandbox at a time, its running stock first;
    /// answers what each build did. A refusal (the ceiling, pressure, capacity) stops that tier
    /// of the profile for this round and is kept as the profile's last failure. A tier whose guest
    /// failed waits longer each time.
    pub fn refill_warm(&self) -> Vec<Result<SandboxId>> {
        let core = &self.core;
        let mut built = Vec::new();
        if core.check_alive().is_err() || core.fence.is_closed() {
            return built;
        }
        let profiles = core.warm_profiles.lock().clone();
        let counts = core.stock.counts();
        core.refill_waits.lock().keep(&profiles);
        for profile in profiles {
            let tenant = profile.create.sandbox_id.tenant();
            let have = |key: &str| {
                counts
                    .iter()
                    .find(|((t, k), _)| *t == tenant && k == key)
                    .map_or(0, |(_, count)| count.ready + count.held + count.building)
            };
            let tiers = [
                (profile.key.as_str(), profile.count, false),
                (profile.frozen_key.as_str(), profile.frozen_count, true),
            ];
            for (key, wanted, frozen) in tiers {
                if wanted == 0
                    || key.is_empty()
                    || (core.refill_waits.lock()).waits(tenant, key, core.now_ms())
                {
                    continue;
                }
                for _ in have(key)..wanted {
                    let mut create = profile.create.clone();
                    create.sandbox_id =
                        SandboxId::from_uuid(tenant, Uuid::now_v7(), core.identity.node_tag());
                    create.digest = agentrun_identity::SemanticDigest::of_bytes(
                        create.sandbox_id.to_string().as_bytes(),
                    );
                    create.placement_operation_id = None;
                    create.target_instance = None;
                    let sandbox = create.sandbox_id;
                    let result = self
                        .build_stock(
                            create,
                            StockBuild {
                                key: key.to_owned(),
                                network_open: profile.network_open,
                                frozen,
                            },
                            None,
                            profile.options.clone(),
                        )
                        .map(|_| sandbox);
                    let ended = result.as_ref().err();
                    (core.refill_waits.lock()).note(tenant, key, ended, core.now_ms());
                    if let Some(error) = ended {
                        self.keep_failure(&profile.key, error);
                    }
                    let stop = result.is_err() || !self.stock_wanted(tenant, key);
                    if result.is_ok() && stop {
                        // The profile went while this build ran: its deletion ended only the
                        // stock it found, so the stock built after it is retired here.
                        if let Err(error) = self.kill_warm(tenant, sandbox) {
                            tracing::warn!(%sandbox, %error, "retired stock did not end");
                        }
                    }
                    built.push(result);
                    if stop {
                        break;
                    }
                }
            }
        }
        built
    }

    /// Whether a profile of `tenant` still wants stock of `key`.
    fn stock_wanted(&self, tenant: TenantId, key: &str) -> bool {
        self.core.warm_profiles.lock().iter().any(|profile| {
            profile.create.sandbox_id.tenant() == tenant
                && (profile.key == key || profile.frozen_key == key)
        })
    }

    /// Keeps `error` as the last failure of the profile of running key `key`.
    fn keep_failure(&self, key: &str, error: &EngineError) {
        use agentrun_error::ErrorExt as _;
        let code = match error.status_code() {
            agentrun_error::StatusCode::Internal(code) => code.as_str(),
            agentrun_error::StatusCode::Public(answer) => answer.code.as_str(),
        };
        let failure = WarmFailure {
            code,
            message: error.to_string(),
            at_ms: self.core.now_ms(),
        };
        if let Some(profile) = self
            .core
            .warm_profiles
            .lock()
            .iter_mut()
            .find(|profile| profile.key == key)
        {
            profile.last_failure = Some(failure);
        }
    }

    /// Rebuilds the warm index from the rows of stock, as a restart finds them: a row whose VM
    /// the inventory holds is idle stock; an admission a crash left on stock that does not run
    /// under its own network is closed.
    pub(crate) fn rebuild_stock(&self) {
        let core = &self.core;
        let mounted: AHashSet<SandboxId> = core.mounts.holders().into_iter().collect();
        for entry in core.store.live_rows() {
            // What it is is not known yet.
            if !core.is_unheld(&entry.sandbox_id) {
                self.restock_row(&entry, mounted.contains(&entry.sandbox_id));
            }
        }
    }

    /// Takes `sandbox` for stock again where its row is stock, once it was recovered late.
    pub(crate) fn restock(&self, sandbox: SandboxId) {
        if let Some(entry) = self.core.row(&sandbox) {
            self.restock_row(&entry, self.core.mounts.holders().contains(&sandbox));
        }
    }

    fn restock_row(&self, entry: &Arc<SandboxEntry>, mounted: bool) {
        let core = &self.core;
        let Some(warm) = warm_section(entry) else {
            return;
        };
        if is_frozen_stock(entry) {
            // Completed frozen stock is kept: it is idle, and its checkpoint takeable.
            let charge = core.with_book(|book| book.charge_of(entry));
            core.stock.insert_frozen(
                entry.sandbox_id,
                entry.record.tenant_id,
                &warm.key,
                warm.ready_at_ms,
                charge,
            );
            return;
        }
        if entry.state == NodeState::Warm && (entry.record.application.is_some() || mounted) {
            // A take that ran the hook, delivered its caller's variables, restarted the
            // application or acquired the caller's mounts died before its commit: the guest may
            // hold what is that caller's.
            let operation = OperationId::new_create();
            if let Err(error) = end_run(
                core,
                entry,
                &operation,
                None,
                Some("take_interrupted"),
                false,
            ) {
                tracing::warn!(sandbox = %entry.sandbox_id, %error, "stock with an unfinished intent was not discarded");
            }
            return;
        }
        if entry.state != NodeState::Warm || core.live.filed(&entry.sandbox_id).is_none() {
            return;
        }
        if !warm.network_open
            && let Err(error) = core.network.close_egress(entry.sandbox_id)
        {
            tracing::warn!(sandbox = %entry.sandbox_id, %error, "stock's egress did not close");
        }
        // Stock whose egress is withheld holds no admission to restate: its binding is
        // made again here. One the kernel refuses leaves the slot denied until a take
        // binds it.
        if !warm.network_open
            && let Some(binding) = crate::entry::admit::binding_of(entry)
            && let Err(error) = core.bind_withheld(
                entry.sandbox_id,
                entry.record.execution_generation.0,
                &binding,
            )
        {
            tracing::warn!(sandbox = %entry.sandbox_id, %error, "stock was not bound to its policy again");
        }
        let charge = core.with_book(|book| book.charge_of(entry));
        core.stock.insert(
            entry.sandbox_id,
            entry.record.tenant_id,
            &warm.key,
            warm.ready_at_ms,
            charge,
        );
    }
}

/// How the stock of a take came to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TakenStock {
    /// It ran idle since it was built.
    Ran,
    /// The take restored it.
    Restored,
}

/// Binds what a take names of the run's protection, its recording and its guest: its replica
/// period, the recording of the guest's diagnostics, the memory guard's choice and the reclaim
/// of idle caches. Stock carries none of them, so a take that names none leaves the stock's as
/// built.
fn bind_protection<D: Driver + 'static>(
    core: &Core<D>,
    record: &mut agentrun_node_store::SandboxRecord,
    options: &StartOptions,
) {
    if let Some(period) = options.replica_period_secs {
        record.replica_period_secs = Some(period);
    }
    record.early_kill = options.early_kill.or(record.early_kill);
    record.idle_reclaim = options.idle_reclaim.or(record.idle_reclaim);
    if let Some(ask) = &options.diagnostics {
        let template = record.start.template_version.clone().unwrap_or_default();
        let sentry = core
            .assembly
            .resolve_template(&template)
            .is_ok_and(|resolved| resolved.spec.sentry);
        let disk_mib = crate::engine::demand_of(record).disk_mib;
        // A row keeps no class: stock is sold as the default class.
        record.diagnostics = crate::entry::diagnostics::DiagnosticsSection::of(
            ask,
            sentry,
            SandboxClass::LatencySensitive,
            &template,
            disk_mib,
        );
    }
}

/// The request a test builds stock of.
#[cfg(test)]
pub(crate) fn warm_request(create: CreateRequest, key: &str) -> WarmBuildRequest {
    WarmBuildRequest {
        create,
        key: key.to_owned(),
        network_open: false,
    }
}

#[cfg(test)]
#[path = "warm.test.rs"]
mod tests;
