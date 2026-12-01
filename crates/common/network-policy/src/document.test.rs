use std::fmt::Write as _;
use std::net::IpAddr;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;
use crate::rule::FlowTransport;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn name(text: &str) -> DomainName {
    DomainName::parse(text).unwrap()
}

fn document(json: &str) -> PolicyDocument {
    PolicyDocument::from_json(json.as_bytes()).unwrap()
}

fn refused(json: &str) -> PolicyError {
    PolicyDocument::from_json(json.as_bytes()).unwrap_err()
}

fn tcp(address: &str, port: u16) -> Flow<'static> {
    Flow::new(FlowTransport::Tcp(port), ip(address))
}

#[test]
fn the_mode_none_allows_nothing() {
    let none = document(r#"{"allow": {"mode": "none"}, "deny": []}"#);
    assert_eq!(none.judge_flow(&tcp("192.0.2.1", 443)), Verdict::NotAllowed);
    assert_eq!(none.judge_query(&name("example.com")), Verdict::NotAllowed);
    assert_eq!(
        none.judge_answer(&name("example.com"), ip("192.0.2.1")),
        Verdict::NotAllowed
    );
}

#[test]
fn the_mode_unrestricted_allows_everything_its_denies_leave() {
    let open = document(
        r#"{"allow": {"mode": "unrestricted"},
            "deny": [{"transport": "any", "cidrs": ["10.0.0.0/8"]}], "audit": "metadata"}"#,
    );
    assert_eq!(open.judge_flow(&tcp("192.0.2.1", 443)), Verdict::Allowed);
    assert_eq!(open.judge_flow(&tcp("10.1.2.3", 443)), Verdict::Denied);
    assert_eq!(
        open.judge_flow(&Flow::new(FlowTransport::Icmp, ip("10.0.0.1"))),
        Verdict::Denied
    );
    assert_eq!(open.audit(), Audit::Metadata);
}

#[test]
fn the_mode_rules_denies_by_default() {
    let rules = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "cidrs": ["192.0.2.0/24"], "ports": [{"first": 443, "last": 443}]}
        ]}, "deny": []}"#,
    );
    assert_eq!(rules.judge_flow(&tcp("192.0.2.1", 443)), Verdict::Allowed);
    assert_eq!(rules.judge_flow(&tcp("192.0.2.1", 80)), Verdict::NotAllowed);
    assert_eq!(
        rules.judge_flow(&tcp("192.0.3.1", 443)),
        Verdict::NotAllowed
    );
    assert_eq!(
        rules.judge_flow(&Flow::new(FlowTransport::Udp(443), ip("192.0.2.1"))),
        Verdict::NotAllowed
    );
}

#[test]
fn an_explicit_deny_overrides_every_grant() {
    let both = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "any", "domains": ["*.example.com"]},
            {"transport": "any", "cidrs": ["0.0.0.0/0"]}
        ]}, "deny": [
            {"transport": "tcp", "domains": ["bad.example.com"]},
            {"transport": "any", "cidrs": ["192.0.2.66/32"]}
        ]}"#,
    );
    let good = name("good.example.com");
    let bad = name("bad.example.com");
    assert_eq!(
        both.judge_flow(&tcp("203.0.113.1", 443).with_verified_name(&good)),
        Verdict::Allowed
    );
    assert_eq!(
        both.judge_flow(&tcp("203.0.113.1", 443).with_verified_name(&bad)),
        Verdict::Denied
    );
    assert_eq!(both.judge_flow(&tcp("192.0.2.66", 22)), Verdict::Denied);
    assert_eq!(both.judge_flow(&tcp("192.0.2.67", 22)), Verdict::Allowed);
}

#[test]
fn a_query_passes_a_rule_with_its_domain_or_a_rule_without_domains() {
    let named = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["*.example.com"], "ports": [{"first": 443, "last": 443}]}
        ]}, "deny": []}"#,
    );
    // DNS ignores the rule's transport and ports.
    assert_eq!(
        named.judge_query(&name("api.example.com")),
        Verdict::Allowed
    );
    assert_eq!(named.judge_query(&name("example.org")), Verdict::NotAllowed);
    assert_eq!(
        named.judge_answer(&name("api.example.com"), ip("198.51.100.1")),
        Verdict::Allowed
    );

    let ranged = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "udp", "cidrs": ["198.51.100.0/24"]}
        ]}, "deny": []}"#,
    );
    assert_eq!(
        ranged.judge_query(&name("anything.example")),
        Verdict::Allowed
    );
    assert_eq!(
        ranged.judge_answer(&name("anything.example"), ip("198.51.100.1")),
        Verdict::Allowed
    );
    assert_eq!(
        ranged.judge_answer(&name("anything.example"), ip("203.0.113.1")),
        Verdict::NotAllowed
    );
}

#[test]
fn a_deny_acts_on_dns_only_where_its_transport_is_any() {
    let policy = document(
        r#"{"allow": {"mode": "unrestricted"}, "deny": [
            {"transport": "any", "domains": ["blocked.example"]},
            {"transport": "tcp", "domains": ["tcp-only.example"]},
            {"transport": "any", "cidrs": ["192.0.2.0/24"]},
            {"transport": "udp", "cidrs": ["198.51.100.0/24"]},
            {"transport": "any", "domains": ["pair.example"], "cidrs": ["203.0.113.0/24"]}
        ]}"#,
    );
    assert_eq!(
        policy.judge_query(&name("blocked.example")),
        Verdict::Denied
    );
    assert_eq!(
        policy.judge_query(&name("tcp-only.example")),
        Verdict::Allowed
    );
    // A deny with CIDRs waits for the answer's addresses.
    assert_eq!(policy.judge_query(&name("pair.example")), Verdict::Allowed);
    let any = name("any.example");
    assert_eq!(policy.judge_answer(&any, ip("192.0.2.1")), Verdict::Denied);
    assert_eq!(
        policy.judge_answer(&any, ip("198.51.100.1")),
        Verdict::Allowed
    );
    assert_eq!(
        policy.judge_answer(&any, ip("203.0.113.1")),
        Verdict::Allowed
    );
    let pair = name("pair.example");
    assert_eq!(
        policy.judge_answer(&pair, ip("203.0.113.1")),
        Verdict::Denied
    );
    assert_eq!(
        policy.judge_answer(&pair, ip("192.0.3.1")),
        Verdict::Allowed
    );
}

#[test]
fn identical_rules_occur_once_and_rules_are_sorted() {
    let duplicated = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "udp", "cidrs": ["10.0.0.0/8"]},
            {"transport": "tcp", "domains": ["B.com", "a.com"]},
            {"transport": "tcp", "domains": ["a.com", "b.com."]}
        ]}, "deny": []}"#,
    );
    let rules = duplicated.allow().rules();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].transport(), Transport::Tcp);
    assert_eq!(rules[1].transport(), Transport::Udp);
}

#[test]
fn rules_are_present_and_nonempty_exactly_for_the_mode_rules() {
    for json in [
        r#"{"allow": {"mode": "rules", "rules": []}, "deny": []}"#,
        r#"{"allow": {"mode": "rules"}, "deny": []}"#,
        r#"{"allow": {"mode": "none", "rules": [{"transport": "tcp", "cidrs": ["0.0.0.0/0"]}]}, "deny": []}"#,
        r#"{"allow": {"mode": "unrestricted", "rules": []}, "deny": []}"#,
    ] {
        assert!(
            matches!(refused(json), PolicyError::AllowRules { .. }),
            "{json}"
        );
    }
    assert!(PolicyDocument::new(Allow::Rules(vec![]), vec![], Audit::None).is_err());
}

#[test]
fn unknown_fields_and_nulls_are_refused() {
    for json in [
        r#"{"allow": {"mode": "none"}, "deny": [], "owner": "x"}"#,
        r#"{"allow": {"mode": "none", "extra": 1}, "deny": []}"#,
        r#"{"allow": {"mode": "none"}, "deny": [{"transport": "any", "cidrs": ["0.0.0.0/0"], "x": 1}]}"#,
        r#"{"allow": {"mode": "none"}, "deny": [], "audit": null}"#,
        r#"{"allow": {"mode": "none", "rules": null}, "deny": []}"#,
        r#"{"allow": {"mode": "none"}, "deny": null}"#,
        r#"{"allow": {"mode": "none"}}"#,
        r#"{"deny": []}"#,
        r#"{"allow": {"mode": "all"}, "deny": []}"#,
        r#"{"allow": {"mode": "none"}, "deny": [], "audit": "verbose"}"#,
        r#"{"allow": {"mode": "none"}, "deny": [], "allow": {"mode": "none"}}"#,
        r#"[]"#,
        r#"{"allow": {"mode": "none"}, "deny": []} trailing"#,
    ] {
        assert!(
            PolicyDocument::from_json(json.as_bytes()).is_err(),
            "{json}"
        );
    }
}

#[test]
fn an_absent_audit_is_none() {
    let quiet = document(r#"{"allow": {"mode": "none"}, "deny": []}"#);
    assert_eq!(quiet.audit(), Audit::None);
    let full = document(r#"{"allow": {"mode": "none"}, "deny": [], "audit": "full"}"#);
    assert_eq!(full.audit(), Audit::Full);
    assert!(Audit::Full > Audit::Metadata && Audit::Metadata > Audit::None);
}

fn cidr_rules(count: usize) -> String {
    let mut out = String::new();
    for index in 0..count {
        if index > 0 {
            out.push(',');
        }
        write!(
            out,
            r#"{{"transport": "tcp", "cidrs": ["10.{}.{}.0/24"]}}"#,
            index / 256,
            index % 256
        )
        .unwrap();
    }
    out
}

#[test]
fn each_rule_list_holds_at_most_1024_rules() {
    let full = format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{}]}}, "deny": [{}]}}"#,
        cidr_rules(MAX_RULES),
        cidr_rules(MAX_RULES)
    );
    let accepted = document(&full);
    assert_eq!(accepted.allow().rules().len(), MAX_RULES);
    assert_eq!(accepted.deny().len(), MAX_RULES);

    let over = format!(
        r#"{{"allow": {{"mode": "unrestricted"}}, "deny": [{}]}}"#,
        cidr_rules(MAX_RULES + 1)
    );
    assert!(matches!(
        refused(&over),
        PolicyError::TooManyRules {
            list: "deny",
            count: 1025,
            ..
        }
    ));
}

#[test]
fn a_serialized_document_over_1_mib_is_refused() {
    let padding = " ".repeat(MAX_DOCUMENT_BYTES);
    let json = format!(r#"{{"allow": {{"mode": "none"}},{padding}"deny": []}}"#);
    assert!(matches!(
        refused(&json),
        PolicyError::DocumentTooLarge { .. }
    ));
}

#[test]
fn a_normalized_document_over_1_mib_is_refused() {
    // Short IPv6 literals take 18 bytes each in the canonical form.
    let mut rules = Vec::new();
    for group in 1..=4 {
        let cidrs: Vec<String> = (0..crate::rule::MAX_CIDRS)
            .map(|index| format!(r#""{group:x}:{:x}::""#, 2 * index + 1))
            .collect();
        rules.push(format!(
            r#"{{"transport": "tcp", "cidrs": [{}]}}"#,
            cidrs.join(",")
        ));
    }
    let json = format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{}]}}, "deny": []}}"#,
        rules.join(",")
    );
    assert!(json.len() <= MAX_DOCUMENT_BYTES);
    assert!(matches!(
        refused(&json),
        PolicyError::NormalizedTooLarge { .. }
    ));
}

#[test]
fn refusals_answer_invalid_request() {
    let error = refused(r#"{"allow": {"mode": "rules", "rules": []}, "deny": []}"#);
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    );
}

#[test]
fn the_normalized_document_serializes_to_an_equal_document() {
    let original = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["API.Example.com.", "*.example.org"],
             "ports": [{"first": 443, "last": 443}, {"first": 80, "last": 80}]},
            {"transport": "udp", "cidrs": ["192.0.2.7/24", "::ffff:198.51.100.0/120"]}
        ]}, "deny": [{"transport": "any", "domains": ["x.example"]}], "audit": "full"}"#,
    );
    let json = serde_json::to_string(&original).unwrap();
    assert!(json.contains(r#""api.example.com""#), "{json}");
    assert!(json.contains(r#""198.51.100.0/24""#), "{json}");
    let again: PolicyDocument = serde_json::from_str(&json).unwrap();
    assert_eq!(again, original);
    assert!(original.has_domain_rules());
}
