//! Who changed what: a line in the audit file for each change that a tenant, an operator or a
//! service asks for, each ticket, each registration of a node, each reload, and callers that are
//! refused.
//!
//! A line names the caller, the place of its credential in the list it came from, the action, the
//! object, the outcome and the client's address. It never holds a body, a header, a token or a
//! ticket. A change is written whatever became of it, also where its client left before the
//! answer. Refused callers are sampled: a scan of tokens would otherwise write the file full.

use std::borrow::Cow;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::PublicCode;
use agentrun_http_server::TrustedProxies;
use agentrun_telemetry::{AuditLog, current_request_id};
use agentrun_tls::HopPeer;
use ahash::AHashMap;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use parking_lot::Mutex;
use serde::Serialize;
use tokio::time::Instant;

use crate::clock::Clock;
use crate::error::{ApiError, Result};

/// The refused calls of one client and code that are written in a minute.
pub const REFUSALS: u32 = 10;

/// The clients and codes whose refusals are told apart in a minute.
const CLIENTS_MAX: usize = 4_096;

/// The longest text of an object's name.
const OBJECT_MAX: usize = 256;

/// Who asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Actor {
    /// `tenant`, `node`, a service's role, `replica` for the process itself, or `unknown`.
    pub kind: &'static str,
    /// The tenant or the node.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The place of its credential in the configured list, from 0: a rotation is over once no
    /// line names the old place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential: Option<u16>,
}

impl Actor {
    /// Nobody this replica knows.
    pub const UNKNOWN: Actor = Actor {
        kind: "unknown",
        id: None,
        credential: None,
    };
}

/// What an action was asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Object {
    /// Its kind: the resource of its path.
    pub kind: String,
    /// Its name, as the path has it.
    pub id: String,
}

impl Object {
    /// The object a request's `path` names, for the route that `matched` it: what stands for the
    /// route's parameters.
    pub fn of(matched: &str, path: &str) -> Option<Self> {
        let (before, _) = matched.split_once("/{")?;
        let found = matched.split('/').zip(path.split('/'));
        let mut id = String::new();
        for (_, segment) in found.filter(|(name, _)| name.starts_with('{')) {
            if !id.is_empty() {
                id.push('/');
            }
            id.push_str(segment);
        }
        let mut end = id.len().min(OBJECT_MAX);
        while !id.is_char_boundary(end) {
            end -= 1;
        }
        id.truncate(end);
        Some(Object {
            kind: before.rsplit('/').next().unwrap_or_default().to_owned(),
            id,
        })
    }

    /// The verb after the last colon of its name, which leaves the name.
    pub fn take_verb(&mut self) -> Option<String> {
        let at = self.id.rfind(':')?;
        Some(self.id.split_off(at))
    }
}

/// A ticket that a call issued: what it opens and until when. The ticket itself is written nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Issued {
    /// The sandbox it opens.
    pub sandbox: String,
    /// Its profile: `connect`, `ingress` or `port`.
    pub profile: &'static str,
    /// The one port it opens; none where it opens each.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Its end, Unix milliseconds.
    pub expires_at_ms: u64,
}

/// The tickets of one call.
type Tickets = Arc<Mutex<Vec<Issued>>>;

tokio::task_local! {
    /// Where the call that runs notes the tickets it issues.
    static TICKETS: Tickets;
}

/// Notes `ticket` on the line of the call that issues it, where that call leaves one.
pub fn issued(ticket: impl FnOnce() -> Issued) {
    // Outside a call that is audited nobody asks.
    let _ = TICKETS.try_with(|tickets| tickets.lock().push(ticket()));
}

/// Runs `work`, whose tickets stand on the line of `call`.
pub async fn noting<T>(call: Option<&Call>, work: impl Future<Output = T>) -> T {
    match call {
        Some(call) => TICKETS.scope(Arc::clone(&call.tickets), work).await,
        None => work.await,
    }
}

/// One line.
#[derive(Debug, Serialize)]
struct Event<'a> {
    /// Unix milliseconds.
    at_ms: u64,
    /// The replica that answered.
    replica: &'a str,
    /// The request, as its answer names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<&'a str>,
    /// Who asked.
    actor: &'a Actor,
    /// The contract's name of a public operation; the method and the path of another route.
    action: &'a str,
    /// What it was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    object: Option<&'a Object>,
    /// The path of what it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<&'a str>,
    /// The tickets it issued.
    #[serde(skip_serializing_if = "<[Issued]>::is_empty")]
    tickets: &'a [Issued],
    /// `ok`, the public code of the refusal, or `client_left`.
    outcome: &'a str,
    /// The status of the answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
    /// The client's address.
    #[serde(skip_serializing_if = "Option::is_none")]
    peer: Option<IpAddr>,
    /// How long it took.
    ms: u64,
    /// The refusals that were left out before this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    held_back: Option<u64>,
}

/// The refusals of the minute under way.
#[derive(Debug, Default)]
struct Refusals {
    minute: u64,
    seen: AHashMap<(Option<IpAddr>, PublicCode), u32>,
    held_back: u64,
}

impl Refusals {
    /// Takes one refusal at `now_ms`: how many were left out before it, or none where it is left
    /// out too.
    fn take(&mut self, now_ms: u64, peer: Option<IpAddr>, code: PublicCode) -> Option<u64> {
        let minute = now_ms / 60_000;
        if minute != self.minute {
            self.minute = minute;
            self.seen.clear();
        }
        let room = self.seen.len() < CLIENTS_MAX;
        let written = match self.seen.get_mut(&(peer, code)) {
            Some(written) => Some(written),
            None if room => Some(self.seen.entry((peer, code)).or_insert(0)),
            None => None,
        };
        match written {
            Some(written) if *written < REFUSALS => {
                *written += 1;
                Some(std::mem::take(&mut self.held_back))
            }
            _ => {
                self.held_back += 1;
                None
            }
        }
    }
}

/// The audit file of this replica.
pub struct Audit {
    log: AuditLog,
    replica: String,
    proxies: TrustedProxies,
    clock: Arc<dyn Clock>,
    refusals: Mutex<Refusals>,
}

impl std::fmt::Debug for Audit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audit").finish_non_exhaustive()
    }
}

impl Audit {
    /// The audit of `replica`, whose clients come through `proxies`, in `file`.
    pub fn open(
        file: &Path,
        replica: String,
        proxies: TrustedProxies,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        let log = AuditLog::open(file).map_err(|error| ApiError::config(error.to_string()))?;
        Ok(Self::over(log, replica, proxies, clock))
    }

    /// The same, over a log that is open.
    pub fn over(
        log: AuditLog,
        replica: String,
        proxies: TrustedProxies,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Audit {
            log,
            replica,
            proxies,
            clock,
            refusals: Mutex::default(),
        }
    }

    /// The client's address of `request`.
    pub fn client(&self, request: &Request) -> Option<IpAddr> {
        let peer = request.extensions().get::<HopPeer>()?.address.ip();
        Some(self.proxies.client(peer, request.headers()))
    }

    /// Whether a refusal with `code` is written, and how many were left out before it.
    fn admits(&self, peer: Option<IpAddr>, code: PublicCode) -> Option<u64> {
        self.refusals.lock().take(self.clock.unix_ms(), peer, code)
    }

    /// Writes the line of a reload that changes `sections`; `refused` says why it was not taken.
    pub fn reload(&self, sections: Vec<String>, refused: Option<PublicCode>, took: Duration) {
        let object = Object {
            kind: "configuration".to_owned(),
            id: sections.join(","),
        };
        self.log.record(&Event {
            at_ms: self.clock.unix_ms(),
            replica: &self.replica,
            request_id: None,
            actor: &Actor {
                kind: "replica",
                ..Actor::UNKNOWN
            },
            action: "reload",
            object: Some(&object),
            made: None,
            tickets: &[],
            outcome: refused.map_or("ok", PublicCode::as_str),
            status: None,
            peer: None,
            ms: millis(took),
            held_back: None,
        });
    }

    /// Writes what is queued and closes the file.
    pub fn stop(&self) {
        self.log.stop();
    }
}

fn millis(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

/// One call under way. A change (`changes`) leaves a line whatever becomes of it, a caller that is
/// refused as one of a sample, and any other call none. A call that is dropped was left by its
/// client.
#[derive(Debug)]
pub struct Call {
    audit: Arc<Audit>,
    began: Instant,
    request_id: Option<String>,
    action: Cow<'static, str>,
    /// Who asked.
    pub actor: Actor,
    object: Option<Object>,
    peer: Option<IpAddr>,
    tickets: Tickets,
    changes: bool,
    is_answered: bool,
}

impl Call {
    /// `request` for `action` on `object`, which arrives now.
    pub fn begin(
        audit: &Arc<Audit>,
        request: &Request,
        action: impl Into<Cow<'static, str>>,
        object: Option<Object>,
        changes: bool,
    ) -> Self {
        Call {
            audit: Arc::clone(audit),
            began: Instant::now(),
            request_id: current_request_id().map(|id| id.to_string()),
            action: action.into(),
            actor: Actor::UNKNOWN,
            object,
            peer: audit.client(request),
            tickets: Tickets::default(),
            changes,
            is_answered: false,
        }
    }

    /// Its answer's head is ready.
    pub fn answered(mut self, response: &Response) {
        self.is_answered = true;
        let status = response.status();
        let code = response.extensions().get::<PublicCode>().copied();
        let outcome = match code {
            Some(code) => code.as_str(),
            None if status.as_u16() < 400 => "ok",
            None => "uncoded",
        };
        // What a `201` or `202` made.
        let made = response.headers().get(header::LOCATION);
        let made = made.and_then(|made| made.to_str().ok());
        self.write(outcome, code, Some(status), made);
    }

    fn write(
        &self,
        outcome: &str,
        code: Option<PublicCode>,
        status: Option<StatusCode>,
        made: Option<&str>,
    ) {
        let is_refused_caller = |code: &PublicCode| {
            matches!(
                code,
                PublicCode::Unauthenticated | PublicCode::Forbidden | PublicCode::RateLimited
            )
        };
        let held_back = match code.filter(is_refused_caller) {
            Some(code) => match self.audit.admits(self.peer, code) {
                Some(held_back) => held_back,
                None => return,
            },
            None if self.changes => 0,
            None => return,
        };
        self.audit.log.record(&Event {
            at_ms: self.audit.clock.unix_ms(),
            replica: &self.audit.replica,
            request_id: self.request_id.as_deref(),
            actor: &self.actor,
            action: &self.action,
            object: self.object.as_ref(),
            made,
            tickets: &self.tickets.lock(),
            outcome,
            status: status.map(|status| status.as_u16()),
            peer: self.peer,
            ms: millis(self.began.elapsed()),
            held_back: (held_back > 0).then_some(held_back),
        });
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if !self.is_answered {
            self.write("client_left", None, None, None);
        }
    }
}

#[cfg(test)]
#[path = "audit.test.rs"]
mod tests;
