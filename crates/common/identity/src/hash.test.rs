use super::*;

#[test]
fn every_field_is_length_prefixed() {
    // H("d", "ab") differs from H("d", "a", "b"): the lengths are part of the input.
    let one = SharedHash::new("d").text("ab").finish();
    let two = SharedHash::new("d").text("a").text("b").finish();
    assert_ne!(one, two);
}

#[test]
fn the_layouts_set_version_and_variant() {
    let d = [0xffu8; 32];
    assert_eq!(v8(&d).version(), 8);
    assert_eq!(v8(&d).as_bytes()[8] >> 6, 0b10);
    let t = v7(0x0102_0304_0506, &d);
    assert_eq!(t.version(), 7);
    assert_eq!(&t.as_bytes()[0..6], &[1, 2, 3, 4, 5, 6]);
    assert_eq!(t.time_hint_ms(), Some(0x0102_0304_0506));
}

#[test]
fn keep_carries_the_source_layout() {
    let d = [0x5au8; 32];
    let source7 = v7(1_767_225_600_123, &[0x11; 32]);
    let kept = keep(source7, &d);
    assert_eq!(kept.version(), 7);
    assert_eq!(kept.time_hint_ms(), source7.time_hint_ms());
    let source8 = v8(&[0x22; 32]);
    assert_eq!(keep(source8, &d).version(), 8);
    assert_eq!(keep(source8, &d).time_hint_ms(), None);
}

#[test]
fn follow_on_takes_the_fallback_for_a_v8_source() {
    let d = [0x33u8; 32];
    let v8_source = v8(&[0x44; 32]);
    assert_eq!(follow_on(v8_source, 42, &d).time_hint_ms(), Some(42));
    let v7_source = v7(7, &[0x44; 32]);
    assert_eq!(follow_on(v7_source, 42, &d).time_hint_ms(), Some(7));
}

#[test]
fn an_optional_field_marks_its_presence() {
    let absent = SharedHash::new("d").optional(None).text("a").finish();
    let empty = SharedHash::new("d").optional(Some(b"")).text("a").finish();
    let moved = SharedHash::new("d").optional(Some(b"a")).finish();
    assert_ne!(absent, empty);
    assert_ne!(absent, moved);
    assert_ne!(empty, moved);
    let present = SharedHash::new("d").bytes(&[1]).text("a").finish();
    assert_eq!(SharedHash::new("d").optional(Some(b"a")).finish(), present);
}

#[test]
fn a_boundary_between_two_fields_counts() {
    let joined = |a: &str, b: &str| SharedHash::new("d").text(a).text(b).finish();
    assert_ne!(joined("ab", "c"), joined("a", "bc"));
    assert_ne!(joined("abc", ""), joined("", "abc"));
    let domain = |domain: &str, a: &str| SharedHash::new(domain).text(a).finish();
    assert_ne!(domain("da", "b"), domain("d", "ab"));
}

/// Flips each bit of a digest and sees which bits of the ID follow it.
#[test]
fn every_bit_but_the_layout_s_comes_from_the_digest() {
    const VERSION_AND_VARIANT: [usize; 6] = [48, 49, 50, 51, 64, 65];
    let source = Uuid::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    type Layout<'a> = &'a dyn Fn(&[u8; 32]) -> Uuid;
    let layouts: [(Layout<'_>, usize); 3] = [
        (&|d| v8(d), 0),
        (&|d| v7(1_767_225_600_123, d), 48),
        (&|d| keep(source, d), 48),
    ];
    let digest = SharedHash::new("d").text("bits").finish();
    for (index, (layout, time_bits)) in layouts.into_iter().enumerate() {
        let whole = u128::from_be_bytes(*layout(&digest).as_bytes());
        for bit in 0..128usize {
            let mut flipped = digest;
            flipped[bit / 8] ^= 0x80 >> (bit % 8);
            let changed = whole ^ u128::from_be_bytes(*layout(&flipped).as_bytes());
            let fixed = bit < time_bits || VERSION_AND_VARIANT.contains(&bit);
            let expected = if fixed { 0 } else { 1u128 << (127 - bit) };
            assert_eq!(changed, expected, "layout {index}, bit {bit}");
        }
    }
}

#[test]
fn what_follows_an_id_that_only_looks_like_version_7_takes_the_time_given() {
    let odd = Uuid::parse("0190f1e2d3c47a5b0c6d7e8f90a1b2c3").unwrap();
    assert_eq!(follow_on(odd, 42, &[0x33; 32]).time_hint_ms(), Some(42));
}
