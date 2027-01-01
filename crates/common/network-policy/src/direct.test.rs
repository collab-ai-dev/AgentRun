use std::net::IpAddr;
use std::sync::Arc;

use super::*;
use crate::rule::Flow;
use crate::{CanonicalPolicy, Verdict};

fn policy(allow: &str, deny: &str) -> Arc<CanonicalPolicy> {
    let allow = match allow {
        "any" => r#"{"mode": "unrestricted"}"#.to_owned(),
        "none" => r#"{"mode": "none"}"#.to_owned(),
        rules => format!(r#"{{"mode": "rules", "rules": [{rules}]}}"#),
    };
    let text = format!(r#"{{"allow": {allow}, "deny": [{deny}]}}"#);
    Arc::new(CanonicalPolicy::from_json(text.as_bytes()).unwrap())
}

/// A rule of `transport` to `cidrs`, each in quotes, on the ports `ranges`.
fn rule(transport: &str, cidrs: &[&str], ranges: &[(u16, u16)]) -> String {
    let cidrs: Vec<_> = cidrs.iter().map(|cidr| format!("\"{cidr}\"")).collect();
    let ranges: Vec<_> = ranges
        .iter()
        .map(|(first, last)| format!(r#"{{"first": {first}, "last": {last}}}"#))
        .collect();
    let ports = match ranges.is_empty() {
        true => String::new(),
        false => format!(r#", "ports": [{}]"#, ranges.join(", ")),
    };
    format!(
        r#"{{"transport": "{transport}", "cidrs": [{}]{ports}}}"#,
        cidrs.join(", ")
    )
}

fn of(restrictions: &[Arc<CanonicalPolicy>]) -> Composition {
    Composition::new(restrictions.to_vec(), None, None, None).unwrap()
}

fn open() -> DenySet {
    let all = ["10.0.0.0/8", "fc00::/7"].map(|text| Cidr::parse(text).unwrap());
    DenySet::new(&all, &[], &[]).unwrap()
}

fn selectors(texts: &[&str]) -> DirectSelectors {
    let parsed = texts.iter().map(|text| text.parse().unwrap()).collect();
    DirectSelectors::new(parsed, &open(), &[]).unwrap()
}

/// Whether `composition` permits the one selector `text`.
fn permitted(composition: &Composition, text: &str) -> bool {
    let routes = composition.direct_routes(&selectors(&[text]));
    assert_eq!(routes.contains(0), !routes.is_empty());
    routes.contains(0)
}

#[test]
fn a_selector_is_a_network_with_its_ports() {
    for (text, count) in [
        ("10.20.0.0/16:443", 1),
        ("10.20.0.0/16:443,9000-9003", 5),
        ("[fd12::/48]:54-65535", 65_482),
        ("203.0.113.7/32:80", 1),
    ] {
        let selector: DirectSelector = text.parse().unwrap();
        assert_eq!(selector.to_string(), text);
        assert_eq!(selector.port_count(), count, "{text}");
    }
    // Ports are merged and sorted, and one address is a network of its own.
    let merged: DirectSelector = "203.0.113.7:9001,443,9000".parse().unwrap();
    assert_eq!(merged.to_string(), "203.0.113.7/32:443,9000-9001");
    for text in [
        "",
        "10.20.0.0/16",
        "10.20.0.0/16:",
        "10.20.0.0/16:0",
        "10.20.0.0/16:https",
        "10.20.0.0/16:443,",
        "10.20.0.0/16:9003-9000",
        "10.20.0.0/33:443",
        "fd12::/48:443",
        "[10.20.0.0/16]:443",
        "[fd12::/48]443",
        "udp:10.20.0.0/16:443",
        "10.20.0.0/16:53",
        "10.20.0.0/16:1-1024",
    ] {
        let error = text.parse::<DirectSelector>().unwrap_err();
        assert!(error.to_string().contains("selector"), "{text}: {error}");
    }
}

#[test]
fn a_node_s_list_is_bounded_and_names_nothing_a_worker_would_refuse() {
    let deny = DenySet::new(
        &["10.0.0.0/8", "fd12::/48"].map(|text| Cidr::parse(text).unwrap()),
        &[Cidr::parse("10.9.0.0/24").unwrap()],
        &[Cidr::parse("2001:db8:64::/96").unwrap()],
    )
    .unwrap();
    let own = [Cidr::parse("10.240.0.0/16").unwrap()];
    let list = |texts: &[&str]| {
        let parsed = texts.iter().map(|text| text.parse().unwrap()).collect();
        DirectSelectors::new(parsed, &deny, &own)
    };
    // Two may overlap.
    let good = ["10.1.0.0/16:443", "10.1.2.0/24:443,80", "[fd12::/64]:443"];
    assert_eq!(list(&good).unwrap().len(), 3);
    for (text, why) in [
        ("192.168.1.0/24:443", "the deny set"),
        ("10.0.0.0/8:443", "the deny set"),
        ("10.9.0.7/32:443", "the deny set"),
        ("0.0.0.0/0:443", "the deny set"),
        ("[fd13::/64]:443", "the deny set"),
        ("[2001:db8:64::/64]:443", "a NAT64 prefix"),
        ("[64:ff9b::808:0/112]:443", "a NAT64 prefix"),
        ("10.240.3.0/24:443", "pools and guest links"),
    ] {
        let error = list(&[good[0], text]).unwrap_err().to_string();
        assert!(error.contains(text) && error.contains(why), "{error}");
    }
    let many = |count: usize, ports: &str| {
        let text = |at: usize| format!("10.{}.{}.0/24:{ports}", at / 256, at % 256);
        let texts: Vec<_> = (0..count).map(text).collect();
        list(&texts.iter().map(String::as_str).collect::<Vec<_>>())
    };
    assert_eq!(many(256, "101-116").unwrap().len(), 256);
    assert!(many(257, "101").is_err());
    assert!(many(256, "101-117").is_err());
}

#[test]
fn a_policy_permits_a_selector_it_allows_whole_and_no_part_of_one() {
    let text = "10.1.0.0/16:443,9000-9003";
    let allows = |rules: &[String]| permitted(&of(&[policy(&rules.join(", "), "")]), text);
    let whole = [(443, 443), (9_000, 9_003)];
    assert!(allows(&[rule("tcp", &["10.1.0.0/16"], &whole)]));
    assert!(allows(&[rule("any", &["10.0.0.0/8"], &[])]));
    assert!(allows(&[rule(
        "tcp",
        &["10.1.0.0/17", "10.1.128.0/17"],
        &[]
    )]));
    // Two rules cover it between them, by addresses and by ports.
    assert!(allows(&[
        rule("tcp", &["10.1.0.0/17"], &whole),
        rule("tcp", &["10.1.128.0/17"], &[(1, 65_535)]),
    ]));
    assert!(allows(&[
        rule("tcp", &["10.1.0.0/16"], &[(443, 443), (9_000, 9_001)]),
        rule("tcp", &["10.0.0.0/8"], &[(9_001, 9_010)]),
    ]));
    // A part of the addresses, of the ports, or both only in turn.
    assert!(!allows(&[rule("tcp", &["10.1.0.0/17"], &[])]));
    assert!(!allows(&[rule(
        "tcp",
        &["10.1.0.0/17", "10.1.192.0/18"],
        &[]
    )]));
    assert!(!allows(&[rule("tcp", &["10.1.0.0/16"], &[(443, 443)])]));
    assert!(!allows(&[rule(
        "tcp",
        &["10.1.0.0/16"],
        &[(443, 443), (9_001, 9_003)]
    )]));
    assert!(!allows(&[
        rule("tcp", &["10.1.0.0/17"], &whole),
        rule("tcp", &["10.1.128.0/17"], &[(443, 443)]),
    ]));
    assert!(!allows(&[rule("udp", &["10.1.0.0/16"], &[])]));
    assert!(!allows(&[rule("tcp", &["fd12::/16"], &[])]));
    assert!(!permitted(&of(&[policy("none", "")]), text));
    assert!(permitted(&of(&[policy("any", "")]), text));
    assert!(permitted(&Composition::default(), text));
}

#[test]
fn one_denied_address_or_port_sends_the_whole_to_the_worker() {
    let text = "10.1.0.0/16:443,9000-9003";
    let denies = |rule: String| !permitted(&of(&[policy("any", &rule)]), text);
    assert!(denies(rule("any", &["10.1.2.3/32"], &[])));
    assert!(denies(rule("tcp", &["10.0.0.0/8"], &[(9_003, 9_100)])));
    assert!(!denies(rule(
        "tcp",
        &["10.0.0.0/8"],
        &[(444, 8_999), (9_004, 9_100)]
    )));
    assert!(!denies(rule("udp", &["10.1.2.3/32"], &[])));
    assert!(!denies(rule("any", &["10.2.0.0/16", "fd12::/48"], &[])));
}

#[test]
fn every_restriction_permits_it_and_the_grants_between_them() {
    let text = "10.1.0.0/16:443";
    let half = |cidr: &str| policy(&rule("tcp", &[cidr], &[]), "");
    let (low, high, all) = (
        half("10.1.0.0/17"),
        half("10.1.128.0/17"),
        half("10.0.0.0/8"),
    );
    assert!(permitted(&of(&[all.clone(), policy("any", "")]), text));
    assert!(!permitted(&of(&[all.clone(), low.clone()]), text));
    let granted = |grants: &[&Arc<CanonicalPolicy>], ceiling: Option<Arc<CanonicalPolicy>>| {
        let grants = grants.iter().map(|policy| Arc::clone(policy)).collect();
        let composed = Composition::new(vec![all.clone()], Some(grants), None, ceiling).unwrap();
        permitted(&composed, text)
    };
    assert!(granted(&[&low, &high], None));
    assert!(!granted(&[&low], None));
    assert!(!granted(&[], None));
    // A deny of one grant wins over the allow of another, and the ceiling bounds them all.
    let refuses = policy("none", &rule("tcp", &["10.1.7.0/24"], &[]));
    assert!(!granted(&[&all, &refuses], None));
    assert!(!granted(&[&all], Some(low.clone())));
}

#[test]
fn a_policy_that_records_flows_or_names_domains_permits_none() {
    let of_text = |text: &str| {
        of(&[Arc::new(
            CanonicalPolicy::from_json(text.as_bytes()).unwrap(),
        )])
    };
    let audited =
        of_text(r#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#);
    assert!(!permitted(&audited, "10.1.0.0/16:443"));
    let named = of_text(
        r#"{"allow": {"mode": "unrestricted"}, "deny": [{"transport": "any", "domains": ["a.example"]}]}"#,
    );
    assert!(!permitted(&named, "10.1.0.0/16:443"));
}

#[test]
fn each_selector_has_a_bit_of_its_own() {
    let texts: Vec<String> = (0..40).map(|at| format!("10.1.{at}.0/24:443")).collect();
    let list = selectors(&texts.iter().map(String::as_str).collect::<Vec<_>>());
    let every_third = (0..40).filter(|at| at % 3 == 0);
    let cidrs: Vec<String> = every_third.map(|at| format!("10.1.{at}.0/24")).collect();
    let cidrs: Vec<&str> = cidrs.iter().map(String::as_str).collect();
    let routes = of(&[policy(&rule("tcp", &cidrs, &[]), "")]).direct_routes(&list);
    for index in 0..MAX_DIRECT_SELECTORS {
        assert_eq!(
            routes.contains(index),
            index < 40 && index % 3 == 0,
            "{index}"
        );
    }
    assert_eq!(routes.words()[1], 1 << 1 | 1 << 4 | 1 << 7);
    assert!(!routes.contains(MAX_DIRECT_SELECTORS));
    let low = of(&[policy(&rule("tcp", &["10.1.0.0/19"], &[]), "")]).direct_routes(&list);
    for both in [routes.common(&low), low.common(&routes)] {
        assert!((0..40).all(|index| both.contains(index) == (index < 32 && index % 3 == 0)));
    }
}

#[test]
fn a_policy_that_is_long_to_judge_leaves_the_rest_to_the_worker() {
    // Two rules, one of the even addresses and one of the odd ones, cover the network between them.
    let every_other = |first: u32| {
        let address = |at: u32| format!("10.1.{}.{}", at / 256, at % 256);
        let addresses: Vec<String> = (0..16_384).map(|at| address(at * 2 + first)).collect();
        let addresses: Vec<&str> = addresses.iter().map(String::as_str).collect();
        rule("tcp", &addresses, &[])
    };
    let allows = of(&[policy(&[every_other(0), every_other(1)].join(", "), "")]);
    let text = ["10.1.0.0/17:1", "10.1.0.0/17:2", "10.1.0.0/17:3"];
    assert!(text.iter().all(|text| permitted(&allows, text)));
    // The steps of one list are counted together: what is judged before they are spent stands.
    let routes = allows.direct_routes(&selectors(&text));
    assert!(routes.contains(0) && !routes.contains(1) && !routes.contains(2));
}

/// The judgement of a whole selector is the one of each of its flows.
#[test]
fn a_permitted_selector_has_no_flow_that_its_policy_refuses() {
    let networks = [
        "10.1.0.0/30",
        "10.1.0.0/31",
        "10.1.0.2/31",
        "10.1.0.1/32",
        "10.1.0.3/32",
        "10.1.0.4/30",
    ];
    let ports: [&[(u16, u16)]; 4] = [&[], &[(1, 2)], &[(2, 3)], &[(3, 3)]];
    // A short sequence of its own is random enough, and the same at every run.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % below as u64) as usize
    };
    let rules = |next: &mut dyn FnMut(usize) -> usize, most: usize| -> String {
        let rules: Vec<_> = (0..next(most + 1))
            .map(|_| {
                let (one, other) = (networks[next(6)], networks[next(6)]);
                rule("tcp", &[one, other], ports[next(4)])
            })
            .collect();
        rules.join(", ")
    };
    let document = |next: &mut dyn FnMut(usize) -> usize, deny: usize| {
        let allow = rules(next, 4);
        let allow = if allow.is_empty() { "any" } else { &allow };
        policy(allow, &rules(next, deny))
    };
    let mut seen = [0usize; 2];
    for _ in 0..4_000 {
        let composition = match next(2) {
            0 => of(&[document(&mut next, 1), document(&mut next, 0)]),
            _ => {
                let grants = Some(vec![document(&mut next, 0), document(&mut next, 0)]);
                Composition::new(vec![document(&mut next, 0)], grants, None, None).unwrap()
            }
        };
        let permitted = permitted(&composition, "10.1.0.0/30:1-3");
        let every = (0..4u8).all(|host| {
            (1..=3u16).all(|port| {
                let to = IpAddr::from([10, 1, 0, host]);
                let flow = Flow::new(FlowTransport::Tcp(port), to);
                composition.judge_flow(&flow) == Verdict::Allowed
            })
        });
        assert_eq!(permitted, every, "{composition:?}");
        seen[usize::from(permitted)] += 1;
    }
    assert!(seen.iter().all(|count| *count > 200), "{seen:?}");
}
