use super::*;
use crate::chain::ChainReader;
use crate::cut::Cut;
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
    let middle = fold_window(
        &node.root.merging(),
        hold.dir(),
        &chain,
        FoldWindow {
            newest: 1,
            oldest: 2,
        },
    )
    .unwrap();
    assert_eq!(middle.name, "d2.d0.cow");
    assert_eq!(middle.folded, ["d2.d0.cow", "d1.d0.cow"]);
    assert_eq!(middle.level, 1);
    assert!(!hold.dir().join("d1.d0.cow").exists());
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
        )
        .is_err()
    );
}
