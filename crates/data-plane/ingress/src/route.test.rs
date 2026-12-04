use http::HeaderValue;

use super::*;

const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const SDK: Option<&str> = Some("sdk.example.com");

fn path(p: &str, q: Option<&str>) -> Result<Route, RequestError> {
    parse(p, q, "ingress.example.com", SDK)
}

fn reason(result: Result<Route, RequestError>) -> &'static str {
    match result {
        Err(RequestError::Malformed { reason, .. }) => reason,
        other => panic!("not malformed: {other:?}"),
    }
}

#[test]
fn the_path_origin_names_the_sandbox_port_and_guest_path() {
    let route = path(&format!("/sandbox/{ID}/8080/api/items"), Some("x=1&y=2")).unwrap();
    assert_eq!(route.origin, IngressOrigin::Path);
    assert_eq!(route.sandbox_text, ID);
    assert_eq!(route.sandbox.to_string(), ID);
    assert_eq!(route.port, 8080);
    assert_eq!(route.guest_path, "/api/items?x=1&y=2");
    assert_eq!(route.cap, None);
    assert_eq!(route.cookie_path(), format!("/sandbox/{ID}/8080/"));
    let root = path(&format!("/sandbox/{ID}/80/"), None).unwrap();
    assert_eq!(root.guest_path, "/");
    let bare = path(&format!("/sandbox/{ID}/80"), None).unwrap();
    assert_eq!(bare.guest_path, "/");
}

#[test]
fn cap_is_taken_from_the_query_and_removed_from_the_forwarded_path() {
    let route = path(
        &format!("/sandbox/{ID}/3000/"),
        Some("a=1&cap=atk1.x.y&b=2"),
    )
    .unwrap();
    assert_eq!(route.cap.as_deref(), Some("atk1.x.y"));
    assert_eq!(route.guest_path, "/?a=1&b=2");
    let only = path(&format!("/sandbox/{ID}/3000/p"), Some("cap=atk1.a%2Eb.c")).unwrap();
    assert_eq!(only.cap.as_deref(), Some("atk1.a.b.c"));
    assert_eq!(only.guest_path, "/p");
    assert_eq!(
        reason(path(&format!("/sandbox/{ID}/3000/"), Some("cap=a&cap=b"))),
        "the cap query is given more than once"
    );
    assert_eq!(
        reason(path(&format!("/sandbox/{ID}/3000/"), Some("cap="))),
        "the cap query is empty"
    );
    assert_eq!(
        reason(path(&format!("/sandbox/{ID}/3000/"), Some("cap=%zz"))),
        "the cap query does not decode"
    );
    // A parameter whose name only starts with cap is the guest's.
    let other = path(&format!("/sandbox/{ID}/3000/"), Some("capx=1")).unwrap();
    assert_eq!(other.cap, None);
    assert_eq!(other.guest_path, "/?capx=1");
}

#[test]
fn malformed_routes_are_refused() {
    for bad in [
        "/".to_owned(),
        "/sandboxes/x/80/".to_owned(),
        "/sandbox/".to_owned(),
        format!("/sandbox/{ID}"),
        format!("/sandbox/{ID}/"),
        format!("/sandbox/{ID}/0/"),
        format!("/sandbox/{ID}/080/"),
        format!("/sandbox/{ID}/65536/"),
        format!("/sandbox/{ID}/+80/"),
        "/sandbox/ar1-nope/80/".to_owned(),
        format!("/sandbox/{}/80/", ID.to_uppercase()),
        format!("/sandbox/{ID}/80/../../internal"),
        format!("/sandbox/{ID}/80/a/./b"),
        format!("/sandbox/{ID}/80/%2e%2E/x"),
        format!("/sandbox/{ID}/80/.%2e"),
    ] {
        assert!(path(&bad, None).is_err(), "{bad} is refused");
    }
}

#[test]
fn ports_parse_strictly() {
    assert_eq!(parse_port("1"), Some(1));
    assert_eq!(parse_port("65535"), Some(65535));
    for bad in ["", "0", "00", "01", "65536", "123456", "-1", "8o", " 80"] {
        assert_eq!(parse_port(bad), None, "{bad:?}");
    }
}

#[test]
fn the_sdk_origin_is_named_by_its_host() {
    for host in [
        format!("49983-{ID}.sdk.example.com"),
        format!("49983-{ID}.SDK.Example.COM:443"),
        format!("49983-{ID}.sdk.example.com."),
    ] {
        let route = parse("/files", Some("path=/x"), &host, SDK).unwrap();
        assert_eq!(route.origin, IngressOrigin::Sdk, "{host}");
        assert_eq!(route.port, 49983);
        assert_eq!(route.sandbox_text, ID);
        assert_eq!(route.guest_path, "/files?path=/x");
    }
    let route = parse("/", None, &format!("8080-{ID}.sdk.example.com"), SDK).unwrap();
    assert_eq!(route.port, 8080);
    assert_eq!(route.guest_path, "/");
    assert_eq!(
        reason(parse(
            "/",
            Some("cap=x"),
            &format!("8080-{ID}.sdk.example.com"),
            SDK
        )),
        "the SDK origin takes no cap query"
    );
    for host in [
        "sdk.example.com".to_owned(),
        format!("{ID}.sdk.example.com"),
        format!("x-{ID}.sdk.example.com"),
        format!("80-{ID}.a.sdk.example.com"),
    ] {
        let result = parse("/", None, &host, SDK);
        assert!(
            result.is_err()
                || result
                    .as_ref()
                    .is_ok_and(|r| r.origin == IngressOrigin::Path),
            "{host}: {result:?}"
        );
    }
    // With no SDK domain, every host is the path origin's.
    let route = parse(
        &format!("/sandbox/{ID}/80/"),
        None,
        &format!("49983-{ID}.sdk.example.com"),
        None,
    )
    .unwrap();
    assert_eq!(route.origin, IngressOrigin::Path);
}

#[test]
fn host_names_drop_case_and_port() {
    assert_eq!(host_name("Example.COM:8443"), "example.com");
    assert_eq!(host_name("example.com"), "example.com");
    assert_eq!(host_name("[::1]:80"), "[::1]");
    assert_eq!(
        sdk_label("80-x.sdk.example.com", "sdk.example.com"),
        Some("80-x")
    );
    assert_eq!(sdk_label("80-xsdk.example.com", "sdk.example.com"), None);
    assert_eq!(sdk_label("sdk.example.com", "sdk.example.com"), None);
}

#[test]
fn the_ticket_comes_from_the_origins_carrier() {
    let route = path(&format!("/sandbox/{ID}/3000/"), Some("cap=from-query")).unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        HeaderValue::from_static("a=1; __Secure-agentrun-cap=from-cookie"),
    );
    assert_eq!(ticket(&route, &headers).unwrap(), "from-query");
    let route = path(&format!("/sandbox/{ID}/3000/"), None).unwrap();
    assert_eq!(ticket(&route, &headers).unwrap(), "from-cookie");
    assert!(matches!(
        ticket(&route, &HeaderMap::new()),
        Err(RequestError::NoTicket { .. })
    ));

    let sdk = parse("/", None, &format!("80-{ID}.sdk.example.com"), SDK).unwrap();
    assert!(matches!(
        ticket(&sdk, &headers),
        Err(RequestError::NoTicket { .. })
    ));
    let mut headers = HeaderMap::new();
    headers.append(ACCESS_TOKEN_HEADER, HeaderValue::from_static("atk1.a.b"));
    assert_eq!(ticket(&sdk, &headers).unwrap(), "atk1.a.b");
    headers.append(ACCESS_TOKEN_HEADER, HeaderValue::from_static("atk1.c.d"));
    assert!(matches!(
        ticket(&sdk, &headers),
        Err(RequestError::Malformed { .. })
    ));
}

#[test]
fn several_cookie_headers_are_read_in_order() {
    let mut headers = HeaderMap::new();
    headers.append(COOKIE, HeaderValue::from_static("x=1"));
    headers.append(
        COOKIE,
        HeaderValue::from_static("__Secure-agentrun-cap=\"first\"; __Secure-agentrun-cap=second"),
    );
    assert_eq!(cap_cookie(&headers).as_deref(), Some("first"));
    let mut empty = HeaderMap::new();
    empty.append(COOKIE, HeaderValue::from_static("__Secure-agentrun-cap="));
    assert_eq!(cap_cookie(&empty), None);
}

#[test]
fn the_cookie_is_scoped_to_its_route() {
    let route = path(&format!("/sandbox/{ID}/3000/x"), Some("cap=t")).unwrap();
    assert_eq!(
        set_cookie(&route, "t", 120),
        format!(
            "__Secure-agentrun-cap=t; Path=/sandbox/{ID}/3000/; Max-Age=120; HttpOnly; Secure; SameSite=Lax"
        )
    );
}
