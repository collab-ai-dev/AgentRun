use std::net::Ipv4Addr;

use agentrun_guest_wire::BootArguments;
use agentrun_guest_wire::boot::NetworkAddress;

use super::*;

fn dual() -> NetworkArguments {
    NetworkArguments {
        mtu: 1500,
        gateway_mac: [2, 0, 0, 0, 0, 1],
        ipv4: Some(NetworkAddress {
            address: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
            prefix: 30,
            gateway: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        }),
        ipv6: Some(NetworkAddress {
            address: "fd00::2".parse().unwrap(),
            prefix: 64,
            gateway: "fd00::1".parse().unwrap(),
        }),
        dns: Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))),
    }
}

#[test]
fn with_no_network_only_the_host_name_and_loopback() {
    assert_eq!(
        plan(None),
        vec![
            NetStep::HostName("sandbox"),
            NetStep::Link("lo", LinkChange::Up)
        ]
    );
}

#[test]
fn the_steps_follow_their_fixed_order() {
    let network = dual();
    let v4 = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
    let v4_gateway = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let v6: IpAddr = "fd00::2".parse().unwrap();
    let v6_gateway: IpAddr = "fd00::1".parse().unwrap();
    assert_eq!(
        plan(Some(&network)),
        vec![
            NetStep::HostName("sandbox"),
            NetStep::Link("lo", LinkChange::Up),
            NetStep::Link("eth0", LinkChange::Mtu(1500)),
            // The link-local address follows the MAC: set before the link comes up.
            NetStep::Link("eth0", LinkChange::Eui64),
            NetStep::Link("eth0", LinkChange::Up),
            NetStep::Address(v4, 30, false),
            NetStep::Neighbour(v4_gateway, [2, 0, 0, 0, 0, 1]),
            NetStep::DefaultRoute(v4_gateway),
            NetStep::Sysctl("net/ipv6/conf/eth0/accept_dad".to_string(), "0"),
            NetStep::Sysctl("net/ipv6/conf/eth0/accept_ra".to_string(), "0"),
            NetStep::Address(v6, 64, true),
            NetStep::Neighbour(v6_gateway, [2, 0, 0, 0, 0, 1]),
            NetStep::DefaultRoute(v6_gateway),
            NetStep::Resolver("nameserver 10.0.0.1\noptions attempts:2 timeout:1\n".to_string()),
        ]
    );
}

#[test]
fn an_ipv4_network_takes_no_ipv6_step() {
    let boot = BootArguments::parse(
        "agentrun_root=/dev/vda agentrun_lower=/dev/vdb agentrun_net_v1_mtu=9000 \
         agentrun_net_v1_gateway_mac=02:00:00:00:00:01 agentrun_net_v1_ipv4=10.0.0.2/30,10.0.0.1",
    )
    .unwrap();
    let steps = plan(boot.network.as_ref());
    assert!(!steps.iter().any(|step| matches!(
        step,
        NetStep::Sysctl(..) | NetStep::Link(_, LinkChange::Eui64) | NetStep::Resolver(_)
    )));
    assert!(steps.contains(&NetStep::Link("eth0", LinkChange::Mtu(9000))));
}

#[test]
fn link_changes_become_their_requests() {
    assert_eq!(link_request(2, LinkChange::Up).up, Some(true));
    assert_eq!(link_request(2, LinkChange::Mtu(1280)).mtu, Some(1280));
    assert_eq!(
        link_request(2, LinkChange::Eui64).ipv6_addr_gen_mode,
        Some(Ipv6AddrGenMode::Eui64)
    );
    assert_eq!(
        resolver("fd00::53".parse().unwrap()),
        "nameserver fd00::53\noptions attempts:2 timeout:1\n"
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn the_network_init_is_refused_off_linux() {
    assert!(run(&plan(None)).is_err());
}
