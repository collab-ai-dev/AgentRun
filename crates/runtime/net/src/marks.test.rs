use agentrun_identity::NodeId;

use super::*;

#[test]
fn a_zone_gives_its_generation_mark_and_port() {
    let zone = Zone::new(0x1234).unwrap();
    assert_eq!(zone.mark().get(), 0x0010_1234);
    assert_eq!(zone.mark().zone(), zone);
    assert_eq!(zone.listener_port(), 0x1234);
    assert!(Zone::new(0).is_err());
    assert_eq!(
        GenerationMark::from_value(0x0010_0001),
        Some(Zone::new(1).unwrap().mark())
    );
    assert_eq!(GenerationMark::from_value(0x0010_0000), None);
    assert_eq!(GenerationMark::from_value(LOCAL_DELIVERY), None);
    assert_eq!(zone.mark().get() & ADMISSION_BIT, 0);
}

#[test]
fn a_range_is_checked() {
    assert!(MarkRange::new(0x8000_0000, 0x8000_0000).is_ok());
    assert!(MarkRange::new(0xc000_0000, 0xc000_0000).is_ok());
    assert!(MarkRange::new(0x8000_0000, 0xc000_0000).is_ok());
    // The mask lacks the top bit, has a hole, or is every bit.
    assert!(MarkRange::new(0x4000_0000, 0x4000_0000).is_err());
    assert!(MarkRange::new(0x8000_0000, 0xa000_0000).is_err());
    assert!(MarkRange::new(0x8000_0000, u32::MAX).is_err());
    // The prefix lies outside its mask or lacks the top bit.
    assert!(MarkRange::new(0x8000_0001, 0x8000_0000).is_err());
    assert!(MarkRange::new(0x4000_0000, 0xc000_0000).is_err());
}

#[test]
fn ranges_overlap_where_they_share_a_mark() {
    let all = MarkRange::DEFAULT;
    let low = MarkRange::new(0x8000_0000, 0xc000_0000).unwrap();
    let high = MarkRange::new(0xc000_0000, 0xc000_0000).unwrap();
    assert!(all.overlaps(low));
    assert!(low.overlaps(all));
    assert!(!low.overlaps(high));
    assert_eq!(low.max_ordinal(), 0x3fff_ffff);
    assert_eq!(low.mark(1).unwrap().get(), 0x8000_0001);
    assert_eq!(low.mark(0), None);
    assert_eq!(low.mark(0x4000_0000), None);
}

#[test]
fn an_epoch_reads_and_writes_its_text() {
    let epoch: NetworkEpoch = "e1".parse().unwrap();
    assert_eq!(epoch.get(), 1);
    assert_eq!(epoch.to_string(), "e1");
    assert_eq!(epoch.next().to_string(), "e2");
    for bad in ["1", "e", "e0", "e01", "E1", "e-1", "e1x"] {
        assert!(bad.parse::<NetworkEpoch>().is_err(), "{bad}");
    }
}

fn take_mark(ledger: &mut MarkLedger, stored: &mut Option<LedgerState>) -> AdmissionMark {
    loop {
        match ledger.take().unwrap() {
            Take::Mark(mark) => return mark,
            Take::Reserve(state) => {
                *stored = Some(state.clone());
                ledger.reserved(&state);
            }
        }
    }
}

#[test]
fn the_ledger_reserves_before_it_hands_out_and_a_successor_burns_the_block() {
    let mut stored = None;
    let mut ledger = MarkLedger::resume(MarkRange::DEFAULT, None, "boot-a");
    assert_eq!(ledger.epoch().get(), 1);
    assert!(matches!(ledger.take().unwrap(), Take::Reserve(_)));
    let first = take_mark(&mut ledger, &mut stored);
    assert_eq!(first.get(), 0x8000_0001);
    assert_eq!(stored.as_ref().unwrap().high_water, RESERVATION_BLOCK);
    for _ in 0..10 {
        take_mark(&mut ledger, &mut stored);
    }
    // A successor of the same boot keeps the epoch and starts past the reserved block.
    let mut successor = MarkLedger::resume(MarkRange::DEFAULT, stored.as_ref(), "boot-a");
    assert_eq!(successor.epoch().get(), 1);
    let next = take_mark(&mut successor, &mut stored);
    assert_eq!(
        u64::from(next.get() & !ADMISSION_BIT),
        RESERVATION_BLOCK + 1
    );
    assert_eq!(stored.as_ref().unwrap().high_water, 2 * RESERVATION_BLOCK);
    // Another boot starts a fresh epoch.
    let mut rebooted = MarkLedger::resume(MarkRange::DEFAULT, stored.as_ref(), "boot-b");
    assert_eq!(rebooted.epoch().get(), 2);
    assert_eq!(take_mark(&mut rebooted, &mut stored).get(), 0x8000_0001);
}

#[test]
fn the_next_block_is_reserved_once_half_of_one_is_left() {
    let mut stored = None;
    let mut ledger = MarkLedger::resume(MarkRange::DEFAULT, None, "boot");
    let first = ledger.next_reservation().unwrap();
    assert_eq!(first.high_water, RESERVATION_BLOCK);
    ledger.reserved(&first);
    for _ in 1..RESERVATION_BLOCK / 2 {
        take_mark(&mut ledger, &mut stored);
        assert_eq!(ledger.next_reservation(), None);
    }
    take_mark(&mut ledger, &mut stored);
    let next = ledger.next_reservation().unwrap();
    assert_eq!(next.high_water, 2 * RESERVATION_BLOCK);
    // Not recorded yet: the marks of the first block are still handed out.
    take_mark(&mut ledger, &mut stored);
    ledger.reserved(&next);
    assert_eq!(ledger.next_reservation(), None);
    for _ in 0..RESERVATION_BLOCK {
        take_mark(&mut ledger, &mut stored);
    }
    assert_eq!(stored, None, "no taker had to ask");
    ledger.begin_retirement();
    assert_eq!(ledger.next_reservation(), None);

    // The last block ends with the range, and nothing is reserved past it.
    let range = MarkRange::new(0xffff_f800, 0xffff_f800).unwrap();
    let mut ledger = MarkLedger::resume(range, None, "boot");
    for high_water in [RESERVATION_BLOCK, range.max_ordinal()] {
        let next = ledger.next_reservation().unwrap();
        assert_eq!(next.high_water, high_water);
        ledger.reserved(&next);
        for _ in 0..RESERVATION_BLOCK - 1 {
            take_mark(&mut ledger, &mut stored);
        }
    }
    assert_eq!(ledger.next_reservation(), None);
}

#[test]
fn a_spent_range_refuses_and_asks_for_retirement() {
    let range = MarkRange::new(0xffff_f800, 0xffff_f800).unwrap();
    assert_eq!(range.max_ordinal(), 0x7ff);
    let mut stored = None;
    let mut ledger = MarkLedger::resume(range, None, "boot");
    assert!(!ledger.should_retire() && !ledger.kept_for_starts());
    for _ in 0..0x7fe {
        // The last sixteenth of so small a range is for sandboxes that start.
        let kept = ledger.remaining() <= 0x80;
        assert_eq!(ledger.kept_for_starts(), kept);
        take_mark(&mut ledger, &mut stored);
    }
    assert_eq!(ledger.remaining(), 1);
    assert!(ledger.should_retire());
    take_mark(&mut ledger, &mut stored);
    assert!(matches!(ledger.take(), Err(NetError::MarksSpent { .. })));
    ledger.begin_retirement();
    assert!(matches!(ledger.take(), Err(NetError::EpochRetiring { .. })));
    let resumed = MarkLedger::resume(range, Some(&ledger.state()), "boot");
    assert!(resumed.retiring() && resumed.should_retire());
    let state = ledger.next_epoch();
    assert_eq!(state.epoch.get(), 2);
    assert!(!state.retiring);
    assert_eq!(take_mark(&mut ledger, &mut stored).get(), 0xffff_f801);
}

fn claim(node: &str, prefix: u32, mask: u32, uid: u32) -> Claim {
    Claim {
        node: NodeId::parse(node).unwrap(),
        range: MarkRange::new(prefix, mask).unwrap(),
        net_uid: uid,
    }
}

#[test]
fn a_claim_comment_round_trips() {
    let ours = claim("node-a", 0x8000_0000, 0xc000_0000, 990);
    let comment = ours.comment();
    assert_eq!(comment, "v1:node-a:2147483648:3221225472:990");
    assert_eq!(
        Claim::parse("ar_marks_node-a", Some(&comment)).unwrap(),
        ours
    );
}

#[test]
fn malformed_claims_refuse() {
    for (table, comment) in [
        ("ar_marks_node-a", None),
        ("ar_marks_node-a", Some("v1:node-a:1:2")),
        ("ar_marks_node-a", Some("v2:node-a:2147483648:2147483648:1")),
        ("ar_marks_node-b", Some("v1:node-a:2147483648:2147483648:1")),
        (
            "ar_marks_node-a",
            Some("v1:node-a:+2147483648:2147483648:1"),
        ),
        ("ar_marks_node-a", Some("v1:node-a:1:2147483648:1")),
    ] {
        assert!(Claim::parse(table, comment).is_err(), "{comment:?}");
    }
}

#[test]
fn a_claim_installs_recovers_or_refuses() {
    let ours = claim("node-a", 0x8000_0000, 0xc000_0000, 990);
    assert_eq!(ours.decide([]).unwrap(), ClaimDecision::Install);
    let own = ours.comment();
    assert_eq!(
        ours.decide([("ar_marks_node-a", Some(own.as_str())), ("other", None)])
            .unwrap(),
        ClaimDecision::Recover
    );
    let moved = claim("node-a", 0xc000_0000, 0xc000_0000, 990).comment();
    assert!(
        ours.decide([("ar_marks_node-a", Some(moved.as_str()))])
            .is_err()
    );
    let neighbour = claim("node-b", 0xc000_0000, 0xc000_0000, 991).comment();
    assert_eq!(
        ours.decide([("ar_marks_node-b", Some(neighbour.as_str()))])
            .unwrap(),
        ClaimDecision::Install
    );
    let overlapping = claim("node-b", 0x8000_0000, 0x8000_0000, 991).comment();
    assert!(
        ours.decide([("ar_marks_node-b", Some(overlapping.as_str()))])
            .is_err()
    );
    let same_account = claim("node-b", 0xc000_0000, 0xc000_0000, 990).comment();
    assert!(
        ours.decide([("ar_marks_node-b", Some(same_account.as_str()))])
            .is_err()
    );
    assert!(ours.decide([("ar_marks_node-c", None)]).is_err());
}
