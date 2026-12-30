//! The stores of a host's boot. Nothing in a file tells the bytes that reached the disk before a
//! reset from those that did not, so a store that another boot of the host filled is not
//! listed, sent or started from: it is discarded whole, and what it held is counted and said.

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_chains::versions::{VersionsDir, drop_kept_bases};
use agentrun_chains::{BOOT_FILE, Claimed, claim_for_boot};
use snafu::ResultExt;

use super::error::{ChainSnafu, Result};
use super::record::{Durability, VersionRecord};

/// The versions that a claim discarded, by where they were. Only those at the origin are still
/// there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiscardedVersions {
    /// The stores, one of a sandbox each.
    pub stores: u64,
    /// The versions that were on this node alone.
    pub local: u64,
    /// The versions that were on their way to the origin: their uploads are not gone on with.
    pub uploading: u64,
    /// The versions that the origin holds.
    pub durable: u64,
    /// The records that did not read.
    pub unreadable: u64,
}

/// Claims `versions` (the directory of a delta root's stores) for the boot `boot` of the host,
/// before anything lists, sends or starts a version. A directory of this boot is left as it is,
/// and `None` is answered. One of another boot, or of none, is moved aside with one rename and
/// a fresh one stands in its place; what its stores kept on other file systems goes first, by
/// its name. The caller removes what was moved aside.
pub fn claim_stores(versions: &Path, boot: &str) -> Result<Option<(DiscardedVersions, PathBuf)>> {
    let named = fs::read_to_string(versions.join(BOOT_FILE));
    let mut counted = DiscardedVersions::default();
    if !named.is_ok_and(|text| text.trim() == boot) {
        for store in fs::read_dir(versions).into_iter().flatten().flatten() {
            if !store.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let dir = VersionsDir::at(&store.path());
            counted.stores += 1;
            for (sequence, bytes) in dir.records().unwrap_or_default() {
                let name = agentrun_chains::versions::record_name(sequence);
                match VersionRecord::decode(&name, &bytes).map(|record| record.durability) {
                    Ok(Durability::Local {}) => counted.local += 1,
                    Ok(Durability::Uploading {}) => counted.uploading += 1,
                    Ok(Durability::Durable { .. }) => counted.durable += 1,
                    Err(_) => counted.unreadable += 1,
                }
            }
            // A link that stays is found by no later start: it is not under this directory.
            if let Err(error) = drop_kept_bases(&dir) {
                tracing::warn!(
                    store = %store.path().display(),
                    %error,
                    "what a discarded store kept beside its bases was not all removed"
                );
            }
        }
    }
    let claimed = claim_for_boot(versions, boot).context(ChainSnafu {
        what: "claim the stores for this boot of the host",
    })?;
    Ok(match claimed {
        Claimed::Discarded { discarded } => Some((counted, discarded)),
        _ => None,
    })
}

#[cfg(test)]
#[path = "claim.test.rs"]
mod tests;
