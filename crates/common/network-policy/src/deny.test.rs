use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::*;

fn cidr(text: &str) -> Cidr {
    Cidr::parse(text).unwrap()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn the_default_set_holds_the_node_private_and_multicast_ranges() {
    let set = DenySet::new(&[], &[]).unwrap();
    for denied in [
        "0.1.2.3",
        "127.0.0.1",
        "169.254.169.254",
        "10.1.2.3",
        "100.64.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "224.0.0.1",
        "239.255.255.255",
        "255.255.255.255",
        "::",
        "::1",
        "fe80::1",
        "fd00::1",
        "ff02::1",
        "::ffff:127.0.0.1",
    ] {
        assert!(set.contains(ip(denied)), "{denied}");
    }
    for open in [
        "1.1.1.1",
        "172.32.0.1",
        "100.128.0.1",
        "2001:db8::1",
        "203.0.113.9",
    ] {
        assert!(!set.contains(ip(open)), "{open}");
    }
    let networks = set.networks();
    assert!(networks.contains(&cidr("224.0.0.0/4")));
    assert!(networks.contains(&cidr("fc00::/7")));
}

#[test]
fn the_allow_list_opens_private_parts_and_the_deny_list_wins() {
    let set = DenySet::new(
        &[cidr("10.20.0.0/16"), cidr("fd00:1::/32")],
        &[cidr("10.20.30.0/24"), cidr("203.0.113.0/24")],
    )
    .unwrap();
    assert!(!set.contains(ip("10.20.1.1")));
    assert!(set.contains(ip("10.20.30.1")));
    assert!(set.contains(ip("10.19.255.255")));
    assert!(set.contains(ip("10.21.0.0")));
    assert!(!set.contains(ip("fd00:1::5")));
    assert!(set.contains(ip("203.0.113.200")));
    // The ranges stay merged and disjoint.
    let ranges = set.ranges();
    for pair in ranges.windows(2) {
        assert!(pair[0].family != pair[1].family || pair[0].last + 1 < pair[1].first);
    }
    assert!(DenySet::new(&[cidr("8.8.8.0/24")], &[]).is_err());
    assert!(DenySet::new(&[cidr("10.0.0.0/7")], &[]).is_err());
}

#[test]
fn the_digest_changes_with_the_set() {
    let a = DenySet::new(&[], &[]).unwrap();
    let b = DenySet::new(&[], &[cidr("203.0.113.0/24")]).unwrap();
    assert_eq!(a.digest(), DenySet::new(&[], &[]).unwrap().digest());
    assert_ne!(a.digest(), b.digest());
}

#[test]
fn a_list_parses_with_comments_and_refuses_garbage() {
    let list = parse_list("# header\n10.1.0.0/16  # lab\n\n2001:db8::1\n").unwrap();
    assert_eq!(list, vec![cidr("10.1.0.0/16"), cidr("2001:db8::1/128")]);
    assert!(parse_list("10.0.0.0/33").is_err());
    assert!(parse_list("example.com").is_err());
}

#[test]
fn ranges_split_into_the_fewest_networks() {
    let range = AddressRange {
        family: Family::V4,
        first: u128::from(u32::from(Ipv4Addr::new(10, 0, 0, 1))),
        last: u128::from(u32::from(Ipv4Addr::new(10, 0, 0, 6))),
    };
    let networks: Vec<String> = range.networks().iter().map(ToString::to_string).collect();
    assert_eq!(
        networks,
        vec!["10.0.0.1/32", "10.0.0.2/31", "10.0.0.4/31", "10.0.0.6/32"]
    );
    let all = AddressRange::of(cidr("::/0"));
    assert_eq!(all.networks(), vec![cidr("::/0")]);
}

#[test]
fn nat64_prefixes_embed_ipv4_addresses() {
    let v4 = Ipv4Addr::new(192, 0, 2, 33);
    for (prefix, embedded) in [
        ("2001:db8::/32", "2001:db8:c000:221::"),
        ("2001:db8:100::/40", "2001:db8:1c0:2:21::"),
        ("2001:db8:122::/48", "2001:db8:122:c000:2:2100::"),
        ("2001:db8:122:300::/56", "2001:db8:122:3c0:0:221::"),
        ("2001:db8:122:344::/64", "2001:db8:122:344:c0:2:2100:0"),
        ("64:ff9b::/96", "64:ff9b::c000:221"),
    ] {
        let prefix = Nat64Prefix::new(cidr(prefix)).unwrap();
        let address: Ipv6Addr = embedded.parse().unwrap();
        assert_eq!(prefix.embedded(address), Some(v4), "{prefix:?}");
    }
    let well_known = Nat64Prefix::new(cidr("64:ff9b::/96")).unwrap();
    assert_eq!(well_known.embedded("2001:db8::1".parse().unwrap()), None);
    assert!(Nat64Prefix::new(cidr("64:ff9b::/80")).is_err());
    assert!(Nat64Prefix::new(cidr("10.0.0.0/8")).is_err());
    assert!(Nat64Prefix::list(&[cidr("64:ff9b::/96"), cidr("64:ff9b::/64")]).is_err());
    assert_eq!(
        Nat64Prefix::list(&[cidr("64:ff9b::/96"), cidr("2001:db8::/32")])
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_destination_is_unmapped_and_names_its_embedded_address() {
    let nat64 = [Nat64Prefix::new(cidr("64:ff9b::/96")).unwrap()];
    let mapped = Destination::of(ip("::ffff:10.0.0.1"), &nat64);
    assert_eq!(mapped.address, ip("10.0.0.1"));
    assert_eq!(mapped.embedded, None);
    let translated = Destination::of(ip("64:ff9b::7f00:1"), &nat64);
    assert_eq!(translated.embedded, Some(Ipv4Addr::LOCALHOST));
    assert_eq!(translated.addresses().count(), 2);
}

#[test]
fn a_destination_is_denied_by_either_address_it_names() {
    let set = DenySet::new(&[], &[cidr("203.0.113.0/24")]).unwrap();
    let nat64 = [Nat64Prefix::new(cidr(Nat64Prefix::WELL_KNOWN)).unwrap()];
    assert!(set.denies(&Destination::of(ip("203.0.113.9"), &nat64)));
    assert!(set.denies(&Destination::of(ip("::ffff:203.0.113.9"), &nat64)));
    assert!(set.denies(&Destination::of(ip("64:ff9b::cb00:7109"), &nat64)));
    assert!(!set.denies(&Destination::of(ip("64:ff9b::cb00:7109"), &[])));
    assert!(!set.denies(&Destination::of(ip("192.0.2.1"), &nat64)));
}
