//! The routes the facade serves, each with its method, path and native rate group. Every other route of
//! the E2B client answers `501`.

use agentrun_identity::SandboxId;

use crate::backend::RateGroup;

/// A route the facade serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum E2bRoute {
    /// `POST /sandboxes`.
    Create,
    /// `POST /v2/sandboxes`: a create of a later release of the SDK.
    CreateV2,
    /// `GET /v2/sandboxes`.
    List,
    /// `GET /sandboxes/{sandboxID}`.
    Get,
    /// `DELETE /sandboxes/{sandboxID}`.
    Kill,
    /// `POST /sandboxes/{sandboxID}/pause`.
    Pause,
    /// `POST /sandboxes/{sandboxID}/connect`.
    Connect,
    /// `POST /v2/sandboxes/{sandboxID}/connect`: a connect of a later release of the SDK.
    ConnectV2,
    /// `POST /sandboxes/{sandboxID}/timeout`.
    SetTimeout,
    /// `GET /sandboxes/{sandboxID}/metrics`.
    Metrics,
}

impl E2bRoute {
    /// Every served route.
    pub const ALL: [E2bRoute; 10] = [
        E2bRoute::Create,
        E2bRoute::CreateV2,
        E2bRoute::List,
        E2bRoute::Get,
        E2bRoute::Kill,
        E2bRoute::Pause,
        E2bRoute::Connect,
        E2bRoute::ConnectV2,
        E2bRoute::SetTimeout,
        E2bRoute::Metrics,
    ];

    /// The route's HTTP method.
    pub const fn method(self) -> &'static str {
        match self {
            E2bRoute::Create
            | E2bRoute::CreateV2
            | E2bRoute::Pause
            | E2bRoute::Connect
            | E2bRoute::ConnectV2
            | E2bRoute::SetTimeout => "POST",
            E2bRoute::List | E2bRoute::Get | E2bRoute::Metrics => "GET",
            E2bRoute::Kill => "DELETE",
        }
    }

    /// The route's path below the facade's prefix, with `{sandboxID}` for the sandbox.
    pub const fn path(self) -> &'static str {
        match self {
            E2bRoute::Create => "/sandboxes",
            E2bRoute::CreateV2 | E2bRoute::List => "/v2/sandboxes",
            E2bRoute::Get | E2bRoute::Kill => "/sandboxes/{sandboxID}",
            E2bRoute::Pause => "/sandboxes/{sandboxID}/pause",
            E2bRoute::Connect => "/sandboxes/{sandboxID}/connect",
            E2bRoute::ConnectV2 => "/v2/sandboxes/{sandboxID}/connect",
            E2bRoute::SetTimeout => "/sandboxes/{sandboxID}/timeout",
            E2bRoute::Metrics => "/sandboxes/{sandboxID}/metrics",
        }
    }

    /// The document's operation ID of the route.
    pub const fn operation_id(self) -> &'static str {
        match self {
            E2bRoute::Create => "createSandbox",
            E2bRoute::CreateV2 => "createSandboxV2",
            E2bRoute::List => "listSandboxes",
            E2bRoute::Get => "getSandbox",
            E2bRoute::Kill => "killSandbox",
            E2bRoute::Pause => "pauseSandbox",
            E2bRoute::Connect => "connectSandbox",
            E2bRoute::ConnectV2 => "connectSandboxV2",
            E2bRoute::SetTimeout => "setSandboxTimeout",
            E2bRoute::Metrics => "getSandboxMetrics",
        }
    }

    /// The native rate group of a call of this route; a pause's budget is the sandbox's, so it needs the
    /// sandbox. `None` for a pause without a sandbox.
    pub const fn rate_group(self, sandbox: Option<SandboxId>) -> Option<RateGroup> {
        Some(match self {
            E2bRoute::Create | E2bRoute::CreateV2 => RateGroup::Create,
            E2bRoute::List => RateGroup::List,
            E2bRoute::Get | E2bRoute::Metrics => RateGroup::Read,
            E2bRoute::Kill => RateGroup::Delete,
            E2bRoute::Pause => match sandbox {
                Some(sandbox) => RateGroup::Pause(sandbox),
                None => return None,
            },
            E2bRoute::Connect | E2bRoute::ConnectV2 => RateGroup::Ticket,
            E2bRoute::SetTimeout => RateGroup::Mutate,
        })
    }

    /// Whether the route names a sandbox.
    pub const fn names_sandbox(self) -> bool {
        !matches!(self, E2bRoute::Create | E2bRoute::CreateV2 | E2bRoute::List)
    }
}

#[cfg(test)]
#[path = "route.test.rs"]
mod tests;
