use super::*;

const UPLINK: u32 = 7;
const ETH0: u32 = 2;
const CNI0: u32 = 3;
const GONE: u32 = 9;

fn cidr(text: &str) -> Cidr {
    Cidr::parse(text).unwrap()
}

fn pools() -> Vec<Cidr> {
    vec![cidr("10.240.0.0/16"), cidr("fd42:7362:6e61::/48")]
}

fn name_of(link: u32) -> Option<String> {
    match link {
        UPLINK => Some("av1c00000000000".to_owned()),
        ETH0 => Some("eth0".to_owned()),
        CNI0 => Some("cni0".to_owned()),
        _ => None,
    }
}

fn route(destination: &str, links: &[u32]) -> HostRoute {
    HostRoute {
        destination: cidr(destination),
        table: RT_TABLE_MAIN,
        kind: 1,
        protocol: RTPROT_BOOT,
        links: links.to_vec(),
    }
}

fn judged(routes: &[HostRoute], uplink: Option<u32>) -> RoutesBeside {
    judge_routes(routes, &pools(), uplink, name_of)
}

#[test]
fn a_route_beside_the_pools_is_no_conflict() {
    let beside = judged(
        &[
            route("169.254.0.0/16", &[ETH0]),
            route("10.239.255.0/24", &[ETH0]),
            route("fd42:7362:6e62::/48", &[ETH0]),
            // The link went while the routes were read, and this route with it.
            route("10.240.8.0/24", &[GONE]),
        ],
        None,
    );
    assert_eq!(beside, RoutesBeside::default());
}

#[test]
fn a_route_of_anyone_else_s_inside_a_pool_or_around_one_is_named() {
    let mut in_a_table = route("10.240.4.0/24", &[ETH0]);
    in_a_table.table = 100;
    let mut dropping = route("10.240.9.0/24", &[]);
    dropping.kind = 6;
    let beside = judged(
        &[
            route("10.0.0.0/8", &[ETH0]),
            route("10.240.3.0/24", &[CNI0]),
            in_a_table,
            dropping,
            // One next hop is the node's, the other is not.
            route("10.240.5.0/24", &[UPLINK, CNI0]),
            route("fd42:7362:6e61:1::/64", &[CNI0]),
        ],
        Some(UPLINK),
    );
    assert_eq!(
        beside.conflicts,
        [
            "10.0.0.0/8 by eth0",
            "10.240.3.0/24 by cni0",
            "10.240.4.0/24 by eth0 in table 100",
            "10.240.9.0/24 with no link (type 6)",
            "10.240.5.0/24 by av1c00000000000 and cni0",
            "fd42:7362:6e61:1::/64 by cni0",
        ]
    );
    // Another node's uplink is a link like any other.
    let other = judged(&[route("10.240.0.0/16", &[UPLINK])], None);
    assert_eq!(other.conflicts, ["10.240.0.0/16 by av1c00000000000"]);
    let hub = std::collections::BTreeSet::from(["arhub-1c0".to_owned()]);
    assert_eq!((beside.hubs, other.hubs), (hub.clone(), hub));
}

#[test]
fn the_node_s_own_routes_stay_but_for_those_of_an_earlier_pool() {
    let mut connected = route("10.240.0.0/31", &[UPLINK]);
    connected.protocol = 2;
    let earlier = route("10.200.0.0/16", &[UPLINK]);
    let beside = judged(
        &[
            route("10.240.0.0/16", &[UPLINK]),
            connected,
            earlier.clone(),
        ],
        Some(UPLINK),
    );
    assert_eq!(beside.conflicts, Vec::<String>::new());
    assert_eq!(beside.stale, [earlier]);
}

#[test]
fn what_an_earlier_configuration_left_on_the_node_s_links_is_told_from_the_rest() {
    const STEERED: u32 = 8;
    let own = [(UPLINK, "uplink0"), (STEERED, "steer0")];
    let held = |index, address: &str, prefix| LinkAddress {
        index,
        address: address.parse().unwrap(),
        prefix,
    };
    let planned = [PlannedAddress {
        link: "uplink0".to_owned(),
        address: "10.240.0.1".parse().unwrap(),
        prefix: 31,
        no_dad: false,
    }];
    let old = held(UPLINK, "10.99.0.1", 31);
    let old_v6 = held(UPLINK, "fd00:99::2", 126);
    // Planned for another link.
    let misplaced = held(STEERED, "10.240.0.1", 31);
    let found = [
        held(UPLINK, "10.240.0.1", 31),
        old,
        old_v6,
        misplaced,
        held(UPLINK, "fe80::1", 64),
        held(ETH0, "10.99.0.7", 24),
    ];
    assert_eq!(
        earlier_addresses(&found, &own, &planned),
        [old, old_v6, misplaced]
    );

    let planned = [PlannedRoute {
        link: "steer0".to_owned(),
        destination: Some(("10.240.0.0".parse().unwrap(), 16)),
        target: crate::plan::RouteTarget::Device,
    }];
    let mut connected = route("10.240.0.0/31", &[UPLINK]);
    connected.protocol = 2;
    let found = [
        route("10.240.0.0/16", &[STEERED]),
        route("10.99.0.0/16", &[STEERED]),
        connected,
        route("10.98.0.0/16", &[ETH0]),
        route("10.97.0.0/16", &[STEERED, ETH0]),
    ];
    assert_eq!(earlier_routes(&found, &own, &planned), [found[1].clone()]);
}

#[test]
fn a_dumped_address_is_read_and_deleted_as_it_was_read() {
    let local = LinkAddress {
        index: UPLINK,
        address: "10.99.0.1".parse().unwrap(),
        prefix: 31,
    };
    let mut dumped = vec![AF_INET, 31, 0x80, 0];
    dumped.extend_from_slice(&UPLINK.to_ne_bytes());
    // The other end's comes first.
    put(&mut dumped, IFA_ADDRESS, &[10, 99, 0, 0]);
    put(&mut dumped, IFA_LOCAL, &[10, 99, 0, 1]);
    assert_eq!(parse_address(&dumped), Some(local));
    assert_eq!(parse_address(&dumped[..6]), None);

    for held in [
        local,
        LinkAddress {
            index: UPLINK,
            address: "fd00:99::2".parse().unwrap(),
            prefix: 126,
        },
    ] {
        let bytes = DeleteAddress(held).encode(4).unwrap();
        assert_eq!(bytes[4..6], RTM_DELADDR.to_ne_bytes());
        assert_eq!(parse_address(&bytes[16..]), Some(held));
    }
    let asked = address_dump_request(Family::V6, 3);
    assert_eq!(asked[4..6], RTM_GETADDR.to_ne_bytes());
    assert_eq!(asked[16], AF_INET6);
}

/// A dump's message for a route, as the kernel lays it out.
fn dumped(header: [u8; 8], flags: u32, attributes: &[(u16, &[u8])]) -> Vec<u8> {
    let mut bytes = header.to_vec();
    bytes.extend_from_slice(&flags.to_ne_bytes());
    for (kind, value) in attributes {
        put(&mut bytes, *kind, value);
    }
    bytes
}

#[test]
fn a_dumped_route_is_read_with_each_of_its_next_hops() {
    let plain = dumped(
        [AF_INET, 24, 0, 0, 0, 2, 253, 1],
        0,
        &[
            (RTA_TABLE, &300u32.to_ne_bytes()),
            (RTA_DST, &[10, 240, 3, 0]),
            (RTA_OIF, &CNI0.to_ne_bytes()),
        ],
    );
    let read = parse_route(&plain).unwrap();
    assert_eq!(read.destination, cidr("10.240.3.0/24"));
    assert_eq!((read.table, read.kind, read.protocol), (300, 1, 2));
    assert_eq!(read.links, [CNI0]);

    let mut hops = Vec::new();
    for link in [ETH0, CNI0] {
        // An `rtnexthop` with a gateway behind it.
        hops.extend_from_slice(&16u16.to_ne_bytes());
        hops.extend_from_slice(&[0, 0]);
        hops.extend_from_slice(&link.to_ne_bytes());
        put(&mut hops, 5, &[10, 0, 0, 1]);
    }
    let many = dumped(
        [AF_INET, 16, 0, 0, 254, 3, 0, 1],
        0,
        &[(RTA_DST, &[10, 240, 0, 0]), (RTA_MULTIPATH, &hops)],
    );
    assert_eq!(parse_route(&many).unwrap().links, [ETH0, CNI0]);

    // A default route and a kept copy are no route to judge.
    let default = dumped([AF_INET6, 0, 0, 0, 254, 3, 0, 1], 0, &[]);
    assert_eq!(parse_route(&default), None);
    let copy = dumped(
        [AF_INET6, 128, 0, 0, 254, 3, 0, 1],
        RTM_F_CLONED,
        &[(RTA_DST, &[0xfd; 16])],
    );
    assert_eq!(parse_route(&copy), None);
    assert_eq!(parse_route(&plain[..6]), None);
}

#[test]
fn a_deletion_names_the_link_the_destination_and_the_table() {
    let bytes = DeleteRoute {
        index: UPLINK,
        destination: cidr("10.200.0.0/16"),
        table: RT_TABLE_MAIN,
    }
    .encode(5)
    .unwrap();
    assert_eq!(bytes.len(), 16 + RTMSG + 3 * 8);
    assert_eq!(bytes[..4], (bytes.len() as u32).to_ne_bytes());
    assert_eq!(bytes[4..6], RTM_DELROUTE.to_ne_bytes());
    let read = parse_route(&bytes[16..]).unwrap();
    assert_eq!(read.destination, cidr("10.200.0.0/16"));
    assert_eq!((read.table, read.links), (RT_TABLE_MAIN, vec![UPLINK]));
    let asked = route_dump_request(Family::V6, 3);
    assert_eq!(asked[4..6], RTM_GETROUTE.to_ne_bytes());
    assert_eq!(asked[6..8], (NLM_F_DUMP | NLM_F_REQUEST).to_ne_bytes());
    assert_eq!(asked[16], AF_INET6);
}
