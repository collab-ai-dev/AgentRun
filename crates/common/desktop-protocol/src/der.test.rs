use super::*;

fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    push_tlv(&mut out, tag, content);
    out
}

#[test]
fn lengths_take_their_minimal_form() {
    assert_eq!(tlv(OCTET_STRING, &[7; 3])[..2], [0x04, 0x03]);
    assert_eq!(tlv(OCTET_STRING, &[7; 0x7f])[..2], [0x04, 0x7f]);
    assert_eq!(tlv(OCTET_STRING, &[7; 0x80])[..3], [0x04, 0x81, 0x80]);
    assert_eq!(tlv(OCTET_STRING, &[7; 0xff])[..3], [0x04, 0x81, 0xff]);
    assert_eq!(
        tlv(OCTET_STRING, &[7; 0x100])[..4],
        [0x04, 0x82, 0x01, 0x00]
    );
    assert_eq!(
        tlv(OCTET_STRING, &[7; 0x1_0000])[..5],
        [0x04, 0x83, 0x01, 0x00, 0x00]
    );
    for len in [0usize, 1, 0x7f, 0x80, 0xff, 0x100, 0x4000, 0x1_0000] {
        let bytes = tlv(OCTET_STRING, &vec![1; len]);
        let mut reader = Reader::new(&bytes);
        let (tag, content) = reader.next().unwrap();
        assert_eq!(tag, OCTET_STRING);
        assert_eq!(content.len(), len);
        assert!(reader.is_empty());
    }
}

#[test]
fn integers_take_their_minimal_form() {
    assert_eq!(integer_content(0), [0x00]);
    assert_eq!(integer_content(1), [0x01]);
    assert_eq!(integer_content(0x7f), [0x7f]);
    assert_eq!(integer_content(0x80), [0x00, 0x80]);
    assert_eq!(integer_content(3390), [0x0d, 0x3e]);
    assert_eq!(integer_content(0xffff), [0x00, 0xff, 0xff]);
    assert_eq!(
        integer_content(u64::MAX),
        [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
    );
    for value in [0, 1, 0x7f, 0x80, 0xff, 3390, 0xffff, u64::MAX] {
        assert_eq!(
            read_integer(&integer_content(value), u64::MAX).unwrap(),
            value
        );
    }
}

#[test]
fn integers_refuse_what_der_refuses() {
    assert!(read_integer(&[], u64::MAX).is_err());
    assert!(read_integer(&[0x80], u64::MAX).is_err());
    assert!(read_integer(&[0x00, 0x01], u64::MAX).is_err());
    assert!(read_integer(&[0x01; 9], u64::MAX).is_err());
    assert!(read_integer(&[0x01, 0x00], 0xff).is_err());
    assert_eq!(read_integer(&[0x00, 0x80], 0xff).unwrap(), 0x80);
}

#[test]
fn the_reader_refuses_what_der_refuses() {
    for bytes in [
        vec![0x04],
        vec![0x04, 0x02, 0x00],
        vec![0x04, 0x80, 0x00, 0x00],
        vec![0x04, 0x81, 0x05, 0, 0, 0, 0, 0],
        vec![0x04, 0x82, 0x00, 0x80],
        vec![0x04, 0x85, 1, 0, 0, 0, 0],
        vec![0x1f, 0x01, 0x00],
    ] {
        let mut reader = Reader::new(&bytes);
        assert!(reader.next().is_err(), "{bytes:02x?}");
    }
}

#[test]
fn an_explicit_field_holds_exactly_one_value_of_its_type() {
    let mut out = Vec::new();
    push_explicit(&mut out, 2, UTF8_STRING, b"text");
    let mut reader = Reader::new(&out);
    let (tag, content) = reader.next().unwrap();
    assert_eq!(context_number(tag), Some(2));
    assert_eq!(Reader::single(content, UTF8_STRING).unwrap(), b"text");
    assert!(Reader::single(content, OCTET_STRING).is_err());
    let mut doubled = tlv(UTF8_STRING, b"a");
    doubled.extend(tlv(UTF8_STRING, b"b"));
    assert!(Reader::single(&doubled, UTF8_STRING).is_err());
    assert_eq!(context_number(SEQUENCE), None);
    assert_eq!(context_number(0xbf), None);
    assert_eq!(read_utf8(b"ok").unwrap(), "ok");
    assert!(read_utf8(&[0xff]).is_err());
}
