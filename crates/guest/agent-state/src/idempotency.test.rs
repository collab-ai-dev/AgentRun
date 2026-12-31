use agentrun_guest_wire::IdempotencyKey;

use super::*;
use crate::processes::{ProcessKind, ProcessRef};

type Table = IdempotencyTable<&'static str, u32>;

fn key(text: &str) -> IdempotencyKey {
    IdempotencyKey::try_from(text.to_string()).unwrap()
}

fn limits() -> IdempotencyLimits {
    IdempotencyLimits {
        entries: 3,
        bytes: 100,
        answer_max: 40,
        uncertain: 2,
        waiters: 2,
    }
}

fn answer(text: &'static str) -> RememberedAnswer<&'static str> {
    RememberedAnswer {
        answer: text,
        started: None,
    }
}

fn run(table: &mut Table, k: &str, digest: u8) -> ClaimTicket {
    match table.claim(&key(k), [digest; 32], false, || 0) {
        Claim::Run(ticket) => ticket,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_answer_is_remembered_and_replayed() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    assert_eq!(ticket.key(), "a");
    let started = RememberedAnswer {
        answer: "exec_accepted",
        started: Some(ProcessRef {
            kind: ProcessKind::Execution,
            id: 4,
        }),
    };
    table.finish(
        ticket,
        Outcome::Answer {
            answer: started.clone(),
            bytes: 10,
        },
    );
    match table.claim(&key("a"), [1; 32], false, || 0) {
        Claim::Answer(remembered) => assert_eq!(remembered, started),
        other => panic!("{other:?}"),
    }
    assert_eq!(table.remembered_answer(&key("a"), &[1; 32]), Some(started));
    assert_eq!(table.remembered_answer(&key("a"), &[2; 32]), None);
    assert_eq!(table.remembered(), 1);
    assert_eq!(table.remembered_bytes(), 10);
}

#[test]
fn different_content_under_a_key_is_a_conflict() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    assert!(matches!(
        table.claim(&key("a"), [2; 32], false, || 0),
        Claim::Conflict
    ));
    table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    assert!(matches!(
        table.claim(&key("a"), [2; 32], false, || 0),
        Claim::Conflict
    ));
}

#[test]
fn a_duplicate_waits_for_the_outcome() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 7),
        Claim::Wait
    ));
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 8),
        Claim::Wait
    ));
    assert_eq!(table.waiters(), 2);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 9),
        Claim::Exhausted {
            what: "duplicate waiters",
            retryable: true
        }
    ));
    let woken = table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    assert_eq!(
        woken,
        vec![
            (7, Resolution::Answer(answer("x"))),
            (8, Resolution::Answer(answer("x")))
        ]
    );
    assert_eq!(table.waiters(), 0);
}

#[test]
fn a_failure_that_changed_nothing_is_not_remembered() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 3),
        Claim::Wait
    ));
    let woken = table.finish(ticket, Outcome::Unchanged("no such program"));
    assert_eq!(woken, vec![(3, Resolution::Unchanged("no such program"))]);
    // The key is free: the same request runs again, and so may another.
    let ticket = run(&mut table, "a", 2);
    table.finish(ticket, Outcome::Unchanged("x"));
    assert_eq!(table.remembered(), 0);
}

#[test]
fn an_unknown_outcome_stays_indeterminate_under_its_reservation() {
    let mut table = Table::new(limits());
    let ticket = match table.claim(&key("a"), [1; 32], true, || 0) {
        Claim::Run(ticket) => ticket,
        other => panic!("{other:?}"),
    };
    assert_eq!(table.uncertain(), 1);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], true, || 5),
        Claim::Wait
    ));
    let woken = table.finish(ticket, Outcome::Indeterminate);
    assert_eq!(woken, vec![(5, Resolution::Indeterminate)]);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], true, || 0),
        Claim::Indeterminate
    ));
    assert!(matches!(
        table.claim(&key("a"), [9; 32], true, || 0),
        Claim::Conflict
    ));
    assert_eq!(table.uncertain(), 1);
}

#[test]
fn the_uncertain_reservation_is_taken_before_the_request_starts() {
    let mut table = Table::new(limits());
    let first = match table.claim(&key("a"), [1; 32], true, || 0) {
        Claim::Run(ticket) => ticket,
        other => panic!("{other:?}"),
    };
    let second = match table.claim(&key("b"), [1; 32], true, || 0) {
        Claim::Run(ticket) => ticket,
        other => panic!("{other:?}"),
    };
    assert!(matches!(
        table.claim(&key("c"), [1; 32], true, || 0),
        Claim::Exhausted {
            what: "uncertain keys",
            retryable: true
        }
    ));
    // A request that cannot end indeterminate takes no reservation.
    let plain = run(&mut table, "d", 1);
    table.finish(
        plain,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    // An answer gives the reservation back.
    table.finish(
        first,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    assert_eq!(table.uncertain(), 1);
    table.finish(second, Outcome::Indeterminate);
    assert_eq!(table.uncertain(), 1);
    assert!(matches!(
        table.claim(&key("c"), [1; 32], true, || 0),
        Claim::Run(_)
    ));
    assert_eq!(table.uncertain(), 2);
}

#[test]
fn remembered_answers_are_bounded_by_count_and_bytes_oldest_first() {
    let mut table = Table::new(limits());
    for (k, bytes) in [("a", 10), ("b", 10), ("c", 10), ("d", 10)] {
        let ticket = run(&mut table, k, 1);
        table.finish(
            ticket,
            Outcome::Answer {
                answer: answer("x"),
                bytes,
            },
        );
    }
    assert_eq!(table.remembered(), 3);
    assert!(matches!(
        table.claim(&key("a"), [2; 32], false, || 0),
        Claim::Run(_)
    ));
    // By bytes: two answers of 40 push the oldest out below 100 bytes.
    let mut table = Table::new(limits());
    for k in ["a", "b", "c"] {
        let ticket = run(&mut table, k, 1);
        table.finish(
            ticket,
            Outcome::Answer {
                answer: answer("x"),
                bytes: 40,
            },
        );
    }
    assert_eq!(table.remembered(), 2);
    assert_eq!(table.remembered_bytes(), 80);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 0),
        Claim::Run(_)
    ));
    assert!(matches!(
        table.claim(&key("b"), [1; 32], false, || 0),
        Claim::Answer(_)
    ));
}

#[test]
fn an_answer_above_the_largest_is_not_remembered() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    let woken = table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("big"),
            bytes: 41,
        },
    );
    assert!(woken.is_empty());
    assert_eq!(table.remembered(), 0);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 0),
        Claim::Run(_)
    ));
}

#[test]
fn a_stale_ticket_changes_nothing() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    let stale = ClaimTicket {
        key: "a".to_string(),
        generation: 999,
    };
    assert!(table.finish(stale, Outcome::Indeterminate).is_empty());
    table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    let again = ClaimTicket {
        key: "a".to_string(),
        generation: 1,
    };
    assert!(table.finish(again, Outcome::Indeterminate).is_empty());
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 0),
        Claim::Answer(_)
    ));
    assert!(format!("{table:?}").contains("remembered: 1"));
}

#[test]
fn a_key_freed_and_claimed_again_is_not_evicted_by_its_old_order() {
    let mut table = Table::new(IdempotencyLimits {
        entries: 2,
        ..limits()
    });
    let ticket = run(&mut table, "a", 1);
    table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("x"),
            bytes: 1,
        },
    );
    // "a" is remembered; "b" and "c" push it out, then "a" runs again and is remembered anew.
    for k in ["b", "c"] {
        let ticket = run(&mut table, k, 1);
        table.finish(
            ticket,
            Outcome::Answer {
                answer: answer("x"),
                bytes: 1,
            },
        );
    }
    let ticket = run(&mut table, "a", 1);
    table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("y"),
            bytes: 1,
        },
    );
    assert_eq!(table.remembered(), 2);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 0),
        Claim::Answer(_)
    ));
    assert!(matches!(
        table.claim(&key("c"), [1; 32], false, || 0),
        Claim::Answer(_)
    ));
}

#[test]
fn a_forgotten_answer_runs_again() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    table.finish(
        ticket,
        Outcome::Answer {
            answer: answer("one"),
            bytes: 10,
        },
    );
    assert_eq!(table.remembered(), 1);
    assert!(table.forget("a"));
    assert!(!table.forget("a"));
    assert_eq!(table.remembered(), 0);
    assert_eq!(table.remembered_bytes(), 0);
    let again = run(&mut table, "a", 1);
    // A running claim is not forgotten.
    assert!(!table.forget("a"));
    table.finish(
        again,
        Outcome::Answer {
            answer: answer("two"),
            bytes: 10,
        },
    );
    assert_eq!(
        table.remembered_answer(&key("a"), &[1; 32]),
        Some(answer("two"))
    );
}

#[test]
fn a_cleared_table_knows_no_key_and_an_older_claim_ends_without_a_trace() {
    let mut table = Table::new(limits());
    let ended = run(&mut table, "ended", 1);
    table.finish(
        ended,
        Outcome::Answer {
            answer: answer("one"),
            bytes: 10,
        },
    );
    let running = run(&mut table, "running", 2);
    table.clear();
    assert_eq!((table.remembered(), table.remembered_bytes()), (0, 0));
    // The keys are free, and what ran before says nothing of the new claims.
    let again = run(&mut table, "running", 3);
    assert!(
        table
            .finish(
                running,
                Outcome::Answer {
                    answer: answer("old"),
                    bytes: 10,
                },
            )
            .is_empty()
    );
    assert_eq!(table.remembered(), 0);
    table.finish(
        again,
        Outcome::Answer {
            answer: answer("new"),
            bytes: 10,
        },
    );
    assert_eq!(table.remembered(), 1);
    let free = table.claim(&key("ended"), [9; 32], false, || 0);
    assert!(matches!(free, Claim::Run(_)), "{free:?}");
}

#[test]
fn keys_that_are_all_unknown_make_no_later_try_better() {
    let mut table = Table::new(limits());
    for name in ["a", "b"] {
        let ticket = match table.claim(&key(name), [1; 32], true, || 0) {
            Claim::Run(ticket) => ticket,
            other => panic!("{other:?}"),
        };
        table.finish(ticket, Outcome::Indeterminate);
    }
    assert_eq!((table.uncertain(), table.unknown()), (2, 2));
    assert!(matches!(
        table.claim(&key("c"), [1; 32], true, || 0),
        Claim::Exhausted {
            what: "uncertain keys",
            retryable: false
        }
    ));
}

#[test]
fn a_waiter_whose_connection_ended_gives_its_place_back() {
    let mut table = Table::new(limits());
    let ticket = run(&mut table, "a", 1);
    for waiter in [7, 8] {
        assert!(matches!(
            table.claim(&key("a"), [1; 32], false, || waiter),
            Claim::Wait
        ));
    }
    table.drop_waiters(&key("a"), |waiter| *waiter == 7);
    table.drop_waiters(&key("other"), |_| true);
    assert_eq!(table.waiters(), 1);
    assert!(matches!(
        table.claim(&key("a"), [1; 32], false, || 9),
        Claim::Wait
    ));
    let woken = table.finish(ticket, Outcome::Unchanged("x"));
    let woken: Vec<_> = woken.into_iter().map(|(waiter, _)| waiter).collect();
    assert_eq!(woken, [8, 9]);
    assert_eq!(table.waiters(), 0);
}
