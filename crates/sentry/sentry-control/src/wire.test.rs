use super::*;

fn encoded(f: impl FnOnce(&mut Encoder)) -> Vec<u8> {
    let mut e = Encoder::default();
    f(&mut e);
    e.into_inner()
}

#[test]
fn primitives_round_trip() {
    let bytes = encoded(|e| {
        e.u8(7);
        e.bool(true);
        e.u16(0xBEEF);
        e.i16(-1000);
        e.u32(0xDEAD_BEEF);
        e.i32(-2);
        e.u64(u64::MAX - 1);
        e.bytes(b"ab");
        e.str("ok");
        e.byte_list(&[b"x".to_vec(), Vec::new()]);
        e.option(Some(&5u32), |e, v| e.u32(*v));
        e.option(None::<&u32>, |e, v| e.u32(*v));
    });
    let d = &mut Decoder::new(&bytes);
    assert_eq!(d.u8().ok(), Some(7));
    assert_eq!(d.bool().ok(), Some(true));
    assert_eq!(d.u16().ok(), Some(0xBEEF));
    assert_eq!(d.i16().ok(), Some(-1000));
    assert_eq!(d.u32().ok(), Some(0xDEAD_BEEF));
    assert_eq!(d.i32().ok(), Some(-2));
    assert_eq!(d.u64().ok(), Some(u64::MAX - 1));
    assert_eq!(d.bytes().ok(), Some(b"ab".to_vec()));
    assert_eq!(d.string().ok().as_deref(), Some("ok"));
    assert_eq!(d.byte_list(16).ok(), Some(vec![b"x".to_vec(), Vec::new()]));
    assert_eq!(d.option(|d| d.u32()).ok(), Some(Some(5)));
    assert_eq!(d.option(|d| d.u32()).ok(), Some(None));
    assert_eq!(d.left(), 0);
}

#[test]
fn integers_are_little_endian() {
    assert_eq!(encoded(|e| e.u32(1)), [1, 0, 0, 0]);
    assert_eq!(encoded(|e| e.i16(-2)), [0xfe, 0xff]);
}

#[test]
fn any_nonzero_byte_is_true() {
    let d = &mut Decoder::new(&[0, 1, 2, 0xff]);
    assert_eq!(d.bool().ok(), Some(false));
    for _ in 0..3 {
        assert_eq!(d.bool().ok(), Some(true));
    }
}

#[test]
fn invalid_utf8_is_replaced() {
    let bytes = encoded(|e| e.bytes(&[b'a', 0xff, b'b']));
    let got = Decoder::new(&bytes).string().ok();
    assert_eq!(got.as_deref(), Some("a\u{fffd}b"));
}

#[test]
fn a_field_past_the_end_is_truncated() {
    let d = &mut Decoder::new(&[1, 2, 3]);
    assert!(matches!(d.u32(), Err(Error::Truncated { .. })));
    let bytes = encoded(|e| e.u32(10));
    assert!(matches!(
        Decoder::new(&bytes).bytes(),
        Err(Error::Truncated { .. })
    ));
}

#[test]
fn a_count_above_the_bytes_left_is_refused() {
    let bytes = encoded(|e| {
        e.u32(1_000_000);
        e.u8(0);
    });
    let got = Decoder::new(&bytes).byte_list(16);
    assert!(matches!(
        got,
        Err(Error::CountTooLarge {
            count: 1_000_000,
            left: 1,
            ..
        })
    ));
    let max = encoded(|e| e.u32(u32::MAX));
    assert!(matches!(
        Decoder::new(&max).list(8, |d| d.u8()),
        Err(Error::CountTooLarge { .. })
    ));
}
