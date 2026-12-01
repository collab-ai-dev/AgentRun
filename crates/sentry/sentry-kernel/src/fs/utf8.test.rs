use super::*;

#[test]
fn valid_names_pass_unchanged() {
    assert!(matches!(decode(b"/usr/lib/caf\xc3\xa9"), Cow::Borrowed(_)));
    assert!(matches!(encode("/usr/lib"), Cow::Borrowed(_)));
}

#[test]
fn invalid_bytes_round_trip() {
    let raw: &[u8] = b"/tmp/\xff\xfe\x80name\xc3";
    let view = decode(raw);
    assert!(view.chars().all(|c| c != '\0'));
    assert!(view.contains('\u{10FFFF}'));
    assert_eq!(encode(&view).as_ref(), raw);
    for b in 0x80..=0xffu8 {
        let raw = [b'/', b, b'/'];
        let view = decode(&raw);
        assert_eq!(encode(&view).as_ref(), &raw[..], "byte {b:#x}");
        assert_eq!(view.matches('/').count(), 2);
    }
}

#[test]
fn the_top_characters_and_their_escapes_stay_distinct() {
    // U+10FFFF as valid UTF-8 is escaped byte by byte; the raw byte 0xFF maps to U+10FFFF.
    let top = "\u{10FFFF}".as_bytes().to_vec();
    let escaped = decode(&top);
    let byte = decode(b"\xff");
    assert_ne!(escaped, byte);
    assert_eq!(encode(&escaped).as_ref(), &top[..]);
    assert_eq!(encode(&byte).as_ref(), b"\xff");
    assert_eq!(escaped.chars().count(), 4);
}
