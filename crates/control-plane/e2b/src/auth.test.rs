use axum::http::{HeaderMap, HeaderValue};

use super::{E2bKey, KEY_LEN, presented_key};
use crate::error::FacadeError;

fn key(digit: char) -> String {
    format!("e2b_{}", digit.to_string().repeat(64))
}

#[test]
fn a_key_has_one_spelling() {
    assert_eq!(KEY_LEN, 68);
    assert!(E2bKey::parse(key('a').as_bytes()).is_ok());
    assert!(E2bKey::parse(key('0').as_bytes()).is_ok());
    let refused = [
        String::new(),
        "e2b_".to_owned(),
        key('A'),
        key('g'),
        format!("E2B_{}", "a".repeat(64)),
        format!("e2b-{}", "a".repeat(64)),
        format!("e2b_{}", "a".repeat(63)),
        format!("e2b_{}", "a".repeat(65)),
        format!(" {}", key('a')),
    ];
    for text in refused {
        let error = E2bKey::parse(text.as_bytes()).unwrap_err();
        assert!(matches!(error, FacadeError::MalformedKey { .. }), "{text}");
    }
}

#[test]
fn a_key_never_shows_in_debug() {
    let k = E2bKey::parse(key('7').as_bytes()).unwrap();
    assert_eq!(format!("{k:?}"), "E2bKey(..)");
}

#[test]
fn a_request_presents_exactly_one_well_formed_key() {
    let mut headers = HeaderMap::new();
    let error = presented_key(&headers).unwrap_err();
    assert_eq!(error.answer().status, 401);

    // Header names are case insensitive: the SDK sends `X-API-KEY`.
    headers.insert("X-API-KEY", HeaderValue::from_str(&key('a')).unwrap());
    assert_eq!(
        presented_key(&headers).unwrap().as_bytes(),
        key('a').as_bytes()
    );

    headers.append("x-api-key", HeaderValue::from_str(&key('b')).unwrap());
    let error = presented_key(&headers).unwrap_err();
    assert_eq!(error.answer().status, 401);
    assert!(error.to_string().contains("more than one"));

    let mut headers = HeaderMap::new();
    headers.insert("x-api-key", HeaderValue::from_static("Bearer something"));
    assert_eq!(presented_key(&headers).unwrap_err().answer().status, 401);
}
