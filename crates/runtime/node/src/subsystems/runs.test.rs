#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ops::Range;

use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::{RunSource, RunTable};

use super::{VMM_MAPPINGS, derive, mapping_bound_mib, run_cap};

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

/// One range of blocks of the base that hold data.
fn blocks(first: u64, end: u64) -> Vec<std::ops::Range<u64>> {
    std::iter::once(first..end).collect()
}

fn runs_of(table: &RunTable) -> Vec<(u64, u64, RunSource)> {
    table
        .runs
        .iter()
        .map(|run| (run.first / BLOCK, run.length / BLOCK, run.source))
        .collect()
}

#[test]
fn a_layer_owns_its_zeros_between_its_data_and_zero_runs_join_over_base_holes() {
    let layer = map(&[
        (1, Ownership::Data),
        (2, Ownership::Zero),
        (3, Ownership::Data),
        (6, Ownership::Zero),
        (9, Ownership::Zero),
    ]);
    // Without the base's holes the zero runs stay apart.
    let table = derive(std::slice::from_ref(&layer), &[0], SIZE);
    assert_eq!(
        runs_of(&table),
        vec![
            (1, 3, RunSource::Layer(1)),
            (6, 1, RunSource::Zero),
            (9, 1, RunSource::Zero),
        ]
    );
    // Apart only by holes of the base, they are one zero run; base data keeps them apart.
    let holes = super::derive_over(std::slice::from_ref(&layer), &[0], SIZE, Some(&[]));
    assert_eq!(
        runs_of(&holes),
        vec![(1, 3, RunSource::Layer(1)), (6, 4, RunSource::Zero)]
    );
    let data = super::derive_over(
        std::slice::from_ref(&layer),
        &[0],
        SIZE,
        Some(&blocks(8, 9)),
    );
    assert_eq!(runs_of(&data).len(), 3);
}

#[test]
fn the_run_cap_is_a_function_of_the_memory_size() {
    assert_eq!(super::run_cap(512 << 20), 1024);
    assert_eq!(super::run_cap(4 << 30), 1024);
    assert_eq!(super::run_cap(8 << 30), 2048);
    assert_eq!(super::run_cap(64 << 30), 16_384);
}

/// Applies `plan` to `writer` as a seal does: copies made data, zero marks made zero.
fn applied(writer: &OwnershipMap, plan: &super::RunPlan) -> OwnershipMap {
    let mut writer = writer.clone();
    for range in &plan.copy {
        writer.set_range(range.clone(), Ownership::Data).unwrap();
    }
    for range in &plan.zero {
        writer.set_range(range.clone(), Ownership::Zero).unwrap();
    }
    writer
}

#[test]
fn a_join_merges_the_writers_runs_over_a_cheap_gap_and_not_over_a_dear_one() {
    // The writer's pages 0, 4 (three base pages apart) and 12 (seven apart).
    let writer = map(&[
        (0, Ownership::Data),
        (4, Ownership::Data),
        (12, Ownership::Data),
    ]);
    let base = blocks(0, 16);
    let plan = plan_of(&writer, &[], &base, 16, 1024, super::JOIN_PAGES);
    assert_eq!(plan.copy, vec![1..4]);
    assert_eq!((plan.merged_from, plan.joined_pages()), (3, 3));
    assert!(plan.zero.is_empty());
    assert_eq!(plan.runs, 2);
    let table = derive(&[applied(&writer, &plan)], &[0], SIZE);
    assert_eq!(table.runs.len(), 2);
    // A held capture joins nothing below the cap.
    let held = plan_of(&writer, &[], &base, 16, 1024, 0);
    assert_eq!(
        held,
        super::RunPlan {
            runs: 3,
            merged_from: 3,
            ..Default::default()
        }
    );
    // Over holes of the base, the gap is marked zero, not copied.
    let holes = plan_of(&writer, &[], &[], 16, 1024, super::JOIN_PAGES);
    assert_eq!(holes.zero, vec![1..4]);
    assert!(holes.copy.is_empty());
}

#[test]
fn the_cap_merges_the_cheapest_first_and_copies_lower_layers_into_the_writer() {
    // A lower layer's data at 2..4 and 10; the writer at 0, 6 and 14; base data everywhere.
    let lower = map(&[
        (2, Ownership::Data),
        (3, Ownership::Data),
        (10, Ownership::Data),
    ]);
    let writer = map(&[
        (0, Ownership::Data),
        (6, Ownership::Data),
        (14, Ownership::Data),
    ]);
    let base = blocks(0, 16);
    let lowers = std::slice::from_ref(&lower);
    let before = derive(&[writer.clone(), lower.clone()], &[0, 0], SIZE);
    assert_eq!(before.runs.len(), 5);
    // A cap of 3 and no join: the two cheapest merges (two pages each: 0 with the lower 2..4
    // over page 1, ...) take the count to the cap.
    let plan = plan_of(&writer, lowers, &base, 16, 3, 0);
    assert_eq!(plan.runs, 3);
    assert_eq!(plan.merged_from, 5);
    let after = derive(&[applied(&writer, &plan), lower.clone()], &[0, 0], SIZE);
    assert_eq!(after.runs.len(), 3);
    let copied: u64 = plan.copy.iter().map(|range| range.end - range.start).sum();
    assert!(copied <= 6, "{plan:?}");
    // A cap of 1 makes one run of the writer's from its first page to its last.
    let one = plan_of(&writer, lowers, &base, 16, 1, 0);
    assert_eq!(one.runs, 1);
    assert_eq!(one.copy, vec![1..6, 7..14]);
    let after = derive(&[applied(&writer, &one), lower], &[0, 0], SIZE);
    assert_eq!(runs_of(&after), vec![(0, 15, RunSource::Layer(1))]);
}

#[test]
fn zero_runs_over_a_gap_without_base_data_merge_for_nothing_and_stay_zero() {
    let lower = map(&[(3, Ownership::Zero), (9, Ownership::Zero)]);
    let writer = map(&[(0, Ownership::Data)]);
    // Data in the base only at page 1: the zero runs at 3 and 9 are apart by holes.
    let base = blocks(1, 2);
    let plan = plan_of(&writer, std::slice::from_ref(&lower), &base, 16, 1024, 0);
    assert!(plan.copy.is_empty() && plan.zero.is_empty(), "{plan:?}");
    assert_eq!(plan.runs, 2);
}

/// The writer's page 0, a lower layer's data at 4..6 and zero at 13, base data everywhere; the
/// guest gave back 4..6 (over the layer), 9..11 (over base data) and 13 (already zero below).
fn given_back_chain() -> (OwnershipMap, OwnershipMap, Vec<std::ops::Range<u64>>) {
    let writer = map(&[(0, Ownership::Data)]);
    let lower = map(&[
        (4, Ownership::Data),
        (5, Ownership::Data),
        (13, Ownership::Zero),
    ]);
    (writer, lower, vec![4..6, 9..11, 13..14])
}

#[test]
fn given_back_pages_over_data_are_marked_zero_and_those_already_zero_below_stay() {
    let (writer, lower, given_back) = given_back_chain();
    let base = blocks(0, 16);
    let lowers = std::slice::from_ref(&lower);
    let plan = super::plan_with(&writer, lowers, &base, 16, 1024, 0, &given_back);
    assert!(plan.copy.is_empty(), "{plan:?}");
    assert_eq!(plan.zero, vec![4..6, 9..11]);
    // The writer's page, its zeros over the layer and over the base, the layer's zero.
    assert_eq!(plan.runs, 4);
    let table = derive_over(&[applied(&writer, &plan), lower], &[0, 0], &base);
    assert_eq!(
        runs_of(&table),
        vec![
            (0, 1, RunSource::Layer(1)),
            (4, 2, RunSource::Zero),
            (9, 2, RunSource::Zero),
            (13, 1, RunSource::Zero),
        ]
    );
}

#[test]
fn above_the_cap_given_back_spans_over_base_data_go_back_to_the_base_first() {
    let (writer, lower, given_back) = given_back_chain();
    let base = blocks(0, 16);
    let lowers = std::slice::from_ref(&lower);
    // Four runs, a cap of two: the span over base data goes back to the base at no cost (its
    // pages read the base again, which the guest gave back), then the cheapest merge joins the
    // writer's page with its zeros over the layer.
    let plan = super::plan_with(&writer, lowers, &base, 16, 2, 0, &given_back);
    assert_eq!(plan.runs, 2);
    assert_eq!(plan.zero, vec![4..6]);
    assert_eq!(plan.copy, vec![1..4]);
    let table = derive_over(&[applied(&writer, &plan), lower.clone()], &[0, 0], &base);
    assert_eq!(
        runs_of(&table),
        vec![(0, 6, RunSource::Layer(1)), (13, 1, RunSource::Zero)]
    );
    // A span the guest gave back over a layer never goes back: the layer's data would show.
    let over_layer = super::plan_with(&writer, lowers, &base, 16, 2, 0, &blocks(4, 6));
    assert_eq!(over_layer.zero, vec![4..6]);
}

#[test]
fn a_page_the_writer_holds_is_never_marked_though_named_given_back() {
    let writer = map(&[(2, Ownership::Data)]);
    let base = blocks(0, 16);
    let plan = super::plan_with(&writer, &[], &base, 16, 1024, 0, &blocks(1, 4));
    assert_eq!(plan.zero, vec![1..2, 3..4]);
    assert!(plan.copy.is_empty());
}

fn derive_over(maps: &[OwnershipMap], offsets: &[u64], base: &[std::ops::Range<u64>]) -> RunTable {
    super::derive_over(maps, offsets, SIZE, Some(base))
}

/// A plan with no given-back pages.
fn plan_of(
    writer: &OwnershipMap,
    below: &[OwnershipMap],
    base: &[std::ops::Range<u64>],
    blocks: u64,
    cap: u64,
    join: u64,
) -> super::RunPlan {
    super::plan_with(writer, below, base, blocks, cap, join, &[])
}

#[test]
fn a_parts_runs_map_its_device_at_each_range_s_packed_place() {
    // The part owns 2..5 as data with 5..7 zero (one range with data), 10..12 zero alone (no
    // data: not packed), and 20..22 as data.
    let mut part = OwnershipMap::new(32 * BLOCK).unwrap();
    part.set_range(2..5, Ownership::Data).unwrap();
    part.set_range(5..7, Ownership::Zero).unwrap();
    part.set_range(10..12, Ownership::Zero).unwrap();
    part.set_range(20..22, Ownership::Data).unwrap();
    let packing = super::Packing::of(&part);
    assert_eq!(packing.device_block(2), Some(0));
    assert_eq!(packing.device_block(6), Some(4));
    assert_eq!(packing.device_block(10), None);
    assert_eq!(packing.device_block(20), Some(5));
    assert_eq!(packing.device_block(21), Some(6));
    assert_eq!(packing.device_block(30), None);

    // A newer layer splits the first range: the part's run after it maps from its packed place.
    let mut top = OwnershipMap::new(32 * BLOCK).unwrap();
    top.set(3, Ownership::Data).unwrap();
    let table = super::derive_placed(
        &[top, part],
        &[
            super::Place::Payload(1 << 20),
            super::Place::Packed(packing),
        ],
        32 * BLOCK,
        None,
    );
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
            (2, 1, RunSource::Layer(2), 0),
            (3, 1, RunSource::Layer(1), (1 << 20) + 3 * BLOCK),
            (4, 3, RunSource::Layer(2), 2 * BLOCK),
            (10, 2, RunSource::Zero, 0),
            (20, 2, RunSource::Layer(2), 5 * BLOCK),
        ]
    );
}

/// A number below `below`, the next of the sequence that `random` stands in.
fn next(random: &mut u64, below: u64) -> u64 {
    *random = random.wrapping_mul(0xD134_2543_DE82_EF95).wrapping_add(1);
    (*random >> 33) % below
}

/// A sealed layer of the model: the pages that it owns, what each page of its file reads as, and
/// whether a device that holds its ranges packed serves it.
#[derive(Clone)]
struct Layer {
    map: OwnershipMap,
    pages: Vec<u32>,
    packed: bool,
}

/// The page `page` as the newest of `layers` that owns it holds it, else as the base does.
fn walked(base: &[u32], layers: &[Layer], page: usize) -> u32 {
    let owner = layers
        .iter()
        .find(|layer| layer.map.get(page as u64) != Some(Ownership::Inherit));
    owner.map_or(base[page], |layer| layer.pages[page])
}

/// The guest's memory as a restore maps it by the table of `layers`, whose runs are counted.
fn mapped(base: &[u32], base_data: Option<&[Range<u64>]>, layers: &[Layer]) -> (Vec<u32>, usize) {
    const PAYLOAD: u64 = 1 << 30;
    let maps: Vec<_> = layers.iter().map(|layer| layer.map.clone()).collect();
    let places: Vec<_> = (layers.iter())
        .map(|layer| match layer.packed {
            true => super::Place::Packed(super::Packing::of(&layer.map)),
            false => super::Place::Payload(PAYLOAD),
        })
        .collect();
    let table = super::derive_placed(&maps, &places, base.len() as u64 * BLOCK, base_data);
    // The rules that a table's reader checks: runs in order, none over another, none empty.
    table.validate().unwrap();
    let mut memory = base.to_vec();
    for run in &table.runs {
        for at in 0..run.length / BLOCK {
            let page = (run.first / BLOCK + at) as usize;
            memory[page] = match run.source {
                RunSource::Zero => 0,
                RunSource::Layer(number) => {
                    let layer = &layers[number as usize - 1];
                    if layer.packed {
                        let device = super::Packing::of(&layer.map);
                        let held = (0..base.len() as u64).find(|page| {
                            device.device_block(*page) == Some(run.offset / BLOCK + at)
                        });
                        layer.pages[held.unwrap() as usize]
                    } else {
                        layer.pages[((run.offset - PAYLOAD) / BLOCK + at) as usize]
                    }
                }
            };
        }
    }
    (memory, table.runs.len())
}

/// The oldest `count` of `layers` as one, each page the newest of them's.
fn folded(layers: &mut Vec<Layer>, count: usize) {
    let oldest = layers.split_off(layers.len() - count);
    let pages = oldest[0].pages.len();
    let mut map = OwnershipMap::new(pages as u64 * BLOCK).unwrap();
    for page in 0..pages as u64 {
        let owner = (oldest.iter())
            .map(|layer| layer.map.get(page).unwrap())
            .find(|owner| *owner != Ownership::Inherit);
        if let Some(owner) = owner {
            map.set(page, owner).unwrap();
        }
    }
    let pages = (0..pages).map(|page| walked(&vec![0; pages], &oldest, page));
    layers.push(Layer {
        pages: pages.collect(),
        map,
        packed: false,
    });
}

/// The pages `pages` as ranges.
fn ranges(pages: impl IntoIterator<Item = u64>) -> Vec<Range<u64>> {
    let mut ranges = Vec::new();
    for page in pages {
        super::push_block(&mut ranges, page);
    }
    ranges
}

/// Captures of random pages, folds, publications and restores: after each, what the table maps is
/// what a walk of the layers finds and what the guest had. A wrong run is a guest's memory lost
/// in silence.
#[test]
fn a_guest_restored_by_the_table_has_the_memory_that_it_was_captured_with() {
    const PAGES: u64 = 256;
    for seed in 1..=48u64 {
        let random = &mut seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let cap = 4 + next(random, 24);
        let join = next(random, 6);
        let mut base = vec![0u32; PAGES as usize];
        for _ in 0..next(random, 12) {
            let first = next(random, PAGES);
            let end = (first + 1 + next(random, 24)).min(PAGES);
            for page in first..end {
                base[page as usize] = 1 + page as u32;
            }
        }
        let base_data = ranges((0..PAGES).filter(|page| base[*page as usize] != 0));
        let mut layers: Vec<Layer> = Vec::new();
        let mut memory = base.clone();
        let mut value = 1 << 16;
        for step in 0..12 {
            // The guest writes pages, zeros among them, and gives pages back.
            let mut written = std::collections::BTreeMap::new();
            let mut given = std::collections::BTreeSet::new();
            for _ in 0..=next(random, 24) {
                let first = next(random, PAGES);
                let end = (first + 1 + next(random, 8)).min(PAGES);
                let gives_back = next(random, 4) == 0;
                for page in first..end {
                    value += 1;
                    let wrote = if next(random, 8) == 0 { 0 } else { value };
                    if gives_back {
                        written.remove(&page);
                        given.insert(page);
                    } else {
                        given.remove(&page);
                        written.insert(page, wrote);
                        memory[page as usize] = wrote;
                    }
                }
            }
            // The seal of the capture.
            let mut writer = OwnershipMap::new(PAGES * BLOCK).unwrap();
            let mut pages = vec![0u32; PAGES as usize];
            for (page, wrote) in &written {
                writer.set(*page, Ownership::Data).unwrap();
                pages[*page as usize] = *wrote;
            }
            let below: Vec<_> = layers.iter().map(|layer| layer.map.clone()).collect();
            let given_back = ranges(given.iter().copied());
            let plan = super::plan_with(&writer, &below, &base_data, PAGES, cap, join, &given_back);
            for page in plan.copy.iter().cloned().flatten() {
                assert!(
                    !written.contains_key(&page),
                    "seed {seed}: a written page is copied over"
                );
                pages[page as usize] = walked(&base, &layers, page as usize);
            }
            for page in plan.zero.iter().cloned().flatten() {
                assert!(
                    !written.contains_key(&page),
                    "seed {seed}: a written page is zeroed"
                );
            }
            layers.insert(
                0,
                Layer {
                    map: applied(&writer, &plan),
                    pages,
                    packed: false,
                },
            );
            let (restored, runs) = mapped(&base, Some(&base_data), &layers);
            assert_eq!(
                runs as u64, plan.runs,
                "seed {seed} step {step}: the runs planned"
            );
            assert!(
                runs as u64 <= cap,
                "seed {seed} step {step}: {runs} runs over {cap}"
            );
            for page in 0..PAGES {
                let at = page as usize;
                let shown = restored[at];
                assert_eq!(
                    shown,
                    walked(&base, &layers, at),
                    "seed {seed} step {step} page {page}"
                );
                if given.contains(&page) {
                    // Nobody relies on what it holds; it is never another guest's or an older page.
                    assert!(
                        shown == 0 || shown == base[at],
                        "seed {seed} step {step} page {page}"
                    );
                } else {
                    assert_eq!(shown, memory[at], "seed {seed} step {step} page {page}");
                }
            }
            memory.clone_from(&restored);
            // A fold of the oldest layers, and a publication, after which the oldest is served by a
            // device: neither changes what a restore maps, with the base's holes known or not.
            if layers.len() > 1 && next(random, 3) == 0 {
                let count = 2 + next(random, layers.len() as u64 - 1) as usize;
                folded(&mut layers, count);
            }
            if next(random, 3) == 0 {
                layers.last_mut().unwrap().packed = true;
            }
            assert!(
                mapped(&base, Some(&base_data), &layers).0 == memory,
                "seed {seed} step {step}"
            );
            assert!(
                mapped(&base, None, &layers).0 == memory,
                "seed {seed} step {step}"
            );
        }
    }
}

#[test]
fn the_mapping_bound_is_the_largest_guest_whose_mappings_fit() {
    const REPORTED: Option<u64> = Some(256 << 10);
    // The count a node's sysctl sets, and the kernel's own.
    assert_eq!(mapping_bound_mib(1_048_576, REPORTED) / 1024, 227);
    assert_eq!(mapping_bound_mib(65_530, REPORTED) / 1024, 13);
    // A VMM that gives memory back with no mapping of its own holds larger ones.
    assert_eq!(
        mapping_bound_mib(65_530, None),
        4 * ((65_530 - VMM_MAPPINGS) / 2) + 3
    );
    // Below what the smallest guest's runs need, none fits.
    assert_eq!(mapping_bound_mib(3 * VMM_MAPPINGS - 1, None), 0);
    for limit in [10_000, 65_530, 1_048_576] {
        let bound = mapping_bound_mib(limit, REPORTED);
        let need = |mib: u64| VMM_MAPPINGS + 2 * run_cap(mib << 20) + 4 * mib;
        assert!(need(bound) <= limit && need(bound + 1) > limit);
    }
}
