//! A request's route and ticket, read before anything else.
//!
//! An HTTP/2 extended CONNECT stream (RFC 8441) is first turned into the HTTP/1.1 `GET` with
//! `Upgrade` it stands for: its `:protocol` names the upgrade.

use agentrun_error::DataPlaneCode;
use agentrun_http_server::{check_framing, check_segments};
use agentrun_identity::SandboxId;
use agentrun_ticket::{Access, CAP_QUERY};
use http::header::{AUTHORIZATION, CONNECTION, HeaderMap, UPGRADE};
use http::{Method, Request};

use crate::headers::CAPABILITY_HEADER;
use crate::refusal::{Refusal, RefusalReason};

/// The upgrade the agent and port routes take.
pub const VSOCK_UPGRADE: &str = "agentrun-vsock";

/// The upgrade the internal route relays.
pub const WEBSOCKET_UPGRADE: &str = "websocket";

/// What a request reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The guest agent's stream.
    Agent,
    /// A raw stream to a guest port.
    Port(u16),
    /// HTTP or WebSocket to a guest port, forwarded by the public ingress.
    Internal {
        /// The guest port.
        port: u16,
        /// The guest's path and query: what the public ingress forwarded and sealed.
        path_and_query: String,
    },
    /// A desktop guest's screen.
    Screen,
    /// A desktop guest's pointer.
    Pointer,
    /// The elements and keys of a desktop guest's applications.
    Accessibility,
}

impl Target {
    /// What the ticket must allow.
    pub fn access(&self) -> Access {
        match self {
            Target::Agent => Access::Agent,
            Target::Port(port) => Access::PortStream(*port),
            Target::Internal { port, .. } => Access::Ingress(*port),
            Target::Screen => Access::Screen,
            Target::Pointer => Access::Pointer,
            Target::Accessibility => Access::Accessibility,
        }
    }

    /// Whether the request carries its ticket in the capability header.
    pub fn is_internal(&self) -> bool {
        matches!(self, Target::Internal { .. })
    }

    /// Whether the request only looks at a desktop or points at it: it opens no session, and
    /// wakes nobody.
    pub fn only_looks_or_points(&self) -> bool {
        matches!(self, Target::Screen | Target::Pointer)
    }
}

/// A request's route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The sandbox ID as the route spells it, which forwarded metadata seals.
    pub sandbox_text: String,
    /// What the request reaches.
    pub target: Target,
    /// The upgrade the request asks for, lower-case.
    pub upgrade: Option<String>,
    /// The method, `GET` for an extended CONNECT.
    pub method: Method,
}

impl Parsed {
    /// The path of a request to a guest's port, without its query; empty for another target.
    pub(crate) fn guest_path(&self) -> &str {
        match &self.target {
            Target::Internal { path_and_query, .. } => {
                path_and_query.split('?').next().unwrap_or_default()
            }
            _ => "",
        }
    }
}

/// The upgrade a request asks for: an HTTP/1.1 `GET` with `Connection: upgrade` and
/// `Upgrade`, or an HTTP/2 extended CONNECT's `:protocol`.
pub fn upgrade_of<B>(request: &Request<B>) -> Option<String> {
    if request.method() == Method::CONNECT {
        return request
            .extensions()
            .get::<hyper::ext::Protocol>()
            .map(|protocol| protocol.as_str().to_ascii_lowercase());
    }
    let connection_upgrade = request
        .headers()
        .get_all(CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case("upgrade"));
    if !connection_upgrade {
        return None;
    }
    request
        .headers()
        .get(UPGRADE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase())
}

/// Reads a request's route, refusing a malformed one with `400 invalid_ingress_request`.
pub fn parse<B>(request: &Request<B>) -> Result<Parsed, Refusal> {
    // The public ingress checks these too. This is the last server before the guest, whoever sends.
    check_framing(request.version(), request.headers()).map_err(Refusal::invalid)?;
    let upgrade = upgrade_of(request);
    let method = if request.method() == Method::CONNECT {
        if upgrade.is_none() {
            return Err(Refusal::invalid("a CONNECT without a protocol"));
        }
        Method::GET
    } else {
        request.method().clone()
    };
    let path = request.uri().path();
    let malformed = || Refusal::invalid("no such data-plane route");
    let (sandbox_text, target) = if let Some(rest) = path.strip_prefix("/v1/sandboxes/") {
        let mut parts = rest.split('/');
        let id = parts.next().ok_or_else(malformed)?;
        let target = match (parts.next(), parts.next(), parts.next()) {
            (Some("agent"), None, None) => Target::Agent,
            (Some("ports"), Some(port), None) => Target::Port(port_of(port)?),
            (Some("screen"), None, None) => Target::Screen,
            (Some("pointer"), None, None) => Target::Pointer,
            (Some("accessibility"), None, None) => Target::Accessibility,
            _ => return Err(malformed()),
        };
        (id, target)
    } else if let Some(rest) = path.strip_prefix("/internal/v1/ingress/") {
        let mut parts = rest.splitn(3, '/');
        let id = parts.next().ok_or_else(malformed)?;
        let port = port_of(parts.next().ok_or_else(malformed)?)?;
        let mut path_and_query = String::with_capacity(rest.len());
        path_and_query.push('/');
        path_and_query.push_str(parts.next().unwrap_or_default());
        check_segments(&path_and_query).map_err(Refusal::invalid)?;
        if let Some(query) = request.uri().query() {
            if query.split('&').any(names_ticket) {
                return Err(Refusal::invalid(
                    "a forwarded query still has the ticket of its client",
                ));
            }
            path_and_query.push('?');
            path_and_query.push_str(query);
        }
        (
            id,
            Target::Internal {
                port,
                path_and_query,
            },
        )
    } else {
        return Err(malformed());
    };
    let sandbox_id = SandboxId::parse(sandbox_text)
        .map_err(|_| Refusal::invalid("the sandbox ID is malformed"))?;

    match &target {
        Target::Agent | Target::Port(_) => {
            if method != Method::GET || upgrade.as_deref() != Some(VSOCK_UPGRADE) {
                return Err(Refusal::invalid(
                    "the stream routes take a GET with Upgrade: agentrun-vsock",
                ));
            }
        }
        Target::Screen => {
            if method != Method::GET || upgrade.is_some() {
                return Err(Refusal::invalid("the screen route takes a plain GET"));
            }
        }
        Target::Pointer | Target::Accessibility => {
            if method != Method::POST || upgrade.is_some() {
                return Err(Refusal::invalid(
                    "the pointer and accessibility routes take a plain POST",
                ));
            }
        }
        Target::Internal { .. } => {
            if upgrade
                .as_deref()
                .is_some_and(|protocol| protocol != WEBSOCKET_UPGRADE)
            {
                return Err(Refusal::invalid(
                    "the forwarded route upgrades to WebSocket only",
                ));
            }
        }
    }
    Ok(Parsed {
        sandbox_id,
        sandbox_text: sandbox_text.to_owned(),
        target,
        upgrade,
        method,
    })
}

/// Whether a piece of a query is the ticket that a client may give there, which the guest never
/// sees.
fn names_ticket(piece: &str) -> bool {
    piece.split('=').next() == Some(CAP_QUERY)
}

fn port_of(text: &str) -> Result<u16, Refusal> {
    let valid = !text.is_empty()
        && text.len() <= 5
        && text.bytes().all(|b| b.is_ascii_digit())
        && !text.starts_with('0');
    valid
        .then(|| text.parse::<u16>().ok())
        .flatten()
        .ok_or_else(|| Refusal::invalid("a port is 1 to 65535"))
}

/// The ticket of a request: `Authorization: Bearer` on the node's own routes, the capability
/// header on the forwarded route. A second `Authorization` is malformed; none is no ticket.
pub fn ticket<'a>(headers: &'a HeaderMap, target: &Target) -> Result<&'a str, Refusal> {
    let authorizations = headers.get_all(AUTHORIZATION).iter().count();
    if authorizations > 1 {
        return Err(Refusal::invalid(
            "a request carries one Authorization at most",
        ));
    }
    let no_ticket = || {
        Refusal::code(
            DataPlaneCode::InvalidCapability,
            RefusalReason::Request,
            "the request carries no ticket",
        )
    };
    if target.is_internal() {
        let mut values = headers.get_all(CAPABILITY_HEADER).iter();
        let value = values.next().ok_or_else(no_ticket)?;
        if values.next().is_some() {
            return Err(Refusal::invalid("a request carries one capability header"));
        }
        return value.to_str().map_err(|_| no_ticket());
    }
    let value = headers.get(AUTHORIZATION).ok_or_else(no_ticket)?;
    let text = value.to_str().map_err(|_| no_ticket())?;
    let (scheme, token) = text.split_once(' ').ok_or_else(no_ticket)?;
    if !scheme.eq_ignore_ascii_case("bearer") || token.trim().is_empty() {
        return Err(no_ticket());
    }
    Ok(token.trim())
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;
