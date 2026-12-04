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
