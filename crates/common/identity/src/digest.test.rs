use serde_json::json;

use super::*;

#[test]
fn canon_sorts_keys_and_drops_null_members() {
    let body = json!({"b": 1, "a": {"y": null, "x": [3, null, "s"]}, "c": null});
    assert_eq!(
        String::from_utf8(canon(&body).unwrap()).unwrap(),
        r#"{"a":{"x":[3,null,"s"]},"b":1}"#
    );
}

#[test]
fn canon_escapes_exactly_the_listed_characters() {
    let body = json!("q\"b\\/\u{8}\t\n\u{c}\r\u{1}\u{1f}\u{7f}ü");
    assert_eq!(
        String::from_utf8(canon(&body).unwrap()).unwrap(),
        "\"q\\\"b\\\\/\\b\\t\\n\\f\\r\\u0001\\u001f\u{7f}ü\""
    );
}

#[test]
fn canon_refuses_a_float() {
    assert!(canon(&json!({"a": 1.5})).is_err());
    assert!(canon(&json!({"a": -3})).is_ok());
    assert!(canon(&json!({"a": u64::MAX})).is_ok());
}

#[test]
fn a_digest_has_one_spelling() {
    let d = SemanticDigest::of_bytes(b"x");
    assert_eq!(SemanticDigest::parse(&d.to_string()).unwrap(), d);
    assert!(SemanticDigest::parse(&d.to_string().to_uppercase()).is_err());
    assert!(ContentDigest::parse("sha256:00").is_err());
    assert!(ContentDigest::parse(&format!("sha512:{}", "0".repeat(64))).is_err());
}

#[test]
fn every_route_name_round_trips() {
    for route in DigestRoute::ALL {
        assert_eq!(DigestRoute::parse(route.as_str()).unwrap(), *route);
    }
    assert!(DigestRoute::parse("sandboxes.create").is_err());
}
