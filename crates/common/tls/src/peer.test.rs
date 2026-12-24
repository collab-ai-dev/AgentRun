use rcgen::{CertificateParams, KeyPair, SanType};

use super::*;

fn reason(origin: &str) -> &'static str {
    match HopOrigin::parse(origin).unwrap_err() {
        Error::PeerOrigin { reason, .. } => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_origin_is_a_scheme_a_host_and_a_port() {
    for (given, text, host, tls) in [
        (
            "https://Node-A.Cell:2672/",
            "https://node-a.cell:2672",
            "node-a.cell",
            true,
        ),
        (
            "http://10.0.0.5:7000",
            "http://10.0.0.5:7000",
            "10.0.0.5",
            false,
        ),
        (
            "https://[FD00::1]:2672",
            "https://[fd00::1]:2672",
            "fd00::1",
            true,
        ),
        ("https://node-a", "https://node-a", "node-a", true),
        (
            "HTTPS://EXAMPLE.COM:443/",
            "https://example.com:443",
            "example.com",
            true,
        ),
    ] {
        let origin = HopOrigin::parse(given).unwrap();
        assert_eq!(origin.as_str(), text);
        assert_eq!((origin.host(), origin.is_tls()), (host, tls));
        assert_eq!(text.parse::<HopOrigin>().unwrap(), origin);
    }
    assert_eq!(
        HopOrigin::parse("https://[fd00::1]:1").unwrap().address(),
        Some("fd00::1".parse().unwrap())
    );
}

#[test]
fn what_is_more_than_an_origin_is_refused() {
    assert_eq!(reason("https://user:pw@h:1"), "it names a user");
    for more in [
        "https://h:1/x",
        "https://h:1/?y",
        "https://h:1?y",
        "https://h:1/#z",
        "https://h:1//",
    ] {
        assert_eq!(
            reason(more),
            "it is more than a scheme, a host and a port",
            "{more}"
        );
    }
    for no_url in ["", "node-a:2672", "ftp://h:1", "unix:///run/x", "https://"] {
        assert!(HopOrigin::parse(no_url).is_err(), "{no_url:?}");
    }
    for port in [
        "https://h:0",
        "https://h:",
        "https://h:70000",
        "https://h:x",
    ] {
        assert!(HopOrigin::parse(port).is_err(), "{port}");
    }
}

fn admits(rule: &AddressRule, address: &str) -> bool {
    rule.admits(address.parse().unwrap())
}

#[test]
fn an_address_that_leads_back_to_a_host_is_no_peer() {
    let rule = AddressRule::default();
    for peer in ["10.0.0.5", "203.0.113.5", "fd00::5", "2001:db8::5"] {
        assert!(admits(&rule, peer), "{peer}");
    }
    for no_peer in [
        "127.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "169.254.169.254",
        "::ffff:169.254.169.254",
        "fe80::1",
        "224.0.0.1",
        "ff02::1",
        "0.0.0.0",
        "::",
        "255.255.255.255",
    ] {
        assert!(!admits(&rule, no_peer), "{no_peer}");
    }
    let own = AddressRule {
        own_host: true,
        ..rule
    };
    assert!(admits(&own, "127.0.0.1") && admits(&own, "::1"));
    assert!(!admits(&own, "169.254.169.254"));
}

#[test]
fn the_networks_of_the_operator_replace_the_ranges() {
    let rule = AddressRule {
        allowed: vec!["10.1.0.0/16".parse().unwrap(), "fd00::/8".parse().unwrap()],
        ..AddressRule::default()
    };
    assert!(admits(&rule, "10.1.2.3") && admits(&rule, "fd12::1"));
    assert!(admits(&rule, "::ffff:10.1.2.3"));
    assert!(!admits(&rule, "10.2.0.1") && !admits(&rule, "203.0.113.5"));
    // A cell on addresses that the ranges leave out says so.
    let linked = AddressRule {
        allowed: vec!["169.254.10.0/24".parse().unwrap()],
        ..AddressRule::default()
    };
    assert!(admits(&linked, "169.254.10.7") && !admits(&linked, "169.254.169.254"));
}

#[test]
fn a_scheme_is_checked_before_a_token_goes_out() {
    let check = |rule: &AddressRule, origin: &str| {
        rule.check(&HopOrigin::parse(origin).unwrap())
            .map_err(|error| error.to_string())
    };
    let tls = AddressRule {
        require_tls: true,
        ..AddressRule::default()
    };
    assert!(
        check(&tls, "http://10.0.0.5:7000")
            .unwrap_err()
            .contains("http and this cell's hops are TLS")
    );
    assert!(check(&tls, "https://10.0.0.5:7000").is_ok());
    assert!(
        check(&tls, "https://169.254.169.254")
            .unwrap_err()
            .contains("no peer at that address")
    );
    // A name says nothing of its address yet.
    assert!(check(&tls, "https://metadata.internal").is_ok());
    let own = AddressRule {
        own_host: true,
        ..tls
    };
    assert!(check(&own, "http://127.0.0.1:2672").is_ok());
    assert!(check(&own, "http://10.0.0.5:2672").is_err());
    assert!(check(&AddressRule::default(), "http://10.0.0.5:2672").is_ok());
}

#[tokio::test]
async fn a_name_is_dialled_only_at_an_admitted_address() {
    let denied = admitted("localhost", 1, &AddressRule::default()).await;
    assert!(matches!(denied, Err(Error::AddressDenied { .. })));
    let own = Arc::new(AddressRule {
        own_host: true,
        ..AddressRule::default()
    });
    let mut resolver = GuardedResolver::new(own);
    let found = resolver.call("localhost".parse().unwrap()).await.unwrap();
    assert!(found.into_iter().all(|found| found.ip().is_loopback()));
    let mut resolver = GuardedResolver::new(Arc::default());
    assert!(resolver.call("localhost".parse().unwrap()).await.is_err());
}

fn certificate(names: Vec<SanType>) -> CertificateDer<'static> {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.subject_alt_names = names;
    let key = KeyPair::generate().unwrap();
    params.self_signed(&key).unwrap().der().clone()
}

#[test]
fn a_certificate_s_uri_names_are_read() {
    let dns = |name: &str| SanType::DnsName(name.try_into().unwrap());
    let uri = |name: &str| SanType::URI(name.try_into().unwrap());
    let both = certificate(vec![
        dns("node-a.cell"),
        SanType::IpAddress("10.0.0.5".parse().unwrap()),
        uri("spiffe://cell/x"),
        uri("agentrun-node:node-a"),
    ]);
    assert!(carries_name(&both, "agentrun-node:node-a"));
    assert!(carries_name(&both, "spiffe://cell/x"));
    for other in [
        "agentrun-node:node-b",
        "agentrun-node:node",
        "node-a.cell",
        "",
    ] {
        assert!(!carries_name(&both, other), "{other:?}");
    }
    // A name of another kind with the same text is not the node's.
    let dns_only = certificate(vec![dns("node-a.cell")]);
    assert!(!carries_name(&dns_only, "agentrun-node:node-a"));
    assert!(!carries_name(
        &certificate(Vec::new()),
        "agentrun-node:node-a"
    ));
    let cut = CertificateDer::from(both.as_ref()[..both.len() / 2].to_vec());
    assert!(!carries_name(&cut, "agentrun-node:node-a"));
}
