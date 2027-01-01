//! The desktop protocol: the typed frames between the browser, the desktop gateway, the network
//! process and the desktop helpers, with their bounds. Every decoder checks its frame's size
//! before it parses, refuses an unknown or duplicate field, and checks the frame's bounds after;
//! every encoder checks the same bounds before it writes.
//!
//! - **Grants** ([`DesktopGrant`], [`GrantId`], [`DesktopPassword`]): the desktop login a client
//!   saves before it asks for setup; and the certificate pin ([`CertificatePin`]) every client
//!   checks before it sends a credential.
//! - **Helpers** ([`HelperRequest`], [`HelperAnswer`], [`HelperExit`]): one bounded request on a
//!   one-shot helper's standard input (8,192 bytes), one answer on its standard output (8 MiB),
//!   and an exit status that says whether to retry. The Windows helper takes a
//!   [`DesktopRequest`] and answers a [`CertificateDescriptor`]; the macOS helper takes an
//!   [`AccessibilityRequest`] and answers an [`AccessibilityAnswer`].
//! - **The Windows diagnostics** ([`WindowsDiagnostics`]): the probes, the command that runs them, and
//!   the twelve bounded sections they answer.
//! - **The pointer route** ([`PointerRequest`]): 1 to 32 actions at display pixels.
//! - **The gateway** ([`BrowserOrigin`], [`DesktopProxyAccess`], [`BrowserDesktop`], [`CleanPathRequest`],
//!   [`CleanPathAnswer`], [`GatewayClose`]): the page's launch data, the browser's first frame
//!   (one RDCleanPath PDU of at most 16 KiB), the gateway's answer, and the fixed reasons it closes
//!   a WebSocket with. The RDP bytes inside are opaque here.
//!
//! Secrets ([`Secret`]: a password, a ticket, an access) never print and are overwritten when
//! dropped.

#![forbid(unsafe_code)]

mod access;
mod accessibility;
pub mod bounds;
mod cleanpath;
mod close;
mod codec;
mod der;
mod error;
mod grant;
mod helper;
mod origin;
mod pointer;
mod secret;
mod windows;

pub use access::{BrowserDesktop, DesktopProxyAccess};
pub use accessibility::{
    AccessibilityAnswer, AccessibilityRequest, Application, CharacterKey, Chord, Element,
    ElementPath, Frame, Key, Modifier, NamedKey, cut_text,
};
pub use bounds::{RDP_DESTINATION, RDP_PORT, SOCKET_PATH};
pub use cleanpath::{
    CleanPathAnswer, CleanPathError, CleanPathPdu, CleanPathRequest, CleanPathResponse,
    DNS_RESOLUTION_FAILED_ERROR, EXPIRED_ERROR, GENERAL_ERROR, IMPLEMENTATION_SPECIFIC_ERRORS,
    NEGOTIATION_ERROR, NOT_YET_VALID_ERROR, RDCLEANPATH_BASE_VERSION, RDCLEANPATH_VERSION_1,
    REVOKED_ERROR, TARGET_UNREACHABLE_ERROR, TLS_ALERT_BAD_CERTIFICATE, TLS_ALERT_DECRYPT_ERROR,
    TLS_ALERT_HANDSHAKE_FAILURE, TLS_ALERT_INTERNAL_ERROR, TLS_ALERT_PROTOCOL_VERSION,
    TLS_HANDSHAKE_FAILED_ERROR,
};
pub use close::GatewayClose;
pub use error::{Error, Result};
pub use grant::{CertificatePin, DesktopGrant, DesktopPassword, GrantId};
pub use helper::{Helper, HelperAnswer, HelperExit, HelperRequest};
pub use origin::BrowserOrigin;
pub use pointer::{PointerAction, PointerButton, PointerRequest, ScreenPoint};
pub use secret::Secret;
pub use windows::{
    CertificateDescriptor, DesktopDescriptor, DesktopRequest, DesktopState,
    WindowsDiagnosticSection, WindowsDiagnostics,
};
