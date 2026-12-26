//! The node's link to a guest agent.
//!
//! - [`VsockTarget`]: the dial of a guest port through the VMM's hybrid vsock socket
//!   (`CONNECT <port>\n`, `OK <port>\n`), or through the host kernel's vsock on Linux.
//! - [`AgentLink`]: one guest's agent: an attempt (dial and handshake), the readiness wait that
//!   retries a guest that has not answered, and the reconnect after a restore with its seed.
//! - [`GuestSession`]: a handshaken connection: requests correlated by ID under idempotency
//!   keys and deadlines, process streams, uploads and downloads under credit, watches,
//!   keepalive and the liveness of a silent agent.
//! - [`PortForward`]: a stream to a guest TCP port through the agent's forwarder.
//! - [`EarlyForward`]: the same stream for one request, which goes out together with the dial.
//! - [`ByteRelay`]: the byte copy of a relay, with half-close and an idle bound.

#![deny(unsafe_code)]

mod dial;
mod early;
mod error;
mod forward;
mod link;
mod relay;
mod session;
mod vsock;

pub use dial::VsockTarget;
pub use early::{Dialed, EarlyForward};
pub use error::Error;
pub use forward::PortForward;
pub use link::{AgentLink, Connected, LinkConfig};
pub use relay::{ByteRelay, RelayEnd};
pub use session::{
    Answer, Download, DownloadEvent, GuestSession, OpenedStream, ProcessEvent, ProcessStream,
    SessionConfig, Upload, WatchStream,
};
