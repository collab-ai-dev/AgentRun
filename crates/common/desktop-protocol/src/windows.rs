//! The Windows desktop helper's requests and answers, and the diagnostics a Windows guest collects.

use std::num::NonZeroU16;

use serde::{Deserialize, Serialize};

use crate::bounds::MAX_HELPER_ANSWER_BYTES;
use crate::codec::{self, Bounded, required};
use crate::error::Result;
use crate::grant::{CertificatePin, DesktopGrant, GrantId};

/// A request to the one-shot Windows desktop helper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum DesktopRequest {
    /// Opens the grant's desktop, or retries an open of the same grant.
    Open {
        /// The grant the client saved before it asked.
        grant: DesktopGrant,
    },
    /// Reads the grant's desktop without changing it.
    Inspect {
        /// The grant.
        grant_id: GrantId,
    },
    /// Closes the grant's desktop; idempotent.
    Close {
        /// The grant.
        grant_id: GrantId,
    },
    /// Revokes the grant a clone captured: disables the account, disconnects the copied transport,
    /// deletes the copied certificate and key.
    Fork {
        /// The clone's sandbox.
        sandbox_id: String,
    },
}

impl DesktopRequest {
    /// The grant the request names, if it names one.
    pub fn grant_id(&self) -> Option<&GrantId> {
        match self {
            DesktopRequest::Open { grant } => Some(&grant.grant_id),
            DesktopRequest::Inspect { grant_id } | DesktopRequest::Close { grant_id } => {
                Some(grant_id)
            }
            DesktopRequest::Fork { .. } => None,
        }
    }
}

impl Bounded for DesktopRequest {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

/// The state of a Windows desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopState {
    /// The grant's desktop is open: its account and listener are set up.
    Ready,
    /// The grant's desktop is closed; the grant cannot open again.
    Closed,
    /// No grant owns the desktop: a fork revoked the captured one.
    Unclaimed,
}

/// The Windows helper's answer: the RDP login, its port in the guest, and the SHA-256 of the
/// guest's TLS certificate, which clients and the gateway pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateDescriptor {
    /// The grant the desktop belongs to.
    pub grant_id: GrantId,
    /// The local account's name.
    pub username: String,
    /// The desktop's state.
    pub state: DesktopState,
    /// The RDP port in the guest.
    pub port: NonZeroU16,
    /// The listener certificate's SHA-256, where a listener runs.
    #[serde(deserialize_with = "required")]
    pub certificate_sha256: Option<CertificatePin>,
}

/// The name the contract gives the certificate descriptor.
pub type DesktopDescriptor = CertificateDescriptor;

impl Bounded for CertificateDescriptor {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

/// One section of the Windows diagnostics: the bounded output of one event source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowsDiagnosticSection {
    /// The source.
    pub name: String,
    /// What it printed, cut to its bound.
    pub output: String,
    /// Why it failed, if it did.
    #[serde(deserialize_with = "required")]
    pub error: Option<String>,
    /// Whether the output was cut.
    pub truncated: bool,
}

/// The diagnostics of a Windows desktop: terminal service, login, profile, application and system
/// events, collected through authenticated exec.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowsDiagnostics {
    /// The format's version.
    pub version: u32,
    /// When they were collected, as UTC text.
    pub collected_utc: String,
    /// The sections, in collection order.
    pub sections: Vec<WindowsDiagnosticSection>,
}

impl Bounded for WindowsDiagnostics {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

impl WindowsDiagnostics {
    /// Decodes diagnostics of at most the bound of a helper's answer.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        codec::decode("the Windows diagnostics", bytes, MAX_HELPER_ANSWER_BYTES)
    }

    /// Encodes the diagnostics.
    pub fn encode(&self) -> Result<Vec<u8>> {
        codec::encode("the Windows diagnostics", self, MAX_HELPER_ANSWER_BYTES)
    }
}

#[cfg(test)]
#[path = "windows.test.rs"]
mod tests;
