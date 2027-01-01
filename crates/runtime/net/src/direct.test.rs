use std::sync::Arc;

use agentrun_network_policy::{CanonicalPolicy, Composition, DenySet, DirectSelector};

use super::*;

fn selectors(texts: &[String]) -> DirectSelectors {
    let parsed = texts.iter().map(|text| text.parse().unwrap()).collect();
    let open = [Cidr::parse("10.0.0.0/8").unwrap()];
    let deny = DenySet::new(&open, &[], &[]).unwrap();
    DirectSelectors::new(parsed, &deny, &[]).unwrap()
}

fn lines(rules: &[(&'static str, Rule)], chain: &str) -> Vec<String> {
    let of = rules.iter().filter(|(its, _)| *its == chain);
    of.map(|(_, rule)| rule.text.clone()).collect()
}

#[test]
fn each_selector_is_one_rule_that_asks_for_its_own_bit() {
    let texts: Vec<String> = (0..40).map(|at| format!("10.1.{at}.0/24:443")).collect();
    let list = selectors(&texts);
    assert_eq!(words(&list), ["direct_0", "direct_1"]);
    assert!(words(&selectors(&[])).is_empty());
    let rules = hub_rules(&list, Some(7));
    let direct = lines(&rules, DIRECT);
    assert_eq!(direct.len(), 40);
    assert_eq!(
        direct[1],
        "meta nfproto ipv4 ip daddr 10.1.1.0/24 meta l4proto tcp th dport 443 meta mark map @direct_0 & 0x00000002 != 0x00000000 goto direct_flow"
    );
    assert!(direct[39].contains("10.1.39.0/24"), "{}", direct[39]);
    assert!(
        direct[39].contains("@direct_1 & 0x00000080 "),
        "{}",
        direct[39]
    );
    assert_eq!(
        lines(&rules, ADMITTED),
        [
            "ct state new oifname \"hup\" add @direct_open { meta mark ct count over 7 } update @refused { iifname } counter name \"refused_direct\" drop",
            "accept",
        ]
    );
    assert_eq!(lines(&hub_rules(&list, None), ADMITTED), ["accept"]);
}

#[test]
fn a_generation_has_the_words_its_policy_gives_it() {
    let texts: Vec<String> = (0..40).map(|at| format!("10.1.{at}.0/24:443")).collect();
    let list = selectors(&texts);
    let text = r#"{"allow": {"mode": "rules", "rules": [
        {"transport": "tcp", "cidrs": ["10.1.1.0/24", "10.1.33.0/24", "10.1.34.0/24"]}
    ]}, "deny": []}"#;
    let policy = Arc::new(CanonicalPolicy::from_json(text.as_bytes()).unwrap());
    let composition = Composition::new(vec![policy], None, None, None).unwrap();
    let routes = composition.direct_routes(&list);
    let words: Vec<_> = permissions(&list, &routes).collect();
    assert_eq!(words, [("direct_0", 2), ("direct_1", 6)]);
}

#[test]
fn ports_are_one_match_of_ranges() {
    let list = selectors(&["10.1.0.0/16:443,9000-9003,65000-65535".to_owned()]);
    let only: &DirectSelector = list.iter().next().unwrap();
    let rule = to_selector(only).build();
    assert_eq!(
        rule.text,
        "meta nfproto ipv4 ip daddr 10.1.0.0/16 meta l4proto tcp th dport { 443, 9000-9003, 65000-65535 }"
    );
}

#[test]
fn the_host_forwards_a_transit_address_to_a_selector_and_answers_back() {
    let list = selectors(&["10.1.0.0/16:443".to_owned()]);
    let pools = ["10.240.0.0/16", "fd42:7362:6e61::/48"].map(|text| Cidr::parse(text).unwrap());
    let rules = host_rules(&list, "up*", &pools);
    assert_eq!(
        lines(&rules, "forward"),
        [
            "iifname \"up*\" jump direct",
            "oifname \"up*\" ct direction reply ct state established,related accept",
            "oifname \"up*\" drop",
        ]
    );
    let direct = lines(&rules, DIRECT);
    assert_eq!(direct.len(), 5, "{direct:#?}");
    assert!(direct[0].contains("10.240.0.0/16") && direct[0].ends_with("drop"));
    assert!(direct[1].contains("fd42:7362:6e61::/48") && direct[1].ends_with("drop"));
    assert_eq!(
        direct[2..],
        [
            "ct state established accept",
            "meta nfproto ipv4 ip daddr 10.1.0.0/16 meta l4proto tcp th dport 443 accept",
            "drop",
        ]
    );
    let leaves = lines(&rules, LEAVES);
    assert_eq!(leaves.len(), 2);
    for (rule, pool) in leaves.iter().zip(pools) {
        assert!(rule.starts_with("oifname != \"up*\" "), "{rule}");
        assert!(rule.contains(&pool.to_string()), "{rule}");
        assert!(rule.ends_with("masquerade fully-random"), "{rule}");
    }
}
