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
//!   waits for the readiness check: `ready`, or `failed` with the new process ended. It names the
//!   environment version and the generation it expects, and an identical retry under its key
//!   answers the kept outcome. A supervision's restart policy starts an ended command again
//!   after a pause that doubles from 10 s to 300 s, reset by a run of 600 s.
//! - **Liveness.** Where the declaration's supervision names a liveness, it is checked like a
//!   named execution's: every `period_ms` from `initial_delay_ms` after each start, and
//!   `failure_threshold` failures in a row end the process (SIGTERM to its group, SIGKILL after
//!   10 s), which the restart policy counts as a failure. No check runs while the agent's
//!   checks are held (a freeze or a `before_checkpoint` hook), and after a restore's seed each
//!   check waits out its initial delay again.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_core::{BoxFuture, conflict, refusal};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    AgentErrorCode, ApplicationPhase, ApplicationProbe, ApplicationStatus, EnvironmentApplyMode,
    EnvironmentSnapshot, ExecRequest, Liveness, LivenessProbe, RestartApplicationRequest,
    RestartPolicy, SetEnvironmentRequest, StartApplicationRequest,
};
use parking_lot::Mutex;
use tokio::sync::watch;

use crate::env_file::{EnvFile, RESERVED_PREFIX, valid_name};

/// The reserved name of the template's application.
pub const APPLICATION_NAME: &str = "template-start";

/// The grace between SIGTERM and SIGKILL of a replaced application.
pub const STOP_GRACE: Duration = Duration::from_secs(10);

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

/// A launched process of the application: its execution, how to signal it, and its exit.
pub struct Launched {
    /// The execution's ID.
    pub id: u64,
    /// Ends the process's group: `true` for SIGKILL, `false` for SIGTERM.
    pub signal: Box<dyn Fn(bool) + Send + Sync>,
    /// The exit code once the process ended.
    pub exit: watch::Receiver<Option<i64>>,
}

impl std::fmt::Debug for Launched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launched")
            .field("id", &self.id)
            .field("exit", &*self.exit.borrow())
            .finish_non_exhaustive()
    }
}

/// What the application runs on: its launches and one try of its readiness check.
pub trait AppHost: Send + Sync + 'static {
    /// Starts `command` with `env` over the platform's defaults.
    fn launch(
        &self,
        command: ExecRequest,
        env: BTreeMap<String, String>,
    ) -> BoxFuture<Result<Launched, AgentError>>;

    /// Runs one try of `probe`, bounded by `timeout`; whether it passed.
    fn check(
        &self,
        probe: ApplicationProbe,
        env: BTreeMap<String, String>,
        timeout: Duration,
    ) -> BoxFuture<bool>;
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
    let mut launched = host.launch(command, env).await?;
    let code = wait_exit(&mut launched.exit, wait).await;
    if code.is_none() {
        (launched.signal)(true);
    }
    Ok(code)
}

/// What holds the application's liveness checks, as it holds a named execution's.
pub trait CheckGate: Send + Sync + 'static {
    /// Whether every liveness check is held now.
    fn held(&self) -> bool;
    /// Moves at each restore's seed: a check then waits out its initial delay again.
    fn restores(&self) -> watch::Receiver<u64>;
}

impl<P: agentrun_agent_core::GuestPlatform> CheckGate for agentrun_agent_core::Agent<P> {
    fn held(&self) -> bool {
        self.checks_held()
    }

    fn restores(&self) -> watch::Receiver<u64> {
        agentrun_agent_core::Agent::restores(self)
    }
}

/// The gate of the checks, once the agent that holds them exists.
type Gate = Arc<Mutex<Option<Arc<dyn CheckGate>>>>;

/// Waits for a launch's end, checking the liveness where one is declared; answers its exit code
/// and whether a liveness end ended it.
async fn until_end<H: AppHost>(
    host: &H,
    gate: &Gate,
    liveness: Option<&Liveness>,
    exit: &mut watch::Receiver<Option<i64>>,
    signal: &Stopper,
) -> Option<(i64, bool)> {
    let code_of = |code: Option<i64>| code.unwrap_or(-1);
    let Some(liveness) = liveness else {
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
                if gate.lock().as_ref().is_some_and(|gate| gate.held()) {
                    continue;
                }
                if host.check(probe.clone(), BTreeMap::new(), timeout).await {
                    failures = 0;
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

/// The application's state.
#[derive(Default)]
struct State {
    declaration: Option<StartApplicationRequest>,
    generation: u64,
    phase: Option<ApplicationPhase>,
    environment: (String, u64),
    /// The environment the application's launches take.
    env: BTreeMap<String, String>,
    running: Option<Running>,
    failure: Option<String>,
    /// The last replacement: its key and its outcome.
    last: Option<(String, ApplicationStatus)>,
}

/// Ends a launch's process group: `true` for SIGKILL, `false` for SIGTERM.
type Stopper = Arc<dyn Fn(bool) + Send + Sync>;

struct Running {
    id: u64,
    signal: Stopper,
    exit: watch::Receiver<Option<i64>>,
}

/// The template's application.
pub struct Application<H: AppHost> {
    host: Arc<H>,
    state: Arc<Mutex<State>>,
    gate: Gate,
    /// Serializes starts and replacements.
    turn: tokio::sync::Mutex<()>,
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
    /// No application yet, over `host`.
    pub fn new(host: Arc<H>) -> Application<H> {
        Application {
            host,
            state: Arc::new(Mutex::new(State::default())),
            gate: Arc::new(Mutex::new(None)),
            turn: tokio::sync::Mutex::new(()),
        }
    }

    /// Holds the liveness checks by `gate` from now on.
    pub fn attach_checks(&self, gate: Arc<dyn CheckGate>) {
        *self.gate.lock() = Some(gate);
    }

    /// The application as it stands under `environment`.
    pub fn status(&self, environment: &Environment) -> ApplicationStatus {
        let state = self.state.lock();
        status_of(&state, environment)
    }

    /// Launches the declared application once; the node owns its readiness.
    pub async fn start(
        &self,
        request: StartApplicationRequest,
        environment: &Environment,
    ) -> Result<ApplicationStatus, AgentError> {
        check_declaration(&request)?;
        let _turn = self.turn.lock().await;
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
        let launched = self.host.launch(request.command.clone(), env.clone()).await;
        let mut state = self.state.lock();
        state.declaration = Some(request);
        state.env = env;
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
                state.failure = Some(error.message.clone());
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
        environment: &Environment,
    ) -> Result<ApplicationStatus, AgentError> {
        let _turn = self.turn.lock().await;
        let (declaration, generation, running) = {
            let state = self.state.lock();
            if let Some((held, outcome)) = &state.last
                && held == key
                && outcome.environment_epoch == environment.epoch
                && outcome.environment_revision == environment.revision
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
                state
                    .running
                    .as_ref()
                    .map(|r| (Arc::clone(&r.signal), r.exit.clone())),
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
        let next = generation.saturating_add(1);
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(u64::from(request.wait_ms));
        let env = launch_env(&declaration, environment);
        {
            let mut state = self.state.lock();
            state.generation = next;
            state.phase = Some(ApplicationPhase::Stopping);
            state.environment = (environment.epoch.clone(), environment.revision);
            state.env = env.clone();
            // The old supervision is invalidated: its exit starts nothing again.
            state.running = None;
        }
        let failure = self
            .replace(&declaration, running, env.clone(), deadline, next)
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
        let mut outcome = status_of(&state, environment);
        outcome.operation_id = Some(key.to_owned());
        state.last = Some((key.to_owned(), outcome.clone()));
        Ok(outcome)
    }

    async fn replace(
        &self,
        declaration: &StartApplicationRequest,
        running: Option<(Stopper, watch::Receiver<Option<i64>>)>,
        env: BTreeMap<String, String>,
        deadline: tokio::time::Instant,
        generation: u64,
    ) -> Result<(), String> {
        if let Some(stop) = &declaration.stop {
            let command = ExecRequest {
                argv: stop.argv.clone(),
                ..stop_command(&declaration.command)
            };
            let wait = Duration::from_millis(u64::from(stop.timeout_ms));
            match run_to_end(&*self.host, command, env.clone(), wait).await {
                Ok(Some(0)) => {}
                Ok(Some(code)) => return Err(format!("the stop command exited {code}")),
                Ok(None) => return Err("the stop command ran past its time".to_owned()),
                Err(error) => return Err(format!("the stop command: {}", error.message)),
            }
        }
        if let Some((signal, mut exit)) = running {
            signal(false);
            if wait_exit(&mut exit, STOP_GRACE).await.is_none() {
                signal(true);
                wait_exit(&mut exit, STOP_GRACE).await;
            }
        }
        {
            self.state.lock().phase = Some(ApplicationPhase::Starting);
        }
        let launched = self
            .host
            .launch(declaration.command.clone(), env.clone())
            .await
            .map_err(|error| format!("the application did not start: {}", error.message))?;
        let readiness = &declaration.readiness;
        let period = Duration::from_millis(u64::from(readiness.period_ms.max(1)));
        let timeout = Duration::from_millis(u64::from(readiness.timeout_ms.max(1)));
        let ready = loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break false;
            }
            if launched.exit.borrow().is_some() {
                break false;
            }
            if self
                .host
                .check(readiness.probe.clone(), env.clone(), timeout.min(left))
                .await
            {
                break true;
            }
            tokio::time::sleep(
                period.min(deadline.saturating_duration_since(tokio::time::Instant::now())),
            )
            .await;
        };
        if !ready {
            (launched.signal)(false);
            let mut exit = launched.exit.clone();
            if wait_exit(&mut exit, STOP_GRACE).await.is_none() {
                (launched.signal)(true);
            }
            return Err("the readiness check did not pass".to_owned());
        }
        let running = self.supervise(launched, generation);
        self.state.lock().running = Some(running);
        Ok(())
    }

    /// Watches a launch: its end is recorded, and its supervision's restart policy starts it
    /// again while it is still the generation's process.
    fn supervise(&self, launched: Launched, generation: u64) -> Running {
        let Launched { id, signal, exit } = launched;
        let signal: Stopper = Arc::from(signal);
        let running = Running {
            id,
            signal,
            exit: exit.clone(),
        };
        let state = Arc::clone(&self.state);
        let host = Arc::clone(&self.host);
        let gate = Arc::clone(&self.gate);
        let mut signal = Arc::clone(&running.signal);
        tokio::spawn(async move {
            let mut id = id;
            let mut exit = exit;
            let mut pause = RESTART_FIRST;
            loop {
                let started = tokio::time::Instant::now();
                let liveness = state
                    .lock()
                    .declaration
                    .as_ref()
                    .and_then(|declaration| declaration.command.supervision.as_ref())
                    .and_then(|supervision| supervision.liveness.clone());
                let Some((code, by_liveness)) =
                    until_end(host.as_ref(), &gate, liveness.as_ref(), &mut exit, &signal).await
                else {
                    return;
                };
                let (command, env) = {
                    let mut held = state.lock();
                    let current = held.generation == generation
                        && held.running.as_ref().is_some_and(|r| r.id == id);
                    if !current {
                        return;
                    }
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
                    if !again {
                        held.running = None;
                        held.phase = Some(ApplicationPhase::Failed);
                        held.failure = Some(if by_liveness {
                            format!("the application failed its liveness check and exited {code}")
                        } else {
                            format!("the application exited {code}")
                        });
                        return;
                    }
                    (declaration.command, held.env.clone())
                };
                if started.elapsed() >= RESTART_RESET {
                    pause = RESTART_FIRST;
                }
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(RESTART_MOST);
                let Ok(next) = host.launch(command, env).await else {
                    let mut held = state.lock();
                    held.phase = Some(ApplicationPhase::Failed);
                    held.failure = Some("the application did not start again".to_owned());
                    held.running = None;
                    return;
                };
                let mut held = state.lock();
                if held.generation != generation {
                    (next.signal)(true);
                    return;
                }
                id = next.id;
                exit = next.exit.clone();
                signal = Arc::from(next.signal);
                held.running = Some(Running {
                    id: next.id,
                    signal: Arc::clone(&signal),
                    exit: next.exit,
                });
            }
        });
        running
    }
}

/// The stop command's identity and place: the application's user, directory and confinement.
fn stop_command(command: &ExecRequest) -> ExecRequest {
    ExecRequest {
        argv: Vec::new(),
        cwd: command.cwd.clone(),
        env: command.env.clone(),
        run_as: command.run_as.clone(),
        confinement: command.confinement.clone(),
        name: None,
        supervision: None,
        oom_score_adj: None,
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
        failure: state.failure.clone(),
        operation_id: state.last.as_ref().map(|(key, _)| key.clone()),
    }
}

/// The application's host on a Linux guest: launches on the birth threads, with the
/// processes' output read and dropped, and readiness checks on the guest's loopback.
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
    ) -> BoxFuture<Result<Launched, AgentError>> {
        use agentrun_agent_core::{LaunchKind, LaunchSpec, Signal};
        use tokio::io::AsyncReadExt as _;
        let spec = LaunchSpec {
            kind: LaunchKind::Pipes,
            argv: command.argv,
            env: env.into_iter().collect(),
            cwd: command.cwd,
            run_as: command.run_as,
            confinement: command.confinement,
            oom_score_adj: command.oom_score_adj,
        };
        let started = crate::spawn::start(&self.births, &self.launcher, self.sentry.as_ref(), spec);
        Box::pin(async move {
            let spawned = started.await.map_err(|error| error.error)?;
            drop(spawned.input);
            for (_, mut output) in spawned.outputs {
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 << 10];
                    while matches!(output.read(&mut buffer).await, Ok(read) if read > 0) {}
                });
            }
            let control: Arc<dyn agentrun_agent_core::ProcessControl> = Arc::from(spawned.control);
            let (ended, exit) = watch::channel(None);
            let waited = Arc::clone(&control);
            tokio::spawn(async move {
                let info = waited.exited().await;
                waited.reap();
                let _ = ended.send(Some(info.code));
            });
            let id = LAUNCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(Launched {
                id,
                signal: Box::new(move |kill| {
                    let _ = control.signal(if kill {
                        Signal::Kill
                    } else {
                        Signal::Terminate
                    });
                }),
                exit,
            })
        })
    }

    fn check(
        &self,
        probe: ApplicationProbe,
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
                        tokio::time::timeout(
                            timeout,
                            tokio::net::TcpStream::connect(("127.0.0.1", port))
                        )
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
                        cwd: None,
                        env: None,
                        run_as: None,
                        confinement: None,
                        name: None,
                        supervision: None,
                        oom_score_adj: None,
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
    let Ok(mut stream) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await else {
        return false;
    };
    let request =
        format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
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
