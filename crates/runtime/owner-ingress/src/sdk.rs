//! The SDK route: a sandbox whose template runs the E2B SDK daemon admits on the daemon's port
//! only the SDK's process, filesystem and `/files` calls, as exact paths. The owner adds the
//! daemon's credential as `X-Access-Token` and strips it from the response. While the daemon
//! starts or restarts the route is closed: the owner answers `503 route_closed`, forwards
//! nothing, and acknowledges the drained close by epoch.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_error::DataPlaneCode;
use agentrun_node_channel::net::v1 as wire;
use http::header::AUTHORIZATION;
use http::{HeaderMap, Method};

use crate::control::ControlLink;
use crate::metrics::METRICS;
use crate::refusal::{Refusal, RefusalReason};
use crate::route::Route;
use crate::session::SandboxSessions;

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

/// A request forwarded on the SDK route, counted until its answer ends; the last one of a
/// closed route acknowledges the drained close.
#[derive(Debug)]
pub(crate) struct SdkFlight {
    sessions: Arc<SandboxSessions>,
    route: Arc<Route>,
    link: Arc<ControlLink>,
}

impl SdkFlight {
    pub(crate) fn start(
        sessions: Arc<SandboxSessions>,
        route: Arc<Route>,
        link: Arc<ControlLink>,
    ) -> Self {
        sessions.sdk_in_flight.fetch_add(1, Ordering::AcqRel);
        SdkFlight {
            sessions,
            route,
            link,
        }
    }
}

impl Drop for SdkFlight {
    fn drop(&mut self) {
        if self.sessions.sdk_in_flight.fetch_sub(1, Ordering::AcqRel) == 1 {
            acknowledge_if_drained(&self.sessions, &self.route, &self.link);
        }
    }
}

/// Follows a route's SDK route: a closed one is acknowledged once nothing is in flight.
pub(crate) fn follow(route: &Route, sessions: &SandboxSessions, link: &ControlLink) {
    let Some(sdk) = &route.sdk else {
        *sessions.sdk_close_pending.lock() = None;
        return;
    };
    if !sdk.is_closed() {
        *sessions.sdk_close_pending.lock() = None;
        return;
    }
    *sessions.sdk_close_pending.lock() = Some(sdk.epoch);
    acknowledge_if_drained(sessions, route, link);
}

fn acknowledge_if_drained(sessions: &SandboxSessions, route: &Route, link: &ControlLink) {
    let mut pending = sessions.sdk_close_pending.lock();
    if sessions.sdk_in_flight.load(Ordering::Acquire) != 0 {
        return;
    }
    let Some(epoch) = pending.take() else { return };
    drop(pending);
    if link.send(wire::from_net::Message::SdkClosed(wire::SdkClosed {
        sandbox_id: route.sandbox_id.to_string(),
        epoch,
    })) {
        METRICS.sdk_closes_total.inc();
    } else {
        // Not sent: the next statement of the route asks again.
        *sessions.sdk_close_pending.lock() = Some(epoch);
    }
}

#[cfg(test)]
#[path = "sdk.test.rs"]
mod tests;
