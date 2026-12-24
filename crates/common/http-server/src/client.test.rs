use http::HeaderValue;

use super::*;

fn proxies() -> TrustedProxies {
    TrustedProxies::new(vec![
        "10.0.0.0/8".parse().unwrap(),
        "fd00::/8".parse().unwrap(),
    ])
}

fn headers(values: &[&str]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for v in values {
        h.append(X_FORWARDED_FOR, HeaderValue::from_str(v).unwrap());
    }
    h
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn an_untrusted_peer_is_the_client_whatever_it_forwards() {
    let h = headers(&["198.51.100.1"]);
    assert_eq!(proxies().client(ip("203.0.113.9"), &h), ip("203.0.113.9"));
    assert_eq!(
        TrustedProxies::default().client(ip("10.0.0.1"), &h),
        ip("10.0.0.1")
    );
}

#[test]
fn a_trusted_peer_that_leaves_the_client_open_is_noted() {
    let asks = |values: &[&str]| proxies().is_ambiguous(ip("10.0.0.2"), &headers(values));
    for clear in ["203.0.113.7", "198.51.100.1, 203.0.113.7:4711", "10.0.0.9"] {
        assert!(!asks(&[clear]), "{clear}");
    }
    assert!(asks(&[]));
    assert!(asks(&["203.0.113.7", "203.0.113.8"]));
    assert!(asks(&["unknown"]));
    assert!(asks(&["203.0.113.7, "]));
    assert!(!proxies().is_ambiguous(ip("203.0.113.9"), &headers(&[])));
}

#[test]
fn a_trusted_peer_names_the_last_untrusted_hop() {
    let h = headers(&["198.51.100.1, 203.0.113.7", "10.1.1.1"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("203.0.113.7"));
    let v6 = headers(&["2001:db8::1, fd00::5"]);
    assert_eq!(proxies().client(ip("fd00::1"), &v6), ip("2001:db8::1"));
}

#[test]
fn hops_with_ports_and_mapped_addresses_parse() {
    let h = headers(&["203.0.113.7:4711"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("203.0.113.7"));
    let h = headers(&["[2001:db8::1]:443"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("2001:db8::1"));
    let h = headers(&["[2001:db8::2]"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("2001:db8::2"));
    assert!(proxies().trusts(ip("::ffff:10.0.0.3")));
    assert_eq!(
        proxies().client(ip("::ffff:10.0.0.3"), &headers(&["198.51.100.4"])),
        ip("198.51.100.4")
    );
}

#[test]
fn every_hop_trusted_or_none_given_names_the_first_trusted() {
    assert_eq!(
        proxies().client(ip("10.0.0.2"), &headers(&["10.0.0.9, 10.0.0.8"])),
        ip("10.0.0.9")
    );
    assert_eq!(
        proxies().client(ip("10.0.0.2"), &HeaderMap::new()),
        ip("10.0.0.2")
    );
}

#[test]
fn a_hop_that_does_not_parse_stops_the_walk() {
    let h = headers(&["198.51.100.1, garbage, 10.0.0.9"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("10.0.0.9"));
    let h = headers(&["unknown"]);
    assert_eq!(proxies().client(ip("10.0.0.2"), &h), ip("10.0.0.2"));
}
