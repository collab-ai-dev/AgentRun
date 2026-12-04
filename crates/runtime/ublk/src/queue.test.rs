use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{UBLK_IO_RES_ABORT, UBLK_IO_RES_NEED_GET_DATA, UBLK_IO_RES_OK};

use super::*;

#[test]
fn a_tag_goes_round_fetch_serve_commit() {
    let now = Instant::now();
    let mut q = QueueState::new(2, 4);
    assert_eq!(q.q_id(), 2);
    assert_eq!(q.arm(), vec![0, 1, 2, 3]);
    assert!(q.arm().is_empty());
    assert_eq!(q.held_by_kernel(), 4);
    assert_eq!(q.complete(1, UBLK_IO_RES_OK, now), TagEvent::Request(1));
    assert_eq!(q.serving(), 1);
    assert!(q.answered(1));
    assert!(!q.answered(1));
    assert_eq!(q.tag(1), Some(TagState::Fetching));
    assert_eq!(q.held_by_kernel(), 4);
}

#[test]
fn a_queue_ends_when_every_fetch_is_aborted() {
    let now = Instant::now();
    let mut q = QueueState::new(0, 2);
    q.arm();
    assert_eq!(q.complete(0, UBLK_IO_RES_ABORT, now), TagEvent::Aborted(0));
    assert!(!q.is_ended());
    assert_eq!(q.complete(1, UBLK_IO_RES_ABORT, now), TagEvent::Aborted(1));
    assert!(q.is_ended());
}

#[test]
fn a_failed_command_ends_its_tag() {
    let now = Instant::now();
    let mut q = QueueState::new(0, 2);
    q.arm();
    assert_eq!(
        q.complete(0, -5, now),
        TagEvent::Failed { tag: 0, errno: 5 }
    );
    assert_eq!(
        q.complete(1, UBLK_IO_RES_NEED_GET_DATA, now),
        TagEvent::Failed { tag: 1, errno: 22 }
    );
    assert!(q.is_ended());
    assert_eq!(
        q.complete(9, UBLK_IO_RES_OK, now),
        TagEvent::Failed { tag: 9, errno: 22 }
    );
}

#[test]
fn a_tag_held_past_the_stall_is_found() {
    let now = Instant::now();
    let mut q = QueueState::new(0, 2);
    q.arm();
    q.complete(1, UBLK_IO_RES_OK, now);
    let stall = Duration::from_secs(120);
    assert_eq!(q.stalled(now + Duration::from_secs(119), stall), None);
    assert_eq!(q.stalled(now + stall, stall), Some(1));
}

#[test]
fn tokens_carry_slot_and_tag() {
    let token = command_token(70_000, 4095);
    assert_eq!(split_token(token), (70_000, 4095));
}
