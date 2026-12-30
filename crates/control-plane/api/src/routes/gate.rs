//! The gates of the routes: who calls, whether the call is within its budget, and how large a body
//! it may send, decided from the request's head before anything reads the body.
//!
//! Every public route has a row in [`PUBLIC`], and a request whose route has none is refused, so a
//! route added without its row serves nobody. A platform route takes its credential from the
//! router it stands in ([`role_gate`], [`node_gate`]).

use std::sync::Arc;

use agentrun_cp_e2b::RateGroup;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::SandboxId;
use agentrun_tls::HopPeer;
use axum::body::Body;
use axum::extract::rejection::RawPathParamsRejection;
use axum::extract::{MatchedPath, RawPathParams, Request, State as Axum};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;

use super::{State, insert_rate_headers, internal_error, rate_limited, split_verb};
use crate::answer::error_response;
use crate::audit::{Call, Object};
use crate::body::{self, BodyRules, Guarded, Holder, Shape, close_unread};
use crate::error::ApiError;
use crate::keyring::Role;
use crate::requests::{Route, Told};

/// The budget a route draws on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    List,
    Read,
    Create,
    Delete,
    Ticket,
    Mutate,
    /// Its sandbox's own budget.
    Pause,
}

/// One public route: a method and a path, and the verb where one path serves several.
#[derive(Clone, Debug)]
pub struct Row {
    /// The contract's name of the operation, which the metrics and the log use.
    pub name: &'static str,
    /// The method.
    pub method: Method,
    /// The path as the router matches it.
    pub path: &'static str,
    /// The verb after the last colon of the path's last segment; empty where it has none.
    pub verb: &'static str,
    /// The budget.
    pub group: Group,
    /// The largest body.
    pub body: usize,
}

const fn row(
    name: &'static str,
    method: Method,
    path: &'static str,
    verb: &'static str,
    group: Group,
    body: usize,
) -> Row {
    Row {
        name,
        method,
        path,
        verb,
        group,
        body,
    }
}

const GET: Method = Method::GET;
const PUT: Method = Method::PUT;
const POST: Method = Method::POST;
const PATCH: Method = Method::PATCH;
const DELETE: Method = Method::DELETE;

const SANDBOX: &str = "/v1/sandboxes/{id}";
const EVENTS: &str = "/v1/operations/{id}/events";
const TEMPLATE: &str = "/v1/templates/{owner}/{name}";
const DISTRIBUTION: &str = "/v1/templates/{owner}/{name}/distribution";
const PROFILE: &str = "/v1/warm-profiles/{profile_id}";
const POLICY: &str = "/v1/network-policies/{policy_id}/versions/{version}";
const TOOLKIT: &str = "/v1/toolkits/{toolkit_id}";
const TENANT_VERSION: &str = "/v1/disk-versions/{version}";

/// The registration of a node.
pub const REGISTER: &str = "/internal/v1/nodes/register";

/// Every public route.
#[rustfmt::skip]
pub const PUBLIC: &[Row] = &[
    row("createSandbox",                POST,   "/v1/sandboxes",                                              "",         Group::Create, body::DOCUMENT),
    row("listSandboxes",                GET,    "/v1/sandboxes",                                              "",         Group::List,   body::SMALL),
    row("getSandbox",                   GET,    SANDBOX,                                                      "",         Group::Read,   body::SMALL),
    row("patchSandbox",                 PATCH,  SANDBOX,                                                      "",         Group::Mutate, body::SMALL),
    row("deleteSandbox",                DELETE, SANDBOX,                                                      "",         Group::Delete, body::SMALL),
    row("pauseSandbox",                 POST,   SANDBOX,                                                      "pause",    Group::Pause,  body::SMALL),
    row("resumeSandbox",                POST,   SANDBOX,                                                      "resume",   Group::Mutate, body::SMALL),
    row("resizeSandbox",                POST,   SANDBOX,                                                      "resize",   Group::Mutate, body::SMALL),
    row("touchSandbox",                 POST,   SANDBOX,                                                      "touch",    Group::Mutate, body::SMALL),
    row("snapshotSandbox",              POST,   SANDBOX,                                                      "snapshot", Group::Mutate, body::SMALL),
    row("forkSandbox",                  POST,   SANDBOX,                                                      "fork",     Group::Create, body::DOCUMENT),
    row("rollbackSandbox",              POST,   SANDBOX,                                                      "rollback", Group::Mutate, body::SMALL),
    row("publishSandboxTemplate",       POST,   SANDBOX,                                                      "template", Group::Mutate, body::DOCUMENT),
    row("getSandboxEnvironment",        GET,    "/v1/sandboxes/{id}/environment",                             "",         Group::Read,   body::SMALL),
    row("updateSandboxEnvironment",     PUT,    "/v1/sandboxes/{id}/environment",                             "",         Group::Mutate, body::DOCUMENT),
    row("getSandboxApplication",        GET,    "/v1/sandboxes/{id}/application",                             "",         Group::Read,   body::SMALL),
    row("restartSandboxApplication",    POST,   "/v1/sandboxes/{id}/application/restart",                     "",         Group::Mutate, body::SMALL),
    row("getSandboxNetworkPolicy",      GET,    "/v1/sandboxes/{id}/network-policy",                          "",         Group::Read,   body::SMALL),
    row("updateSandboxNetworkPolicy",   PUT,    "/v1/sandboxes/{id}/network-policy",                          "",         Group::Mutate, body::DOCUMENT),
    row("getSandboxUsage",              GET,    "/v1/sandboxes/{id}/usage",                                   "",         Group::Read,   body::SMALL),
    row("getSandboxDiagnostics",        GET,    "/v1/sandboxes/{id}/diagnostics",                             "",         Group::Read,   body::SMALL),
    row("dumpSandboxSentries",          POST,   "/v1/sandboxes/{id}/diagnostics/sentry-dumps",                "",         Group::Mutate, body::SMALL),
    row("listSandboxExports",           GET,    "/v1/sandboxes/{id}/exports",                                 "",         Group::List,   body::SMALL),
    row("createSandboxExport",          POST,   "/v1/sandboxes/{id}/exports",                                 "",         Group::Mutate, body::SMALL),
    row("takeDiskVersion",              POST,   "/v1/sandboxes/{id}/disk-versions",                           "",         Group::Mutate, body::SMALL),
    row("listSandboxDiskVersions",      GET,    "/v1/sandboxes/{id}/disk-versions",                           "",         Group::List,   body::SMALL),
    row("putDiskVersionRules",          PUT,    "/v1/sandboxes/{id}/disk-versions/rules",                     "",         Group::Mutate, body::SMALL),
    row("amendDiskVersion",             PATCH,  "/v1/sandboxes/{id}/disk-versions/{version}",                 "",         Group::Mutate, body::SMALL),
    row("deleteDiskVersion",            DELETE, "/v1/sandboxes/{id}/disk-versions/{version}",                 "",         Group::Delete, body::SMALL),
    row("listDiskVersions",             GET,    "/v1/disk-versions",                                          "",         Group::List,   body::SMALL),
    row("getDiskVersion",               GET,    TENANT_VERSION,                                               "",         Group::Read,   body::SMALL),
    row("amendTenantDiskVersion",       PATCH,  TENANT_VERSION,                                               "",         Group::Mutate, body::SMALL),
    row("deleteTenantDiskVersion",      DELETE, TENANT_VERSION,                                               "",         Group::Delete, body::SMALL),
    row("listDiskVersionUsage",         GET,    "/v1/disk-version-usage",                                     "",         Group::List,   body::SMALL),
    row("issueConnectTicket",           POST,   "/v1/sandboxes/{id}/connect",                                 "",         Group::Ticket, body::SMALL),
    row("issueIngressTicket",           POST,   "/v1/sandboxes/{id}/ingress",                                 "",         Group::Ticket, body::SMALL),
    row("issuePortTicket",              POST,   "/v1/sandboxes/{id}/ports/{port}/ticket",                     "",         Group::Ticket, body::SMALL),
    row("getOperation",                 GET,    "/v1/operations/{id}",                                        "",         Group::Read,   body::SMALL),
    row("streamOperationEvents",        GET,    EVENTS,                                                       "",         Group::Read,   body::SMALL),
    row("listSnapshots",                GET,    "/v1/snapshots",                                              "",         Group::List,   body::SMALL),
    row("getSnapshot",                  GET,    "/v1/snapshots/{artifact_id}",                                "",         Group::Read,   body::SMALL),
    row("deleteSnapshot",               DELETE, "/v1/snapshots/{artifact_id}",                                "",         Group::Delete, body::SMALL),
    row("listTemplates",                GET,    "/v1/templates",                                              "",         Group::List,   body::SMALL),
    row("registerTemplate",             PUT,    TEMPLATE,                                                     "",         Group::Mutate, body::COMMIT),
    row("getTemplate",                  GET,    TEMPLATE,                                                     "",         Group::Read,   body::SMALL),
    row("deleteTemplateVersion",        DELETE, TEMPLATE,                                                     "",         Group::Delete, body::SMALL),
    row("listTemplateVersions",         GET,    "/v1/templates/{owner}/{name}/versions",                      "",         Group::List,   body::SMALL),
    row("prepareTemplateStartup",       POST,   "/v1/templates/{owner}/{name}/startup",                       "",         Group::Mutate, body::DOCUMENT),
    row("setTemplateDistribution",      PUT,    DISTRIBUTION,                                                 "",         Group::Mutate, body::SMALL),
    row("getTemplateDistribution",      GET,    DISTRIBUTION,                                                 "",         Group::Read,   body::SMALL),
    row("withdrawTemplateDistribution", DELETE, DISTRIBUTION,                                                 "",         Group::Delete, body::SMALL),
    row("listWarmProfiles",             GET,    "/v1/warm-profiles",                                          "",         Group::List,   body::SMALL),
    row("setWarmProfile",               PUT,    PROFILE,                                                      "",         Group::Mutate, body::DOCUMENT),
    row("getWarmProfile",               GET,    PROFILE,                                                      "",         Group::Read,   body::SMALL),
    row("deleteWarmProfile",            DELETE, PROFILE,                                                      "",         Group::Delete, body::SMALL),
    row("listNetworkPolicyVersions",    GET,    "/v1/network-policies",                                       "",         Group::List,   body::SMALL),
    row("publishNetworkPolicyVersion",  PUT,    POLICY,                                                       "",         Group::Mutate, body::DOCUMENT),
    row("getNetworkPolicyVersion",      GET,    POLICY,                                                       "",         Group::Read,   body::SMALL),
    row("retireNetworkPolicyVersion",   DELETE, POLICY,                                                       "",         Group::Delete, body::SMALL),
    row("revokeNetworkPolicyVersion",   POST,   "/v1/network-policies/{policy_id}/versions/{version}/revoke", "",         Group::Mutate, body::SMALL),
    row("createToolkit",                POST,   "/v1/toolkits",                                               "",         Group::Mutate, body::DOCUMENT),
    row("listToolkits",                 GET,    "/v1/toolkits",                                               "",         Group::List,   body::SMALL),
    row("getToolkit",                   GET,    TOOLKIT,                                                      "",         Group::Read,   body::SMALL),
    row("deleteToolkit",                DELETE, TOOLKIT,                                                      "",         Group::Delete, body::SMALL),
    row("setToolkitDistribution",       PUT,    "/v1/toolkits/{toolkit_id}/distribution",                     "",         Group::Mutate, body::SMALL),
];

/// Which row of the table serves a request: its method, the path the router matched, and the
/// path's last segment as the handler reads it.
pub fn row_of(method: &Method, path: &str, last: &str) -> Option<usize> {
    let verb = split_verb(last).map_or("", |(_, verb)| verb);
    PUBLIC
        .iter()
        .position(|row| {
            row.path == path && row.method == *method && (row.verb.is_empty() || row.verb == verb)
        })
        // HEAD is served by the route of its GET.
        .or_else(|| (method == Method::HEAD).then(|| row_of(&Method::GET, path, last))?)
}

fn group_of(row: &Row, last: &str) -> Result<RateGroup, ApiError> {
    Ok(match row.group {
        Group::List => RateGroup::List,
        Group::Read => RateGroup::Read,
        Group::Create => RateGroup::Create,
        Group::Delete => RateGroup::Delete,
        Group::Ticket => RateGroup::Ticket,
        Group::Mutate => RateGroup::Mutate,
        // The budget is the sandbox's, so its ID is read here; one that is none takes no entry.
        Group::Pause => split_verb(last)
            .and_then(|(id, _)| SandboxId::parse(id).ok())
            .map(RateGroup::Pause)
            .ok_or_else(|| ApiError::refused(PublicCode::NotFound, "no such sandbox"))?,
    })
}

/// The gate of the public routes, which tells what became of each request.
pub async fn tenant_gate(
    Axum(state): Axum<State>,
    path: MatchedPath,
    params: Result<RawPathParams, RawPathParamsRejection>,
    request: Request,
    next: Next,
) -> Response {
    // The text the router decoded, as the handler reads it: a verb spelled with an escape draws
    // on the same budget.
    let first = params
        .iter()
        .flat_map(RawPathParams::iter)
        .next()
        .map_or("", |(_, value)| value);
    let last = match path.as_str() {
        SANDBOX => first,
        _ => "",
    };
    let row = row_of(request.method(), path.as_str(), last);
    let mut told = Told::begin(row.map_or(Route::Unknown, Route::Public));
    if path.as_str().starts_with(SANDBOX) {
        let id = split_verb(first).map_or(first, |(id, _)| id);
        told.sandbox = SandboxId::parse(id).ok();
    }
    let mut object = Object::of(path.as_str(), request.uri().path());
    if path.as_str() == SANDBOX
        && let Some(object) = &mut object
    {
        // The action says the verb.
        object.take_verb();
    }
    told.audit(state.audit.as_ref(), &state.auth, &request, object);
    let row = row.map(|row| &PUBLIC[row]);
    let asked = Asked {
        path,
        last,
        row,
        is_text: params.is_ok(),
    };
    let response = let_through(&state, asked, &mut told, request, next).await;
    told.answered(&response);
    response
}

/// What a request's path says.
struct Asked<'a> {
    path: MatchedPath,
    /// The path's last segment as the handler reads it, where a verb stands in it.
    last: &'a str,
    row: Option<&'static Row>,
    /// Whether the path's escapes are text.
    is_text: bool,
}

/// The tenant's token, its policy, its budget, and the body rules.
async fn let_through(
    state: &State,
    asked: Asked<'_>,
    told: &mut Told,
    mut request: Request,
    next: Next,
) -> Response {
    let Asked {
        path,
        last,
        row,
        is_text,
    } = asked;
    let sends = body::sends(&request);
    let kind = if request.method() == Method::POST && path.as_str() == "/v1/sandboxes" {
        OperationKind::Create
    } else {
        OperationKind::Other
    };
    let refuse = |error: ApiError| {
        let mut response = error_response(&error, kind);
        close_unread(&mut response, sends);
        response
    };
    let caller = match state.auth.tenant(request.headers()) {
        Ok(caller) => caller,
        Err(error) => return refuse(error),
    };
    told.tenant = Some(caller.tenant);
    if !is_text {
        return refuse(ApiError::refused(
            PublicCode::InvalidRequest,
            "the path is not UTF-8 text",
        ));
    }
    let Some(row) = row else {
        if path.as_str() == SANDBOX {
            return refuse(ApiError::refused(PublicCode::NotFound, "no such route"));
        }
        tracing::error!(method = %request.method(), path = path.as_str(), "a route has no row");
        return refuse(ApiError::refused(
            PublicCode::Internal,
            "the route has no gate",
        ));
    };
    let group = match group_of(row, last) {
        Ok(group) => group,
        Err(error) => return refuse(error),
    };
    let decision = state.auth.check_rate(caller.tenant, group);
    if let Some(mut refused) = rate_limited(decision, kind) {
        close_unread(&mut refused, sends);
        return refused;
    }
    // An event stream has a bound of its own, and is open for as long as its operation runs.
    let place = match row.path {
        EVENTS => None,
        _ => match state.auth.enter(caller.tenant, group) {
            Ok(place) => Some(place),
            Err(error) => return refuse(error),
        },
    };
    request.extensions_mut().insert(BodyRules {
        limit: row.body,
        holder: Holder::Tenant(caller.tenant),
        memory: Arc::clone(&state.bodies),
        shape: Shape::Public,
    });
    request.extensions_mut().insert(caller);
    let mut response = told.noting(next.run(request)).await;
    insert_rate_headers(&mut response, decision.headers);
    match place {
        // A client that takes its answer slowly is still being served.
        Some(place) => response.map(|body| Body::new(Guarded::new(body, place))),
        None => response,
    }
}

/// The line of an internal call in the audit file, where there is one. `changes` says whether the
/// call changes something.
fn audited(state: &State, request: &Request, changes: bool) -> Option<Call> {
    let audit = state.audit.as_ref()?;
    let path = request.extensions().get::<MatchedPath>()?.as_str();
    let mut object = Object::of(path, request.uri().path());
    let verb = match &mut object {
        Some(object) if path.ends_with("{segment}") => object.take_verb(),
        _ => None,
    };
    let verb = verb.unwrap_or_default();
    let action = format!("{} {path}{verb}", request.method());
    let mut call = Call::begin(audit, request, action, object, changes);
    call.actor = state.auth.actor(request.headers());
    Some(call)
}

/// Whether a call of a service or an operator changes something: a question that is too long for a
/// path is a `POST` too.
fn changes(request: &Request) -> bool {
    let path = request.uri().path();
    request.method() == Method::POST && !path.ends_with(":resolve") && !path.ends_with(":list")
}

fn let_in(state: &State, request: &mut Request, holder: Holder, limit: usize) {
    request.extensions_mut().insert(BodyRules {
        limit,
        holder,
        memory: Arc::clone(&state.bodies),
        shape: Shape::Internal,
    });
}

/// The gate of the routes one of `roles` calls. It leaves the role that called.
pub async fn role_gate(
    Axum((state, roles)): Axum<(State, &'static [Role])>,
    mut request: Request,
    next: Next,
) -> Response {
    let call = audited(&state, &request, changes(&request));
    let peer = request.extensions().get::<HopPeer>();
    let response = match state.auth.role(request.headers(), peer, roles) {
        Ok(role) => {
            request.extensions_mut().insert(role);
            let_in(&state, &mut request, Holder::Services, body::DOCUMENT);
            next.run(request).await
        }
        Err(error) => refused(&error, &request),
    };
    if let Some(call) = call {
        call.answered(&response);
    }
    response
}

/// The gate of the routes a node calls. It leaves the node its identity token proves. The audit
/// file holds its registrations: the store and the node keep the rest as operations.
pub async fn node_gate(Axum(state): Axum<State>, mut request: Request, next: Next) -> Response {
    let registers = request.uri().path() == REGISTER;
    let call = audited(&state, &request, registers);
    let peer = request.extensions().get::<HopPeer>();
    let response = match state.auth.node(request.headers(), peer) {
        Ok(node) => {
            request.extensions_mut().insert(node);
            let_in(&state, &mut request, Holder::Nodes, body::COMMIT);
            next.run(request).await
        }
        Err(error) => refused(&error, &request),
    };
    if let Some(call) = call {
        call.answered(&response);
    }
    response
}

/// The answer to an internal caller that is not let in, before its body is read.
fn refused(error: &ApiError, request: &Request) -> Response {
    let mut response = internal_error(error);
    close_unread(&mut response, body::sends(request));
    response
}

#[cfg(test)]
#[path = "gate.test.rs"]
mod tests;
