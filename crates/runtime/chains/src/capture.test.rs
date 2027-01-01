use std::fs;

use agentrun_cow::{CowEngine, EngineOptions};

use super::*;
use crate::chain::ChainReader;
use crate::fold::FoldPolicy;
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
        let done = node.capture(&drive, &name, Taking::Cut, &mut updater, policy);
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
    let done = node.capture(
        &drive,
        "p",
        Taking::Sealed,
        &mut updater,
        FoldPolicy::default(),
    );
    assert_eq!(done.head, "p.d0.cow");
    assert_eq!(done.chain.sealed().len(), 2);
    assert_eq!(read_chain(&node, &done.chain), expected);
    assert!(crate::index::index_matches(&done.chain));
    let owner = node.checkpoint("p");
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
    let done = node.capture(
        &drive,
        "p",
        Taking::Sealed,
        &mut updater,
        FoldPolicy::default(),
    );
    assert!(crate::METRICS.folds_failed() > failed);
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
    let (inodes, owners) = crate::index::read_index(drive.vm().path(), "b.d0.cow").unwrap();
    assert_eq!(inodes, chain.inodes());
    assert_eq!(owners.count(), 2);
}

/// The names in `dir`.
fn names_in(dir: &Path) -> std::collections::BTreeSet<String> {
    let entries = fs::read_dir(dir).unwrap();
    let name = |entry: std::io::Result<fs::DirEntry>| entry.unwrap().file_name();
    entries
        .map(|entry| name(entry).to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_capture_whose_folds_are_left_stands_on_the_chain_as_it_is() {
    let node = node(16);
    let drive = node.drive("one");
    let mut updater = EngineUpdater::open(&drive);
    for cut in 0..4u64 {
        let bytes = [cut as u8 + 1; BLOCK as usize];
        updater.engine.write(cut * BLOCK, &bytes).unwrap();
        ensure_parent_index(&drive).unwrap();
        Cut::run(&drive, &format!("c{cut}.d0.cow"), true, &mut updater).unwrap();
    }
    let expected = updater.read_all();
    let hold = Hold::create(&node.root, "ck", &node.checkpoint("ck")).unwrap();
    let folding = Folding {
        policy: FoldPolicy::default(),
        left: &|| true,
    };
    let (taking, head, by) = (Taking::Cut, "ck.d0.cow", &mut updater);
    let chain = take_into(&node.root, &hold, head, &drive, taking, by, folding).unwrap();
    assert_eq!(chain.sealed().len(), 5);
    assert!(crate::index::index_matches(&chain));
    assert_eq!(read_chain(&node, &chain), expected);
    let below = DiskChain::from_head(drive.vm().path(), head).unwrap();
    assert_eq!(below.inodes(), chain.inodes());
}

#[test]
fn a_fold_that_a_restore_needs_is_never_left() {
    let node = node(16);
    let drive = node.drive("one");
    let mut updater = EngineUpdater::open(&drive);
    for cut in 0..LAY_OUT_MOST as u64 {
        updater.engine.write((cut % 8) * BLOCK, &[7; 4096]).unwrap();
        ensure_parent_index(&drive).unwrap();
        Cut::run(&drive, &format!("c{cut}.d0.cow"), true, &mut updater).unwrap();
    }
    let expected = updater.read_all();
    let hold = Hold::create(&node.root, "ck", &node.checkpoint("ck")).unwrap();
    let folding = Folding {
        policy: FoldPolicy::STOP,
        left: &|| true,
    };
    let (taking, head, by) = (Taking::Cut, "ck.d0.cow", &mut updater);
    let chain = take_into(&node.root, &hold, head, &drive, taking, by, folding).unwrap();
    assert!(chain.sealed().len() <= LAY_OUT_MOST);
    assert_eq!(read_chain(&node, &chain), expected);
}

#[test]
fn a_capture_that_a_stop_cut_short_is_taken_again_from_anywhere() {
    let node = node(16);
    let policy = FoldPolicy::default();
    let mut left = Vec::new();
    // Where the first attempt stopped: before the hold had anything, at its chain with no index,
    // between a fold's two names in the VM's directory, and after all of it.
    for stop in ["nothing", "links", "fold", "nowhere"] {
        let drive = node.drive(stop);
        let mut updater = EngineUpdater::open(&drive);
        for cut in 0..3u64 {
            let bytes = [cut as u8 + 1; BLOCK as usize];
            updater.engine.write(cut * BLOCK, &bytes).unwrap();
            ensure_parent_index(&drive).unwrap();
            let name = format!("{stop}{cut}.d0.cow");
            Cut::run(&drive, &name, true, &mut updater).unwrap();
        }
        updater.engine.write(9 * BLOCK, &[9; 4096]).unwrap();
        let expected = updater.read_all();
        let name = format!("ck-{stop}");
        let head = crate::names::sealed_name(&name, 0, None);
        ensure_parent_index(&drive).unwrap();
        Cut::run(&drive, &head, true, &mut updater).unwrap();
        let hold = Hold::create(&node.root, &name, &node.checkpoint(&name)).unwrap();
        let take = || {
            let done = &mut crate::testing::Done;
            take_into(&node.root, &hold, &head, &drive, Taking::Cut, done, policy).unwrap()
        };
        match stop {
            "links" => drop(hold.link_chain(drive.vm().path(), &head).unwrap()),
            "fold" => {
                hold.link_chain(drive.vm().path(), &head).unwrap();
                let owners = build_owners(&hold.chain(&head).unwrap(), hold.dir()).unwrap();
                let (_, folds) = fold_and_index(&node.root, &hold, &head, owners, policy).unwrap();
                assert_eq!(folds.len(), 1);
                let apart = drive.vm().file(&fold_name(0, &folds[0].name));
                fs::hard_link(hold.dir().join(&folds[0].name), apart).unwrap();
            }
            "nowhere" => drop(take()),
            _ => {}
        }
        let chain = take();
        assert_eq!(read_chain(&node, &chain), expected, "{stop}");
        assert!(crate::index::index_matches(&chain), "{stop}");
        let below = DiskChain::from_head(drive.vm().path(), &head).unwrap();
        // The guest's chain is the hold's.
        assert_eq!(below.inodes(), chain.inodes(), "{stop}");
        assert_eq!(read_chain(&node, &below), expected, "{stop}");
        assert!(!ensure_parent_index(&drive).unwrap(), "{stop}");
        assert_eq!(updater.read_all(), expected, "{stop}");
        let names = names_in(drive.vm().path());
        assert!(!names.iter().any(|n| n.contains(".fold.")), "{names:?}");
        left.push(names.len());
    }
    // Writer, its first name, base, and the chain with its index: no attempt left more.
    assert_eq!(left, [5, 8, 5, 5]);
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
    let done = node.capture(
        &drive,
        "deep-ck",
        Taking::Sealed,
        &mut updater,
        FoldPolicy::default(),
    );
    assert!(done.chain.sealed().len() <= crate::hold::HOLD_MOST);
    assert!(crate::index::index_matches(&done.chain));
    assert_eq!(read_chain(&node, &done.chain), expected);
    // The VM's own sealed chain reads as a chain of 32 sealed files.
    let sealed = drive.writer_name().unwrap();
    let vm_chain = DiskChain::from_head(drive.vm().path(), &sealed).unwrap();
    assert_eq!(vm_chain.sealed().len(), 32);
    assert_eq!(read_chain(&node, &vm_chain), expected);
}

#[test]
fn a_guest_whose_moves_never_commit_keeps_room_on_its_chain() {
    const DEEP: usize = 24;
    let node = node(64);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    let policy = FoldPolicy::default();
    let mut deepest = 0;
    let mut folded = 0;
    for attempt in 0..100u64 {
        let block = attempt * 7 % 60;
        let bytes = [attempt as u8 + 1; 4 * BLOCK as usize];
        updater.engine.write(block * BLOCK, &bytes).unwrap();
        if attempt % 9 == 0 {
            updater.engine.discard((block + 3) * BLOCK, BLOCK).unwrap();
        }
        let expected = updater.read_all();
        let depth = drive.chain().unwrap().sealed().len();
        if depth > DEEP {
            folded += fold_running(&node.root, &drive, "room", policy).unwrap();
            // The engine keeps the files it has open, and the names give what the guest reads.
            assert_eq!(updater.read_all(), expected);
            assert!(drive.chain().unwrap().sealed().len() <= policy.hold_most);
        }
        deepest = deepest.max(depth);
        // The stop seals the writer, and the guest runs on over it.
        drive.seal_in_place(&mut updater).unwrap();
        let moved = crate::cut::Cut::move_on(&drive, &format!("ck{attempt}"), &mut updater);
        assert!(moved.unwrap().is_some());
        assert_eq!(updater.read_all(), expected, "attempt {attempt}");
        let head = drive.chain().unwrap().head().unwrap().name.clone();
        let below = DiskChain::from_head(drive.vm().path(), &head).unwrap();
        assert_eq!(read_chain(&node, &below), expected);
    }
    assert!(folded > 0 && deepest == DEEP + 1, "{folded} {deepest}");
    assert_eq!(fs::read_dir(node.root.holds()).unwrap().count(), 0);
    // A chain that no window of the policy takes is left as it is.
    assert_eq!(
        fold_running(&node.root, &node.drive("one"), "room", policy).unwrap(),
        0
    );
}
