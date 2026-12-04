//! The guest-visible network shape: what a guest, its checkpoints and its warm stock are built
//! for.

use std::fmt;
use std::str::FromStr;

use agentrun_network_policy::EgressMode;
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, Result, invalid};
use crate::text::parse_u32;

/// Every egress mode, for parsing its text.
const EGRESS_MODES: [EgressMode; 1] = [EgressMode::Native];

/// Parses an egress mode's text.
pub fn parse_egress_mode(text: &str) -> Result<EgressMode> {
    match EGRESS_MODES.into_iter().find(|mode| mode.as_str() == text) {
        Some(mode) => Ok(mode),
        None => invalid("egress mode", "not a known egress mode"),
    }
}

/// An egress mode and an adapter profile version (from 1). A checkpoint restores only under the
/// shape it was captured with, and warm stock serves only a create of its own shape. Its text is
/// `{egress mode}.{adapter profile version}`, as a warm key spells it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawShape", into = "RawShape")]
pub struct GuestNetworkShape {
    egress_mode: EgressMode,
    adapter_profile_version: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShape {
    egress_mode: EgressMode,
    adapter_profile_version: u32,
}

impl GuestNetworkShape {
    /// A shape of this mode and adapter profile version; version 0 is refused.
    pub fn new(egress_mode: EgressMode, adapter_profile_version: u32) -> Result<Self> {
        if adapter_profile_version == 0 {
            return invalid("adapter_profile_version", "at least 1");
        }
        Ok(GuestNetworkShape {
            egress_mode,
            adapter_profile_version,
        })
    }

    /// Parses `{egress mode}.{adapter profile version}`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((mode, version)) = text.split_once('.') else {
            return invalid("guest network shape", "no `.` between mode and version");
        };
        GuestNetworkShape::new(
            parse_egress_mode(mode)?,
            parse_u32("adapter profile version", version)?,
        )
    }

    /// The egress mode.
    pub const fn egress_mode(&self) -> EgressMode {
        self.egress_mode
    }

    /// The adapter profile version, from 1.
    pub const fn adapter_profile_version(&self) -> u32 {
        self.adapter_profile_version
    }
}

impl fmt::Display for GuestNetworkShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}",
            self.egress_mode.as_str(),
            self.adapter_profile_version
        )
    }
}

impl fmt::Debug for GuestNetworkShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestNetworkShape({self})")
    }
}

impl FromStr for GuestNetworkShape {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        GuestNetworkShape::parse(text)
    }
}

impl TryFrom<RawShape> for GuestNetworkShape {
    type Error = DomainError;

    fn try_from(raw: RawShape) -> Result<Self> {
        GuestNetworkShape::new(raw.egress_mode, raw.adapter_profile_version)
    }
}

impl From<GuestNetworkShape> for RawShape {
    fn from(shape: GuestNetworkShape) -> Self {
        RawShape {
            egress_mode: shape.egress_mode,
            adapter_profile_version: shape.adapter_profile_version,
        }
    }
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;
