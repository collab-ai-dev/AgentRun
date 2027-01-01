use std::net::IpAddr;

use agentrun_network_policy::Family;

use super::*;
use crate::nft::netlink::{Attrs, NLM_F_DUMP, split};

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// A dumped entry as the kernel frames it: the netfilter header, then attributes. The kernel
/// states the zone of one direction in that direction's tuple, and one of both beside them.
fn dumped(source: [u8; 4], zones: CtZones) -> Vec<u8> {
    let mut attrs = Attrs::new();
    attrs
        .begin(1)
        .begin(1)
        .bytes(1, &source)
        .bytes(2, &[1, 1, 1, 1])
        .end();
    attrs.begin(2).u8(1, 6).be16(2, 4_000).be16(3, 443).end();
    if zones.original != 0 {
        attrs.be16(3, zones.original);
    }
    attrs.end();
    attrs.begin(2);
    if zones.reply != 0 {
        attrs.be16(3, zones.reply);
    }
    attrs.end();
    attrs.be32(8, 0x0010_0001).be32(12, 77);
    if zones.both != 0 {
        attrs.be16(18, zones.both);
    }
    let mut payload = vec![2, 0, 0, 0];
    payload.extend_from_slice(&attrs.into_bytes());
    payload
}

#[test]
fn a_dumped_entry_parses_and_its_delete_names_it_again() {
    let zoned = CtZones {
        original: 9,
        ..CtZones::default()
    };
    let entry = parse_ct_entry(&dumped([10, 240, 0, 3], zoned)).unwrap();
    assert_eq!(entry.family, Family::V4);
    assert_eq!(entry.source, ip("10.240.0.3"));
    assert_eq!(entry.zones, zoned);
    assert_eq!(entry.mark, 0x0010_0001);
    assert_eq!(entry.id, Some(77));
    let delete = ct_delete_request(&entry, 5);
    let parsed = split(&delete).unwrap();
    assert_eq!(parsed[0].kind, (1 << 8) | IPCTNL_MSG_CT_DELETE);
    let attrs = crate::nft::netlink::attrs(&parsed[0].payload[4..]).unwrap();
    assert_eq!(attrs[0].kind, 1);
    // The zone stays in the tuple alone: named beside it too, the kernel refuses the delete.
    let tuple = crate::nft::netlink::attrs(attrs[0].value).unwrap();
    let named = crate::nft::netlink::find(&tuple, 3).unwrap();
    assert_eq!(named.be16(), Some(9));
    assert!(crate::nft::netlink::find(&attrs, 18).is_none());
    assert_eq!(
        crate::nft::netlink::find(&attrs, 12).unwrap().be32(),
        Some(77)
    );
    let both = CtZones {
        both: 11,
        ..CtZones::default()
    };
    let entry = parse_ct_entry(&dumped([10, 240, 0, 5], both)).unwrap();
    assert_eq!(entry.zones, both);
    let delete = ct_delete_request(&entry, 6);
    let parsed = split(&delete).unwrap();
    let attrs = crate::nft::netlink::attrs(&parsed[0].payload[4..]).unwrap();
    assert_eq!(
        crate::nft::netlink::find(&attrs, 18).unwrap().be16(),
        Some(11)
    );
    let unzoned = parse_ct_entry(&dumped([10, 240, 0, 5], CtZones::default())).unwrap();
    assert_eq!(unzoned.zones, CtZones::default());
    assert!(parse_ct_entry(&[7, 0, 0, 0]).is_none());
}

/// A dumped entry of `protocol` from the first of the addresses, whose answers go from the second
/// to the third.
fn answered(protocol: u8, source: &str, server: &str, own: &str) -> Option<CtEntry> {
    let bytes = |text: &str| match ip(text) {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    };
    let (family, from, to) = match ip(source) {
        IpAddr::V4(_) => (2, 1, 2),
        IpAddr::V6(_) => (10, 3, 4),
    };
    let mut attrs = Attrs::new();
    for (direction, from_address, to_address, ports) in [
        (1, source, server, (4_000, 443)),
        (2, server, own, (443, 51_000)),
    ] {
        attrs.begin(direction).begin(1);
        attrs.bytes(from, &bytes(from_address));
        attrs.bytes(to, &bytes(to_address)).end();
        attrs.begin(2).u8(1, protocol);
        attrs.be16(2, ports.0).be16(3, ports.1).end();
        if direction == 1 {
            attrs.be16(3, 9);
        }
        attrs.end();
    }
    let mut payload = vec![family, 0, 0, 0];
    payload.extend_from_slice(&attrs.into_bytes());
    parse_ct_entry(&payload)
}

#[test]
fn a_connection_that_left_from_another_address_names_the_next_namespace_s_entry() {
    for (guest, server, transit) in [
        ("169.254.0.21", "10.1.0.2", "10.240.0.3"),
        ("fd42:7362:6e62:ffff::1", "fd12::2", "fd42:7362:6e61::3"),
    ] {
        let entry = answered(6, guest, server, transit).unwrap();
        assert_eq!(entry.source, ip(guest));
        let onward = entry.onward.unwrap();
        // The entry the delete names is of a flow from the transit address, in no zone.
        let delete = ct_delete_onward(&onward, 7);
        let parsed = split(&delete).unwrap();
        assert_eq!(parsed[0].kind, (1 << 8) | IPCTNL_MSG_CT_DELETE);
        let named = parse_ct_entry(parsed[0].payload).unwrap();
        assert_eq!(
            (named.source, named.zones),
            (ip(transit), CtZones::default())
        );
        let whole = answered(6, transit, server, transit).unwrap();
        let without_zone = |tuple: &[u8]| {
            let top = attrs(tuple).unwrap();
            let parts = attrs(top[0].value).unwrap();
            let parts = parts.iter().filter(|part| part.kind != CTA_TUPLE_ZONE);
            parts
                .map(|part| (part.kind, part.value.to_vec()))
                .collect::<Vec<_>>()
        };
        let (mut named, mut whole) = (without_zone(&named.tuple), without_zone(&whole.tuple));
        // All but the guest's port, which the kernel chose again.
        for ports in [&mut named, &mut whole] {
            ports[1].1[12..14].fill(0);
        }
        assert_eq!(named, whole);
        // A flow its worker took answers the guest's own address, and a datagram is no such flow.
        assert!(answered(6, guest, server, guest).unwrap().onward.is_none());
        assert!(
            answered(17, guest, server, transit)
                .unwrap()
                .onward
                .is_none()
        );
    }
}

#[test]
fn an_entry_is_found_by_any_of_its_zones_and_never_by_none() {
    let zones = CtZones {
        original: 3,
        reply: 5,
        both: 0,
    };
    assert_eq!(zones.find(|zone| zone == 5), Some(5));
    assert_eq!(zones.find(|_| true), Some(3));
    assert_eq!(CtZones::default().find(|_| true), None);
}

#[test]
fn a_dump_is_of_one_family_or_of_both() {
    for (family, number) in [(Some(Family::V6), 10), (Some(Family::V4), 2), (None, 0)] {
        let request = ct_dump_request(family, 1);
        let parsed = split(&request).unwrap();
        assert_eq!(parsed[0].flags & NLM_F_DUMP, NLM_F_DUMP);
        assert_eq!(parsed[0].payload[0], number);
        assert_eq!(parsed[0].payload.len(), 4);
    }
}

#[test]
fn a_dumped_socket_parses_and_its_destroy_carries_its_identity() {
    let mut payload = vec![2u8, 6, 0, 0];
    let mut id = [0u8; 48];
    id[0..2].copy_from_slice(&4_097u16.to_be_bytes());
    id[2..4].copy_from_slice(&51_000u16.to_be_bytes());
    id[4..8].copy_from_slice(&[192, 0, 0, 8]);
    id[20..24].copy_from_slice(&[169, 254, 0, 21]);
    id[40..48].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    payload.extend_from_slice(&id);
    payload.extend_from_slice(&[0u8; 20]);
    let entry = parse_sock_entry(&payload).unwrap();
    assert_eq!(entry.state, 6);
    assert_eq!(entry.local, ip("192.0.0.8"));
    assert_eq!(entry.local_port, 4_097);
    assert_eq!(entry.remote, ip("169.254.0.21"));
    let destroy = sock_destroy_request(&entry, 3);
    let parsed = split(&destroy).unwrap();
    assert_eq!(parsed[0].kind, SOCK_DESTROY);
    assert_eq!(parsed[0].payload.len(), 56);
    assert_eq!(&parsed[0].payload[8..56], &id);
    assert!(parse_sock_entry(&payload[..40]).is_none());
    let dump = sock_dump_request(Family::V6, 1);
    assert_eq!(split(&dump).unwrap()[0].payload[0], 10);
}

#[test]
fn a_dump_of_a_mark_range_carries_its_condition() {
    let dump = sock_dump_request_of(Family::V4, IPPROTO_UDP, Some((0x8001_0000, 0xffff_0000)), 7);
    let parsed = split(&dump).unwrap();
    assert_eq!(parsed[0].kind, SOCK_DIAG_BY_FAMILY);
    let payload = parsed[0].payload;
    assert_eq!(payload.len(), 56 + 16);
    assert_eq!(&payload[..2], &[2, 17]);
    let mut condition = Vec::new();
    condition.extend_from_slice(&16u16.to_ne_bytes());
    condition.extend_from_slice(&1u16.to_ne_bytes());
    condition.extend_from_slice(&[10, 12]);
    condition.extend_from_slice(&16u16.to_ne_bytes());
    condition.extend_from_slice(&0x8001_0000u32.to_ne_bytes());
    condition.extend_from_slice(&0xffff_0000u32.to_ne_bytes());
    assert_eq!(&payload[56..], &condition[..]);
    // With no marks, the request is the plain dump of the protocol.
    let plain = sock_dump_request_of(Family::V4, IPPROTO_TCP, None, 7);
    assert_eq!(split(&plain).unwrap()[0].payload.len(), 56);
    assert_eq!(plain, sock_dump_request(Family::V4, 7));
    // A dumped socket carries the protocol its dump asked for.
    let mut answer = vec![2u8, 7, 0, 0];
    answer.extend_from_slice(&[0u8; 68]);
    assert_eq!(
        parse_sock_entry_of(IPPROTO_UDP, &answer).unwrap().protocol,
        IPPROTO_UDP
    );
}

#[test]
fn the_fill_of_a_table_is_asked_for_and_read() {
    let request = ct_stats_request(9);
    let parsed = split(&request).unwrap();
    assert_eq!(parsed[0].kind, (1 << 8) | 5);
    let mut attrs = Attrs::new();
    attrs.be32(1, 700).be32(2, 2_097_152);
    let mut payload = vec![0u8; 4];
    payload.extend_from_slice(&attrs.into_bytes());
    let fill = parse_ct_stats(&payload).unwrap();
    assert_eq!((fill.entries, fill.maximum), (700, 2_097_152));
    assert!(parse_ct_stats(&[0; 4]).is_none());
}

#[test]
fn the_state_of_a_tcp_connection_is_read_where_there_is_one() {
    let mut payload = dumped([10, 240, 0, 3], CtZones::default());
    assert_eq!(parse_ct_entry(&payload).unwrap().tcp_state, None);
    let mut attrs = Attrs::new();
    attrs.begin(4).begin(1).u8(1, 7).u8(2, 7).end().end();
    payload.extend_from_slice(&attrs.into_bytes());
    assert_eq!(parse_ct_entry(&payload).unwrap().tcp_state, Some(7));
}
