use super::*;
use crate::test_support::is_invalid;

#[test]
fn a_key_is_one_to_256_bytes() {
    assert_eq!(IdempotencyKey::parse("k").unwrap().as_str(), "k");
    assert!(IdempotencyKey::parse(&"a".repeat(255)).is_ok());
    assert!(IdempotencyKey::parse(&"a".repeat(256)).is_ok());
    assert!(is_invalid(IdempotencyKey::parse(&"a".repeat(257))));
    assert!(is_invalid(IdempotencyKey::parse("")));
}

#[test]
fn every_byte_is_visible_ascii() {
    assert!(IdempotencyKey::parse("!").is_ok());
    assert!(IdempotencyKey::parse("~").is_ok());
    assert!(IdempotencyKey::parse("retry-key-1/A:b@c").is_ok());
    assert!(is_invalid(IdempotencyKey::parse(" ")));
    assert!(is_invalid(IdempotencyKey::parse("a b")));
    assert!(is_invalid(IdempotencyKey::parse("a\u{7f}")));
    assert!(is_invalid(IdempotencyKey::parse("a\tb")));
    assert!(is_invalid(IdempotencyKey::parse("clé")));
    assert!(is_invalid(IdempotencyKey::from_bytes(&[0x41, 0x80])));
    assert!(is_invalid(IdempotencyKey::from_bytes(&[0x20])));
    assert_eq!(
        IdempotencyKey::from_bytes(b"x-1").unwrap().as_bytes(),
        b"x-1"
    );
}

#[test]
fn serde_goes_through_the_check() {
    let key: IdempotencyKey = serde_json::from_str("\"snap-1\"").unwrap();
    assert_eq!(key.to_string(), "snap-1");
    assert_eq!(serde_json::to_string(&key).unwrap(), "\"snap-1\"");
    assert!(serde_json::from_str::<IdempotencyKey>("\"\"").is_err());
    assert!(serde_json::from_str::<IdempotencyKey>("\"a b\"").is_err());
}
