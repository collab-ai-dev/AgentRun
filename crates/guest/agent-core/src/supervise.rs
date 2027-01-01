//! Supervision of named executions: liveness checks and restarts, for as long as the guest runs.
//!
//! - **Liveness.** Every `period_ms` from `initial_delay_ms` after each start, a TCP connect to
//!   the loopback or an HTTP `GET` that answers 2xx, within `timeout_ms`. `failure_threshold`
//!   failures in a row end the execution: SIGTERM to its group, SIGKILL after a 10 s grace.
//! - **Restart.** `never`, `on_failure` (an exit other than 0, or a liveness end) or `always`,
//!   after a pause of 10 s doubled after each start, up to 300 s; a run of at least 600 s
//!   resets it. What the run before left running is ended first. A kill a client asks for ends the
//!   supervision for good.
//! - **Holds.** No check runs and no restart begins while the guest's filesystems are frozen or a
//!   hook closed the application for a capture, and no check while the SDK daemon it is of rests; a
//!   held check counts no failure. What a hook stopped starts again in a guest that is whole.
//! - **Restore, and the end of a hook's hold.** Each check waits out its initial delay again, with
//!   no failure counted.
//! - **Counters.** An execution that takes over a name goes on with its counts, unless the name
//!   ended 600 s ago or more.
//!
//! At most 32 names are supervised; a name whose supervision ended gives its place to a new one.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_state::{ProcessKind, Refusal};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    Confinement, ExecRequest, Liveness, LivenessProbe, RestartPolicy, SandboxNetwork,
    SupervisedCommand, SupervisedEnd,
};
use parking_lot::Mutex;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until};

use crate::agent::Shared;
use crate::error::{exhausted, invalid};
use crate::platform::{ExitInfo, GuestPlatform, LaunchKind, LaunchSpec};
use crate::process::Process;

/// The names supervised at most.
pub const SUPERVISED_MOST: usize = 32;

/// The pauses and graces of supervision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupervisionTimings {
    /// The first pause before a restart.
    pub restart_first: Duration,
    /// The longest pause before a restart.
    pub restart_most: Duration,
    /// A run at least this long resets the pause.
    pub restart_reset: Duration,
    /// The grace between SIGTERM and SIGKILL of a liveness end.
    pub kill_grace: Duration,
}

impl Default for SupervisionTimings {
    fn default() -> Self {
        SupervisionTimings {
            restart_first: Duration::from_secs(10),
            restart_most: Duration::from_secs(300),
            restart_reset: Duration::from_secs(600),
            kill_grace: Duration::from_secs(10),
        }
    }
}

/// Checks a supervision the request carries: it needs a name, and a liveness a process on the
/// guest's network.
pub(crate) fn check(request: &ExecRequest) -> Result<(), AgentError> {
    let Some(supervision) = &request.supervision else {
        return Ok(());
    };
    if request.name.is_none() {
        return Err(invalid("a supervision needs a name"));
    }
    if supervision.liveness.is_some()
        && let Some(Confinement::Sandbox(sandbox)) = &request.confinement
        && sandbox.network == SandboxNetwork::Private
    {
        return Err(invalid(
            "a liveness check needs a process on the guest's network, not a private one",
        ));
    }
    Ok(())
}

/// How long the counts of a name outlive its last end.
const COUNTS_KEPT: Duration = Duration::from_secs(600);

/// What the agent did with one name.
#[derive(Clone, Debug, Default)]
struct State {
    running: bool,
    execution_id: Option<u64>,
    restarts: u64,
    liveness_kills: u64,
    last_end: Option<SupervisedEnd>,
    /// When it ended last.
    ended: Option<Instant>,
    /// The supervision ended: no start follows.
    over: bool,
}

impl State {
    /// The state of `execution`, which runs under the name from now on.
    fn taken_over_by(&self, execution: u64) -> State {
        let kept = match self.ended {
            Some(ended) if ended.elapsed() >= COUNTS_KEPT => State::default(),
            _ => self.clone(),
        };
        State {
            running: true,
            execution_id: Some(execution),
            over: false,
            ..kept
        }
    }
}

/// One supervised name: its request and what was done with it.
#[derive(Debug)]
struct Entry {
    request: ExecRequest,
    state: Mutex<State>,
}

/// The supervised names.
#[derive(Debug)]
pub(crate) struct Supervisor {
    names: Mutex<BTreeMap<String, Arc<Entry>>>,
    restores: watch::Sender<u64>,
    timings: Mutex<SupervisionTimings>,
}

impl Default for Supervisor {
    fn default() -> Self {
        Supervisor {
            names: Mutex::new(BTreeMap::new()),
            restores: watch::channel(0).0,
            timings: Mutex::new(SupervisionTimings::default()),
        }
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

impl Supervisor {
    /// Sets the pauses and graces (tests shorten them).
    pub(crate) fn set_timings(&self, timings: SupervisionTimings) {
        *self.timings.lock() = timings;
    }

    /// Whether a supervision of `name` has room: a name already held, a free place, or the
    /// place of a name whose supervision ended.
    pub(crate) fn room(&self, name: &str) -> Result<(), AgentError> {
        let mut names = self.names.lock();
        if names.contains_key(name) || names.len() < SUPERVISED_MOST {
            return Ok(());
        }
        let ended = names
            .iter()
            .find(|(_, entry)| entry.state.lock().over)
            .map(|(name, _)| name.clone());
        match ended {
            Some(ended) => {
                names.remove(&ended);
                Ok(())
            }
            None => Err(exhausted(format!(
                "the agent supervises {SUPERVISED_MOST} names already"
            ))),
        }
    }

    /// An execution started under `name` with no supervision: the name's supervision ends.
    pub(crate) fn release(&self, name: &str) {
        self.names.lock().remove(name);
    }

    /// What the agent did with each name, by name.
    pub(crate) fn report(&self) -> Vec<SupervisedCommand> {
        self.names
            .lock()
            .iter()
            .map(|(name, entry)| {
                let state = entry.state.lock();
                SupervisedCommand {
                    name: name.clone(),
                    running: state.running,
                    execution_id: state.execution_id,
                    restarts: state.restarts,
                    liveness_kills: state.liveness_kills,
                    last_end: state.last_end,
                }
            })
            .collect()
    }

    /// The guest took a new restore's seed, or what a hook closed is open again: every check waits
    /// out its initial delay again.
    pub(crate) fn restored(&self) {
        self.restores
            .send_modify(|count| *count = count.wrapping_add(1));
    }

    /// Moves at each restore's seed and at the end of a hook's hold.
    pub(crate) fn subscribe_restores(&self) -> watch::Receiver<u64> {
        self.restores.subscribe()
    }

    fn current(&self, name: &str, entry: &Arc<Entry>) -> bool {
        self.names
            .lock()
            .get(name)
            .is_some_and(|held| Arc::ptr_eq(held, entry))
    }
}

/// Supervises `process`, which `request` started under its name.
pub(crate) fn adopt<P: GuestPlatform>(
    shared: &Arc<Shared<P>>,
    request: ExecRequest,
    process: Arc<Process>,
) {
    let Some(name) = request.name.clone() else {
        return;
    };
    let entry = {
        let mut names = shared.supervisor.names.lock();
        let before = names.get(&name).map(|entry| entry.state.lock().clone());
        let state = before.unwrap_or_default();
        let entry = Arc::new(Entry {
            request,
            state: Mutex::new(state.taken_over_by(process.reference.id)),
        });
        names.insert(name.clone(), Arc::clone(&entry));
        entry
    };
    shared.rest.started(&name, process.pid);
    let shared = Arc::clone(shared);
    tokio::spawn(async move { supervise(shared, name, entry, process).await });
}

async fn supervise<P: GuestPlatform>(
    shared: Arc<Shared<P>>,
    name: String,
    entry: Arc<Entry>,
    mut process: Arc<Process>,
) {
    let supervisor = &shared.supervisor;
    let supervision = entry.request.supervision.clone().unwrap_or_default();
    let policy = supervision.restart.unwrap_or(RestartPolicy::Never);
    let mut pause = supervisor.timings.lock().restart_first;
    loop {
        let started = Instant::now();
        let ended_by_liveness =
            until_end(&shared, &entry, &process, supervision.liveness.as_ref()).await;
        shared.rest.ended(process.pid);
        let info = (process.finished())
            .unwrap_or_else(|| ExitInfo::unknown("the agent lost sight of the process"));
        let failed = ended_by_liveness || info.code != 0;
        {
            let mut state = entry.state.lock();
            state.running = false;
            state.ended = Some(Instant::now());
            state.last_end = Some(SupervisedEnd {
                exit_code: i32::try_from(info.code.clamp(i64::from(i32::MIN), i64::from(i32::MAX)))
                    .unwrap_or(-1),
                oom_killed: process.oom_killed(),
                liveness: ended_by_liveness,
                at_unix_ms: unix_ms(),
            });
        }
        let again = match policy {
            RestartPolicy::Never => false,
            RestartPolicy::OnFailure => failed,
            RestartPolicy::Always => true,
        };
        // A kill a client asked for ends the supervision for good.
        let client_kill = process.killed() && !ended_by_liveness;
        if !supervisor.current(&name, &entry) {
            return;
        }
        if client_kill || !again {
            entry.state.lock().over = true;
            return;
        }
        // What the run left running has the pause to go: the next one needs its ports.
        process.end_left();
        let timings = *supervisor.timings.lock();
        if started.elapsed() >= timings.restart_reset {
            pause = timings.restart_first;
        }
        loop {
            sleep(pause).await;
            pause = pause.saturating_mul(2).min(timings.restart_most);
            crate::unheld(|| check_holds(&shared)).await;
            if !supervisor.current(&name, &entry) {
                return;
            }
            match start(&shared, &name, &entry.request).await {
                Started::Process(next) => {
                    process = next;
                    shared.rest.started(&name, process.pid);
                    let mut state = entry.state.lock();
                    state.running = true;
                    state.execution_id = Some(process.reference.id);
                    state.restarts += 1;
                    break;
                }
                // Another execution took the name: the supervision ends.
                Started::Taken => {
                    entry.state.lock().over = true;
                    return;
                }
                // No room or no start: try again after the next pause.
                Started::Failed(error) => shared.platform.note(&format!(
                    "the supervised `{name}` did not start again: {}",
                    error.message
                )),
            }
        }
    }
}

enum Started {
    Process(Arc<Process>),
    Taken,
    Failed(AgentError),
}

async fn start<P: GuestPlatform>(
    shared: &Arc<Shared<P>>,
    name: &str,
    request: &ExecRequest,
) -> Started {
    let platform = shared.platform.as_ref();
    let env = match crate::connection::environment_of(platform, Some(name), &request.env) {
        Ok(env) => env,
        Err(error) => return Started::Failed(error),
    };
    let reserved = shared
        .processes
        .lock()
        .reserve(ProcessKind::Execution, Some(name));
    let reference = match reserved {
        Ok(reference) => reference,
        Err(Refusal::NameRunning(_)) => return Started::Taken,
        Err(Refusal::Exhausted) => return Started::Failed(exhausted("live processes are full")),
    };
    let spec = LaunchSpec {
        kind: LaunchKind::Pipes,
        argv: request.argv.clone(),
        env,
        cwd: request.cwd.clone(),
        run_as: request.run_as.clone(),
        confinement: request.confinement.clone(),
        oom_score_adj: request.oom_score_adj,
        whole_tree: crate::connection::tree_of(request),
    };
    shared.rest.starting(Some(name));
    let drain = crate::process::Drain::Bounded;
    let name = Some(name.to_string());
    match crate::connection::launch(shared, reference, name, spec, drain).await {
        Ok(process) => Started::Process(process),
        Err(failure) => Started::Failed(failure.error),
    }
}

/// What holds the liveness checks and the restarts now. A restore counts as one that is over: a check that it cut
/// through asked a guest of another time.
pub(crate) fn check_holds<P: GuestPlatform>(shared: &Shared<P>) -> crate::CheckHolds {
    let restores = crate::CheckHolds {
        held: false,
        begun: *shared.supervisor.restores.borrow(),
    };
    let own = shared.platform.check_holds();
    own.and(shared.hooks.check_holds()).and(restores)
}

/// Waits for the process's end, checking its liveness; answers whether a liveness end ended it.
async fn until_end<P: GuestPlatform>(
    shared: &Arc<Shared<P>>,
    entry: &Arc<Entry>,
    process: &Arc<Process>,
    liveness: Option<&Liveness>,
) -> bool {
    let mut changes = process.subscribe();
    let mut restores = shared.supervisor.restores.subscribe();
    let Some(liveness) = liveness else {
        while process.finished().is_none() {
            if changes.changed().await.is_err() {
                break;
            }
        }
        return false;
    };
    let initial = Duration::from_millis(u64::from(liveness.initial_delay_ms.unwrap_or(0)));
    let period = Duration::from_millis(u64::from(liveness.period_ms.max(1)));
    let timeout = Duration::from_millis(u64::from(liveness.timeout_ms.max(1))).min(period);
    let threshold = liveness.failure_threshold.max(1);
    let mut next = Instant::now() + initial;
    let mut failures = 0u32;
    let mut ended = false;
    loop {
        if process.finished().is_some() {
            return ended;
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { return ended },
            _ = restores.changed() => {
                failures = 0;
                next = Instant::now() + initial;
            }
            () = sleep_until(next), if !ended => {
                next = Instant::now() + period;
                let holds = check_holds(shared);
                if holds.held {
                    continue;
                }
                // A daemon that rests was healthy when it was stopped: nothing is asked of it.
                let Some(check) = shared.rest.check(process.pid) else {
                    failures = 0;
                    continue;
                };
                let healthy = probe(&liveness.probe, timeout).await;
                drop(check);
                if healthy {
                    failures = 0;
                    continue;
                }
                // A hold that cut through the check says nothing of the process.
                if !holds.tells(check_holds(shared)) {
                    continue;
                }
                failures += 1;
                if failures >= threshold && process.finished().is_none() {
                    ended = true;
                    entry.state.lock().liveness_kills += 1;
                    let grace = shared.supervisor.timings.lock().kill_grace;
                    process.kill(Some(grace));
                }
            }
        }
    }
}

/// One liveness check within `timeout`.
async fn probe(probe: &LivenessProbe, timeout: Duration) -> bool {
    let check = async {
        match probe {
            LivenessProbe::Tcp(tcp) => {
                let Ok(port) = u16::try_from(tcp.port) else {
                    return false;
                };
                crate::connect_loopback(port).await.is_ok()
            }
            LivenessProbe::Http(http) => {
                use tokio::io::AsyncWriteExt as _;
                let Ok(port) = u16::try_from(http.port) else {
                    return false;
                };
                let Ok(mut stream) = crate::connect_loopback(port).await else {
                    return false;
                };
                let request = format!(
                    "GET {} HTTP/1.0\r\nHost: {}\r\nConnection: close\r\n\r\n",
                    http.path,
                    crate::loopback_host(&stream, port)
                );
                if stream.write_all(request.as_bytes()).await.is_err() {
                    return false;
                }
                crate::hooks::status_of(&mut stream)
                    .await
                    .is_ok_and(|status| (200..300).contains(&status))
            }
        }
    };
    tokio::time::timeout(timeout, check).await.unwrap_or(false)
}

#[cfg(test)]
#[path = "supervise.test.rs"]
mod tests;
