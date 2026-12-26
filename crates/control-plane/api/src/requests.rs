//! What became of each request of a tenant: its route, the code of its answer and its time.
//!
//! | Request | Line |
//! |---|---|
//! | answered by a 5xx, or a read that took longer than [`SLOW_READ`] | `warn` |
//! | that changes something | `info` |
//! | any other | `debug` |
//!
//! At most [`LINES`] lines above `debug` are written in a second; the next one says how many were
//! held back. A line names the tenant and the request, and never a body, a header or a query.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_cp_e2b::{Caller, E2bRoute};
use agentrun_error::PublicCode;
use agentrun_identity::{SandboxId, TenantId};
use agentrun_metrics::{Descriptor, LabelSet, MetricFamily, MetricKind, Sample};
use agentrun_telemetry::current_request_id;
use axum::extract::{MatchedPath, Request};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use parking_lot::Mutex;
use tokio::time::Instant;
use tracing::Level;

use crate::audit::{self, Actor, Audit, Call, Object};
use crate::auth::Auth;
use crate::metrics::API_METRICS;
use crate::routes::gate::{Group, PUBLIC};
use crate::sdk_calls;

/// A read that takes this long fails its caller, whatever its answer.
pub const SLOW_READ: Duration = Duration::from_secs(10);

/// The lines above `debug` in one second.
pub const LINES: u32 = 1_000;

/// The edges of the time of a request: a read ends in milliseconds, a pause may take minutes.
pub const EDGES: [f64; 18] = [
    0.001, 0.002_5, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
    120.0, 300.0, 600.0,
];

/// What a request does, for its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "class")]
pub enum RequestClass {
    /// It reads one resource.
    Read,
    /// It lists.
    List,
    /// It changes a resource, or issues a ticket.
    Verb,
    /// It waits for a sandbox of its own.
    Create,
}

impl RequestClass {
    fn of(group: Group) -> Self {
        match group {
            Group::Read => RequestClass::Read,
            Group::List => RequestClass::List,
            Group::Create => RequestClass::Create,
            Group::Delete | Group::Ticket | Group::Mutate | Group::Pause => RequestClass::Verb,
        }
    }

    /// The level of the line of a request that took `took`, and that the server `failed`.
    fn level(self, failed: bool, took: Duration) -> Level {
        match self {
            _ if failed => Level::WARN,
            RequestClass::Verb | RequestClass::Create => Level::INFO,
            RequestClass::Read | RequestClass::List if took > SLOW_READ => Level::WARN,
            RequestClass::Read | RequestClass::List => Level::DEBUG,
        }
    }
}

/// A route a tenant calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A row of the public table.
    Public(usize),
    /// A route of the E2B facade.
    Facade(E2bRoute),
    /// Nothing that is served.
    Unknown,
}

/// The facade's routes begin after the public ones.
const FACADE: usize = PUBLIC.len();
const UNKNOWN: usize = FACADE + E2bRoute::ALL.len();
const ROUTES: usize = UNKNOWN + 1;

impl Route {
    fn index(self) -> usize {
        match self {
            Route::Public(row) => row.min(FACADE - 1),
            Route::Facade(route) => FACADE + route as usize,
            Route::Unknown => UNKNOWN,
        }
    }

    /// The label of the route at `index`: the contract's name of its operation.
    fn name(index: usize) -> &'static str {
        if let Some(row) = PUBLIC.get(index) {
            return row.name;
        }
        match E2bRoute::ALL.get(index - FACADE) {
            Some(E2bRoute::Create) => "e2b_createSandbox",
            Some(E2bRoute::CreateV2) => "e2b_createSandboxV2",
            Some(E2bRoute::List) => "e2b_listSandboxes",
            Some(E2bRoute::Get) => "e2b_getSandbox",
            Some(E2bRoute::Kill) => "e2b_killSandbox",
            Some(E2bRoute::Pause) => "e2b_pauseSandbox",
            Some(E2bRoute::Connect) => "e2b_connectSandbox",
            Some(E2bRoute::ConnectV2) => "e2b_connectSandboxV2",
            Some(E2bRoute::SetTimeout) => "e2b_setSandboxTimeout",
            Some(E2bRoute::Metrics) => "e2b_getSandboxMetrics",
            None => "unknown",
        }
    }

    fn class(self) -> RequestClass {
        match self {
            Route::Public(row) => PUBLIC
                .get(row)
                .map_or(RequestClass::Read, |row| RequestClass::of(row.group)),
            Route::Facade(route) => match route {
                E2bRoute::Create | E2bRoute::CreateV2 => RequestClass::Create,
                E2bRoute::List => RequestClass::List,
                E2bRoute::Get | E2bRoute::Metrics => RequestClass::Read,
                E2bRoute::Kill
                | E2bRoute::Pause
                | E2bRoute::Connect
                | E2bRoute::ConnectV2
                | E2bRoute::SetTimeout => RequestClass::Verb,
            },
            Route::Unknown => RequestClass::Read,
        }
    }
}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// With what it asked for.
    Served,
    /// With this error.
    Refused(PublicCode),
    /// With an error that has no code: the server's framework wrote it.
    Uncoded,
    /// Its client went away first.
    Left,
}

const CODES: usize = PublicCode::ALL.len();
const ENDS: usize = CODES + 3;

impl End {
    /// How `response` ends its request. Every error answer of this server carries its code.
    fn of(response: &Response) -> Self {
        match response.extensions().get::<PublicCode>() {
            Some(code) => End::Refused(*code),
            None if response.status().as_u16() < 400 => End::Served,
            None => End::Uncoded,
        }
    }

    fn index(self) -> usize {
        match self {
            End::Refused(code) => (code as usize).min(CODES - 1),
            End::Served => CODES,
            End::Uncoded => CODES + 1,
            End::Left => CODES + 2,
        }
    }

    fn name(index: usize) -> &'static str {
        match PublicCode::ALL.get(index) {
            Some(code) => code.as_str(),
            None if index == CODES => "ok",
            None if index == CODES + 1 => "uncoded",
            None => "client_left",
        }
    }
}

/// The requests answered, by route and code. Most pairs never occur: a scrape names the others.
#[derive(Debug)]
pub struct Requests {
    descriptor: Descriptor,
    counts: [[AtomicU64; ENDS]; ROUTES],
}

impl Requests {
    const fn new() -> Self {
        Requests {
            descriptor: Descriptor::new(
                "agentrun_api_requests_total",
                "Requests of tenants, by route and by the code of their answer",
            ),
            counts: [const { [const { AtomicU64::new(0) }; ENDS] }; ROUTES],
        }
    }

    fn count(&self, route: Route, end: End) {
        self.counts[route.index()][end.index()].fetch_add(1, Ordering::Relaxed);
    }

    /// The requests of `route` that ended so.
    pub fn get(&self, route: Route, end: End) -> u64 {
        self.counts[route.index()][end.index()].load(Ordering::Relaxed)
    }
}

impl MetricFamily for Requests {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Counter
    }

    fn label_names(&self) -> &'static [&'static str] {
        &["route", "code"]
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        match label {
            0 => Route::name(series / ENDS),
            _ => End::name(series % ENDS),
        }
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (series, count) in self.counts.as_flattened().iter().enumerate() {
            let count = count.load(Ordering::Relaxed);
            if count > 0 {
                visitor(series, Sample::Counter(count));
            }
        }
    }
}

/// The process's requests by route and code.
pub static REQUESTS: Requests = Requests::new();

/// The lines written in the second under way.
#[derive(Debug)]
struct Lines {
    began: Option<Instant>,
    written: u32,
    held_back: u64,
}

impl Lines {
    const fn new() -> Self {
        Lines {
            began: None,
            written: 0,
            held_back: 0,
        }
    }

    /// Takes a line: how many were held back before it; none where it is held back too.
    fn take(&mut self, now: Instant) -> Option<u64> {
        let is_over = |began: Instant| now.duration_since(began) >= Duration::from_secs(1);
        if self.began.is_none_or(is_over) {
            self.began = Some(now);
            self.written = 0;
        }
        if self.written >= LINES {
            self.held_back += 1;
            return None;
        }
        self.written += 1;
        Some(std::mem::take(&mut self.held_back))
    }
}

static WRITTEN: Mutex<Lines> = Mutex::new(Lines::new());

/// One request under way. It is counted when it is answered, or when it is dropped before that:
/// its client left.
#[derive(Debug)]
pub struct Told {
    route: Route,
    began: Instant,
    /// Who asks, once it is known.
    pub tenant: Option<TenantId>,
    /// The sandbox its path names.
    pub sandbox: Option<SandboxId>,
    /// Its line in the audit file, where there is one.
    call: Option<Call>,
    is_answered: bool,
}

impl Told {
    /// A request of `route` that arrives now.
    pub fn begin(route: Route) -> Self {
        Told {
            route,
            began: Instant::now(),
            tenant: None,
            sandbox: None,
            call: None,
            is_answered: false,
        }
    }

    /// Audits it: `request`, which asks something of `object`.
    pub fn audit(
        &mut self,
        audit: Option<&Arc<Audit>>,
        auth: &Auth,
        request: &Request,
        object: Option<Object>,
    ) {
        let Some(audit) = audit else { return };
        let changes = matches!(
            self.route.class(),
            RequestClass::Verb | RequestClass::Create
        );
        let action = Route::name(self.route.index());
        let mut call = Call::begin(audit, request, action, object, changes);
        if changes {
            call.actor = auth.actor(request.headers());
        }
        self.call = Some(call);
    }

    /// Runs `work`, which answers it: the tickets it issues stand on the line.
    pub async fn noting<T>(&self, work: impl Future<Output = T>) -> T {
        audit::noting(self.call.as_ref(), work).await
    }

    /// Its answer's head is ready.
    pub fn answered(mut self, response: &Response) {
        self.is_answered = true;
        // What a `201` or `202` made.
        let made = response
            .headers()
            .get(header::LOCATION)
            .and_then(|made| made.to_str().ok());
        self.end(End::of(response), Some(response.status()), made);
        if let Some(mut call) = self.call.take() {
            // The token of a call that only reads is not looked up twice.
            if let (None, Some(tenant)) = (&call.actor.id, self.tenant) {
                call.actor = Actor {
                    kind: "tenant",
                    id: Some(tenant.to_string()),
                    credential: None,
                };
            }
            call.answered(response);
        }
    }

    fn end(&self, end: End, status: Option<StatusCode>, made: Option<&str>) {
        let took = self.began.elapsed();
        let class = self.route.class();
        REQUESTS.count(self.route, end);
        if end != End::Left {
            API_METRICS
                .request_seconds
                .with(class)
                .observe_duration(took);
        }
        let failed = status.is_some_and(|status| status.is_server_error());
        let level = class.level(failed, took);
        macro_rules! line {
            ($level:expr, $held_back:expr) => {
                tracing::event!(
                    $level,
                    request_id = current_request_id().map(tracing::field::display),
                    route = Route::name(self.route.index()),
                    tenant = self.tenant.map(tracing::field::display),
                    sandbox = self.sandbox.map(tracing::field::display),
                    made,
                    code = End::name(end.index()),
                    status = status.map(|status| status.as_u16()),
                    ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
                    held_back = $held_back,
                    "request"
                )
            };
        }
        if level == Level::DEBUG {
            line!(Level::DEBUG, None::<u64>);
            return;
        }
        let Some(held_back) = WRITTEN.lock().take(Instant::now()) else {
            return;
        };
        let held_back = (held_back > 0).then_some(held_back);
        if level == Level::WARN {
            line!(Level::WARN, held_back);
        } else {
            line!(Level::INFO, held_back);
        }
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        if !self.is_answered {
            self.end(End::Left, None, None);
        }
    }
}

/// The E2B facade, as its requests are told of.
#[derive(Clone, Debug)]
pub struct Facade {
    /// Where its router stands.
    pub prefix: Arc<str>,
    /// Who its keys belong to.
    pub auth: Arc<Auth>,
    /// The audit file, where there is one.
    pub audit: Option<Arc<Audit>>,
}

/// Tells of the requests of the E2B facade.
pub async fn facade(facade: Facade, request: Request, next: Next) -> Response {
    let path = request.extensions().get::<MatchedPath>();
    let path = path.and_then(|path| path.as_str().strip_prefix(&*facade.prefix));
    let method = request.method().as_str();
    let route = E2bRoute::ALL
        .iter()
        .find(|route| Some(route.path()) == path && route.method() == method)
        .map_or(Route::Unknown, |route| Route::Facade(*route));
    let sdk = sdk_calls::counts(request.headers());
    if route == Route::Unknown {
        let asked = request.uri().path();
        let asked = asked.strip_prefix(&*facade.prefix).unwrap_or(asked);
        sdk_calls::is_unserved(sdk, request.method(), asked);
    }
    let mut told = Told::begin(route);
    let object = path.and_then(|path| Object::of(path, request.uri().path()));
    told.audit(facade.audit.as_ref(), &facade.auth, &request, object);
    let response = told.noting(next.run(request)).await;
    told.tenant = response.extensions().get::<Caller>().map(|c| c.tenant);
    told.answered(&response);
    response
}

#[cfg(test)]
#[path = "requests.test.rs"]
mod tests;
