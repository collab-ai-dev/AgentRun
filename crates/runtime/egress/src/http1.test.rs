use http::{HeaderMap, HeaderValue, Method, Uri, Version};

use super::*;

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.append(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

fn check(
    method: Method,
    uri: &str,
    pairs: &[(&str, &str)],
) -> Result<(HttpClaim, HeaderMap), HttpRefusal> {
    let mut map = headers(pairs);
    check_request(
        &method,
        &uri.parse::<Uri>().unwrap(),
        Version::HTTP_11,
        &mut map,
    )
    .map(|claim| (claim, map))
}

#[test]
fn an_origin_form_request_claims_its_host() {
    let (claim, map) = check(
        Method::GET,
        "/a?b=1",
        &[
            ("host", "API.Example.com"),
            ("connection", "keep-alive, x-trace"),
            ("x-trace", "1"),
            ("keep-alive", "5"),
        ],
    )
    .unwrap();
    assert_eq!(
        claim.host,
        RequestHost::Name(DomainName::parse("api.example.com").unwrap())
    );
    assert_eq!(claim.port, 80);
    assert_eq!(claim.target, "/a?b=1");
    assert_eq!(map["host"], "api.example.com");
    assert!(
        !map.contains_key("x-trace")
            && !map.contains_key("keep-alive")
            && !map.contains_key("connection")
    );
}

#[test]
fn an_absolute_uri_must_agree_with_host_and_becomes_origin_form() {
    let (claim, map) = check(
        Method::GET,
        "http://example.com:8080/x",
        &[("host", "example.com:8080")],
    )
    .unwrap();
    assert_eq!(claim.port, 8080);
    assert_eq!(claim.target, "/x");
    assert_eq!(map["host"], "example.com:8080");
    assert_eq!(
        check(
            Method::GET,
            "http://example.com/x",
            &[("host", "other.com")]
        )
        .unwrap_err(),
        HttpRefusal::Authority
    );
    let (claim, _) = check(Method::GET, "http://[2001:db8::1]/", &[]).unwrap();
    assert_eq!(
        claim.host,
        RequestHost::Address("2001:db8::1".parse().unwrap())
    );
}

#[test]
fn every_refusal() {
    type Case<'a> = (Method, &'a str, &'a [(&'a str, &'a str)], HttpRefusal);
    let cases: [Case<'_>; 9] = [
        (
            Method::CONNECT,
            "example.com:443",
            &[("host", "example.com:443")],
            HttpRefusal::Connect,
        ),
        (Method::GET, "/", &[], HttpRefusal::Host),
        (
            Method::GET,
            "/",
            &[("host", "a"), ("host", "b")],
            HttpRefusal::Host,
        ),
        (
            Method::GET,
            "/",
            &[("host", "a"), ("upgrade", "websocket")],
            HttpRefusal::Upgrade,
        ),
        (
            Method::GET,
            "/",
            &[("host", "a"), ("connection", "host")],
            HttpRefusal::Nomination,
        ),
        (
            Method::GET,
            "/",
            &[("host", "a"), ("connection", "content-length")],
            HttpRefusal::Nomination,
        ),
        (
            Method::POST,
            "/",
            &[
                ("host", "a"),
                ("content-length", "1"),
                ("content-length", "2"),
            ],
            HttpRefusal::ContentLength,
        ),
        (Method::GET, "/", &[("host", "a:0")], HttpRefusal::Port),
        (
            Method::GET,
            "/",
            &[("host", "user@a")],
            HttpRefusal::Userinfo,
        ),
    ];
    for (method, uri, pairs, refusal) in cases {
        assert_eq!(
            check(method, uri, pairs).unwrap_err(),
            refusal,
            "{uri} {pairs:?}"
        );
    }
    let mut map = headers(&[("host", "a")]);
    assert_eq!(
        check_request(
            &Method::GET,
            &Uri::from_static("/"),
            Version::HTTP_2,
            &mut map
        )
        .unwrap_err(),
        HttpRefusal::Version
    );
    assert!(
        check(
            Method::POST,
            "/",
            &[
                ("host", "a"),
                ("content-length", "3"),
                ("content-length", "3")
            ]
        )
        .is_ok()
    );
}

#[test]
fn response_hop_by_hop_headers_go() {
    let mut map = headers(&[
        ("connection", "close, x-a"),
        ("x-a", "1"),
        ("te", "x"),
        ("content-type", "text/plain"),
    ]);
    response_headers(&mut map);
    assert_eq!(map.len(), 1);
}
