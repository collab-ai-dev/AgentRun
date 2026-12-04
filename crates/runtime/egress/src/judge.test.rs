use std::net::IpAddr;

use agentrun_network_policy::FlowTransport;

use super::*;
use crate::dns::{build_query, parse_query, rcode, rtype};
use crate::http1::{HttpClaim, RequestHost};
use crate::support::{https_with_ech, judge, policy, response};
use crate::tls::ClientHello;

const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"], "ports": [{"first": 443, "last": 443}, {"first": 80, "last": 80}]},
    {"transport": "udp", "cidrs": ["192.0.2.0/24"]}
]}, "deny": [{"transport": "any", "cidrs": ["198.51.100.0/24"]}]}"#;

fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn denials_cover_nat64_and_mapped_addresses() {
    let denials = Denials::of_lists("", "# the deny set\n203.0.113.0/24\n10.0.0.1\n").unwrap();
    assert!(denials.denies(address("203.0.113.9")));
    assert!(denials.denies(address("::ffff:203.0.113.9")));
    assert!(denials.denies(address("64:ff9b::cb00:7109")));
    assert!(denials.denies(address("10.0.0.1")));
    assert!(!denials.denies(address("192.0.2.1")));
    assert!(Denials::of_lists("", "not a cidr").is_err());
    assert!(Denials::of_lists("8.8.8.0/24", "").is_err());
    assert_eq!(
        denials.destination(address("64:ff9b::c000:0201")).embedded,
        Some("192.0.2.1".parse().unwrap())
    );
    // The node's own, private and multicast ranges are denied; the allow list opens a part of
    // the private ones.
    assert!(denials.denies(address("127.0.0.1")));
    assert!(denials.denies(address("10.9.9.9")));
    let lab = Denials::of_lists("10.9.0.0/16", "").unwrap();
    assert!(!lab.denies(address("10.9.9.9")));
    assert!(lab.denies(address("169.254.169.254")));
}

#[test]
fn the_deny_set_comes_before_the_policy() {
    let judge = judge(Policy::allow_all(), "203.0.113.0/24");
    assert_eq!(
        judge.by_address(FlowTransport::Tcp(443), address("203.0.113.5")),
        Err(Denial::DenySet)
    );
    assert_eq!(
        judge.by_address(FlowTransport::Tcp(443), address("192.0.2.1")),
        Ok(())
    );
}

#[test]
fn opaque_flows_take_cidr_and_port_selectors_only() {
    let judge = judge(policy(POLICY), "");
    assert_eq!(
        judge.by_address(FlowTransport::Udp(53), address("192.0.2.9")),
        Ok(())
    );
    assert_eq!(
        judge.by_address(FlowTransport::Tcp(443), address("192.0.2.9")),
        Err(Denial::NotAllowed)
    );
    assert_eq!(
        judge.by_address(FlowTransport::Udp(1), address("198.51.100.1")),
        Err(Denial::PolicyDenied)
    );
}

#[test]
fn http_and_tls_prove_a_name_that_resolves_to_the_original_address() {
    let judge = judge(policy(POLICY), "");
    let original = "192.0.2.10:80".parse().unwrap();
    let claim = HttpClaim {
        host: RequestHost::Name(
            agentrun_network_policy::DomainName::parse("allowed.test").unwrap(),
        ),
        port: 80,
        target: "/".into(),
    };
    assert!(
        judge
            .http(&claim, original, &[address("192.0.2.10")])
            .is_ok()
    );
    assert_eq!(
        judge.http(&claim, original, &[address("192.0.2.11")]),
        Err(Denial::Resolution)
    );
    let other_port = HttpClaim {
        port: 8080,
        ..claim.clone()
    };
    assert_eq!(
        judge.http(&other_port, original, &[address("192.0.2.10")]),
        Err(Denial::Port)
    );

    let tls_original = "192.0.2.10:443".parse().unwrap();
    let hello = ClientHello {
        server_name: Some("allowed.test".into()),
        ech: true,
    };
    assert!(
        judge
            .tls(&hello, tls_original, &[address("192.0.2.10")])
            .is_ok()
    );
    let cover = ClientHello {
        server_name: Some("cover.test".into()),
        ech: true,
    };
    assert_eq!(
        judge.tls(&cover, tls_original, &[address("192.0.2.10")]),
        Err(Denial::NotAllowed)
    );
}

#[test]
fn dns_is_judged_by_its_name_and_every_answer() {
    let judge = judge(policy(POLICY), "203.0.113.0/24");
    let message = build_query(7, "allowed.test", rtype::A);
    let query = parse_query(&message).unwrap();
    let name = judge.dns_query(&query).unwrap();

    let good = response(
        &message,
        rcode::NOERROR,
        &[("allowed.test", rtype::A, 30, vec![192, 0, 2, 10])],
    );
    assert_eq!(
        judge
            .dns_answer(&message, &query, &name, &good, true)
            .unwrap(),
        good
    );

    // Rebinding: an answer that names a denied address is refused whole.
    let rebound = response(
        &message,
        rcode::NOERROR,
        &[("allowed.test", rtype::A, 30, vec![203, 0, 113, 1])],
    );
    assert_eq!(
        judge
            .dns_answer(&message, &query, &name, &rebound, true)
            .unwrap_err(),
        crate::dns::DnsRefusal::AnswerDenied
    );
    let policy_denied = response(
        &message,
        rcode::NOERROR,
        &[("allowed.test", rtype::A, 30, vec![198, 51, 100, 4])],
    );
    assert!(
        judge
            .dns_answer(&message, &query, &name, &policy_denied, true)
            .is_err()
    );

    let mut oversized = good.clone();
    oversized.resize(600, 0);
    assert_eq!(
        judge
            .dns_answer(&message, &query, &name, &oversized, true)
            .unwrap_err(),
        crate::dns::DnsRefusal::Size
    );

    // A rule with no domain passes every name: its answers are judged by address.
    let other = parse_query(&build_query(8, "elsewhere.test", rtype::A)).unwrap();
    assert!(judge.dns_query(&other).is_ok());
    let names_only = crate::support::judge(
        policy(
            r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["allowed.test"]}]}, "deny": []}"#,
        ),
        "",
    );
    assert!(names_only.dns_query(&other).is_err());
}

#[test]
fn an_inspecting_binding_withholds_ech() {
    let judge = judge(Policy::allow_all(), "");
    let message = build_query(9, "site.test", rtype::HTTPS);
    let query = parse_query(&message).unwrap();
    let name = judge.dns_query(&query).unwrap();
    let answer = response(
        &message,
        rcode::NOERROR,
        &[("site.test", rtype::HTTPS, 60, https_with_ech())],
    );
    let given = judge
        .dns_answer(&message, &query, &name, &answer, false)
        .unwrap();
    assert!(
        crate::dns::parse_response(&given)
            .unwrap()
            .answers
            .is_empty()
    );

    let mut packet = Policy::allow_all();
    packet.inspection = false;
    let packet = Judge {
        policy: std::sync::Arc::new(packet),
        ..judge
    };
    assert_eq!(
        packet
            .dns_answer(&message, &query, &name, &answer, false)
            .unwrap(),
        answer
    );
}

#[test]
fn a_worker_reads_its_denials_from_the_files_its_settings_name() {
    let dir = tempfile::tempdir().unwrap();
    let allow = dir.path().join("allow");
    let deny = dir.path().join("deny");
    std::fs::write(&allow, "10.9.0.0/16\n").unwrap();
    std::fs::write(&deny, "203.0.113.0/24\n").unwrap();
    let settings = crate::settings::WorkerSettings {
        deny_files: vec![deny],
        internal_allow_file: Some(allow),
        ..Default::default()
    };
    let denials = Denials::read(&settings).unwrap();
    assert!(denials.denies(address("203.0.113.1")));
    assert!(!denials.denies(address("10.9.0.1")));
    assert!(denials.denies(address("10.8.0.1")));
    let missing = crate::settings::WorkerSettings {
        deny_files: vec![dir.path().join("missing")],
        ..Default::default()
    };
    assert!(Denials::read(&missing).is_err());
}
