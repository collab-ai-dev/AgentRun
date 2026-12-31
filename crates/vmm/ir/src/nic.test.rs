use std::net::{IpAddr, Ipv4Addr};

use super::*;

fn nic() -> Nic {
    let v4 = |last| IpAddr::V4(Ipv4Addr::new(169, 254, 0, last));
    Nic {
        mac: MacAddress::new([2, 0, 0, 0, 0, 2]).unwrap(),
        queue_pairs: 1,
        link: Some(NicLink {
            mtu: 1500,
            gateway_mac: MacAddress::new([2, 0, 0, 0, 0, 1]).unwrap(),
            ipv4: Some(NicAddress {
                address: v4(21),
                prefix: 30,
                gateway: v4(22),
            }),
            ipv6: None,
        }),
    }
}

/// `nic` with its link changed.
fn with(change: impl FnOnce(&mut NicLink)) -> Nic {
    let mut nic = nic();
    change(nic.link.as_mut().unwrap());
    nic
}

#[test]
fn a_link_differs_by_the_part_that_differs_and_so_does_its_name() {
    let own = nic();
    assert_eq!(own.first_difference(&own), None);
    let mut mac = nic();
    mac.mac = MacAddress::new([2, 0, 0, 0, 0, 9]).unwrap();
    let six = NicAddress {
        address: "fd00::1".parse().unwrap(),
        prefix: 126,
        gateway: "fd00::2".parse().unwrap(),
    };
    let others = [
        (mac, "the guest's MAC address"),
        (with(|link| link.mtu = 1450), "the MTU"),
        (
            with(|link| link.gateway_mac = MacAddress::new([2, 0, 0, 0, 0, 3]).unwrap()),
            "the gateway's MAC address",
        ),
        (
            with(|link| link.ipv4.as_mut().unwrap().prefix = 29),
            "the IPv4 link",
        ),
        (with(|link| link.ipv6 = Some(six)), "the IPv6 link"),
    ];
    let mut names = vec![own.link_key().unwrap()];
    for (other, part) in others {
        assert_eq!(own.first_difference(&other), Some(part));
        assert_eq!(other.first_difference(&own), Some(part));
        names.push(other.link_key().unwrap());
    }
    assert!(names.iter().all(|name| name.len() == 16));
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 6);
}

#[test]
fn a_guest_that_is_told_its_link_at_every_start_keeps_none() {
    let mut told = nic();
    told.link = None;
    assert_eq!(told.link_key(), None);
    assert_eq!(told.first_difference(&with(|link| link.mtu = 1450)), None);
    // A description of it is as short as before.
    let text = serde_json::to_string(&told).unwrap();
    assert_eq!(text, r#"{"mac":"02:00:00:00:00:02","queue_pairs":1}"#);
    let whole = serde_json::to_string(&nic()).unwrap();
    assert_eq!(serde_json::from_str::<Nic>(&whole).unwrap(), nic());
}
