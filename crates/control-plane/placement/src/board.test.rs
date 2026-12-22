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
    assert!(!board.take_trial(&node, UnixMs(0)));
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
    assert!(board.take_trial(&node, UnixMs(0)));
    assert_eq!(board.gate(&node, UnixMs(0)), Gate::Shut);
    board.weigh(&node, Answer::Accepted, &[], 0, UnixMs(10));
    assert!(board.end_trial(&node, UnixMs(10)));
    assert_eq!(board.gate(&node, UnixMs(10)), Gate::Open);
    // A success leaves a small level: the entry stays until it decays.
    board.weigh(&node, Answer::Accepted, &[], 0, UnixMs(200_000));
    assert!(board.is_empty());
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
                    assert!(board.take_trial(&node, UnixMs(0)));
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
