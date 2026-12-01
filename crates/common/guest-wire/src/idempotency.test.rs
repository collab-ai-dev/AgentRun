use super::*;

#[test]
fn a_key_is_one_to_128_bytes() {
    assert!(IdempotencyKey::try_from("").is_err());
    assert_eq!(IdempotencyKey::try_from("k").unwrap().as_str(), "k");
    assert!(IdempotencyKey::try_from("k".repeat(128)).is_ok());
    assert!(IdempotencyKey::try_from("k".repeat(129)).is_err());
    // Bytes, not characters: 43 three-byte characters are 129 bytes.
    assert!(IdempotencyKey::try_from("é".repeat(64)).is_ok());
    assert!(IdempotencyKey::try_from("€".repeat(43)).is_err());
}

#[test]
fn a_key_is_its_text_on_the_wire() {
    let key = IdempotencyKey::try_from("op-1").unwrap();
    assert_eq!(serde_json::to_string(&key).unwrap(), r#""op-1""#);
    assert_eq!(
        serde_json::from_str::<IdempotencyKey>(r#""op-1""#).unwrap(),
        key
    );
    assert!(serde_json::from_str::<IdempotencyKey>(r#""""#).is_err());
    assert_eq!(key.to_string(), "op-1");
}

#[test]
fn the_retention_bounds_are_the_wire_s() {
    assert_eq!(REMEMBERED_ANSWERS, 4096);
    assert_eq!(REMEMBERED_BYTES, 16 * 1024 * 1024);
    assert_eq!(REMEMBERED_ANSWER_BYTES, 4096);
}
