//! The sandbox environment and the template's application, as the agent keeps them.
//!
//! - **The environment** is a versioned map: the guest run's epoch and a revision. A set names
//!   the run's epoch (another run's is refused), merges, replaces or keeps the map, and takes the
//!   next revision or the one it names: a lower revision is refused, and an equal one needs equal
//!   values. The agent publishes the file before it answers, so every launcher outside it reads a
//!   complete revision.
//! - **The application** is the template's start, kept under the reserved name `template-start`:
//!   its fixed command, readiness and optional stop. `StartApplication` launches it once and
//!   answers `running`, whose readiness the node owns; the same declaration again answers what
//!   runs, another one is a conflict. A replacement runs the stop, ends the managed process
//!   (SIGTERM, SIGKILL after a grace), starts the command under the current environment and
//!   waits for the readiness check: `ready`, or `failed` with the new process ended. Every step
//!   works within its one deadline. It names the environment version and the generation it
//!   expects, and an identical retry under its key answers the kept outcome. A supervision's
//!   restart policy starts an ended command again after a pause that doubles from 10 s to 300 s,
//!   reset by a run of 600 s; a start that fails is tried again after the next pause.
//! - **The whole run.** A run ends with everything it started, also with what began a session of
//!   its own: the next one needs its ports. What is left of a run that ended by itself is ended before
//!   the next run starts. A launcher that ended with 0 is the exception: its stop ends what it
//!   launched.
//! - **One process.** The run before stays the application, supervised and under its own
//!   environment, until it has ended: a replacement whose stop fails, or whose process outlives
//!   SIGKILL, answers `failed`, starts nothing and changes nothing. A supervision's own start
//!   takes turns with the replacements, so no two of them start the command at once.
//! - **An end.** A command that ended and is not started again leaves the application `failed`,
//!   with its exit code and the last of its standard error. One that ended with 0 and declares a
//!   stop only launched what runs: its end fails nothing, and the readiness check decides.
//! - **Liveness.** Where the declaration's supervision names a liveness, it is checked like a
//!   named execution's: every `period_ms` from `initial_delay_ms` after each start, and
//!   `failure_threshold` failures in a row end the process (SIGTERM to its group, SIGKILL after
//!   10 s), which the restart policy counts as a failure. No check runs and no restart begins while
//!   the agent holds them (a freeze, or a hook that closed the application for a capture), and
//!   after a restore's seed and the end of such a hold each check waits out its initial delay
//!   again. The metrics report it under its reserved name beside the named executions.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_agent_core::{BoxFuture, conflict, refusal};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::handshake::READINESS_CHECK_BOUND;
use agentrun_guest_wire::operations::{
    AgentErrorCode, ApplicationPhase, ApplicationProbe, ApplicationStatus, EnvironmentApplyMode,
    EnvironmentSnapshot, ExecRequest, LivenessProbe, RestartApplicationRequest, RestartPolicy,
    SetEnvironmentRequest, StartApplicationRequest, SupervisedCommand, SupervisedEnd,
};
use parking_lot::Mutex;
use tokio::sync::watch;

use crate::env_file::{EnvFile, RESERVED_PREFIX, valid_name};

pub use agentrun_agent_core::APPLICATION_NAME;

/// The grace between SIGTERM and SIGKILL of a replaced application.
pub const STOP_GRACE: Duration = Duration::from_secs(10);
/// How long the end of a killed process is waited for.
const KILL_GRACE: Duration = Duration::from_secs(10);
/// How long the end of what a run left running is waited for, once it is killed.
const LEFT_GRACE: Duration = Duration::from_secs(2);
/// The most the stop command is given after a readiness check that did not pass.
const FAILED_STOP: Duration = Duration::from_secs(3);

/// The first pause before a supervised restart.
const RESTART_FIRST: Duration = Duration::from_secs(10);
/// The longest pause before a supervised restart.
const RESTART_MOST: Duration = Duration::from_secs(300);
/// A run at least this long resets the pause.
const RESTART_RESET: Duration = Duration::from_secs(600);

/// The sandbox environment the agent holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    /// The guest run's epoch: 32 lowercase hex digits.
    pub epoch: String,
    /// The map's revision.
    pub revision: u64,
    /// The map.
    pub entries: BTreeMap<String, String>,
    /// The group the file is readable by, where one is configured.
    pub reader_gid: Option<u32>,
}

fn invalid(message: impl Into<String>) -> AgentError {
    refusal(AgentErrorCode::InvalidRequest, message)
}

impl Environment {
    /// An empty map at revision 0 under `epoch`.
    pub fn new(epoch: String) -> Environment {
        Environment {
            epoch,
            ..Environment::default()
        }
    }

    /// The map a set makes of this one, checked; this one is unchanged until the caller
    /// published the answer.
    pub fn apply(&self, request: &SetEnvironmentRequest) -> Result<Environment, AgentError> {
        if request
            .epoch
            .as_ref()
            .is_some_and(|epoch| *epoch != self.epoch)
        {
            return Err(invalid("the environment names another guest run"));
        }
        for name in request.env.keys() {
            if !valid_name(name) {
                return Err(invalid(format!("{name:?} is not an environment name")));
            }
            if name.starts_with(RESERVED_PREFIX) {
                return Err(invalid(format!("{name} is a name the node keeps")));
            }
        }
        let entries = match request.mode {
            EnvironmentApplyMode::Inherit => self.entries.clone(),
            EnvironmentApplyMode::Merge => {
                let mut entries = self.entries.clone();
                entries.extend(request.env.clone());
                entries
            }
            EnvironmentApplyMode::Replace => request.env.clone(),
        };
        let revision = match (request.mode, request.revision) {
            (_, Some(revision)) => revision,
            (EnvironmentApplyMode::Inherit, None) => self.revision,
            (_, None) => self.revision.saturating_add(1),
        };
        if revision < self.revision {
            return Err(invalid(format!(
                "revision {revision} is below the guest's {}",
                self.revision
            )));
        }
        if revision == self.revision && entries != self.entries {
            return Err(invalid(format!(
                "revision {revision} is the guest's with other values"
            )));
        }
        let next = Environment {
            epoch: self.epoch.clone(),
            revision,
            entries,
            reader_gid: request.reader_gid.or(self.reader_gid),
        };
        next.file().check().map_err(invalid)?;
        Ok(next)
    }

    /// The answer of a set.
    pub fn snapshot(&self) -> EnvironmentSnapshot {
        EnvironmentSnapshot {
            epoch: self.epoch.clone(),
            revision: self.revision,
            env: self.entries.clone(),
            reader_gid: self.reader_gid,
        }
    }

    /// The file the map publishes.
    pub fn file(&self) -> EnvFile {
        EnvFile {
            epoch: self.epoch.clone(),
            revision: self.revision,
            entries: self.entries.clone(),
        }
    }
}

/// The environment the agent holds, and the file it publishes for launchers outside it.
#[derive(Debug)]
pub struct HeldEnvironment {
    held: Mutex<Environment>,
    /// Held over a whole update (the next map, its file, the map kept), so that one never
    /// undoes another. Who only reads the map does not wait for the file.
    updating: Mutex<()>,
    file: std::path::PathBuf,
}

impl HeldEnvironment {
    /// `environment`, published in `file` from its next update on.
    pub fn new(environment: Environment, file: std::path::PathBuf) -> Self {
        HeldEnvironment {
            held: Mutex::new(environment),
            updating: Mutex::new(()),
            file,
        }
    }

    /// What is held now.
    pub fn get(&self) -> Environment {
        self.held.lock().clone()
    }

    /// Takes `request` and answers what is held then: its file is published before the map is
    /// acknowledged. A request that changes nothing reads the map, and writes nothing.
    pub fn set(&self, request: &SetEnvironmentRequest) -> Result<EnvironmentSnapshot, AgentError> {
        let reads = request.mode == EnvironmentApplyMode::Inherit
            && request.revision.is_none()
            && request.reader_gid.is_none();
        if reads {
            return self.get().apply(request).map(|held| held.snapshot());
        }
        let _updating = self.updating.lock();
        let next = self.get().apply(request)?;
        crate::env_file::publish(&self.file, &next.file()).map_err(|error| {
            agentrun_agent_core::internal(format!("cannot publish the environment: {error}"))
        })?;
        let snapshot = next.snapshot();
        *self.held.lock() = next;
        Ok(snapshot)
    }
}

/// The most of an application's standard error that is kept: what its status carries.
const LAST_OUTPUT_MAX: usize = 1 << 10;
/// How long an ended process's standard error may take to be read to its end. What it left
/// running may hold the pipe open for good.
const LAST_OUTPUT_GRACE: Duration = Duration::from_millis(200);

/// The last of what a process wrote to its standard error.
#[derive(Debug)]
pub struct LastOutput {
    kept: Mutex<std::collections::VecDeque<u8>>,
    read_out: watch::Sender<bool>,
}

impl Default for LastOutput {
    fn default() -> Self {
        LastOutput {
            kept: Mutex::default(),
            read_out: watch::channel(false).0,
        }
    }
}

impl LastOutput {
    /// Keeps `bytes`, and drops what is older than the most that is kept.
    pub fn push(&self, bytes: &[u8]) {
        let bytes = &bytes[bytes.len().saturating_sub(LAST_OUTPUT_MAX)..];
        let mut kept = self.kept.lock();
        let over = (kept.len() + bytes.len()).saturating_sub(LAST_OUTPUT_MAX);
        kept.drain(..over);
        kept.extend(bytes);
    }

    /// Nothing more comes.
    pub fn end(&self) {
        self.read_out.send_replace(true);
    }

    /// What an ended process wrote last: none where it wrote nothing.
    async fn of_ended(&self) -> Option<String> {
        let mut read_out = self.read_out.subscribe();
        let _ = tokio::time::timeout(LAST_OUTPUT_GRACE, read_out.wait_for(|end| *end)).await;
        let kept: Vec<u8> = self.kept.lock().iter().copied().collect();
        // A character that lost its start with the bytes before it goes too.
        let cut = kept
            .iter()
            .take(3)
            .take_while(|byte| *byte & 0xc0 == 0x80)
            .count();
        let text = String::from_utf8_lossy(&kept[cut..]).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

/// A launched process of the application: its execution, how to signal it, and its exit.
pub struct Launched {
    /// The execution's ID.
    pub id: u64,
    /// Ends the process's group: `true` for SIGKILL, `false` for SIGTERM.
    pub signal: Stopper,
    /// Ends what the process left running after its own end, and resolves once that is gone.
    pub end_left: EndLeft,
    /// The exit code once the process ended, and with it what ends with it.
    pub exit: watch::Receiver<Option<i64>>,
    /// The last of its standard error.
    pub said: Arc<LastOutput>,
    /// Whether it ended for the guest's memory: known once its exit is.
    pub for_memory: Arc<AtomicBool>,
}

impl Launched {
    fn running(&self) -> Running {
        Running {
            id: self.id,
            signal: Arc::clone(&self.signal),
            end_left: Arc::clone(&self.end_left),
            exit: self.exit.clone(),
        }
    }

    fn ending(&self) -> Ending {
        self.running().ending()
    }
}

impl std::fmt::Debug for Launched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launched")
            .field("id", &self.id)
            .field("exit", &*self.exit.borrow())
            .finish_non_exhaustive()
    }
}

/// What a launch is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchFor {
    /// A run of the application: its end reaches everything it started.
    Run,
    /// A command beside the application, its stop or its check.
    Aside,
}

/// What the application runs on: its launches and one try of its readiness check.
pub trait AppHost: Send + Sync + 'static {
    /// Starts `command` with `env` over the platform's defaults.
    fn launch(
        &self,
        command: ExecRequest,
        env: BTreeMap<String, String>,
        what: LaunchFor,
    ) -> BoxFuture<Result<Launched, AgentError>>;

    /// Runs one try of `probe`, bounded by `timeout`; whether it passed. A command of it runs as
    /// `place` says: its user, its directory and its confinement.
    fn check(
        &self,
        probe: ApplicationProbe,
        place: ExecRequest,
        env: BTreeMap<String, String>,
        timeout: Duration,
    ) -> BoxFuture<bool>;
}

/// The code of a launched process once it ended, unless what it launched runs on by itself.
async fn failed_exit(
    exit: &mut watch::Receiver<Option<i64>>,
    declaration: &StartApplicationRequest,
) -> i64 {
    let ended =
        |code: &Option<i64>| code.is_some_and(|code| !launched_what_runs(declaration, code));
    match exit.wait_for(ended).await.map(|code| *code) {
        Ok(Some(code)) => code,
        _ => std::future::pending().await,
    }
}

/// Waits for a launched process's exit, at most `wait`; the code where it ended.
pub async fn wait_exit(exit: &mut watch::Receiver<Option<i64>>, wait: Duration) -> Option<i64> {
    let ended = tokio::time::timeout(wait, exit.wait_for(Option::is_some)).await;
    match ended {
        Ok(Ok(code)) => *code,
        _ => None,
    }
}

/// Runs a command to its end, at most `wait`: its exit code, or none where it ran past it (it
/// is then killed).
async fn run_to_end<H: AppHost>(
    host: &H,
    command: ExecRequest,
    env: BTreeMap<String, String>,
    wait: Duration,
) -> Result<Option<i64>, AgentError> {
    let mut launched = host.launch(command, env, LaunchFor::Aside).await?;
    let code = wait_exit(&mut launched.exit, wait).await;
    if code.is_none() {
        (launched.signal)(true);
    }
    Ok(code)
}

/// What holds the application's liveness checks and restarts, as it holds a named execution's.
pub trait CheckGate: Send + Sync + 'static {
    /// What holds every liveness check and restart.
    fn holds(&self) -> agentrun_agent_core::CheckHolds;
    /// Moves at each restore's seed and at the end of a hook's hold: a check then waits out its
    /// initial delay again.
    fn restores(&self) -> watch::Receiver<u64>;
}

impl<P: agentrun_agent_core::GuestPlatform> CheckGate for agentrun_agent_core::Agent<P> {
    fn holds(&self) -> agentrun_agent_core::CheckHolds {
        self.check_holds()
    }

    fn restores(&self) -> watch::Receiver<u64> {
        agentrun_agent_core::Agent::restores(self)
    }
}

/// The gate of the checks, once the agent that holds them exists.
type Gate = Arc<Mutex<Option<Arc<dyn CheckGate>>>>;

/// Waits for the end of a launch of `command`, checking the liveness it declares; answers its exit code
/// and whether a liveness end ended it.
async fn until_end<H: AppHost>(
    host: &H,
    gate: &Gate,
    command: &ExecRequest,
    exit: &mut watch::Receiver<Option<i64>>,
    signal: &Stopper,
) -> Option<(i64, bool)> {
    let code_of = |code: Option<i64>| code.unwrap_or(-1);
    let supervision = command.supervision.as_ref();
    let Some(liveness) = supervision.and_then(|supervision| supervision.liveness.as_ref()) else {
        let code = exit.wait_for(Option::is_some).await.ok()?;
        return Some((code_of(*code), false));
    };
    let probe = match &liveness.probe {
        LivenessProbe::Tcp(tcp) => ApplicationProbe::Tcp(*tcp),
        LivenessProbe::Http(http) => ApplicationProbe::Http(http.clone()),
    };
    let initial = Duration::from_millis(u64::from(liveness.initial_delay_ms.unwrap_or(0)));
    let period = Duration::from_millis(u64::from(liveness.period_ms.max(1)));
    let timeout = Duration::from_millis(u64::from(liveness.timeout_ms.max(1))).min(period);
    let threshold = liveness.failure_threshold.max(1);
    let mut restores = gate.lock().as_ref().map(|gate| gate.restores());
    let mut next = tokio::time::Instant::now() + initial;
    let mut failures = 0u32;
    let mut ended = false;
    let watched = exit.clone();
    loop {
        tokio::select! {
            code = async { exit.wait_for(Option::is_some).await.ok().map(|code| *code) } => {
                return Some((code_of(code?), ended));
            }
            () = restored(&mut restores) => {
                failures = 0;
                next = tokio::time::Instant::now() + initial;
            }
            () = tokio::time::sleep_until(next), if !ended => {
                next = tokio::time::Instant::now() + period;
                let holds = holds_of(gate);
                if holds.held {
                    continue;
                }
                if host
                    .check(probe.clone(), beside(command), BTreeMap::new(), timeout)
                    .await
                {
                    failures = 0;
                    continue;
                }
                // A hold that cut through the check says nothing of the application.
                if !holds.tells(holds_of(gate)) {
                    continue;
                }
                failures += 1;
                if failures >= threshold {
                    ended = true;
                    signal(false);
                    let kill = Arc::clone(signal);
                    let mut waited = watched.clone();
                    tokio::spawn(async move {
                        if wait_exit(&mut waited, STOP_GRACE).await.is_none() {
                            kill(true);
                        }
                    });
                }
            }
        }
    }
}

/// What holds the checks; nothing where no gate is attached.
fn holds_of(gate: &Gate) -> agentrun_agent_core::CheckHolds {
    let gate = gate.lock().clone();
    gate.map(|gate| gate.holds()).unwrap_or_default()
}

/// Answers at each restore's seed; never where no gate is attached.
async fn restored(restores: &mut Option<watch::Receiver<u64>>) {
    match restores {
        Some(receiver) => {
            if receiver.changed().await.is_err() {
                *restores = None;
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending::<()>().await,
    }
}

/// What the supervision did, as the metrics report it beside the named executions'.
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    restarts: u64,
    liveness_kills: u64,
    last_end: Option<SupervisedEnd>,
}

/// The application's state.
#[derive(Default)]
struct State {
    counts: Counts,
    declaration: Option<StartApplicationRequest>,
    generation: u64,
    phase: Option<ApplicationPhase>,
    /// The epoch and the revision of the environment its last launch took.
    environment: (String, u64),
    running: Option<Running>,
    /// Ends what the last run left running, where that run ended and is not started again.
    left: Option<EndLeft>,
    failure: Option<Failure>,
    /// The last replacement.
    last: Option<Replacement>,
}

/// A replacement: what it asked, and its outcome once it has one.
struct Replacement {
    key: String,
    /// The epoch and the revision of the environment it was asked under.
    environment: (String, u64),
    outcome: Option<ApplicationStatus>,
}

impl State {
    /// The replacement `key` under `environment` begins: the status names it from now on.
    fn begins(&mut self, key: &str, environment: &Environment) {
        self.phase = Some(ApplicationPhase::Stopping);
        self.last = Some(Replacement {
            key: key.to_owned(),
            environment: (environment.epoch.clone(), environment.revision),
            outcome: None,
        });
    }

    /// Keeps `outcome` as what the replacement `key` under `environment` answers from now on.
    fn answered(
        &mut self,
        key: &str,
        environment: &Environment,
        mut outcome: ApplicationStatus,
    ) -> ApplicationStatus {
        outcome.operation_id = Some(key.to_owned());
        self.last = Some(Replacement {
            key: key.to_owned(),
            environment: (environment.epoch.clone(), environment.revision),
            outcome: Some(outcome.clone()),
        });
        outcome
    }
}

/// Why the application is `failed`.
#[derive(Clone, Debug, Default)]
struct Failure {
    reason: String,
    /// The code its process ended with, and the last it wrote, where that end is the reason.
    exit_code: Option<i64>,
    last_output: Option<String>,
}

impl State {
    /// Whether launch `id` of `generation` is the application's run still.
    fn is_run(&self, generation: u64, id: u64) -> bool {
        self.generation == generation && self.running.as_ref().is_some_and(|run| run.id == id)
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Failure {
            reason,
            ..Failure::default()
        }
    }
}

/// The environment the agent holds now.
type Now = Arc<dyn Fn() -> Environment + Send + Sync>;

/// Ends a launch's process group: `true` for SIGKILL, `false` for SIGTERM.
pub type Stopper = Arc<dyn Fn(bool) + Send + Sync>;

/// Ends what a launch left running after its end, and resolves once that is gone.
pub type EndLeft = Arc<dyn Fn() -> BoxFuture<()> + Send + Sync>;

struct Running {
    id: u64,
    signal: Stopper,
    end_left: EndLeft,
    exit: watch::Receiver<Option<i64>>,
}

impl Running {
    fn ending(&self) -> Ending {
        Ending {
            signal: Arc::clone(&self.signal),
            end_left: Arc::clone(&self.end_left),
            exit: self.exit.clone(),
        }
    }
}

/// How a run is ended.
struct Ending {
    signal: Stopper,
    end_left: EndLeft,
    exit: watch::Receiver<Option<i64>>,
}

impl Ending {
    /// Ends the run and what it left running: SIGTERM, and SIGKILL after `grace`. Whether its
    /// leader ended. What a launcher launched is its stop's to end.
    async fn end(mut self, declaration: &StartApplicationRequest, grace: Duration) -> bool {
        let code = *self.exit.borrow();
        if !end_process(&*self.signal, &mut self.exit, grace).await {
            return false;
        }
        if !code.is_some_and(|code| launched_what_runs(declaration, code)) {
            (self.end_left)().await;
        }
        true
    }
}

/// The template's application.
pub struct Application<H: AppHost> {
    host: Arc<H>,
    /// Asked at each launch: what was held at an earlier one may be another run's, or taken back.
    environment: Now,
    state: Arc<Mutex<State>>,
    gate: Gate,
    /// Serializes starts, replacements and what a supervision does with an end.
    turn: Arc<tokio::sync::Mutex<()>>,
}

impl<H: AppHost> std::fmt::Debug for Application<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("Application")
            .field("generation", &state.generation)
            .field("phase", &state.phase)
            .finish_non_exhaustive()
    }
}

impl<H: AppHost> Application<H> {
    /// No application yet, over `host`, whose launches take what `environment` answers then.
    pub fn new(host: Arc<H>, environment: Now) -> Application<H> {
        Application {
            host,
            environment,
            state: Arc::new(Mutex::new(State::default())),
            gate: Arc::new(Mutex::new(None)),
            turn: Arc::default(),
        }
    }

    /// Holds the liveness checks by `gate` from now on.
    pub fn attach_checks(&self, gate: Arc<dyn CheckGate>) {
        *self.gate.lock() = Some(gate);
    }

    /// What the agent did with the application that it supervises; none where it supervises none.
    pub fn supervised(&self) -> Option<SupervisedCommand> {
        let state = self.state.lock();
        state.declaration.as_ref()?.command.supervision.as_ref()?;
        let running = state.running.as_ref();
        Some(SupervisedCommand {
            name: APPLICATION_NAME.to_owned(),
            running: running.is_some_and(|running| running.exit.borrow().is_none()),
            execution_id: running.map(|running| running.id),
            restarts: state.counts.restarts,
            liveness_kills: state.counts.liveness_kills,
            last_end: state.counts.last_end,
        })
    }

    /// The application as it stands.
    pub fn status(&self) -> ApplicationStatus {
        let environment = (self.environment)();
        let state = self.state.lock();
        status_of(&state, &environment)
    }

    /// Launches the declared application once; the node owns its readiness.
    pub async fn start(
        &self,
        request: StartApplicationRequest,
    ) -> Result<ApplicationStatus, AgentError> {
        check_declaration(&request)?;
        let _turn = self.turn.lock().await;
        let environment = &(self.environment)();
        {
            let state = self.state.lock();
            if let Some(held) = &state.declaration {
                if *held != request {
                    return Err(conflict("another application is declared"));
                }
                return Ok(status_of(&state, environment));
            }
        }
        let env = launch_env(&request, environment);
        let launched = (self.host)
            .launch(request.command.clone(), env, LaunchFor::Run)
            .await;
        let mut state = self.state.lock();
        state.declaration = Some(request);
        state.generation = 1;
        state.environment = (environment.epoch.clone(), environment.revision);
        match launched {
            Ok(launched) => {
                state.phase = Some(ApplicationPhase::Running);
                state.failure = None;
                let running = self.supervise(launched, 1);
                state.running = Some(running);
            }
            Err(error) => {
                state.phase = Some(ApplicationPhase::Failed);
                state.failure = Some(Failure::from(error.message));
            }
        }
        Ok(status_of(&state, environment))
    }

    /// Replaces the application under the environment version and generation `request`
    /// expects and waits for its readiness check, within its wait.
    pub async fn restart(
        &self,
        key: &str,
        request: &RestartApplicationRequest,
    ) -> Result<ApplicationStatus, AgentError> {
        let _turn = self.turn.lock().await;
        let environment = &(self.environment)();
        let (declaration, generation, running, left, before) = {
            let state = self.state.lock();
            if let Some(last) = &state.last
                && last.key == key
                && last.environment.0 == environment.epoch
                && last.environment.1 == environment.revision
                && let Some(outcome) = &last.outcome
            {
                return Ok(outcome.clone());
            }
            let Some(declaration) = state.declaration.clone() else {
                return Err(refusal(
                    AgentErrorCode::NotFound,
                    "the guest holds no application",
                ));
            };
            (
                declaration,
                state.generation,
                state.running.as_ref().map(Running::ending),
                state.left.clone(),
                state.phase,
            )
        };
        if request.expected_epoch != environment.epoch
            || request.expected_revision != environment.revision
        {
            return Err(conflict(
                "the environment is not the version the restart expects",
            ));
        }
        if let Some(expected) = request.expected_generation
            && expected != generation
        {
            return Err(conflict(format!(
                "the application is at generation {generation}, not {expected}"
            )));
        }
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(u64::from(request.wait_ms));
        let env = launch_env(&declaration, environment);
        self.state.lock().begins(key, environment);
        let ended = self
            .end_run(&declaration, running, left, &env, deadline)
            .await;
        if let Err(reason) = ended {
            // The run before is the application still: its supervision, which waits for this turn,
            // judges it as if nothing had been asked.
            let mut state = self.state.lock();
            state.phase = before;
            let mut outcome = status_of(&state, environment);
            outcome.phase = ApplicationPhase::Failed;
            outcome.failure = Some(format!("{reason}; nothing was replaced"));
            return Ok(state.answered(key, environment, outcome));
        }
        let next = generation.saturating_add(1);
        {
            let mut state = self.state.lock();
            state.generation = next;
            state.phase = Some(ApplicationPhase::Starting);
            state.environment = (environment.epoch.clone(), environment.revision);
            // The supervision of the run before ends here: another generation runs.
            state.running = None;
            state.left = None;
        }
        let failure = self
            .begin_run(&declaration, env, deadline, next)
            .await
            .err();
        let mut state = self.state.lock();
        match failure {
            None => {
                state.phase = Some(ApplicationPhase::Ready);
                state.failure = None;
            }
            Some(reason) => {
                state.phase = Some(ApplicationPhase::Failed);
                state.failure = Some(reason);
            }
        }
        let outcome = status_of(&state, environment);
        Ok(state.answered(key, environment, outcome))
    }

    /// Runs the declared stop command, at most `most` and no longer than until `deadline`.
    async fn stop(
        &self,
        declaration: &StartApplicationRequest,
        env: &BTreeMap<String, String>,
        most: Duration,
        deadline: tokio::time::Instant,
    ) -> Result<(), String> {
        let Some(stop) = &declaration.stop else {
            return Ok(());
        };
        let command = ExecRequest {
            argv: stop.argv.clone(),
            ..beside(&declaration.command)
        };
        let wait = Duration::from_millis(u64::from(stop.timeout_ms))
            .min(most)
            .min(left_until(deadline));
        match run_to_end(&*self.host, command, env.clone(), wait).await {
            Ok(Some(0)) => Ok(()),
            Ok(Some(code)) => Err(format!("the stop command exited {code}")),
            Ok(None) => Err("the stop command ran past its time".to_owned()),
            Err(error) => Err(format!("the stop command: {}", error.message)),
        }
    }

    /// Ends the run before a replacement: the stop command, then SIGTERM, and SIGKILL after a
    /// grace; of a run that ended, what it left running. An error means that the run may still be
    /// there.
    async fn end_run(
        &self,
        declaration: &StartApplicationRequest,
        running: Option<Ending>,
        left: Option<EndLeft>,
        env: &BTreeMap<String, String>,
        deadline: tokio::time::Instant,
    ) -> Result<(), String> {
        if left_until(deadline).is_zero() {
            return Err("the restart was given no time".to_owned());
        }
        self.stop(declaration, env, Duration::MAX, deadline).await?;
        let Some(running) = running else {
            if let Some(end_left) = left {
                end_left().await;
            }
            return Ok(());
        };
        let grace = STOP_GRACE.min(left_until(deadline));
        if running.end(declaration, grace).await {
            return Ok(());
        }
        Err("the application did not end".to_owned())
    }

    /// Starts the command as generation `generation` and waits for its readiness check. One that
    /// does not pass ends what was started.
    async fn begin_run(
        &self,
        declaration: &StartApplicationRequest,
        env: BTreeMap<String, String>,
        deadline: tokio::time::Instant,
        generation: u64,
    ) -> Result<(), Failure> {
        if left_until(deadline).is_zero() {
            return Err("no time was left to start the application"
                .to_owned()
                .into());
        }
        let launched = self
            .host
            .launch(declaration.command.clone(), env.clone(), LaunchFor::Run)
            .await
            .map_err(|error| format!("the application did not start: {}", error.message))?;
        let readiness = &declaration.readiness;
        let period = Duration::from_millis(u64::from(readiness.period_ms.max(1)));
        let within = Duration::from_millis(u64::from(readiness.timeout_ms.max(1)));
        // The limit of the whole readiness, as at the first start, and not of one check.
        let began = tokio::time::Instant::now();
        let until = deadline.min(began + within);
        let mut exit = launched.exit.clone();
        let ready = loop {
            let left = left_until(until);
            if left.is_zero() {
                break false;
            }
            let checked = async {
                let passed = self
                    .host
                    .check(
                        readiness.probe.clone(),
                        beside(&declaration.command),
                        env.clone(),
                        left.min(READINESS_CHECK_BOUND),
                    )
                    .await;
                if !passed {
                    tokio::time::sleep(period.min(left_until(until))).await;
                }
                passed
            };
            // An application that ended is not waited for, whatever a check of it does.
            let passed = tokio::select! {
                biased;
                code = failed_exit(&mut exit, declaration) => {
                    let how = exit_text(code, launched.for_memory.load(Ordering::SeqCst));
                    let last_output = launched.said.of_ended().await;
                    (launched.end_left)().await;
                    return Err(Failure {
                        reason: format!("the application exited {how}"),
                        exit_code: Some(code),
                        last_output,
                    });
                }
                passed = checked => passed,
            };
            if passed {
                break true;
            }
        };
        if !ready {
            // What a launcher left running ends by the stop command alone.
            let after = tokio::time::Instant::now() + FAILED_STOP;
            let stopped = self.stop(declaration, &env, FAILED_STOP, after).await;
            let ended = launched.ending().end(declaration, STOP_GRACE).await;
            let mut reason = format!(
                "the readiness check did not pass within {} ms",
                until.saturating_duration_since(began).as_millis()
            );
            if let Err(stop) = stopped {
                reason = format!("{reason}; {stop}");
            }
            if !ended {
                // Still the application's run, so that the next replacement ends it first.
                reason = format!("{reason}; the application did not end");
                self.own(launched, generation);
            }
            return Err(reason.into());
        }
        self.own(launched, generation);
        Ok(())
    }

    /// Makes `launched` the run of `generation`, supervised.
    fn own(&self, launched: Launched, generation: u64) {
        let running = self.supervise(launched, generation);
        self.state.lock().running = Some(running);
    }

    /// Watches a launch: its end is recorded, and its supervision's restart policy starts it
    /// again while it is still the generation's process. An end during a replacement is judged
    /// after it, and only where that replaced nothing.
    fn supervise(&self, launched: Launched, generation: u64) -> Running {
        let running = launched.running();
        let Launched {
            id,
            mut signal,
            mut end_left,
            exit,
            said,
            for_memory,
        } = launched;
        let state = Arc::clone(&self.state);
        let host = Arc::clone(&self.host);
        let now = Arc::clone(&self.environment);
        let gate = Arc::clone(&self.gate);
        let turn = Arc::clone(&self.turn);
        tokio::spawn(async move {
            let mut id = id;
            let mut exit = exit;
            let mut said = said;
            let mut for_memory = for_memory;
            let mut pause = RESTART_FIRST;
            loop {
                let started = tokio::time::Instant::now();
                let declared = state.lock().declaration.as_ref().map(|d| d.command.clone());
                let Some(command) = declared else {
                    return;
                };
                let Some((code, by_liveness)) =
                    until_end(host.as_ref(), &gate, &command, &mut exit, &signal).await
                else {
                    return;
                };
                let last_output = said.of_ended().await;
                let for_memory_now = for_memory.load(Ordering::SeqCst);
                // Held until what the run left running is ended: a replacement starts after it.
                let ends = turn.lock().await;
                let launcher = {
                    let mut held = state.lock();
                    if !held.is_run(generation, id) {
                        return;
                    }
                    held.counts.liveness_kills += u64::from(by_liveness);
                    held.counts.last_end = Some(SupervisedEnd {
                        exit_code: i32::try_from(code).unwrap_or(-1),
                        oom_killed: for_memory_now,
                        liveness: by_liveness,
                        at_unix_ms: unix_ms(),
                    });
                    let Some(declaration) = held.declaration.clone() else {
                        return;
                    };
                    let policy = declaration
                        .command
                        .supervision
                        .as_ref()
                        .and_then(|s| s.restart)
                        .unwrap_or(RestartPolicy::Never);
                    let again = match policy {
                        RestartPolicy::Never => false,
                        RestartPolicy::OnFailure => by_liveness || code != 0,
                        RestartPolicy::Always => true,
                    };
                    let launcher = !by_liveness && launched_what_runs(&declaration, code);
                    if !again {
                        held.running = None;
                        if !launcher {
                            held.left = Some(end_left);
                            held.phase = Some(ApplicationPhase::Failed);
                            let how = if by_liveness {
                                "failed its liveness check and exited"
                            } else {
                                "exited"
                            };
                            let code_text = exit_text(code, for_memory_now);
                            held.failure = Some(Failure {
                                reason: format!("the application {how} {code_text}"),
                                exit_code: Some(code),
                                last_output,
                            });
                        }
                        return;
                    }
                    launcher
                };
                if !launcher {
                    end_left().await;
                }
                drop(ends);
                if started.elapsed() >= RESTART_RESET {
                    pause = RESTART_FIRST;
                }
                let next = loop {
                    tokio::time::sleep(pause).await;
                    pause = (pause * 2).min(RESTART_MOST);
                    // Held until the new run is the application's: a replacement ends it then. What
                    // a hook closed for a capture does not start again before it is over.
                    let _turn = loop {
                        agentrun_agent_core::unheld(|| holds_of(&gate)).await;
                        let turn = turn.lock().await;
                        if !holds_of(&gate).held {
                            break turn;
                        }
                    };
                    let environment = now();
                    let (command, env) = {
                        let held = state.lock();
                        if !held.is_run(generation, id) {
                            return;
                        }
                        let Some(declaration) = &held.declaration else {
                            return;
                        };
                        let env = launch_env(declaration, &environment);
                        (declaration.command.clone(), env)
                    };
                    let launched = host.launch(command, env, LaunchFor::Run).await;
                    let mut held = state.lock();
                    match launched {
                        Ok(next) => {
                            if held.phase == Some(ApplicationPhase::Failed) {
                                held.phase = Some(ApplicationPhase::Running);
                                held.failure = None;
                            }
                            held.counts.restarts += 1;
                            held.environment = (environment.epoch, environment.revision);
                            held.running = Some(next.running());
                            break next;
                        }
                        Err(error) => {
                            let reason = &error.message;
                            let reason = format!("the application did not start again: {reason}");
                            held.phase = Some(ApplicationPhase::Failed);
                            held.failure = Some(reason.into());
                        }
                    }
                };
                Launched {
                    id,
                    signal,
                    end_left,
                    exit,
                    said,
                    for_memory,
                } = next;
            }
        });
        running
    }
}

/// Whether a command that ended with `code` only launched what runs: it ended well, and it
/// declares how that is stopped.
fn launched_what_runs(declaration: &StartApplicationRequest, code: i64) -> bool {
    code == 0 && declaration.stop.is_some()
}

/// An exit code as a failure tells it.
fn exit_text(code: i64, for_memory: bool) -> String {
    match for_memory {
        true => format!("{code}: the guest ran out of memory"),
        false => code.to_string(),
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The time left until `deadline`.
fn left_until(deadline: tokio::time::Instant) -> Duration {
    deadline.saturating_duration_since(tokio::time::Instant::now())
}

/// Ends a process group: SIGTERM, and SIGKILL after `grace`. Whether its leader ended. One that
/// ended already is not signalled: its group's ID may be another's by now.
async fn end_process(
    signal: &(dyn Fn(bool) + Send + Sync),
    exit: &mut watch::Receiver<Option<i64>>,
    grace: Duration,
) -> bool {
    if exit.borrow().is_some() {
        return true;
    }
    signal(false);
    if wait_exit(exit, grace).await.is_some() {
        return true;
    }
    signal(true);
    wait_exit(exit, KILL_GRACE).await.is_some()
}

/// A command that runs beside the application, its stop or its check: in the application's
/// directory, as its user and in its confinement.
fn beside(command: &ExecRequest) -> ExecRequest {
    ExecRequest {
        argv: Vec::new(),
        cwd: command.cwd.clone(),
        env: command.env.clone(),
        run_as: command.run_as.clone(),
        confinement: command.confinement.clone(),
        name: None,
        supervision: None,
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    }
}

/// The environment a launch of the application takes: the sandbox's map, then the start's own.
fn launch_env(
    _request: &StartApplicationRequest,
    environment: &Environment,
) -> BTreeMap<String, String> {
    environment.entries.clone()
}

fn check_declaration(request: &StartApplicationRequest) -> Result<(), AgentError> {
    let command = &request.command;
    if command.argv.is_empty() || command.argv.iter().any(String::is_empty) {
        return Err(invalid(
            "the application's argv is empty or holds an empty argument",
        ));
    }
    // The agent names the application, and resolves its defaults at each launch.
    if command.name.is_some() || command.env.is_some() || command.confinement.is_some() {
        return Err(invalid(
            "an application's command names no name, environment or confinement",
        ));
    }
    Ok(())
}

fn status_of(state: &State, environment: &Environment) -> ApplicationStatus {
    let (epoch, revision) = if state.declaration.is_some() {
        state.environment.clone()
    } else {
        (environment.epoch.clone(), environment.revision)
    };
    ApplicationStatus {
        generation: state.generation,
        phase: state.phase.unwrap_or(ApplicationPhase::Absent),
        environment_epoch: epoch,
        environment_revision: revision,
        execution_id: state.running.as_ref().map(|running| running.id),
        failure: state.failure.as_ref().map(|failure| failure.reason.clone()),
        exit_code: state.failure.as_ref().and_then(|failure| failure.exit_code),
        last_output: (state.failure.as_ref()).and_then(|failure| failure.last_output.clone()),
        operation_id: state.last.as_ref().map(|last| last.key.clone()),
    }
}

/// The application's host on a Linux guest: launches on the birth threads, with the
/// processes' output read and dropped but for the last of its standard error, and readiness
/// checks on the guest's loopback.
#[derive(Clone, Debug)]
pub struct LinuxAppHost {
    /// The birth threads.
    pub births: crate::spawn::Births,
    /// What a spawn needs beside its request.
    pub launcher: crate::spawn::Launcher,
    /// The agent's own sentry, in a sentry guest: the application runs in it.
    pub sentry: Option<crate::sentry::AgentSentry>,
}

/// The execution IDs of the application's launches: apart from the core's.
static LAUNCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 48);

impl AppHost for LinuxAppHost {
    fn launch(
        &self,
        command: ExecRequest,
        env: BTreeMap<String, String>,
        what: LaunchFor,
    ) -> BoxFuture<Result<Launched, AgentError>> {
        use agentrun_agent_core::{LaunchKind, LaunchSpec, Signal, WholeTree};
        use agentrun_guest_wire::operations::OutputStream;
        use tokio::io::AsyncReadExt as _;
        let spec = LaunchSpec {
            kind: LaunchKind::Pipes,
            argv: command.argv,
            env: env.into_iter().collect(),
            cwd: command.cwd,
            run_as: command.run_as,
            confinement: command.confinement,
            oom_score_adj: command.oom_score_adj,
            whole_tree: match what {
                LaunchFor::Run => WholeTree::Preferred,
                _ => WholeTree::Unasked,
            },
        };
        let started = crate::spawn::start(&self.births, &self.launcher, self.sentry.as_ref(), spec);
        Box::pin(async move {
            let spawned = started.await.map_err(|error| error.error)?;
            drop(spawned.input);
            let said = Arc::new(LastOutput::default());
            for (stream, mut output) in spawned.outputs {
                let kept = (stream == OutputStream::Stderr).then(|| Arc::clone(&said));
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 << 10];
                    while let Ok(read) = output.read(&mut buffer).await
                        && read > 0
                    {
                        if let Some(kept) = &kept {
                            kept.push(&buffer[..read]);
                        }
                    }
                    if let Some(kept) = kept {
                        kept.end();
                    }
                });
            }
            let control: Arc<dyn agentrun_agent_core::ProcessControl> = Arc::from(spawned.control);
            let (ended, exit) = watch::channel(None);
            let waited = Arc::clone(&control);
            let ends = Arc::new(AtomicBool::new(false));
            let is_ended = Arc::clone(&ends);
            let for_memory = Arc::new(AtomicBool::new(false));
            let was_for_memory = Arc::clone(&for_memory);
            tokio::spawn(async move {
                let info = waited.exited().await;
                was_for_memory.store(waited.oom_killed(&info), Ordering::SeqCst);
                // What is left of a run that was told to end goes with its leader: the next run
                // needs its port. Before the reap, while the group's ID is still its own.
                let whole = is_ended.load(Ordering::SeqCst);
                if whole {
                    let _ = waited.signal(Signal::Kill);
                }
                waited.reap();
                if whole {
                    waited.emptied(LEFT_GRACE).await;
                }
                let _ = ended.send(Some(info.code));
            });
            let id = LAUNCHES.fetch_add(1, Ordering::Relaxed);
            let left = Arc::clone(&control);
            Ok(Launched {
                id,
                end_left: Arc::new(move || {
                    left.end_left();
                    left.emptied(LEFT_GRACE)
                }),
                signal: Arc::new(move |kill| {
                    ends.store(true, Ordering::SeqCst);
                    let _ = control.signal(if kill {
                        Signal::Kill
                    } else {
                        Signal::Terminate
                    });
                }),
                exit,
                said,
                for_memory,
            })
        })
    }

    fn check(
        &self,
        probe: ApplicationProbe,
        place: ExecRequest,
        env: BTreeMap<String, String>,
        timeout: Duration,
    ) -> BoxFuture<bool> {
        let host = self.clone();
        Box::pin(async move {
            match probe {
                ApplicationProbe::Tcp(tcp) => {
                    let Ok(port) = u16::try_from(tcp.port) else {
                        return false;
                    };
                    matches!(
                        tokio::time::timeout(timeout, agentrun_agent_core::connect_loopback(port))
                            .await,
                        Ok(Ok(_))
                    )
                }
                ApplicationProbe::Http(http) => {
                    let Ok(port) = u16::try_from(http.port) else {
                        return false;
                    };
                    tokio::time::timeout(timeout, http_ok(port, http.path))
                        .await
                        .unwrap_or(false)
                }
                ApplicationProbe::Exec(exec) => {
                    let command = ExecRequest {
                        argv: exec.argv,
                        ..place
                    };
                    matches!(run_to_end(&host, command, env, timeout).await, Ok(Some(0)))
                }
            }
        })
    }
}

/// Whether a `GET` of `path` on the loopback's `port` answers a 2xx status.
pub async fn http_ok(port: u16, path: String) -> bool {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let Ok(mut stream) = agentrun_agent_core::connect_loopback(port).await else {
        return false;
    };
    let host = agentrun_agent_core::loopback_host(&stream, port);
    let request = format!("GET {path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    let mut read = 0;
    while read < head.len() {
        match stream.read(&mut head[read..]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => read += n,
        }
    }
    status_is_success(&head[..read])
}

/// Whether an HTTP status line's start names a 2xx status.
pub fn status_is_success(head: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(head) else {
        return false;
    };
    let mut words = text.split(' ');
    matches!(words.next(), Some(version) if version.starts_with("HTTP/"))
        && words
            .next()
            .is_some_and(|code| code.len() == 3 && code.starts_with('2'))
}

#[cfg(test)]
#[path = "application.test.rs"]
mod tests;
