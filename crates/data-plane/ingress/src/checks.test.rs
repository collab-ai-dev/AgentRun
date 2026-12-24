use http::{HeaderValue, Request};

use super::*;

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";

fn parts(method: Method, headers: &[(&str, &str)]) -> request::Parts {
    let mut builder = Request::builder().method(method).uri("/sandbox/x/80/");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(()).unwrap().into_parts().0
}

fn refused(p: &request::Parts) -> &'static str {
    match check(p) {
        Err(RequestError::Malformed { reason, .. }) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_plain_request_passes() {
    let shape = check(&parts(Method::GET, &[("host", "ingress.example.com")])).unwrap();
    assert_eq!(shape.host, "ingress.example.com");
    assert_eq!(shape.upgrade, None);
}

#[test]
fn host_is_given_exactly_once() {
    assert_eq!(refused(&parts(Method::GET, &[])), "the request has no Host");
    assert_eq!(
        refused(&parts(Method::GET, &[("host", "a"), ("host", "b")])),
        "Host is given more than once or is not text"
    );
    assert_eq!(
        refused(&parts(Method::GET, &[("host", " ")])),
        "the request has an empty Host"
    );
}

#[test]
fn framing_is_unambiguous() {
    let h = ("host", "a");
    assert!(check(&parts(Method::POST, &[h, ("content-length", "3")])).is_ok());
    assert!(check(&parts(Method::POST, &[h, ("transfer-encoding", "chunked")])).is_ok());
    for headers in [
        vec![h, ("content-length", "3"), ("content-length", "3")],
        vec![h, ("content-length", "3"), ("transfer-encoding", "chunked")],
        vec![h, ("transfer-encoding", "gzip, chunked")],
        vec![h, ("transfer-encoding", "identity")],
        vec![h, ("content-length", "-1")],
    ] {
        assert!(
            check(&parts(Method::POST, &headers)).is_err(),
            "{headers:?}"
        );
    }
}

#[test]
fn a_second_authorization_is_refused() {
    assert!(
        check(&parts(
            Method::GET,
            &[("host", "a"), ("authorization", "Bearer x")]
        ))
        .is_ok()
    );
    assert_eq!(
        refused(&parts(
            Method::GET,
            &[
                ("host", "a"),
                ("authorization", "a"),
                ("authorization", "b")
            ]
        )),
        "Authorization is given more than once"
    );
}

#[test]
fn headers_over_64_kib_are_refused() {
    let big = "x".repeat(HEAD_BYTES);
    let mut p = parts(Method::GET, &[("host", "a")]);
    p.headers
        .insert("x-big", HeaderValue::from_str(&big).unwrap());
    assert_eq!(refused(&p), "the request's headers are larger than 64 KiB");
}

#[test]
fn more_headers_than_the_next_hops_take_are_refused_here() {
    let mut p = parts(Method::GET, &[("host", "a")]);
    for n in 1..HEAD_HEADERS {
        p.headers.append("x-many", HeaderValue::from(n));
    }
    assert!(check(&p).is_ok());
    p.headers
        .append("x-many", HeaderValue::from_static("one more"));
    assert_eq!(refused(&p), "the request has more than 256 headers");
}

#[test]
fn an_upgrade_is_a_complete_websocket_handshake() {
    let complete = [
        ("host", "a"),
        ("connection", "keep-alive, Upgrade"),
        ("upgrade", "WebSocket"),
        ("sec-websocket-key", KEY),
        ("sec-websocket-version", "13"),
    ];
    let shape = check(&parts(Method::GET, &complete)).unwrap();
    assert_eq!(shape.upgrade.as_deref(), Some("websocket"));
    assert!(check(&parts(Method::POST, &complete)).is_err(), "only GET");
    let mut http10 = parts(Method::GET, &complete);
    http10.version = Version::HTTP_10;
    assert!(check(&http10).is_err());
    let incomplete: Vec<Vec<(&str, &str)>> = vec![
        // No Connection: upgrade.
        vec![
            ("host", "a"),
            ("upgrade", "websocket"),
            ("sec-websocket-key", KEY),
            ("sec-websocket-version", "13"),
        ],
        // Another protocol, with a WebSocket's key.
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "h2c"),
            ("sec-websocket-key", KEY),
            ("sec-websocket-version", "13"),
        ],
        // No key, a bad key, two keys.
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-version", "13"),
        ],
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-key", "short"),
            ("sec-websocket-version", "13"),
        ],
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-key", KEY),
            ("sec-websocket-key", KEY),
            ("sec-websocket-version", "13"),
        ],
        // Another version, or none.
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-key", KEY),
            ("sec-websocket-version", "8"),
        ],
        vec![
            ("host", "a"),
            ("connection", "upgrade"),
            ("upgrade", "websocket"),
            ("sec-websocket-key", KEY),
        ],
    ];
    for headers in incomplete {
        assert_eq!(
            refused(&parts(Method::GET, &headers)),
            "an upgrade is not a complete WebSocket handshake",
            "{headers:?}"
        );
    }
}

#[test]
fn an_upgrade_to_another_protocol_is_a_plain_request() {
    for protocol in ["h2c", "TLS/1.3, h2c", "IRC/6.9"] {
        for method in [Method::GET, Method::POST] {
            let asks = [
                ("host", "a"),
                ("connection", "Upgrade, HTTP2-Settings"),
                ("upgrade", protocol),
                ("http2-settings", "AAMAAABkAAQAAP__"),
            ];
            let shape = check(&parts(method, &asks)).unwrap();
            assert_eq!(shape.upgrade, None, "{protocol}");
        }
    }
    // Some proxies send this with every request.
    let no_protocol = [("host", "a"), ("connection", "upgrade")];
    let shape = check(&parts(Method::GET, &no_protocol)).unwrap();
    assert_eq!(shape.upgrade, None);
}

#[test]
fn connection_tokens_are_read_from_every_header() {
    let p = parts(
        Method::GET,
        &[
            ("connection", "Keep-Alive , X-Foo"),
            ("connection", "upgrade"),
        ],
    );
    assert_eq!(
        connection_tokens(&p.headers),
        vec!["keep-alive", "x-foo", "upgrade"]
    );
}
