use std::net::IpAddr;

use agentrun_network_policy::{DenySet, FlowTransport};

use super::*;
use crate::dns::{build_query, parse_query, rcode, rtype};
use crate::http1::{HttpClaim, RequestHost};
use crate::support::{https_with_ech, judge, policy, response, wire_name};
use crate::tls::ClientHello;

const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"], "ports": [{"first": 443, "last": 443}, {"first": 80, "last": 80}]},
    {"transport": "udp", "cidrs": ["192.0.2.0/24"]}
]}, "deny": [{"transport": "any", "cidrs": ["198.51.100.0/24"]}]}"#;

fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// A name that resolved to `addresses` through `aliases`.
fn resolved(addresses: &[&str], aliases: &[&str]) -> Resolution {
    let aliases = aliases
        .iter()
        .map(|alias| DomainName::parse(alias).unwrap());
    Resolution {
        addresses: addresses.iter().map(|text| address(text)).collect(),
        aliases: aliases.collect(),
    }
}

#[test]
fn denials_cover_nat64_and_mapped_addresses() {
    let denials = DenySet::of_lists("", "# the deny set\n203.0.113.0/24\n10.0.0.1\n", &[]).unwrap();
    assert!(denials.denies(address("203.0.113.9")));
    assert!(denials.denies(address("::ffff:203.0.113.9")));
    assert!(denials.denies(address("64:ff9b::cb00:7109")));
    assert!(denials.denies(address("10.0.0.1")));
    assert!(!denials.denies(address("192.0.2.1")));
    assert!(DenySet::of_lists("", "not a cidr", &[]).is_err());
    assert!(DenySet::of_lists("8.8.8.0/24", "", &[]).is_err());
    assert_eq!(
        denials.destination(address("64:ff9b::c000:0201")).embedded,
        Some("192.0.2.1".parse().unwrap())
    );
    // The node's own, private and multicast ranges are denied; the allow list opens a part of
    // the private ones.
    assert!(denials.denies(address("127.0.0.1")));
    assert!(denials.denies(address("10.9.9.9")));
    let lab = DenySet::of_lists("10.9.0.0/16", "", &[]).unwrap();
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
    judge.claimed_http(&claim, original).unwrap();
    let verified = judge.http(&claim, original, &resolved(&["192.0.2.10"], &[]));
    assert_eq!(verified.unwrap().unwrap().name.as_str(), "allowed.test");
    assert_eq!(
        judge.http(&claim, original, &resolved(&["192.0.2.11"], &[])),
        Err(Denial::Resolution)
    );
    let other_port = HttpClaim {
        port: 8080,
        ..claim.clone()
    };
    assert_eq!(judge.claimed_http(&other_port, original), Err(Denial::Port));

    let tls_original = "192.0.2.10:443".parse().unwrap();
    let hello = |name: &str| ClientHello {
        server_name: Some(name.into()),
        ech: true,
    };
    let name = judge.claimed_tls(&hello("allowed.test")).unwrap();
    let verified = judge.named(name.as_ref(), tls_original, &resolved(&["192.0.2.10"], &[]));
    assert!(verified.unwrap().is_some());
    let refused = judge.claimed_tls(&hello("not a name")).unwrap_err();
    assert_eq!(refused, Denial::Protocol("tls_server_name"));
}

/// The policy allows networks by address and every other name but one zone.
const DENIES_NAMES: &str = r#"{"allow": {"mode": "unrestricted"}, "deny": [
    {"transport": "any", "domains": ["*.tracker.test"]},
    {"transport": "tcp", "domains": ["port.test"], "ports": [{"first": 80, "last": 80}]},
    {"transport": "any", "cidrs": ["198.51.100.0/24"]}
]}"#;

#[test]
fn a_name_is_judged_before_anything_is_asked_about_it() {
    let judge = judge(policy(DENIES_NAMES), "");
    let hello = |name: &str| ClientHello {
        server_name: Some(name.into()),
        ech: false,
    };
    let refused = judge.claimed_tls(&hello("a.tracker.test"));
    assert_eq!(refused, Err(Denial::PolicyDenied));
    let claim = |name: &str| HttpClaim {
        host: RequestHost::Name(DomainName::parse(name).unwrap()),
        port: 80,
        target: "/".into(),
    };
    let original = "192.0.2.10:80".parse().unwrap();
    let refused = judge.claimed_http(&claim("a.tracker.test"), original);
    assert_eq!(refused, Err(Denial::PolicyDenied));
    // What its address or its port decides waits for them.
    judge.claimed_http(&claim("port.test"), original).unwrap();
    let there = resolved(&["192.0.2.10"], &[]);
    let refused = judge.http(&claim("port.test"), original, &there);
    assert_eq!(refused, Err(Denial::PolicyDenied));
}

#[test]
fn an_alias_that_the_policy_denies_refuses_the_name_wherever_it_is_used() {
    let judge = judge(policy(DENIES_NAMES), "");
    let name = DomainName::parse("cdn.example.test").unwrap();
    let https: SocketAddr = "192.0.2.10:443".parse().unwrap();
    let flow = |alias: &str, original: SocketAddr| {
        let resolved = resolved(&["192.0.2.10"], &["between.test", alias]);
        judge.named(Some(&name), original, &resolved)
    };
    assert!(flow("edge.test", https).is_ok());
    assert_eq!(flow("edge.tracker.test", https), Err(Denial::Alias));
    assert!(flow("port.test", https).is_ok());
    let http = "192.0.2.10:80".parse().unwrap();
    assert_eq!(flow("port.test", http), Err(Denial::Alias));
    // An open flow keeps what it went through: an update needs no lookup.
    let verified = flow("edge.test", https).unwrap();
    let later = crate::support::judge(
        policy(
            r#"{"allow": {"mode": "unrestricted"}, "deny": [{"transport": "any", "domains": ["edge.test"]}]}"#,
        ),
        "",
    );
    let established =
        |judge: &Judge| judge.established(FlowTransport::Tcp(443), https.ip(), verified.as_ref());
    assert_eq!(established(&judge), Ok(()));
    assert_eq!(established(&later), Err(Denial::Alias));

    let message = build_query(7, "cdn.example.test", rtype::A);
    let query = parse_query(&message).unwrap();
    let answered = |alias: &str| {
        let answers = [
            ("cdn.example.test", rtype::CNAME, 30, wire_name(alias)),
            (alias, rtype::A, 30, vec![192, 0, 2, 10]),
        ];
        let answer = response(&message, rcode::NOERROR, &answers);
        judge.dns_answer(&message, &query, &name, answer, true)
    };
    assert!(answered("edge.test").is_ok());
    let refused = answered("edge.tracker.test").unwrap_err();
    assert_eq!(refused, DnsRefusal::AliasDenied);
}

/// `64:ff9b::c633:6407` is 198.51.100.7 behind a translator.
#[test]
fn a_destination_behind_a_translator_is_judged_by_both_of_its_addresses() {
    let judge = judge(policy(DENIES_NAMES), "");
    let translated = address("64:ff9b::c633:6407");
    let https = FlowTransport::Tcp(443);
    assert_eq!(
        judge.by_address(https, translated),
        Err(Denial::PolicyDenied)
    );
    assert_eq!(judge.by_address(https, address("64:ff9b::808:808")), Ok(()));
    let ipv4_alone = crate::support::judge(
        policy(
            r#"{"allow": {"mode": "rules", "rules": [{"transport": "any", "cidrs": ["198.51.100.0/24"]}]}, "deny": []}"#,
        ),
        "",
    );
    assert_eq!(ipv4_alone.by_address(https, translated), Ok(()));
    let message = build_query(7, "a.test", rtype::AAAA);
    let query = parse_query(&message).unwrap();
    let name = judge.dns_query(&query).unwrap();
    let IpAddr::V6(v6) = translated else {
        panic!("an IPv6 address")
    };
    let answers = [("a.test", rtype::AAAA, 30, v6.octets().to_vec())];
    let answer = response(&message, rcode::NOERROR, &answers);
    let refused = judge.dns_answer(&message, &query, &name, answer.clone(), true);
    assert_eq!(refused.unwrap_err(), DnsRefusal::AnswerDenied);
    let given = ipv4_alone.dns_answer(&message, &query, &name, answer, true);
    assert_eq!(given.unwrap().addresses, [translated]);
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
            .dns_answer(&message, &query, &name, good.clone(), true)
            .unwrap(),
        Answered {
            message: good.clone(),
            addresses: vec![address("192.0.2.10")],
        }
    );

    // Rebinding: an answer that names a denied address is refused whole.
    let rebound = response(
        &message,
        rcode::NOERROR,
        &[("allowed.test", rtype::A, 30, vec![203, 0, 113, 1])],
    );
    assert_eq!(
        judge
            .dns_answer(&message, &query, &name, rebound.clone(), true)
            .unwrap_err(),
        crate::dns::DnsRefusal::AnswerDenied
    );
    // So is one that names it anywhere else in the message.
    let mut beside = good.clone();
    let extra = response(
        &message,
        rcode::NOERROR,
        &[("ns.test", rtype::A, 30, vec![203, 0, 113, 1])],
    );
    beside.extend_from_slice(&extra[message.len()..]);
    beside[11] = 1;
    let refused = judge.dns_answer(&message, &query, &name, beside, true);
    assert_eq!(refused.unwrap_err(), DnsRefusal::AnswerDenied);
    let policy_denied = response(
        &message,
        rcode::NOERROR,
        &[("allowed.test", rtype::A, 30, vec![198, 51, 100, 4])],
    );
    assert!(
        judge
            .dns_answer(&message, &query, &name, policy_denied.clone(), true)
            .is_err()
    );

    let mut oversized = good.clone();
    oversized.resize(600, 0);
    assert_eq!(
        judge
            .dns_answer(&message, &query, &name, oversized.clone(), true)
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
        .dns_answer(&message, &query, &name, answer.clone(), false)
        .unwrap();
    assert!(
        crate::dns::parse_response(&given.message)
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
            .dns_answer(&message, &query, &name, answer.clone(), false)
            .unwrap()
            .message,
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
        nat64: vec!["2001:db8:64::/96".parse().unwrap()],
        ..Default::default()
    };
    let denials = read_denials(&settings).unwrap();
    // 169.254.169.254, 10.8.0.1 and 10.9.0.1 behind the node's own translator.
    assert!(denials.denies(address("2001:db8:64::a9fe:a9fe")));
    assert!(denials.denies(address("2001:db8:64::a08:1")));
    assert!(!denials.denies(address("2001:db8:64::a09:1")));
    assert!(denials.denies(address("203.0.113.1")));
    assert!(!denials.denies(address("10.9.0.1")));
    assert!(denials.denies(address("10.8.0.1")));
    let missing = crate::settings::WorkerSettings {
        deny_files: vec![dir.path().join("missing")],
        ..Default::default()
    };
    assert!(read_denials(&missing).is_err());
}
