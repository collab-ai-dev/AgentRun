use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_api::models::{
    EgressMode, NetworkInput, NetworkInspectionProfile, NetworkPolicyAllowMode,
    NetworkPolicyDocument, NetworkPolicyReference, NetworkPolicySelection, NetworkPolicyTransport,
};
use agentrun_network_policy::{Allow, Cidr, Flow, FlowTransport, PolicyDocument};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

use super::{
    DOMAIN_NEEDS_DENY_ALL, Egress, EgressEntry, network_input, subtract, translate, wire_document,
};
use crate::wire::models::SandboxNetworkConfig;

fn network(allow: &[&str], deny: &[&str]) -> SandboxNetworkConfig {
    let list = |items: &[&str]| {
        (!items.is_empty()).then(|| items.iter().map(|s| (*s).to_owned()).collect())
    };
    SandboxNetworkConfig {
        allow_out: list(allow),
        deny_out: list(deny),
        ..SandboxNetworkConfig::new()
    }
}

fn policy(egress: Egress) -> PolicyDocument {
    match egress {
        Egress::Inline(document) => document,
        Egress::Default => panic!("expected an inline policy"),
    }
}

fn wire(egress: Egress) -> NetworkPolicyDocument {
    wire_document(&policy(egress))
}

fn cidrs(texts: &[&str]) -> Vec<Cidr> {
    texts.iter().map(|t| Cidr::parse(t).unwrap()).collect()
}

fn texts(cidrs: &[Cidr]) -> Vec<String> {
    cidrs.iter().map(ToString::to_string).collect()
}

#[test]
fn no_deny_leaves_the_default_policy() {
    assert_eq!(translate(None, None).unwrap(), Egress::Default);
    assert_eq!(translate(Some(true), None).unwrap(), Egress::Default);
    let allowed = network(&["10.0.0.0/8", "1.1.1.1"], &[]);
    assert_eq!(
        translate(Some(true), Some(&allowed)).unwrap(),
        Egress::Default
    );
}

#[test]
fn a_deny_of_all_traffic_allows_only_allow_out() {
    let config = network(
        &[
            "10.1.0.0/16",
            "10.0.0.0/16",
            "example.com",
            "*.example.org",
            "example.com",
        ],
        &["0.0.0.0/0"],
    );
    let document = wire(translate(None, Some(&config)).unwrap());
    assert_eq!(document.allow.mode, NetworkPolicyAllowMode::Rules);
    assert!(document.deny.is_empty());
    let rules = document.allow.rules.unwrap();
    assert_eq!(rules.len(), 2);
    for rule in &rules {
        assert_eq!(rule.transport, NetworkPolicyTransport::Any);
        assert!(rule.ports.is_none());
    }
    // The CIDRs aggregated, the domains sorted (exact before wildcard) and deduplicated.
    let cidr_rule = rules.iter().find(|r| r.cidrs.is_some()).unwrap();
    assert_eq!(cidr_rule.cidrs.as_deref().unwrap(), ["10.0.0.0/15"]);
    assert!(cidr_rule.domains.is_none());
    let domain_rule = rules.iter().find(|r| r.domains.is_some()).unwrap();
    assert_eq!(
        domain_rule.domains.as_deref().unwrap(),
        ["example.com", "*.example.org"]
    );
    assert!(domain_rule.cidrs.is_none());
}

#[test]
fn allow_internet_access_false_is_a_deny_of_all_traffic() {
    let closed = wire(translate(Some(false), None).unwrap());
    assert_eq!(closed.allow.mode, NetworkPolicyAllowMode::None);
    assert!(closed.allow.rules.is_none());
    assert!(closed.deny.is_empty());

    let config = network(&["example.com"], &[]);
    let document = wire(translate(Some(false), Some(&config)).unwrap());
    assert_eq!(document.allow.mode, NetworkPolicyAllowMode::Rules);

    // Both families close: no allow rule names an IPv6 range. A deny rule would win over the
    // allow list, so none is left of a range that is denied beside everything.
    let all = &["0.0.0.0/0", "10.0.0.0/8"][..];
    for (access, deny) in [(None, all), (Some(false), &all[1..])] {
        let only_v4 = network(&["10.1.0.0/16"], deny);
        let doc = policy(translate(access, Some(&only_v4)).unwrap());
        let Allow::Rules(rules) = doc.allow() else {
            panic!("expected rules");
        };
        assert_eq!(texts(rules[0].cidrs()), ["10.1.0.0/16"]);
        assert!(doc.deny().is_empty());
    }
}

#[test]
fn a_partial_deny_is_unrestricted_less_the_denied_ranges() {
    let config = network(
        &["10.1.0.0/16"],
        &["10.0.0.0/8", "192.168.1.7", "2001:db8::/32"],
    );
    let document = wire(translate(None, Some(&config)).unwrap());
    assert_eq!(document.allow.mode, NetworkPolicyAllowMode::Unrestricted);
    assert_eq!(document.deny.len(), 1);
    let deny = &document.deny[0];
    assert_eq!(deny.transport, NetworkPolicyTransport::Any);
    assert_eq!(
        deny.cidrs.as_deref().unwrap(),
        [
            "10.0.0.0/16",
            "10.2.0.0/15",
            "10.4.0.0/14",
            "10.8.0.0/13",
            "10.16.0.0/12",
            "10.32.0.0/11",
            "10.64.0.0/10",
            "10.128.0.0/9",
            "192.168.1.7/32",
            "2001:db8::/32",
        ]
    );
}

#[test]
fn a_partial_deny_wholly_allowed_again_leaves_the_default() {
    let config = network(&["10.0.0.0/8"], &["10.1.0.0/16"]);
    assert_eq!(translate(None, Some(&config)).unwrap(), Egress::Default);
}

#[test]
fn a_domain_needs_a_deny_of_all_traffic() {
    for config in [
        network(&["example.com"], &[]),
        network(&["example.com"], &["10.0.0.0/8"]),
    ] {
        let error = translate(None, Some(&config)).unwrap_err();
        let answer = error.answer();
        assert_eq!(answer.status, 400);
        assert_eq!(answer.message, DOMAIN_NEEDS_DENY_ALL);
    }
}

#[test]
fn a_deny_names_an_address_or_a_cidr_only() {
    let config = network(&[], &["example.com"]);
    let answer = translate(None, Some(&config)).unwrap_err().answer();
    assert_eq!(answer.status, 400);
    assert!(
        answer.message.contains("network.denyOut") && answer.message.contains("example.com"),
        "{}",
        answer.message
    );
}

#[test]
fn entries_are_addresses_cidrs_or_domain_patterns() {
    assert_eq!(
        EgressEntry::parse("f", "10.1.2.3").unwrap(),
        EgressEntry::Cidr(Cidr::parse("10.1.2.3/32").unwrap())
    );
    // Host bits are cleared.
    assert_eq!(
        EgressEntry::parse("f", "10.1.2.3/8").unwrap(),
        EgressEntry::Cidr(Cidr::parse("10.0.0.0/8").unwrap())
    );
    assert!(matches!(
        EgressEntry::parse("f", "2001:db8::1").unwrap(),
        EgressEntry::Cidr(_)
    ));
    assert!(matches!(
        EgressEntry::parse("f", "*.example.com").unwrap(),
        EgressEntry::Domain(_)
    ));
    assert!(
        EgressEntry::parse("f", "0.0.0.0/0")
            .unwrap()
            .is_all_traffic()
    );
    // An address of its own, and with its host bits cleared every IPv4 address.
    assert!(
        EgressEntry::parse("f", "1.2.3.4/0")
            .unwrap()
            .is_all_traffic()
    );
    for served in ["1.2.3.4", "10.1.2.3/8", "2001:db8::/32", "::1"] {
        assert!(matches!(
            EgressEntry::parse("f", served).unwrap(),
            EgressEntry::Cidr(_)
        ));
    }
    for bad in [
        "0.0.0.0",
        "0.0.0.0/1",
        "0.0.0.0/8",
        "0.0.0.0/32",
        "0.0.0.0/00",
        "::",
        "::/0",
        "::/8",
        "::/128",
        "0::0/0",
        "::ffff:0.0.0.0",
        "10.0.0.0/33",
        "1.2.3.4/x",
        "*",
        "exa mple.com",
        "-a.com",
        "a*.example.com",
        "not a host",
        "",
    ] {
        let error = EgressEntry::parse("network.allowOut", bad).unwrap_err();
        let answer = error.answer();
        assert_eq!(answer.status, 400, "{bad}");
        assert!(
            answer.message.starts_with("network.allowOut") && answer.message.contains(bad),
            "{bad}: {}",
            answer.message
        );
    }
}

#[test]
fn more_than_256_entries_in_a_list_are_refused() {
    let many: Vec<String> = (0..257)
        .map(|i| format!("10.0.{}.{}", i / 256, i % 256))
        .collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(
        translate(None, Some(&network(&refs, &[])))
            .unwrap_err()
            .answer()
            .status,
        400
    );
    assert_eq!(
        translate(None, Some(&network(&[], &refs)))
            .unwrap_err()
            .answer()
            .status,
        400
    );
    // 256 denies and allow_internet_access false count 257.
    assert!(translate(None, Some(&network(&[], &refs[..256]))).is_ok());
    assert_eq!(
        translate(Some(false), Some(&network(&[], &refs[..256])))
            .unwrap_err()
            .answer()
            .status,
        400
    );
}

#[test]
fn subtraction_leaves_the_fewest_aligned_networks() {
    assert_eq!(
        texts(&subtract(&cidrs(&["10.0.0.0/24"]), &cidrs(&["10.0.0.128/25"])).unwrap()),
        ["10.0.0.0/25"]
    );
    assert_eq!(
        texts(&subtract(&cidrs(&["10.0.0.0/24"]), &cidrs(&["10.0.0.64/26"])).unwrap()),
        ["10.0.0.0/26", "10.0.0.128/25"]
    );
    assert_eq!(
        texts(&subtract(&cidrs(&["10.0.0.0/24", "10.0.1.0/24"]), &[]).unwrap()),
        ["10.0.0.0/23"]
    );
    assert!(
        subtract(&cidrs(&["10.0.0.0/24"]), &cidrs(&["0.0.0.0/1"]))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        texts(&subtract(&cidrs(&["0.0.0.0/0"]), &cidrs(&["128.0.0.0/1"])).unwrap()),
        ["0.0.0.0/1"]
    );
    let left = |of: &str, holes: &[&str]| texts(&subtract(&cidrs(&[of]), &cidrs(holes)).unwrap());
    // Two holes in one range; one that touches the other, and one inside the other.
    let two = [
        "10.128.0.0/10",
        "10.192.0.0/13",
        "10.201.0.0/16",
        "10.202.0.0/15",
        "10.204.0.0/14",
        "10.208.0.0/12",
        "10.224.0.0/11",
    ];
    assert_eq!(left("10.0.0.0/8", &["10.0.0.0/9", "10.200.0.0/16"]), two);
    assert_eq!(
        left("10.0.0.0/8", &["10.0.0.0/10", "10.64.0.0/10"]),
        ["10.128.0.0/9"]
    );
    assert_eq!(
        left("10.0.0.0/8", &["10.1.0.0/16", "10.0.0.0/9"]),
        ["10.128.0.0/9"]
    );
    assert_eq!(
        left("2001:db8::/32", &["2001:db8::/33", "2001:db8:c000::/34"]),
        ["2001:db8:8000::/34"]
    );
    // Families never mix.
    assert_eq!(
        texts(&subtract(&cidrs(&["::/0", "10.0.0.0/8"]), &cidrs(&["10.0.0.0/8"])).unwrap()),
        ["::/0"]
    );
    assert_eq!(
        texts(&subtract(&cidrs(&["::/0"]), &cidrs(&["8000::/1"])).unwrap()),
        ["::/1"]
    );
    assert_eq!(
        texts(&subtract(&cidrs(&["255.255.255.0/24"]), &cidrs(&["255.255.255.255"])).unwrap()),
        [
            "255.255.255.0/25",
            "255.255.255.128/26",
            "255.255.255.192/27",
            "255.255.255.224/28",
            "255.255.255.240/29",
            "255.255.255.248/30",
            "255.255.255.252/31",
            "255.255.255.254/32",
        ]
    );
}

fn default_network(inspection: NetworkInspectionProfile) -> NetworkInput {
    NetworkInput::new(
        EgressMode::Native,
        1,
        inspection,
        NetworkPolicySelection::new(Vec::new()),
    )
}

#[test]
fn the_inline_policy_goes_over_the_default_network() {
    let doc = policy(translate(Some(false), Some(&network(&["example.com"], &[]))).unwrap());
    let mut default = default_network(NetworkInspectionProfile::HttpTlsSni);
    default.dns =
        serde_json::from_value(serde_json::json!({"servers": [{"address": "10.0.0.2"}]})).unwrap();
    default.policy.restrictions = vec![NetworkPolicyReference::new(
        "corp".to_owned(),
        "1".to_owned(),
    )];
    let input = network_input(default.clone(), &doc).unwrap();
    // Only the inline policy is the caller's: what the deployment restricts stays restricted.
    default.policy.inline = Some(wire_document(&doc));
    assert_eq!(input, default);
}

/// One digest is one compiled policy on a node, however many sandboxes ask for it.
#[test]
fn requests_that_mean_the_same_give_one_policy() {
    let digest = |deny: &[&str]| {
        let egress = translate(None, Some(&network(&[], deny))).unwrap();
        policy(egress).digest()
    };
    let one = digest(&["10.0.0.0/8", "192.168.0.0/16"]);
    let other = digest(&["192.168.0.0/16", "10.0.0.0/8", "192.168.0.0/16"]);
    assert_eq!(one, other);
    assert_ne!(one, digest(&["10.0.0.0/8"]));
}

#[test]
fn a_default_network_with_an_inline_policy_takes_no_restriction() {
    let doc = policy(translate(Some(false), None).unwrap());
    let mut default = default_network(NetworkInspectionProfile::HttpTlsSni);
    default.policy.inline = Some(wire_document(&doc));
    assert_eq!(
        network_input(default, &doc).unwrap_err().answer().status,
        400
    );
}

#[test]
fn packet_inspection_refuses_an_allowed_domain() {
    let with_domain =
        policy(translate(Some(false), Some(&network(&["example.com"], &[]))).unwrap());
    let error = network_input(
        default_network(NetworkInspectionProfile::Packet),
        &with_domain,
    )
    .unwrap_err();
    assert_eq!(error.answer().status, 400);
    let cidrs_only = policy(translate(Some(false), Some(&network(&["10.0.0.0/8"], &[]))).unwrap());
    assert!(
        network_input(
            default_network(NetworkInspectionProfile::Packet),
            &cidrs_only
        )
        .is_ok()
    );
}

/// A network drawn where networks overlap often: IPv4 of 10.0.0.0/6, IPv6 of fd00::/8's first
/// addresses.
fn any_cidr() -> impl Strategy<Value = Cidr> {
    prop_oneof![
        3 => (any::<u32>(), 6u8..=32).prop_map(|(bits, prefix)| {
            let address = Ipv4Addr::from(0x0800_0000 | (bits & 0x03ff_ffff));
            Cidr::new(IpAddr::V4(address), prefix).unwrap()
        }),
        1 => (any::<u16>(), 112u8..=128).prop_map(|(bits, prefix)| {
            let address = Ipv6Addr::from((0xfd00_u128 << 112) | u128::from(bits));
            Cidr::new(IpAddr::V6(address), prefix).unwrap()
        }),
    ]
}

/// The addresses at both ends of each network and beside them, and some anywhere.
fn probes(networks: &[Cidr], anywhere: &[u32]) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = anywhere
        .iter()
        .map(|bits| IpAddr::V4(Ipv4Addr::from(0x0800_0000 | (bits & 0x07ff_ffff))))
        .collect();
    out.push(IpAddr::V6(Ipv6Addr::from(0x2001_0db8_u128 << 96)));
    for network in networks {
        let host = network.family().width() - network.prefix();
        let span = 1u128
            .checked_shl(u32::from(host))
            .map_or(u128::MAX, |n| n - 1);
        match network.network() {
            IpAddr::V4(first) => {
                let first = u32::from(first);
                let last = first + u32::try_from(span).unwrap();
                for bits in [first, last, first - 1, last + 1] {
                    out.push(IpAddr::V4(Ipv4Addr::from(bits)));
                }
            }
            IpAddr::V6(first) => {
                let first = u128::from(first);
                for bits in [first, first + span, first - 1, first + span + 1] {
                    out.push(IpAddr::V6(Ipv6Addr::from(bits)));
                }
            }
        }
    }
    out
}

/// Whether one of `networks` holds `address`.
fn within(networks: &[Cidr], address: IpAddr) -> bool {
    networks.iter().any(|network| network.contains(address))
}

/// Whether `document` lets a guest reach `address`.
fn lets(document: &PolicyDocument, address: IpAddr) -> bool {
    document
        .judge_flow(&Flow::new(FlowTransport::Tcp(443), address))
        .is_allowed()
}

/// Runs `check` over 256 drawn requests, the same ones each run.
fn over_requests(
    check: impl Fn(Vec<Cidr>, Vec<Cidr>, Vec<u32>) -> Result<(), TestCaseError>,
) -> Result<(), String> {
    let rng = TestRng::deterministic_rng(RngAlgorithm::ChaCha);
    let config = Config {
        failure_persistence: None,
        ..Config::with_cases(256)
    };
    let lists = (
        prop::collection::vec(any_cidr(), 0..=5),
        prop::collection::vec(any_cidr(), 1..=5),
        prop::collection::vec(any::<u32>(), 16),
    );
    TestRunner::new_with_rng(config, rng)
        .run(&lists, |(allow, deny, anywhere)| {
            check(allow, deny, anywhere)
        })
        .map_err(|error| error.to_string())
}

/// The network configuration that lists `allow` and `deny`.
fn asks(allow: &[Cidr], deny: &[Cidr]) -> SandboxNetworkConfig {
    let list = |cidrs: &[Cidr]| (!cidrs.is_empty()).then(|| texts(cidrs));
    SandboxNetworkConfig {
        allow_out: list(allow),
        deny_out: list(deny),
        ..SandboxNetworkConfig::new()
    }
}

/// The rule in the API's own words: what `allowOut` holds is allowed, else what `denyOut` holds is
/// refused, else it is allowed. The policy says it the other way round, as a deny that wins.
#[test]
fn a_partial_deny_gives_the_verdict_of_the_two_lists() {
    over_requests(|allow, deny, anywhere| {
        let egress = translate(None, Some(&asks(&allow, &deny))).unwrap();
        for address in probes(&[allow.clone(), deny.clone()].concat(), &anywhere) {
            let expected = within(&allow, address) || !within(&deny, address);
            let actual = match &egress {
                Egress::Default => true,
                Egress::Inline(document) => lets(document, address),
            };
            prop_assert_eq!(actual, expected, "{} of {:?} {:?}", address, allow, deny);
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_deny_of_everything_gives_the_verdict_of_allow_out_over_both_families() {
    over_requests(|allow, _, anywhere| {
        let network = asks(&allow, &[]);
        let document = policy(translate(Some(false), Some(&network)).unwrap());
        for address in probes(&allow, &anywhere) {
            let actual = lets(&document, address);
            prop_assert_eq!(
                actual,
                within(&allow, address),
                "{} of {:?}",
                address,
                allow
            );
        }
        Ok(())
    })
    .unwrap();
}

/// The requests drawn above tell a translation apart that leaves out all but one allowed network.
#[test]
fn the_drawn_requests_find_a_translation_that_forgets_an_allowed_network() {
    let found = over_requests(|allow, deny, anywhere| {
        let first = allow.first().copied().into_iter().collect::<Vec<_>>();
        let closed = subtract(&deny, &first).unwrap();
        for address in probes(&[allow.clone(), deny.clone()].concat(), &anywhere) {
            let expected = within(&allow, address) || !within(&deny, address);
            prop_assert_eq!(!within(&closed, address), expected);
        }
        Ok(())
    });
    assert!(found.is_err());
}
