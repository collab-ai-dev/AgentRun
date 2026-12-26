//! One log line for each request, at its answer's head. It never has the query or the guest's path:
//! a query may hold a ticket, and a path is the tenant's own.
//!
//! | Answer | Level |
//! |---|---|
//! | The ingress's own 5xx, and its 429 | `warn`: at most [`LINES`] in a [`WINDOW`] for each code, then one line with the count of the others |
//! | The ingress's other refusals | `debug` |
//! | An owner's, relayed | `debug` |

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{RequestId, SandboxId};
use agentrun_metrics::LabelSet;
use http::{Method, StatusCode};
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::error::RequestError;
use crate::metrics::AnswerCode;
use crate::route::{IngressOrigin, Route};

/// The warnings of one code in a window.
pub const LINES: u64 = 10;

/// A window begins with the first warning of a code.
pub const WINDOW: Duration = Duration::from_secs(1);

/// What the line of a request names; without the last three when its route was not parsed.
#[derive(Debug)]
pub(crate) struct RequestLine {
    pub(crate) method: Method,
    pub(crate) request_id: RequestId,
    pub(crate) route: Option<(IngressOrigin, SandboxId, u16)>,
}

impl RequestLine {
    pub(crate) fn new(method: &Method, request_id: RequestId) -> Self {
        RequestLine {
            method: method.clone(),
            request_id,
            route: None,
        }
    }

    pub(crate) fn routed(&mut self, route: &Route) {
        self.route = Some((route.origin, route.sandbox, route.port));
    }

    /// The port the request named, once it was read.
    pub(crate) fn port(&self) -> Option<u16> {
        self.route.map(|(_, _, port)| port)
    }
}

/// The fields of a request's line, at the level of the macro.
macro_rules! write_line {
    ($level:ident, $line:expr, $status:expr, $took:expr, $($rest:tt)*) => {{
        let line: &RequestLine = $line;
        let route = line.route.as_ref();
        tracing::$level!(
            status = $status.as_u16(),
            method = %line.method,
            route = route.map(|(origin, _, _)| origin.as_str()),
            sandbox = route.map(|(_, sandbox, _)| tracing::field::display(sandbox)),
            port = route.map(|(_, _, port)| port),
            ms = u64::try_from($took.as_millis()).unwrap_or(u64::MAX),
            request_id = %line.request_id,
            $($rest)*
        )
    }};
}

#[derive(Debug, Default)]
struct Window {
    began: Option<Instant>,
    lines: u64,
    held_back: u64,
}

/// What a warning does.
#[derive(Debug, PartialEq, Eq)]
enum Turn {
    Write,
    /// The first one held back in its window, which ends then.
    HoldBackFirst(Instant),
    HoldBack,
}

impl Window {
    fn turn(&mut self, now: Instant) -> Turn {
        let began = match self.began {
            // What was held back has its line from the task that waits for the window's end.
            Some(began) if self.held_back > 0 || now < began + WINDOW => began,
            _ => {
                *self = Window::default();
                *self.began.insert(now)
            }
        };
        if self.lines < LINES {
            self.lines += 1;
            return Turn::Write;
        }
        self.held_back += 1;
        if self.held_back == 1 {
            Turn::HoldBackFirst(began + WINDOW)
        } else {
            Turn::HoldBack
        }
    }
}

/// The log of the requests of a replica.
#[derive(Debug, Default)]
pub struct RequestLog {
    windows: [Mutex<Window>; AnswerCode::CARDINALITY],
}

impl RequestLog {
    /// The line of a request whose answer the ingress relays, or is no refusal.
    pub(crate) fn answered(&self, line: &RequestLine, status: StatusCode, took: Duration) {
        write_line!(debug, line, status, took, "answered a request");
    }

    /// The line of a request the ingress refused.
    pub(crate) fn refused(
        self: &Arc<Self>,
        line: &RequestLine,
        error: &RequestError,
        status: StatusCode,
        took: Duration,
    ) {
        let code = error.data_plane_code();
        if !(status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS) {
            write_line!(debug, line, status, took, code = %code, error = %error, "refused a request");
            return;
        }
        let series = AnswerCode::from(code).index();
        let turn = self.windows[series].lock().turn(Instant::now());
        match turn {
            Turn::Write => {
                write_line!(warn, line, status, took, code = %code, error = %error, "refused a request");
            }
            Turn::HoldBack => {}
            Turn::HoldBackFirst(end) => {
                let log = Arc::clone(self);
                tokio::spawn(async move {
                    tokio::time::sleep_until(end).await;
                    let held_back = std::mem::take(&mut *log.windows[series].lock()).held_back;
                    tracing::warn!(code = %code, held_back, "refused more requests than these lines");
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "request_log.test.rs"]
mod tests;
