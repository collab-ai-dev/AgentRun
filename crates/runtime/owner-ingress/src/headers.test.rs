use http::HeaderMap;

use super::*;

fn map(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    headers
}

#[test]
fn toward_the_guest_credentials_and_metadata_go_and_forwarding_is_regenerated() {
    let mut headers = map(&[
        ("authorization", "Bearer atk1.x.y"),
        ("cookie", "a=b"),
        ("x-agentrun-capability", "atk1.x.y"),
        ("x-agentrun-forwarded-for", "203.0.113.7"),
        ("x-agentrun-forwarded-proto", "https"),
        ("x-agentrun-forwarded-at", "1"),
        ("x-agentrun-forwarded-signature", "s"),
        ("x-forwarded-for", "10.0.0.1"),
        ("forwarded", "for=evil"),
        ("connection", "keep-alive, x-secret"),
        ("x-secret", "1"),
        ("keep-alive", "timeout=5"),
        ("te", "trailers"),
        ("accept", "*/*"),
    ]);
    to_guest(
        &mut headers,
        None,
        Some(ForwardedFor {
            client: "203.0.113.7",
            scheme: "https",
            host: "app.example.com",
        }),
    );
    for gone in [
        "authorization",
        "cookie",
        "x-agentrun-capability",
        "x-agentrun-forwarded-for",
        "x-agentrun-forwarded-proto",
        "x-agentrun-forwarded-at",
        "x-agentrun-forwarded-signature",
        "connection",
        "x-secret",
        "keep-alive",
        "te",
    ] {
        assert!(!headers.contains_key(gone), "{gone}");
    }
    assert_eq!(headers["x-forwarded-for"], "203.0.113.7");
    assert_eq!(headers["x-forwarded-proto"], "https");
    assert_eq!(headers["x-forwarded-host"], "app.example.com");
    assert_eq!(
        headers["forwarded"],
        "for=203.0.113.7;proto=https;host=app.example.com"
    );
    assert_eq!(headers["accept"], "*/*");
}

/// Whichever header an application believes, no client can say in it where its request came from.
#[test]
fn a_client_cannot_claim_its_origin_in_any_header() {
    let mut headers = HeaderMap::new();
    for name in ORIGIN_CLAIMS {
        headers.append(name, HeaderValue::from_static("198.51.100.9"));
    }
    to_guest(
        &mut headers,
        None,
        Some(ForwardedFor {
            client: "203.0.113.7",
            scheme: "https",
            host: "",
        }),
    );
    let mut left: Vec<_> = headers.iter().collect();
    left.sort_by_key(|(name, _)| name.as_str().to_owned());
    let left: Vec<_> = left
        .iter()
        .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
        .collect();
    assert_eq!(
        left,
        [
            ("forwarded", "for=203.0.113.7;proto=https"),
            ("x-forwarded-for", "203.0.113.7"),
            ("x-forwarded-proto", "https"),
            ("x-real-ip", "203.0.113.7"),
        ]
    );
}

#[test]
fn an_upgrade_keeps_upgrade_toward_the_guest() {
    let mut headers = map(&[("connection", "Upgrade"), ("upgrade", "websocket")]);
    to_guest(&mut headers, Some("websocket"), None);
    assert_eq!(headers["connection"], "upgrade");
    assert_eq!(headers["upgrade"], "websocket");
    assert!(!headers.contains_key("x-forwarded-for"));
}

#[test]
fn forwarded_quotes_ipv6_and_non_tokens() {
    let value = forwarded_value(ForwardedFor {
        client: "2001:db8::1",
        scheme: "http",
        host: "",
    });
    assert_eq!(value, "for=\"[2001:db8::1]\";proto=http");
    let value = forwarded_value(ForwardedFor {
        client: "unknown x",
        scheme: "https",
        host: "h:8080",
    });
    assert_eq!(value, "for=\"unknown x\";proto=https;host=\"h:8080\"");
}

#[test]
fn from_the_guest_cookies_markers_and_hop_by_hop_go_and_referrer_policy_comes() {
    let mut headers = map(&[
        ("set-cookie", "a=b"),
        ("x-agentrun-refused", "gone"),
        ("x-agentrun-owner-not-here", "1"),
        ("connection", "close, x-internal"),
        ("x-internal", "1"),
        ("transfer-encoding", "chunked"),
        ("upgrade", "h2c"),
        ("x-access-token", "daemon"),
        ("content-type", "text/plain"),
    ]);
    from_guest(&mut headers, false, true);
    for gone in [
        "set-cookie",
        "x-agentrun-owner-not-here",
        "x-agentrun-refused",
        "connection",
        "x-internal",
        "transfer-encoding",
        "upgrade",
        "x-access-token",
    ] {
        assert!(!headers.contains_key(gone), "{gone}");
    }
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["content-type"], "text/plain");

    let mut upgrade = map(&[
        ("connection", "upgrade"),
        ("upgrade", "websocket"),
        ("x-access-token", "t"),
    ]);
    from_guest(&mut upgrade, true, false);
    assert_eq!(upgrade["upgrade"], "websocket");
    assert_eq!(
        upgrade["x-access-token"], "t",
        "only the SDK route strips the daemon's token"
    );
}

/// Every sandbox of the path origin shares one browser origin.
#[test]
fn a_guest_sends_no_header_that_acts_on_the_whole_origin() {
    let mut headers = map(&[("x-app", "1")]);
    for name in ORIGIN_WIDE {
        headers.append(name, HeaderValue::from_static("1"));
    }
    for (upgrade, sdk) in [(false, false), (true, false), (false, true)] {
        let mut answer = headers.clone();
        from_guest(&mut answer, upgrade, sdk);
        let names: Vec<_> = answer.keys().map(HeaderName::as_str).collect();
        assert_eq!(names, ["x-app", "referrer-policy"]);
    }
}
