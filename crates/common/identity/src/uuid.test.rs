use super::*;
use crate::error::Refusal;

#[test]
fn uuid_text_has_one_spelling() {
    let text = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
    let uuid = Uuid::parse(text).unwrap();
    assert_eq!(uuid.to_string(), text);
    assert_eq!(uuid.version(), 7);
    let refusal = |t: &str| Uuid::parse(t).unwrap_err().refusal();
    assert_eq!(
        refusal("0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3"),
        Some(Refusal::InvalidLength)
    );
    assert_eq!(
        refusal("0190F1E2D3C47A5B8C6D7E8F90A1B2C3"),
        Some(Refusal::InvalidCharacter)
    );
    assert_eq!(
        refusal("{190f1e2d3c47a5b8c6d7e8f90a1b2c}"),
        Some(Refusal::InvalidCharacter)
    );
}

#[test]
fn a_random_v7_carries_a_time_hint() {
    let uuid = Uuid::now_v7();
    assert_eq!(uuid.version(), 7);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    assert!(now.abs_diff(u128::from(uuid.time_hint_ms().unwrap())) < 60_000);
}

#[test]
fn only_the_whole_layout_of_version_7_has_a_time() {
    let hint = |text: &str| Uuid::parse(text).unwrap().time_hint_ms();
    assert_eq!(hint("00000000000070008000000000000000"), Some(0));
    assert_eq!(
        hint("ffffffffffff7fffbfffffffffffffff"),
        Some((1 << 48) - 1)
    );
    assert_eq!(
        hint("0190f1e2d3c47a5b8c6d7e8f90a1b2c3"),
        Some(0x0190_f1e2_d3c4)
    );
    for text in [
        "0190f1e2d3c44a5b8c6d7e8f90a1b2c3", // version 4
        "0190f1e2d3c48a5b8c6d7e8f90a1b2c3", // version 8
        "0190f1e2d3c47a5b0c6d7e8f90a1b2c3", // version 7 under each other variant
        "0190f1e2d3c47a5b4c6d7e8f90a1b2c3",
        "0190f1e2d3c47a5bcc6d7e8f90a1b2c3",
        "00000000000000000000000000000000",
    ] {
        assert_eq!(hint(text), None, "{text}");
    }
}

#[test]
fn serde_uses_the_text() {
    let uuid = Uuid::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let json = serde_json::to_string(&uuid).unwrap();
    assert_eq!(json, "\"0190f000aaaa7bbb8ccc0dddeeeefff0\"");
    assert_eq!(serde_json::from_str::<Uuid>(&json).unwrap(), uuid);
    assert!(serde_json::from_str::<Uuid>("\"0190F000AAAA7BBB8CCC0DDDEEEEFFF0\"").is_err());
}
