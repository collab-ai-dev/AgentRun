#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use agentrun_node_config::NodeConfiguration;

use super::{claim, claim_for_remote};
use crate::testkit::{node_file, short_dir};

/// The stores a reset empties, under the node's directory.
const EMPTIED: [&str; 14] = [
    "data/decoded",
    "data/materialized",
    "data/flat-memory",
    "data/memory-parts",
    "data/scratch-bases",
    "data/published",
    "data/artifacts/published",
    "data/hydrated",
    "data/peer-imports",
    "data/snapshots",
    "data/retained-bases",
    "data/scratch-deltas",
    "system/exports",
    "system/archive-attempts",
];

/// The records of block devices, which the remote process claims.
const DEVICES: [&str; 3] = [
    "system/memory-backings",
    "system/root-backings",
    "system/device-stock",
];

fn configuration(root: &Path) -> NodeConfiguration {
    let mut configuration = NodeConfiguration::parse(&node_file(root)).unwrap();
    configuration.node.data_dirs = vec![root.join("data")];
    configuration
}

/// Writes a file into each store that `root` has or should have.
fn fill(root: &Path) {
    for store in EMPTIED.iter().chain(&DEVICES) {
        std::fs::create_dir_all(root.join(store)).unwrap();
        std::fs::write(root.join(store).join("file"), b"zeros").unwrap();
    }
}

/// The stores that still hold their file.
fn filled(root: &Path) -> BTreeSet<&'static str> {
    EMPTIED
        .into_iter()
        .chain(DEVICES)
        .filter(|store| root.join(store).join("file").exists())
        .collect()
}

/// Waits until no store that was moved aside is left.
fn wait_for_removal(root: &Path) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let left = || -> Vec<PathBuf> {
        ["data", "system", "data/artifacts"]
            .iter()
            .flat_map(|dir| std::fs::read_dir(root.join(dir)).unwrap())
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.display().to_string().contains("-discarded-"))
            .collect()
    };
    while !left().is_empty() {
        assert!(std::time::Instant::now() < until, "{:?} stay", left());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn the_first_start_after_a_reset_empties_every_store_and_a_restart_none() {
    let dir = short_dir("bs");
    let root = dir.path();
    let configuration = configuration(root);
    claim_for_remote(&configuration, "boot-1").unwrap();
    claim(&configuration, "boot-1", true).unwrap();
    fill(root);
    // A restart in the same boot, of either process, in either order.
    claim(&configuration, "boot-1", false).unwrap();
    claim_for_remote(&configuration, "boot-1").unwrap();
    assert_eq!(filled(root).len(), EMPTIED.len() + DEVICES.len());

    // Another boot: both start at once.
    std::thread::scope(|scope| {
        scope.spawn(|| claim_for_remote(&configuration, "boot-2").unwrap());
        scope.spawn(|| claim(&configuration, "boot-2", true).unwrap());
    });
    assert_eq!(filled(root), BTreeSet::new());
    // The control process may have looked before the other one moved something aside: the next
    // start removes it.
    claim(&configuration, "boot-2", false).unwrap();
    wait_for_removal(root);
}

#[test]
fn a_store_that_running_sandboxes_stand_on_is_kept_where_its_name_was_lost() {
    let dir = short_dir("bs");
    let root = dir.path();
    let configuration = configuration(root);
    fill(root);
    claim(&configuration, "boot-1", false).unwrap();
    claim_for_remote(&configuration, "boot-1").unwrap();
    let kept = BTreeSet::from([
        "data/retained-bases",
        "data/scratch-deltas",
        "data/snapshots",
        "system/archive-attempts",
        "system/device-stock",
        "system/exports",
        "system/memory-backings",
        "system/root-backings",
    ]);
    assert_eq!(filled(root), kept);
    // The same loss after a reset, which the node store saw.
    for store in ["data/snapshots", "system/exports"] {
        std::fs::remove_file(root.join(store).join(agentrun_chains::BOOT_FILE)).unwrap();
    }
    claim(&configuration, "boot-1", true).unwrap();
    assert!(!root.join("data/snapshots/file").exists());
    assert!(!root.join("system/exports/file").exists());
}
