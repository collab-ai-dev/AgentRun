use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::*;

fn cidr(text: &str) -> Cidr {
    Cidr::parse(text).unwrap()
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn texts(cidrs: &[Cidr]) -> Vec<String> {
    cidrs.iter().map(Cidr::to_string).collect()
}

#[test]
fn host_bits_are_cleared() {
    assert_eq!(cidr("192.0.2.7/24").to_string(), "192.0.2.0/24");
    assert_eq!(cidr("10.1.2.3/0").to_string(), "0.0.0.0/0");
    assert_eq!(cidr("2001:db8::1/32").to_string(), "2001:db8::/32");
    assert_eq!(cidr("::1/0").to_string(), "::/0");
}

#[test]
fn a_bare_address_is_a_network_of_one_address() {
    assert_eq!(cidr("192.0.2.7").to_string(), "192.0.2.7/32");
    assert_eq!(cidr("2001:db8::1").to_string(), "2001:db8::1/128");
}

#[test]
fn an_ipv4_mapped_network_is_unmapped() {
    let unmapped = cidr("::ffff:198.51.100.0/120");
    assert_eq!(unmapped.family(), Family::V4);
    assert_eq!(unmapped.to_string(), "198.51.100.0/24");
    assert_eq!(cidr("::ffff:10.0.0.1").to_string(), "10.0.0.1/32");
    assert_eq!(cidr("::ffff:0:0/96").to_string(), "0.0.0.0/0");
    assert!(Cidr::parse("::ffff:0:0/95").is_err());
    assert!(Cidr::parse("::ffff:10.0.0.0/80").is_err());
    // A network that merely covers the mapped range stays IPv6.
    assert_eq!(cidr("::/80").family(), Family::V6);
}

#[test]
fn malformed_networks_are_refused() {
    for text in [
        "10.0.0.0/33",
        "::/129",
        "10.0.0.0/",
        "10.0.0.0/-1",
        "10.0.0.0/+8",
        "10.0.0.0/8/8",
        "10.0.0.0/0x8",
        "10.0.0.0/0008",
        "10.0.0.256/8",
        "10.0.0/8",
        "fe80::1%eth0/64",
        "",
        "example.com/8",
        " 10.0.0.0/8",
    ] {
        assert!(Cidr::parse(text).is_err(), "{text:?}");
    }
    assert!(Cidr::new(ip("10.0.0.0"), 33).is_err());
    assert!(Cidr::new(ip("::"), 129).is_err());
}

#[test]
fn networks_order_by_family_address_then_prefix() {
    let mut cidrs = vec![
        cidr("::/0"),
        cidr("10.0.0.0/16"),
        cidr("10.0.0.0/8"),
        cidr("9.0.0.0/8"),
    ];
    cidrs.sort();
    assert_eq!(
        texts(&cidrs),
        ["9.0.0.0/8", "10.0.0.0/8", "10.0.0.0/16", "::/0"]
    );
}

#[test]
fn covered_and_adjacent_ranges_merge() {
    let merged = aggregate(&[
        cidr("192.0.3.0/24"),
        cidr("192.0.2.7/24"),
        cidr("192.0.2.128/25"),
        cidr("10.0.0.0/8"),
        cidr("10.0.0.0/8"),
        cidr("2001:db8::/33"),
        cidr("2001:db8:8000::/33"),
    ]);
    assert_eq!(
        texts(&merged),
        ["10.0.0.0/8", "192.0.2.0/23", "2001:db8::/32"]
    );
}

#[test]
fn an_unaligned_union_splits_into_the_fewest_blocks() {
    let merged = aggregate(&[
        cidr("10.0.1.0/24"),
        cidr("10.0.2.0/24"),
        cidr("10.0.3.0/24"),
        cidr("10.0.4.0/24"),
    ]);
    assert_eq!(
        texts(&merged),
        ["10.0.1.0/24", "10.0.2.0/23", "10.0.4.0/24"]
    );
}

#[test]
fn the_whole_space_aggregates_to_prefix_zero() {
    assert_eq!(
        texts(&aggregate(&[cidr("128.0.0.0/1"), cidr("0.0.0.0/1")])),
        ["0.0.0.0/0"]
    );
    assert_eq!(
        texts(&aggregate(&[cidr("8000::/1"), cidr("::/1")])),
        ["::/0"]
    );
    assert_eq!(
        texts(&aggregate(&[
            cidr("255.255.255.255/32"),
            cidr("255.255.255.254/32")
        ])),
        ["255.255.255.254/31"]
    );
    assert_eq!(
        texts(&aggregate(&[cidr(
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"
        )])),
        ["ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128"]
    );
}

#[test]
fn contains_judges_the_canonical_address() {
    let network = cidr("198.51.100.0/24");
    assert!(network.contains(ip("198.51.100.5")));
    assert!(network.contains(ip("::ffff:198.51.100.5")));
    assert!(!network.contains(ip("198.51.101.0")));
    // A mapped address is IPv4: an IPv6 network never holds it.
    assert!(!cidr("::/0").contains(ip("::ffff:198.51.100.5")));
    assert!(cidr("::/0").contains(ip("2001:db8::1")));
    assert!(!cidr("0.0.0.0/0").contains(ip("2001:db8::1")));
    assert_eq!(
        canonical_address(ip("::ffff:10.0.0.1")),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))
    );
    assert_eq!(
        canonical_address(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    );
}

/// A small deterministic generator, so the property below is reproducible.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 16
    }
}

#[test]
fn aggregation_keeps_the_union_and_leaves_no_mergeable_pair() {
    let mut random = Lcg(7);
    for _ in 0..200 {
        let count = 1 + random.next() % 12;
        let inputs: Vec<Cidr> = (0..count)
            .map(|_| {
                // Addresses in a small space, so ranges touch and overlap often.
                let address = Ipv4Addr::from(0x0a00_0000 | (random.next() as u32 & 0xff));
                let prefix = 24 + (random.next() % 9) as u8;
                Cidr::new(IpAddr::V4(address), prefix).unwrap()
            })
            .collect();
        let merged = aggregate(&inputs);
        for pair in merged.windows(2) {
            assert!(pair[0] < pair[1]);
            assert!(pair[0].last() < pair[1].bits, "overlap in {merged:?}");
            let buddies = pair[0].prefix == pair[1].prefix
                && pair[0].prefix > 0
                && pair[0].bits ^ pair[1].bits == 1 << (32 - u32::from(pair[0].prefix))
                && pair[0].bits & (1 << (32 - u32::from(pair[0].prefix))) == 0;
            assert!(!buddies, "mergeable pair in {merged:?} from {inputs:?}");
        }
        for low in 0u32..=0x1ff {
            let address = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 | low));
            let before = inputs.iter().any(|cidr| cidr.contains(address));
            assert_eq!(
                contains_any(&merged, address),
                before,
                "{address} in {inputs:?}"
            );
        }
    }
}
