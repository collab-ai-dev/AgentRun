#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn whole_lines_stay_within_the_bound_and_positions_count_from_the_first_byte() {
    let ring = LogRing::with_capacity(3, 10);
    assert_eq!(ring.serial(), 3);
    ring.push(b"aaa\nbbb\n");
    assert_eq!(ring.snapshot(), (0, b"aaa\nbbb\n".to_vec()));
    ring.push(b"ccc\n");
    // The oldest whole line left: the ring begins on a line.
    assert_eq!(ring.snapshot(), (4, b"bbb\nccc\n".to_vec()));
    ring.push(b"dd");
    assert_eq!(ring.snapshot(), (4, b"bbb\nccc\ndd".to_vec()));
    ring.push(b"d\n");
    assert_eq!(ring.snapshot(), (8, b"ccc\nddd\n".to_vec()));
}

#[test]
fn a_line_longer_than_the_ring_keeps_its_end() {
    let ring = LogRing::with_capacity(1, 10);
    ring.push(b"x\n0123456789abcdef");
    assert_eq!(ring.snapshot(), (8, b"6789abcdef".to_vec()));
    ring.push(b"\n");
    assert_eq!(ring.snapshot(), (9, b"789abcdef\n".to_vec()));
}

#[test]
fn the_drain_reads_its_pipe_to_the_end_in_pieces() {
    let ring = LogRing::new(1);
    let line = format!("{{\"event\":\"start\",\"pad\":\"{}\"}}\n", "p".repeat(100));
    let text = line.repeat(1000);
    drain(&ring, text.as_bytes());
    let (first, bytes) = ring.snapshot();
    assert_eq!(first + bytes.len() as u64, text.len() as u64);
    assert!(bytes.len() <= RING_BYTES);
    assert!(bytes.starts_with(b"{\"event\""));
    assert!(bytes.ends_with(b"\"}\n"));
}
