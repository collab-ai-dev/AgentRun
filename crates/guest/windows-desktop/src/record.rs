//! The ownership record a desktop's helper publishes before it changes the account or the
//! listener: the grant that owns the desktop (its password's digest, never the password), the
//! desktop's state, the listener certificate's pin, and the bounded history of revoked grants.

use agentrun_desktop_protocol::bounds::MAX_REVOKED_GRANTS;
use agentrun_desktop_protocol::{CertificatePin, DesktopPassword, GrantId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The record's format.
pub const RECORD_VERSION: u32 = 1;

/// The one local account a desktop's grants own in turn.
pub const DESKTOP_ACCOUNT: &str = "agentrun-desktop";

/// A desktop's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordState {
    /// Only the exact grant can retry; another grant cannot take its account.
    Preparing,
    /// A retry keeps the credentials and checks that the listener still answers.
    Ready,
    /// New opens fail; a close retries the native cleanup.
    Closing,
    /// A close is idempotent; the grant cannot open again.
    Closed,
    /// A clone revoked the grant it captured; a child grant reuses the account.
    Unclaimed,
}

/// The ownership record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipRecord {
    /// The record's format.
    pub version: u32,
    /// The grant that owns the desktop, or owned it last.
    pub grant_id: GrantId,
    /// The sandbox it belongs to.
    pub sandbox_id: String,
    /// The local account.
    pub username: String,
    /// The SHA-256 of the grant's password, in lowercase hex.
    pub password_sha256: String,
    /// The desktop's state.
    pub state: RecordState,
    /// The listener certificate's SHA-256, which clients pin.
    pub certificate_sha256: Option<CertificatePin>,
    /// The captured grant whose account this one claims, until the desktop is ready. A setup that
    /// fails keeps that account, with the programs that run in it.
    pub captured_from: Option<GrantId>,
    /// The grants revoked, never evicted; a clone begins with the one it captured.
    pub revoked: Vec<GrantId>,
}

/// The lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// What the account of `grant` carries as its comment: whose it is.
pub fn owner_mark(grant: &GrantId) -> String {
    format!("AgentRun desktop {grant}")
}

/// The digest a record keeps of a password.
pub fn password_digest(password: &DesktopPassword) -> String {
    hex(&Sha256::digest(password.expose().as_bytes()))
}

impl OwnershipRecord {
    /// Whether `grant` was revoked.
    pub fn revoked(&self, grant: &GrantId) -> bool {
        self.revoked.contains(grant)
    }

    /// Puts the owning grant in the revocation history: `false` when the history is full.
    pub fn revoke_owner(&mut self) -> bool {
        if self.revoked.contains(&self.grant_id) {
            return true;
        }
        if self.revoked.len() >= MAX_REVOKED_GRANTS {
            return false;
        }
        self.revoked.push(self.grant_id.clone());
        true
    }
}

#[cfg(test)]
#[path = "record.test.rs"]
pub(crate) mod tests;
