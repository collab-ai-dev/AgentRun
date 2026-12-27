use std::time::Duration;

use http::Uri;

use super::*;

#[test]
fn content_ranges_parse_strictly() {
    assert_eq!(
        parse_content_range("bytes 0-9/100"),
        Some((0, 9, Some(100)))
    );
    assert_eq!(parse_content_range("bytes 5-5/*"), Some((5, 5, None)));
    assert_eq!(parse_content_range(" bytes 1-2/3 "), Some((1, 2, Some(3))));
    for bad in [
        "bytes 9-0/100",
        "bytes 0-100/100",
        "bytes 0-9",
        "items 0-9/10",
        "bytes x-9/10",
        "bytes */10",
        "",
    ] {
        assert_eq!(parse_content_range(bad), None, "{bad}");
    }
}

#[test]
fn redirects_resolve_against_their_origin() {
    let base: Uri = "https://store.example:8443/bucket/key?x=1".parse().unwrap();
    assert_eq!(
        resolve(&base, "/other/key").unwrap().to_string(),
        "https://store.example:8443/other/key"
    );
    assert_eq!(
        resolve(&base, "http://elsewhere/k").unwrap().to_string(),
        "http://elsewhere/k"
    );
    assert!(resolve(&base, "ftp://elsewhere/k").is_none());
    assert!(resolve(&base, "relative/path").is_none());
    assert!(resolve(&base, "").is_none());
}

#[test]
fn origins_compare_by_scheme_host_and_port() {
    let of = |text: &str| OriginOf::of(&text.parse::<Uri>().unwrap()).unwrap();
    assert_eq!(of("https://A.example/x"), of("https://a.example:443/y"));
    assert_eq!(of("http://a.example/x"), of("http://a.example:80/"));
    assert_ne!(of("http://a.example/x"), of("https://a.example/x"));
    assert_ne!(of("http://a.example:81/"), of("http://a.example/"));
    assert!(OriginOf::of(&"/relative".parse::<Uri>().unwrap()).is_err());
}

#[test]
fn stall_tokens_are_earned_five_in_a_hundred_and_held_up_to_eight() {
    let tokens = StallTokens {
        hundredths: AtomicU32::new(STALL_TOKENS_MAX),
    };
    for _ in 0..8 {
        assert!(tokens.spend());
    }
    assert!(!tokens.spend());
    for _ in 0..19 {
        tokens.earn();
    }
    assert!(!tokens.spend(), "19 completions earn less than a token");
    tokens.earn();
    assert!(tokens.spend());
    for _ in 0..1000 {
        tokens.earn();
    }
    assert_eq!(tokens.hundredths.load(Ordering::Relaxed), STALL_TOKENS_MAX);
}

#[tokio::test]
async fn the_stall_bound_follows_the_percent_and_the_one_second_floor() {
    let client = OriginClient::plain(ClientSettings::default()).unwrap();
    assert_eq!(
        client.stall_bound(Duration::from_secs(5)),
        Some(Duration::from_millis(2500))
    );
    assert_eq!(client.stall_bound(Duration::from_millis(1500)), None);
    let off = OriginClient::plain(ClientSettings {
        body_stall_percent: 0,
        ..ClientSettings::default()
    })
    .unwrap();
    assert_eq!(off.stall_bound(Duration::from_secs(60)), None);
    let refused = OriginClient::plain(ClientSettings {
        body_stall_percent: 101,
        ..ClientSettings::default()
    });
    assert!(refused.is_err());
}

#[test]
fn a_static_authorization_prints_as_nothing() {
    let auth = StaticAuthorization::new("  Bearer secret-token \n").unwrap();
    assert!(!format!("{auth:?}").contains("secret"));
    let (mut parts, ()) = http::Request::new(()).into_parts();
    auth.authorize(&mut parts, &Bytes::new()).unwrap();
    assert_eq!(parts.headers[AUTHORIZATION], "Bearer secret-token");
    assert!(parts.headers[AUTHORIZATION].is_sensitive());
}

#[test]
fn a_receive_buffer_the_kernel_would_cut_is_not_asked_for() {
    assert_eq!(granted_buffer(RECV_BUFFER_BYTES, Some(212_992)), None);
    assert_eq!(granted_buffer(RECV_BUFFER_BYTES, None), None);
    assert_eq!(
        granted_buffer(RECV_BUFFER_BYTES, Some(4_194_304)),
        Some(4_194_304)
    );
}
