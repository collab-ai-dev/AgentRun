use super::*;

#[test]
fn cleartext_leaves_the_host_only_where_the_operator_says_so() {
    let of = |url: &str, stated: Option<&str>, identity: bool| {
        let stated = stated.map(|text| text.parse().unwrap());
        DialMode::of(url, stated, identity).map(DialMode::as_str)
    };
    for url in [
        "http://127.0.0.1:2671",
        "http://localhost:2671",
        "http://[::1]:2671/",
    ] {
        assert_eq!(of(url, None, false).unwrap(), "loopback-cleartext");
    }
    let remote = "http://agentrun-store:2671";
    for stated in [None, Some("loopback-cleartext")] {
        let refused = of(remote, stated, true).unwrap_err();
        assert!(matches!(refused, Error::CleartextPeer { .. }), "{refused}");
    }
    let trusted = of(remote, Some("trusted-proxy"), false);
    assert_eq!(trusted.unwrap(), "trusted-proxy");
    let tls = "https://agentrun-store:2671";
    assert_eq!(of(tls, None, true).unwrap(), "tls");
    for (url, stated, identity) in [
        (tls, None, false),
        (tls, Some("trusted-proxy"), true),
        (remote, Some("tls"), true),
        ("agentrun-store:2671", None, true),
        ("http://", None, true),
        ("ftp://127.0.0.1", None, true),
    ] {
        assert!(of(url, stated, identity).is_err(), "{url} {stated:?}");
    }
    assert!("permissive".parse::<DialMode>().is_err());
}
