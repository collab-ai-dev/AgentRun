//! Hooks: the code of the template's start that the agent holds and runs at one point of the
//! guest's life, `before_checkpoint` and `after_restore`; the node decides when.
//!
//! - **Hand-over.** `SetHooks` replaces the hooks, with the start's user, directory and
//!   environment. The agent holds them in memory, so a snapshot carries them. A set that breaks
//!   the points' rules is refused: an async hook that aborts, an async `before_checkpoint`, an
//!   `after_restore` over 60 s, `on_expiry_abort` on anything but an aborting
//!   `before_checkpoint`.
//! - **Run.** `RunHook` names the point, the reason and the caller's wait. One hook of the guest
//!   runs at a time, the first asked for first; one whose turn does not come within the wait
//!   answers `timed_out`. The hook runs for the smaller of what is left of the wait and its own
//!   timeout, its start included, as the start's user, in its directory, with its environment over
//!   the sandbox's and `AGENTRUN_HOOK` and `AGENTRUN_HOOK_REASON`. An exec hook passes on exit 0;
//!   past its time its group gets SIGTERM, and SIGKILL once its leader ended or after 2 s. An HTTP
//!   hook is a `POST` with no body on the loopback, with the point and reason in headers, and
//!   passes on a 2xx status. A run that did not pass says why: the end of its standard error, or
//!   what became of the request. A sync run answers its outcome; an async run answers `started`,
//!   and its outcome goes to the record. The last 8 runs of each point are kept.
//! - **Hold.** From the start of `before_checkpoint` until the end of the `after_restore` that
//!   follows, no supervised liveness is checked and nothing supervised is started again: the
//!   application is closed on purpose. A restore keeps the hold until its `after_restore` ended;
//!   without such a hook the hold ends with the request, or with the restore. Where neither comes,
//!   it ends 600 s after the hook's time. The hook that runs last decides: an older `after_restore`
//!   that ends does not end the hold of a newer capture. When the hold ends, each check waits out
//!   its initial delay again.
//! - **Keys.** A run is remembered under its key within the restore it was asked in: after a new
//!   one the same key runs the hook again.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_guest_wire::operations::{
    Hook, HookAction, HookFailure, HookMode, HookOutcome, HookPoint, HookPoints, HookReason,
    HookRun, OutputStream, RunHookRequest, RunHookResponse, SetHooksRequest,
};
use agentrun_guest_wire::{AgentError, IdempotencyKey};
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncReadExt;
use tokio::time::Instant;

use crate::agent::Shared;
use crate::error::{internal, invalid};
use crate::platform::{GuestPlatform, LaunchKind, LaunchSpec, Signal, SpawnedProcess, WholeTree};

/// The runs kept of each point.
pub const KEPT_RUNS: usize = 8;
/// The longest an `after_restore` hook runs.
pub const AFTER_RESTORE_MOST: Duration = Duration::from_secs(60);
/// The grace between SIGTERM and SIGKILL of an exec hook past its time.
pub const EXEC_GRACE: Duration = Duration::from_secs(2);
/// The bytes of an exec hook's standard error an answer carries.
pub const STDERR_TAIL: usize = 2048;
/// How long the checks stay held past a `before_checkpoint` hook that no `after_restore` follows:
/// longer than any capture takes.
pub const HOLD_PAST_RUN: Duration = Duration::from_secs(600);
/// The time a hook's streams get to end after it.
const STREAM_GRACE: Duration = Duration::from_secs(2);

/// One kept run, by its sequence.
#[derive(Clone, Copy, Debug)]
struct Kept {
    seq: u64,
    run: HookRun,
}

/// The hooks the agent holds, their runs and what they hold.
#[derive(Debug, Default)]
pub(crate) struct Hooks {
    held: Mutex<Option<Arc<SetHooksRequest>>>,
    runs: Mutex<(u64, [VecDeque<Kept>; 2])>,
    hold: Mutex<Option<Hold>>,
    /// The runs that held the checks so far.
    holds_begun: AtomicU64,
    /// The runs asked for so far.
    asked: AtomicU64,
    /// Held by the hook that runs: there is one at most.
    turn: Arc<tokio::sync::Mutex<()>>,
    /// The restores of this guest.
    restores: AtomicU64,
}

/// What holds the checks and the restarts.
#[derive(Clone, Copy, Debug)]
struct Hold {
    /// Its end, where no counterpart ends it before; none after a restore, whose node asks for
    /// the counterpart however long the guest waited in stock.
    until: Option<Instant>,
    /// The run that took it.
    by: u64,
}

impl Hold {
    fn stands(self) -> bool {
        self.until.is_none_or(|until| Instant::now() < until)
    }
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
    /// The end of its standard error, or why it did not run or had no answer.
    pub(crate) said: Option<String>,
}

impl Ran {
    fn outcome(outcome: HookOutcome) -> Ran {
        Ran {
            outcome: Some(outcome),
            ..Ran::default()
        }
    }

    fn said(outcome: HookOutcome, why: &str) -> Ran {
        Ran {
            said: tail_text(why.as_bytes()),
            ..Ran::outcome(outcome)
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

    /// What the hooks' runs hold of the supervised checks and restarts.
    pub(crate) fn check_holds(&self) -> crate::CheckHolds {
        let hold = *self.hold.lock();
        crate::CheckHolds {
            held: hold.is_some_and(Hold::stands),
            begun: self.holds_begun.load(Ordering::SeqCst),
        }
    }

    /// The guest took a new restore's seed. What held the checks over the capture holds them until
    /// the run of the counterpart is over, where the agent has one: until then the application is
    /// closed, and its mounts and its environment may not be there yet.
    pub(crate) fn restored(&self) {
        self.restores.fetch_add(1, Ordering::SeqCst);
        let is_reopened = self.points().after_restore == Some(true);
        let mut hold = self.hold.lock();
        *hold = hold
            .filter(|held| is_reopened && held.stands())
            .map(|held| Hold {
                until: None,
                ..held
            });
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

    /// What the key of a run stands for: a run of the restore the guest is in now. The same key
    /// runs the hook again after the next one, whatever became of the run before it, one that the
    /// capture cut through included.
    pub(crate) fn key_of(&self, key: &IdempotencyKey) -> Result<IdempotencyKey, AgentError> {
        let restore = self.restores.load(Ordering::SeqCst);
        let named = Sha256::new()
            .chain_update(restore.to_le_bytes())
            .chain_update(key.as_str())
            .finalize();
        let named: String = named.iter().map(|byte| format!("{byte:02x}")).collect();
        IdempotencyKey::try_from(named)
            .map_err(|error| internal(format!("a hook's run has no key: {error}")))
    }

    /// The run `by` holds the checks and the restarts until `until`; a later run's hold stays.
    fn hold(&self, by: u64, until: Instant) {
        let mut hold = self.hold.lock();
        if hold.is_none_or(|held| held.by <= by) {
            let until = Some(until);
            *hold = Some(Hold { until, by });
        }
    }

    /// The run `by` keeps what holds already, and holds until `until` at least.
    fn hold_on(&self, by: u64, until: Instant) {
        let mut hold = self.hold.lock();
        let until = match *hold {
            Some(held) if held.by > by => return,
            Some(Hold { until: None, .. }) => None,
            Some(Hold {
                until: Some(held), ..
            }) => Some(held.max(until)),
            None => Some(until),
        };
        *hold = Some(Hold { until, by });
    }

    /// The run `by` is over: what it held, and what every run before it held, is let go. Answers
    /// whether something was.
    fn release(&self, by: u64) -> bool {
        let mut hold = self.hold.lock();
        if hold.is_none_or(|held| held.by > by) {
            return false;
        }
        *hold = None;
        true
    }
}

/// Lets the checks and the restarts go on with the end of the run `by`, whatever becomes of it.
struct EndsHold<P> {
    shared: Arc<Shared<P>>,
    by: u64,
}

impl<P> Drop for EndsHold<P> {
    fn drop(&mut self) {
        if self.shared.hooks.release(self.by) {
            self.shared.supervisor.restored();
        }
    }
}

/// Runs the hook of the request's point, if the agent holds one.
pub(crate) async fn run<P: GuestPlatform>(
    shared: &Arc<Shared<P>>,
    request: RunHookRequest,
) -> RunHookResponse {
    let arrived = Instant::now();
    let (hooks, point) = (&shared.hooks, request.point);
    let by = hooks.asked.fetch_add(1, Ordering::SeqCst) + 1;
    let ends_hold = (point == HookPoint::AfterRestore).then(|| EndsHold {
        shared: Arc::clone(shared),
        by,
    });
    let set = hooks.held.lock().clone();
    let hook = set.as_ref().and_then(|set| match point {
        HookPoint::BeforeCheckpoint => set.before_checkpoint.clone(),
        HookPoint::AfterRestore => set.after_restore.clone(),
    });
    let (Some(set), Some(hook)) = (set, hook) else {
        return RunHookResponse {
            point,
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
    let deadline = arrived + Duration::from_millis(u64::from(request.wait_ms));
    match point {
        HookPoint::BeforeCheckpoint => {
            hooks.hold(by, deadline + EXEC_GRACE + HOLD_PAST_RUN);
            hooks.holds_begun.fetch_add(1, Ordering::SeqCst);
        }
        HookPoint::AfterRestore => hooks.hold_on(by, deadline + EXEC_GRACE + STREAM_GRACE),
    }
    let answer = {
        let hook = hook.clone();
        move |ran: Ran, duration_ms: u64| RunHookResponse {
            point,
            outcome: ran.outcome.unwrap_or(HookOutcome::Failed),
            mode: Some(hook.mode),
            on_failure: Some(hook.on_failure),
            on_expiry_abort: hook.on_expiry_abort,
            exit_code: ran.exit_code,
            http_status: ran.http_status,
            stderr_tail: ran.said,
            duration_ms,
        }
    };
    let at_unix_ms = unix_ms();
    let record = |outcome, duration_ms| {
        hooks.record(HookRun {
            point,
            reason: request.reason,
            outcome,
            at_unix_ms,
            duration_ms,
        })
    };
    // One hook at a time, the first to come first: one that closes the application and one that
    // opens it leave nobody knows what where they run beside each other.
    let turn = Arc::clone(&hooks.turn).lock_owned();
    let Ok(turn) = tokio::time::timeout_at(deadline, turn).await else {
        let ran = Ran::said(HookOutcome::TimedOut, "another hook still runs");
        let duration_ms = millis(arrived.elapsed());
        record(HookOutcome::TimedOut, duration_ms);
        return answer(ran, duration_ms);
    };
    let mut time = deadline
        .saturating_duration_since(Instant::now())
        .min(Duration::from_millis(u64::from(hook.timeout_ms)));
    match point {
        HookPoint::BeforeCheckpoint => {
            hooks.hold(by, Instant::now() + time + EXEC_GRACE + HOLD_PAST_RUN);
        }
        HookPoint::AfterRestore => time = time.min(AFTER_RESTORE_MOST),
    }
    match hook.mode {
        HookMode::Sync => {
            let ran = run_action(&shared.platform, &set, &hook.action, &request, time).await;
            let duration_ms = millis(arrived.elapsed());
            record(ran.outcome.unwrap_or(HookOutcome::Failed), duration_ms);
            answer(ran, duration_ms)
        }
        HookMode::Async => {
            let seq = record(HookOutcome::Started, 0);
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let ran = run_action(&shared.platform, &set, &hook.action, &request, time).await;
                shared.hooks.update(
                    point,
                    seq,
                    ran.outcome.unwrap_or(HookOutcome::Failed),
                    millis(arrived.elapsed()),
                );
                drop((ends_hold, turn));
            });
            answer(Ran::outcome(HookOutcome::Started), 0)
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
                whole_tree: WholeTree::Unasked,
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
                Err(_) => Ran::said(
                    HookOutcome::TimedOut,
                    &format!("no answer within {} ms", millis(time)),
                ),
                Ok(Err(why)) => Ran::said(HookOutcome::Failed, &why),
                Ok(Ok(status)) => Ran {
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

/// The last [`STDERR_TAIL`] bytes of a stream, as its reader and the hook's runner share them.
type Tail = Arc<Mutex<VecDeque<u8>>>;

/// Reads a stream to its end, and keeps the last of it in `tail`, where there is one.
async fn read_out(mut output: crate::platform::ProcessOutput, tail: Option<Tail>) {
    let mut buffer = vec![0u8; 8 << 10];
    while let Ok(read) = output.read(&mut buffer).await
        && read > 0
    {
        if let Some(tail) = &tail {
            let mut kept = tail.lock();
            kept.extend(&buffer[..read]);
            let past = kept.len().saturating_sub(STDERR_TAIL);
            kept.drain(..past);
        }
    }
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

/// Ends a process that nobody waits for any more, and all of its group.
async fn end_unwanted(process: SpawnedProcess) {
    let exited = process.control.exited();
    let _ = process.control.signal(Signal::Kill);
    exited.await;
    process.control.reap();
}

/// Starts `spec` until `deadline`. One that is born later is ended.
async fn born_by<P: GuestPlatform + ?Sized>(
    platform: &P,
    spec: LaunchSpec,
    deadline: Instant,
) -> Result<SpawnedProcess, Ran> {
    let mut birth = tokio::spawn(platform.spawn(spec));
    match tokio::time::timeout_at(deadline, &mut birth).await {
        Ok(Ok(Ok(process))) => Ok(process),
        Ok(Ok(Err(refused))) => Err(Ran {
            exit_code: Some(-1),
            ..Ran::said(HookOutcome::Failed, &refused.error.message)
        }),
        Ok(Err(_)) => Err(Ran::said(HookOutcome::Failed, "the hook's start broke off")),
        Err(_) => {
            tokio::spawn(async move {
                if let Ok(Ok(process)) = birth.await {
                    end_unwanted(process).await;
                }
            });
            let why = "the hook's process did not start in its time";
            Err(Ran::said(HookOutcome::TimedOut, why))
        }
    }
}

/// Runs an exec hook for at most `time`, its start included. Past it nothing of its group is left;
/// what a hook that ended in time started stays, as a service it started on purpose does.
pub(crate) async fn run_exec<P: GuestPlatform + ?Sized>(
    platform: &P,
    spec: LaunchSpec,
    time: Duration,
) -> Ran {
    let deadline = Instant::now() + time;
    let spawned = match born_by(platform, spec, deadline).await {
        Ok(spawned) => spawned,
        Err(ran) => return ran,
    };
    drop(spawned.input);
    let stderr = Tail::default();
    let mut readers = Vec::new();
    for (stream, output) in spawned.outputs {
        let tail = (stream == OutputStream::Stderr).then(|| Arc::clone(&stderr));
        readers.push(tokio::spawn(read_out(output, tail)));
    }
    let control = spawned.control;
    let mut exited = control.exited();
    let (info, timed_out) = match tokio::time::timeout_at(deadline, &mut exited).await {
        Ok(info) => (info, false),
        Err(_) => {
            let _ = control.signal(Signal::Terminate);
            let ended = tokio::time::timeout(EXEC_GRACE, &mut exited).await;
            // Also where the leader ended: what it started may take no notice of the first one,
            // and the group is the leader's own only until it is reaped.
            let _ = control.signal(Signal::Kill);
            let info = match ended {
                Ok(info) => info,
                Err(_) => exited.await,
            };
            (info, true)
        }
    };
    let for_memory = !timed_out && control.oom_killed(&info);
    let read_by = Instant::now() + STREAM_GRACE;
    for mut reader in readers {
        // What the hook left running may hold its streams open for good.
        if tokio::time::timeout_at(read_by, &mut reader).await.is_err() {
            reader.abort();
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
    let said: Vec<u8> = stderr.lock().iter().copied().collect();
    let said = match outcome {
        HookOutcome::Passed => None,
        _ if for_memory => Some("the guest ran out of memory and ended the hook".to_owned()),
        _ => tail_text(&said).or_else(|| tail_text(info.setup_error?.as_bytes())),
    };
    Ran {
        outcome: Some(outcome),
        exit_code: Some(i32::try_from(info.code.clamp(-1, 255)).unwrap_or(-1)),
        http_status: None,
        said,
    }
}

/// A `POST` of `path` with no body on the loopback's `port`: the status it answers, or why there
/// is none.
async fn post(port: u16, path: &str, point: HookPoint, reason: HookReason) -> Result<u32, String> {
    use tokio::io::AsyncWriteExt as _;
    let mut stream = crate::connect_loopback(port)
        .await
        .map_err(|error| format!("connect 127.0.0.1:{port}: {error}"))?;
    let host = crate::loopback_host(&stream, port);
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: agentrun-agent\r\n\
         AgentRun-Hook: {point}\r\nAgentRun-Hook-Reason: {reason}\r\nContent-Length: 0\r\n\
         Connection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("send to {host}: {error}"))?;
    status_of(&mut stream).await
}

/// Reads an HTTP status line's code, or says why there is none.
pub(crate) async fn status_of<R: tokio::io::AsyncRead + Unpin>(
    stream: &mut R,
) -> Result<u32, String> {
    let mut head = [0u8; 12];
    let mut read = 0;
    while read < head.len() {
        match stream.read(&mut head[read..]).await {
            Ok(0) if read == 0 => return Err("the connection closed before an answer".to_owned()),
            Ok(0) => break,
            Ok(n) => read += n,
            Err(error) => return Err(format!("read the answer: {error}")),
        }
    }
    code_of(&head[..read]).ok_or_else(|| "no HTTP status line in the answer".to_owned())
}

/// The code in the first bytes of an HTTP status line.
fn code_of(head: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(head).ok()?;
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
