//! The SDK route: a sandbox whose template runs the E2B SDK daemon admits on the daemon's port
//! only the SDK's process, filesystem and `/files` calls, as exact paths. The owner adds the
//! daemon's credential as `X-Access-Token` and strips it from the response. While the daemon
//! starts or restarts the route is closed: requests in flight are cut, the drained close is
//! acknowledged by epoch, and a new request waits for the next daemon, then is answered
//! `503 route_closed`.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::DataPlaneCode;
use agentrun_identity::{Run, SandboxId};
use agentrun_node_channel::net::v1 as wire;
use http::header::AUTHORIZATION;
use http::{HeaderMap, HeaderValue, Method};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::sync::futures::Notified;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::control::ControlLink;
use crate::metrics::METRICS;
use crate::refusal::{Refusal, RefusalReason};
use crate::route::{Meets, Route, SdkCredential};

/// How long a request waits for the next daemon: one that ended is usually back within tens of
/// milliseconds.
pub(crate) const REOPEN_WAIT: Duration = Duration::from_secs(2);

/// A route closed for this long has a daemon that does not come up: a request is answered at once.
pub(crate) const HOPELESS_AFTER: Duration = Duration::from_secs(5);

/// The most requests that wait for one sandbox's daemon.
pub(crate) const MAX_WAITING: usize = 32;

/// The `process.Process` methods the route admits.
const PROCESS: [&str; 8] = [
    "List",
    "Connect",
    "Start",
    "Update",
    "StreamInput",
    "SendInput",
    "SendSignal",
    "CloseStdin",
];

/// The `filesystem.Filesystem` methods the route admits.
const FILESYSTEM: [&str; 9] = [
    "Stat",
    "MakeDir",
    "Move",
    "ListDir",
    "Remove",
    "WatchDir",
    "CreateWatcher",
    "GetWatcherEvents",
    "RemoveWatcher",
];

/// Whether the SDK route admits `method` on `path` (without its query).
pub fn admits(method: &Method, path: &str) -> bool {
    if path.contains('%') {
        return false;
    }
    if let Some(call) = path.strip_prefix("/process.Process/") {
        return method == Method::POST && PROCESS.contains(&call);
    }
    if let Some(call) = path.strip_prefix("/filesystem.Filesystem/") {
        return method == Method::POST && FILESYSTEM.contains(&call);
    }
    match path {
        "/files" => method == Method::GET || method == Method::POST,
        "/health" => method == Method::GET,
        _ => false,
    }
}

/// Checks a request on the SDK route: no upgrade, at most one `Authorization` and that one
/// `Basic`, an admitted call.
pub fn check(
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    upgrade: bool,
) -> Result<(), Refusal> {
    if upgrade {
        return Err(Refusal::invalid("the SDK route takes no upgrade"));
    }
    let mut authorizations = headers.get_all(AUTHORIZATION).iter();
    if let Some(authorization) = authorizations.next() {
        let basic = authorization
            .as_bytes()
            .get(..6)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"basic "));
        if !basic || authorizations.next().is_some() {
            return Err(Refusal::invalid(
                "the SDK route takes at most one Basic authorization",
            ));
        }
    }
    if !admits(method, path) {
        return Err(Refusal::code(
            DataPlaneCode::CapabilityScopeDenied,
            RefusalReason::Request,
            "the SDK route does not admit this call",
        ));
    }
    Ok(())
}

/// The way to a sandbox's SDK daemon: open for the daemon of one run and epoch, or closed. One
/// lock holds whether it is open and how many requests are on it, so that a close which finds
/// none can be acknowledged: nothing of that epoch reaches the guest any more.
#[derive(Debug, Default)]
pub(crate) struct SdkGate {
    state: Mutex<GateState>,
    /// Wakes the requests that wait at a closed gate, at each statement that changed it.
    changed: Notify,
}

#[derive(Debug, Default)]
struct GateState {
    open: Option<Open>,
    /// The run the gate was last stated for.
    run: Option<Run>,
    /// Since when the route of a sandbox that takes sessions is closed.
    closed_since: Option<Instant>,
    in_flight: usize,
    waiting: usize,
    /// The epoch of a close whose drain is not yet acknowledged.
    owed: Option<u64>,
}

#[derive(Debug)]
struct Open {
    epoch: u64,
    credential: SdkCredential,
    closed: CancellationToken,
}

impl SdkGate {
    /// Follows the sandbox's route, `None` once it went. The same daemon stated again changes
    /// nothing; any other statement cuts the requests of the one before.
    pub(crate) fn state(&self, route: Option<&Route>) {
        let mut state = self.state.lock();
        let run = route.and_then(|route| route.run);
        let sdk = route.and_then(|route| route.sdk.as_ref());
        let credential = sdk.and_then(|sdk| sdk.credential.as_ref());
        if let (Some(open), Some(sdk), Some(credential)) = (&state.open, sdk, credential)
            && state.run == run
            && open.epoch == sdk.epoch
            && open.credential == *credential
        {
            return;
        }
        if let Some(open) = state.open.take() {
            open.closed.cancel();
        }
        let reached = route.is_some_and(|route| route.meets() == Meets::Reach);
        let closed_since = state.closed_since.filter(|_| state.run == run);
        (state.open, state.owed, state.closed_since) = match (sdk, credential) {
            (Some(sdk), Some(credential)) => (
                Some(Open {
                    epoch: sdk.epoch,
                    credential: credential.clone(),
                    closed: CancellationToken::new(),
                }),
                None,
                None,
            ),
            (Some(sdk), None) => (
                None,
                Some(sdk.epoch),
                reached.then(|| closed_since.unwrap_or_else(Instant::now)),
            ),
            (None, _) => (None, None, None),
        };
        state.run = run;
        drop(state);
        self.changed.notify_waiters();
    }

    /// The next statement that changes the gate. Enabled before the route is looked at, it
    /// misses none.
    pub(crate) fn changed(&self) -> Notified<'_> {
        self.changed.notified()
    }

    /// Admits a request to the daemon of `route`'s run, counted from here on; none where the
    /// gate is closed.
    pub(crate) fn enter(
        self: &Arc<Self>,
        route: &Route,
        link: &Arc<ControlLink>,
    ) -> Option<SdkPass> {
        let mut state = self.state.lock();
        if state.run != route.run {
            return None;
        }
        let open = state.open.as_ref()?;
        let pass = SdkPass {
            credential: open.credential.clone(),
            closed: open.closed.clone(),
            sandbox: route.sandbox_id,
            gate: Arc::clone(self),
            link: Arc::clone(link),
        };
        state.in_flight += 1;
        METRICS.sdk_calls_open.inc();
        Some(pass)
    }

    /// A place to wait at the closed gate: none once it has been closed for longer than a daemon
    /// takes to come back, or while many others wait.
    pub(crate) fn wait(self: &Arc<Self>) -> Option<Waiting> {
        let mut state = self.state.lock();
        if state.waiting == MAX_WAITING
            || state
                .closed_since
                .is_some_and(|since| since.elapsed() >= HOPELESS_AFTER)
        {
            return None;
        }
        state.waiting += 1;
        Some(Waiting {
            until: Instant::now() + REOPEN_WAIT,
            gate: Arc::clone(self),
        })
    }

    /// Tells the control process of `sandbox` that the closed route is drained, where it is and
    /// was not yet told. What could not be sent stays owed.
    pub(crate) fn acknowledge(&self, sandbox: SandboxId, link: &ControlLink) {
        let mut state = self.state.lock();
        let Some(epoch) = state.owed.filter(|_| state.in_flight == 0) else {
            return;
        };
        let sent = !link.withholds_drains()
            && link.send(wire::from_net::Message::SdkClosed(wire::SdkClosed {
                sandbox_id: sandbox.to_string(),
                epoch,
            }));
        if sent {
            state.owed = None;
            METRICS.sdk_closes_total.inc();
        }
    }
}

/// A request's pass through an open gate: the credential of the daemon it goes to, and the token
/// that ends it when the gate closes. Whoever drives the connection to the guest holds it, and
/// drops it after the connection: the last one of a closed route acknowledges the drain.
pub(crate) struct SdkPass {
    credential: SdkCredential,
    closed: CancellationToken,
    sandbox: SandboxId,
    gate: Arc<SdkGate>,
    link: Arc<ControlLink>,
}

impl SdkPass {
    pub(crate) fn credential(&self) -> &HeaderValue {
        self.credential.header()
    }

    pub(crate) fn closed(&self) -> CancellationToken {
        self.closed.clone()
    }
}

impl std::fmt::Debug for SdkPass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The credential never prints.
        f.debug_struct("SdkPass")
            .field("sandbox", &self.sandbox)
            .field("closed", &self.closed.is_cancelled())
            .finish_non_exhaustive()
    }
}

impl Drop for SdkPass {
    fn drop(&mut self) {
        self.gate.state.lock().in_flight -= 1;
        METRICS.sdk_calls_open.dec();
        self.gate.acknowledge(self.sandbox, &self.link);
    }
}

/// A request's place at a closed gate, and how long it may keep it.
#[derive(Debug)]
pub(crate) struct Waiting {
    pub(crate) until: Instant,
    gate: Arc<SdkGate>,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.gate.state.lock().waiting -= 1;
    }
}

/// The answer to a request that met a closed route and could not wait for it.
pub(crate) fn route_closed() -> Refusal {
    Refusal::code(
        DataPlaneCode::RouteClosed,
        RefusalReason::Guest,
        "the SDK route is closed while its daemon starts",
    )
}

/// The question whether the sandbox runs: it neither wakes a paused one nor keeps one busy.
pub(crate) fn asks_health(method: &Method, path: &str) -> bool {
    method == Method::GET && path == "/health"
}

#[cfg(test)]
#[path = "sdk.test.rs"]
mod tests;
