use super::*;
use crate::request::Request;

#[test]
fn the_worked_hello() {
    let frame = Request::Hello { version: 8 }.encode(1);
    assert_eq!(frame, [0x09, 0, 0, 0, 0x01, 0, 0, 0, 0x01, 0x08, 0, 0, 0]);
    let split = split(&frame).ok().flatten();
    assert_eq!(
        split,
        Some((
            Frame {
                id: 1,
                kind: 1,
                payload: &[8, 0, 0, 0]
            },
            frame.len()
        ))
    );
}

#[test]
fn a_short_buffer_waits() {
    let frame = Request::Hello { version: 8 }.encode(3);
    for cut in 0..frame.len() {
        assert_eq!(split(&frame[..cut]).ok(), Some(None), "cut at {cut}");
    }
}

#[test]
fn a_frame_above_the_bound_is_too_large() {
    let mut buf = (FRAME_BOUND + 1).to_le_bytes().to_vec();
    assert!(matches!(
        split(&buf),
        Err(Error::FrameTooLarge { length, .. }) if length == FRAME_BOUND + 1
    ));
    // The bound itself is a length a frame may hold.
    buf[..4].copy_from_slice(&FRAME_BOUND.to_le_bytes());
    assert_eq!(split(&buf).ok(), Some(None));
}

#[test]
fn a_frame_shorter_than_its_kind_is_truncated() {
    for length in 0..MIN_LENGTH {
        let mut buf = length.to_le_bytes().to_vec();
        buf.extend_from_slice(&[0; 8]);
        assert!(
            matches!(split(&buf), Err(Error::Truncated { .. })),
            "length {length}"
        );
    }
}

#[test]
fn the_buffer_splits_frames_as_they_complete() {
    let mut bytes = Request::List.encode(1);
    bytes.extend(Request::Health.encode(2));
    bytes.extend(Request::Release { pid: 9 }.encode(3));
    let mut buffer = FrameBuffer::new();
    let mut seen = Vec::new();
    for chunk in bytes.chunks(3) {
        buffer.extend(chunk);
        while let Some(frame) = buffer.next_frame().ok().flatten() {
            seen.push((frame.id, frame.kind, frame.payload.to_vec()));
        }
    }
    assert_eq!(
        seen,
        [
            (1, Request::LIST, vec![]),
            (2, Request::HEALTH, vec![]),
            (3, Request::RELEASE, vec![9, 0, 0, 0])
        ]
    );
    assert_eq!(buffer.pending(), 0);
}

#[test]
fn the_buffer_reads_past_an_oversized_frame() {
    let big = 64u32;
    let mut buffer = FrameBuffer::new();
    // An oversized length field, then part of its body.
    let mut head = (FRAME_BOUND + big).to_le_bytes().to_vec();
    head.extend_from_slice(&[0xaa; 10]);
    buffer.extend(&head);
    assert!(matches!(
        buffer.next_frame(),
        Err(Error::FrameTooLarge { .. })
    ));
    buffer.skip_oversized();
    assert!(buffer.skipping());
    // The rest of its body, then a good frame in the same read.
    let rest = (FRAME_BOUND + big) as usize - 10;
    let mut tail = vec![0xbb; rest];
    tail.extend(Request::Threads.encode(5));
    buffer.extend(&tail);
    assert!(!buffer.skipping());
    let frame = buffer.next_frame().ok().flatten();
    assert_eq!(frame.map(|f| (f.id, f.kind)), Some((5, Request::THREADS)));
}

#[test]
fn encode_frame_writes_the_length_of_the_rest() {
    let frame = encode_frame(7, 42, |e| e.u64(1));
    assert_eq!(frame_length(&frame), Some(13));
    assert_eq!(frame.len(), 17);
    assert_eq!(&frame[4..9], &[7, 0, 0, 0, 42]);
}
