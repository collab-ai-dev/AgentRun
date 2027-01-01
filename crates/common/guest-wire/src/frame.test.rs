use std::io::Cursor;

use super::{
    FrameBuffer, MAX_PAYLOAD_BYTES, frame_header, payload_length, read_frame, split_frame,
};

#[test]
fn a_payload_is_one_byte_to_one_mebibyte() {
    assert_eq!(payload_length([0, 0, 0, 1]).unwrap(), 1);
    assert_eq!(
        payload_length(MAX_PAYLOAD_BYTES.to_be_bytes()).unwrap(),
        1 << 20
    );
    assert!(payload_length([0, 0, 0, 0]).is_err());
    assert!(payload_length((MAX_PAYLOAD_BYTES + 1).to_be_bytes()).is_err());
    assert!(frame_header(0).is_err());
    assert!(frame_header(1 << 20).is_ok());
    assert!(frame_header((1 << 20) + 1).is_err());
}

#[test]
fn split_waits_for_a_whole_frame() {
    assert_eq!(split_frame(&[0, 0]).unwrap(), None);
    assert_eq!(split_frame(&[0, 0, 0, 2, 7]).unwrap(), None);
    let bytes = [0, 0, 0, 2, 7, 8, 9];
    assert_eq!(split_frame(&bytes).unwrap(), Some((&bytes[4..6], 6)));
    // A bad length is refused before its payload arrives.
    assert!(split_frame(&[0, 0x10, 0, 1]).is_err());
}

#[test]
fn read_refuses_a_length_before_it_allocates() {
    let mut payload = Vec::new();
    read_frame(&mut Cursor::new([0, 0, 0, 3, 1, 2, 3]), &mut payload).unwrap();
    assert_eq!(payload, [1, 2, 3]);
    // Over the bound: refused with nothing read past the header and nothing allocated.
    let mut payload = Vec::new();
    assert!(read_frame(&mut Cursor::new([0xff, 0xff, 0xff, 0xff]), &mut payload).is_err());
    assert_eq!(payload.capacity(), 0);
    assert!(read_frame(&mut Cursor::new([0, 0, 0, 3, 1]), &mut payload).is_err());
}

/// Reads as much of `stream` as `space` has room for, at most `most` bytes.
fn read_some(buffer: &mut FrameBuffer, stream: &mut &[u8], most: usize) {
    let space = buffer.space();
    let taken = (space.capacity() - space.len()).min(most).min(stream.len());
    assert!(taken > 0, "a read must have room");
    space.extend_from_slice(&stream[..taken]);
    *stream = &stream[taken..];
}

#[test]
fn a_buffer_gives_the_frames_of_a_stream_however_it_is_cut() {
    let lengths = [1usize, 7, 300, 1 << 20, 2, 70_000, 5];
    let mut stream = Vec::new();
    for (i, length) in lengths.iter().enumerate() {
        stream.extend_from_slice(&frame_header(*length).unwrap());
        stream.extend(std::iter::repeat_n(i as u8, *length));
    }
    for most in [1usize << 21, 4096, 1000] {
        let mut buffer = FrameBuffer::new(16 * 1024);
        let mut left = &stream[..];
        let mut got = Vec::new();
        loop {
            match buffer.next_frame().unwrap() {
                Some(payload) => got.push(payload),
                None if left.is_empty() => break,
                None => read_some(&mut buffer, &mut left, most),
            }
        }
        assert!(buffer.is_empty());
        let seen: Vec<_> = got.iter().map(|payload| payload.len()).collect();
        assert_eq!(seen, lengths);
        for (i, payload) in got.iter().enumerate() {
            assert!(payload.iter().all(|byte| *byte == i as u8));
        }
    }
}

#[test]
fn a_buffer_takes_a_large_frame_without_moving_it() {
    let mut buffer = FrameBuffer::new(16 * 1024);
    buffer
        .space()
        .extend_from_slice(&frame_header(1 << 20).unwrap());
    assert!(buffer.next_frame().unwrap().is_none());
    let space = buffer.space();
    assert!(space.capacity() - space.len() >= 1 << 20);
    let begins = space.as_ptr();
    space.extend_from_slice(&vec![7; 1 << 20]);
    let payload = buffer.next_frame().unwrap().unwrap();
    assert_eq!(payload.as_ptr(), begins.wrapping_add(4));
}

#[test]
fn a_buffer_refuses_a_length_before_it_takes_room() {
    let mut buffer = FrameBuffer::new(64);
    buffer.space().extend_from_slice(&[0xff; 4]);
    assert!(buffer.next_frame().is_err());
    assert!(!buffer.is_empty());
}
