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
//!   version ready, starting one at a time off the create path, within the process bound; an
//!   empty group beyond them goes after [`EMPTY_FOR`]. A group's record (`groups/<uuid>.json`)
//!   is written before its process starts, so a restart finds every group that could hold an
//!   execution, and it goes once the process stopped.
//! - **Versions**: a version offered is a candidate. It takes over once as many of its groups as
//!   there are spares were heard, or with its first one where the active version has no place.
//!   Older groups keep their executions and take no new one. For [`WAY_BACK`] after that the
//!   replaced version's empty groups stay: where no group of the new version is heard, the old
//!   one is active again. A candidate none of whose workers is heard is not tried again.
//! - **Recovery** reads every group record back; an invalid one is skipped and logged, and one
//!   of an earlier boot of the host is removed, for no process outlived that. A record says
//!   nothing of its process: [`EgressSupervisor::verify`] asks every worker, starts the ones
//!   the service manager says are gone, and leaves a silent one as it is. An execution a
//!   group's worker still serves is taken back in that group ([`EgressSupervisor::adopt`]), so
//!   a restart moves no execution.

use std::collections::{BTreeMap, BTreeSet};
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

/// How long an empty group beyond the spares is kept: a burst that comes again finds it.
pub const EMPTY_FOR: Duration = Duration::from_secs(300);

/// How long the empty groups of a replaced version stay for a way back.
pub const WAY_BACK: Duration = Duration::from_secs(60);

/// How long no worker of a version that took over is heard before the replaced one is active
/// again: past the restart of a worker that ended.
pub const BACK_AFTER: Duration = Duration::from_secs(10);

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
    /// The units of this node's groups that the service manager holds, recorded or not.
    fn units(&self) -> Vec<String>;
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

#[derive(Clone, Debug)]
struct Group {
    record: WorkerGroup,
    /// Since when its worker is not heard; none while the group is ready.
    silent_since: Option<Instant>,
    /// Whether its worker was ever heard, beyond the start that said so.
    heard: bool,
    /// Whether an earlier process of the node prepared it: its worker may serve what this one
    /// does not know of.
    taken_back: bool,
    /// Since when it holds no execution, where it holds none.
    empty_since: Instant,
    executions: Vec<ExecutionKey>,
}

impl Group {
    fn new(record: WorkerGroup, silent_since: Option<Instant>, now: Instant) -> Self {
        Group {
            record,
            silent_since,
            heard: false,
            taken_back: false,
            empty_since: now,
            executions: Vec::new(),
        }
    }

    fn ready(&self) -> bool {
        self.silent_since.is_none()
    }

    fn is_of(&self, version: &WorkerVersion) -> bool {
        self.record.version == version.version && self.record.binary == version.binary
    }

    /// Whether it is ready and holds no execution.
    fn is_spare(&self) -> bool {
        self.ready() && self.executions.is_empty()
    }

    /// Whether it takes a new execution, with at most `max` in a group.
    fn takes(&self, active: &WorkerVersion, max: usize) -> bool {
        self.ready() && self.is_of(active) && self.executions.len() < max
    }

    /// Whether its silence lasted [`SILENT_FOR`] at `now`.
    fn is_lost(&self, now: Instant) -> bool {
        self.silent_since
            .is_some_and(|since| now.saturating_duration_since(since) >= SILENT_FOR)
    }
}

/// A process to stop: a group's that went, or one no record names.
#[derive(Clone, Debug)]
struct Stop {
    unit: String,
    record: Option<WorkerGroup>,
}

impl Stop {
    fn of(record: WorkerGroup) -> Self {
        Stop {
            unit: record.unit.clone(),
            record: Some(record),
        }
    }
}

/// What the files retained for the workers are kept for: the versions and the executables that a
/// group or a coming one runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// Versions, by their digest.
    pub versions: BTreeSet<String>,
    /// Executables, by their digest.
    pub binaries: BTreeSet<String>,
}

/// How the groups and their places stand, for the node's metrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupCensus {
    /// Groups of the active version whose worker is heard.
    pub ready: usize,
    /// Groups whose worker is not heard, of any version.
    pub silent: usize,
    /// Groups of a version that has not taken over yet.
    pub preparing: usize,
    /// Groups of an older version that serve on, or wait a while for a way back.
    pub draining: usize,
    /// Whether a new version waits because every process serves executions.
    pub blocked: bool,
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
    /// Processes still to be stopped, of groups that hold nothing and take nothing.
    stopping: Vec<Stop>,
    assigned: BTreeMap<ExecutionKey, Uuid>,
    /// The version that takes new executions.
    active: Option<WorkerVersion>,
    /// The version offered last, until it takes over or fails.
    candidate: Option<WorkerVersion>,
    /// The version the active one replaced, and when: active again where the new one fails.
    previous: Option<(WorkerVersion, Instant)>,
    /// The version that failed last: it is not tried again.
    failed: Option<WorkerVersion>,
    /// Whether the candidate has no process and finds no room for one.
    blocked: bool,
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

fn io_error(what: &str, path: &Path, error: std::io::Error) -> BoxError {
    BoxError::new(crate::error::EngineError::Io {
        what: "keep an egress worker group's record",
        path: path.to_path_buf(),
        error: std::io::Error::new(error.kind(), format!("{what}: {error}")),
        location: snafu::location!(),
    })
}

impl State {
    /// Holds `id` no more: its process is owed a stop, and its executions have no place.
    fn drop_group(&mut self, id: &Uuid) {
        if let Some(group) = self.groups.remove(id) {
            for execution in &group.executions {
                self.assigned.remove(execution);
            }
            self.stopping.push(Stop::of(group.record));
        }
    }

    /// Whether empty groups of `group`'s version are kept: the active version's, the
    /// candidate's and, for a while, the replaced one's.
    fn keeps(&self, group: &Group) -> bool {
        let previous = self.previous.as_ref().map(|(version, _)| version);
        [self.active.as_ref(), self.candidate.as_ref(), previous]
            .into_iter()
            .flatten()
            .any(|version| group.is_of(version))
    }

    /// Lets the empty groups of every version go that is kept no more; answers how many. None
    /// before recovery ended: until then a group may serve what nobody restated yet.
    fn drop_unkept(&mut self) -> usize {
        if self.recovering {
            return 0;
        }
        let unkept: Vec<Uuid> = self
            .groups
            .iter()
            .filter(|(_, group)| group.executions.is_empty() && !self.keeps(group))
            .map(|(id, _)| *id)
            .collect();
        for id in &unkept {
            self.drop_group(id);
        }
        unkept.len()
    }

    /// Whether a ready group of the active version has room, with at most `max` in a group.
    fn has_place(&self, max: usize) -> bool {
        let active = self.active.as_ref();
        active.is_some_and(|active| self.groups.values().any(|group| group.takes(active, max)))
    }

    /// The groups that `counts`.
    fn count(&self, counts: impl Fn(&Group) -> bool) -> usize {
        self.groups.values().filter(|group| counts(group)).count()
    }

    /// Whether one more process fits in the bound; where none does, an empty group that `wanted`
    /// does not need gives its place up, one at a time: the place is there once its process
    /// stopped. An active version that is to be replaced keeps its last group with room, unless
    /// `wanted` has no group and nothing else could go.
    fn has_room(&mut self, wanted: &WorkerVersion, settings: SupervisorSettings) -> bool {
        if self.groups.len() + self.stopping.len() < settings.max_processes.max(1) {
            return true;
        }
        // Until recovery ended, a group may serve what nobody restated yet. And a version whose
        // workers are not heard yet takes no more places from one whose workers are.
        let unheard = |group: &Group| group.is_of(wanted) && !group.heard;
        if self.recovering || !self.stopping.is_empty() || self.count(unheard) > 0 {
            return false;
        }
        let max = settings.max_executions.max(1);
        let active = self.active.clone();
        let takes = |group: &Group| {
            let active = active.as_ref();
            active.is_some_and(|active| group.takes(active, max))
        };
        let last = self.count(takes) <= 1;
        let first = self.count(|group| group.is_of(wanted)) == 0;
        let empty = self.groups.values();
        let victim = empty
            .filter(|group| group.executions.is_empty() && !group.is_of(wanted))
            .filter(|group| !takes(group) || !last || first)
            // One that takes nothing goes first, and then the one that was empty the longest.
            .min_by_key(|group| (takes(group), group.empty_since))
            .map(|group| (group.record.id, takes(group) && last));
        if let Some((id, was_last)) = victim {
            if was_last {
                tracing::warn!(group = %id, version = %wanted.version, "network.native.workers.max_processes leaves no process for a new egress worker version: the last empty group makes room, and a start is refused until the new one is heard");
            }
            self.drop_group(&id);
        }
        false
    }

    /// The candidate takes the executions placed from now on, once as many of its groups are
    /// heard as there are spares, or as the active version has with room where no more fit
    /// (`full`). One group that is ready is enough where the active version has no place at all.
    fn take_over(&mut self, settings: SupervisorSettings, full: bool, now: Instant) {
        let Some(candidate) = &self.candidate else {
            return;
        };
        let max = settings.max_executions.max(1);
        let ready = self.count(|group| group.is_spare() && group.is_of(candidate));
        let heard = self.count(|group| group.heard && group.is_spare() && group.is_of(candidate));
        let active = self.active.as_ref();
        let old = self.count(|group| active.is_some_and(|active| group.takes(active, max)));
        let warm = heard >= settings.spare_groups.max(1) || (full && heard > 0 && heard >= old);
        if !(warm || (old == 0 && ready > 0)) {
            return;
        }
        let candidate = self.candidate.take();
        // The line an operator reads to know from when a changed executable, setting or list
        // judges: executions placed from now on, and none placed before.
        tracing::info!(
            version = candidate.as_ref().map(|version| version.version.as_str()),
            binary = candidate.as_ref().map(|version| version.binary.as_str()),
            groups = ready,
            "an egress worker version takes the executions placed from now on"
        );
        self.previous = self.active.take().map(|version| (version, now));
        self.active = candidate;
        self.failed = None;
        self.drop_unkept();
    }

    /// The candidate failed: it is not tried again, and its groups go.
    fn fail_candidate(&mut self) {
        if let Some(candidate) = self.candidate.take() {
            tracing::warn!(version = %candidate.version, "an egress worker version failed and is not tried again: the active one serves on");
            self.failed = Some(candidate);
            self.drop_unkept();
        }
    }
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
    /// the newest version recorded active. A group of an older one keeps the executions its
    /// worker serves, takes no new one, and stops after its last ends. None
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
            let id = record.id;
            let group = Group {
                taken_back: true,
                ..Group::new(record, Some(now), now)
            };
            state.groups.insert(id, group);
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
        let held = self.launcher.units();
        let groups: Vec<WorkerGroup> = {
            let mut state = self.state.lock();
            let groups: Vec<_> = state.groups.values().map(|g| g.record.clone()).collect();
            // A unit whose record is gone is known to nobody: it would run for good.
            for unit in held {
                if groups.iter().all(|group| group.unit != unit) {
                    tracing::warn!(%unit, "an egress worker's unit has no record: it is stopped");
                    let record = None;
                    state.stopping.push(Stop { unit, record });
                }
            }
            groups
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
                    group.heard = matches!(found, Found::Answered);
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
        group.heard |= ready;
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

    /// The installed executable, settings and lists form `version`: a candidate until it takes
    /// over. A version that failed is not tried again, and one that is active again, a change
    /// taken back, ends the candidate there is.
    pub fn offer_version(&self, version: WorkerVersion) {
        let mut state = self.state.lock();
        if state.failed.as_ref() == Some(&version) || state.candidate.as_ref() == Some(&version) {
            return;
        }
        state.candidate = (state.active.as_ref() != Some(&version)).then_some(version);
        state.drop_unkept();
    }

    /// The active version.
    pub fn active(&self) -> Option<WorkerVersion> {
        self.state.lock().active.clone()
    }

    /// Whether an execution placed now finds a place: a ready group of the active version has
    /// room. What a node needs before it takes a networked create.
    pub fn has_place(&self) -> bool {
        self.state
            .lock()
            .has_place(self.settings.max_executions.max(1))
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
    /// in memory alone. An older version's group with no execution left goes;
    /// [`EgressSupervisor::tend`] stops its process.
    pub fn release(&self, execution: &ExecutionKey) {
        let mut state = self.state.lock();
        let Some(id) = state.assigned.remove(execution) else {
            return;
        };
        let Some(group) = state.groups.get_mut(&id) else {
            return;
        };
        group.executions.retain(|held| held != execution);
        group.empty_since = Instant::now();
        state.drop_unkept();
    }

    /// Recovery restated every execution the node holds, each taken back in its group. An older
    /// version's group that holds none is owed nothing and is let go, and a silence counts from now: until
    /// here no feed was dialled to a worker that had not said what it serves. Answers the groups
    /// let go.
    pub fn recovered(&self) -> usize {
        let mut state = self.state.lock();
        state.recovering = false;
        let now = Instant::now();
        for group in state.groups.values_mut() {
            group.silent_since = group.silent_since.map(|_| now);
        }
        state.drop_unkept()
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
            blocked: state.blocked,
            ..GroupCensus::default()
        };
        for group in state.groups.values() {
            census.used += group.executions.len();
            let is_of = |version: &Option<WorkerVersion>| {
                version.as_ref().is_some_and(|version| group.is_of(version))
            };
            if !group.ready() {
                census.silent += 1;
            } else if is_of(&state.active) {
                census.ready += 1;
                census.free += max.saturating_sub(group.executions.len());
            } else if is_of(&state.candidate) {
                census.preparing += 1;
            } else {
                census.draining += 1;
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

    /// The groups the supervisor holds: (group, version, executions, is of the active version).
    pub fn groups(&self) -> Vec<(Uuid, String, usize, bool)> {
        let state = self.state.lock();
        let active = state.active.as_ref();
        let of = |group: &Group| {
            (
                group.record.id,
                group.record.version.clone(),
                group.executions.len(),
                active.is_some_and(|active| group.is_of(active)),
            )
        };
        state.groups.values().map(of).collect()
    }

    /// The groups an earlier process of the node prepared.
    pub fn taken_back(&self) -> Vec<Uuid> {
        let state = self.state.lock();
        let groups = state.groups.values().filter(|group| group.taken_back);
        groups.map(|group| group.record.id).collect()
    }

    /// The groups on record: every one that may have a process. A group's record is there before its
    /// process is started, and goes once that is gone.
    pub fn recorded(&self) -> std::io::Result<BTreeSet<Uuid>> {
        let mut groups = BTreeSet::new();
        for entry in std::fs::read_dir(self.groups_dir())? {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let name = path.file_stem().and_then(|name| name.to_str());
                groups.extend(name.and_then(|name| Uuid::parse(name).ok()));
            }
        }
        Ok(groups)
    }

    /// What the retained files are kept for: every group, one whose process is still to be
    /// stopped included, and the versions that groups may be started of.
    pub fn named(&self) -> Named {
        let state = self.state.lock();
        let mut named = Named::default();
        let previous = state.previous.as_ref().map(|(version, _)| version);
        let versions = [state.active.as_ref(), state.candidate.as_ref(), previous];
        for WorkerVersion { version, binary } in versions.into_iter().flatten() {
            named.versions.insert(version.clone());
            named.binaries.insert(binary.clone());
        }
        for record in state.groups.values().map(|group| &group.record).chain(
            state
                .stopping
                .iter()
                .filter_map(|stop| stop.record.as_ref()),
        ) {
            named.versions.insert(record.version.clone());
            named.binaries.insert(record.binary.clone());
        }
        named
    }

    /// One pass over what is owed, off the create path, at `now`: the processes of groups that
    /// went are stopped, each record removed only once its process is gone, and a silence of
    /// [`SILENT_FOR`] ends, once recovery did. A group with executions gets a new process under its own name: the
    /// feed states its admissions to it again. Where that process does not start, the old one is
    /// gone all the same, so the group goes and its executions are free to be placed in another.
    /// An empty group goes too, since [`prepare`] replaces it.
    ///
    /// Answers how many processes stopped for good.
    ///
    /// [`prepare`]: EgressSupervisor::prepare
    pub fn tend(&self, now: Instant) -> usize {
        let silent = self.look_over(now);
        for record in silent {
            // It may have been heard while the ones before it were seen to.
            let lost = |group: &Group| group.is_lost(now);
            if !self.state.lock().groups.get(&record.id).is_some_and(lost) {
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
        let mut stopped = 0;
        for Stop { unit, record } in stopping {
            if let Err(error) = self.launcher.stop(&unit) {
                // Its record stays, so that a restart finds the process too.
                tracing::warn!(%unit, %error, "an egress worker did not stop: it is tried again");
                continue;
            }
            if let Some(record) = &record {
                self.remove_record(&record.id);
            }
            let stopping = &mut self.state.lock().stopping;
            stopping.retain(|other| other.unit != unit);
            stopped += 1;
        }
        stopped
    }

    /// Settles what a look at `now` says of the versions and the groups, in memory alone; answers
    /// the groups that serve executions and whose silence lasted too long. Nothing before
    /// recovery ended.
    fn look_over(&self, now: Instant) -> Vec<WorkerGroup> {
        let mut state = self.state.lock();
        if state.recovering {
            return Vec::new();
        }
        Self::look_back(&mut state, now);
        let is_of = |group: &Group, version: &Option<WorkerVersion>| {
            version.as_ref().is_some_and(|version| group.is_of(version))
        };
        let lost = |group: &&Group| group.is_lost(now);
        // A candidate whose worker started and was never heard says nothing better of the next.
        if state
            .groups
            .values()
            .filter(lost)
            .any(|group| !group.heard && is_of(group, &state.candidate))
        {
            state.fail_candidate();
        }
        let empty: Vec<Uuid> = state
            .groups
            .values()
            .filter(lost)
            .filter(|group| group.executions.is_empty())
            .map(|group| group.record.id)
            .collect();
        for id in &empty {
            tracing::warn!(group = %id, "an egress group whose worker stays silent serves nothing: it is stopped");
            state.drop_group(id);
        }
        // A burst's groups go once they were empty for a while, the longest empty ones first.
        let mut spares: Vec<(Instant, Uuid)> = state
            .groups
            .values()
            .filter(|group| group.is_spare() && is_of(group, &state.active))
            .map(|group| (group.empty_since, group.record.id))
            .collect();
        spares.sort_unstable();
        let beyond = spares
            .len()
            .saturating_sub(self.settings.spare_groups.max(1));
        for (since, id) in spares.into_iter().take(beyond) {
            if now.saturating_duration_since(since) >= EMPTY_FOR {
                state.drop_group(&id);
            }
        }
        let serving = state.groups.values().filter(lost);
        serving.map(|group| group.record.clone()).collect()
    }

    /// The replaced version is active again where the one that took over is heard no more for
    /// [`BACK_AFTER`]; after [`WAY_BACK`] its empty groups go.
    fn look_back(state: &mut State, now: Instant) {
        let (Some(active), Some((previous, since))) = (&state.active, &state.previous) else {
            return;
        };
        let served = state.count(|group| group.is_of(active) && group.ready() && group.heard);
        let silent = |since: Instant| now.saturating_duration_since(since) >= BACK_AFTER;
        let lost =
            state.count(|group| group.is_of(active) && group.silent_since.is_some_and(silent));
        let old = state.count(|group| group.is_of(previous) && group.ready());
        if served == 0 && lost > 0 && old > 0 {
            tracing::error!(
                version = %previous.version,
                failed = %active.version,
                "no egress worker of the version that took over is heard: the one before it takes the executions again"
            );
            state.failed = state.active.take();
            state.active = state.previous.take().map(|(version, _)| version);
            state.drop_unkept();
        } else if now.saturating_duration_since(*since) >= WAY_BACK {
            state.previous = None;
            state.drop_unkept();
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

    /// One step of preparation, off the create path: the candidate is brought to as many groups
    /// as there are spares and takes over once it may, else the active version is brought to its
    /// spare groups; one group at a time and within the process bound. Answers whether a group
    /// was started.
    pub fn prepare(&self) -> Result<bool, BoxError> {
        let Some(version) = self.next_start(Instant::now()) else {
            return Ok(false);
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
                    self.state.lock().stopping.push(Stop::of(record));
                }
            }
            let mut state = self.state.lock();
            if state.candidate.as_ref() == Some(&version) {
                state.fail_candidate();
            }
            return Err(error);
        }
        let now = Instant::now();
        let mut state = self.state.lock();
        // The service manager answered once the worker said that it serves.
        state.groups.insert(id, Group::new(record, None, now));
        state.take_over(self.settings, false, now);
        // Its version may have failed, or have been replaced, while it started.
        state.drop_unkept();
        Ok(true)
    }

    /// The version a group is to be started of now, where one is owed and has room; a candidate
    /// that may take over does.
    fn next_start(&self, now: Instant) -> Option<WorkerVersion> {
        let mut state = self.state.lock();
        let settings = self.settings;
        let spares = settings.spare_groups.max(1);
        state.take_over(settings, false, now);
        let mut blocked = false;
        let next = if let Some(candidate) = state.candidate.clone() {
            // Every one counts, heard or not: a bad version costs no process with each pass.
            let started = state.count(|group| group.is_of(&candidate));
            let owed = started < spares;
            if owed && state.has_room(&candidate, settings) {
                Some(candidate)
            } else {
                if owed && state.stopping.is_empty() {
                    state.take_over(settings, true, now);
                    blocked = state.candidate.is_some() && started == 0;
                }
                None
            }
        } else if let Some(active) = state.active.clone() {
            let empty = |group: &Group| group.executions.is_empty() && group.is_of(&active);
            let ready = state.count(|group| empty(group) && group.ready());
            let silent = state.count(|group| empty(group) && !group.ready());
            // Silent spares are replaced once: a version whose workers end as they start costs
            // no more processes than twice the spares.
            let owed = ready < spares && silent < 2 * spares;
            (owed && state.has_room(&active, settings)).then_some(active)
        } else {
            None
        };
        if blocked && !state.blocked {
            tracing::warn!(
                "a new egress worker version waits: every process of network.native.workers.max_processes serves executions"
            );
        }
        state.blocked = blocked;
        next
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
