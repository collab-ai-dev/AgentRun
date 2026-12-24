//! The port capability: what a first frame's access becomes once the gateway checked it, and the
//! owner endpoints it may name.

use std::collections::HashSet;
use std::fmt;

use agentrun_desktop_protocol::{CertificatePin, DesktopProxyAccess, Secret};
use agentrun_sdk::{Endpoint, SandboxId};
use snafu::ensure;

use crate::error::{Result, SettingSnafu};
use crate::refusal::Refusal;

/// The owner endpoints the operator configured: the only data-plane endpoints a browser may name.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct OwnerEndpoints(HashSet<Endpoint>);

impl OwnerEndpoints {
    /// Checks the configured list: at least one endpoint, each an `http` or `https` base URL.
    pub fn parse<S: AsRef<str>>(texts: &[S]) -> Result<Self> {
        ensure!(
            !texts.is_empty(),
            SettingSnafu {
                key: "owner_endpoints",
                reason: "it names no endpoint",
            }
        );
        let mut endpoints = HashSet::with_capacity(texts.len());
        for text in texts {
            let endpoint = Endpoint::parse(text.as_ref()).map_err(|error| {
                SettingSnafu {
                    key: "owner_endpoints",
                    reason: error.to_string(),
                }
                .build()
            })?;
            endpoints.insert(endpoint);
        }
        Ok(OwnerEndpoints(endpoints))
    }

    /// The configured endpoint `text` names, if it names one.
    pub fn find(&self, text: &str) -> Option<&Endpoint> {
        let endpoint = Endpoint::parse(text).ok()?;
        self.0.get(&endpoint)
    }

    /// How many endpoints there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<Endpoint> for OwnerEndpoints {
    fn from_iter<I: IntoIterator<Item = Endpoint>>(endpoints: I) -> Self {
        OwnerEndpoints(endpoints.into_iter().collect())
    }
}

impl fmt::Debug for OwnerEndpoints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.iter()).finish()
    }
}

/// The longest connect ticket the gateway forwards.
pub const MAX_TICKET_BYTES: usize = 8 << 10;

/// What the ticket starts with.
const TICKET_PREFIX: &str = "atk1.";

/// The right to open one guest's RDP port through its owner: the sandbox, a configured owner
/// endpoint, the connect ticket the owner verifies, and the pin of the guest's listener.
#[derive(Clone)]
pub struct PortCapability {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// Its owner's data-plane endpoint, one of the configured ones.
    pub endpoint: Endpoint,
    /// The connect ticket; a secret, never logged.
    pub ticket: Secret,
    /// The guest listener certificate's SHA-256.
    pub pin: CertificatePin,
}

impl fmt::Debug for PortCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PortCapability")
            .field("sandbox_id", &self.sandbox_id)
            .field("endpoint", &self.endpoint)
            .field("ticket", &self.ticket)
            .field("pin", &self.pin)
            .finish()
    }
}

impl PortCapability {
    /// Checks a first frame's access: a sandbox ID, one of the configured owner endpoints, and a
    /// ticket of the ticket's shape. The ticket itself is the owner's to verify.
    pub fn admit(
        access: DesktopProxyAccess,
        owners: &OwnerEndpoints,
    ) -> std::result::Result<Self, Refusal> {
        let sandbox_id = SandboxId::parse(&access.sandbox_id).map_err(|_| Refusal::Access)?;
        let endpoint = owners
            .find(&access.data_plane_endpoint)
            .cloned()
            .ok_or(Refusal::OwnerEndpoint)?;
        let ticket = access.connect_ticket.expose();
        let shaped = ticket.len() <= MAX_TICKET_BYTES
            && ticket.len() > TICKET_PREFIX.len()
            && ticket.starts_with(TICKET_PREFIX)
            && ticket.bytes().all(|b| b.is_ascii_graphic());
        if !shaped {
            return Err(Refusal::Access);
        }
        Ok(PortCapability {
            sandbox_id,
            endpoint,
            ticket: access.connect_ticket.clone(),
            pin: access.certificate_sha256,
        })
    }
}

#[cfg(test)]
#[path = "capability.test.rs"]
mod tests;
