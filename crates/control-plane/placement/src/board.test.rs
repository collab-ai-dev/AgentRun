use std::sync::Arc;

use agentrun_scheduling::RejectionCode;

use super::*;
use crate::testkit::key;

#[test]
fn a_healthy_board_is_empty_and_open() {
    let board = FaultBoard::new();
    let node = key("node-a", 1);
    assert!(board.is_empty());
    assert_eq!(board.look(&node, &[], 0, UnixMs(0)).1, FaultBand::CLEAR);
    assert_eq!(board.gate(&node, UnixMs(0)), Gate::Open);
    assert!(board.take_trial(&node, UnixMs(0)).is_none());
}

#[test]
fn faults_trip_a_node_and_a_success_clears_its_entry() {
    let board = FaultBoard::new();
    let node = key("node-a", 1);
    board.weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(0));
    assert_eq!(board.len(), 1);
    assert_eq!(board.look(&node, &[], 0, UnixMs(0)).1.get(), 4);
    board.weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(0));
    assert_eq!(board.gate(&node, UnixMs(0)), Gate::Trial);
    let trial = board.take_trial(&node, UnixMs(0)).unwrap();
    assert_eq!(board.gate(&node, UnixMs(0)), Gate::Shut);
    board.weigh(&node, Answer::Accepted, &[], 0, UnixMs(10));
    assert!(board.end_trial(&trial, UnixMs(10)));
    assert_eq!(board.gate(&node, UnixMs(10)), Gate::Open);
    // A success leaves a small level: the entry stays until it decays.
    board.weigh(&node, Answer::Accepted, &[], 0, UnixMs(200_000));
    assert!(board.is_empty());
}

#[test]
fn the_end_of_an_earlier_trial_leaves_the_node_s_present_one_out() {
    let board = FaultBoard::new();
    let node = key("node-a", 1);
    for _ in 0..2 {
        board.weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(0));
    }
    let first = board.take_trial(&node, UnixMs(0)).unwrap();
    assert!(board.end_trial(&first, UnixMs(10)));
    let second = board.take_trial(&node, UnixMs(1_000)).unwrap();
    // The first is ended again when its wait ends: another create holds the node's trial now.
    assert!(!board.end_trial(&first, UnixMs(1_010)));
    assert_eq!(board.gate(&node, UnixMs(1_010)), Gate::Shut);
    assert!(board.end_trial(&second, UnixMs(1_020)));
}

#[test]
fn another_incarnation_replaces_the_entry() {
    let board = FaultBoard::new();
    let old = key("node-a", 1);
    let new = key("node-a", 2);
    board.weigh(&old, Answer::NoAnswer, &[], 0, UnixMs(0));
    board.weigh(&old, Answer::NoAnswer, &[], 0, UnixMs(0));
    // The new incarnation is clear; the old one's entry no longer answers.
    assert_eq!(board.gate(&new, UnixMs(0)), Gate::Open);
    board.weigh(
        &new,
        Answer::Rejected {
            code: RejectionCode::NodeBusy,
            subject: None,
            retry_after_ms: 300,
        },
        &[],
        0,
        UnixMs(0),
    );
    assert_eq!(board.len(), 1);
    assert_eq!(board.gate(&old, UnixMs(0)), Gate::Open);
    assert_eq!(board.look(&new, &[], 0, UnixMs(0)).1.get(), 2);
    board.forget(&new.node_id);
    assert!(board.is_empty());
}

#[test]
fn the_board_is_shared_across_threads() {
    let board = Arc::new(FaultBoard::new());
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let board = Arc::clone(&board);
            std::thread::spawn(move || {
                for n in 0..50u8 {
                    let node = key(&format!("node-{t}-{n}"), 1);
                    board.weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(0));
                    board.weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(0));
                    assert!(board.take_trial(&node, UnixMs(0)).is_some());
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(board.len(), 400);
    for t in 0..8 {
        for n in 0..50u8 {
            board.forget(&key(&format!("node-{t}-{n}"), 1).node_id);
        }
    }
    assert!(board.is_empty());
}

/// What fails at one origin never closes the node to what does not read it.
#[test]
fn the_faults_of_an_origin_trip_no_node() {
    let board = FaultBoard::new();
    let node = key("node-0", 1);
    let origin = |name: &str| Subject::Origin(name.to_owned());
    let (failing, other) = (origin("o"), origin("p"));
    let refused = Answer::Rejected {
        code: RejectionCode::NodeFault,
        subject: Some(&failing),
        retry_after_ms: 0,
    };
    let carried = std::slice::from_ref(&failing);
    let now = UnixMs(0);
    board.weigh(&node, refused, carried, 0, now);
    assert_eq!(board.look(&node, carried, 0, now).1.get(), 4);
    for _ in 0..8 {
        board.weigh(&node, refused, carried, 0, now);
    }
    for clear in [std::slice::from_ref(&other), &[]] {
        assert_eq!(
            board.look(&node, clear, 0, now),
            (Gate::Open, FaultBand::CLEAR)
        );
    }
    assert_eq!(board.look(&node, carried, 0, now).0, Gate::Open);
}

/// Threads that weigh the answers of the same nodes at once leave what one alone would: after a
/// success at each, every node is clear and open.
#[test]
fn threads_that_weigh_the_same_nodes_agree() {
    const NODES: usize = 64;
    let board = Arc::new(FaultBoard::new());
    let node = |n: usize| key(&format!("node-{n}"), 1);
    std::thread::scope(|scope| {
        for t in 0..8usize {
            let board = &board;
            scope.spawn(move || {
                for round in 0..200usize {
                    let node = node((round * 7 + t * 13) % NODES);
                    let answer = if (round + t) % 3 == 0 {
                        Answer::Accepted
                    } else {
                        Answer::NoAnswer
                    };
                    board.weigh(&node, answer, &[], 0, UnixMs(0));
                    let (_, band) = board.look(&node, &[], 0, UnixMs(0));
                    assert!(band <= FaultBand::WORST);
                }
            });
        }
    });
    let shut = (0..NODES)
        .filter(|n| board.look(&node(*n), &[], 0, UnixMs(0)).0 != Gate::Open)
        .count() as i64;
    assert_eq!(board.census(UnixMs(0)).tripped, shut);
    for n in 0..NODES {
        for _ in 0..3 {
            board.weigh(&node(n), Answer::Accepted, &[], 0, UnixMs(0));
        }
    }
    assert_eq!(board.census(UnixMs(0)), Marked::default());
    for n in 0..NODES {
        assert_eq!(
            board.look(&node(n), &[], 0, UnixMs(0)),
            (Gate::Open, FaultBand::CLEAR)
        );
    }
}
