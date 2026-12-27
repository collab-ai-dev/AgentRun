//! The node's deny set as the control process reads it: the operator's two lists, each read once
//! at the process's start. The set itself, its ranges and the canonical form of a destination
//! are the network policy's.

use std::path::Path;

pub use agentrun_network_policy::{
    AddressRange, DenySet, Nat64Prefix, address_bits as bits, merge_ranges as merge, overlaps,
};
use agentrun_network_policy::{Cidr, parse_list};
use snafu::ResultExt;

use crate::error::{PolicySnafu, ReadFileSnafu, Result};

/// Reads a list of networks: one address or network a line; `#` begins a comment; blank lines
/// are skipped.
pub fn read_list(path: &Path) -> Result<Vec<Cidr>> {
    let text = std::fs::read_to_string(path).context(ReadFileSnafu {
        path: path.display().to_string(),
    })?;
    parse_list(&text).context(PolicySnafu)
}

/// The deny set of the two files and the NAT64 prefixes the node names: `allow_file` opens parts
/// of the private ranges, `deny_file` adds ranges and wins. A missing path is an empty list.
pub fn deny_set_from_files(
    allow_file: Option<&Path>,
    deny_file: Option<&Path>,
    nat64: &[Cidr],
) -> Result<DenySet> {
    let allowed = match allow_file {
        Some(path) => read_list(path)?,
        None => Vec::new(),
    };
    let denied = match deny_file {
        Some(path) => read_list(path)?,
        None => Vec::new(),
    };
    DenySet::new(&allowed, &denied, nat64).context(PolicySnafu)
}

#[cfg(test)]
#[path = "deny.test.rs"]
mod tests;
