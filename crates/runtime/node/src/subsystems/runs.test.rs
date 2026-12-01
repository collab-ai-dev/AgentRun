#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::{RunSource, RunTable};

use super::derive;

const SIZE: u64 = 16 * BLOCK;

fn map(owned: &[(u64, Ownership)]) -> OwnershipMap {
    let mut map = OwnershipMap::new(SIZE).unwrap();
    for (block, ownership) in owned {
        map.set(*block, *ownership).unwrap();
    }
    map
}

#[test]
fn no_layer_owns_nothing_and_every_page_maps_the_base() {
    let table = derive(&[map(&[])], &[8192], SIZE);
    assert!(table.runs.is_empty());
    assert_eq!(table.layers, 1);
    assert_eq!(table.file_size, SIZE);
}

#[test]
fn the_newest_owner_of_a_page_wins_and_runs_join() {
    let newest = map(&[
        (2, Ownership::Data),
        (3, Ownership::Data),
        (8, Ownership::Zero),
    ]);
    let oldest = map(&[
        (3, Ownership::Data),
        (4, Ownership::Data),
        (8, Ownership::Data),
        (9, Ownership::Zero),
    ]);
    let table = derive(&[newest, oldest], &[4 * BLOCK, 7 * BLOCK], SIZE);
    let runs: Vec<(u64, u64, RunSource, u64)> = table
        .runs
        .iter()
        .map(|run| {
            (
                run.first / BLOCK,
                run.length / BLOCK,
                run.source,
                run.offset,
            )
        })
        .collect();
    assert_eq!(
        runs,
        vec![
            (2, 2, RunSource::Layer(1), 4 * BLOCK + 2 * BLOCK),
            (4, 1, RunSource::Layer(2), 7 * BLOCK + 4 * BLOCK),
            (8, 2, RunSource::Zero, 0),
        ]
    );
    // The table encodes and decodes as the format says.
    let bytes = table.encode().unwrap();
    assert_eq!(RunTable::decode(&bytes).unwrap(), table);
}
