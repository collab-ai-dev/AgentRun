//! Hooks: the code of the template's start that the agent holds and runs at one point of the
//! guest's life, `before_checkpoint` and `after_restore`; the node decides when.
//!
//! - **Hand-over.** `SetHooks` replaces the hooks, with the start's user, directory and
//!   environment. The agent holds them in memory, so a snapshot carries them. A set that breaks
//!   the points' rules is refused: an async hook that aborts, an async `before_checkpoint`, an
//!   `after_restore` over 60 s, `on_expiry_abort` on anything but an aborting
//!   `before_checkpoint`.
//! - **Run.** `RunHook` names the point, the reason and the caller's wait; the hook runs for the
//!   smaller of the wait and its own timeout, as the start's user, in its directory, with its
//!   environment over the sandbox's and `AGENTRUN_HOOK` and `AGENTRUN_HOOK_REASON`. An exec hook
//!   passes on exit 0; past its time its group gets SIGTERM, then SIGKILL after 2 s, and the run
//!   answers `timed_out` with the end of its standard error. An HTTP hook is a `POST` with no
//!   body on the loopback, with the point and reason in headers, and passes on a 2xx status. A
//!   sync run answers its outcome; an async run answers `started`, and its outcome goes to the
//!   record. The last 8 runs of each point are kept.
//! - **Hold.** A `before_checkpoint` run stops every supervised liveness check from its start
//!   until an `after_restore` request, a restore's seed, or the run's wait plus 600 s.
//! - **Keys.** A run is remembered under its key within the restore it ran in: a new restore
//!   forgets the keys of the runs before it, so the same key runs the hook again.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    Hook, HookAction, HookFailure, HookMode, HookOutcome, HookPoint, HookPoints, HookReason,
    HookRun, OutputStream, RunHookRequest, RunHookResponse, SetHooksRequest,
};
use parking_lot::Mutex;
use tokio::io::AsyncReadExt;
use tokio::time::Instant;

use crate::error::invalid;
use crate::platform::{GuestPlatform, LaunchKind, LaunchSpec, Signal};

/// The runs kept of each point.
pub const KEPT_RUNS: usize = 8;
/// The longest an `after_restore` hook runs.
pub const AFTER_RESTORE_MOST: Duration = Duration::from_secs(60);
/// The grace between SIGTERM and SIGKILL of an exec hook past its time.
pub const EXEC_GRACE: Duration = Duration::from_secs(2);
/// The bytes of an exec hook's standard error an answer carries.
pub const STDERR_TAIL: usize = 2048;
/// How long the checks stay held past a `before_checkpoint` run's wait.
pub const HOLD_PAST_WAIT: Duration = Duration::from_secs(600);
/// The time a hook's streams get to end after it.
const STREAM_GRACE: Duration = Duration::from_secs(2);
/// The keys of hook runs remembered for the restore, at most.
const KEYS_KEPT: usize = 64;

/// One kept run, by its sequence.
#[derive(Clone, Copy, Debug)]
struct Kept {
    seq: u64,
    run: HookRun,
}

/// The hooks the agent holds, their runs and the checks' hold.
#[derive(Debug, Default)]
pub(crate) struct Hooks {
    held: Mutex<Option<Arc<SetHooksRequest>>>,
    runs: Mutex<(u64, [VecDeque<Kept>; 2])>,
    hold_until: Mutex<Option<Instant>>,
    /// The runs that held the checks so far.
    holds_begun: std::sync::atomic::AtomicU64,
    keys: Mutex<VecDeque<String>>,
}

fn index(point: HookPoint) -> usize {
    match point {
        HookPoint::BeforeCheckpoint => 0,
        HookPoint::AfterRestore => 1,
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, millis)
}

/// Checks a set against the points' rules and the process rules of its user, directory and
/// environment.
pub(crate) fn check_set(request: &SetHooksRequest) -> Result<(), AgentError> {
    if request.cwd.as_deref().is_some_and(|cwd| cwd.contains('\0')) {
        return Err(invalid("a hook's directory holds a NUL"));
    }
    for (name, value) in &request.env {
        if name.is_empty() || name.contains('=') || name.contains('\0') || value.contains('\0') {
            return Err(invalid(format!(
                "the hooks' environment entry `{name}` is invalid"
            )));
        }
    }
    for (point, hook) in [
        (HookPoint::BeforeCheckpoint, &request.before_checkpoint),
        (HookPoint::AfterRestore, &request.after_restore),
    ] {
        if let Some(hook) = hook {
            check_hook(point, hook)?;
        }
    }
    Ok(())
}

fn check_hook(point: HookPoint, hook: &Hook) -> Result<(), AgentError> {
    if let HookAction::Exec(exec) = &hook.action
        && exec.argv.iter().any(|arg| arg.contains('\0'))
    {
        return Err(invalid(format!("the {point} hook's argv holds a NUL")));
    }
    if hook.mode == HookMode::Async && hook.on_failure == HookFailure::Abort {
        return Err(invalid(format!(
            "the {point} hook is async and aborts: an async hook only ignores a failure"
        )));
    }
    if hook.mode == HookMode::Async && point == HookPoint::BeforeCheckpoint {
        return Err(invalid("a before_checkpoint hook is sync"));
    }
    if point == HookPoint::AfterRestore && u64::from(hook.timeout_ms) > millis(AFTER_RESTORE_MOST) {
        return Err(invalid(format!(
            "an after_restore hook runs at most {} ms",
            millis(AFTER_RESTORE_MOST)
        )));
    }
    if hook.on_expiry_abort.is_some()
        && !(point == HookPoint::BeforeCheckpoint && hook.on_failure == HookFailure::Abort)
    {
        return Err(invalid(
            "on_expiry_abort applies only to a before_checkpoint hook that aborts",
        ));
    }
    Ok(())
}

/// What one run came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ran {
    pub(crate) outcome: Option<HookOutcome>,
    pub(crate) exit_code: Option<i32>,
    pub(crate) http_status: Option<u32>,
    pub(crate) stderr_tail: Option<String>,
}

impl Ran {
    fn outcome(outcome: HookOutcome) -> Ran {
        Ran {
            outcome: Some(outcome),
            ..Ran::default()
        }
    }
}

impl Hooks {
    /// Replaces the hooks.
    pub(crate) fn set(&self, request: SetHooksRequest) {
        *self.held.lock() = Some(Arc::new(request));
    }

    /// The points the agent holds a hook for.
    pub(crate) fn points(&self) -> HookPoints {
        let held = self.held.lock();
        let set = held.as_deref();
        HookPoints {
            before_checkpoint: Some(set.is_some_and(|set| set.before_checkpoint.is_some())),
            after_restore: Some(set.is_some_and(|set| set.after_restore.is_some())),
        }
    }

    /// The latest run of each point that ran, or none where no hook ran.
    pub(crate) fn latest(&self) -> Option<Vec<HookRun>> {
        let runs = self.runs.lock();
        let latest: Vec<HookRun> = runs
            .1
            .iter()
            .filter_map(|kept| kept.back().map(|kept| kept.run))
            .collect();
        (!latest.is_empty()).then_some(latest)
    }

    /// The runs kept of `point`, oldest first.
    #[cfg(test)]
    pub(crate) fn runs(&self, point: HookPoint) -> Vec<HookRun> {
        self.runs.lock().1[index(point)]
            .iter()
            .map(|kept| kept.run)
            .collect()
    }

    /// What `before_checkpoint` runs hold of the supervised checks.
    pub(crate) fn check_holds(&self) -> crate::CheckHolds {
        let until = *self.hold_until.lock();
        crate::CheckHolds {
            held: until.is_some_and(|until| Instant::now() < until),
            begun: self.holds_begun.load(std::sync::atomic::Ordering::SeqCst),
        }
    }

    /// A run answered under `key`: the key is forgotten at the next restore.
    pub(crate) fn answered(&self, key: &str) {
        let mut keys = self.keys.lock();
        if keys.iter().any(|held| held == key) {
            return;
        }
        if keys.len() >= KEYS_KEPT {
            keys.pop_front();
        }
        keys.push_back(key.to_string());
    }

    /// The guest took a new restore's seed: the hold ends, and the keys of the runs before it
    /// are given back to be forgotten.
    pub(crate) fn restored(&self) -> Vec<String> {
        *self.hold_until.lock() = None;
        self.keys.lock().drain(..).collect()
    }

    fn record(&self, run: HookRun) -> u64 {
        let mut runs = self.runs.lock();
        runs.0 += 1;
        let seq = runs.0;
        let kept = &mut runs.1[index(run.point)];
        if kept.len() >= KEPT_RUNS {
            kept.pop_front();
        }
        kept.push_back(Kept { seq, run });
        seq
    }

    fn update(&self, point: HookPoint, seq: u64, outcome: HookOutcome, duration_ms: u64) {
        let mut runs = self.runs.lock();
        if let Some(kept) = runs.1[index(point)].iter_mut().find(|kept| kept.seq == seq) {
            kept.run.outcome = outcome;
            kept.run.duration_ms = duration_ms;
        }
    }

    /// Runs the hook of the request's point, if the agent holds one.
    pub(crate) async fn run<P: GuestPlatform>(
        self: &Arc<Self>,
        platform: &Arc<P>,
        request: RunHookRequest,
    ) -> RunHookResponse {
        if request.point == HookPoint::AfterRestore {
            *self.hold_until.lock() = None;
        }
        let set = self.held.lock().clone();
        let hook = set.as_ref().and_then(|set| match request.point {
            HookPoint::BeforeCheckpoint => set.before_checkpoint.clone(),
            HookPoint::AfterRestore => set.after_restore.clone(),
        });
        let (Some(set), Some(hook)) = (set, hook) else {
            return RunHookResponse {
                point: request.point,
                outcome: HookOutcome::None,
                mode: None,
                on_failure: None,
                on_expiry_abort: None,
                exit_code: None,
                http_status: None,
                stderr_tail: None,
                duration_ms: 0,
            };
        };
        let wait = Duration::from_millis(u64::from(request.wait_ms));
        if request.point == HookPoint::BeforeCheckpoint {
            *self.hold_until.lock() = Some(Instant::now() + wait + HOLD_PAST_WAIT);
            self.holds_begun
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let mut time = wait.min(Duration::from_millis(u64::from(hook.timeout_ms)));
        if request.point == HookPoint::AfterRestore {
            time = time.min(AFTER_RESTORE_MOST);
        }
        let started = Instant::now();
        let answer = |ran: Ran, duration_ms: u64| RunHookResponse {
            point: request.point,
            outcome: ran.outcome.unwrap_or(HookOutcome::Failed),
            mode: Some(hook.mode),
            on_failure: Some(hook.on_failure),
            on_expiry_abort: hook.on_expiry_abort,
            exit_code: ran.exit_code,
            http_status: ran.http_status,
            stderr_tail: ran.stderr_tail,
            duration_ms,
        };
        let at_unix_ms = unix_ms();
        match hook.mode {
            HookMode::Sync => {
                let ran = run_action(platform, &set, &hook.action, &request, time).await;
                let duration_ms = millis(started.elapsed());
                self.record(HookRun {
                    point: request.point,
                    reason: request.reason,
                    outcome: ran.outcome.unwrap_or(HookOutcome::Failed),
                    at_unix_ms,
                    duration_ms,
                });
                answer(ran, duration_ms)
            }
            HookMode::Async => {
                let seq = self.record(HookRun {
                    point: request.point,
                    reason: request.reason,
                    outcome: HookOutcome::Started,
                    at_unix_ms,
                    duration_ms: 0,
                });
                let hooks = Arc::clone(self);
                let platform = Arc::clone(platform);
                let action = hook.action.clone();
                tokio::spawn(async move {
                    let ran = run_action(&platform, &set, &action, &request, time).await;
                    hooks.update(
                        request.point,
                        seq,
                        ran.outcome.unwrap_or(HookOutcome::Failed),
                        millis(started.elapsed()),
                    );
                });
                answer(Ran::outcome(HookOutcome::Started), 0)
            }
        }
    }
}

async fn run_action<P: GuestPlatform>(
    platform: &Arc<P>,
    set: &SetHooksRequest,
    action: &HookAction,
    request: &RunHookRequest,
    time: Duration,
) -> Ran {
    match action {
        HookAction::Exec(exec) => {
            let mut env: Vec<(String, String)> = platform.sandbox_environment();
            let mut over = |name: &str, value: &str| {
                env.retain(|(held, _)| held != name);
                env.push((name.to_string(), value.to_string()));
            };
            for (name, value) in &set.env {
                over(name, value);
            }
            over("AGENTRUN_HOOK", request.point.as_str());
            over("AGENTRUN_HOOK_REASON", request.reason.as_str());
            let spec = LaunchSpec {
                kind: LaunchKind::Pipes,
                argv: exec.argv.clone(),
                env,
                cwd: set.cwd.clone(),
                run_as: set.run_as.clone(),
                confinement: None,
                oom_score_adj: None,
            };
            run_exec(platform.as_ref(), spec, time).await
        }
        HookAction::Http(http) => {
            let Ok(port) = u16::try_from(http.port) else {
                return Ran::outcome(HookOutcome::Failed);
            };
            match tokio::time::timeout(time, post(port, &http.path, request.point, request.reason))
                .await
            {
                Err(_) => Ran::outcome(HookOutcome::TimedOut),
                Ok(None) => Ran::outcome(HookOutcome::Failed),
                Ok(Some(status)) => Ran {
                    outcome: Some(if (200..300).contains(&status) {
                        HookOutcome::Passed
                    } else {
                        HookOutcome::Failed
                    }),
                    http_status: (100..=599).contains(&status).then_some(status),
                    ..Ran::default()
                },
            }
        }
    }
}

/// Keeps the last [`STDERR_TAIL`] bytes of a stream.
async fn tail(mut output: crate::platform::ProcessOutput, keep: bool) -> Vec<u8> {
    let mut kept: VecDeque<u8> = VecDeque::new();
    let mut buffer = vec![0u8; 8 << 10];
    loop {
        match output.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) if keep => {
                kept.extend(&buffer[..read]);
                let past = kept.len().saturating_sub(STDERR_TAIL);
                kept.drain(..past);
            }
            Ok(_) => {}
        }
    }
    kept.into_iter().collect()
}

/// The end of a hook's standard error as text: whole characters only.
fn tail_text(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    let mut start = text.len().saturating_sub(STDERR_TAIL);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    Some(text[start..].to_string())
}

/// Runs an exec hook for at most `time`, then ends its group.
pub(crate) async fn run_exec<P: GuestPlatform + ?Sized>(
    platform: &P,
    spec: LaunchSpec,
    time: Duration,
) -> Ran {
    let spawned = match platform.spawn(spec).await {
        Ok(spawned) => spawned,
        Err(error) => {
            return Ran {
                outcome: Some(HookOutcome::Failed),
                exit_code: Some(-1),
                stderr_tail: tail_text(error.error.message.as_bytes()),
                ..Ran::default()
            };
        }
    };
    drop(spawned.input);
    let mut readers = Vec::new();
    for (stream, output) in spawned.outputs {
        readers.push(tokio::spawn(tail(output, stream == OutputStream::Stderr)));
    }
    let control = spawned.control;
    let mut exited = control.exited();
    let (info, timed_out) = match tokio::time::timeout(time, &mut exited).await {
        Ok(info) => (info, false),
        Err(_) => {
            let _ = control.signal(Signal::Terminate);
            match tokio::time::timeout(EXEC_GRACE, &mut exited).await {
                Ok(info) => (info, true),
                Err(_) => {
                    let _ = control.signal(Signal::Kill);
                    (exited.await, true)
                }
            }
        }
    };
    let deadline = Instant::now() + STREAM_GRACE;
    let mut stderr = Vec::new();
    for reader in readers {
        let abort = reader.abort_handle();
        match tokio::time::timeout_at(deadline, reader).await {
            Ok(Ok(bytes)) => {
                if !bytes.is_empty() {
                    stderr = bytes;
                }
            }
            Ok(Err(_)) => {}
            Err(_) => abort.abort(),
        }
    }
    control.reap();
    let outcome = if timed_out {
        HookOutcome::TimedOut
    } else if info.code == 0 {
        HookOutcome::Passed
    } else {
        HookOutcome::Failed
    };
    Ran {
        outcome: Some(outcome),
        exit_code: Some(i32::try_from(info.code.clamp(-1, 255)).unwrap_or(-1)),
        http_status: None,
        stderr_tail: if outcome == HookOutcome::Passed {
            None
        } else {
            tail_text(&stderr).or_else(|| {
                info.setup_error
                    .as_deref()
                    .and_then(|e| tail_text(e.as_bytes()))
            })
        },
    }
}

/// A `POST` of `path` with no body on the loopback's `port`: the status it answers.
async fn post(port: u16, path: &str, point: HookPoint, reason: HookReason) -> Option<u32> {
    use tokio::io::AsyncWriteExt as _;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .ok()?;
    let request = format!(
        "POST {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAgentRun-Hook: {point}\r\n\
         AgentRun-Hook-Reason: {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.ok()?;
    status_of(&mut stream).await
}

/// Reads an HTTP status line's code.
pub(crate) async fn status_of<R: tokio::io::AsyncRead + Unpin>(stream: &mut R) -> Option<u32> {
    let mut head = [0u8; 12];
    let mut read = 0;
    while read < head.len() {
        match stream.read(&mut head[read..]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => read += n,
        }
    }
    let text = std::str::from_utf8(&head[..read]).ok()?;
    let mut words = text.split(' ');
    if !words.next()?.starts_with("HTTP/") {
        return None;
    }
    let code = words.next()?;
    (code.len() == 3).then_some(())?;
    code.parse().ok()
}

#[cfg(test)]
#[path = "hooks.test.rs"]
mod tests;
