use std::net::IpAddr;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;
use crate::PolicyError;
use crate::rule::FlowTransport;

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
        composed.judge_answer(&inside, ip("192.0.2.9")),
        Verdict::Allowed
    );
    assert_eq!(
        composed.judge_answer(&inside, ip("198.51.100.9")),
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
