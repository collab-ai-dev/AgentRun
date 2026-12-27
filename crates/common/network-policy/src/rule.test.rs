use std::net::IpAddr;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use snafu::IntoError;

use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn name(text: &str) -> DomainName {
    DomainName::parse(text).unwrap()
}

fn rule(json: &str) -> Result<MatchRule> {
    let wire: WireRule = serde_json::from_str(json)
        .map_err(|error| crate::error::ParseSnafu { what: "rule" }.into_error(error))?;
    MatchRule::try_from(wire)
}

fn ok(json: &str) -> MatchRule {
    rule(json).unwrap()
}

fn ports(text: &[(u16, u16)]) -> Vec<PortRange> {
    text.iter()
        .map(|(first, last)| PortRange::new(*first, *last).unwrap())
        .collect()
}

#[test]
fn a_rule_is_normalized() {
    let normalized = ok(r#"{
        "transport": "tcp",
        "domains": ["*.example.org", "API.Example.com.", "api.example.com", "b.com"],
        "cidrs": ["192.0.3.0/24", "192.0.2.7/24", "::ffff:198.51.100.0/120"],
        "ports": [{"first": 443, "last": 443}, {"first": 80, "last": 80}, {"first": 81, "last": 90}]
    }"#);
    let domains: Vec<_> = normalized
        .domains()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(domains, ["api.example.com", "b.com", "*.example.org"]);
    let cidrs: Vec<_> = normalized.cidrs().iter().map(ToString::to_string).collect();
    assert_eq!(cidrs, ["192.0.2.0/23", "198.51.100.0/24"]);
    assert_eq!(normalized.ports(), ports(&[(80, 90), (443, 443)]));
}

#[test]
fn port_ranges_merge_on_overlap_and_adjacency() {
    let merged = MatchRule::new(
        Transport::Udp,
        vec![],
        vec![Cidr::parse("0.0.0.0/0").unwrap()],
        ports(&[
            (1000, 2000),
            (10, 20),
            (1500, 1600),
            (21, 21),
            (2001, 3000),
            (65535, 65535),
            (100, 200),
        ]),
    )
    .unwrap();
    assert_eq!(
        merged.ports(),
        ports(&[(10, 21), (100, 200), (1000, 3000), (65535, 65535)])
    );
}

#[test]
fn a_rule_needs_a_domain_or_a_cidr() {
    assert!(matches!(
        rule(r#"{"transport": "tcp"}"#),
        Err(PolicyError::NoDestination { .. })
    ));
    assert!(matches!(
        rule(r#"{"transport": "tcp", "ports": [{"first": 1, "last": 2}]}"#),
        Err(PolicyError::NoDestination { .. })
    ));
}

#[test]
fn ports_restrict_tcp_and_udp_only() {
    for transport in ["any", "icmp", "icmpv6"] {
        let json = format!(
            r#"{{"transport": "{transport}", "cidrs": ["0.0.0.0/0"], "ports": [{{"first": 1, "last": 2}}]}}"#
        );
        assert!(
            matches!(rule(&json), Err(PolicyError::PortsTransport { .. })),
            "{transport}"
        );
    }
    for transport in ["tcp", "udp"] {
        let json = format!(
            r#"{{"transport": "{transport}", "cidrs": ["0.0.0.0/0"], "ports": [{{"first": 1, "last": 2}}]}}"#
        );
        assert!(rule(&json).is_ok(), "{transport}");
    }
}

#[test]
fn invalid_port_ranges_are_refused() {
    for (first, last) in [(0, 1), (2, 1), (1, 65536), (-1, 5), (70000, 70000)] {
        let json = format!(
            r#"{{"transport": "tcp", "cidrs": ["0.0.0.0/0"], "ports": [{{"first": {first}, "last": {last}}}]}}"#
        );
        assert!(rule(&json).is_err(), "{first}..={last}");
    }
    assert!(PortRange::new(0, 0).is_err());
    assert!(PortRange::new(5, 4).is_err());
    assert!(PortRange::single(65535).is_ok());
}

#[test]
fn present_lists_hold_an_entry_and_fields_are_closed() {
    for json in [
        r#"{"transport": "tcp", "domains": [], "cidrs": ["0.0.0.0/0"]}"#,
        r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"], "ports": []}"#,
        r#"{"transport": "tcp", "cidrs": null}"#,
        r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"], "ports": null}"#,
        r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"], "port": [{"first": 1, "last": 1}]}"#,
        r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"], "ports": [{"first": 1, "last": 1, "step": 1}]}"#,
        r#"{"transport": "sctp", "cidrs": ["0.0.0.0/0"]}"#,
        r#"{"cidrs": ["0.0.0.0/0"]}"#,
    ] {
        assert!(rule(json).is_err(), "{json}");
    }
}

#[test]
fn list_bounds_are_checked() {
    let domains = |count: usize| -> Vec<DomainPattern> {
        (0..count)
            .map(|index| DomainPattern::parse(&format!("a{index}.example")).unwrap())
            .collect()
    };
    assert!(MatchRule::new(Transport::Tcp, domains(MAX_DOMAINS), vec![], vec![]).is_ok());
    assert!(matches!(
        MatchRule::new(Transport::Tcp, domains(MAX_DOMAINS + 1), vec![], vec![]),
        Err(PolicyError::ListTooLong {
            field: "domains",
            ..
        })
    ));
    let many_ports: Vec<_> = (1..=MAX_PORT_RANGES as u16 + 1)
        .map(|port| PortRange::single(port * 2).unwrap())
        .collect();
    let cidrs = vec![Cidr::parse("0.0.0.0/0").unwrap()];
    assert!(matches!(
        MatchRule::new(Transport::Tcp, vec![], cidrs.clone(), many_ports.clone()),
        Err(PolicyError::ListTooLong { field: "ports", .. })
    ));
    assert!(
        MatchRule::new(
            Transport::Tcp,
            vec![],
            cidrs,
            many_ports[..MAX_PORT_RANGES].to_vec()
        )
        .is_ok()
    );
}

#[test]
fn refusals_are_invalid_requests() {
    let error = rule(r#"{"transport": "tcp"}"#).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    );
}

#[test]
fn the_transport_selects_the_flow() {
    let any = ok(r#"{"transport": "any", "cidrs": ["0.0.0.0/0"]}"#);
    let tcp = ok(r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"]}"#);
    let icmp = ok(r#"{"transport": "icmp", "cidrs": ["0.0.0.0/0"]}"#);
    let address = ip("192.0.2.1");
    for transport in [
        FlowTransport::Tcp(80),
        FlowTransport::Udp(53),
        FlowTransport::Icmp,
        FlowTransport::Icmpv6,
    ] {
        let flow = Flow::new(transport, address);
        assert!(any.matches(&flow));
        assert_eq!(tcp.matches(&flow), transport == FlowTransport::Tcp(80));
        assert_eq!(icmp.matches(&flow), transport == FlowTransport::Icmp);
    }
}

#[test]
fn ports_select_by_range() {
    let web = ok(r#"{"transport": "tcp", "cidrs": ["0.0.0.0/0"],
        "ports": [{"first": 80, "last": 90}, {"first": 443, "last": 443}, {"first": 8000, "last": 8999}]}"#);
    let address = ip("192.0.2.1");
    for (port, expected) in [
        (79, false),
        (80, true),
        (85, true),
        (90, true),
        (91, false),
        (443, true),
        (444, false),
        (7999, false),
        (8000, true),
        (8999, true),
        (9000, false),
        (0, false),
        (65535, false),
    ] {
        assert_eq!(
            web.matches(&Flow::new(FlowTransport::Tcp(port), address)),
            expected,
            "{port}"
        );
    }
    assert!(!web.matches(&Flow::new(FlowTransport::Udp(80), address)));
}

#[test]
fn a_domain_selects_only_an_authenticated_name() {
    let rule = ok(r#"{"transport": "tcp", "domains": ["example.com", "*.example.org"]}"#);
    let address = ip("203.0.113.9");
    let opaque = Flow::new(FlowTransport::Tcp(443), address);
    assert!(!rule.matches(&opaque));
    let apex = name("example.com");
    assert!(rule.matches(&opaque.with_verified_name(&apex)));
    let deep = name("a.b.example.org");
    assert!(rule.matches(&opaque.with_verified_name(&deep)));
    let suffix_apex = name("example.org");
    assert!(!rule.matches(&opaque.with_verified_name(&suffix_apex)));
    let other = name("www.example.com");
    assert!(!rule.matches(&opaque.with_verified_name(&other)));
}

#[test]
fn selectors_are_conjunctive_and_entries_alternatives() {
    let rule = ok(r#"{"transport": "tcp", "domains": ["example.com"],
        "cidrs": ["203.0.113.0/24", "2001:db8::/32"]}"#);
    let example = name("example.com");
    let inside = Flow::new(FlowTransport::Tcp(443), ip("203.0.113.9")).with_verified_name(&example);
    assert!(rule.matches(&inside));
    let inside_v6 =
        Flow::new(FlowTransport::Tcp(443), ip("2001:db8::5")).with_verified_name(&example);
    assert!(rule.matches(&inside_v6));
    let outside =
        Flow::new(FlowTransport::Tcp(443), ip("198.51.100.1")).with_verified_name(&example);
    assert!(!rule.matches(&outside));
    assert!(!rule.matches(&Flow::new(FlowTransport::Tcp(443), ip("203.0.113.9"))));
}

#[test]
fn icmp_is_judged_by_transport_and_range() {
    let rule = ok(r#"{"transport": "icmpv6", "cidrs": ["2001:db8::/32"]}"#);
    assert!(rule.matches(&Flow::new(FlowTransport::Icmpv6, ip("2001:db8::1"))));
    assert!(!rule.matches(&Flow::new(FlowTransport::Icmpv6, ip("2001:db9::1"))));
    assert!(!rule.matches(&Flow::new(FlowTransport::Icmp, ip("2001:db8::1"))));
}

#[test]
fn a_mapped_destination_is_judged_as_ipv4() {
    let rule = ok(r#"{"transport": "udp", "cidrs": ["198.51.100.0/24"]}"#);
    assert!(rule.matches(&Flow::new(
        FlowTransport::Udp(53),
        ip("::ffff:198.51.100.7")
    )));
}

#[test]
fn rules_order_by_transport_then_lists() {
    let a = ok(r#"{"transport": "tcp", "domains": ["b.com"]}"#);
    let b = ok(r#"{"transport": "tcp", "domains": ["b.com", "c.com"]}"#);
    let c = ok(r#"{"transport": "tcp", "domains": ["c.com"]}"#);
    let d = ok(r#"{"transport": "udp", "domains": ["a.com"]}"#);
    let e = ok(r#"{"transport": "any", "domains": ["z.com"]}"#);
    let mut rules = vec![d.clone(), c.clone(), b.clone(), a.clone(), e.clone()];
    rules.sort();
    assert_eq!(rules, [e, a, b, c, d]);
}

#[test]
fn encoded_len_counts_every_entry() {
    let rule = ok(
        r#"{"transport": "tcp", "domains": ["ab.c"], "cidrs": ["10.0.0.0/8", "::/0"],
        "ports": [{"first": 1, "last": 2}]}"#,
    );
    assert_eq!(
        rule.encoded_len(),
        1 + 4 + (1 + 4 + 4) + 4 + (1 + 4 + 1) + (1 + 16 + 1) + 4 + 4
    );
}

#[test]
fn a_footprint_counts_what_the_entries_hold() {
    let empty = ok(r#"{"transport": "tcp", "domains": ["a.b"]}"#).footprint();
    let listed = |entries: usize| {
        let cidrs: Vec<String> = (0..entries)
            .map(|at| format!(r#""10.{}.{}.1/32""#, at / 256, at % 256))
            .collect();
        ok(&format!(
            r#"{{"transport": "tcp", "domains": ["a.b"], "cidrs": [{}]}}"#,
            cidrs.join(",")
        ))
    };
    let rule = listed(1_000);
    assert_eq!(rule.footprint() - empty, 1_000 * size_of::<Cidr>());
    assert!(rule.footprint() > 4 * rule.encoded_len());
    let longer = ok(r#"{"transport": "tcp", "domains": ["a.bcd"]}"#).footprint();
    assert_eq!(longer - empty, 2);
}
