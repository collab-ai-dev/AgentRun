use super::*;

const MIB: u64 = 1 << 20;
const GRID: Grid = Grid(MIB);

#[test]
fn parts_follow_the_bytes() {
    assert_eq!(GRID.over(0, 0), 0..0);
    assert_eq!(GRID.over(0, 1), 0..1);
    assert_eq!(GRID.over(MIB - 1, 2), 0..2);
    assert_eq!(GRID.over(3 * MIB, MIB), 3..4);
    assert_eq!(GRID.start(3), 3 * MIB);
    assert_eq!((GRID.length(1, MIB + 7), GRID.length(2, MIB + 7)), (7, 0));
}

#[test]
fn a_file_that_is_cut_and_grows_has_its_own_zeros() {
    let mut cached = Cached::new(1, GRID, 3 * MIB + 1, Part::Missing);
    assert_eq!((cached.count(), cached.is_whole()), (4, false));
    cached.set(1..2, Part::Held);
    cached.resize(2 * MIB);
    assert_eq!(cached.first_missing(0..9), Some(0));
    assert_eq!(cached.first_missing(1..9), None);
    cached.resize(4 * MIB);
    assert!(cached.owns(2..4) && !cached.owns(0..2));
    cached.set(0..1, Part::Own);
    assert!(cached.is_whole());
    cached.turn(Part::Own, Part::Held);
    assert!(!cached.owns(0..4));
    cached.turn(Part::Held, Part::Missing);
    assert_eq!(cached.first_absent(0..9), Some(0..4));
    assert_eq!(cached.cut, 2 * MIB);
}

#[test]
fn a_run_of_reads_has_more_fetched_each_time() {
    let mut cached = Cached::new(1, GRID, 1_000 * MIB, Part::Missing);
    // The first read of a file costs what it asks for, and so does another one of the same part.
    assert_eq!(cached.ahead(&(0..1), AHEAD_MOST), 1);
    assert_eq!(cached.ahead(&(0..1), AHEAD_MOST), 1);
    assert_eq!(cached.ahead(&(1..2), AHEAD_MOST), 4);
    // Calls of one run that come out of their order.
    assert_eq!(cached.ahead(&(3..4), AHEAD_MOST), 8);
    assert_eq!(cached.ahead(&(2..3), AHEAD_MOST), 7);
    for at in 4..20 {
        cached.ahead(&(at..at + 1), AHEAD_MOST);
    }
    assert_eq!(cached.ahead(&(20..21), AHEAD_MOST), 21 + AHEAD_MOST);
    assert_eq!(cached.worth(), 16);
    // A small cache.
    assert_eq!(cached.ahead(&(21..22), 3), 25);
    // Somewhere else.
    assert_eq!(cached.ahead(&(500..501), AHEAD_MOST), 501);
    assert_eq!(cached.ahead(&(100..101), AHEAD_MOST), 101);
    assert_eq!(cached.ahead(&(999..1_000), AHEAD_MOST), 1_000);
}

#[test]
fn the_next_server_reads_the_map() {
    let mut cached = Cached::new(7, GRID, 5 * MIB, Part::Missing);
    cached.set(1..2, Part::Held);
    cached.set(2..3, Part::Own);
    let read = Cached::read_map(7, GRID, 5 * MIB, 4 * MIB, &cached.map());
    let parts: Vec<_> = (0..5).filter_map(|at| read.part(at)).collect();
    use Part::{Missing, Own};
    // The last one is past what the base has.
    assert_eq!(parts, [Missing, Own, Own, Missing, Own]);
    // A map that lacks its end says nothing of the parts after it.
    let read = Cached::read_map(7, GRID, 5 * MIB, 5 * MIB, b"11");
    assert_eq!(read.first_missing(0..5), Some(2));
}

#[test]
fn what_is_held_is_what_the_parts_have() {
    let size = 4 * MIB + 9;
    let mut cached = Cached::new(7, GRID, size, Part::Missing);
    assert_eq!(cached.held(size), 0);
    cached.set(1..3, Part::Held);
    assert_eq!(cached.held(size), 2 * MIB);
    cached.set(2..5, Part::Own);
    assert_eq!(cached.held(size), 3 * MIB + 9);
    cached.resize(MIB + 5);
    assert_eq!(cached.held(MIB + 5), 5);
    cached.resize(0);
    assert_eq!(cached.held(0), 0);
}
