use http::HeaderValue;

use super::*;

fn headers(of: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in of {
        headers.append(*name, HeaderValue::from_static(value));
    }
    headers
}

fn names(headers: &HeaderMap) -> Vec<&str> {
    headers.keys().map(HeaderName::as_str).collect()
}

#[test]
fn connection_tokens_are_read_from_every_header() {
    let given = headers(&[
        ("connection", "Keep-Alive , X-Foo"),
        ("connection", "upgrade"),
    ]);
    assert_eq!(
        connection_tokens(&given),
        ["keep-alive", "x-foo", "upgrade"]
    );
}

#[test]
fn hop_by_hop_headers_and_the_ones_connection_names_are_removed() {
    let mut given = headers(&[
        ("connection", "keep-alive, X-Private"),
        ("connection", "close, x-other"),
        ("keep-alive", "timeout=5"),
        ("proxy-connection", "keep-alive"),
        ("proxy-authenticate", "Basic"),
        ("proxy-authorization", "Basic dTpw"),
        ("x-private", "1"),
        ("x-other", "1"),
        ("transfer-encoding", "chunked"),
        ("te", "trailers"),
        ("trailer", "x-sum"),
        ("upgrade", "websocket"),
        ("content-type", "text/plain"),
    ]);
    strip_hop_by_hop(&mut given);
    assert_eq!(names(&given), ["content-type"]);
}

#[test]
fn a_client_speaks_for_neither_the_platform_nor_a_proxy() {
    let of_client = [
        ("cookie", "a=1"),
        ("cookie", "b=2"),
        ("x-agentrun-capability", "atk1.a.b"),
        ("x-agentrun-anything", "1"),
        ("connection", "x-named"),
        ("x-named", "1"),
    ];
    let kept = [
        ("x-access-token", "the guest's own"),
        ("x-forwarded-by-me", "1"),
        ("authorization", "Basic dTpw"),
        ("accept", "*/*"),
        ("accept", "text/html"),
    ];
    let mut given = headers(&[&of_client[..], &kept[..]].concat());
    for claim in ORIGIN_CLAIMS {
        given.insert(claim, HeaderValue::from_static("10.0.0.1"));
    }
    let mut sdk = given.clone();
    strip_client(&mut given, IngressOrigin::Path);
    assert_eq!(given, headers(&kept));
    strip_client(&mut sdk, IngressOrigin::Sdk);
    assert_eq!(sdk, headers(&kept[1..]), "there it holds the ticket");
}
