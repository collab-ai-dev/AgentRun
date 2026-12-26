//! `TicketIssue`: the API server signs every data-plane ticket of a managed cell. Issuing reads no
//! owner and no store: it checks the caller's tenant against the sandbox ID and signs.

use std::sync::Arc;

use agentrun_api::models::{
    ConnectTicket, IngressTicket, IngressTicketRequest, PortTicket, PortTicketRequest,
};
use agentrun_error::PublicCode;
use agentrun_identity::{SandboxId, TenantId};
use agentrun_ticket::{IssuedTicket, IssuerKey, KeyId, KeySet, TTL_MAX_SECS, TicketIssuer};
use arc_swap::ArcSwap;

use crate::audit;
use crate::clock::Clock;
use crate::error::{ApiError, Result};

/// The issuer of a replica's tickets.
#[derive(Debug)]
pub struct TicketIssue {
    /// What signs; a reload may replace it.
    issuer: ArcSwap<TicketIssuer>,
    ingress_endpoint: String,
    browser: Option<BrowserOrigin>,
    port_tickets: bool,
    clock: Arc<dyn Clock>,
}

/// Where the public ingress serves each port of a sandbox on a host of its own: the scheme before
/// that host, and the domain and port after it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BrowserOrigin {
    scheme: String,
    after: String,
}

impl BrowserOrigin {
    /// Below `domain`, with the scheme and the port of the origin `endpoint`.
    fn new(endpoint: &str, domain: &str) -> Self {
        let (scheme, rest) = endpoint.split_once("://").unwrap_or(("https", endpoint));
        let authority = rest.split('/').next().unwrap_or_default();
        let port = authority
            .rsplit_once(':')
            .map(|(_, port)| port)
            .filter(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
            .map_or_else(String::new, |port| format!(":{port}"));
        BrowserOrigin {
            scheme: scheme.to_owned(),
            after: format!("{domain}{port}"),
        }
    }
}

/// A connect ticket a create or a take answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstTicket {
    /// The token.
    pub token: String,
    /// Its end, Unix milliseconds.
    pub expires_at_ms: u64,
}

/// Notes `ticket`, which opens `port` or each port of `sandbox`, for the audit: when it ends.
fn noted(
    sandbox: SandboxId,
    profile: &'static str,
    port: Option<u16>,
    ticket: &IssuedTicket,
) -> u64 {
    let expires_at_ms = expires_ms(ticket);
    audit::issued(|| audit::Issued {
        sandbox: sandbox.to_string(),
        profile,
        port,
        expires_at_ms,
    });
    expires_at_ms
}

fn expires_ms(ticket: &IssuedTicket) -> u64 {
    u64::try_from(ticket.expires_at())
        .unwrap_or(0)
        .saturating_mul(1_000)
}

/// Refuses a sandbox of another tenant: as absent, never as forbidden.
pub fn check_tenant(caller: TenantId, sandbox: &SandboxId) -> Result<()> {
    if sandbox.tenant() != caller {
        return Err(ApiError::refused(PublicCode::NotFound, "no such sandbox"));
    }
    Ok(())
}

/// The issuer of a seed file's text under `key_id`, whose `connect` tickets live
/// `connect_ttl_secs`.
pub fn issuer_of(key_id: &str, seed_text: &str, connect_ttl_secs: u32) -> Result<TicketIssuer> {
    let refused = |source| ApiError::TicketKey {
        source,
        location: snafu::location!(),
    };
    TicketIssuer::from_seed_text(KeyId::parse(key_id).map_err(refused)?, seed_text)
        .map_err(refused)?
        .with_connect_ttl_secs(connect_ttl_secs)
        .map_err(|error| ApiError::config(error.to_string()))
}

/// Refuses a signing key whose public half is not among `verifiers`, where the configuration lists
/// what the verifiers hold: they would refuse every ticket it signs.
pub fn check_listed(key: &IssuerKey, verifiers: Option<&KeySet>) -> Result<()> {
    match verifiers {
        Some(listed) if !listed.lists(key) => Err(ApiError::config(format!(
            "ticket.verifier_keys does not list the public half of the signing key {}: {}",
            key.kid().as_str(),
            key.public_key_text(),
        ))),
        _ => Ok(()),
    }
}

impl TicketIssue {
    /// An issuer of `seed_text` (the seed file's text) under `key_id`, whose `connect` tickets live
    /// `connect_ttl_secs`, naming the public ingress at `ingress_endpoint`.
    pub fn new(
        key_id: &str,
        seed_text: &str,
        connect_ttl_secs: u32,
        ingress_endpoint: &str,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        Ok(TicketIssue {
            issuer: ArcSwap::from_pointee(issuer_of(key_id, seed_text, connect_ttl_secs)?),
            ingress_endpoint: ingress_endpoint.trim_end_matches('/').to_owned(),
            browser: None,
            port_tickets: false,
            clock,
        })
    }

    /// Names ingress URLs by a host below `domain`, where the public ingress serves browsers.
    #[must_use]
    pub fn with_browser_domain(mut self, domain: Option<&str>) -> Self {
        self.browser = domain.map(|domain| BrowserOrigin::new(&self.ingress_endpoint, domain));
        self
    }

    /// Issues `port` tickets where `enabled`: a node of an older build refuses their profile.
    #[must_use]
    pub fn with_port_tickets(mut self, enabled: bool) -> Self {
        self.port_tickets = enabled;
        self
    }

    fn now_secs(&self) -> i64 {
        i64::try_from(self.clock.unix_ms() / 1_000).unwrap_or(i64::MAX)
    }

    /// The public half verifiers must list.
    pub fn issuer_key(&self) -> IssuerKey {
        self.issuer.load().issuer_key()
    }

    /// An issuer of `seed_text` under `key_id`, ready for [`install`](Self::install). Another seed
    /// under the ID that signs now is refused: the verifiers hold one public half under each ID.
    pub fn another(&self, key_id: &str, seed_text: &str) -> Result<TicketIssuer> {
        let running = self.issuer.load();
        let next = issuer_of(key_id, seed_text, running.connect_ttl_secs())?;
        if next.kid() == running.kid() && next.issuer_key() != running.issuer_key() {
            return Err(ApiError::config(format!(
                "ticket.signing_seed_file holds another seed under the key ID {key_id}: a new key \
                 needs a new ticket.signing_key_id, which every verifier lists first"
            )));
        }
        Ok(next)
    }

    /// Signs with `issuer` from here on. Tickets signed before stay good for as long as the
    /// verifiers list their key.
    pub fn install(&self, issuer: TicketIssuer) {
        if self.issuer.load().kid() != issuer.kid() {
            tracing::info!(
                key = issuer.kid().as_str(),
                "tickets are signed with another key"
            );
        }
        self.issuer.store(Arc::new(issuer));
    }

    /// The first `connect` ticket of a sandbox a create or a take of `caller` made.
    pub fn first(&self, caller: TenantId, sandbox: SandboxId) -> Result<FirstTicket> {
        check_tenant(caller, &sandbox)?;
        let ticket = self.issuer.load().issue_connect(sandbox, self.now_secs());
        Ok(FirstTicket {
            expires_at_ms: noted(sandbox, "connect", None, &ticket),
            token: ticket.into_token(),
        })
    }

    /// `POST /v1/sandboxes/{id}/connect`: a renewed `connect` ticket; it names no endpoint.
    pub fn connect(&self, caller: TenantId, sandbox: SandboxId) -> Result<ConnectTicket> {
        check_tenant(caller, &sandbox)?;
        let ticket = self.issuer.load().issue_connect(sandbox, self.now_secs());
        Ok(ConnectTicket {
            sandbox_id: sandbox.to_string(),
            expires_at_ms: noted(sandbox, "connect", None, &ticket),
            ticket: ticket.into_token(),
        })
    }

    /// `POST /v1/sandboxes/{id}/ingress`: an `ingress` ticket for one port and the public ingress
    /// URL that carries it.
    pub fn ingress(
        &self,
        caller: TenantId,
        sandbox: SandboxId,
        request: &IngressTicketRequest,
    ) -> Result<IngressTicket> {
        check_tenant(caller, &sandbox)?;
        let port = u16::try_from(request.port)
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| {
                ApiError::refused(PublicCode::InvalidRequest, "port is not 1 to 65535")
            })?;
        let ttl = match request.ttl_secs {
            None => None,
            Some(ttl) => Some(
                u32::try_from(ttl)
                    .ok()
                    .filter(|t| (1..=TTL_MAX_SECS).contains(t))
                    .ok_or_else(|| {
                        ApiError::refused(PublicCode::InvalidRequest, "ttl_secs is not 1 to 86400")
                    })?,
            ),
        };
        let ticket = self
            .issuer
            .load()
            .issue_ingress(sandbox, port, ttl, self.now_secs())
            .map_err(|error| ApiError::refused(PublicCode::InvalidRequest, error.to_string()))?;
        let expires_at_ms = noted(sandbox, "ingress", Some(port), &ticket);
        let token = ticket.into_token();
        let url = match &self.browser {
            Some(BrowserOrigin { scheme, after }) => {
                format!("{scheme}://{port}-{sandbox}.{after}/?cap={token}")
            }
            None => format!(
                "{}/sandbox/{sandbox}/{port}/?cap={token}",
                self.ingress_endpoint
            ),
        };
        Ok(IngressTicket {
            url,
            ticket: token,
            expires_at_ms,
        })
    }

    /// `POST /v1/sandboxes/{id}/ports/{port}/ticket`: a ticket for a raw stream to one port.
    pub fn port(
        &self,
        caller: TenantId,
        sandbox: SandboxId,
        port: u16,
        request: &PortTicketRequest,
    ) -> Result<PortTicket> {
        check_tenant(caller, &sandbox)?;
        if !self.port_tickets {
            return Err(ApiError::refused(
                PublicCode::UnsupportedCombination,
                "this cell does not issue port tickets yet",
            ));
        }
        let ttl = request
            .ttl_secs
            .map(|secs| u32::try_from(secs).unwrap_or(u32::MAX));
        let ticket = self
            .issuer
            .load()
            .issue_port(sandbox, port, ttl, self.now_secs())
            .map_err(|error| ApiError::refused(PublicCode::InvalidRequest, error.to_string()))?;
        Ok(PortTicket {
            sandbox_id: sandbox.to_string(),
            port: u32::from(port),
            expires_at_ms: noted(sandbox, "port", Some(port), &ticket),
            ticket: ticket.into_token(),
        })
    }
}

#[cfg(test)]
#[path = "tickets.test.rs"]
mod tests;
