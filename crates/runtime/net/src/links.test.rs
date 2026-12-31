use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use agentrun_rtnl::Request;

use super::*;
use crate::names::IfName;

/// The attributes after a message's family header of `header` bytes, as (type, value).
fn attributes(message: &[u8], header: usize) -> Vec<(u16, Vec<u8>)> {
    let length = u32::from_ne_bytes(message[0..4].try_into().unwrap()) as usize;
    assert_eq!(length, message.len());
    crate::nft::netlink::attrs(&message[16 + header..])
        .unwrap()
        .iter()
        .map(|attr| (attr.kind, attr.value.to_vec()))
        .collect()
}

#[test]
fn a_veth_pair_names_its_peer_inside_its_link_info() {
    let root = IfName::new("av1ab0000000000").unwrap();
    let hub = IfName::new("hup").unwrap();
    let request = NewVeth {
        name: &root,
        mac: [2, 0x53, 0x42, 0, 0, 3],
        mtu: 1_500,
        peer: VethPeer {
            name: &hub,
            mac: [2, 0x53, 0x42, 0, 0, 4],
            namespace_fd: Some(7),
        },
    };
    let message = request.encode(5).unwrap();
    assert_eq!(&message[4..6], &16u16.to_ne_bytes());
    assert_eq!(&message[8..12], &5u32.to_ne_bytes());
    let attrs = attributes(&message, 16);
    assert_eq!(attrs[0], (3, b"av1ab0000000000\0".to_vec()));
    assert_eq!(attrs[1].1, vec![2, 0x53, 0x42, 0, 0, 3]);
    let one = 1u32.to_ne_bytes().to_vec();
    assert_eq!(attrs[3..5], [(31, one.clone()), (32, one)]);
    let info = crate::nft::netlink::attrs(&attrs[5].1).unwrap();
    assert_eq!(info[0].str(), Some("veth"));
    let data = crate::nft::netlink::attrs(info[1].value).unwrap();
    let peer = data[0].value;
    let peer_attrs = crate::nft::netlink::attrs(&peer[16..]).unwrap();
    assert_eq!(peer_attrs[0].str(), Some("hup"));
    assert_eq!(peer_attrs[3].ne32(), Some(1));
    assert_eq!(peer_attrs[4].ne32(), Some(1));
    assert_eq!(peer_attrs[5].ne32(), Some(7));
}

#[test]
fn a_dummy_has_no_arp_and_a_setup_brings_a_link_up() {
    let steer = IfName::new("steer0").unwrap();
    let message = NewDummy {
        name: &steer,
        mtu: 1_500,
    }
    .encode(1)
    .unwrap();
    assert_eq!(&message[24..28], &0x80u32.to_ne_bytes());
    let setup = LinkSetup {
        index: 9,
        mac: Some([2, 0x53, 0x42, 0, 0, 1]),
        mtu: Some(1_500),
        up: true,
    }
    .encode(2)
    .unwrap();
    assert_eq!(&setup[20..24], &9u32.to_ne_bytes());
    assert_eq!(&setup[24..28], &1u32.to_ne_bytes());
    assert_eq!(attributes(&setup, 16).len(), 2);
    let bare = NoQueue { index: 9 }.encode(4).unwrap();
    assert_eq!(&bare[4..6], &36u16.to_ne_bytes());
    assert_eq!(&bare[20..24], &9u32.to_ne_bytes());
    assert_eq!(&bare[24..28], &[0; 4], "the kernel names the handle");
    assert_eq!(&bare[28..32], &u32::MAX.to_ne_bytes(), "at the root");
    assert_eq!(attributes(&bare, 20).len(), 1);
    let delete = DeleteLink { index: 9 }.encode(3).unwrap();
    assert_eq!(&delete[4..6], &17u16.to_ne_bytes());
}

#[test]
fn routes_and_rules_encode_their_tables() {
    let route = DeviceRoute {
        index: 4,
        destination: (IpAddr::V4(Ipv4Addr::new(169, 254, 0, 21)), 32),
        table: None,
        local: false,
    }
    .encode(1)
    .unwrap();
    assert_eq!(route[16], 2);
    assert_eq!(route[17], 32);
    assert_eq!(route[22], 253);
    let attrs = attributes(&route, 12);
    assert_eq!(attrs[0], (1, vec![169, 254, 0, 21]));
    let local = DeviceRoute {
        index: 1,
        destination: (IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
        table: Some(100),
        local: true,
    }
    .encode(2)
    .unwrap();
    assert_eq!(local[23], 2);
    let attrs = attributes(&local, 12);
    assert_eq!(attrs.len(), 2);
    assert_eq!(attrs[1], (15, 100u32.to_ne_bytes().to_vec()));
    let gone = DeleteMulticastRoute { index: 9 }.encode(4).unwrap();
    assert_eq!(&gone[4..6], &25u16.to_ne_bytes());
    assert_eq!(&gone[6..8], &5u16.to_ne_bytes(), "asked, and answered");
    assert_eq!(&gone[16..21], &[10, 8, 0, 0, 255]);
    let attrs = attributes(&gone, 12);
    assert_eq!(attrs[0].0, 1);
    assert_eq!(attrs[0].1[..2], [0xff, 0]);
    assert_eq!(attrs[1], (4, 9u32.to_ne_bytes().to_vec()));
    let rule = FwmarkRule {
        v6: false,
        priority: 100,
        mark: 0x0020_0000,
        mask: u32::MAX,
        table: 100,
    }
    .encode(3)
    .unwrap();
    assert_eq!(&rule[4..6], &32u16.to_ne_bytes());
    assert_eq!(rule[23], 1);
    assert_eq!(attributes(&rule, 12).len(), 4);
}
