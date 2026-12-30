use std::fs;

use agentrun_cow::{CowEngine, EngineOptions};

use super::*;
use crate::chain::ChainReader;
use crate::testing::{BLOCK, EngineUpdater, node};

fn read_chain(node: &crate::testing::Node, chain: &DiskChain) -> Vec<u8> {
    let reader = ChainReader::open(chain, &node.base).unwrap();
    let mut buf = vec![0u8; reader.size() as usize];
    reader.read(0, &mut buf).unwrap();
    buf
}

#[test]
fn running_captures_fold_their_holds_and_keep_the_chain_as_deep_as_its_hold() {
    let node = node(64);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    let policy = FoldPolicy::default();
    let mut holds = Vec::new();
    let mut rebase = false;
    for capture in 0..24u64 {
        updater
            .engine
            .write((capture % 60) * BLOCK, &[capture as u8 + 1; 8192])
            .unwrap();
        if capture % 5 == 0 {
            updater
                .engine
                .discard(((capture + 30) % 64) * BLOCK, BLOCK)
                .unwrap();
        }
        let expected = updater.read_all();
        let name = format!("ck{capture}");
        let owner = node.checkpoint(&name);
        let done = capture_running(
            &node.root,
            &drive,
            &name,
            &owner,
            &mut updater,
            policy,
            rebase,
        )
        .unwrap();
        rebase = true;
        assert!(done.chain.sealed().len() <= policy.hold_most);
        assert_eq!(
            read_chain(&node, &done.chain),
            expected,
            "capture {capture}"
        );
        // The VM's chain is the hold's, file for file, and its index names it.
        let vm_chain = DiskChain::from_head(drive.vm().path(), &done.head).unwrap();
        assert_eq!(vm_chain.inodes(), done.chain.inodes());
        assert!(crate::index::index_matches(&vm_chain));
        assert!(crate::index::index_matches(&done.chain));
        // The engine stood on the folds at its rebase switch.
        assert!(
            updater.engine.depth() <= policy.hold_most + 1,
            "{}",
            updater.engine.depth()
        );
        assert_eq!(updater.read_all(), expected);
        holds.push((done.hold, done.head, expected));
    }
    // Every hold still reads as its capture did, whatever folds came after it.
    for (hold, head, expected) in &holds {
        assert_eq!(read_chain(&node, &hold.chain(head).unwrap()), *expected);
    }
    // A VMM death: the writer's map rebuilds from its allocation and recorded zeros.
    updater.engine.write(5 * BLOCK, &[0xEE; 4096]).unwrap();
    let expected = updater.read_all();
    drop(updater);
    let mut reopened = CowEngine::open(drive.link(), EngineOptions::default()).unwrap();
    let mut got = vec![0u8; expected.len()];
    reopened.read(0, &mut got).unwrap();
    assert_eq!(got, expected);
    // Folded names went from the VM's directory; no temporary or kept fold is left.
    for entry in fs::read_dir(drive.vm().path()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!crate::names::is_temporary(&name), "{name}");
        assert!(!name.starts_with("drive-0.fold."), "{name}");
    }
    assert_eq!(fs::read_dir(node.root.merging()).unwrap().count(), 0);
}

#[test]
fn a_paused_capture_seals_in_place_and_holds_the_chain() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    crate::cut::Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    let expected = updater.read_all();
    let owner = node.checkpoint("p");
    let done = capture_paused(
        &node.root,
        &drive,
        "p",
        &owner,
        &mut updater,
        FoldPolicy::default(),
    )
    .unwrap();
    assert_eq!(done.head, "p.d0.cow");
    assert!(done.cut.is_none());
    assert_eq!(done.chain.sealed().len(), 2);
    assert_eq!(read_chain(&node, &done.chain), expected);
    assert!(crate::index::index_matches(&done.chain));
    let (image, outcome) = link_base_into(drive.vm(), 0, &owner).unwrap();
    assert_eq!(outcome, LinkOutcome::Linked);
    assert_eq!(fs::read(image).unwrap(), node.base_image());
}

#[test]
fn a_pause_whose_fold_fails_keeps_its_chain_and_stands() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    for cut in 0..4u64 {
        updater
            .engine
            .write(cut * BLOCK, &[cut as u8 + 1; BLOCK as usize])
            .unwrap();
        Cut::run(&drive, &format!("c{cut}.d0.cow"), false, &mut updater).unwrap();
    }
    updater.engine.write(0, &[9; BLOCK as usize]).unwrap();
    let expected = updater.read_all();
    // A fold has no place to write: a full disk, for the capture.
    fs::remove_dir(node.root.merging()).unwrap();
    fs::write(node.root.merging(), b"").unwrap();
    let failed = crate::METRICS.folds_failed();
    let owner = node.checkpoint("p");
    let done = capture_paused(
        &node.root,
        &drive,
        "p",
        &owner,
        &mut updater,
        FoldPolicy::default(),
    )
    .unwrap();
    assert!(crate::METRICS.folds_failed() > failed);
    assert!(done.folds.is_empty());
    assert_eq!(done.chain.sealed().len(), 5);
    assert_eq!(read_chain(&node, &done.chain), expected);
    assert!(crate::index::index_matches(&done.chain));
}

#[test]
fn a_missing_or_stale_parent_index_is_built_again_before_a_cut() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    assert!(!ensure_parent_index(&drive).unwrap());
    updater.engine.write(0, &[1; 4096]).unwrap();
    crate::cut::Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    crate::cut::Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    assert!(ensure_parent_index(&drive).unwrap());
    assert!(!ensure_parent_index(&drive).unwrap());
    fs::remove_file(drive.vm().file("b.d0.cow.index")).unwrap();
    fs::write(drive.vm().file("b.d0.cow.index"), b"cut short").unwrap();
    assert!(ensure_parent_index(&drive).unwrap());
    let chain = DiskChain::from_head(drive.vm().path(), "b.d0.cow").unwrap();
    let owners = read_chain_index(drive.vm().path(), "b.d0.cow", &chain).unwrap();
    assert_eq!(owners.count(), 2);
}

#[test]
fn a_fold_kept_apart_is_put_in_place() {
    let node = node(8);
    let drive = node.drive("vm");
    fs::write(drive.vm().file("drive-0.fold.x.d0.cow"), b"fold").unwrap();
    assert_eq!(
        Rebase::place_kept_folds(drive.vm(), 0).unwrap(),
        ["x.d0.cow"]
    );
    assert_eq!(fs::read(drive.vm().file("x.d0.cow")).unwrap(), b"fold");
    assert!(Rebase::place_kept_folds(drive.vm(), 0).unwrap().is_empty());
}

#[test]
fn a_pause_at_the_depth_limit_seals_holds_folds_and_indexes() {
    let node = node(16);
    let drive = node.drive("deep");
    let mut updater = EngineUpdater::open(&drive);
    // 31 cuts: the writer stands on 31 sealed deltas, the deepest chain a writer may have.
    for cut in 0..31u64 {
        updater
            .engine
            .write((cut % 16) * BLOCK, &[cut as u8 + 1; BLOCK as usize])
            .unwrap();
        Cut::run(&drive, &format!("c{cut}.d0.cow"), false, &mut updater).unwrap();
    }
    assert_eq!(drive.chain().unwrap().sealed().len(), 31);
    assert!(Cut::run(&drive, "c31.d0.cow", false, &mut updater).is_err());
    updater.engine.write(3 * BLOCK, &[0xEE; 512]).unwrap();
    let expected = updater.read_all();
    // The pause seals the writer in place: 32 sealed files, which the hold folds.
    let owner = node.checkpoint("deep-ck");
    let done = capture_paused(
        &node.root,
        &drive,
        "deep-ck",
        &owner,
        &mut updater,
        FoldPolicy::default(),
    )
    .unwrap();
    assert!(done.chain.sealed().len() <= crate::hold::HOLD_MOST);
    assert!(crate::index::index_matches(&done.chain));
    assert_eq!(read_chain(&node, &done.chain), expected);
    // The VM's own sealed chain reads as a chain of 32 sealed files.
    let sealed = drive.writer_name().unwrap();
    let vm_chain = DiskChain::from_head(drive.vm().path(), &sealed).unwrap();
    assert_eq!(vm_chain.sealed().len(), 32);
    assert_eq!(read_chain(&node, &vm_chain), expected);
}
