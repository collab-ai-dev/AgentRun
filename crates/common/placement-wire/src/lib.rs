//! The generated placement protocol and its checked conversions to scheduling values.
//!
//! The messages and the gRPC service of the placement protocol are generated from the canonical
//! schema into `src/generated/` (never edited by hand; the build checks them against their
//! manifest). Maps are ordered, so an encoding never varies with map order. The fact plane's
//! messages a placement frame carries are the fact wire's own, by extern path.
//!
//! [`convert`] holds, by hand, the checked conversions between the protocol's messages and
//! scheduling values: constraints, tickets, rejections, replies and offers.

#![forbid(unsafe_code)]

use agentrun_fact_wire::common::v1::ContractVersion;

pub mod convert;
mod error;

pub use error::{Error, Result};

/// The placement protocol, version 1.
pub mod placement {
    /// The placement protocol: a scheduler replica to a node.
    #[allow(clippy::large_enum_variant)] // Generated: a frame's oneof holds whole reports inline.
    pub mod v1 {
        include!("generated/agentrun.placement.v1.rs");
    }
}

/// The placement protocol's version this build speaks. A peer of another major is refused
/// ([`ContractVersion::admit`]).
pub const PLACEMENT: ContractVersion = ContractVersion { major: 1, minor: 0 };
