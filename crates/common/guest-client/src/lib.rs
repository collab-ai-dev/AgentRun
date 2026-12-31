//! The client's side of the guest wire: one handshaken connection to a guest agent, as a node and
//! the SDK hold it.
//!
//! One task reads the connection and one writes it, and neither waits for a caller. What each
//! caller takes slowly is bounded where it arises: a process's output, a session's and a file's
//! come as far as the client granted, and it grants more as they are taken, so a stream that
//! nobody reads fills its own window and stops nothing else. Input and uploads go the same way as
//! far as the agent granted.
//!
//! - [`GuestSession`]: the handshake, requests under idempotency keys and deadlines, keepalive and
//!   the judgement of a silent agent.
//! - [`ProcessStream`] and [`ProcessInput`]: an execution or a session: its output in order and its
//!   end, and its input.
//! - [`Upload`] and [`Download`]: a file's bytes.
//! - [`WatchStream`]: the events of a file watch.

#![forbid(unsafe_code)]

mod error;
mod lanes;
mod output;
mod process;
mod routes;
mod session;
mod transfer;
mod watch;

pub use error::Error;
pub use process::{ProcessEvent, ProcessInput, ProcessStream, StreamEnd};
pub use session::{Answer, GuestSession, OpenedStream, SessionConfig};
pub use transfer::{Download, DownloadEvent, Upload};
pub use watch::WatchStream;
