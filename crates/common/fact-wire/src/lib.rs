//! The generated fact plane contract and what both ends share.
//!
//! The messages and the gRPC service of the fact plane are generated from the canonical schemas
//! into `src/generated/` (never edited by hand; the build checks them against their manifest).
//! Maps are ordered, so an encoding never varies with map order. The shared protobuf types
//! ([`common::v1`]) are generated here once; other wire crates refer to them.
//!
//! What both ends of a stream share, by hand:
//!
//! - [`digest`]: the section digests and the roster's canonical entry and set digest.
//! - [`dictionary`]: the per-connection tenant and warm key ordinals.
//! - [`codec`]: compressed facts and the frame bounds.
//! - [`limits`]: how much one node may state of itself.
//! - [`convert`]: checked conversions of resource vectors, memory backends and root realizations.
//! - [`follow`]: one stream from the consumer's side: the call, and the rules every consumer keeps.
//! - The consumer view: [`inventory`], [`state`] (a node's applied reports), [`roster`] (its
//!   sandbox set under the set digest) and [`consumer`] (one stream's facts in order).

#![forbid(unsafe_code)]

mod alike;
pub mod codec;
pub mod consumer;
pub mod convert;
pub mod dictionary;
pub mod digest;
mod error;
pub mod follow;
mod held;
pub mod inventory;
pub mod limits;
pub mod provider;
pub mod roster;
pub mod state;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod version;

pub use codec::{FactPayload, MAX_FRAME_BYTES, MAX_INFLATED_BYTES, compress, inflate};
pub use consumer::{FactConsumer, FactEvent, Facts, GAP_BEATS};
pub use dictionary::{
    Dictionary, TENANT_ORDINALS, TenantDictionary, WARM_KEY_ORDINALS, WarmKeyDictionary,
};
pub use digest::{CanonicalRosterEntry, SetDigest};
pub use error::{Error, Result};
pub use held::Held;
pub use inventory::{Catalog, Inventory};
pub use provider::{RangeProvider, fresh};
pub use roster::{
    RosterEntry, RosterOutcome, RosterSnapshot, RosterView, STOCK_STATE, gone,
    shows_finished_restore,
};
pub use state::{
    Changes, Counts, Dictionaries, Disk, DrainProgress, Gap, Holdings, Host, NodeState,
    ReportOutcome, Totals,
};
pub use version::FACT_PLANE;

/// Types every protobuf contract shares.
pub mod common {
    /// The shared types, version 1.
    pub mod v1 {
        include!("generated/agentrun.common.v1.rs");
    }
}

/// The node's own packages.
pub mod node {
    /// The fact plane: a node's facts to each consumer that dials it.
    #[allow(clippy::large_enum_variant)] // Generated: a frame's oneof holds whole reports inline.
    pub mod v1 {
        include!("generated/agentrun.node.v1.rs");
    }
}
