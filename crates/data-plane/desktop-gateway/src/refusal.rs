//! Why a session is refused before its relay: fixed categories for logs and metrics, and the
//! RDCleanPath error each answers the browser with.

use agentrun_desktop_protocol::{
    CleanPathError, TARGET_UNREACHABLE_ERROR, TLS_ALERT_BAD_CERTIFICATE, TLS_ALERT_DECRYPT_ERROR,
    TLS_ALERT_HANDSHAKE_FAILURE, TLS_HANDSHAKE_FAILED_ERROR,
};
use agentrun_metrics::LabelSet;

/// Why a session was refused. Each is a fixed category: a log line names it, never a credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum Refusal {
    /// Every place of the replica is taken, or it is stopping.
    Admission,
    /// The sandbox has as many sessions here as one may have.
    SandboxSessions,
    /// The request's `Origin` is not the configured browser origin.
    Origin,
    /// No first frame, or one that is not a valid RDCleanPath request.
    FirstFrame,
    /// The browser left before its session was ready.
    BrowserLeft,
    /// The first frame names another destination than the desktop's RDP port.
    Destination,
    /// The access is not valid: its JSON, its sandbox ID or its ticket's shape.
    Access,
    /// The access names an owner endpoint that the operator did not allow.
    OwnerEndpoint,
    /// The owner refused to open the guest port: the ticket, the sandbox or its state.
    Owner,
    /// The owner could not be reached.
    OwnerUnreachable,
    /// A handshake step outlived its deadline.
    Timeout,
    /// The browser's X.224 request does not ask for network-level authentication.
    X224Request,
    /// The guest did not select network-level authentication, or refused the negotiation.
    X224Response,
    /// The guest's stream failed or overran the handshake bound.
    Guest,
    /// The guest's certificate is not the pinned one: a close or a fork revoked the grant.
    CertificatePin,
    /// A TLS handshake signature did not verify.
    TlsSignature,
    /// The guest's TLS failed otherwise.
    Tls,
}

impl Refusal {
    /// The category's name, as logs and metrics write it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Refusal::Admission => "admission",
            Refusal::SandboxSessions => "sandbox_sessions",
            Refusal::Origin => "origin",
            Refusal::FirstFrame => "first_frame",
            Refusal::BrowserLeft => "browser_left",
            Refusal::Destination => "destination",
            Refusal::Access => "access",
            Refusal::OwnerEndpoint => "owner_endpoint",
            Refusal::Owner => "owner",
            Refusal::OwnerUnreachable => "owner_unreachable",
            Refusal::Timeout => "timeout",
            Refusal::X224Request => "x224_request",
            Refusal::X224Response => "x224_response",
            Refusal::Guest => "guest",
            Refusal::CertificatePin => "certificate_pin",
            Refusal::TlsSignature => "tls_signature",
            Refusal::Tls => "tls",
        }
    }

    /// The RDCleanPath error the browser receives. `owner_status` is the status of the owner's
    /// refusal, which a refusal by the owner passes on. A refusal with a standard RDCleanPath
    /// reason (the target unreachable, the target's TLS handshake failed) carries it with the
    /// detail a client that predates the reason reads. A guest's X.224 confirm that refused the
    /// negotiation travels beside [`Refusal::X224Response`]'s error instead, where there is one.
    pub const fn answer(self, owner_status: Option<u16>) -> CleanPathError {
        match self {
            Refusal::Admission => CleanPathError::http(503),
            Refusal::SandboxSessions => CleanPathError::http(429),
            Refusal::Origin | Refusal::OwnerEndpoint => CleanPathError::http(403),
            Refusal::FirstFrame | Refusal::BrowserLeft | Refusal::Destination | Refusal::Access => {
                CleanPathError::http(400)
            }
            Refusal::Owner => match owner_status {
                Some(status) => CleanPathError::http(status),
                None => CleanPathError::http(502),
            },
            Refusal::OwnerUnreachable => {
                CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR)
            }
            Refusal::Guest => CleanPathError::http(502),
            Refusal::Timeout => CleanPathError::http(504),
            Refusal::X224Request | Refusal::X224Response => CleanPathError::negotiation(),
            Refusal::CertificatePin => tls_failed(TLS_ALERT_BAD_CERTIFICATE),
            Refusal::TlsSignature => tls_failed(TLS_ALERT_DECRYPT_ERROR),
            Refusal::Tls => tls_failed(TLS_ALERT_HANDSHAKE_FAILURE),
        }
    }
}

/// The guest's TLS handshake failed with `alert`.
const fn tls_failed(alert: u8) -> CleanPathError {
    CleanPathError::tls(alert).with_code(TLS_HANDSHAKE_FAILED_ERROR)
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
