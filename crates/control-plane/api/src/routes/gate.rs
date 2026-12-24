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
use axum::body::Body;
use axum::extract::{MatchedPath, RawPathParams, Request, State as Axum};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;

use super::{State, insert_rate_headers, internal_error, rate_limited, split_verb};
use crate::answer::error_response;
use crate::body::{self, BodyRules, Guarded, Holder, Shape, close_unread};
use crate::error::ApiError;
use crate::keyring::Role;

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
    method: Method,
    path: &'static str,
    verb: &'static str,
    group: Group,
    body: usize,
) -> Row {
    Row {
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

/// Every public route.
#[rustfmt::skip]
pub const PUBLIC: &[Row] = &[
    row(POST,   "/v1/sandboxes", "",          Group::Create, body::DOCUMENT),
    row(GET,    "/v1/sandboxes", "",          Group::List,   body::SMALL),
    row(GET,    SANDBOX,         "",          Group::Read,   body::SMALL),
    row(PATCH,  SANDBOX,         "",          Group::Mutate, body::SMALL),
    row(DELETE, SANDBOX,         "",          Group::Delete, body::SMALL),
    row(POST,   SANDBOX,         "pause",     Group::Pause,  body::SMALL),
    row(POST,   SANDBOX,         "resume",    Group::Mutate, body::SMALL),
    row(POST,   SANDBOX,         "resize",    Group::Mutate, body::SMALL),
    row(POST,   SANDBOX,         "touch",     Group::Mutate, body::SMALL),
    row(POST,   SANDBOX,         "snapshot",  Group::Mutate, body::SMALL),
    row(POST,   SANDBOX,         "fork",      Group::Create, body::DOCUMENT),
    row(POST,   SANDBOX,         "rollback",  Group::Mutate, body::SMALL),
    row(POST,   SANDBOX,         "template",  Group::Mutate, body::DOCUMENT),
    row(GET,    "/v1/sandboxes/{id}/environment", "",             Group::Read,   body::SMALL),
    row(PUT,    "/v1/sandboxes/{id}/environment", "",             Group::Mutate, body::DOCUMENT),
    row(GET,    "/v1/sandboxes/{id}/application", "",             Group::Read,   body::SMALL),
    row(POST,   "/v1/sandboxes/{id}/application/restart", "",     Group::Mutate, body::SMALL),
    row(GET,    "/v1/sandboxes/{id}/network-policy", "",          Group::Read,   body::SMALL),
    row(PUT,    "/v1/sandboxes/{id}/network-policy", "",          Group::Mutate, body::DOCUMENT),
    row(GET,    "/v1/sandboxes/{id}/usage", "",                   Group::Read,   body::SMALL),
    row(GET,    "/v1/sandboxes/{id}/diagnostics", "",             Group::Read,   body::SMALL),
    row(POST,   "/v1/sandboxes/{id}/diagnostics/sentry-dumps", "", Group::Mutate, body::SMALL),
    row(GET,    "/v1/sandboxes/{id}/exports", "",                 Group::List,   body::SMALL),
    row(POST,   "/v1/sandboxes/{id}/exports", "",                 Group::Mutate, body::SMALL),
    row(POST,   "/v1/sandboxes/{id}/connect", "",                 Group::Ticket, body::SMALL),
    row(POST,   "/v1/sandboxes/{id}/ingress", "",                 Group::Ticket, body::SMALL),
    row(GET,    "/v1/operations/{id}", "",                        Group::Read,   body::SMALL),
    row(GET,    EVENTS,          "",          Group::Read,   body::SMALL),
    row(GET,    "/v1/snapshots", "",                              Group::List,   body::SMALL),
    row(GET,    "/v1/snapshots/{artifact_id}", "",                Group::Read,   body::SMALL),
    row(DELETE, "/v1/snapshots/{artifact_id}", "",                Group::Delete, body::SMALL),
    row(GET,    "/v1/templates", "",                              Group::List,   body::SMALL),
    row(PUT,    TEMPLATE, "",                                     Group::Mutate, body::COMMIT),
    row(GET,    TEMPLATE, "",                                     Group::Read,   body::SMALL),
    row(DELETE, TEMPLATE, "",                                     Group::Delete, body::SMALL),
    row(GET,    "/v1/templates/{owner}/{name}/versions", "",      Group::List,   body::SMALL),
    row(POST,   "/v1/templates/{owner}/{name}/startup", "",       Group::Mutate, body::DOCUMENT),
    row(PUT,    DISTRIBUTION, "",                                 Group::Mutate, body::SMALL),
    row(GET,    DISTRIBUTION, "",                                 Group::Read,   body::SMALL),
    row(DELETE, DISTRIBUTION, "",                                 Group::Delete, body::SMALL),
    row(GET,    "/v1/warm-profiles", "",                          Group::List,   body::SMALL),
    row(PUT,    PROFILE, "",                                      Group::Mutate, body::DOCUMENT),
    row(GET,    PROFILE, "",                                      Group::Read,   body::SMALL),
    row(DELETE, PROFILE, "",                                      Group::Delete, body::SMALL),
    row(GET,    "/v1/network-policies", "",                       Group::List,   body::SMALL),
    row(PUT,    POLICY, "",                                       Group::Mutate, body::DOCUMENT),
    row(GET,    POLICY, "",                                       Group::Read,   body::SMALL),
    row(DELETE, POLICY, "",                                       Group::Delete, body::SMALL),
    row(POST,   "/v1/network-policies/{policy_id}/versions/{version}/revoke", "", Group::Mutate, body::SMALL),
    row(POST,   "/v1/toolkits", "",                               Group::Mutate, body::DOCUMENT),
    row(GET,    "/v1/toolkits", "",                               Group::List,   body::SMALL),
    row(GET,    TOOLKIT, "",                                      Group::Read,   body::SMALL),
    row(DELETE, TOOLKIT, "",                                      Group::Delete, body::SMALL),
    row(PUT,    "/v1/toolkits/{toolkit_id}/distribution", "",     Group::Mutate, body::SMALL),
];

/// The row of a request: its method, the path the router matched, and the path's last segment as
/// the handler reads it.
pub fn row_of(method: &Method, path: &str, last: &str) -> Option<&'static Row> {
    let verb = split_verb(last).map_or("", |(_, verb)| verb);
    PUBLIC
        .iter()
        .find(|row| {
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

/// The gate of the public routes: the tenant's token, its policy, its budget, and the body rules.
pub async fn tenant_gate(
    Axum(state): Axum<State>,
    path: MatchedPath,
    params: RawPathParams,
    mut request: Request,
    next: Next,
) -> Response {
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
    // The text the router decoded, as the handler reads it: a verb spelled with an escape draws
    // on the same budget.
    let last = match path.as_str() {
        SANDBOX => params.iter().next().map_or("", |(_, value)| value),
        _ => "",
    };
    let Some(row) = row_of(request.method(), path.as_str(), last) else {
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
    let mut response = next.run(request).await;
    insert_rate_headers(&mut response, decision.headers);
    match place {
        // A client that takes its answer slowly is still being served.
        Some(place) => response.map(|body| Body::new(Guarded::new(body, place))),
        None => response,
    }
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
    match state.auth.role(request.headers(), roles) {
        Ok(role) => {
            request.extensions_mut().insert(role);
            let_in(&state, &mut request, Holder::Services, body::DOCUMENT);
            next.run(request).await
        }
        Err(error) => {
            let mut response = internal_error(&error);
            close_unread(&mut response, body::sends(&request));
            response
        }
    }
}

/// The gate of the routes a node calls. It leaves the node its identity token proves.
pub async fn node_gate(Axum(state): Axum<State>, mut request: Request, next: Next) -> Response {
    match state.auth.node(request.headers()) {
        Ok(node) => {
            request.extensions_mut().insert(node);
            let_in(&state, &mut request, Holder::Nodes, body::COMMIT);
            next.run(request).await
        }
        Err(error) => {
            let mut response = internal_error(&error);
            close_unread(&mut response, body::sends(&request));
            response
        }
    }
}

#[cfg(test)]
#[path = "gate.test.rs"]
mod tests;
