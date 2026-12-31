//! The Rust client of the AgentRun public API, for a cell's API servers and a standalone node
//! alike: the generated models of the contract ([`models`]) and a thin typed layer over them.
//!
//! - [`Client`] calls every public route. Each mutation that takes an idempotency key carries a
//!   fresh one, reused across its retries; a retryable answer is retried after the wait it
//!   advises (`Retry-After`); an error answer is an [`Error::Api`] with its typed body.
//! - [`Pager`] walks a list by its `next_cursor`.
//! - [`data_plane`] reaches a guest through owner ingress with a connect ticket: the agent's
//!   stream (exec, PTY sessions, file transfers) and guest ports.
//! - [`Client::desktop_open`] and its siblings open and close a Windows guest's desktop for a
//!   [`DesktopGrant`] that the caller saved first; [`Client::accessibility`] works a macOS guest's.
//!   [`Client::screen`] and [`Client::pointer`] serve any guest with a display, with no guest
//!   service.
//!
//! The client starts no runtime of its own: it runs inside the caller's Tokio runtime.

#![forbid(unsafe_code)]

mod client;
pub mod data_plane;
mod desktop;
mod disk_versions;
mod endpoint;
mod error;
mod operations;
mod page;
mod policies;
mod retry;
mod sandboxes;
mod sse;
mod templates;
mod toolkits;
mod transport;

pub use agentrun_api::models;
pub use agentrun_desktop_protocol::{
    AccessibilityAnswer, AccessibilityRequest, Application, BrowserOrigin, CertificateDescriptor,
    CertificatePin, CharacterKey, Chord, DesktopGrant, DesktopState, Element, ElementPath, Frame,
    GrantId, HelperExit, Key, Modifier, NamedKey, PointerAction, PointerButton, PointerRequest,
    ScreenPoint, WindowsDiagnosticSection, WindowsDiagnostics,
};
pub use agentrun_domain::IdempotencyKey;
pub use agentrun_error::{BodyCode, DataPlaneCode, ErrorBody, ErrorExt, PublicCode};
pub use agentrun_identity::{SandboxId, TemplateName, Uuid};
pub use client::{
    AmbiguousCreate, Client, ClientBuilder, IDEMPOTENCY_KEY_HEADER, IDEMPOTENCY_REPLAYED_HEADER,
    REQUEST_ID_HEADER,
};
pub use desktop::{
    ACCESSIBILITY_TIMEOUT, DIAGNOSTICS_TIMEOUT, DesktopLink, HELPER_TIMEOUT, new_desktop_grant,
};
pub use disk_versions::DiskVersionQuery;
pub use endpoint::Endpoint;
pub use error::{Error, Result};
pub use operations::{OperationEvents, is_terminal};
pub use page::{Page, PageQuery, Pager};
pub use policies::{PolicyQuery, Published};
pub use retry::RetryPolicy;
pub use sandboxes::{DiagnosticsQuery, ForkOutcome, PauseOutcome, SandboxQuery, SnapshotOutcome};
pub use templates::Registered;
