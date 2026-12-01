use agentrun_identity::TenantId;
use axum::http::{HeaderMap, HeaderValue};

use super::{E2bKey, KEY_LEN, KeyEntry, KeyRing, presented_key};
use crate::error::FacadeError;

fn key(digit: char) -> String {
    format!("e2b_{}", digit.to_string().repeat(64))
}

fn entry(tenant: &str, epoch: u64) -> KeyEntry {
    KeyEntry {
        tenant: TenantId::parse(tenant).unwrap(),
        credential_epoch: epoch,
    }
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
    let ring = KeyRing::new([(k, entry("tenant01", 1))]).unwrap();
    assert_eq!(format!("{ring:?}"), "KeyRing(1 keys)");
}

#[test]
fn the_ring_finds_each_key_and_nothing_else() {
    let ring = KeyRing::new([
        (
            E2bKey::parse(key('a').as_bytes()).unwrap(),
            entry("tenant01", 1),
        ),
        (
            E2bKey::parse(key('b').as_bytes()).unwrap(),
            entry("tenant02", 7),
        ),
        (
            E2bKey::parse(key('c').as_bytes()).unwrap(),
            entry("tenant03", 2),
        ),
    ])
    .unwrap();
    assert_eq!(ring.len(), 3);
    assert!(!ring.is_empty());
    assert_eq!(ring.find(key('a').as_bytes()), Some(entry("tenant01", 1)));
    assert_eq!(ring.find(key('b').as_bytes()), Some(entry("tenant02", 7)));
    assert_eq!(ring.find(key('c').as_bytes()), Some(entry("tenant03", 2)));
    assert_eq!(ring.find(key('d').as_bytes()), None);
    assert_eq!(ring.find(b""), None);
    assert_eq!(ring.find(&key('a').as_bytes()[..67]), None);
    assert_eq!(KeyRing::default().find(key('a').as_bytes()), None);
    assert!(KeyRing::default().is_empty());
}

#[test]
fn a_duplicate_key_or_a_second_key_of_a_tenant_refuses_the_load() {
    let a = E2bKey::parse(key('a').as_bytes()).unwrap();
    let b = E2bKey::parse(key('b').as_bytes()).unwrap();
    let error = KeyRing::new([
        (a.clone(), entry("tenant01", 1)),
        (a.clone(), entry("tenant02", 1)),
    ])
    .unwrap_err();
    assert!(matches!(error, FacadeError::DuplicateKey { .. }));
    let error = KeyRing::new([(a, entry("tenant01", 1)), (b, entry("tenant01", 2))]).unwrap_err();
    assert!(matches!(error, FacadeError::TenantKeyTwice { .. }));
}

#[test]
fn a_key_equal_to_another_identity_token_refuses_the_load() {
    let ring = KeyRing::new([(
        E2bKey::parse(key('a').as_bytes()).unwrap(),
        entry("tenant01", 1),
    )])
    .unwrap();
    let other = key('b');
    assert!(
        ring.refuse_tokens([other.as_bytes(), b"token".as_slice()])
            .is_ok()
    );
    let same = key('a');
    let error = ring
        .refuse_tokens([b"token".as_slice(), same.as_bytes()])
        .unwrap_err();
    assert!(matches!(error, FacadeError::KeyIsToken { .. }));
}

#[test]
fn a_request_presents_exactly_one_well_formed_key() {
    let mut headers = HeaderMap::new();
    let error = presented_key(&headers).unwrap_err();
    assert_eq!(error.answer().status, 401);

    // Header names are case insensitive: the SDK sends `X-API-KEY`.
    headers.insert("X-API-KEY", HeaderValue::from_str(&key('a')).unwrap());
    assert_eq!(presented_key(&headers).unwrap(), key('a').as_bytes());

    headers.append("x-api-key", HeaderValue::from_str(&key('b')).unwrap());
    let error = presented_key(&headers).unwrap_err();
    assert_eq!(error.answer().status, 401);
    assert!(error.to_string().contains("more than one"));

    let mut headers = HeaderMap::new();
    headers.insert("x-api-key", HeaderValue::from_static("Bearer something"));
    assert_eq!(presented_key(&headers).unwrap_err().answer().status, 401);
}
