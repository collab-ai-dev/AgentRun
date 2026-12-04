use proptest::prelude::*;

use super::*;

#[test]
fn input_is_taken_once_by_offset() {
    let mut ledger = InputLedger::new();
    assert_eq!(
        ledger.offer(0, 5, false, 100),
        InputOffer::Take(InputTake {
            skip: 0,
            take: 5,
            eof: false,
            short: false,
            accepted: 5
        })
    );
    // A resend of bytes 3..8: the first two are skipped.
    assert_eq!(
        ledger.offer(3, 5, false, 100),
        InputOffer::Take(InputTake {
            skip: 2,
            take: 3,
            eof: false,
            short: false,
            accepted: 8
        })
    );
    // A whole resend takes nothing.
    assert_eq!(
        ledger.offer(0, 8, false, 100),
        InputOffer::Take(InputTake {
            skip: 8,
            take: 0,
            eof: false,
            short: false,
            accepted: 8
        })
    );
}

#[test]
fn a_gap_is_refused() {
    let mut ledger = InputLedger::new();
    assert_eq!(
        ledger.offer(1, 5, false, 100),
        InputOffer::Gap { accepted: 0 }
    );
    assert_eq!(ledger.accepted(), 0);
}

#[test]
fn past_its_room_the_rest_is_refused_where_room_ended() {
    let mut ledger = InputLedger::new();
    assert_eq!(
        ledger.offer(0, 10, true, 4),
        InputOffer::Take(InputTake {
            skip: 0,
            take: 4,
            eof: false,
            short: true,
            accepted: 4
        })
    );
    assert!(!ledger.ended());
    assert_eq!(
        ledger.offer(4, 6, true, 100),
        InputOffer::Take(InputTake {
            skip: 0,
            take: 6,
            eof: true,
            short: false,
            accepted: 10
        })
    );
    assert!(ledger.ended());
}

#[test]
fn after_the_end_only_a_resend_is_taken() {
    let mut ledger = InputLedger::new();
    ledger.offer(0, 3, true, 100);
    assert_eq!(
        ledger.offer(0, 3, true, 100),
        InputOffer::Take(InputTake {
            skip: 3,
            take: 0,
            eof: false,
            short: false,
            accepted: 3
        })
    );
    assert_eq!(
        ledger.offer(2, 5, false, 100),
        InputOffer::Closed { accepted: 3 }
    );
    assert_eq!(
        ledger.offer(3, 0, true, 100),
        InputOffer::Take(InputTake {
            skip: 0,
            take: 0,
            eof: false,
            short: false,
            accepted: 3
        })
    );
}

#[test]
fn an_empty_end_of_input_is_taken() {
    let mut ledger = InputLedger::new();
    assert_eq!(
        ledger.offer(0, 0, true, 0),
        InputOffer::Take(InputTake {
            skip: 0,
            take: 0,
            eof: true,
            short: false,
            accepted: 0
        })
    );
    assert!(ledger.ended());
}

proptest! {
    #[test]
    fn any_resend_pattern_delivers_each_byte_once(
        frames in proptest::collection::vec((0u64..20, 0usize..10), 1..40),
    ) {
        let mut ledger = InputLedger::new();
        let mut delivered = 0u64;
        for (back, len) in frames {
            let offset = ledger.accepted().saturating_sub(back);
            if let InputOffer::Take(take) = ledger.offer(offset, len, false, 1000) {
                prop_assert_eq!(offset + take.skip as u64, delivered.min(offset + len as u64));
                delivered += take.take as u64;
            }
            prop_assert_eq!(ledger.accepted(), delivered);
        }
    }
}
