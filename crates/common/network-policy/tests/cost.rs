#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What a judgement costs does not follow how much a policy selects.

use std::hint::black_box;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use agentrun_network_policy::{CanonicalPolicy, DomainName, Flow, FlowTransport, Verdict};
use serde_json::json;

/// A policy that allows `count` names in one rule and as many addresses in another, none of them
/// beside another.
fn policy(count: u32) -> CanonicalPolicy {
    let address = |n: u32| Ipv4Addr::from(0x0b00_0000 + 2 * n);
    let addresses: Vec<_> = (0..count).map(|n| format!("{}/32", address(n))).collect();
    let names: Vec<_> = (0..count)
        .map(|n| format!("host-{n}.example.com"))
        .collect();
    let rules = json!([
        {"transport": "tcp", "cidrs": addresses},
        {"transport": "tcp", "domains": names},
    ]);
    let document = json!({
        "allow": {"mode": "rules", "rules": rules}, "deny": [], "audit": "none",
    });
    CanonicalPolicy::from_json(document.to_string().as_bytes()).unwrap()
}

/// The shortest time that 1,000 judgements of a flow took, of 40 tries: one that nothing else on the
/// host interrupted.
fn fastest(policy: &CanonicalPolicy, flow: &Flow<'_>, verdict: Verdict) -> Duration {
    assert_eq!(policy.judge_flow(flow), verdict);
    let tries = (0..40).map(|_| {
        let start = Instant::now();
        for _ in 0..1_000 {
            black_box(policy.judge_flow(black_box(flow)));
        }
        start.elapsed()
    });
    tries.min().unwrap()
}

#[test]
fn five_thousand_selectors_cost_less_than_five_times_what_thirty_two_do() {
    let (few, many) = (policy(16), policy(2_500));
    let elsewhere: IpAddr = "198.51.100.7".parse().unwrap();
    let flow = Flow::new(FlowTransport::Tcp(443), elsewhere);
    // A name that the last selector allows, and one that none does.
    for (few_name, many_name, verdict) in [
        (
            "host-15.example.com",
            "host-2499.example.com",
            Verdict::Allowed,
        ),
        (
            "other.example.org",
            "other.example.org",
            Verdict::NotAllowed,
        ),
    ] {
        let few_name = DomainName::parse(few_name).unwrap();
        let many_name = DomainName::parse(many_name).unwrap();
        let of_few = fastest(&few, &flow.with_verified_name(&few_name), verdict);
        let of_many = fastest(&many, &flow.with_verified_name(&many_name), verdict);
        assert!(of_many < 5 * of_few, "{of_many:?} against {of_few:?}");
    }
}
