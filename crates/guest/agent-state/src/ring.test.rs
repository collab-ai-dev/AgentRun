use bytes::Bytes;
use proptest::prelude::*;

use super::*;

const LIMITS: RingLimits = RingLimits { floor: 8, max: 32 };

fn bytes(range: std::ops::Range<u8>) -> Bytes {
    Bytes::from(range.collect::<Vec<u8>>())
}

fn all(ring: &OutputRing, from: u64) -> (u64, Vec<u8>) {
    let mut out = Vec::new();
    let mut first = None;
    let mut at = from;
    while let Some((start, chunk)) = ring.read(at, 5) {
        first.get_or_insert(start);
        at = start + chunk.len() as u64;
        out.extend_from_slice(&chunk);
    }
    (first.unwrap_or(at), out)
}

#[test]
fn a_ring_keeps_its_floor_whatever_the_budget() {
    let budget = ByteBudget::new(0);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..20), None, LIMITS, &budget);
    assert_eq!(ring.end(), 20);
    assert_eq!(ring.start(), 12);
    assert_eq!(ring.len(), 8);
    assert_eq!(all(&ring, 0), (12, (12..20).collect()));
}

#[test]
fn a_ring_grows_past_its_floor_while_the_budget_has_room() {
    let budget = ByteBudget::new(10);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..12), None, LIMITS, &budget);
    assert_eq!(ring.borrowed(), 4);
    assert_eq!(ring.start(), 0);
    ring.push(bytes(12..30), None, LIMITS, &budget);
    // Floor 8 plus the 10 the budget holds.
    assert_eq!(ring.len(), 18);
    assert_eq!(ring.borrowed(), 10);
    assert_eq!(budget.available(), 0);
    assert_eq!(all(&ring, 0), (12, (12..30).collect()));
}

#[test]
fn a_ring_keeps_no_more_than_its_most() {
    let budget = ByteBudget::new(1000);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..50), None, LIMITS, &budget);
    assert_eq!(ring.len(), 32);
    assert_eq!(ring.borrowed(), 24);
    assert_eq!(budget.used(), 24);
}

#[test]
fn shrinking_to_the_floor_gives_the_budget_back() {
    let budget = ByteBudget::new(1000);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..30), None, LIMITS, &budget);
    assert_eq!(ring.shrink_to_floor(LIMITS, &budget), 22);
    assert_eq!(budget.used(), 0);
    assert_eq!(ring.len(), 8);
    assert_eq!(ring.end(), 30);
    ring.release(&budget);
    assert!(ring.is_empty());
    assert_eq!(ring.end(), 30);
}

#[test]
fn a_read_answers_one_slice_from_the_offset() {
    let budget = ByteBudget::new(1000);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..4), None, LIMITS, &budget);
    ring.push(bytes(4..10), None, LIMITS, &budget);
    let (from, chunk) = ring.read(2, 100).unwrap();
    assert_eq!((from, &chunk[..]), (2, &[2u8, 3][..]));
    let (from, chunk) = ring.read(5, 3).unwrap();
    assert_eq!((from, &chunk[..]), (5, &[5u8, 6, 7][..]));
    assert!(ring.read(10, 10).is_none());
    assert!(ring.read(0, 0).is_none());
}

#[test]
fn the_room_for_a_client_is_the_most_less_what_it_has_not_read() {
    let budget = ByteBudget::new(1000);
    let mut ring = OutputRing::new();
    ring.push(bytes(0..20), None, LIMITS, &budget);
    assert_eq!(ring.room_for(20, LIMITS, &budget), 32);
    assert_eq!(ring.room_for(0, LIMITS, &budget), 12);
    ring.push(bytes(20..32), None, LIMITS, &budget);
    assert_eq!(ring.room_for(0, LIMITS, &budget), 0);
}

#[test]
fn the_room_for_a_client_is_what_the_ring_can_really_keep() {
    let budget = ByteBudget::new(10);
    assert!(budget.try_take(6), "another stream's");
    let mut ring = OutputRing::new();
    // The floor of 8 and the 4 that are left.
    assert_eq!(ring.room_for(0, LIMITS, &budget), 12);
    ring.push(bytes(0..12), Some(0), LIMITS, &budget);
    assert_eq!(ring.room_for(0, LIMITS, &budget), 0);
    budget.give(6);
    assert_eq!(ring.room_for(0, LIMITS, &budget), 6);
    // The budget went to another stream after the room was asked for: no unread byte goes.
    assert!(budget.try_take(6));
    ring.push(bytes(12..18), Some(0), LIMITS, &budget);
    assert_eq!(ring.start(), 0);
    assert_eq!(all(&ring, 0), (0, (0..18).collect()));
    assert_eq!(ring.room_for(0, LIMITS, &budget), 0);
}

#[test]
fn the_budget_need_counts_only_past_the_floor() {
    let ring = OutputRing::new();
    assert_eq!(ring.budget_need(8, LIMITS), 0);
    assert_eq!(ring.budget_need(9, LIMITS), 1);
    assert_eq!(ring.budget_need(1000, LIMITS), 24);
}

#[test]
fn closing_marks_the_end() {
    let mut ring = OutputRing::new();
    assert!(!ring.is_closed());
    ring.close();
    assert!(ring.is_closed());
    ring.push(Bytes::new(), None, LIMITS, &ByteBudget::new(0));
    assert_eq!(ring.end(), 0);
}

proptest! {
    #[test]
    fn a_ring_is_always_the_tail_of_its_stream(
        pushes in proptest::collection::vec(0usize..40, 1..30),
        budget_limit in 0u64..60,
    ) {
        let budget = ByteBudget::new(budget_limit);
        let mut ring = OutputRing::new();
        let mut stream = Vec::new();
        for (index, len) in pushes.into_iter().enumerate() {
            let chunk: Vec<u8> = (0..len).map(|i| (index * 7 + i) as u8).collect();
            stream.extend_from_slice(&chunk);
            ring.push(Bytes::from(chunk), None, LIMITS, &budget);
            prop_assert_eq!(ring.end(), stream.len() as u64);
            prop_assert!(ring.len() <= LIMITS.max);
            prop_assert!(ring.len() >= LIMITS.floor.min(stream.len() as u64));
            prop_assert_eq!(ring.borrowed(), ring.len().saturating_sub(LIMITS.floor));
            prop_assert_eq!(budget.used(), ring.borrowed());
            let (from, kept) = all(&ring, 0);
            prop_assert_eq!(from, ring.start());
            prop_assert_eq!(&kept[..], &stream[ring.start() as usize..]);
        }
    }

    #[test]
    fn a_reader_that_asks_for_the_room_drops_nothing_its_client_has_not_read(
        steps in proptest::collection::vec((0u64..20, 0u64..20, 0u64..12, any::<bool>()), 1..60),
        budget_limit in 0u64..60,
    ) {
        const READ: u64 = 6;
        let budget = ByteBudget::new(budget_limit);
        let mut others = 0;
        let mut ring = OutputRing::new();
        let mut client = 0;
        for (wanted, read, other, takes) in steps {
            let room = ring.room_for(client, LIMITS, &budget);
            // Another stream moves the budget between the room and the push.
            if takes {
                others += budget.take_up_to(other);
            } else {
                let back = other.min(others);
                budget.give(back);
                others -= back;
            }
            let len = wanted.min(room).min(READ);
            let chunk: Vec<u8> = (ring.end()..ring.end() + len).map(|at| at as u8).collect();
            ring.push(Bytes::from(chunk), Some(client), LIMITS, &budget);
            prop_assert!(ring.start() <= client, "{} dropped before {client}", ring.start());
            prop_assert!(ring.len() <= LIMITS.max.max(LIMITS.floor + ring.borrowed() + READ));
            prop_assert_eq!(budget.used(), others + ring.borrowed());
            let (from, kept) = all(&ring, client);
            prop_assert_eq!(from, client);
            prop_assert_eq!(kept.len() as u64, ring.end() - client);
            client = (client + read).min(ring.end());
        }
        ring.release(&budget);
        prop_assert_eq!(budget.used(), others);
    }
}
