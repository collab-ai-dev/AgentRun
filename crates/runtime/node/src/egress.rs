//! The egress worker supervisor: the groups of VM executions whose TCP and UDP flows one egress
//! worker process owns, their assignment, the versions they run, and their processes, started
//! and stopped through a [`WorkerLauncher`] the composing binary provides.
//!
//! - **Assignment** takes a place of a ready group of the active version: it updates memory
//!   alone, starts no process and writes no file. With no such place left it is refused as
//!   retryable, before the admission opens its gates. A place is released when the worker
//!   answers the retirement of the execution's last admission.
//! - **Readiness**: a group is ready while its worker is heard: once its process started or
//!   answered an inspection, until its feed ends or a dial of it fails
//!   ([`EgressSupervisor::set_ready`]). One that is not ready takes no new execution and is no
//!   spare. What it serves stays with it: nothing moves an execution to another group while
//!   its worker may live. [`EgressSupervisor::tend`] ends a silence that lasted
//!   [`SILENT_FOR`]: a group with executions gets a new process under its own name, an empty
//!   one is stopped.
//! - **Spares**: [`EgressSupervisor::prepare`] keeps the configured empty groups of the active
//!   version ready, starting one at a time off the create path, within the process bound.
//!   A group's record (`groups/<uuid>.json`) is written before its process starts, so a restart
//!   finds every group that could hold an execution, and it goes once the process stopped.
//! - **Versions**: a new version is a candidate until one of its groups is prepared; then it is
//!   active, the older groups take no new execution and each stops after its last one ends. A
//!   candidate whose start failed is not tried again until the version changes.
//! - **Recovery** reads every group record back; an invalid one is skipped and logged, and one
//!   of an earlier boot of the host is removed, for no process outlived that. A record says
//!   nothing of its process: [`EgressSupervisor::verify`] asks every worker, starts the ones
//!   the service manager says are gone, and leaves a silent one as it is. An execution a
//!   group's worker still serves is taken back in that group ([`EgressSupervisor::adopt`]), so
//!   a restart moves no execution.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The schema of a group record.
pub const GROUP_SCHEMA: u32 = 1;

/// The supervisor's directory of group records under its directory.
pub const GROUPS_DIR: &str = "groups";

/// How long a group whose worker is not heard is left alone. The worker's own watchdog ends a
/// process that hangs after 20 s, and the service manager starts it again at once: past this,
/// neither did.
pub const SILENT_FOR: Duration = Duration::from_secs(25);

/// The groups [`EgressSupervisor::verify`] asks or starts at a time.
const VERIFIED_AT_ONCE: usize = 16;

/// What a worker group runs: its executable and settings, by their digests.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WorkerVersion {
    /// The version: the digest of the settings and the address-denial files (64 hex).
    pub version: String,
    /// The retained executable's SHA-256 (64 hex).
    pub binary: String,
}

/// A group of executions one worker process serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerGroup {
    /// The record's schema.
    pub schema: u32,
    /// The group.
    pub id: Uuid,
    /// Its settings' version.
    pub version: String,
    /// Its executable.
    pub binary: String,
    /// The unit its process runs as.
    pub unit: String,
    /// The boot of the host its process was started in: no process outlives it.
    pub boot_id: String,
}

impl WorkerGroup {
    fn check(&self) -> bool {
        let hex = |text: &str| text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit());
        self.schema == GROUP_SCHEMA && hex(&self.version) && hex(&self.binary)
    }
}

/// How the supervisor starts and stops a group's process.
pub trait WorkerLauncher: Send + Sync {
    /// The unit a group's process runs as.
    fn unit_of(&self, id: &Uuid) -> String;
    /// Starts the process of `group`; answers once the service manager took it.
    fn start(&self, group: &WorkerGroup) -> Result<(), BoxError>;
    /// Stops the process of the unit named `unit`; answers once it is gone.
    fn stop(&self, unit: &str) -> Result<(), BoxError>;
    /// Whether the service manager says that the unit named `unit` has no process and starts
    /// none again. A unit it cannot tell of may live.
    fn is_gone(&self, unit: &str) -> bool;
}

/// One execution: a run of a sandbox within a network epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExecutionKey {
    /// The network epoch.
    pub epoch: u64,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run's generation.
    pub generation: u64,
}

/// The supervisor's bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupervisorSettings {
    /// Executions a group serves (`network.native.workers.max_executions`).
    pub max_executions: usize,
    /// Worker processes (`network.native.workers.max_processes`).
    pub max_processes: usize,
    /// Empty groups of the active version kept prepared.
    pub spare_groups: usize,
}

/// Why an assignment was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssignRefusal {
    /// No ready group of the active version has a place: retryable once one is prepared.
    NoPlace,
    /// No version is active yet.
    NoVersion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GroupState {
    /// It is of the active version and takes executions while it is ready.
    Prepared,
    /// It is of an older version: it takes no new execution.
    Closed,
}

#[derive(Debug)]
struct Group {
    record: WorkerGroup,
    state: GroupState,
    /// Since when its worker is not heard; none while the group is ready.
    silent_since: Option<Instant>,
    executions: Vec<ExecutionKey>,
}

impl Group {
    fn ready(&self) -> bool {
        self.silent_since.is_none()
    }

    /// Whether it takes a new execution, with at most `max` in a group.
    fn takes(&self, active: &WorkerVersion, max: usize) -> bool {
        self.ready()
            && self.state == GroupState::Prepared
            && self.record.version == active.version
            && self.executions.len() < max
    }
}

/// How the groups and their places stand, for the node's metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupCensus {
    /// Groups of the active version whose worker is heard.
    pub ready: usize,
    /// Groups whose worker is not heard, of any version.
    pub silent: usize,
    /// Groups of an older version that serve on.
    pub draining: usize,
    /// Groups whose process is still to be stopped.
    pub stopping: usize,
    /// Places executions hold.
    pub used: usize,
    /// Free places of the ready groups.
    pub free: usize,
}

/// What a start found of the groups it took back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verified {
    /// Groups whose worker answered.
    pub answered: usize,
    /// Groups whose process was gone and was started again.
    pub started: usize,
    /// Groups whose worker did not answer and may live.
    pub silent: usize,
    /// Groups whose process was gone and did not start again.
    pub dropped: usize,
}

#[derive(Debug, Default)]
struct State {
    groups: BTreeMap<Uuid, Group>,
    /// Whether groups were taken back and recovery has not ended: no silence is ended before.
    recovering: bool,
    /// Groups that hold nothing and take nothing, whose process is still to be stopped.
    stopping: Vec<WorkerGroup>,
    assigned: BTreeMap<ExecutionKey, Uuid>,
    active: Option<WorkerVersion>,
    candidate: Option<WorkerVersion>,
    failed: Option<WorkerVersion>,
}

/// The egress worker supervisor.
pub struct EgressSupervisor {
    dir: PathBuf,
    settings: SupervisorSettings,
    boot_id: String,
    launcher: Arc<dyn WorkerLauncher>,
    state: Mutex<State>,
}

impl std::fmt::Debug for EgressSupervisor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EgressSupervisor")
            .field("dir", &self.dir)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl State {
    /// Holds `id` no more: its process is owed a stop, and its executions have no place.
    fn drop_group(&mut self, id: &Uuid) {
        if let Some(group) = self.groups.remove(id) {
            for execution in &group.executions {
                self.assigned.remove(execution);
            }
            self.stopping.push(group.record);
        }
    }
}

fn io_error(what: &str, path: &Path, error: std::io::Error) -> BoxError {
    BoxError::new(crate::error::EngineError::Io {
        what: "keep an egress worker group's record",
        path: path.to_path_buf(),
        error: std::io::Error::new(error.kind(), format!("{what}: {error}")),
        location: snafu::location!(),
    })
}

impl EgressSupervisor {
    /// The supervisor of the groups recorded under `dir` (`<system_dir>/egress-workers`), in the
    /// boot `boot_id` of the host.
    pub fn new(
        dir: impl Into<PathBuf>,
        settings: SupervisorSettings,
        boot_id: impl Into<String>,
        launcher: Arc<dyn WorkerLauncher>,
    ) -> Self {
        EgressSupervisor {
            dir: dir.into(),
            settings,
            boot_id: boot_id.into(),
            launcher,
            state: Mutex::new(State::default()),
        }
    }

    fn groups_dir(&self) -> PathBuf {
        self.dir.join(GROUPS_DIR)
    }

    /// Reads every group record of this boot of the host back: each is held under its version,
    /// the newest version recorded active and its groups prepared, the older ones closed. None
    /// is ready before [`EgressSupervisor::verify`] heard its worker. Answers the groups taken
    /// back.
    pub fn recover(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(self.groups_dir()) else {
            return 0;
        };
        let mut state = self.state.lock();
        let (mut taken, mut gone) = (0, 0);
        let now = Instant::now();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let record = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<WorkerGroup>(&bytes).ok())
                .filter(WorkerGroup::check);
            let Some(record) = record else {
                tracing::warn!(path = %path.display(), "an egress group record is invalid");
                continue;
            };
            if record.boot_id != self.boot_id {
                if let Err(error) = std::fs::remove_file(&path) {
                    tracing::warn!(path = %path.display(), %error, "the record of an egress group of an earlier boot was not removed");
                }
                gone += 1;
                continue;
            }
            state.groups.insert(
                record.id,
                Group {
                    record,
                    state: GroupState::Prepared,
                    silent_since: Some(now),
                    executions: Vec::new(),
                },
            );
            taken += 1;
        }
        state.recovering = taken > 0;
        if gone > 0 {
            tracing::info!(
                gone,
                "the egress groups of an earlier boot of the host are dropped"
            );
        }
        // The newest group's version was active: its groups take executions again.
        let newest = state
            .groups
            .values()
            .next_back()
            .map(|group| WorkerVersion {
                version: group.record.version.clone(),
                binary: group.record.binary.clone(),
            });
        if state.active.is_none() {
            state.active = newest;
        }
        // A group of an older version keeps the executions its worker serves, takes no new
        // one, and stops after its last ends.
        let active = state.active.as_ref().map(|active| active.version.clone());
        for group in state.groups.values_mut() {
            if Some(&group.record.version) != active.as_ref() {
                group.state = GroupState::Closed;
            }
        }
        taken
    }

    /// Finds out which of the groups taken back have a worker: `answers` asks one group's, for
    /// a bounded time, and several are asked at once. One that answers is ready. Of one that
    /// does not, the service manager is asked: a process that is gone is started again under
    /// the group's own name and version, and a group whose process does not start is dropped,
    /// so what it served is placed as it comes. A process that may live is left alone, silent:
    /// a second one must never own its executions.
    pub fn verify(&self, answers: &(dyn Fn(&WorkerGroup) -> bool + Sync)) -> Verified {
        #[derive(Clone, Copy)]
        enum Found {
            Answered,
            Started,
            Silent,
            Dropped,
        }
        let groups: Vec<WorkerGroup> = {
            let state = self.state.lock();
            state.groups.values().map(|g| g.record.clone()).collect()
        };
        let look = |record: &WorkerGroup| {
            if answers(record) {
                return Found::Answered;
            }
            if !self.launcher.is_gone(&record.unit) {
                return Found::Silent;
            }
            match self.launcher.start(record) {
                Ok(()) => Found::Started,
                Err(error) => {
                    tracing::warn!(group = %record.id, %error, "an egress worker that was gone did not start again: its group is dropped");
                    Found::Dropped
                }
            }
        };
        let mut verified = Verified::default();
        for some in groups.chunks(VERIFIED_AT_ONCE) {
            let found: Vec<Found> = std::thread::scope(|scope| {
                let asked: Vec<_> = some
                    .iter()
                    .map(|record| scope.spawn(|| look(record)))
                    .collect();
                // A look that ended without an answer told nothing of its worker.
                asked
                    .into_iter()
                    .map(|asked| asked.join().unwrap_or(Found::Silent))
                    .collect()
            });
            let mut state = self.state.lock();
            for (record, found) in some.iter().zip(found) {
                match found {
                    Found::Answered => verified.answered += 1,
                    Found::Started => verified.started += 1,
                    Found::Silent => {
                        tracing::warn!(group = %record.id, unit = %record.unit, "an egress worker does not answer and may live: its group takes no new execution, and what it serves stays with it");
                        verified.silent += 1;
                        continue;
                    }
                    Found::Dropped => {
                        verified.dropped += 1;
                        state.drop_group(&record.id);
                        continue;
                    }
                }
                if let Some(group) = state.groups.get_mut(&record.id) {
                    group.silent_since = None;
                }
            }
        }
        verified
    }

    /// Whether the worker of `group` is heard. A group that is not ready takes no new
    /// execution and keeps the ones it has.
    pub fn set_ready(&self, group: &Uuid, ready: bool) {
        let mut state = self.state.lock();
        let Some(group) = state.groups.get_mut(group) else {
            return;
        };
        match (ready, group.silent_since) {
            (true, Some(since)) => {
                group.silent_since = None;
                tracing::info!(group = %group.record.id, after_ms = since.elapsed().as_millis(), "an egress worker is heard again");
            }
            (false, None) => {
                group.silent_since = Some(Instant::now());
                tracing::warn!(group = %group.record.id, unit = %group.record.unit, executions = group.executions.len(), "an egress worker is not heard: its group takes no new execution");
            }
            _ => {}
        }
    }

    /// Takes back the place `execution` holds in `group`, whose worker served it when this
    /// process took the group back: memory alone, whatever the group's version and however
    /// full it is, because an execution stays in the group that serves it. Answers whether the
    /// execution's place is in `group`: false where nothing records the group, or the
    /// execution has a place in another.
    pub fn adopt(&self, execution: ExecutionKey, group: Uuid) -> bool {
        let mut state = self.state.lock();
        if let Some(held) = state.assigned.get(&execution) {
            return *held == group;
        }
        let Some(entry) = state.groups.get_mut(&group) else {
            return false;
        };
        entry.executions.push(execution);
        state.assigned.insert(execution, group);
        true
    }

    /// The installed executable and settings form `version`: a candidate until one of its
    /// groups is prepared. A version whose candidate failed is not tried again.
    pub fn offer_version(&self, version: WorkerVersion) {
        let mut state = self.state.lock();
        if state.active.as_ref() == Some(&version) || state.failed.as_ref() == Some(&version) {
            return;
        }
        state.candidate = Some(version);
    }

    /// The active version.
    pub fn active(&self) -> Option<WorkerVersion> {
        self.state.lock().active.clone()
    }

    /// Whether an execution placed now finds a place: a ready group of the active version has
    /// room. What a node needs before it takes a networked create.
    pub fn has_place(&self) -> bool {
        let state = self.state.lock();
        let Some(active) = &state.active else {
            return false;
        };
        let max = self.settings.max_executions.max(1);
        state.groups.values().any(|group| group.takes(active, max))
    }

    /// Takes a place for `execution` in a ready group of the active version; memory alone. An
    /// execution that has a place keeps it, whether its group is ready or not.
    pub fn assign(&self, execution: ExecutionKey) -> Result<Uuid, AssignRefusal> {
        let mut state = self.state.lock();
        if let Some(group) = state.assigned.get(&execution) {
            return Ok(*group);
        }
        let Some(active) = state.active.clone() else {
            return Err(AssignRefusal::NoVersion);
        };
        let max = self.settings.max_executions.max(1);
        // The fullest group with a place, so empty groups stay spare.
        let chosen = state
            .groups
            .values()
            .filter(|group| group.takes(&active, max))
            .max_by_key(|group| group.executions.len())
            .map(|group| group.record.id)
            .ok_or(AssignRefusal::NoPlace)?;
        if let Some(group) = state.groups.get_mut(&chosen) {
            group.executions.push(execution);
        }
        state.assigned.insert(execution, chosen);
        Ok(chosen)
    }

    /// The worker answered the retirement of `execution`'s last admission: its place is free,
    /// in memory alone. A closed group with no execution left goes; [`EgressSupervisor::tend`]
    /// stops its process.
    pub fn release(&self, execution: &ExecutionKey) {
        let mut state = self.state.lock();
        let Some(id) = state.assigned.remove(execution) else {
            return;
        };
        let Some(group) = state.groups.get_mut(&id) else {
            return;
        };
        group.executions.retain(|held| held != execution);
        if group.state == GroupState::Closed && group.executions.is_empty() {
            state.drop_group(&id);
        }
    }

    /// Recovery restated every execution the node holds, each taken back in its group. A closed
    /// group that holds none is owed nothing and is let go, and a silence counts from now: until
    /// here no feed was dialled to a worker that had not said what it serves. Answers the groups
    /// let go.
    pub fn recovered(&self) -> usize {
        let mut state = self.state.lock();
        state.recovering = false;
        let now = Instant::now();
        for group in state.groups.values_mut() {
            group.silent_since = group.silent_since.map(|_| now);
        }
        let idle: Vec<Uuid> = state
            .groups
            .iter()
            .filter(|(_, group)| group.state == GroupState::Closed && group.executions.is_empty())
            .map(|(id, _)| *id)
            .collect();
        for id in &idle {
            state.drop_group(id);
        }
        idle.len()
    }

    /// The group that holds `execution`'s place, where one does.
    pub fn group_of(&self, execution: &ExecutionKey) -> Option<Uuid> {
        self.state.lock().assigned.get(execution).copied()
    }

    /// The executions placed in `group`, in the order they were placed: what a new feed to its
    /// worker replays.
    pub fn executions_of(&self, group: &Uuid) -> Vec<ExecutionKey> {
        self.state
            .lock()
            .groups
            .get(group)
            .map(|group| group.executions.clone())
            .unwrap_or_default()
    }

    /// How the groups and their places stand.
    pub fn census(&self) -> GroupCensus {
        let state = self.state.lock();
        let max = self.settings.max_executions.max(1);
        let mut census = GroupCensus {
            stopping: state.stopping.len(),
            ..GroupCensus::default()
        };
        for group in state.groups.values() {
            census.used += group.executions.len();
            if !group.ready() {
                census.silent += 1;
            } else if group.state == GroupState::Closed {
                census.draining += 1;
            } else {
                census.ready += 1;
                census.free += max.saturating_sub(group.executions.len());
            }
        }
        census
    }

    /// The groups whose worker is heard.
    pub fn ready_groups(&self) -> Vec<WorkerGroup> {
        let state = self.state.lock();
        let ready = state.groups.values().filter(|group| group.ready());
        ready.map(|group| group.record.clone()).collect()
    }

    /// The record of `group`, where the supervisor holds it.
    pub fn record_of(&self, group: &Uuid) -> Option<WorkerGroup> {
        let state = self.state.lock();
        state.groups.get(group).map(|group| group.record.clone())
    }

    /// The groups the supervisor holds: (group, version, executions, takes new ones).
    pub fn groups(&self) -> Vec<(Uuid, String, usize, bool)> {
        self.state
            .lock()
            .groups
            .values()
            .map(|group| {
                (
                    group.record.id,
                    group.record.version.clone(),
                    group.executions.len(),
                    group.state == GroupState::Prepared,
                )
            })
            .collect()
    }

    /// One pass over what is owed, off the create path, at `now`: the processes of groups that
    /// went are stopped, each record removed only once its process is gone, and a silence of
    /// [`SILENT_FOR`] ends, once recovery did. A group with executions gets a new process under its own name: the
    /// feed states its admissions to it again. Where that process does not start, the old one is
    /// gone all the same, so the group goes and its executions are free to be placed in another.
    /// An empty group goes too, since [`prepare`] replaces it.
    ///
    /// [`prepare`]: EgressSupervisor::prepare
    pub fn tend(&self, now: Instant) {
        let recovering = self.state.lock().recovering;
        let due = |group: &Group| {
            !recovering
                && group
                    .silent_since
                    .is_some_and(|since| now.saturating_duration_since(since) >= SILENT_FOR)
        };
        let silent: Vec<WorkerGroup> = {
            let mut state = self.state.lock();
            let (serving, empty): (Vec<&Group>, Vec<&Group>) = state
                .groups
                .values()
                .filter(|group| due(group))
                .partition(|group| !group.executions.is_empty());
            let serving = serving.iter().map(|group| group.record.clone()).collect();
            let empty: Vec<Uuid> = empty.iter().map(|group| group.record.id).collect();
            for id in &empty {
                tracing::warn!(group = %id, "an egress group whose worker stays silent serves nothing: it is stopped");
                state.drop_group(id);
            }
            serving
        };
        for record in silent {
            // It may have been heard while the ones before it were seen to.
            if !self.state.lock().groups.get(&record.id).is_some_and(due) {
                continue;
            }
            tracing::warn!(group = %record.id, unit = %record.unit, "an egress worker that serves executions stays silent: it gets a new process");
            if let Err(error) = self.launcher.stop(&record.unit) {
                // It may live still: a second process must never own what it serves.
                tracing::warn!(group = %record.id, %error, "a silent egress worker did not stop: it is tried again");
                if let Some(group) = self.state.lock().groups.get_mut(&record.id) {
                    group.silent_since = Some(now);
                }
                continue;
            }
            let started = self.launcher.start(&record);
            let mut state = self.state.lock();
            match started {
                Ok(()) => {
                    if let Some(group) = state.groups.get_mut(&record.id) {
                        group.silent_since = None;
                    }
                }
                Err(error) => {
                    tracing::warn!(group = %record.id, %error, "a silent egress worker did not start again: what it served goes to other groups");
                    state.drop_group(&record.id);
                }
            }
        }
        let stopping = self.state.lock().stopping.clone();
        for record in stopping {
            if let Err(error) = self.launcher.stop(&record.unit) {
                // Its record stays, so that a restart finds the process too.
                tracing::warn!(unit = %record.unit, %error, "an egress worker did not stop: it is tried again");
                continue;
            }
            self.remove_record(&record.id);
            let stopping = &mut self.state.lock().stopping;
            stopping.retain(|other| other.id != record.id);
        }
    }

    fn remove_record(&self, id: &Uuid) {
        let path = self.groups_dir().join(format!("{id}.json"));
        if let Err(error) = std::fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %path.display(), %error, "an egress group's record was not removed");
        }
    }

    fn write_record(&self, record: &WorkerGroup) -> Result<(), BoxError> {
        let dir = self.groups_dir();
        std::fs::create_dir_all(&dir).map_err(|error| io_error("create", &dir, error))?;
        let path = dir.join(format!("{}.json", record.id));
        let staged = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(record)
            .map_err(|error| io_error("encode", &path, std::io::Error::other(error.to_string())))?;
        std::fs::write(&staged, bytes)
            .and_then(|()| std::fs::rename(&staged, &path))
            .map_err(|error| io_error("write", &path, error))
    }

    /// One step of preparation, off the create path: a candidate version prepares a group and
    /// becomes active, else the active version is brought to its spare groups, one group at a
    /// time and within the process bound. Answers whether a group was started.
    pub fn prepare(&self) -> Result<bool, BoxError> {
        let (version, candidate) = {
            let state = self.state.lock();
            let empty = |ready: bool| {
                let of_active = |group: &&Group| {
                    group.state == GroupState::Prepared
                        && group.executions.is_empty()
                        && group.ready() == ready
                        && state
                            .active
                            .as_ref()
                            .is_some_and(|active| active.version == group.record.version)
                };
                state.groups.values().filter(of_active).count()
            };
            if state.groups.len() + state.stopping.len() >= self.settings.max_processes.max(1) {
                return Ok(false);
            }
            let spares = self.settings.spare_groups.max(1);
            match (&state.candidate, &state.active) {
                (Some(candidate), _) => (candidate.clone(), true),
                // Silent spares are replaced once: a version whose workers end as they start costs
                // no more processes than twice the spares.
                (None, Some(active)) if empty(true) < spares && empty(false) < 2 * spares => {
                    (active.clone(), false)
                }
                _ => return Ok(false),
            }
        };
        let id = Uuid::now_v7();
        let record = WorkerGroup {
            schema: GROUP_SCHEMA,
            id,
            version: version.version.clone(),
            binary: version.binary.clone(),
            unit: self.launcher.unit_of(&id),
            boot_id: self.boot_id.clone(),
        };
        // The record first: a restart finds every group that could hold an execution.
        self.write_record(&record)?;
        if let Err(error) = self.launcher.start(&record) {
            // A refused start may have left its unit, restarting by its policy, and the record
            // is the only thing that names it: the unit is stopped before the record goes.
            match self.launcher.stop(&record.unit) {
                Ok(()) => self.remove_record(&id),
                Err(stop) => {
                    let unit = &record.unit;
                    tracing::warn!(%unit, error = %stop, "a refused egress worker did not stop: it is tried again");
                    self.state.lock().stopping.push(record);
                }
            }
            if candidate {
                let mut state = self.state.lock();
                state.candidate = None;
                state.failed = Some(version);
            }
            return Err(error);
        }
        let retired = {
            let mut state = self.state.lock();
            state.groups.insert(
                id,
                Group {
                    record,
                    state: GroupState::Prepared,
                    // The service manager answered once the worker said that it serves.
                    silent_since: None,
                    executions: Vec::new(),
                },
            );
            if candidate {
                state.candidate = None;
                state.failed = None;
                state.active = Some(version.clone());
                // The older groups take no new execution; an empty one goes now.
                let mut retired = Vec::new();
                for group in state.groups.values_mut() {
                    if group.record.version != version.version {
                        group.state = GroupState::Closed;
                        if group.executions.is_empty() {
                            retired.push(group.record.id);
                        }
                    }
                }
                for id in &retired {
                    state.drop_group(id);
                }
                retired.len()
            } else {
                0
            }
        };
        if candidate {
            // The line an operator reads to know from when a changed executable, settings or
            // denial file judges: executions placed from now on, and none placed before.
            tracing::info!(
                version = %version.version,
                stopped = retired,
                "an egress worker version takes the executions placed from now on"
            );
        }
        Ok(true)
    }

    /// Prepares until nothing is owed or a start fails; answers the groups started.
    pub fn prepare_all(&self) -> usize {
        let mut started = 0;
        loop {
            match self.prepare() {
                Ok(true) => started += 1,
                Ok(false) => return started,
                Err(error) => {
                    tracing::warn!(%error, "an egress worker group did not start");
                    return started;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "egress.test.rs"]
mod tests;
