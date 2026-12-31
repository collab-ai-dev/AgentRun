use std::net::{Ipv4Addr, Ipv6Addr};

use super::*;

/// The expected bytes, built field by field in the host's byte order.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Self {
        self.0.extend_from_slice(&v.to_ne_bytes());
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_ne_bytes());
        self
    }
    fn raw(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    fn header(self, length: u32, kind: u16, flags: u16, sequence: u32) -> Self {
        self.u32(length).u16(kind).u16(flags).u32(sequence).u32(0)
    }
    fn attribute(self, kind: u16, payload: &[u8]) -> Self {
        let mut out = self.u16(4 + payload.len() as u16).u16(kind).raw(payload);
        while !out.0.len().is_multiple_of(4) {
            out.0.push(0);
        }
        out
    }
}

#[test]
fn a_link_change_sets_up_mtu_and_address_generation() {
    let request = LinkRequest {
        index: 2,
        up: Some(true),
        mtu: Some(1500),
        ipv6_addr_gen_mode: Some(Ipv6AddrGenMode::Eui64),
    };
    let got = request.encode(7).unwrap();
    // 16 header + 16 ifinfomsg + 8 mtu + 4 af_spec + 4 inet6 + 8 mode.
    let want = Bytes::default()
        .header(56, 16, 0x1 | 0x4, 7)
        .u8(0)
        .u8(0)
        .u16(0)
        .u32(2)
        .u32(1)
        .u32(1)
        .attribute(4, &1500u32.to_ne_bytes())
        .u16(16)
        .u16(26 | 0x8000)
        .u16(12)
        .u16(10 | 0x8000)
        .attribute(8, &[0]);
    assert_eq!(got, want.0);
}

#[test]
fn a_link_change_that_only_brings_the_link_down() {
    let request = LinkRequest {
        index: 1,
        up: Some(false),
        mtu: None,
        ipv6_addr_gen_mode: None,
    };
    let got = request.encode(1).unwrap();
    let want = Bytes::default()
        .header(32, 16, 0x5, 1)
        .u8(0)
        .u8(0)
        .u16(0)
        .u32(1)
        .u32(0)
        .u32(1);
    assert_eq!(got, want.0);
    let untouched = LinkRequest {
        up: None,
        ..request
    };
    let got = untouched.encode(1).unwrap();
    assert_eq!(&got[24..32], &[0u8; 8]);
}

#[test]
fn an_ipv4_address_is_local_and_address_with_its_flags() {
    let request = AddressRequest {
        index: 2,
        address: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
        prefix_len: 30,
        no_dad: false,
    };
    let got = request.encode(3).unwrap();
    let want = Bytes::default()
        .header(48, 20, 0x1 | 0x4 | 0x400 | 0x100, 3)
        .raw(&[2, 30, 0x80, 0])
        .u32(2)
        .attribute(2, &[10, 0, 0, 2])
        .attribute(1, &[10, 0, 0, 2])
        .attribute(8, &0x80u32.to_ne_bytes());
    assert_eq!(got, want.0);
}

#[test]
fn an_ipv6_address_without_duplicate_detection() {
    let address: Ipv6Addr = "fd00::2".parse().unwrap();
    let request = AddressRequest {
        index: 2,
        address: IpAddr::V6(address),
        prefix_len: 64,
        no_dad: true,
    };
    let got = request.encode(4).unwrap();
    let want = Bytes::default()
        .header(72, 20, 0x505, 4)
        .raw(&[10, 64, 0x82, 0])
        .u32(2)
        .attribute(2, &address.octets())
        .attribute(1, &address.octets())
        .attribute(8, &0x82u32.to_ne_bytes());
    assert_eq!(got, want.0);
}

#[test]
fn a_prefix_longer_than_its_address_is_refused() {
    let v4 = AddressRequest {
        index: 2,
        address: IpAddr::V4(Ipv4Addr::LOCALHOST),
        prefix_len: 33,
        no_dad: false,
    };
    assert!(matches!(v4.encode(1), Err(Error::Invalid { .. })));
    let v6 = AddressRequest {
        address: IpAddr::V6(Ipv6Addr::LOCALHOST),
        prefix_len: 129,
        ..v4
    };
    assert!(matches!(v6.encode(1), Err(Error::Invalid { .. })));
    let edge = AddressRequest {
        prefix_len: 128,
        ..v6
    };
    assert!(edge.encode(1).is_ok());
}

#[test]
fn a_link_index_is_positive() {
    let request = AddressRequest {
        index: 0,
        address: IpAddr::V4(Ipv4Addr::LOCALHOST),
        prefix_len: 8,
        no_dad: false,
    };
    assert!(matches!(request.encode(1), Err(Error::Invalid { .. })));
    let request = AddressRequest {
        index: u32::MAX,
        ..request
    };
    assert!(matches!(request.encode(1), Err(Error::Invalid { .. })));
}

#[test]
fn a_permanent_neighbour_names_its_address_and_mac() {
    let mac = [0x02, 0x00, 0x00, 0xaa, 0xbb, 0xcc];
    let request = NeighbourRequest {
        index: 2,
        address: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        link_address: mac,
    };
    let got = request.encode(5).unwrap();
    let want = Bytes::default()
        .header(48, 28, 0x505, 5)
        .raw(&[2, 0])
        .u16(0)
        .u32(2)
        .u16(0x80)
        .raw(&[0, 0])
        .attribute(1, &[10, 0, 0, 1])
        .attribute(2, &mac);
    assert_eq!(got, want.0);
}

#[test]
fn a_default_route_names_its_gateway_and_link() {
    let request = RouteRequest {
        index: 2,
        gateway: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        destination: None,
        origin: RouteOrigin::Boot,
        replaces: true,
    };
    let got = request.encode(6).unwrap();
    let want = Bytes::default()
        .header(44, 24, 0x505, 6)
        .raw(&[2, 0, 0, 0, 254, 3, 0, 1])
        .u32(0)
        .attribute(5, &[10, 0, 0, 1])
        .attribute(4, &2u32.to_ne_bytes());
    assert_eq!(got, want.0);
    // An advertised route differs in its protocol alone.
    let advertised = RouteRequest {
        origin: RouteOrigin::RouterAdvertisement,
        ..request
    };
    let mut want = want.0;
    want[16 + 5] = 9;
    assert_eq!(advertised.encode(6).unwrap(), want);
    // One that replaces none asks for `NLM_F_EXCL` in the place of `NLM_F_REPLACE`.
    let exclusive = RouteRequest {
        replaces: false,
        ..advertised
    };
    want[6..8].copy_from_slice(&0x605u16.to_ne_bytes());
    assert_eq!(exclusive.encode(6).unwrap(), want);
}

#[test]
fn a_route_to_a_prefix_carries_its_destination() {
    let gateway: Ipv6Addr = "fe80::1".parse().unwrap();
    let destination: Ipv6Addr = "fd00:1::".parse().unwrap();
    let request = RouteRequest {
        index: 3,
        gateway: IpAddr::V6(gateway),
        destination: Some((IpAddr::V6(destination), 48)),
        origin: RouteOrigin::Boot,
        replaces: true,
    };
    let got = request.encode(9).unwrap();
    let want = Bytes::default()
        .header(76, 24, 0x505, 9)
        .raw(&[10, 48, 0, 0, 254, 3, 0, 1])
        .u32(0)
        .attribute(1, &destination.octets())
        .attribute(5, &gateway.octets())
        .attribute(4, &3u32.to_ne_bytes());
    assert_eq!(got, want.0);
    let mixed = RouteRequest {
        destination: Some((IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
        ..request
    };
    assert!(matches!(mixed.encode(1), Err(Error::Invalid { .. })));
}

#[test]
fn a_link_query_names_the_interface() {
    let got = LinkQuery {
        name: "eth0".to_string(),
    }
    .encode(11)
    .unwrap();
    let want = Bytes::default()
        .header(44, 18, 0x1, 11)
        .raw(&[0, 0])
        .u16(0)
        .u32(0)
        .u32(0)
        .u32(0)
        .attribute(3, b"eth0\0");
    assert_eq!(got, want.0);
    for bad in ["", "a-name-of-16-byt", "nul\0"] {
        assert!(
            LinkQuery {
                name: bad.to_string()
            }
            .encode(1)
            .is_err(),
            "{bad:?}"
        );
    }
}

fn error_message(sequence: u32, errno: i32) -> Vec<u8> {
    Bytes::default()
        .header(36, 2, 0, sequence)
        .raw(&errno.to_ne_bytes())
        .header(16, 20, 0x5, sequence)
        .0
}

#[test]
fn an_acknowledgement_is_an_error_message_of_zero() {
    let replies = parse_reply(&error_message(4, 0)).unwrap();
    assert_eq!(replies, vec![Reply::Ack { sequence: 4 }]);
}

#[test]
fn a_refusal_answers_the_kernels_errno() {
    let replies = parse_reply(&error_message(4, -17)).unwrap();
    let refused = Reply::Refused {
        sequence: 4,
        errno: 17,
        reason: None,
    };
    assert_eq!(replies, vec![refused]);
}

#[test]
fn a_datagram_of_several_messages_is_split() {
    let mut datagram = Bytes::default()
        .header(32, 16, 0x2, 8)
        .raw(&[0, 0])
        .u16(1)
        .u32(5)
        .u32(0)
        .u32(0)
        .0;
    datagram.extend(Bytes::default().header(20, 3, 0x2, 8).u32(0).0);
    datagram.extend(Bytes::default().header(16, 99, 0, 8).0);
    let replies = parse_reply(&datagram).unwrap();
    assert_eq!(
        replies,
        vec![
            Reply::Link {
                sequence: 8,
                index: 5
            },
            Reply::Done { sequence: 8 },
            Reply::Other
        ]
    );
}

#[test]
fn a_malformed_reply_is_refused() {
    assert!(matches!(parse_reply(&[1, 2, 3]), Err(Error::Reply { .. })));
    let too_long = Bytes::default().header(64, 2, 0, 1).0;
    assert!(matches!(parse_reply(&too_long), Err(Error::Reply { .. })));
    let no_code = Bytes::default().header(16, 2, 0, 1).0;
    assert!(matches!(parse_reply(&no_code), Err(Error::Reply { .. })));
    let negative_index = Bytes::default()
        .header(32, 16, 0, 1)
        .raw(&[0, 0])
        .u16(1)
        .raw(&(-1i32).to_ne_bytes())
        .u32(0)
        .u32(0)
        .0;
    assert!(matches!(
        parse_reply(&negative_index),
        Err(Error::Reply { .. })
    ));
    assert_eq!(parse_reply(&[]).unwrap(), vec![]);
}
