use OutputStream::{Stderr, Stdout};

use super::*;

fn bytes(len: usize) -> Bytes {
    Bytes::from(vec![7; len])
}

fn taken(queue: &mut OutputQueue) -> Vec<(OutputStream, u64, usize)> {
    std::iter::from_fn(|| queue.take())
        .map(|(chunk, _)| (chunk.stream, chunk.offset, chunk.data.len()))
        .collect()
}

#[test]
fn short_output_is_joined_and_keeps_its_order() {
    let mut queue = OutputQueue::new(Some(1 << 20), 0);
    for at in 0..100 {
        queue.push(Stdout, at * 10, bytes(10)).unwrap();
    }
    queue.push(Stderr, 0, bytes(5)).unwrap();
    queue.push(Stdout, 1000, bytes(1)).unwrap();
    assert_eq!(
        taken(&mut queue),
        [(Stdout, 0, 1000), (Stderr, 0, 5), (Stdout, 1000, 1)]
    );
}

#[test]
fn a_chunk_grows_to_its_bound_and_no_further() {
    let mut queue = OutputQueue::new(Some(1 << 20), 0);
    queue.push(Stdout, 0, bytes(JOINED - 1)).unwrap();
    queue.push(Stdout, JOINED as u64 - 1, bytes(1)).unwrap();
    queue.push(Stdout, JOINED as u64, bytes(1)).unwrap();
    assert_eq!(
        taken(&mut queue),
        [(Stdout, 0, JOINED), (Stdout, JOINED as u64, 1)]
    );
}

#[test]
fn many_chunks_of_two_streams_in_turn_stay_few() {
    let mut queue = OutputQueue::new(Some(1 << 20), 0);
    for at in 0..4 * CHUNKS as u64 {
        queue.push(Stdout, at, bytes(1)).unwrap();
        queue.push(Stderr, at, bytes(1)).unwrap();
    }
    let chunks = taken(&mut queue);
    assert!(chunks.len() <= CHUNKS + 1, "{}", chunks.len());
    for stream in [Stdout, Stderr] {
        let mut next = 0;
        for (_, offset, len) in chunks.iter().filter(|chunk| chunk.0 == stream) {
            assert_eq!(*offset, next);
            next += *len as u64;
        }
        assert_eq!(next, 4 * CHUNKS as u64);
    }
}

#[test]
fn credit_is_told_once_half_the_window_is_used_and_counts_from_what_was_taken() {
    let mut queue = OutputQueue::new(Some(100), 0);
    queue.push(Stdout, 0, bytes(40)).unwrap();
    assert_eq!(queue.take().unwrap().1, None);
    queue.push(Stdout, 40, bytes(20)).unwrap();
    assert_eq!(queue.take().unwrap().1, Some(160));
    // A stream that begins later has its window from there.
    queue.push(Stderr, 5000, bytes(100)).unwrap();
    assert_eq!(queue.take().unwrap().1, Some(5200));
}

#[test]
fn output_past_the_credit_or_sent_before_breaks_the_rule() {
    let mut queue = OutputQueue::new(Some(100), 0);
    queue.push(Stdout, 0, bytes(100)).unwrap();
    assert!(matches!(
        queue.push(Stdout, 100, bytes(1)),
        Err(Refused::Broken(_))
    ));
    assert!(matches!(
        queue.push(Stdout, 99, bytes(1)),
        Err(Refused::Broken(_))
    ));
    // The other stream has a window of its own.
    queue.push(Stderr, 0, bytes(100)).unwrap();
}

#[test]
fn a_gap_begins_a_new_chunk_at_its_offset() {
    let mut queue = OutputQueue::new(Some(1000), 0);
    queue.push(Stdout, 0, bytes(10)).unwrap();
    queue.push(Stdout, 50, bytes(10)).unwrap();
    assert_eq!(taken(&mut queue), [(Stdout, 0, 10), (Stdout, 50, 10)]);
}

#[test]
fn without_credit_a_reader_that_is_too_slow_falls_behind() {
    let mut queue = OutputQueue::new(None, 100);
    queue.push(Stdout, 0, bytes(60)).unwrap();
    assert_eq!(queue.push(Stdout, 60, bytes(41)), Err(Refused::Behind));
    let mut queue = OutputQueue::new(None, 100);
    for at in 0..10 {
        queue.push(Stdout, at * 60, bytes(60)).unwrap();
        assert_eq!(queue.take().unwrap().1, None);
    }
}

#[test]
fn released_output_is_dropped_and_needs_no_credit() {
    let mut queue = OutputQueue::new(Some(100), 0);
    queue.push(Stdout, 0, bytes(100)).unwrap();
    assert!(queue.release());
    assert!(queue.take().is_none());
    queue.push(Stdout, 100, bytes(5000)).unwrap();
    queue.push(Stderr, 0, bytes(5000)).unwrap();
    assert!(queue.take().is_none());
    assert!(!OutputQueue::new(None, 100).release());
}
