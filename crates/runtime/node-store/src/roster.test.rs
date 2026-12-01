use agentrun_identity::{ROSTER_EPOCH_UNIX_MS, ROSTER_FLOOR_AHEAD_MS, RosterSequence};

use super::Roster;

const NOW: u64 = ROSTER_EPOCH_UNIX_MS + 1_000_000;

#[test]
fn the_first_stamp_asks_for_a_floor_until_one_lands() {
    let roster = Roster::resume(RosterSequence(0), RosterSequence(0));
    let first = roster.mint(NOW).unwrap();
    let floor = first.floor.expect("the first stamp needs a floor");
    assert!(floor > first.seq);
    assert_eq!(
        floor.ms_since_epoch(),
        first.seq.ms_since_epoch() + ROSTER_FLOOR_AHEAD_MS
    );
    // Until a transaction stores it, every stamp asks for it again.
    let second = roster.mint(NOW).unwrap();
    assert_eq!(second.floor, Some(floor));
    roster.floor_landed(floor);
    let third = roster.mint(NOW).unwrap();
    assert_eq!(third.floor, None);
    assert!(first.seq < second.seq && second.seq < third.seq);
    assert_eq!(roster.durable_floor(), floor);
}

#[test]
fn a_restart_resumes_above_the_stored_floor() {
    let roster = Roster::resume(RosterSequence(0), RosterSequence(0));
    let minted = roster.mint(NOW).unwrap();
    let floor = minted.floor.unwrap();
    // A restart whose clock went back still hands out stamps above everything before.
    let again = Roster::resume(floor, minted.seq);
    let next = again.mint(NOW - 10_000).unwrap();
    assert!(next.seq >= floor);
    assert!(next.seq > minted.seq);
}

#[test]
fn an_unpublished_stamp_holds_the_cursor_back() {
    let roster = Roster::resume(RosterSequence(0), RosterSequence(5));
    assert_eq!(roster.cursor(), RosterSequence(5));
    let a = roster.mint(NOW).unwrap().seq;
    let b = roster.mint(NOW).unwrap().seq;
    let c = roster.mint(NOW).unwrap().seq;
    assert_eq!(roster.cursor(), RosterSequence(a.0 - 1));
    // b and c publish first (another shard committed first): a still holds the cursor.
    roster.settle(&[b, c]);
    assert_eq!(roster.cursor(), RosterSequence(a.0 - 1));
    roster.settle(&[a]);
    assert_eq!(roster.cursor(), c);
    // An abandoned stamp stops holding it back too.
    let d = roster.mint(NOW).unwrap().seq;
    assert_eq!(roster.cursor(), RosterSequence(d.0 - 1));
    roster.settle(&[d]);
    assert_eq!(roster.cursor(), d);
}
