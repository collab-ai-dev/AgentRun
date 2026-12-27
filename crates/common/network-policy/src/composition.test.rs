use std::net::IpAddr;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;
use crate::rule::FlowTransport;
use crate::{Cidr, Nat64Prefix, PolicyError};

fn policy(json: &str) -> Arc<CanonicalPolicy> {
    Arc::new(CanonicalPolicy::from_json(json.as_bytes()).unwrap())
}

fn allow_cidr(cidr: &str) -> Arc<CanonicalPolicy> {
    policy(&format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "any", "cidrs": ["{cidr}"]}}]}}, "deny": []}}"#
    ))
}

fn deny_cidr(cidr: &str) -> Arc<CanonicalPolicy> {
    policy(&format!(
        r#"{{"allow": {{"mode": "unrestricted"}}, "deny": [{{"transport": "any", "cidrs": ["{cidr}"]}}]}}"#
    ))
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn judge(composition: &Composition, address: &str) -> Verdict {
    composition.judge_flow(&Flow::new(FlowTransport::Tcp(443), ip(address)))
}

#[test]
fn an_empty_composition_allows_everything() {
    let empty = Composition::default();
    assert_eq!(judge(&empty, "203.0.113.1"), Verdict::Allowed);
    assert_eq!(empty.audit(), Audit::None);
    assert!(empty.check_profile(InspectionProfile::Packet).is_ok());
}

#[test]
fn restrictions_intersect() {
    let both = Composition::new(
        vec![allow_cidr("10.0.0.0/8"), allow_cidr("10.1.0.0/16")],
        None,
        None,
        None,
    )
    .unwrap();
    assert_eq!(judge(&both, "10.1.2.3"), Verdict::Allowed);
    assert_eq!(judge(&both, "10.2.0.1"), Verdict::NotAllowed);
    assert_eq!(judge(&both, "192.0.2.1"), Verdict::NotAllowed);
}

#[test]
fn grants_are_one_union_intersected_with_the_restrictions() {
    let granted = Composition::new(
        vec![allow_cidr("10.0.0.0/8")],
        Some(vec![allow_cidr("10.1.0.0/16"), allow_cidr("10.2.0.0/16")]),
        None,
        None,
    )
    .unwrap();
    assert_eq!(judge(&granted, "10.1.0.1"), Verdict::Allowed);
    assert_eq!(judge(&granted, "10.2.0.1"), Verdict::Allowed);
    assert_eq!(judge(&granted, "10.3.0.1"), Verdict::NotAllowed);

    // A grant outside every restriction allows nothing there.
    let outside = Composition::new(
        vec![allow_cidr("10.0.0.0/8")],
        Some(vec![allow_cidr("192.0.2.0/24")]),
        None,
        None,
    )
    .unwrap();
    assert_eq!(judge(&outside, "192.0.2.1"), Verdict::NotAllowed);
}

#[test]
fn an_explicitly_empty_grant_list_allows_nothing() {
    let nothing = Composition::new(vec![], Some(vec![]), None, None).unwrap();
    assert_eq!(judge(&nothing, "203.0.113.1"), Verdict::NotAllowed);
    let neutral = Composition::new(vec![], None, None, None).unwrap();
    assert_eq!(judge(&neutral, "203.0.113.1"), Verdict::Allowed);
}

#[test]
fn every_explicit_deny_wins() {
    // A deny inside a grant wins over a restriction that allows.
    let granted = Composition::new(
        vec![allow_cidr("0.0.0.0/0")],
        Some(vec![deny_cidr("192.0.2.0/24")]),
        None,
        None,
    )
    .unwrap();
    assert_eq!(judge(&granted, "192.0.2.1"), Verdict::Denied);
    assert_eq!(judge(&granted, "198.51.100.1"), Verdict::Allowed);

    let ceiling = Composition::new(vec![], None, None, Some(deny_cidr("198.51.100.0/24"))).unwrap();
    assert_eq!(judge(&ceiling, "198.51.100.1"), Verdict::Denied);
    assert_eq!(judge(&ceiling, "203.0.113.1"), Verdict::Allowed);
}

#[test]
fn the_ceiling_and_the_inline_content_intersect() {
    let composed = Composition::new(
        vec![],
        None,
        Some(allow_cidr("10.0.0.0/8")),
        Some(allow_cidr("10.0.0.0/16")),
    )
    .unwrap();
    assert_eq!(judge(&composed, "10.0.1.1"), Verdict::Allowed);
    assert_eq!(judge(&composed, "10.1.0.1"), Verdict::NotAllowed);
}

#[test]
fn a_dns_name_must_pass_every_layer() {
    let named = policy(
        r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["*.example.com"]}]}, "deny": []}"#,
    );
    let composed =
        Composition::new(vec![named, allow_cidr("192.0.2.0/24")], None, None, None).unwrap();
    let inside = DomainName::parse("api.example.com").unwrap();
    let outside = DomainName::parse("example.org").unwrap();
    assert_eq!(composed.judge_query(&inside), Verdict::Allowed);
    assert_eq!(composed.judge_query(&outside), Verdict::NotAllowed);
    assert_eq!(
        composed.judge_answer(&inside, &at("192.0.2.9")),
        Verdict::Allowed
    );
    assert_eq!(
        composed.judge_answer(&inside, &at("198.51.100.9")),
        Verdict::NotAllowed
    );
}

#[test]
fn the_audit_level_is_the_highest_of_the_documents() {
    let quiet = allow_cidr("10.0.0.0/8");
    let loud = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "full"}"#);
    let composed = Composition::new(vec![quiet], Some(vec![loud]), None, None).unwrap();
    assert_eq!(composed.audit(), Audit::Full);
}

#[test]
fn a_packet_binding_refuses_domains_and_audit() {
    let named = policy(
        r#"{"allow": {"mode": "unrestricted"}, "deny": [{"transport": "any", "domains": ["x.example"]}]}"#,
    );
    let with_domains = Composition::new(vec![named], None, None, None).unwrap();
    assert!(with_domains.has_domain_rules());
    let error = with_domains
        .check_profile(InspectionProfile::Packet)
        .unwrap_err();
    assert!(matches!(error, PolicyError::PacketProfile { .. }));
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::UnsupportedCombination.answer())
    );
    assert!(
        with_domains
            .check_profile(InspectionProfile::HttpTlsSni)
            .is_ok()
    );

    let audited = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#);
    let with_audit = Composition::new(vec![], None, Some(audited), None).unwrap();
    assert!(with_audit.check_profile(InspectionProfile::Packet).is_err());
    assert!(
        with_audit
            .check_profile(InspectionProfile::HttpTlsSni)
            .is_ok()
    );

    let plain = Composition::new(vec![allow_cidr("10.0.0.0/8")], None, None, None).unwrap();
    assert!(plain.check_profile(InspectionProfile::Packet).is_ok());
}

#[test]
fn at_most_16_references_compose() {
    let restrictions: Vec<_> = (0..9).map(|_| allow_cidr("10.0.0.0/8")).collect();
    let grants: Vec<_> = (0..7).map(|_| allow_cidr("10.0.0.0/8")).collect();
    assert!(Composition::new(restrictions.clone(), Some(grants.clone()), None, None).is_ok());
    let mut more = grants;
    more.push(allow_cidr("10.0.0.0/8"));
    assert!(Composition::new(restrictions, Some(more), None, None).is_err());
}

/// A destination under the well-known NAT64 prefix.
fn at(address: &str) -> Destination {
    let prefix = Cidr::parse(Nat64Prefix::WELL_KNOWN).unwrap();
    Destination::of(ip(address), &[Nat64Prefix::new(prefix).unwrap()])
}

const HTTPS: FlowTransport = FlowTransport::Tcp(443);

/// `64:ff9b::cb00:710a` is the IPv4 host 203.0.113.10 behind a translator.
#[test]
fn a_rule_about_either_address_of_a_host_is_a_rule_about_both() {
    let host = at("64:ff9b::cb00:710a");
    let judge = |composition: &Composition, transport| {
        composition.judge_destination(transport, &host, None)
    };
    let denied = Composition::new(vec![deny_cidr("203.0.113.0/24")], None, None, None).unwrap();
    assert_eq!(judge(&denied, HTTPS), Verdict::Denied);
    assert_eq!(judge(&denied, FlowTransport::Icmpv6), Verdict::Denied);
    let name = DomainName::parse("a.test").unwrap();
    assert_eq!(denied.judge_answer(&name, &host), Verdict::Denied);
    assert_eq!(
        denied.judge_answer(&name, &at("64:ff9b::808:808")),
        Verdict::Allowed
    );
    let allowed = Composition::new(vec![allow_cidr("203.0.113.0/24")], None, None, None).unwrap();
    assert_eq!(judge(&allowed, HTTPS), Verdict::Allowed);
    assert_eq!(allowed.judge_answer(&name, &host), Verdict::Allowed);
    // Each document allows it by the form it knows.
    let forms = |v6| {
        let v4 = allow_cidr("203.0.113.0/24");
        Composition::new(vec![allow_cidr(v6), v4], None, None, None).unwrap()
    };
    assert_eq!(judge(&forms("64:ff9b::/96"), HTTPS), Verdict::Allowed);
    assert_eq!(judge(&forms("2001:db8::/32"), HTTPS), Verdict::NotAllowed);
    let grants = Some(vec![
        allow_cidr("198.51.100.0/24"),
        allow_cidr("203.0.113.0/24"),
    ]);
    let granted = Composition::new(vec![allow_cidr("64:ff9b::/96")], grants, None, None).unwrap();
    assert_eq!(judge(&granted, HTTPS), Verdict::Allowed);
}

#[test]
fn an_alias_needs_no_allow_and_every_deny_counts() {
    let rules = r#"{"allow": {"mode": "rules", "rules": [{"transport": "any", "domains": ["a.test"]}]},
        "deny": [
            {"transport": "any", "domains": ["bare.test"]},
            {"transport": "any", "domains": ["net.test"], "cidrs": ["203.0.113.0/24"]},
            {"transport": "tcp", "domains": ["port.test"], "ports": [{"first": 80, "last": 80}]}
        ]}"#;
    let rules = Arc::new(CanonicalPolicy::from_json(rules.as_bytes()).unwrap());
    // A grant's deny counts as any other.
    let composition = Composition::new(vec![], Some(vec![rules]), None, None).unwrap();
    let (inside, outside) = (at("64:ff9b::cb00:710a"), at("198.51.100.7"));
    let of_flow = |alias: &str, destination, port| {
        let alias = DomainName::parse(alias).unwrap();
        composition.denies_alias(FlowTransport::Tcp(port), destination, &alias)
    };
    let of_answer = |alias: &str, destinations: &[Destination]| {
        let alias = DomainName::parse(alias).unwrap();
        composition.denies_alias_of_answer(&alias, destinations)
    };
    assert!(!of_flow("other.test", &inside, 443) && !of_answer("other.test", &[inside]));
    assert!(of_flow("bare.test", &outside, 443) && of_answer("bare.test", &[]));
    assert!(of_flow("net.test", &inside, 443) && of_answer("net.test", &[outside, inside]));
    assert!(!of_flow("net.test", &outside, 443) && !of_answer("net.test", &[outside]));
    assert!(of_flow("port.test", &outside, 80) && !of_flow("port.test", &outside, 443));
    assert!(!of_answer("port.test", &[outside]));
}

#[test]
fn a_folded_composition_holds_its_inline_content_and_its_ceiling_beside_the_references() {
    let open = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": []}"#);
    let of = |count: usize| vec![Arc::clone(&open); count];
    assert!(Composition::new(of(16), None, Some(Arc::clone(&open)), Some(open.clone())).is_ok());
    assert!(Composition::new(of(17), None, None, None).is_err());
    assert!(Composition::folded(of(18), None).is_ok());
    assert!(Composition::folded(of(10), Some(of(9))).is_err());
}
