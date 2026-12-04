use std::collections::BTreeMap;

use super::*;

/// A small deterministic generator, so a failing seed reruns the same steps.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// The model: each mapped page's protection, object and offset.
type Model = BTreeMap<u64, (u32, u64, u64)>;

const BASE: u64 = LOWEST;
const PAGES: u64 = 96;

fn shared(start: u64, end: u64, prot: u32, object: u64, offset: u64) -> Mapping {
    Mapping {
        shared: true,
        backing: Backing::Shared { object },
        offset,
        ..Mapping::anon(start, end, prot)
    }
}

fn model_of(map: &AddressMap) -> Model {
    let mut model = Model::new();
    for m in map.iter() {
        let object = match m.backing {
            Backing::Shared { object } => object,
            _ => 0,
        };
        let mut a = m.start;
        while a < m.end {
            model.insert(a, (m.prot, object, m.offset + (a - m.start)));
            a += PAGE;
        }
    }
    model
}

fn model_cut(model: &mut Model, start: u64, end: u64) -> u64 {
    let keys: Vec<u64> = model.range(start..end).map(|(&k, _)| k).collect();
    for k in &keys {
        model.remove(k);
    }
    keys.len() as u64 * PAGE
}

#[test]
fn the_record_follows_a_model_under_random_changes() {
    for seed in 1..=200u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut map = AddressMap::new(Vec::new());
        let mut model = Model::new();
        let mut next_object = 1;
        for step in 0..300 {
            let s = BASE + rng.below(PAGES) * PAGE;
            let len = (1 + rng.below(12)) * PAGE;
            let e = (s + len).min(BASE + PAGES * PAGE);
            let prot = rng.below(8) as u32;
            match rng.below(7) {
                // A fixed map: cut, then insert.
                0 | 1 => {
                    let removed = map.cut(s, e);
                    assert_eq!(
                        removed,
                        model_cut(&mut model, s, e),
                        "seed {seed} step {step}"
                    );
                    let object = next_object;
                    next_object += 1;
                    assert!(map.insert(shared(s, e, prot, object, 0x10_0000)));
                    let mut a = s;
                    while a < e {
                        model.insert(a, (prot, object, 0x10_0000 + (a - s)));
                        a += PAGE;
                    }
                }
                // A placed map: wherever the search finds room.
                2 => {
                    if let Some(at) = map.find_free(len, BASE + PAGES * PAGE) {
                        assert!(at >= BASE && at + len <= BASE + PAGES * PAGE);
                        assert!(map.free(at, at + len), "seed {seed} step {step}");
                        let object = next_object;
                        next_object += 1;
                        assert!(map.insert(shared(at, at + len, prot, object, 0)));
                        let mut a = at;
                        while a < at + len {
                            model.insert(a, (prot, object, a - at));
                            a += PAGE;
                        }
                    } else {
                        // No room: every place of that length holds a page.
                        let mut a = BASE;
                        while a + len <= BASE + PAGES * PAGE {
                            assert!(model.range(a..a + len).next().is_some(), "seed {seed}");
                            a += PAGE;
                        }
                    }
                }
                // An unmap.
                3 => {
                    assert_eq!(map.cut(s, e), model_cut(&mut model, s, e));
                }
                // A protection change of the mapped parts.
                4 => {
                    map.update(s, e, |m| m.prot = prot);
                    for (_, v) in model.range_mut(s..e) {
                        v.0 = prot;
                    }
                }
                // A join changes no page.
                5 => {
                    let before = map.joined_count();
                    map.join_all();
                    assert_eq!(map.count(), before);
                    assert_eq!(map.joined_count(), before);
                }
                // A split changes no page.
                _ => map.split_at(s),
            }
            if let Err(e) = map.check() {
                panic!("seed {seed} step {step}: {e}");
            }
            assert_eq!(model_of(&map), model, "seed {seed} step {step}");
            assert_eq!(map.mapped(), model.len() as u64 * PAGE);
            assert!(map.joined_count() <= map.count());
        }
    }
}

#[test]
fn a_cut_moves_the_offset_with_each_part() {
    let mut map = AddressMap::new(Vec::new());
    assert!(map.insert(shared(BASE, BASE + 8 * PAGE, PROT_READ, 7, 0x4000)));
    assert_eq!(map.cut(BASE + 2 * PAGE, BASE + 3 * PAGE), PAGE);
    let parts: Vec<(u64, u64, u64)> = map.iter().map(|m| (m.start, m.end, m.offset)).collect();
    assert_eq!(
        parts,
        [
            (BASE, BASE + 2 * PAGE, 0x4000),
            (BASE + 3 * PAGE, BASE + 8 * PAGE, 0x4000 + 3 * PAGE)
        ]
    );
    assert_eq!(map.mapped(), 7 * PAGE);
}

#[test]
fn records_join_only_where_they_agree() {
    let mut map = AddressMap::new(Vec::new());
    assert!(map.insert(Mapping::anon(BASE, BASE + PAGE, PROT_READ)));
    assert!(map.insert(Mapping::anon(BASE + PAGE, BASE + 2 * PAGE, PROT_READ)));
    // Another protection.
    assert!(map.insert(Mapping::anon(BASE + 2 * PAGE, BASE + 3 * PAGE, PROT_WRITE)));
    // A named record never joins.
    assert!(map.insert(Mapping::named(
        BASE + 3 * PAGE,
        BASE + 4 * PAGE,
        PROT_WRITE,
        Named::Heap
    )));
    // A shared object whose offset does not follow.
    assert!(map.insert(shared(BASE + 4 * PAGE, BASE + 5 * PAGE, PROT_READ, 9, 0)));
    assert!(map.insert(shared(BASE + 5 * PAGE, BASE + 6 * PAGE, PROT_READ, 9, 0)));
    // One whose offset follows.
    assert!(map.insert(shared(BASE + 6 * PAGE, BASE + 7 * PAGE, PROT_READ, 9, PAGE)));
    assert_eq!(map.count(), 7);
    assert_eq!(map.joined_count(), 5);
    // The plain count passes: no join.
    assert!(!map.over_count(0, None, 7));
    assert_eq!(map.count(), 7);
    // Past the limit, the join makes room and stays.
    assert!(!map.over_count(0, None, 5));
    assert_eq!(map.count(), 5);
    assert!(map.over_count(1, None, 5));
    // Splits of a range inside a record count.
    assert_eq!(map.splits(BASE, BASE + 2 * PAGE), 0);
    assert_eq!(map.splits(BASE + PAGE, BASE + 2 * PAGE), 1);
    assert_eq!(map.splits(BASE + PAGE, BASE + 6 * PAGE), 2);
}

#[test]
fn placement_goes_top_down_and_skips_reserved_ranges_and_their_guard() {
    let top = 0x10_0000_0000;
    let mut map = AddressMap::new(vec![(top - 4 * PAGE, top)]);
    // The reserved range and the page below it are passed over.
    assert_eq!(map.find_free(PAGE, top), Some(top - 6 * PAGE));
    assert!(map.insert(Mapping::anon(top - 6 * PAGE, top - 5 * PAGE, PROT_READ)));
    assert_eq!(map.find_free(2 * PAGE, top), Some(top - 8 * PAGE));
    // Below the lowest placed address: no room.
    assert_eq!(map.find_free(top, top), None);
    assert_eq!(map.find_free(PAGE, LOWEST), None);
    assert_eq!(map.find_free(PAGE, LOWEST + PAGE), Some(LOWEST));
    // Bottom-up.
    assert!(map.insert(Mapping::anon(0x4000_0000, 0x4000_2000, PROT_READ)));
    assert_eq!(
        map.find_free_up(PAGE, 0x4000_0000, 0x8000_0000),
        Some(0x4000_2000)
    );
    assert_eq!(
        map.find_free_up(0x4000_0000, 0x4000_0000, 0x8000_0000),
        None
    );
}

#[test]
fn huge_alignment_follows_the_offset() {
    let top = 0x10_0000_0000;
    let map = AddressMap::new(Vec::new());
    let at = map.find_free_huge(4 * HUGE, top, 0);
    assert_eq!(at.map(|a| a % HUGE), Some(0));
    let at = map.find_free_huge(4 * HUGE, top, 5 * PAGE);
    assert_eq!(at.map(|a| a % HUGE), Some(5 * PAGE));
    // No room for the larger range.
    assert_eq!(map.find_free_huge(4 * HUGE, LOWEST + 4 * HUGE, 0), None);
}

#[test]
fn the_vdso_records_and_its_margins() {
    let text = 0x7f00_1000_0000;
    let mut map = AddressMap::new(Vec::new());
    map.add_vdso(text);
    let names: Vec<Option<Named>> = map.iter().map(Mapping::named_as).collect();
    assert_eq!(
        names,
        [
            Some(Named::Vvar),
            Some(Named::VvarVclock),
            Some(Named::Vdso)
        ]
    );
    assert_eq!(map.mapped(), 8 * PAGE);
    assert!(map.iter().take(2).all(|m| m.dont_dump && !m.may_write));
    // Placement never covers the vDSO or its margin.
    let below = text - 6 * PAGE - 64 * PAGE;
    let at = map.find_free(PAGE, text + 10 * PAGE);
    assert_eq!(at, Some(below - 2 * PAGE));
    // An unmap of the vDSO's pages takes away exactly what they added.
    assert_eq!(map.cut(text - 6 * PAGE, text + 2 * PAGE), 8 * PAGE);
    assert_eq!(map.mapped(), 0);
}

#[test]
fn fork_leaves_out_dont_fork_mappings_and_locks() {
    let mut map = AddressMap::new(Vec::new());
    let mut a = Mapping::anon(BASE, BASE + 2 * PAGE, PROT_READ);
    a.locked = true;
    let mut b = Mapping::anon(BASE + 4 * PAGE, BASE + 5 * PAGE, PROT_READ);
    b.dont_fork = true;
    assert!(map.insert(a));
    assert!(map.insert(b));
    map.mcl_future = true;
    map.membarrier = 16;
    let child = map.fork_copy();
    assert_eq!(child.count(), 1);
    assert_eq!(child.mapped(), 2 * PAGE);
    assert_eq!(child.locked_pages(), 0);
    assert!(!child.mcl_future);
    assert_eq!(child.membarrier, 16);
    assert_eq!(map.locked_pages(), 2);
}

#[test]
fn holes_and_bytes() {
    let mut map = AddressMap::new(Vec::new());
    assert!(map.insert(Mapping::anon(BASE, BASE + PAGE, PROT_WRITE)));
    assert!(map.insert(Mapping::anon(BASE + 2 * PAGE, BASE + 3 * PAGE, PROT_READ)));
    assert_eq!(map.first_hole(BASE, BASE + 3 * PAGE), Some(BASE + PAGE));
    assert_eq!(map.first_hole(BASE, BASE + PAGE), None);
    assert_eq!(
        map.first_hole(BASE + 2 * PAGE, BASE + 4 * PAGE),
        Some(BASE + 3 * PAGE)
    );
    assert_eq!(map.bytes_in(BASE, BASE + 3 * PAGE), 2 * PAGE);
    assert_eq!(map.data_bytes_in(BASE, BASE + 3 * PAGE), PAGE);
    assert_eq!(map.data_pages(), 1);
}
