//! The sandbox environment and the template's application of a running sandbox.
//!
//! - **The environment** is a versioned map the guest's agent holds and publishes as one file: a
//!   guest run's epoch and a revision. The row keeps its version and names (never its values) in
//!   its `environment` section. A start delivers the create's map as the run's first revision; an
//!   update names the version it expects, replaces the map or patches it (entries merged, names
//!   removed), and delivers the next revision. Paused, archived and moving sandboxes refuse an
//!   update without waking.
//! - **The application** is the template's start, which the agent keeps under a reserved name. A
//!   restart names the environment version and the application generation it expects, and
//!   waits for the readiness check: it answers `ready` or `failed`.
//!
//! The agent is the fence of both: it refuses another run's epoch and a lower revision, an equal
//! revision needs equal values, and it keeps a replacement's outcome under its key. So a delivery
//! is committed with its operation once the agent answered, and a retry of one whose commit was
//! lost lands on the agent's answer again: nothing is journaled ahead of the guest's call, and
//! recovery has nothing to finish. A restart alone is written into the row before the guest is
//! asked: while its outcome is unknown the guest may be between two applications, which no
//! capture is to keep.
//!
//! A ready SDK daemon is a second consumer: an update initializes it again with the complete map
//! once the agent took it. Each consumer sees a whole revision, but the two are not delivered
//! atomically: a revision the daemon did not take is recorded (`envd_applied` false) and blocks
//! captures and the other lifecycle changes (a kill stays available) until an identical retry
//! of the update, or a replaced daemon initialized with the map the guest holds, repairs it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use agentrun_identity::{ExecutionId, OperationId, SandboxId, SemanticDigest};
use agentrun_node_store::{NodeState, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};

use crate::engine::{Access, Core, Engine, OperationRequest, applied, begin, decode, section};
use crate::entry::{Mutation, check_run, live_row};
use crate::error::{EngineError, Result};
use crate::restore::guest_failure;
use crate::subsystems::{
    ApplicationRestart, EnvironmentDelivery, EnvironmentMode, GuestAgent, GuestApplication,
    GuestEnvironment, GuestError, GuestTarget,
};

/// The bound of a delivery or a read of the guest.
const GUEST_BOUND: Duration = Duration::from_secs(15);
/// The longest application restart.
pub const MAX_RESTART: Duration = Duration::from_millis(1_860_000);
/// How long after its limit a restart in a guest is surely over: the ask on its way, and the end of
/// the application's processes.
const RESTART_SLACK: Duration = Duration::from_secs(10);
/// The restart bound where the request names none.
const DEFAULT_RESTART: Duration = Duration::from_secs(60);

/// The row's `environment` section: the version of the guest's map and its names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentView {
    /// The guest run's epoch.
    pub epoch: String,
    /// The map's revision.
    pub revision: u64,
    /// The names the map holds, sorted.
    pub names: Vec<String>,
    /// Whether the agent holds the revision.
    pub agent_applied: bool,
    /// Whether the guest file holds it.
    pub file_applied: bool,
    /// The operation that delivered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<OperationId>,
    /// The group that may read the guest's environment file, where the guest names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader_gid: Option<u32>,
    /// Whether the ready SDK daemon took the revision; none where no daemon was ready for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envd_applied: Option<bool>,
    /// Whether the sandbox's SDK daemon is starting or being replaced: it takes the guest's
    /// whole map before its route opens, so nothing waits for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub envd_pending: bool,
    /// Why a consumer did not take the revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

impl EnvironmentView {
    fn of(environment: &GuestEnvironment, operation: Option<OperationId>) -> Self {
        EnvironmentView {
            epoch: environment.epoch.clone(),
            revision: environment.revision,
            names: environment.entries.keys().cloned().collect(),
            // The agent answers once it published its file.
            agent_applied: true,
            file_applied: true,
            operation_id: operation,
            reader_gid: environment.reader_gid,
            envd_applied: None,
            envd_pending: false,
            failure: None,
        }
    }

    /// Records what the SDK daemon made of the revision, where the sandbox runs one.
    fn daemon_took(&mut self, delivery: crate::envd::Delivery) {
        use crate::envd::Delivery;
        match delivery {
            Delivery::NoDaemon => {}
            Delivery::Pending => {
                self.envd_applied = None;
                self.envd_pending = true;
                self.failure = None;
            }
            Delivery::Taken => {
                self.envd_applied = Some(true);
                self.envd_pending = false;
                self.failure = None;
            }
            Delivery::Refused(error) => {
                let mut why = error.to_string();
                if why.len() > MAX_FAILURE_BYTES {
                    let mut end = MAX_FAILURE_BYTES;
                    while !why.is_char_boundary(end) {
                        end -= 1;
                    }
                    why.truncate(end);
                }
                self.envd_applied = Some(false);
                self.envd_pending = false;
                self.failure = Some(why);
            }
        }
    }

    /// Whether a consumer has not taken the revision: captures and lifecycle changes wait.
    pub fn incomplete(&self) -> bool {
        self.envd_applied == Some(false)
    }
}

/// The longest failure an environment status carries, in bytes.
const MAX_FAILURE_BYTES: usize = 4_096;

/// Whether the environment delivery of `entry`'s run is incomplete: a revision its SDK daemon
/// did not take.
pub(crate) fn delivery_incomplete(entry: &SandboxEntry) -> bool {
    environment_of(entry)
        .ok()
        .flatten()
        .is_some_and(|view| view.incomplete())
}

/// A restart of the application that its guest was asked for and whose outcome nobody read yet, in
/// the place of the outcome in a run's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AwaitedRestart {
    /// The operation that asked for it.
    awaits: OperationId,
    digest: SemanticDigest,
    /// The run whose guest was asked.
    execution_id: ExecutionId,
    /// When the guest has ended it, whether anybody heard of that or not: a restart has a limit
    /// that holds in the guest.
    until_ms: i64,
}

/// The restart whose outcome the run of `entry` waits for.
fn awaited(entry: &SandboxEntry) -> Option<AwaitedRestart> {
    let section = entry.record.application.as_ref()?;
    let awaited = decode::<AwaitedRestart>(section, "a restart's record").ok()?;
    (entry.record.execution_id == Some(awaited.execution_id)).then_some(awaited)
}

/// Whether the guest of `entry` may be between its old application and its new one: a restart was
/// asked of it, and its answer was lost less than the restart's limit ago.
pub(crate) fn restarts_unknown(entry: &SandboxEntry, now_ms: i64) -> bool {
    awaited(entry).is_some_and(|restart| restart.until_ms > now_ms)
}

/// Which map a row names: the guest run's epoch and the revision, or none where no delivery
/// wrote one since the run began.
pub(crate) type EnvironmentMark = Option<(String, u64)>;

fn recorded(record: &agentrun_node_store::SandboxRecord) -> Result<Option<EnvironmentView>> {
    record
        .environment
        .as_ref()
        .map(|section| decode::<EnvironmentView>(section, "an environment section"))
        .transpose()
}

/// The mark of the map `record` names.
pub(crate) fn mark_of(record: &agentrun_node_store::SandboxRecord) -> Result<EnvironmentMark> {
    Ok(recorded(record)?.map(|view| (view.epoch, view.revision)))
}

/// Whether the SDK daemon of `record` misses a revision: it refused it, or was away. A section
/// that does not read says nothing good of it.
pub(crate) fn daemon_owed(record: &agentrun_node_store::SandboxRecord) -> bool {
    recorded(record).map_or(true, |view| {
        view.is_some_and(|view| view.envd_pending || view.incomplete())
    })
}

/// Marks in `record` what the SDK daemon holds of the revision that its environment section
/// names: a daemon whose route opens holds it (`ready`), and one whose route closes takes the
/// guest's map before it opens again. A revision that no daemon was asked for stays so.
pub(crate) fn mark_daemon(
    record: &mut agentrun_node_store::SandboxRecord,
    ready: bool,
) -> Result<()> {
    let Some(mut view) = recorded(record)? else {
        return Ok(());
    };
    let before = view.clone();
    if ready {
        if view.envd_pending || view.envd_applied.is_some() {
            view.daemon_took(crate::envd::Delivery::Taken);
        }
    } else if view.incomplete() {
        view.daemon_took(crate::envd::Delivery::Pending);
    }
    if view != before {
        record.environment = section(&view)?;
    }
    Ok(())
}

/// How an update applies its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnvironmentChange {
    /// The entries are the whole map.
    Replace,
    /// The entries are merged and the removed names dropped.
    Patch,
}

/// An update of a running sandbox's environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentUpdate {
    /// The mutation.
    pub mutation: Mutation,
    /// The epoch the caller read.
    pub expected_epoch: String,
    /// The revision the caller read.
    pub expected_revision: u64,
    /// How the entries apply.
    pub change: EnvironmentChange,
    /// The entries; an empty value is a value, not a removal.
    pub entries: BTreeMap<String, String>,
    /// The names a patch removes.
    pub remove: Vec<String>,
    /// The group that may read the guest's environment file from this revision on; none keeps
    /// the one the guest holds.
    pub reader_gid: Option<u32>,
}

/// The template's application as the node answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationView {
    /// The application's generation.
    pub generation: u64,
    /// Its phase.
    pub phase: String,
    /// The environment epoch of its launch.
    pub environment_epoch: String,
    /// The environment revision of its launch.
    pub environment_revision: u64,
    /// Why the last launch or replacement failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The restart that reached this, where one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<OperationId>,
}

impl ApplicationView {
    /// The view of what the guest reports. A first launch the guest reports `running`, whose
    /// readiness the node owns: a running row passed the node's check before its commit, so it
    /// answers `ready`.
    fn of(application: GuestApplication, operation: Option<OperationId>) -> Self {
        let phase = if application.phase == "running" {
            "ready".to_owned()
        } else {
            application.phase
        };
        ApplicationView {
            generation: application.generation,
            phase,
            environment_epoch: application.environment_epoch,
            environment_revision: application.environment_revision,
            failure: application.failure,
            operation_id: operation,
        }
    }
}

/// A restart of a running sandbox's application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationRestartRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The environment epoch the caller read.
    pub expected_epoch: String,
    /// The environment revision the caller read.
    pub expected_revision: u64,
    /// The application generation the caller read.
    pub expected_generation: u64,
    /// The bound of the restart; none takes 60 s; at most 1,860 s.
    pub timeout: Option<Duration>,
}

/// Checks a map against the environment's bounds and its names' grammar: the rule every party
/// that takes an environment checks.
pub fn check_entries(entries: &BTreeMap<String, String>) -> Result<()> {
    agentrun_domain::check_env(
        entries
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    )
    .map_err(|error| EngineError::invalid(error.to_string()))
}

/// The row's environment section, where a delivery wrote one.
pub(crate) fn environment_of(entry: &SandboxEntry) -> Result<Option<EnvironmentView>> {
    entry
        .record
        .environment
        .as_ref()
        .map(|section| decode(section, "an environment section"))
        .transpose()
}

/// The guest a running row runs.
fn running_target<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    what: &'static str,
) -> Result<GuestTarget> {
    if entry.state != NodeState::Running {
        return Err(EngineError::conflict(entry.sandbox_id, entry.state, what));
    }
    let (backend, generation) = core.live.filed(&entry.sandbox_id).ok_or_else(|| {
        EngineError::recovering(format!(
            "sandbox {}: the node does not hold its VM",
            entry.sandbox_id
        ))
    })?;
    core.target(entry, backend, generation)
        .ok_or_else(|| EngineError::invalid("a running row names no execution"))
}

/// What a guest holds after a start's delivery.
#[derive(Debug)]
pub(crate) struct Delivered {
    /// The section that the running commit writes.
    pub(crate) view: EnvironmentView,
    /// The whole map.
    pub(crate) entries: BTreeMap<String, String>,
}

/// Delivers a start's environment as its run's first revision, by `mode`: a boot's is the whole
/// map, and what a create names goes over the map that a checkpoint's guest holds. An empty map
/// delivers nothing.
pub(crate) fn deliver_start<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
    mode: EnvironmentMode,
    entries: &BTreeMap<String, String>,
    deadline: Instant,
) -> std::result::Result<Option<Delivered>, EngineError> {
    if entries.is_empty() {
        return Ok(None);
    }
    let delivered = core
        .guest
        .set_environment(
            target,
            &format!("{operation}:environment"),
            &EnvironmentDelivery {
                mode,
                entries: entries.clone(),
                epoch: None,
                revision: None,
                reader_gid: None,
            },
            deadline,
        )
        .map_err(|error| guest_failure(target.sandbox_id, error))?;
    Ok(Some(Delivered {
        view: EnvironmentView::of(&delivered, Some(operation)),
        entries: delivered.entries,
    }))
}

/// Replaces a restored guest's application once it is ready, under the environment the start
/// delivered (or the one the guest holds): `Err` with why where the replacement is not ready.
pub(crate) fn replace_at_start(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    operation: OperationId,
    delivered: Option<&EnvironmentView>,
    deadline: Instant,
) -> std::result::Result<(), String> {
    let (epoch, revision) = match delivered {
        Some(view) => (view.epoch.clone(), view.revision),
        None => {
            let held = guest
                .set_environment(
                    target,
                    &format!("{operation}:environment:read"),
                    &EnvironmentDelivery::read(),
                    deadline,
                )
                .map_err(|error| error.to_string())?;
            (held.epoch, held.revision)
        }
    };
    let application = guest
        .replace_application(
            target,
            &format!("{operation}:application"),
            &ApplicationRestart {
                expected_epoch: epoch,
                expected_revision: revision,
                expected_generation: None,
            },
            deadline,
        )
        .map_err(|error| error.to_string())?;
    if application.phase == "ready" {
        Ok(())
    } else {
        Err(format!(
            "the application is {}: {}",
            application.phase,
            application.failure.unwrap_or_default()
        ))
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The environment of a sandbox: the version its row records, else (a running sandbox
    /// whose start delivered none) the version the guest holds.
    pub fn environment(&self, sandbox: SandboxId) -> Result<EnvironmentView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        if let Some(view) = environment_of(&entry)? {
            return Ok(view);
        }
        if entry.state != NodeState::Running {
            return Ok(EnvironmentView::default());
        }
        let target = running_target(core, &entry, "environment")?;
        let held = core
            .guest
            .set_environment(
                &target,
                &format!("{sandbox}:{}:environment:read", target.generation.0),
                &EnvironmentDelivery::read(),
                Instant::now() + GUEST_BOUND,
            )
            .map_err(|error| guest_failure(sandbox, error))?;
        Ok(EnvironmentView::of(&held, None))
    }

    /// Updates a running sandbox's environment: the version it names must be the one the guest
    /// holds, and the guest is given the next revision.
    pub fn update_environment(
        &self,
        sandbox: SandboxId,
        update: EnvironmentUpdate,
    ) -> Result<EnvironmentView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = update.mutation;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        if let Some(journaled) = core.operation(&sandbox, &mutation.operation_id)? {
            if journaled.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            crate::engine::replay(&journaled)?;
            let entry = live_row(core, sandbox)?;
            let view = environment_of(&entry)?.unwrap_or_default();
            // An identical retry repairs a revision the SDK daemon did not take.
            if view.incomplete() && view.operation_id == Some(mutation.operation_id) {
                return self.repair_envd_delivery(&entry, view, mutation.operation_id);
            }
            return Ok(view);
        }
        check_entries(&update.entries)?;
        let entry = live_row(core, sandbox)?;
        let target = running_target(core, &entry, "an environment update")?;
        check_run(&entry, mutation.run)?;
        let deadline = Instant::now() + GUEST_BOUND;
        let key = format!("{}:environment", mutation.operation_id);
        // The version the guest holds: the row's, or the guest's own where no delivery wrote one.
        let read = |entries: bool| -> Result<GuestEnvironment> {
            core.guest
                .set_environment(
                    &target,
                    &format!("{key}:read{}", u8::from(entries)),
                    &EnvironmentDelivery::read(),
                    deadline,
                )
                .map_err(|error| guest_failure(sandbox, error))
        };
        let (epoch, revision) = match environment_of(&entry)? {
            Some(view) => (view.epoch, view.revision),
            None => {
                let held = read(false)?;
                (held.epoch, held.revision)
            }
        };
        if update.expected_epoch != epoch || update.expected_revision != revision {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "an environment update of another version",
            ));
        }
        let (mode, entries) = match update.change {
            EnvironmentChange::Replace => (EnvironmentMode::Replace, update.entries),
            EnvironmentChange::Patch if update.remove.is_empty() => {
                (EnvironmentMode::Merge, update.entries)
            }
            EnvironmentChange::Patch => {
                // A removal is a replace of the map the guest holds, less the removed names.
                let mut map = read(true)?.entries;
                for name in &update.remove {
                    map.remove(name);
                }
                map.extend(update.entries);
                check_entries(&map)?;
                (EnvironmentMode::Replace, map)
            }
        };
        let delivered = core
            .guest
            .set_environment(
                &target,
                &key,
                &EnvironmentDelivery {
                    mode,
                    entries,
                    epoch: Some(epoch),
                    revision: Some(revision.saturating_add(1)),
                    reader_gid: update.reader_gid,
                },
                deadline,
            )
            .map_err(|error| guest_failure(sandbox, error))?;
        let mut view = EnvironmentView::of(&delivered, Some(mutation.operation_id));
        // The ready SDK daemon takes the complete map, after the agent.
        let taken = crate::envd::deliver_defaults(
            core.guest.as_ref(),
            &target,
            &entry.record,
            &delivered.entries,
            deadline,
        );
        if let crate::envd::Delivery::Refused(error) = &taken {
            tracing::warn!(%sandbox, %error, "the SDK daemon did not take the environment's revision: captures wait for a retry");
        }
        view.daemon_took(taken);
        let now = core.now_ms();
        let mut draft = entry.to_draft();
        draft.updated_at_ms = now;
        draft.record.environment = section(&view)?;
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Environment {
                revision: view.revision,
            },
            Some(mutation.digest),
        )?;
        let done = applied(&operation, None, now);
        core.commit(
            &mutation.operation_id,
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[done],
            None,
        )?;
        Ok(view)
    }

    /// Initializes the ready SDK daemon of `entry` again with the map its guest holds, which
    /// the update `operation` delivered and the daemon did not take, and records it taken.
    fn repair_envd_delivery(
        &self,
        entry: &SandboxEntry,
        mut view: EnvironmentView,
        operation: OperationId,
    ) -> Result<EnvironmentView> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let target = running_target(core, entry, "an environment update")?;
        let deadline = Instant::now() + GUEST_BOUND;
        let held = core
            .guest
            .set_environment(
                &target,
                &format!("{operation}:environment:repair"),
                &EnvironmentDelivery::read(),
                deadline,
            )
            .map_err(|error| guest_failure(sandbox, error))?;
        let taken = crate::envd::deliver_defaults(
            core.guest.as_ref(),
            &target,
            &entry.record,
            &held.entries,
            deadline,
        );
        view.daemon_took(taken);
        let mut draft = entry.to_draft();
        draft.updated_at_ms = core.now_ms();
        draft.record.environment = section(&view)?;
        core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        )?;
        Ok(view)
    }

    /// The template's application of a running sandbox, as its guest reports it.
    pub fn application(&self, sandbox: SandboxId) -> Result<ApplicationView> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        let target = running_target(core, &entry, "an application read")?;
        let application = core
            .guest
            .application(&target, GUEST_BOUND)
            .map_err(|error| guest_failure(sandbox, error))?;
        Ok(ApplicationView::of(application, None))
    }

    /// Restarts a running sandbox's application under the environment version and generation
    /// the caller read, and waits for its readiness check: answers it `ready` or `failed`. The row
    /// says before the guest is asked that a restart runs. One whose answer is lost stays recorded
    /// so, and refuses captures, a resize and another restart until its limit is over: an
    /// identical retry fetches the guest's outcome before that.
    pub fn restart_application(
        &self,
        sandbox: SandboxId,
        request: ApplicationRestartRequest,
    ) -> Result<ApplicationView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = request.mutation;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        if let Some(journaled) = core.operation(&sandbox, &mutation.operation_id)? {
            if journaled.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            crate::engine::replay(&journaled)?;
            let recorded = journaled
                .record
                .result
                .as_ref()
                .map(|result| decode::<ApplicationView>(result, "an application restart"))
                .transpose()?;
            return recorded.ok_or_else(|| {
                EngineError::ambiguous(format!(
                    "the restart {} recorded no outcome",
                    mutation.operation_id
                ))
            });
        }
        let mut entry = live_row(core, sandbox)?;
        let target = running_target(core, &entry, "an application restart")?;
        check_run(&entry, mutation.run)?;
        let again = awaited(&entry).filter(|restart| restart.awaits == mutation.operation_id);
        if again
            .as_ref()
            .is_some_and(|restart| restart.digest != mutation.digest)
        {
            return Err(EngineError::IdempotencyConflict {
                operation: mutation.operation_id,
                location: snafu::location!(),
            });
        }
        if again.is_none() && restarts_unknown(&entry, core.now_ms()) {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "an application restart while another has no outcome",
            ));
        }
        // A retry asks for the outcome of what the guest was asked under the version it named.
        if again.is_none()
            && let Some(view) = environment_of(&entry)?
            && (view.epoch != request.expected_epoch || view.revision != request.expected_revision)
        {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "an application restart under another environment version",
            ));
        }
        let bound = request.timeout.unwrap_or(DEFAULT_RESTART).min(MAX_RESTART);
        if bound < Duration::from_millis(100) {
            return Err(EngineError::invalid(
                "an application restart is given at least 100 ms",
            ));
        }
        let step = |entry: &SandboxEntry, section| {
            let mut draft = entry.to_draft();
            draft.updated_at_ms = core.now_ms();
            draft.record.application = section;
            core.commit(
                &mutation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(draft),
                &[],
                None,
            )
        };
        let before = entry.record.application.clone();
        if again.is_none()
            && let Some(execution_id) = entry.record.execution_id
        {
            let limit = i64::try_from((bound + RESTART_SLACK).as_millis()).unwrap_or(i64::MAX);
            let restart = AwaitedRestart {
                awaits: mutation.operation_id,
                digest: mutation.digest,
                execution_id,
                until_ms: core.now_ms().saturating_add(limit),
            };
            entry = step(&entry, section(&restart)?)?
                .ok_or_else(|| EngineError::invalid("a restart's record wrote no row"))?;
        }
        let asked = core.guest.replace_application(
            &target,
            &format!("{}:application", mutation.operation_id),
            &ApplicationRestart {
                expected_epoch: request.expected_epoch,
                expected_revision: request.expected_revision,
                expected_generation: Some(request.expected_generation),
            },
            Instant::now() + bound,
        );
        let application = match asked {
            Ok(application) => application,
            Err(error) => {
                // A guest that refused changed nothing, so nobody waits for an outcome.
                if matches!(
                    error,
                    GuestError::Refused { .. } | GuestError::Unsupported { .. }
                ) {
                    let before = before.filter(|_| again.is_none());
                    step(&entry, before)?;
                }
                return Err(guest_failure(sandbox, error));
            }
        };
        let view = ApplicationView::of(application, Some(mutation.operation_id));
        let now = core.now_ms();
        let mut draft = entry.to_draft();
        draft.updated_at_ms = now;
        draft.record.application = section(&view)?;
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Application {
                generation: view.generation,
            },
            Some(mutation.digest),
        )?;
        let result = serde_json::to_value(&view).map_err(|error| EngineError::Record {
            what: "an application restart's outcome",
            error,
            location: snafu::location!(),
        })?;
        let done = applied(&operation, Some(result), now);
        core.commit(
            &mutation.operation_id,
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[done],
            None,
        )?;
        Ok(view)
    }
}

#[cfg(test)]
#[path = "environment.test.rs"]
mod tests;
