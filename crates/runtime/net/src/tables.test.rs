use super::*;
use crate::nft::netlink::Attrs;

/// The payload of an answer: the netfilter header and its attributes.
fn payload(family: u8, fill: impl FnOnce(&mut Attrs)) -> Vec<u8> {
    let mut attrs = Attrs::new();
    fill(&mut attrs);
    let mut out = vec![family, 0, 0, 0];
    out.extend(attrs.into_bytes());
    out
}

#[test]
fn a_table_is_read_with_its_comment() {
    let table = |noted: &[u8]| {
        payload(NFPROTO_INET, |attrs| {
            attrs.strz(NFTA_TABLE_NAME, "ar_marks_node2");
            if !noted.is_empty() {
                attrs.bytes(NFTA_TABLE_USERDATA, noted);
            }
        })
    };
    let name = "ar_marks_node2".to_owned();
    assert_eq!(parse_table(&table(b"")), Some((name.clone(), None)));
    let commented = parse_table(&table(b"\x00\x03v1\x00"));
    assert_eq!(commented, Some((name.clone(), Some("v1".to_owned()))));
    // Another note stands before it; one that is cut short is none.
    let second = parse_table(&table(b"\x07\x01x\x00\x03v1\x00"));
    assert_eq!(second, Some((name.clone(), Some("v1".to_owned()))));
    assert_eq!(parse_table(&table(b"\x00\x09v1\x00")), Some((name, None)));
    assert_eq!(parse_table(&payload(NFPROTO_INET, |_| ())), None);
    assert_eq!(parse_table(&[1]), None);
}

fn chain(family: u8, hook: Option<u32>, policy: Option<u32>) -> Vec<u8> {
    payload(family, |attrs| {
        attrs.strz(NFTA_CHAIN_TABLE, "filter");
        attrs.strz(NFTA_CHAIN_NAME, "FORWARD");
        if let Some(hook) = hook {
            attrs.begin(NFTA_CHAIN_HOOK);
            attrs.be32(NFTA_HOOK_HOOKNUM, hook);
            attrs.end();
        }
        if let Some(policy) = policy {
            attrs.be32(NFTA_CHAIN_POLICY, policy);
        }
    })
}

#[test]
fn only_a_chain_that_drops_what_is_forwarded_counts() {
    let dropping = |family, hook, policy| parse_dropping_chain(&chain(family, hook, policy));
    let found = dropping(NFPROTO_IPV4, Some(HOOK_FORWARD), Some(POLICY_DROP)).unwrap();
    assert_eq!(found.to_string(), "ip filter/FORWARD");
    let six = dropping(NFPROTO_IPV6, Some(HOOK_FORWARD), Some(POLICY_DROP)).unwrap();
    assert_eq!(six.to_string(), "ip6 filter/FORWARD");
    assert_eq!(dropping(NFPROTO_IPV4, Some(HOOK_FORWARD), Some(1)), None);
    assert_eq!(dropping(NFPROTO_IPV4, Some(1), Some(POLICY_DROP)), None);
    // A chain that others jump to has neither hook nor policy, and a bridge sees no guest.
    assert_eq!(dropping(NFPROTO_IPV4, None, None), None);
    assert_eq!(dropping(7, Some(HOOK_FORWARD), Some(POLICY_DROP)), None);
}

#[test]
fn a_rule_names_the_uplink_only_whole_and_only_in_the_chain_s_table() {
    let of = parse_dropping_chain(&chain(NFPROTO_IPV4, Some(HOOK_FORWARD), Some(POLICY_DROP)));
    let of = of.unwrap();
    let rule = |table: &str, link: &str| {
        payload(NFPROTO_IPV4, |attrs| {
            attrs.strz(NFTA_RULE_TABLE, table);
            let mut name = link.as_bytes().to_vec();
            name.resize(16, 0);
            attrs.begin(4);
            attrs.bytes(1, &name);
            attrs.end();
        })
    };
    let uplink = "ava1b0000000000";
    assert!(rule_names(&rule("filter", uplink), &of, uplink));
    assert!(!rule_names(&rule("nat", uplink), &of, uplink));
    assert!(!rule_names(&rule("filter", "docker0"), &of, uplink));
    assert!(!rule_names(&rule("filter", "ava1b"), &of, uplink));
}
