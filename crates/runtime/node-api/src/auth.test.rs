#![allow(clippy::unwrap_used, clippy::expect_used)]

use http::HeaderValue;

use super::*;

fn headers(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
    headers
}

fn tenant(value: u64) -> TenantId {
    TenantId::from_value(value).unwrap()
}

#[test]
fn a_bearer_is_read_case_insensitively_and_an_empty_one_is_none() {
    assert_eq!(bearer(Some("Bearer abc")), Some("abc"));
    assert_eq!(bearer(Some("bearer  abc ")), Some("abc"));
    assert_eq!(bearer(Some("Basic abc")), None);
    assert_eq!(bearer(Some("Bearer ")), None);
    assert_eq!(bearer(Some("abc")), None);
    assert_eq!(bearer(None), None);
}

#[test]
fn each_route_set_takes_its_own_token() {
    let credentials = Credentials::new()
        .with_control_token("control")
        .with_admin_token("admin");
    credentials.control(&headers("Bearer control")).unwrap();
    credentials.admin(&headers("Bearer admin")).unwrap();
    assert!(credentials.control(&headers("Bearer admin")).is_err());
    assert!(credentials.admin(&headers("Bearer control")).is_err());
    assert!(credentials.control(&HeaderMap::new()).is_err());
    credentials.control_value(Some("Bearer control")).unwrap();
    assert!(credentials.control_value(Some("Bearer contro")).is_err());
}

#[test]
fn no_configured_token_refuses_everything() {
    let credentials = Credentials::new().with_control_token("  ");
    let error = credentials.control(&headers("Bearer x")).unwrap_err();
    assert!(matches!(error, NodeApiError::Unauthenticated { .. }));
    assert!(credentials.admin(&headers("Bearer x")).is_err());
    assert!(!credentials.has_tenants());
}

#[test]
fn a_tenant_bearer_names_its_tenant() {
    let credentials = Credentials::new()
        .with_tenant(tenant(1), "one")
        .with_tenant(tenant(2), "two");
    assert!(credentials.has_tenants());
    assert_eq!(
        credentials.tenant(&headers("Bearer one")).unwrap(),
        tenant(1)
    );
    assert_eq!(
        credentials.tenant(&headers("Bearer two")).unwrap(),
        tenant(2)
    );
    assert!(credentials.tenant(&headers("Bearer three")).is_err());
}

#[test]
fn debug_prints_no_token() {
    let credentials = Credentials::new().with_control_token("secret-token");
    assert!(!format!("{credentials:?}").contains("secret"));
}
