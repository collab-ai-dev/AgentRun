//! The node's own channels as contracts: versions, frames, records, the remote and network
//! channel messages, and the network channel's discipline at its serving end
//! ([`net::session`]).
//!
//! Both ends of a node channel ship in one node release, so this crate owns the channels'
//! schemas (`proto/`). Their messages are generated into `src/generated/` (never edited by
//! hand; the build checks them against their manifest).

#![forbid(unsafe_code)]

mod error;
mod frame;
pub mod records;
mod version;

pub use error::Error;
pub use frame::{FRAME_HEADER_BYTES, MAX_FRAME_BYTES, encode_frame, frame_length};
pub use version::ContractVersion;

/// The remote channel: a node's control process to its remote process.
pub mod remote {
    /// The remote channel's messages, major 1.
    pub mod v1 {
        include!("generated/agentrun.remote.v1.rs");
    }
}

/// The network channel: a node's control process to its network process and egress workers.
pub mod net {
    mod hidden;
    pub mod session;

    /// The network channel's messages, major 1.
    pub mod v1 {
        include!("generated/agentrun.net.v1.rs");
    }
}
