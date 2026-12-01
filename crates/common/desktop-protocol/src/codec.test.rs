use super::*;

#[test]
fn hex_round_trips() {
    let bytes = [0x00, 0x0f, 0xa5, 0xff];
    let text = hex(&bytes);
    assert_eq!(text, "000fa5ff");
    assert_eq!(parse_hex::<4>("x", &text).unwrap(), bytes);
    assert!(is_lower_hex(&text, 8));
}

#[test]
fn hex_refuses_uppercase_odd_and_foreign_digits() {
    assert!(parse_hex::<2>("x", "00FF").is_err());
    assert!(parse_hex::<2>("x", "00f").is_err());
    assert!(parse_hex::<2>("x", "00fg").is_err());
    assert!(parse_hex::<2>("x", "00ff00").is_err());
    assert!(!is_lower_hex("00FF", 4));
    assert!(!is_lower_hex("00ff", 6));
}
