use agentrun_internal_api::models::{HandoffAttempt, NodeInstanceKey};

use super::{Handoff, Source, Turn};
use crate::testkit::{node, uuid};

fn attempt(owner: NodeInstanceKey, operation: u128) -> HandoffAttempt {
    HandoffAttempt {
        owner,
        tenancy: "2".to_owned(),
        operation_id: uuid(operation),
        lease_until: 100,
    }
}

fn handoff<'a>(source: &'a NodeInstanceKey, attempts: &'a [HandoffAttempt]) -> Handoff<'a> {
    Handoff {
        source,
        attempts,
        retry_attempts: 3,
        retry_until_ms: 1_000,
    }
}

#[test]
fn a_node_and_a_restore_take_part_once() {
    let source = node("a", 1);
    let tried = [attempt(node("b", 2), 12)];
    let handoff = handoff(&source, &tried);
    let asks = |target, operation| handoff.check_assign(&target, &uuid(operation), true, 0);
    assert!(asks(node("c", 3), 13).is_ok());
    assert!(asks(node("b", 2), 13).is_err());
    // A node that rebooted since holds nothing of its failed attempt.
    assert!(asks(node("b", 5), 13).is_ok());
    assert!(asks(node("c", 3), 12).is_err());
}

#[test]
fn the_last_attempt_is_the_source_s_while_it_is_there_and_nothing_follows_it() {
    let source = node("a", 1);
    let tried = [attempt(node("b", 2), 12), attempt(node("c", 3), 13)];
    let last = handoff(&source, &tried);
    assert!(
        last.check_assign(&node("d", 4), &uuid(14), true, 0)
            .is_err()
    );
    assert!(
        last.check_assign(&node("d", 4), &uuid(14), false, 0)
            .is_ok()
    );
    // The source that rebooted since still holds the files.
    assert!(last.check_assign(&node("a", 9), &uuid(14), true, 0).is_ok());

    // The source may take it early, where no other node has room: then that was the last attempt.
    let early = [attempt(source.clone(), 12)];
    let early = handoff(&source, &early);
    assert!(
        early
            .check_assign(&node("b", 2), &uuid(13), true, 0)
            .is_err()
    );
    assert!(early.check_exhaust(0).is_ok());
}

#[test]
fn a_handoff_is_given_up_only_once_it_is_spent() {
    let source = node("a", 1);
    let tried = [attempt(node("b", 2), 12)];
    let mut handoff = handoff(&source, &tried);
    assert!(handoff.check_exhaust(999).is_err());
    assert!(handoff.check_exhaust(1_000).is_ok());
    assert!(
        handoff
            .check_assign(&node("c", 3), &uuid(13), true, 1_000)
            .is_err()
    );
    handoff.retry_attempts = 1;
    assert!(handoff.check_exhaust(0).is_ok());
    assert!(
        handoff
            .check_assign(&node("c", 3), &uuid(13), true, 0)
            .is_err()
    );
}

/// Whatever two drivers ask in whatever order: the attempts stay within the plan, no node and no
/// restore repeats, the source's is the last, and until the handoff is spent somebody may take it.
#[test]
fn no_order_of_asks_breaks_the_plan() {
    let source = node("a", 1);
    let mut seed = 7_u64;
    let mut next = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    for _ in 0..20_000 {
        let retry_attempts = 1 + next(4);
        let mut attempts = Vec::new();
        for now in 0..12 {
            let held = Handoff {
                source: &source,
                attempts: &attempts,
                retry_attempts,
                retry_until_ms: 10,
            };
            let at = next(6);
            let target = node(
                ["a", "b", "c", "d", "e", "f"][at as usize],
                u128::from(at) + 1,
            );
            let operation = uuid(u128::from(next(8)) + 100);
            let open = next(2) == 0;
            assert_eq!(held.spent(now), held.check_exhaust(now).is_ok());
            if !held.spent(now) {
                assert!(held.check_assign(&source, &uuid(999), true, now).is_ok());
            }
            if held.check_assign(&target, &operation, open, now).is_err() {
                continue;
            }
            assert!(!held.spent(now));
            assert!(open <= (held.left() > 1 || target.node_id == "a"));
            attempts.push(attempt(target, 0));
            if let Some(last) = attempts.last_mut() {
                last.operation_id = operation;
            }
        }
        assert!(attempts.len() as u64 <= retry_attempts);
        for (i, one) in attempts.iter().enumerate() {
            assert!(one.owner.node_id != "a" || i + 1 == attempts.len());
            assert!(attempts[..i].iter().all(|other| {
                other.owner != one.owner && other.operation_id != one.operation_id
            }));
        }
    }
}

/// Every turn that a driver takes is one that the store lets it take, however much of the handoff
/// is spent and whatever is known of its source.
#[test]
fn the_store_takes_every_turn() {
    let source = node("a", 1);
    let others = [node("b", 2), node("c", 3), node("d", 4), node("e", 5)];
    for made in 0..=others.len() {
        for source_had_one in [false, true] {
            let mut tried: Vec<_> = (others.iter().take(made).cloned())
                .zip(20..)
                .map(|(owner, operation)| attempt(owner, operation))
                .collect();
            if source_had_one {
                tried.push(attempt(source.clone(), 40));
            }
            let handoff = handoff(&source, &tried);
            for (known, now) in [Source::Open, Source::Leaving, Source::Gone, Source::Unsure]
                .into_iter()
                .flat_map(|known| [(known, 0), (known, 1_000)])
            {
                let turn = handoff.turn(known, now);
                let case = format!("{made} attempts, {source_had_one}, {known:?}: {turn:?}");
                let gives_up = turn == Turn::GiveUp;
                assert_eq!(gives_up, handoff.check_exhaust(now).is_ok(), "{case}");
                let registered = known != Source::Gone;
                let takes = |target: &NodeInstanceKey, source_closed: bool| {
                    let open = registered && !source_closed;
                    handoff.check_assign(target, &uuid(90), open, now)
                };
                match turn {
                    Turn::GiveUp => {}
                    Turn::Wait => assert_eq!((known, tried.len()), (Source::Unsure, 2), "{case}"),
                    Turn::Source => takes(&source, false).unwrap(),
                    Turn::Another {
                        or_source,
                        source_closed,
                    } => {
                        takes(&node("f", 6), source_closed).unwrap();
                        if or_source {
                            takes(&source, source_closed).unwrap();
                        }
                        // Nobody is sent to a source that is gone, or that nobody knows of.
                        let there = matches!(known, Source::Open | Source::Leaving);
                        assert_eq!(or_source, there, "{case}");
                    }
                }
            }
        }
    }
}
