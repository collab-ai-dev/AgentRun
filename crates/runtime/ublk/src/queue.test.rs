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

/// The list and the counts say what a look at every tag says, whatever the order of requests,
/// answers and ends.
#[test]
fn the_queue_s_answers_are_those_of_a_look_at_every_tag() {
    let begun = Instant::now();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |most: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % most
    };
    for depth in [1u16, 2, 7, 64] {
        let mut q = QueueState::new(0, depth);
        q.arm();
        for step in 0..2_000u64 {
            let now = begun + Duration::from_nanos(step);
            let tag = next(u64::from(depth) + 1) as u16;
            match next(100) {
                0 => {
                    q.complete(tag, UBLK_IO_RES_ABORT, now);
                }
                1 => {
                    q.complete(tag, -5, now);
                }
                2 => q.never_fetched(tag),
                3..50 => {
                    q.answered(tag);
                }
                // What a commit gives back a completion may answer at once.
                _ if q.tag(tag) == Some(TagState::Fetching) => {
                    q.complete(tag, UBLK_IO_RES_OK, now);
                }
                _ => {}
            }
            let since = |tag| match q.tag(tag) {
                Some(TagState::Serving { since }) => Some((since, tag)),
                _ => None,
            };
            let oldest = (0..depth).filter_map(since).min();
            assert_eq!(q.oldest_serving(), oldest.map(|(since, _)| since));
            assert_eq!(q.stalled(now, Duration::ZERO), oldest.map(|(_, tag)| tag));
            assert_eq!(q.serving(), (0..depth).filter_map(since).count());
            let has_ended = (0..depth).all(|tag| q.tag(tag) == Some(TagState::Ended));
            assert_eq!(q.is_ended(), has_ended);
            if has_ended {
                q = QueueState::new(0, depth);
                q.arm();
            }
        }
    }
}
