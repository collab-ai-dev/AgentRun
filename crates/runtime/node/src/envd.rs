//! The SDK daemon of a sandbox whose template's start runs it (`envd: true`): its credential,
//! the document the guest's metadata address answers it with, its named start, its
//! initialization and the SDK route a ready daemon opens; the bring-up a start runs, and the
//! watch that replaces a daemon that ended while its sandbox runs.
//!
//! - The run ([`EnvdRun`]) is the row's `envd` section: the port, the credential (32 random
//!   bytes as 64 hexadecimal characters, minted when the row is made and kept across resumes and
//!   rollbacks), the launch the last start was keyed by, the epoch of the SDK route and its
//!   phase. Its credential leaves the node only for the guest and the owner's SDK route: it
//!   never prints.
//! - A bring-up serves the metadata document, starts the daemon by name (which finds the one a
//!   restored guest already runs), attaches to it, and posts `/init` until it answers `204`
//!   within 10 s. The run is then `ready` at its next epoch, which opens the route.
//! - Every initialization carries the sandbox's current defaults: the map a start delivered,
//!   else the one the guest's agent holds (a restored guest's, a replaced daemon's). A live
//!   update of the environment initializes a ready daemon again with the complete map, after the
//!   agent took it.
//! - A create whose daemon does not come up fails. A restored run keeps its sandbox with the
//!   route closed and leaves the replacement to the watch.
//! - The watch holds a connection attached to each ready daemon on the agent link's runtime,
//!   with no thread per daemon; the latest watch of a daemon speaks for it. A few workers take
//!   what is due, each sandbox's by one worker at a time, so a guest that does not answer holds
//!   one worker and the others serve the rest: on an exit a worker closes the route, waits for
//!   the owner to drain it, starts one daemon, initializes it with the same credential and opens
//!   the route again; a failure, or a daemon that exits within 10 s of its start, is retried
//!   after 1 s, doubled up to 30 s, while the sandbox runs.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use agentrun_guest_wire::boot::TOOLS_MOUNT;
use agentrun_guest_wire::operations::{
    ExecRequest, HttpLivenessProbe, Liveness, LivenessProbe, RestartPolicy, Supervision,
};
use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_store::{NodeState, SandboxEntry, SandboxRecord, WriterUse};
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::engine::{Core, Engine, section};
use crate::error::{EngineError, EnvdNotReadySnafu, EnvdRefusedSnafu, Result};
use crate::subsystems::{
    EnvdLaunch, EnvdWatchEnd, EnvironmentDelivery, EnvironmentMode, GuestAgent, GuestError,
    GuestTarget,
};

/// The daemon's port in the guest.
pub const SDK_PORT: u16 = 49_983;

/// The name the daemon runs under: a restored guest's daemon is found by it.
pub const ENVD_NAME: &str = "e2b-envd";

/// The `PATH` the daemon starts with, which it gives the SDK's processes that name none.
const BASE_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// The daemon's OOM score adjustment: the guest's kernel ends a workload process first.
const ENVD_OOM_SCORE_ADJ: i32 = -900;

/// The daemon's liveness: a `GET /health` every 10 s, the first 10 s after its start, each
/// within 2 s, ending it after 3 failures in a row.
const LIVENESS_PERIOD_MS: u32 = 10_000;
const LIVENESS_TIMEOUT_MS: u32 = 2_000;
const LIVENESS_FAILURES: u32 = 3;

/// How long an initialization is retried until the daemon answers it.
const INIT_BUDGET: Duration = Duration::from_secs(10);

/// The pause between two tries of an initialization the daemon did not answer.
const INIT_RETRY: Duration = Duration::from_millis(100);

/// The bound of one start's exchanges.
const LAUNCH_BOUND: Duration = Duration::from_secs(5);

/// How many starts one bring-up makes of a daemon that ends before its attach.
const MAX_START_ATTEMPTS: u32 = 3;

/// The first and the longest pause before a replacement is tried again.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// A daemon that exits within this of its start is replaced only after a pause.
const EARLY_EXIT: Duration = Duration::from_secs(10);

/// How long a replacement waits for the owner to drain the closed route.
const DRAIN_WAIT: Duration = Duration::from_secs(10);

/// The workers that serve the daemons' dues: a replacement that waits on a guest that does not
/// answer (up to the drain, a start and an initialization: about 25 s) holds one of them.
pub const WORKERS: usize = 4;

/// The bytes of a credential.
const CREDENTIAL_BYTES: usize = 32;

/// A daemon's credential: 64 lowercase hexadecimal characters. It never prints.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvdCredential(String);

impl EnvdCredential {
    /// A fresh credential of 32 random bytes, for `sandbox`.
    pub fn mint(sandbox: SandboxId) -> Result<Self> {
        use ring::rand::SecureRandom as _;
        let mut bytes = [0u8; CREDENTIAL_BYTES];
        ring::rand::SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| {
                EnvdNotReadySnafu {
                    sandbox,
                    reason: "the host's random source gave no credential".to_owned(),
                }
                .build()
            })?;
        Ok(EnvdCredential(lower_hex(&bytes)))
    }

    /// The credential's text, as the daemon and the owner's route take it.
    pub fn text(&self) -> &str {
        &self.0
    }

    /// The lowercase hexadecimal SHA-512 of the credential's text: what the metadata document
    /// answers, against which a restored daemon takes a credential it never held.
    pub fn hash(&self) -> String {
        use sha2::Digest as _;
        lower_hex(&sha2::Sha512::digest(self.0.as_bytes()))
    }
}

impl fmt::Debug for EnvdCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EnvdCredential(..)")
    }
}

/// Where a daemon's run stands, which says whether its route is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvdPhase {
    /// Minted with its row; no daemon took the credential yet. The route is closed.
    Starting,
    /// The daemon answered its initialization: the route is open at the run's epoch.
    Ready,
    /// The daemon ended or did not come up: the route is closed until a replacement is ready.
    Closed,
}

/// What a template's start gives its SDK daemon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvdDefaults {
    /// The template's user, the daemon's default.
    pub user: Option<String>,
    /// The template's directory, the daemon's default.
    pub workdir: Option<String>,
}

/// The SDK daemon's run, as the row's `envd` section holds it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvdRun {
    /// The daemon's port in the guest.
    pub port: u16,
    /// The credential the daemon is initialized with.
    pub credential: EnvdCredential,
    /// The launch the last start was keyed by; each start of a run takes the next.
    #[serde(default)]
    pub launch: u32,
    /// The route's epoch: one more for each daemon that became ready.
    #[serde(default)]
    pub epoch: u64,
    /// Where the run stands.
    pub phase: EnvdPhase,
    /// The daemon's execution in the guest, once one ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<u64>,
    /// The template's user, the daemon's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The template's directory, the daemon's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workdir: Option<String>,
}

impl fmt::Debug for EnvdRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvdRun")
            .field("port", &self.port)
            .field("launch", &self.launch)
            .field("epoch", &self.epoch)
            .field("phase", &self.phase)
            .field("execution", &self.execution)
            .finish_non_exhaustive()
    }
}

impl EnvdRun {
    /// The run a start in the template start's shape asks for: a fresh credential where it
    /// sets `envd: true`, with its user and directory; none otherwise.
    pub fn for_start(
        sandbox: SandboxId,
        start: Option<&serde_json::Value>,
    ) -> Result<Option<Self>> {
        let Some(start) = start else {
            return Ok(None);
        };
        if start.get("envd").and_then(serde_json::Value::as_bool) != Some(true) {
            return Ok(None);
        }
        let text = |field: &str| {
            start
                .get(field)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let defaults = EnvdDefaults {
            user: text("user"),
            workdir: text("cwd"),
        };
        Self::fresh(sandbox, defaults).map(Some)
    }

    /// A run that no daemon took yet, with a fresh credential.
    pub(crate) fn fresh(sandbox: SandboxId, defaults: EnvdDefaults) -> Result<Self> {
        Ok(EnvdRun {
            port: SDK_PORT,
            credential: EnvdCredential::mint(sandbox)?,
            launch: 0,
            epoch: 0,
            phase: EnvdPhase::Starting,
            execution: None,
            user: defaults.user,
            workdir: defaults.workdir,
        })
    }

    /// What the daemon runs with that is its template's.
    pub fn defaults(&self) -> EnvdDefaults {
        EnvdDefaults {
            user: self.user.clone(),
            workdir: self.workdir.clone(),
        }
    }

    /// The run a row records; none for a row whose template runs no daemon.
    pub fn of(record: &SandboxRecord) -> Option<Self> {
        record.envd.as_ref()?.decode().ok()
    }

    /// Records the run in a row.
    pub(crate) fn write(&self, record: &mut SandboxRecord) -> Result<()> {
        record.envd = section(self)?.map(agentrun_node_store::SecretSection::from);
        Ok(())
    }

    /// Whether the route is open.
    pub fn is_ready(&self) -> bool {
        self.phase == EnvdPhase::Ready
    }

    /// The run with its route closed, at the same epoch.
    fn closed(&self) -> Self {
        EnvdRun {
            phase: EnvdPhase::Closed,
            ..self.clone()
        }
    }

    /// What a bring-up of this run that failed leaves while its sandbox is kept: the route
    /// closed at the epoch it had, with the launches `tried` took, so the next start is keyed
    /// afresh.
    pub(crate) fn kept_after(&self, tried: &EnvdRun) -> Self {
        EnvdRun {
            launch: tried.launch,
            ..self.closed()
        }
    }
}

/// The document the guest's metadata address answers the daemon with: the sandbox, its template
/// and the credential's hash; `address`, where the daemon would ship its logs, is empty.
pub fn metadata_document(instance_id: &str, env_id: &str, credential: &EnvdCredential) -> String {
    serde_json::json!({
        "instanceID": instance_id,
        "envID": env_id,
        "address": "",
        "accessTokenHash": credential.hash(),
    })
    .to_string()
}

/// The daemon's start: by name, through the tools' shell, its output dropped, with the base
/// `PATH`, a low OOM score, an HTTP liveness and no restart (the node replaces it).
pub fn launch_request() -> ExecRequest {
    ExecRequest {
        argv: vec![
            format!("{TOOLS_MOUNT}/bin/sh"),
            "-c".to_owned(),
            format!("exec {TOOLS_MOUNT}/bin/envd -port {SDK_PORT} >/dev/null"),
        ],
        cwd: None,
        env: Some(BTreeMap::from([("PATH".to_owned(), BASE_PATH.to_owned())])),
        run_as: None,
        confinement: None,
        name: Some(ENVD_NAME.to_owned()),
        supervision: Some(Supervision {
            liveness: Some(Liveness {
                probe: LivenessProbe::Http(HttpLivenessProbe {
                    port: u32::from(SDK_PORT),
                    path: "/health".to_owned(),
                }),
                period_ms: LIVENESS_PERIOD_MS,
                timeout_ms: LIVENESS_TIMEOUT_MS,
                failure_threshold: LIVENESS_FAILURES,
                initial_delay_ms: Some(LIVENESS_PERIOD_MS),
            }),
            restart: Some(RestartPolicy::Never),
        }),
        oom_score_adj: Some(ENVD_OOM_SCORE_ADJ),
    }
}

/// The body of the daemon's initialization: the credential, the template's user and directory,
/// and the sandbox's defaults where the node knows them; never a timestamp, which the daemon
/// would compare to the last it took and skip the whole initialization for if older.
pub fn init_body(run: &EnvdRun, defaults: Option<&BTreeMap<String, String>>) -> String {
    let mut body = serde_json::Map::new();
    body.insert(
        "accessToken".to_owned(),
        serde_json::Value::from(run.credential.text()),
    );
    if let Some(user) = &run.user {
        body.insert(
            "defaultUser".to_owned(),
            serde_json::Value::from(user.as_str()),
        );
    }
    if let Some(workdir) = &run.workdir {
        body.insert(
            "defaultWorkdir".to_owned(),
            serde_json::Value::from(workdir.as_str()),
        );
    }
    if let Some(defaults) = defaults.filter(|defaults| !defaults.is_empty()) {
        let vars = defaults
            .iter()
            .map(|(name, value)| (name.clone(), serde_json::Value::from(value.as_str())))
            .collect();
        body.insert("envVars".to_owned(), serde_json::Value::Object(vars));
    }
    serde_json::Value::Object(body).to_string()
}

/// The key of a start of the run of `generation`: one per launch, so a retried exchange is
/// answered as it was and the next launch starts afresh.
fn launch_key(sandbox: SandboxId, generation: ExecutionGeneration, launch: u32) -> String {
    format!("{sandbox}:{}:envd:{launch}", generation.0)
}

/// The key of the read of the guest's defaults a bring-up after `launch` makes.
fn defaults_key(target: &GuestTarget, launch: u32) -> String {
    format!(
        "{}:defaults",
        launch_key(
            target.sandbox_id,
            target.generation,
            launch.saturating_add(1)
        )
    )
}

/// The SDK route a row's run gives its owner: open with the credential while the daemon is
/// ready, closed otherwise; none for a row whose template runs no daemon.
pub fn sdk_route(record: &SandboxRecord) -> Option<wire::SdkRoute> {
    let run = EnvdRun::of(record)?;
    Some(wire::SdkRoute {
        port: u32::from(run.port),
        epoch: run.epoch,
        credential: run.is_ready().then(|| run.credential.text().to_owned()),
    })
}

/// Brings up the daemon of `run` in the guest `target` names, before `deadline`: the metadata
/// document served, the daemon started or found by name, then initialized. On success the run
/// is ready at its next epoch; on failure it is as it was but for the launches it took.
pub fn bring_up(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    run: &mut EnvdRun,
    template: &str,
    defaults: Option<&BTreeMap<String, String>>,
    deadline: Instant,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let document = metadata_document(&sandbox.to_string(), template, &run.credential);
    let request = launch_request();
    let first = run.launch.saturating_add(1);
    let mut found = None;
    for launch in first..first.saturating_add(MAX_START_ATTEMPTS) {
        let bound = deadline
            .saturating_duration_since(Instant::now())
            .min(LAUNCH_BOUND);
        if bound.is_zero() {
            break;
        }
        let key = launch_key(sandbox, target.generation, launch);
        run.launch = launch;
        match guest.launch_envd(target, &key, &document, &request, bound) {
            Ok(EnvdLaunch::Running(execution)) => {
                found = Some(execution);
                break;
            }
            // Ended a moment after the agent answered: the next launch starts it again.
            Ok(EnvdLaunch::Ended) => {}
            Err(error) => {
                return EnvdNotReadySnafu {
                    sandbox,
                    reason: format!("its start: {error}"),
                }
                .fail();
            }
        }
    }
    let Some(execution) = found else {
        return EnvdNotReadySnafu {
            sandbox,
            reason: format!("no daemon stayed up through {MAX_START_ATTEMPTS} starts"),
        }
        .fail();
    };
    run.execution = Some(execution);
    initialize(guest, target, run, defaults, deadline)?;
    run.phase = EnvdPhase::Ready;
    run.epoch = run.epoch.saturating_add(1);
    Ok(())
}

/// Posts the run's initialization until the daemon answers `204`, for up to 10 s within
/// `deadline`. Another status fails at once, with the status and the start of the body.
fn initialize(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    run: &EnvdRun,
    defaults: Option<&BTreeMap<String, String>>,
    deadline: Instant,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let body = init_body(run, defaults);
    let until = deadline.min(Instant::now() + INIT_BUDGET);
    let mut last = String::from("no try ran");
    loop {
        let bound = until.saturating_duration_since(Instant::now());
        if bound.is_zero() {
            return EnvdNotReadySnafu {
                sandbox,
                reason: format!("its initialization was not answered in time: {last}"),
            }
            .fail();
        }
        match guest.initialize_envd(target, run.port, &body, bound) {
            Ok(answer) if answer.status == 204 => return Ok(()),
            Ok(answer) => {
                return EnvdRefusedSnafu {
                    sandbox,
                    status: answer.status,
                    excerpt: answer.excerpt,
                }
                .fail();
            }
            Err(
                error @ (GuestError::Disqualified { .. }
                | GuestError::Cancelled
                | GuestError::Unsupported { .. }),
            ) => {
                return EnvdNotReadySnafu {
                    sandbox,
                    reason: format!("its initialization: {error}"),
                }
                .fail();
            }
            Err(error) => {
                last = error.to_string();
                std::thread::sleep(INIT_RETRY.min(until.saturating_duration_since(Instant::now())));
            }
        }
    }
}

/// The sandbox's defaults as the guest's agent holds them: its whole map, read under `key`
/// before `deadline`. None where the agent does not answer: the daemon is then initialized
/// with none, as a template with no defaults is.
pub(crate) fn guest_defaults(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    key: &str,
    deadline: Instant,
) -> Option<BTreeMap<String, String>> {
    let read = guest.set_environment(
        target,
        key,
        &EnvironmentDelivery {
            mode: EnvironmentMode::Read,
            entries: BTreeMap::new(),
            epoch: None,
            revision: None,
            reader_gid: None,
        },
        deadline,
    );
    match read {
        Ok(held) => Some(held.entries),
        Err(error) => {
            tracing::debug!(sandbox = %target.sandbox_id, %error, "the guest's defaults were not read for its SDK daemon");
            None
        }
    }
}

/// Initializes the ready daemon of `record`'s run again with `defaults`, the complete map the
/// agent holds, before `deadline`: none where no daemon of the run is ready (a replacement
/// initializes it with the map it then reads).
pub(crate) fn deliver_defaults(
    guest: &dyn GuestAgent,
    target: &GuestTarget,
    record: &SandboxRecord,
    defaults: &BTreeMap<String, String>,
    deadline: Instant,
) -> Option<Result<()>> {
    let run = EnvdRun::of(record).filter(EnvdRun::is_ready)?;
    Some(initialize(guest, target, &run, Some(defaults), deadline))
}

/// The run of `record` with its route closed and its daemon due for a replacement: what a
/// daemon that did not take the defaults its sandbox was given leaves.
pub(crate) fn closed_run(record: &SandboxRecord) -> Option<EnvdRun> {
    EnvdRun::of(record).map(|run| run.closed())
}

/// Why a daemon is due for the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueKind {
    /// A ready daemon has no watch: attach one.
    Watch,
    /// The daemon ended, or did not come up: replace it.
    Replace,
}

/// A daemon the worker is due to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run the daemon belongs to.
    pub generation: ExecutionGeneration,
    /// What is due.
    pub kind: DueKind,
    /// When.
    pub at: Instant,
}

#[derive(Debug, Default)]
struct Watched {
    /// What is due, by sandbox: one at a time, the latest run's.
    due: AHashMap<SandboxId, Due>,
    /// Each sandbox's pause before its next replacement, and when its daemon last became ready.
    backoff: AHashMap<SandboxId, (ExecutionGeneration, Duration, Option<Instant>)>,
    /// Each sandbox's latest watch: its run and its number. The end of an earlier watch of the
    /// same daemon says nothing more.
    watching: AHashMap<SandboxId, (ExecutionGeneration, u64)>,
    /// The number of the last watch.
    watches: u64,
    /// The sandboxes a worker serves now: no other worker takes one of theirs meanwhile.
    serving: AHashSet<SandboxId>,
    stopped: bool,
}

/// The daemons the node watches and what is due of them; a few workers take it.
#[derive(Debug, Default)]
pub struct EnvdWatches {
    state: Mutex<Watched>,
    wake: Condvar,
}

/// A due a worker serves, given back when dropped: its sandbox's next due may then be taken.
#[derive(Debug)]
pub struct Serving<'a> {
    watches: &'a EnvdWatches,
    /// What is due.
    pub due: Due,
}

impl Drop for Serving<'_> {
    fn drop(&mut self) {
        self.watches.state.lock().serving.remove(&self.due.sandbox);
        self.watches.wake.notify_all();
    }
}

impl EnvdWatches {
    /// No daemon watched.
    pub fn new() -> Self {
        EnvdWatches::default()
    }

    fn schedule(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        kind: DueKind,
        after: Duration,
    ) {
        let mut state = self.state.lock();
        if state.stopped {
            return;
        }
        // A later run's due stands over an earlier run's.
        if state
            .due
            .get(&sandbox)
            .is_some_and(|due| due.generation.0 > generation.0)
        {
            return;
        }
        let at = Instant::now() + after;
        state.due.insert(
            sandbox,
            Due {
                sandbox,
                generation,
                kind,
                at,
            },
        );
        drop(state);
        self.wake.notify_one();
    }

    /// The daemon of `generation` became ready: a watch is due now, and its next exit is paused
    /// for only if it comes within 10 s.
    pub fn ready(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        {
            let mut state = self.state.lock();
            let entry = state
                .backoff
                .entry(sandbox)
                .or_insert((generation, RETRY_FIRST, None));
            if entry.0 != generation {
                *entry = (generation, RETRY_FIRST, None);
            }
            entry.2 = Some(Instant::now());
        }
        self.schedule(sandbox, generation, DueKind::Watch, Duration::ZERO);
    }

    /// A watch of the daemon of `generation` begins: its number, which its end names. It stands
    /// over every earlier watch of the sandbox, whose end is then forgotten.
    pub fn watching(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> u64 {
        let mut state = self.state.lock();
        state.watches = state.watches.wrapping_add(1);
        let watch = state.watches;
        state.watching.insert(sandbox, (generation, watch));
        watch
    }

    /// The watch numbered `watch` ended: an exit is replaced (after a pause where the daemon
    /// lived less than 10 s), a lost connection is attached again after a pause. The end of a
    /// watch a later one stands over is forgotten.
    pub fn ended(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        watch: u64,
        end: EnvdWatchEnd,
    ) {
        let pause = {
            let mut state = self.state.lock();
            if state.watching.get(&sandbox) != Some(&(generation, watch)) {
                return;
            }
            state.watching.remove(&sandbox);
            if end == EnvdWatchEnd::Lost {
                RETRY_FIRST
            } else {
                let entry = state
                    .backoff
                    .entry(sandbox)
                    .or_insert((generation, RETRY_FIRST, None));
                if entry.0 != generation {
                    *entry = (generation, RETRY_FIRST, None);
                }
                match entry.2 {
                    Some(ready) if ready.elapsed() < EARLY_EXIT => {
                        let pause = entry.1;
                        entry.1 = (entry.1 * 2).min(RETRY_MAX);
                        pause
                    }
                    _ => {
                        entry.1 = RETRY_FIRST;
                        Duration::ZERO
                    }
                }
            }
        };
        let kind = match end {
            EnvdWatchEnd::Exited => DueKind::Replace,
            EnvdWatchEnd::Lost => DueKind::Watch,
        };
        self.schedule(sandbox, generation, kind, pause);
    }

    /// A replacement, or a watch, failed: it is tried again after the pause, which doubles up
    /// to 30 s.
    pub fn failed(&self, sandbox: SandboxId, generation: ExecutionGeneration, kind: DueKind) {
        let pause = {
            let mut state = self.state.lock();
            let entry = state
                .backoff
                .entry(sandbox)
                .or_insert((generation, RETRY_FIRST, None));
            if entry.0 != generation {
                *entry = (generation, RETRY_FIRST, None);
            }
            let pause = entry.1;
            entry.1 = (entry.1 * 2).min(RETRY_MAX);
            pause
        };
        self.schedule(sandbox, generation, kind, pause);
    }

    /// Forgets the sandbox's run of `generation`: it ended, paused or moved on.
    pub fn forget(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        let mut state = self.state.lock();
        if state
            .due
            .get(&sandbox)
            .is_some_and(|due| due.generation == generation)
        {
            state.due.remove(&sandbox);
        }
        if state
            .backoff
            .get(&sandbox)
            .is_some_and(|entry| entry.0 == generation)
        {
            state.backoff.remove(&sandbox);
        }
        if state
            .watching
            .get(&sandbox)
            .is_some_and(|watch| watch.0 == generation)
        {
            state.watching.remove(&sandbox);
        }
    }

    /// What is due of the sandbox, if anything.
    #[cfg(test)]
    pub fn due_of(&self, sandbox: &SandboxId) -> Option<Due> {
        self.state.lock().due.get(sandbox).copied()
    }

    /// Takes the next due whose time came of a sandbox no worker serves, waiting up to `wait`;
    /// none once stopped. The sandbox is served until the answer is dropped.
    pub fn next(&self, wait: Duration) -> Option<Serving<'_>> {
        let until = Instant::now() + wait;
        let mut state = self.state.lock();
        loop {
            if state.stopped {
                return None;
            }
            let now = Instant::now();
            let ripe = state
                .due
                .values()
                .filter(|due| due.at <= now && !state.serving.contains(&due.sandbox))
                .min_by_key(|due| due.at)
                .copied();
            if let Some(due) = ripe {
                state.due.remove(&due.sandbox);
                state.serving.insert(due.sandbox);
                return Some(Serving { watches: self, due });
            }
            if now >= until {
                return None;
            }
            let wake = state
                .due
                .values()
                .filter(|due| !state.serving.contains(&due.sandbox))
                .map(|due| due.at)
                .min()
                .map_or(until, |at| at.min(until));
            self.wake.wait_until(&mut state, wake);
        }
    }

    /// Stops the workers: nothing more is due.
    pub fn stop(&self) {
        self.state.lock().stopped = true;
        self.wake.notify_all();
    }
}

/// The lowercase hexadecimal text of `bytes`.
fn lower_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// The template a row's run started from, as the metadata document names it.
fn template_of(record: &SandboxRecord) -> &str {
    record.start.template_version.as_deref().unwrap_or_default()
}

/// The bound of a bring-up the node makes outside a create: a start and its initialization.
fn replacement_deadline() -> Instant {
    Instant::now() + LAUNCH_BOUND + INIT_BUDGET
}

/// Brings up the daemon of a restored run (a resume, a rollback, a boot over a checkpoint's
/// disks) before its running commit: ready at its next epoch, or closed, the sandbox kept, with
/// a replacement due once the row commits.
pub(crate) fn bring_up_restored<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    record: &SandboxRecord,
    defaults: Option<&BTreeMap<String, String>>,
) -> Option<EnvdRun> {
    let mut run = EnvdRun::of(record)?;
    let before = run.clone();
    let deadline = replacement_deadline();
    // A restored guest's defaults are the map its memory kept, which its agent holds.
    let read;
    let defaults = match defaults {
        Some(defaults) => Some(defaults),
        None => {
            read = guest_defaults(
                core.guest.as_ref(),
                target,
                &defaults_key(target, run.launch),
                deadline,
            );
            read.as_ref()
        }
    };
    match bring_up(
        core.guest.as_ref(),
        target,
        &mut run,
        template_of(record),
        defaults,
        deadline,
    ) {
        Ok(()) => Some(run),
        Err(error) => {
            tracing::warn!(sandbox = %target.sandbox_id, %error, "a restored run's SDK daemon did not come up: its route stays closed");
            Some(before.kept_after(&run))
        }
    }
}

/// After a running commit of `entry`: a ready daemon is watched, a closed one is replaced.
pub(crate) fn after_running<D: Driver + 'static>(core: &Core<D>, entry: &SandboxEntry) {
    let Some(run) = EnvdRun::of(&entry.record) else {
        return;
    };
    let generation = entry.record.execution_generation;
    if run.is_ready() {
        core.envd.ready(entry.sandbox_id, generation);
    } else {
        core.envd
            .failed(entry.sandbox_id, generation, DueKind::Replace);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Takes the next daemon due, waiting up to `wait`, and serves it; answers whether one was.
    pub(crate) fn serve_envd(&self, wait: Duration) -> bool {
        match self.core.envd.next(wait) {
            // The sandbox is served until its due is given back, when this ends.
            Some(serving) => {
                self.envd_due(serving.due);
                true
            }
            None => false,
        }
    }

    /// Makes due a watch of every ready daemon of a running row: a restart of the control
    /// process held none.
    pub(crate) fn watch_envd_rows(&self) {
        for entry in self.core.store.live_rows() {
            if entry.state == NodeState::Running {
                after_running(&self.core, &entry);
            }
        }
    }

    /// Serves one due daemon: a watch attached, or a replacement run.
    fn envd_due(&self, due: Due) {
        let core = &self.core;
        let sandbox = due.sandbox;
        let Some((entry, target, run)) = self.envd_target(&due) else {
            core.envd.forget(sandbox, due.generation);
            return;
        };
        if due.kind == DueKind::Watch && run.is_ready() {
            let Some(execution) = run.execution else {
                core.envd.failed(sandbox, due.generation, DueKind::Replace);
                return;
            };
            let watches = std::sync::Arc::clone(&core.envd);
            let generation = due.generation;
            let watch = watches.watching(sandbox, generation);
            let ended = Box::new(move |end| watches.ended(sandbox, generation, watch, end));
            if let Err(error) = core.guest.watch_envd(&target, execution, ended) {
                tracing::debug!(%sandbox, %error, "the SDK daemon's watch did not attach");
                core.envd.failed(sandbox, due.generation, DueKind::Watch);
            }
            return;
        }
        // Close the route where it is open, and let the owner drain it.
        let closed = if run.is_ready() {
            let closed = run.closed();
            match self.commit_envd(&entry, &run, &closed, false) {
                Ok(true) => {}
                Ok(false) => {
                    core.envd.forget(sandbox, due.generation);
                    return;
                }
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "the SDK route was not closed");
                    core.envd.failed(sandbox, due.generation, DueKind::Replace);
                    return;
                }
            }
            if !core
                .sessions
                .sdk_drained(sandbox, closed.epoch, Instant::now() + DRAIN_WAIT)
            {
                tracing::debug!(%sandbox, "the SDK route's drain was not acknowledged in time");
            }
            closed
        } else {
            run
        };
        let mut next = closed.clone();
        let deadline = replacement_deadline();
        // The replacement takes the defaults the guest holds now: every revision delivered to
        // the agent, a live update's included.
        let defaults = guest_defaults(
            core.guest.as_ref(),
            &target,
            &defaults_key(&target, next.launch),
            deadline,
        );
        let brought = bring_up(
            core.guest.as_ref(),
            &target,
            &mut next,
            template_of(&entry.record),
            defaults.as_ref(),
            deadline,
        );
        let Some(entry) = core.row(&sandbox) else {
            core.envd.forget(sandbox, due.generation);
            return;
        };
        match brought {
            Ok(()) => match self.commit_envd(&entry, &closed, &next, defaults.is_some()) {
                Ok(true) => core.envd.ready(sandbox, due.generation),
                Ok(false) => core.envd.forget(sandbox, due.generation),
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a ready SDK daemon was not recorded");
                    core.envd.failed(sandbox, due.generation, DueKind::Replace);
                }
            },
            Err(error) => {
                tracing::warn!(%sandbox, %error, "the SDK daemon was not replaced: its route stays closed");
                let kept = closed.kept_after(&next);
                if kept != closed {
                    let _ = self.commit_envd(&entry, &closed, &kept, false);
                }
                core.envd.failed(sandbox, due.generation, DueKind::Replace);
            }
        }
    }

    /// The row, guest and run a due daemon belongs to, while its run is the one that runs.
    fn envd_target(
        &self,
        due: &Due,
    ) -> Option<(std::sync::Arc<SandboxEntry>, GuestTarget, EnvdRun)> {
        let core = &self.core;
        let entry = core.row(&due.sandbox)?;
        if entry.state != NodeState::Running || entry.record.execution_generation != due.generation
        {
            return None;
        }
        let run = EnvdRun::of(&entry.record)?;
        let (backend, generation) = core
            .live
            .filed(&due.sandbox)
            .filter(|(_, generation)| *generation == due.generation)?;
        let target = core.target(&entry, backend, generation)?;
        Some((entry, target, run))
    }

    /// Commits `next` in place of `expected` in the row's run, under the sandbox's lock, while
    /// the row runs the same run and holds `expected`; answers whether it did. A daemon that
    /// `took_defaults` (initialized with the map the guest holds) repairs an environment delivery
    /// an earlier daemon did not take.
    fn commit_envd(
        &self,
        entry: &SandboxEntry,
        expected: &EnvdRun,
        next: &EnvdRun,
        took_defaults: bool,
    ) -> Result<bool> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox} is busy: its SDK daemon's run waits"
            )));
        };
        let Some(current) = core.row(&sandbox) else {
            return Ok(false);
        };
        if current.state != NodeState::Running
            || current.record.execution_generation != entry.record.execution_generation
            || EnvdRun::of(&current.record).as_ref() != Some(expected)
        {
            return Ok(false);
        }
        let mut draft = current.to_draft();
        next.write(&mut draft.record)?;
        if took_defaults && next.is_ready() {
            crate::entry::environment::envd_took_revision(&mut draft.record)?;
        }
        core.commit(
            &OperationId::new_create(),
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        )?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "envd.test.rs"]
mod tests;
