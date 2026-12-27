//! The egress worker supervisor: the groups of VM executions whose TCP and UDP flows one egress
//! worker process owns, their assignment, the versions they run, and their processes, started
//! and stopped through a [`WorkerLauncher`] the composing binary provides.
//!
//! - **Assignment** takes a place of a prepared group of the active version: it updates memory
//!   alone, starts no process and writes no file. With no prepared place left it is refused as
//!   retryable, before the admission opens its gates. A place is released when the worker
//!   answers the execution's retirement.
//! - **Spares**: [`EgressSupervisor::prepare`] keeps the configured empty groups of the active
//!   version prepared, starting one at a time off the create path, within the process bound.
//!   A group's record (`groups/<uuid>.json`) is written before its process starts, so a restart
//!   finds every group that could hold an execution.
//! - **Versions**: a new version is a candidate until one of its groups is prepared; then it is
//!   active, the older groups take no new execution and each stops after its last one ends. A
//!   candidate whose start failed is not tried again until the version changes.
//! - **Recovery** reads every group record back; an invalid one is skipped and logged. An
//!   execution a group's worker still serves is taken back in that group
//!   ([`EgressSupervisor::adopt`]), so a restart moves no execution.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The schema of a group record.
pub const GROUP_SCHEMA: u32 = 1;

/// The supervisor's directory of group records under its directory.
pub const GROUPS_DIR: &str = "groups";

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
    /// Stops the process of the unit named `unit`.
    fn stop(&self, unit: &str) -> Result<(), BoxError>;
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
    /// No prepared group of the active version has a place: retryable once one is prepared.
    NoPlace,
    /// No version is active yet.
    NoVersion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GroupState {
    /// Its process runs and takes executions.
    Prepared,
    /// It is unhealthy, or of an older version: it takes no new execution.
    Closed,
}

#[derive(Debug)]
struct Group {
    record: WorkerGroup,
    state: GroupState,
    executions: Vec<ExecutionKey>,
}

#[derive(Debug, Default)]
struct State {
    groups: BTreeMap<Uuid, Group>,
    assigned: BTreeMap<ExecutionKey, Uuid>,
    active: Option<WorkerVersion>,
    candidate: Option<WorkerVersion>,
    failed: Option<WorkerVersion>,
}

/// The egress worker supervisor.
pub struct EgressSupervisor {
    dir: PathBuf,
    settings: SupervisorSettings,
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

impl EgressSupervisor {
    /// The supervisor of the groups recorded under `dir` (`<system_dir>/egress-workers`).
    pub fn new(
        dir: impl Into<PathBuf>,
        settings: SupervisorSettings,
        launcher: Arc<dyn WorkerLauncher>,
    ) -> Self {
        EgressSupervisor {
            dir: dir.into(),
            settings,
            launcher,
            state: Mutex::new(State::default()),
        }
    }

    fn groups_dir(&self) -> PathBuf {
        self.dir.join(GROUPS_DIR)
    }

    /// Reads every group record back: each is held under its version, the newest version
    /// recorded active and its groups prepared, the older ones closed. Answers the groups
    /// taken back.
    pub fn recover(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(self.groups_dir()) else {
            return 0;
        };
        let mut state = self.state.lock();
        let mut taken = 0;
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
            state.groups.insert(
                record.id,
                Group {
                    record,
                    state: GroupState::Prepared,
                    executions: Vec::new(),
                },
            );
            taken += 1;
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

    /// Whether an execution placed now finds a place: a prepared group of the active version
    /// has room. What a node needs before it takes a networked create.
    pub fn has_place(&self) -> bool {
        let state = self.state.lock();
        let Some(active) = &state.active else {
            return false;
        };
        let max = self.settings.max_executions.max(1);
        state.groups.values().any(|group| {
            group.state == GroupState::Prepared
                && group.record.version == active.version
                && group.executions.len() < max
        })
    }

    /// Takes a place for `execution` in a prepared group of the active version; memory alone.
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
            .filter(|group| {
                group.state == GroupState::Prepared
                    && group.record.version == active.version
                    && group.executions.len() < max
            })
            .max_by_key(|group| group.executions.len())
            .map(|group| group.record.id)
            .ok_or(AssignRefusal::NoPlace)?;
        if let Some(group) = state.groups.get_mut(&chosen) {
            group.executions.push(execution);
        }
        state.assigned.insert(execution, chosen);
        Ok(chosen)
    }

    /// The worker answered the retirement of `execution`'s last admission: its place is free. A
    /// closed group with no execution left is stopped.
    pub fn release(&self, execution: &ExecutionKey) {
        if let Some(group) = self.vacate(execution) {
            self.stop(&group);
        }
    }

    /// Frees the place of `execution` in memory alone, and answers the group that is owed a
    /// stop for it: a closed one with no execution left, which the supervisor holds no more.
    /// The caller stops it ([`EgressSupervisor::stop`]) once it holds no lock.
    #[must_use = "the group answered is owed a stop"]
    pub fn vacate(&self, execution: &ExecutionKey) -> Option<WorkerGroup> {
        let mut state = self.state.lock();
        let id = state.assigned.remove(execution)?;
        let group = state.groups.get_mut(&id)?;
        group.executions.retain(|held| held != execution);
        if group.state != GroupState::Closed || !group.executions.is_empty() {
            return None;
        }
        state.groups.remove(&id).map(|group| group.record)
    }

    /// Stops the unit of a group [`EgressSupervisor::vacate`] answered, and removes its record.
    pub fn stop(&self, group: &WorkerGroup) {
        self.retire(group);
    }

    /// Stops every closed group that holds no execution: after a restart, once each execution
    /// was taken back in its group, an older version's group that serves none is owed nothing.
    /// Answers the groups stopped.
    pub fn stop_idle(&self) -> usize {
        let idle: Vec<Group> = {
            let mut state = self.state.lock();
            let ids: Vec<Uuid> = state
                .groups
                .iter()
                .filter(|(_, group)| {
                    group.state == GroupState::Closed && group.executions.is_empty()
                })
                .map(|(id, _)| *id)
                .collect();
            ids.into_iter()
                .filter_map(|id| state.groups.remove(&id))
                .collect()
        };
        for group in &idle {
            self.retire(&group.record);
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

    /// `group` is unhealthy: it takes no new execution.
    pub fn mark_unhealthy(&self, group: &Uuid) {
        if let Some(group) = self.state.lock().groups.get_mut(group) {
            group.state = GroupState::Closed;
        }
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

    fn retire(&self, record: &WorkerGroup) {
        if let Err(error) = self.launcher.stop(&record.unit) {
            tracing::warn!(unit = %record.unit, %error, "an egress worker did not stop");
        }
        let _ = std::fs::remove_file(self.groups_dir().join(format!("{}.json", record.id)));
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
            let spares = state
                .groups
                .values()
                .filter(|group| {
                    group.state == GroupState::Prepared
                        && group.executions.is_empty()
                        && state
                            .active
                            .as_ref()
                            .is_some_and(|active| active.version == group.record.version)
                })
                .count();
            if state.groups.len() >= self.settings.max_processes.max(1) {
                return Ok(false);
            }
            match (&state.candidate, &state.active) {
                (Some(candidate), _) => (candidate.clone(), true),
                (None, Some(active)) if spares < self.settings.spare_groups.max(1) => {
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
        };
        // The record first: a restart finds every group that could hold an execution.
        self.write_record(&record)?;
        if let Err(error) = self.launcher.start(&record) {
            // A refused start may have left its unit, restarting by its policy, and the record
            // is the only thing that names it: the unit is stopped before the record goes.
            if let Err(stop) = self.launcher.stop(&record.unit) {
                let unit = &record.unit;
                tracing::warn!(%unit, error = %stop, "a refused egress worker did not stop");
            }
            let _ = std::fs::remove_file(self.groups_dir().join(format!("{id}.json")));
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
                    executions: Vec::new(),
                },
            );
            if candidate {
                state.candidate = None;
                state.failed = None;
                state.active = Some(version.clone());
                // The older groups take no new execution; an empty one stops now.
                let mut retired = Vec::new();
                for group in state.groups.values_mut() {
                    if group.record.version != version.version {
                        group.state = GroupState::Closed;
                        if group.executions.is_empty() {
                            retired.push(group.record.id);
                        }
                    }
                }
                retired
                    .into_iter()
                    .filter_map(|id| state.groups.remove(&id))
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            }
        };
        if candidate {
            // The line an operator reads to know from when a changed executable, settings or
            // denial file judges: executions placed from now on, and none placed before.
            tracing::info!(
                version = %version.version,
                stopped = retired.len(),
                "an egress worker version takes the executions placed from now on"
            );
        }
        for group in retired {
            self.retire(&group.record);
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
