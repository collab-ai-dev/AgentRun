use std::fs;

use super::*;
use crate::chain::ChainReader;
use crate::cut::Cut;
use crate::error::ChainError;
use crate::hold::Hold;
use crate::testing::{BLOCK, EngineUpdater, node};

fn windows(levels: &[u8]) -> Vec<(usize, usize)> {
    FoldPolicy::default()
        .plan(levels)
        .into_iter()
        .map(|w| (w.newest, w.oldest))
        .collect()
}

#[test]
fn a_tier_folds_the_whole_first_run_of_its_lowest_full_level() {
    assert!(windows(&[0, 0, 0]).is_empty());
    assert_eq!(windows(&[0, 0, 0, 0]), [(0, 3)]);
    assert_eq!(windows(&[0, 0, 0, 0, 0, 1]), [(0, 4)]);
    // The fold cascades into the next level.
    assert_eq!(windows(&[0, 0, 0, 0, 1, 1, 1]), [(0, 3), (0, 3)]);
    assert_eq!(windows(&[0, 1, 1, 1, 1, 2]), [(1, 4)]);
}

#[test]
fn a_stop_folds_nothing_but_the_oldest_deltas_of_a_hold_too_deep_to_lay_out() {
    let most = crate::LAY_OUT_MOST;
    assert_eq!(FoldPolicy::STOP.plan(&[0; 16]), []);
    assert_eq!(FoldPolicy::STOP.plan(&vec![0; most]), []);
    let oldest = FoldWindow {
        newest: most - 1,
        oldest: most,
    };
    assert_eq!(FoldPolicy::STOP.plan(&vec![0; most + 1]), [oldest]);
}

#[test]
fn a_policy_keeps_no_hold_that_a_restore_cannot_lay_out() {
    let most = crate::hold::LAY_OUT_MOST;
    assert_eq!(most, 30);
    assert_eq!(
        FoldPolicy::new(3, most).unwrap(),
        FoldPolicy {
            fanin: 3,
            hold_most: most
        }
    );
    for (fanin, hold_most) in [(1, 16), (4, 0), (4, most + 1)] {
        assert!(FoldPolicy::new(fanin, hold_most).is_err());
    }
}

#[test]
fn past_hold_most_the_oldest_deltas_fold_so_that_hold_most_remain() {
    let levels = [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5];
    assert_eq!(levels.len(), 17);
    // A hold 17 deep folds 2.
    assert_eq!(windows(&levels), [(15, 16)]);
    assert!(windows(&levels[..16]).is_empty());
    let narrow = FoldPolicy {
        fanin: 1,
        hold_most: 3,
    };
    // A fan-in below 2 takes runs of 2.
    let plan = narrow.plan(&[0, 0, 1, 2, 3]);
    assert!(!plan.is_empty());
}

#[test]
fn no_fold_of_a_capture_takes_an_import_in() {
    let import = IMPORTED_LEVEL;
    // The tier above it folds and leaves it where it is.
    assert_eq!(windows(&[0, 0, 0, 0, import]), [(0, 3)]);
    let narrow = FoldPolicy {
        fanin: 9,
        hold_most: 3,
    };
    let plan = |levels: &[u8]| -> Vec<(usize, usize)> {
        let windows = narrow.plan(levels).into_iter();
        windows.map(|w| (w.newest, w.oldest)).collect()
    };
    // Three remain: the newest, the fold and the import.
    assert_eq!(plan(&[0, 1, 2, 3, import]), [(1, 3)]);
    assert_eq!(plan(&[0, 1, import]), []);
    assert_eq!(plan(&[0, 1, 2, 3, 4]), [(2, 4)]);
    let one = FoldPolicy {
        fanin: 9,
        hold_most: 1,
    };
    assert!(one.plan(&[0, import]).is_empty());
    assert_eq!(folded_level(0), 1);
    assert_eq!(folded_level(import - 1), import - 1);
    assert_eq!(folded_level(import), import);
}

#[test]
fn tiers_of_four_copy_each_block_about_six_times() {
    // 4,096 captures of distinct blocks: each fold copies the blocks of the deltas it folds.
    let policy = FoldPolicy::default();
    let mut chain: Vec<(u8, Vec<u32>)> = Vec::new();
    let mut copies = vec![0u32; 4096];
    for capture in 0..4096u32 {
        chain.insert(0, (0, vec![capture]));
        let levels: Vec<u8> = chain.iter().map(|(l, _)| *l).collect();
        for window in policy.plan(&levels) {
            let folded: Vec<(u8, Vec<u32>)> = chain.drain(window.newest..=window.oldest).collect();
            let level = folded.iter().map(|(l, _)| *l).max().unwrap() + 1;
            let blocks: Vec<u32> = folded.into_iter().flat_map(|(_, b)| b).collect();
            for block in &blocks {
                copies[*block as usize] += 1;
            }
            chain.insert(window.newest, (level, blocks));
        }
        assert!(chain.len() <= policy.hold_most, "{}", chain.len());
    }
    let mean = copies.iter().map(|c| f64::from(*c)).sum::<f64>() / 4096.0;
    assert!(mean <= 6.5, "{mean}");
    assert!(copies.iter().all(|c| *c <= 7));
}

/// A hold of four deltas of drive 0 of `vm`, written with overlapping writes and zeros, and
/// the bytes the chain reads.
fn four_deltas(node: &crate::testing::Node) -> (Hold, Vec<u8>) {
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    for i in 0..4u64 {
        updater
            .engine
            .write(i * BLOCK, &[i as u8 + 1; 8192])
            .unwrap();
        updater.engine.discard((i + 8) * BLOCK, BLOCK).unwrap();
        updater
            .engine
            .write(9 * BLOCK, &[0x40 + i as u8; 4096])
            .unwrap();
        Cut::run(&drive, &format!("d{i}.d0.cow"), false, &mut updater).unwrap();
    }
    let hold = Hold::create(&node.root, "h", &node.checkpoint("h")).unwrap();
    hold.link_chain(drive.vm().path(), "d3.d0.cow").unwrap();
    let bytes = updater.read_all();
    (hold, bytes)
}

fn read_hold(node: &crate::testing::Node, hold: &Hold, head: &str) -> Vec<u8> {
    let chain = hold.chain(head).unwrap();
    let reader = ChainReader::open(&chain, &node.base).unwrap();
    let mut buf = vec![0u8; reader.size() as usize];
    reader.read(0, &mut buf).unwrap();
    buf
}

#[test]
fn a_fold_reads_as_the_deltas_it_folds() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let chain = hold.chain("d3.d0.cow").unwrap();
    let counted = crate::METRICS.folds();
    let middle = fold_window(
        &node.root.merging(),
        hold.dir(),
        &chain,
        FoldWindow {
            newest: 1,
            oldest: 2,
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(middle.name, "d2.d0.cow");
    let folds = crate::METRICS.folds();
    assert!(folds.0 > counted.0 && folds.1 >= counted.1 + middle.copied_blocks * BLOCK);
    assert_eq!(middle.folded, ["d2.d0.cow", "d1.d0.cow"]);
    assert_eq!(middle.level, 1);
    assert!(!hold.dir().join("d1.d0.cow").exists());
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(hold.dir().join("d2.d0.cow"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o440);
    }
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    let chain = hold.chain("d3.d0.cow").unwrap();
    let levels: Vec<u8> = chain.sealed().iter().map(|s| s.level()).collect();
    assert_eq!(levels, [0, 1, 0]);
    // The fold keeps the oldest folded delta's parent.
    assert_eq!(chain.sealed()[1].header.parent_name, "d0.d0.cow");
    let all = fold_window(
        &node.root.merging(),
        hold.dir(),
        &chain,
        FoldWindow {
            newest: 0,
            oldest: 2,
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(all.level, 2);
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    let chain = hold.chain("d3.d0.cow").unwrap();
    assert_eq!(chain.sealed().len(), 1);
    assert_eq!(chain.base().1, "drive-0.base");
    // Every block is copied once from its newest owner: blocks 0..5 and 9 are data.
    assert!(all.copied_blocks >= 6);
    assert_eq!(std::fs::read_dir(node.root.merging()).unwrap().count(), 0);
}

#[test]
fn a_failed_fold_leaves_the_hold_as_it_was() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let chain = hold.chain("d3.d0.cow").unwrap();
    let missing = node.root.path().join("no-merging");
    let error = fold_window(
        &missing,
        hold.dir(),
        &chain,
        FoldWindow {
            newest: 0,
            oldest: 3,
        },
        &|| false,
    );
    assert!(error.is_err());
    assert_eq!(hold.chain("d3.d0.cow").unwrap(), chain);
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    assert!(
        fold_window(
            &node.root.merging(),
            hold.dir(),
            &chain,
            FoldWindow {
                newest: 2,
                oldest: 2,
            },
            &|| false
        )
        .is_err()
    );
}

#[test]
fn a_fold_keeps_a_data_block_of_zeros_a_hole_and_reads_it_zero() {
    let node = node(16);
    let drive = node.drive("zeros");
    let mut updater = EngineUpdater::open(&drive);
    // The guest writes zeros as data (not a discard) over base blocks that hold bytes.
    updater
        .engine
        .write(2 * BLOCK, &[0; 2 * BLOCK as usize])
        .unwrap();
    updater
        .engine
        .write(6 * BLOCK, &[7; BLOCK as usize])
        .unwrap();
    Cut::run(&drive, "z0.d0.cow", false, &mut updater).unwrap();
    updater
        .engine
        .write(4 * BLOCK, &[0; BLOCK as usize])
        .unwrap();
    Cut::run(&drive, "z1.d0.cow", false, &mut updater).unwrap();
    let expected = updater.read_all();
    assert!(
        expected[2 * BLOCK as usize..5 * BLOCK as usize]
            .iter()
            .all(|b| *b == 0)
    );
    let hold = Hold::create(&node.root, "hz", &node.checkpoint("hz")).unwrap();
    hold.link_chain(drive.vm().path(), "z1.d0.cow").unwrap();
    let chain = hold.chain("z1.d0.cow").unwrap();
    let fold = fold_window(
        &node.root.merging(),
        hold.dir(),
        &chain,
        FoldWindow {
            newest: 0,
            oldest: 1,
        },
        &|| false,
    )
    .unwrap();
    assert_eq!(read_hold(&node, &hold, "z1.d0.cow"), expected);
    let map = crate::index::sealed_map(&hold.dir().join(&fold.name)).unwrap();
    for block in [2, 3, 4, 6] {
        assert_eq!(map.get(block), Some(agentrun_cow::Ownership::Data));
    }
    // Only the block of bytes holds an allocation (where the platform reports holes exactly).
    #[cfg(target_os = "linux")]
    {
        let file = std::fs::File::open(hold.dir().join(&fold.name)).unwrap();
        let header = crate::chain::header_of(&hold.dir().join(&fold.name)).unwrap();
        let payload = header.payload_offset();
        let runs =
            agentrun_block_sys::DataExtents::collect(&file, payload..header.file_length()).unwrap();
        let blocks: u64 = runs.iter().map(|r| (r.end - r.start) / BLOCK).sum();
        assert_eq!(blocks, 1, "{runs:?}");
    }
}

#[test]
fn a_fold_interrupted_at_each_step_leaves_the_hold_reading_the_same() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let chain = hold.chain("d3.d0.cow").unwrap();
    let window = FoldWindow {
        newest: 1,
        oldest: 3,
    };
    // Died while the fold was written: a partial file in `merging/`, which the start sweeps.
    let partial = node.root.merging().join(".d2.d0.cow.fold.0.0.tmp");
    fs::write(&partial, [0u8; 100]).unwrap();
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    assert_eq!(crate::recovery::sweep_merging(&node.root).unwrap().len(), 1);
    // Died after the rename, before the folded names went: the hold's names reach the fold,
    // which stands for the deltas it folded; the stale names are not on the chain.
    let kept: Vec<Vec<u8>> = ["d1.d0.cow", "d0.d0.cow"]
        .iter()
        .map(|name| fs::read(hold.dir().join(name)).unwrap())
        .collect();
    fold_window(&node.root.merging(), hold.dir(), &chain, window, &|| false).unwrap();
    for (name, bytes) in ["d1.d0.cow", "d0.d0.cow"].iter().zip(&kept) {
        fs::write(hold.dir().join(name), bytes).unwrap();
    }
    let folded = hold.chain("d3.d0.cow").unwrap();
    assert_eq!(folded.sealed().len(), 2);
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    // No index names the folded chain: one is built from its maps.
    assert!(crate::index::ensure_index(&folded).unwrap());
    assert!(crate::index::index_matches(
        &hold.chain("d3.d0.cow").unwrap()
    ));
    // The checkpoint was never published: its hold has no owner and the sweep removes it.
    fs::remove_dir(node.checkpoints.join("h")).unwrap();
    let removed = crate::recovery::sweep_orphan_holds(
        &node.root,
        std::time::Duration::ZERO,
        std::time::SystemTime::now(),
    )
    .unwrap();
    assert_eq!(removed, ["h"]);
}

#[test]
fn a_fold_that_is_left_leaves_nothing_of_itself() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let chain = hold.chain("d3.d0.cow").unwrap();
    let window = FoldWindow {
        newest: 0,
        oldest: 3,
    };
    let asked = std::cell::Cell::new(0);
    let left = || {
        asked.set(asked.get() + 1);
        asked.get() == 2
    };
    let error = fold_window(&node.root.merging(), hold.dir(), &chain, window, &left).unwrap_err();
    assert!(matches!(error, ChainError::FoldLeft { .. }), "{error:?}");
    assert_eq!(asked.get(), 2, "it copied one piece, and no other after");
    assert_eq!(fs::read_dir(node.root.merging()).unwrap().count(), 0);
    let stands = hold.chain("d3.d0.cow").unwrap();
    assert_eq!(stands.inodes(), chain.inodes());
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
}

#[test]
fn a_fold_apart_changes_no_name_and_its_placement_reads_the_same() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let dir = hold.dir();
    let chain = hold.chain("d3.d0.cow").unwrap();
    let names = |dir: &std::path::Path| {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let before = names(dir);
    let kept = dir.join(crate::names::memory_fold_name("d3.d0.cow"));
    let fold = fold_apart(
        &node.root.merging(),
        dir,
        &chain,
        FoldWindow {
            newest: 0,
            oldest: 3,
        },
        &kept,
    )
    .unwrap();
    assert_eq!(fold.folded.len(), 4);
    // Every name the chain had is still there, unchanged, beside the fold.
    let mut with_fold = before.clone();
    with_fold.push(crate::names::memory_fold_name("d3.d0.cow"));
    with_fold.sort();
    assert_eq!(names(dir), with_fold);
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    assert_eq!(hold.chain("d3.d0.cow").unwrap().sealed().len(), 4);
    assert_eq!(fs::read_dir(node.root.merging()).unwrap().count(), 0);

    // Placed: the fold stands in for the four deltas and reads the same.
    assert!(place_kept_fold(dir, "d3.d0.cow", &kept).unwrap());
    let chain = hold.chain("d3.d0.cow").unwrap();
    assert_eq!(chain.sealed().len(), 1);
    assert_eq!(chain.sealed()[0].inode, fold.inode);
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    for name in ["d0.d0.cow", "d1.d0.cow", "d2.d0.cow"] {
        assert!(!dir.join(name).exists(), "{name}");
    }
    // Nothing is kept apart any more.
    assert!(!place_kept_fold(dir, "d3.d0.cow", &kept).unwrap());
}

#[test]
fn a_kept_fold_placed_part_way_or_of_another_chain_leaves_the_chain_reading_the_same() {
    let node = node(16);
    let (hold, expected) = four_deltas(&node);
    let dir = hold.dir();
    let chain = hold.chain("d3.d0.cow").unwrap();
    let kept = dir.join(crate::names::memory_fold_name("d3.d0.cow"));
    // A fold of the three newest: its parent is d0.
    fold_apart(
        &node.root.merging(),
        dir,
        &chain,
        FoldWindow {
            newest: 0,
            oldest: 2,
        },
        &kept,
    )
    .unwrap();
    // A crash after the rename, before the folded names went: they are names no chain walks.
    fs::rename(&kept, dir.join("d3.d0.cow")).unwrap();
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
    let chain = hold.chain("d3.d0.cow").unwrap();
    assert_eq!(chain.sealed().len(), 2);
    assert_eq!(chain.sealed()[1].name, "d0.d0.cow");

    // A kept fold whose parent is no delta of the chain is removed, not placed.
    let other = dir.join(crate::names::memory_fold_name("d3.d0.cow"));
    fs::copy(dir.join("d3.d0.cow"), &other).unwrap();
    assert!(!place_kept_fold(dir, "d0.d0.cow", &other).unwrap());
    assert!(!other.exists());
    assert_eq!(read_hold(&node, &hold, "d3.d0.cow"), expected);
}

#[test]
fn the_folds_of_a_chain_write_at_most_what_the_deltas_they_take_hold() {
    let policy = FoldPolicy {
        fanin: 2,
        hold_most: 8,
    };
    assert_eq!(policy.bound(&[]), 0);
    assert_eq!(policy.bound(&[(0, 5)]), 0, "one delta folds with nothing");
    assert_eq!(policy.bound(&[(0, 5), (1, 7)]), 0, "nor do two levels");
    assert_eq!(policy.bound(&[(0, 5), (0, 7)]), 12);
    // The fold of the two newest is of the third's level, and the next fold takes both.
    assert_eq!(policy.bound(&[(0, 5), (0, 7), (1, 100)]), 12 + 112);
    // The import at the bottom, a whole disk, is in no fold.
    let imported = [(0, 5), (0, 7), (IMPORTED_LEVEL, 1 << 40)];
    assert_eq!(policy.bound(&imported), 12);
}
