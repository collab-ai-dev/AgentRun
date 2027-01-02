//! The remote process: it serves every guest's remote memory and remote root on its node, fills
//! objects into the hydration store, carries out publication steps, moves every byte to and
//! from the durable origin, serves ranges to peers, and draws every origin and peer read from
//! one scheduler. It makes no lifecycle decision, admits nothing, carries no sandbox traffic,
//! and keeps no durable node state beyond its backings' records.
//!
//! - [`channel`]: the remote channel's server ([`ChannelServer`]): frames with descriptors, the
//!   peer check, the mixed-version rule, `Watch`, the open's handoff.
//! - [`service`]: what each request does ([`RemoteService`]).
//! - [`records`]: the records a backing keeps for its successor, and the wake on their rename.
//! - [`backing`]: backings ([`Backings`]), their liveness, and their reopening by a new process;
//!   what serves their bytes is a [`backing::BackingDriver`] ([`driver`] on Linux).
//! - [`keeper`]: the keepers' judgment of backings ([`Keeper`]).
//! - [`fill`], [`flatten`], [`publication`], [`durable`], [`documents`], [`held`]: fills,
//!   flattens, publication steps, the durable origin client, documents in flight, held
//!   manifests; [`copies`]: the cell's record of present copies a publication's `send` asks.
//! - [`peer`]: the peer endpoint, provider and consumer, over HTTP/2 on TLS 1.3 with raw
//!   Ed25519 keys; provider admission and fair-share grants; imports from a named peer.
//! - [`process`]: the start order, the thread and memory bounds ([`bound`]), the runtimes, and
//!   the stop.
//! - [`compose`]: the process composed from its settings over a device plane: the durable
//!   origin client, publication steps, the peer endpoint and the backings' driver.

#![forbid(unsafe_code)]

pub mod backing;
pub mod bound;
mod carried;
pub mod chains;
pub mod channel;
mod checked;
pub mod clock;
pub mod compose;
pub mod copies;
pub mod decoded;
pub mod documents;
pub mod driver;
pub mod durable;
mod error;
pub mod fill;
pub mod flatten;
pub mod floor;
pub mod generations;
pub mod held;
pub mod held_dirs;
pub mod hot;
pub mod indexes;
pub mod inventory;
pub mod keeper;
mod kp;
pub mod lag;
pub mod metrics;
pub mod missing;
pub mod open_uploads;
pub mod peer;
pub mod process;
pub mod publication;
pub mod records;
pub mod rooms;
pub mod service;
pub mod settings;
mod staging;
pub mod wake;

pub use backing::{BackingDriver, BackingKey, BackingKind, Backings, ServedBacking};
pub use bound::{MemoryBound, ThreadBound};
pub use channel::server::ChannelServer;
pub use error::{RemoteError, Result};
pub use keeper::Keeper;
pub use metrics::{METRICS, RemoteMetrics};
pub use process::{RemoteProcess, RemoteUnit};
pub use service::{Phase, RemoteService};

#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;
