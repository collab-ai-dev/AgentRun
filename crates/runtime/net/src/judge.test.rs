use std::net::IpAddr;
use std::sync::Arc;

use agentrun_network_policy::{CanonicalPolicy, Cidr, Composition, DomainName, FlowTransport};

use super::*;
use crate::deny::{DenySet, Nat64Prefix};

fn policy(json: &str) -> Arc<CanonicalPolicy> {
    Arc::new(CanonicalPolicy::from_json(json.as_bytes()).unwrap())
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn name(text: &str) -> DomainName {
    DomainName::parse(text).unwrap()
}

/// The slice's policy: allows `allowed.test` and denies `203.0.113.0/24`.
fn judge() -> DestinationJudge {
    let restriction = policy(
        r#"{"allow": {"mode": "rules", "rules": [
              {"transport": "any", "domains": ["allowed.test"]},
              {"transport": "tcp", "cidrs": ["198.51.100.0/24"], "ports": [{"first": 443, "last": 443}]}
            ]},
            "deny": [{"transport": "any", "cidrs": ["203.0.113.0/24"]}]}"#,
    );
    let composition = Composition::new(vec![restriction], None, None, None).unwrap();
    let nat64 = vec![Nat64Prefix::new(Cidr::parse("64:ff9b::/96").unwrap()).unwrap()];
    DestinationJudge::new(
        Arc::new(DenySet::new(&[], &[]).unwrap()),
        nat64.into(),
        Arc::new(composition),
    )
}

#[test]
fn the_deny_set_comes_before_the_policy() {
    let judge = judge();
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("169.254.169.254"), None),
        Judgment::NodeDenied
    );
    // The embedded address of a NAT64 destination is denied too.
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("64:ff9b::a9fe:a9fe"), None),
        Judgment::NodeDenied
    );
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("::ffff:127.0.0.1"), None),
        Judgment::NodeDenied
    );
}

#[test]
fn flows_are_judged_by_address_port_and_verified_name() {
    let judge = judge();
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("198.51.100.7"), None),
        Judgment::Allowed
    );
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(80), ip("198.51.100.7"), None),
        Judgment::NotAllowed
    );
    // An allow may match the embedded address.
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("64:ff9b::c633:6407"), None),
        Judgment::Allowed
    );
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("203.0.113.5"), None),
        Judgment::PolicyDenied
    );
    let allowed = name("allowed.test");
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("192.0.2.10"), Some(&allowed)),
        Judgment::Allowed
    );
    assert_eq!(
        judge.judge_flow(FlowTransport::Tcp(443), ip("192.0.2.10"), None),
        Judgment::NotAllowed
    );
}

#[test]
fn a_query_and_its_answers_are_judged() {
    let judge = judge();
    let allowed = name("allowed.test");
    assert!(judge.judge_query(&allowed).is_allowed());
    // A rule with CIDRs only lets any name pass: its answers are judged by the CIDRs.
    let other = name("other.test");
    assert!(judge.judge_query(&other).is_allowed());
    assert_eq!(
        judge.judge_answer(&other, ip("198.51.100.9")),
        Judgment::Allowed
    );
    assert_eq!(
        judge.judge_answer(&other, ip("192.0.2.10")),
        Judgment::NotAllowed
    );
    let records = vec![
        AnswerRecord::Alias {
            owner: allowed.clone(),
            target: name("edge.cdn.test"),
        },
        AnswerRecord::Address {
            owner: name("edge.cdn.test"),
            address: ip("192.0.2.10"),
        },
        AnswerRecord::Address {
            owner: name("unrelated.test"),
            address: ip("10.0.0.1"),
        },
    ];
    assert_eq!(
        judge.judge_answers(&allowed, &records),
        AnswerJudgment::Allowed {
            addresses: vec![ip("192.0.2.10")]
        }
    );
    // A rebinding answer: the allowed name resolves into the deny set.
    let rebound = vec![AnswerRecord::Address {
        owner: allowed.clone(),
        address: ip("127.0.0.1"),
    }];
    assert_eq!(
        judge.judge_answers(&allowed, &rebound),
        AnswerJudgment::Refused {
            address: ip("127.0.0.1"),
            judgment: Judgment::NodeDenied
        }
    );
    let denied = vec![AnswerRecord::Address {
        owner: allowed.clone(),
        address: ip("203.0.113.9"),
    }];
    assert!(matches!(
        judge.judge_answers(&allowed, &denied),
        AnswerJudgment::Refused {
            judgment: Judgment::PolicyDenied,
            ..
        }
    ));
}

#[test]
fn alias_chains_are_bounded_and_loops_refused() {
    let judge = judge();
    let start = name("allowed.test");
    let looped = vec![
        AnswerRecord::Alias {
            owner: start.clone(),
            target: name("a.test"),
        },
        AnswerRecord::Alias {
            owner: name("a.test"),
            target: start.clone(),
        },
    ];
    assert!(matches!(
        judge.judge_answers(&start, &looped),
        AnswerJudgment::Malformed { .. }
    ));
    let mut long = Vec::new();
    let mut owner = start.clone();
    for i in 0..=MAX_ALIASES {
        let target = name(&format!("hop{i}.test"));
        long.push(AnswerRecord::Alias {
            owner: owner.clone(),
            target: target.clone(),
        });
        owner = target;
    }
    assert!(matches!(
        judge.judge_answers(&start, &long),
        AnswerJudgment::Malformed { .. }
    ));
    long.pop();
    assert!(matches!(
        judge.judge_answers(&start, &long),
        AnswerJudgment::Allowed { .. }
    ));
}

#[test]
fn dns_servers_inside_the_deny_set_are_refused() {
    let deny = DenySet::new(&[], &[]).unwrap();
    let nat64 = [Nat64Prefix::new(Cidr::parse("64:ff9b::/96").unwrap()).unwrap()];
    assert!(dns_server_allowed(&deny, &nat64, ip("1.1.1.1")));
    assert!(!dns_server_allowed(&deny, &nat64, ip("10.0.0.53")));
    assert!(!dns_server_allowed(&deny, &nat64, ip("64:ff9b::a00:35")));
}
