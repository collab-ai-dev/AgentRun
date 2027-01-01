use super::*;
use crate::net::options::TABLE;

const CLOSED: Features = Features {
    multicast: false,
    urgent_data: false,
    congestion_control: false,
    socket_timestamps: false,
    network_namespaces: 0,
};

#[test]
fn a_start_that_says_nothing_closes_nothing() {
    let open = Features::default();
    for (level, name, _) in TABLE {
        for call in [Call::Get, Call::Set] {
            assert_eq!(open.closed(call, level, name), None, "{level} {name}");
        }
    }
    assert_eq!(open.send_flags(), SEND_FLAGS);
    assert_eq!(open.receive_flags(), RECV_FLAGS);
    assert_eq!(open.network_namespaces, 64);
}

#[test]
fn each_switch_closes_its_own_options_and_flags() {
    let count = |features: Features, call| {
        TABLE
            .iter()
            .filter(|(level, name, _)| features.closed(call, *level, *name).is_some())
            .count()
    };
    let open = Features::default();
    // 12 options of IPv4's groups and 8 of IPv6's.
    let multicast = Features {
        multicast: false,
        ..open
    };
    assert_eq!(count(multicast, Call::Set), 20);
    assert_eq!(count(multicast, Call::Get), 20);
    let congestion = Features {
        congestion_control: false,
        ..open
    };
    assert_eq!(count(congestion, Call::Set), 1);
    assert_eq!(count(congestion, Call::Get), 0);
    let timestamps = Features {
        socket_timestamps: false,
        ..open
    };
    assert_eq!(count(timestamps, Call::Set), 4);
    assert_eq!(count(timestamps, Call::Get), 4);
    let urgent = Features {
        urgent_data: false,
        ..open
    };
    assert_eq!(count(urgent, Call::Set), 0);
    assert_eq!(urgent.send_flags(), SEND_FLAGS & !MSG_OOB);
    assert_eq!(urgent.receive_flags(), RECV_FLAGS & !MSG_OOB);
    assert_eq!(count(CLOSED, Call::Set), 25);
}

#[test]
fn a_list_closes_what_it_names_and_an_unknown_name_is_told() {
    let mut some = Features::default();
    some.close("multicast,socket_timestamps").unwrap();
    assert_eq!(
        some,
        Features {
            multicast: false,
            socket_timestamps: false,
            ..Features::default()
        }
    );
    let mut all = CLOSED;
    all.network_namespaces = NETWORK_NAMESPACES;
    let mut named = Features::default();
    named
        .close("multicast,urgent_data,congestion_control,socket_timestamps")
        .unwrap();
    assert_eq!(named, all);
    for (list, unknown) in [("", ""), ("multicast,", ""), ("urgent_data,raw", "raw")] {
        assert_eq!(
            Features::default().close(list).unwrap_err(),
            unknown,
            "{list}"
        );
    }
}

#[test]
fn what_only_sets_a_field_of_a_socket_stays() {
    for (level, name) in [
        (IPPROTO_IP, 32),   // IP_MULTICAST_IF
        (IPPROTO_IP, 33),   // IP_MULTICAST_TTL
        (IPPROTO_IP, 34),   // IP_MULTICAST_LOOP
        (IPPROTO_IP, 49),   // IP_MULTICAST_ALL
        (IPPROTO_IPV6, 17), // IPV6_MULTICAST_IF
        (IPPROTO_IPV6, 18), // IPV6_MULTICAST_HOPS
        (IPPROTO_IPV6, 19), // IPV6_MULTICAST_LOOP
        (IPPROTO_IPV6, 29), // IPV6_MULTICAST_ALL
        (SOL_SOCKET, 10),   // SO_OOBINLINE
    ] {
        assert_eq!(CLOSED.closed(Call::Set, level, name), None);
    }
}

#[test]
fn a_group_is_known_in_each_form_of_an_address() {
    let v4 = |family: u16, ip: [u8; 4]| [&family.to_ne_bytes()[..], &[0, 53], &ip].concat();
    let v6 = |ip: [u8; 16]| [&10u16.to_ne_bytes()[..], &[0, 53, 0, 0, 0, 0], &ip].concat();
    let mapped = |ip: [u8; 4]| {
        let mut whole = [0u8; 16];
        whole[10..12].fill(0xFF);
        whole[12..].copy_from_slice(&ip);
        v6(whole)
    };
    let mut all_nodes = [0u8; 16];
    (all_nodes[0], all_nodes[1], all_nodes[15]) = (0xFF, 0x02, 1);
    for group in [
        v4(2, [224, 0, 0, 1]),
        v4(2, [239, 255, 255, 250]),
        v6(all_nodes),
        mapped([224, 0, 0, 251]),
    ] {
        assert!(names_group(&group, AF_UNSPEC), "{group:?}");
    }
    let mut loopback = [0u8; 16];
    loopback[15] = 1;
    for other in [
        v4(2, [223, 255, 255, 255]),
        v4(2, [240, 0, 0, 1]),
        v4(2, [255, 255, 255, 255]),
        v6(loopback),
        mapped([10, 0, 0, 1]),
        v4(1, [224, 0, 0, 1]),
        v4(2, [224, 0, 0, 1])[..4].to_vec(),
        vec![2],
        vec![],
    ] {
        assert!(!names_group(&other, AF_INET), "{other:?}");
    }
    // An address of no family is an IPv4 socket's own, and no address of any other.
    let unnamed = v4(0, [224, 0, 0, 1]);
    assert!(names_group(&unnamed, AF_INET));
    assert!(!names_group(&unnamed, AF_UNSPEC));
}
