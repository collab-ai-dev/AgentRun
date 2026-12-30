//! The stores of a host's boot. The node syncs no file it writes, so after a reset of the host a
//! file can have its name and its length and hold pages of zeros, and nothing in it says so. Each
//! store therefore names the boot that filled it, and the first start in another boot moves it
//! aside whole, before anything lists, opens or fills it.
//!
//! The control process and the remote process start at once and share some of the stores: each
//! claims those before it opens one, and the second finds them claimed. The control process alone
//! removes what was moved aside.

use std::path::{Path, PathBuf};

use agentrun_chains::{Claimed, claim_for_boot, claim_in_use};
use agentrun_node_config::NodeConfiguration;
use agentrun_remote::backing::BackingKind;

use crate::error::{Result, boxed};

/// The stores both processes read: the published objects, under the artifact root and in the
/// first data directory, the hydrated ones and the imports from peers.
fn shared(configuration: &NodeConfiguration) -> Vec<PathBuf> {
    let settings = crate::remote::settings(configuration);
    let hydrated = crate::remote::hydration_dirs(configuration, &settings);
    let beside = hydrated.first().and_then(|dir| dir.parent());
    let imports = beside
        .unwrap_or(&configuration.node.system_dir)
        .join(agentrun_remote::compose::IMPORTS_DIR);
    let published = agentrun_remote::compose::PUBLISHED_DIR;
    let mut dirs = vec![configuration.artifact_root().join(published)];
    dirs.extend(
        configuration
            .node
            .data_dirs()
            .first()
            .map(|dir| dir.join(published)),
    );
    dirs.extend(hydrated);
    dirs.push(imports);
    dirs.sort_unstable();
    dirs.dedup();
    dirs
}

/// The remote process's own records, which name block devices: none of another boot is there.
fn device_records(configuration: &NodeConfiguration) -> Vec<PathBuf> {
    let system = &configuration.node.system_dir;
    vec![
        system.join(BackingKind::Memory.dir_name()),
        system.join(BackingKind::Rootfs.dir_name()),
        system.join(agentrun_remote::driver::stock::STOCK_DIR),
    ]
}

/// The control process's own stores.
#[derive(Debug, Default)]
struct Own {
    /// Decoded images and scratch bases: the node makes any of them again.
    images: Vec<PathBuf>,
    /// Flat memory images, filled parts and assembled images: made again too, by builders that
    /// clear their own staging.
    built: Vec<PathBuf>,
    /// What sandboxes of this boot stand on: checkpoints, bases that pins keep, scratch deltas,
    /// the owners of disk exports, the attempts of archives.
    in_use: Vec<PathBuf>,
}

impl Own {
    fn of(configuration: &NodeConfiguration) -> Own {
        let data_dirs = configuration.node.data_dirs();
        let mut own = Own::default();
        for dir in &data_dirs {
            own.images.push(dir.join("decoded"));
            for built in ["materialized", "flat-memory", "memory-parts"] {
                own.built.push(dir.join(built));
            }
            for used in ["snapshots", "retained-bases"] {
                own.in_use.push(dir.join(used));
            }
        }
        if let Some(first) = data_dirs.first() {
            own.images
                .push(first.join(agentrun_mounts::scratch::SCRATCH_BASES_DIR));
            own.in_use
                .push(first.join(crate::mounts::SCRATCH_DELTAS_DIR));
        }
        let system = &configuration.node.system_dir;
        own.in_use.push(system.join("exports"));
        own.in_use.push(system.join(crate::cell::ATTEMPTS_DIR));
        own
    }
}

/// Says that `claimed`, the claim of `dir`, discarded a store of another boot.
fn say(dir: &Path, claimed: &Claimed) {
    if let Claimed::Discarded { discarded } = claimed {
        tracing::warn!(
            dir = %dir.display(),
            discarded = %discarded.display(),
            "a store of another boot of the host is discarded: none of its files is trusted"
        );
    }
}

fn claim_each(dirs: &[PathBuf], boot: &str) -> Result<()> {
    for dir in dirs {
        let claimed =
            claim_for_boot(dir, boot).map_err(boxed("claim a store for this boot of the host"))?;
        say(dir, &claimed);
    }
    Ok(())
}

fn claim_each_in_use(dirs: &[PathBuf], boot: &str, was_reset: bool) -> Result<()> {
    for dir in dirs {
        let claimed = claim_in_use(dir, boot, was_reset)
            .map_err(boxed("claim a store for this boot of the host"))?;
        say(dir, &claimed);
    }
    Ok(())
}

/// Claims what the remote process reads for the boot `boot` of the host, before it opens any of
/// it and before its reach is restricted to the stores themselves.
pub fn claim_for_remote(configuration: &NodeConfiguration, boot: &str) -> Result<()> {
    claim_each(&shared(configuration), boot)?;
    claim_each_in_use(&device_records(configuration), boot, false)
}

/// Claims every store of the node for the boot `boot` of the host, before a driver is made and
/// before anything lists or fills one; `was_reset` is what the node store found. What is moved
/// aside is removed on a thread of its own, with what an earlier start left of such a removal.
/// The tools pool is read instead: its files are few, and only a push brings them back.
pub fn claim(configuration: &NodeConfiguration, boot: &str, was_reset: bool) -> Result<()> {
    let own = Own::of(configuration);
    let shared = shared(configuration);
    claim_each(&own.images, boot)?;
    for dir in &own.images {
        // What a stop of this process left half made. Nothing makes a file here yet.
        let left = agentrun_chains::recovery::sweep_temporaries(dir)
            .map_err(boxed("remove what was left half made in a store"))?;
        if !left.is_empty() {
            tracing::info!(dir = %dir.display(), files = left.len(), "files left half made in a store are removed");
        }
    }
    claim_each(&own.built, boot)?;
    claim_each(&shared, boot)?;
    claim_each_in_use(&own.in_use, boot, was_reset)?;
    let mut dirs = [own.images, own.built, own.in_use, shared].concat();
    dirs.extend(device_records(configuration));
    for data_dir in configuration.node.data_dirs() {
        dirs.push(claim_versions(&data_dir, boot)?);
    }
    if let Some(first) = configuration.node.data_dirs().first() {
        let removed = agentrun_node::prove_pool(&first.join("tools"), boot)
            .map_err(boxed("check the tools pool after a reset of the host"))?;
        if removed > 0 {
            tracing::warn!(
                removed,
                "tools images that did not outlive a reset are removed"
            );
        }
    }
    let spawned = std::thread::Builder::new()
        .name("discard-stores".to_owned())
        .spawn(move || {
            for dir in &dirs {
                if let Err(error) = agentrun_chains::remove_discarded(dir) {
                    tracing::warn!(dir = %dir.display(), %error, "a discarded store was not removed; the next start removes it");
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the discarded stores are not removed now; the next start removes them");
    }
    Ok(())
}

/// Claims the version stores of the delta root of `data_dir`: one that another boot filled is not
/// listed, sent or started from. Answers their directory.
fn claim_versions(data_dir: &Path, boot: &str) -> Result<PathBuf> {
    let versions = agentrun_chains::DataDirectory::open(data_dir)
        .and_then(|data| data.delta_root())
        .and_then(|root| root.versions())
        .map_err(boxed("open the version stores"))?;
    let claimed = agentrun_node::versions::claim_stores(&versions, boot)
        .map_err(boxed("claim the version stores for this boot of the host"))?;
    if let Some((counted, discarded)) = claimed.filter(|(counted, _)| counted.stores > 0) {
        // A durable one is at the origin still, and a new node reads it there.
        agentrun_node::METRICS
            .disk_versions_dropped_total
            .with(agentrun_node::VersionDropLabel::HostReset)
            .add(counted.local + counted.uploading + counted.unreadable);
        tracing::warn!(
            dir = %versions.display(),
            discarded = %discarded.display(),
            stores = counted.stores,
            local = counted.local,
            uploading = counted.uploading,
            durable = counted.durable,
            unreadable = counted.unreadable,
            "the disk versions of another boot of the host are discarded: only a durable version outlives its node"
        );
    }
    Ok(versions)
}

#[cfg(test)]
#[path = "boot_stores.test.rs"]
mod tests;
