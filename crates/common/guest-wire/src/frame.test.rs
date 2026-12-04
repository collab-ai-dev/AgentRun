use std::io::Cursor;

use super::{MAX_PAYLOAD_BYTES, frame_header, payload_length, read_frame, split_frame};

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
