use super::*;

fn file(level: u8, held: u64) -> ChainFile {
    ChainFile {
        name: String::new(),
        level,
        entered: false,
        inherited: false,
        held_bytes: held,
        zero_bytes: 0,
    }
}

/// The choice over `chain`, with `distinct` as the maps' answer for every run, and the runs
/// whose maps were read.
fn pick(chain: &[ChainFile], limits: FoldLimits, distinct: u64) -> (FoldPick, Vec<(usize, usize)>) {
    let mut asked = Vec::new();
    let pick = choose_fold(chain, limits, &mut |first, last| {
        asked.push((first, last));
        Some(distinct)
    });
    (pick, asked)
}

fn run(first: usize, last: usize, why: FoldWhy) -> FoldPick {
    FoldPick::Run { first, last, why }
}

#[test]
fn a_chain_that_the_sizes_clear_reads_no_map() {
    let limits = FoldLimits::default();
    assert_eq!(pick(&[], limits, 0), (FoldPick::None, vec![]));
    // Two files of one size hold at most 200 % of what is distinct.
    let chain = [file(0, 100), file(1, 100)];
    assert_eq!(pick(&chain, limits, 100), (FoldPick::None, vec![]));
}

#[test]
fn a_run_that_holds_more_than_twice_its_distinct_blocks_is_folded_whole() {
    let limits = FoldLimits::default();
    let chain = [file(0, 100), file(1, 100), file(2, 100)];
    assert_eq!(
        pick(&chain, limits, 100),
        (run(0, 2, FoldWhy::Garbage), vec![(0, 2)])
    );
    // The same sizes over blocks that are all distinct: the maps say that nothing is garbage.
    assert_eq!(pick(&chain, limits, 300), (FoldPick::None, vec![(0, 2)]));
    // At a lower share the same run goes.
    let tighter = FoldLimits {
        garbage_percent: 100,
        ..limits
    };
    assert_eq!(pick(&chain, tighter, 299).0, run(0, 2, FoldWhy::Garbage));
    // Maps that cannot be read now fold nothing.
    let none = choose_fold(&chain, limits, &mut |_, _| None);
    assert_eq!(none, FoldPick::None);
}

#[test]
fn a_garbage_run_stops_at_a_file_another_version_stands_on() {
    let mut chain: Vec<ChainFile> = (0..5).map(|i| file(i % 2, 100)).collect();
    chain[2].entered = true;
    // The two files above the entered one are no run to fold; the entered one heads the next.
    assert_eq!(
        pick(&chain, FoldLimits::default(), 100),
        (run(2, 4, FoldWhy::Garbage), vec![(2, 4)])
    );
}

#[test]
fn a_clone_leaves_the_files_it_began_with_until_it_is_over_its_space() {
    let mut chain: Vec<ChainFile> = (0..4).map(|i| file(i % 2, 100)).collect();
    chain[2].inherited = true;
    chain[3].inherited = true;
    let limits = FoldLimits::default();
    assert_eq!(pick(&chain, limits, 100), (FoldPick::None, vec![]));
    let over = FoldLimits {
        inherited_too: true,
        ..limits
    };
    assert_eq!(pick(&chain, over, 100).0, run(0, 3, FoldWhy::Garbage));
}

#[test]
fn data_under_newer_zeros_is_garbage() {
    let limits = FoldLimits::default();
    // The guest wrote 400 and then discarded them all.
    let discard = ChainFile {
        zero_bytes: 400,
        ..file(0, 0)
    };
    let chain = [discard.clone(), file(1, 400)];
    assert_eq!(
        pick(&chain, limits, 0),
        (run(0, 1, FoldWhy::Garbage), vec![(0, 1)])
    );
    // Zeros alone hold nothing to give back.
    let zeros = [
        discard.clone(),
        ChainFile {
            level: 1,
            ..discard
        },
    ];
    assert_eq!(pick(&zeros, limits, 0), (FoldPick::None, vec![]));
}

#[test]
fn six_neighbours_of_one_level_fold_for_depth_whoever_stands_on_them() {
    let limits = FoldLimits::default();
    let five: Vec<ChainFile> = (0..5).map(|_| file(0, 0)).collect();
    assert_eq!(pick(&five, limits, 0).0, FoldPick::None);
    let mut chain: Vec<ChainFile> = vec![file(0, 0)];
    chain.extend((0..6).map(|_| file(1, 0)));
    chain[3].entered = true;
    chain[4].inherited = true;
    assert_eq!(pick(&chain, limits, 0).0, run(1, 6, FoldWhy::Depth));
}

#[test]
fn a_chain_of_more_files_than_the_engine_reads_folds_its_oldest() {
    let limits = FoldLimits::default();
    // Levels that never make six equal neighbours.
    let chain =
        |files: usize| -> Vec<ChainFile> { (0..files).map(|i| file((i % 2) as u8, 0)).collect() };
    assert_eq!(pick(&chain(28), limits, 0).0, FoldPick::None);
    assert_eq!(pick(&chain(29), limits, 0).0, run(27, 28, FoldWhy::Count));
    assert_eq!(pick(&chain(31), limits, 0).0, run(27, 30, FoldWhy::Count));
    // An imported file at the bottom stays out.
    let mut imported = chain(29);
    imported[28].level = IMPORTED_LEVEL;
    assert_eq!(pick(&imported, limits, 0).0, run(26, 27, FoldWhy::Count));
}

#[test]
fn takes_that_each_change_another_block_fold_by_sixes() {
    // No rule drops a version, so every file is entered and nothing is garbage.
    let limits = FoldLimits::default();
    let mut chain: Vec<ChainFile> = Vec::new();
    let mut after = std::collections::BTreeMap::new();
    for take in 1..=36u32 {
        let mut newest = file(0, 100);
        newest.entered = true;
        chain.insert(0, newest);
        while let FoldPick::Run { first, last, why } = pick(&chain, limits, u64::MAX).0 {
            assert_eq!(why, FoldWhy::Depth);
            let level = chain[first..=last].iter().map(|f| f.level).max().unwrap() + 1;
            let held = chain[first..=last].iter().map(|f| f.held_bytes).sum();
            chain.drain(first..=last);
            let mut fold = file(level, held);
            fold.entered = true;
            chain.insert(first, fold);
        }
        after.insert(take, chain.iter().map(|f| f.level).collect::<Vec<u8>>());
    }
    assert_eq!(after[&5], [0, 0, 0, 0, 0]);
    assert_eq!(after[&6], [1]);
    assert_eq!(after[&7], [0, 1]);
    assert_eq!(after[&12], [1, 1]);
    assert_eq!(after[&36], [2]);
}
