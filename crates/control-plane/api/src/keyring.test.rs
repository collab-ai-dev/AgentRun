use axum::http::{HeaderMap, HeaderValue, header};

use super::*;

const T1: &[u8] = b"tenant-token-0123456789";
const T2: &[u8] = b"other-token-0123456789ab";

fn tenant() -> Credential {
    Credential::Tenant {
        tenant: TenantId::parse("tenant01").unwrap(),
        epoch: 2,
    }
}

#[test]
fn a_token_proves_its_credential() {
    let mut ring = Keyring::new();
    ring.insert(T1, tenant()).unwrap();
    ring.insert(T2, Credential::Role(Role::DataPlane)).unwrap();
    assert_eq!(ring.authenticate(T1), Some(tenant()));
    assert_eq!(
        ring.authenticate(T2),
        Some(Credential::Role(Role::DataPlane))
    );
    assert_eq!(ring.authenticate(b"wrong-token-0123456789"), None);
    assert_eq!(ring.authenticate(b""), None);
    assert_eq!(ring.len(), 2);
}

#[test]
fn a_token_has_its_place_in_its_list() {
    let mut ring = Keyring::new();
    // The first stands there twice.
    for token in [T1, T1, T2] {
        ring.insert(token, tenant()).unwrap();
    }
    let place = |token| ring.place(token).map(|(_, place)| place);
    assert_eq!(place(T1), Some(0));
    assert_eq!(place(T2), Some(2));
    assert_eq!(place(b"wrong-token-0123456789"), None);
    ring.insert(b"operator-token-01234", Credential::Role(Role::Operator))
        .unwrap();
    assert_eq!(ring.place(b"operator-token-01234").unwrap().1, 0);
}

#[test]
fn one_secret_is_one_identity() {
    let mut ring = Keyring::new();
    ring.insert(T1, tenant()).unwrap();
    ring.insert(T1, tenant()).unwrap();
    assert!(ring.insert(T1, Credential::Role(Role::Operator)).is_err());
    assert!(ring.forbid(T1, "the store token").is_err());
    let mut ring = Keyring::new();
    ring.forbid(T2, "the store token").unwrap();
    assert!(ring.insert(T2, tenant()).is_err());
    assert!(ring.forbid(T2, "a control token").is_err());
    assert_eq!(
        ring.authenticate(T2),
        None,
        "a forbidden secret authenticates nobody"
    );
}

#[test]
fn a_token_must_be_long_visible_ascii() {
    let mut ring = Keyring::new();
    assert!(ring.insert(b"short", tenant()).is_err());
    assert!(ring.insert(b"has space inside 0123456", tenant()).is_err());
}

#[test]
fn the_bearer_header_is_read_once() {
    let mut ring = Keyring::new();
    ring.insert(T1, tenant()).unwrap();
    let mut headers = HeaderMap::new();
    assert!(ring.authenticate_headers(&headers).is_err());
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer tenant-token-0123456789"),
    );
    assert_eq!(ring.authenticate_headers(&headers).unwrap(), tenant());
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("bearer tenant-token-0123456789"),
    );
    assert_eq!(ring.authenticate_headers(&headers).unwrap(), tenant());
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Basic tenant-token-0123456789"),
    );
    let refused = ring.authenticate_headers(&headers).unwrap_err();
    assert_eq!(
        refused.public_code(agentrun_error::OperationKind::Other),
        agentrun_error::PublicCode::Unauthenticated
    );
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer tenant-token-0123456789"),
    );
    headers.append(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer tenant-token-0123456789"),
    );
    assert!(
        ring.authenticate_headers(&headers).is_err(),
        "two Authorization headers"
    );
}

#[test]
fn a_token_file_holds_one_token_a_line() {
    let tokens = tokens_of(
        "f",
        b"  first-token-0123456789 \n\n second-token-0123456789\n",
    )
    .unwrap();
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[0], b"first-token-0123456789");
    assert!(tokens_of("f", b"\n \n").is_err());
    assert!(tokens_of("f", b"tiny\n").is_err());
}

#[test]
fn debug_shows_no_secret() {
    let mut ring = Keyring::new();
    ring.insert(T1, tenant()).unwrap();
    assert!(!format!("{ring:?}").contains("tenant-token"));
}
