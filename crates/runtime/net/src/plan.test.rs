use std::time::Duration;

use agentrun_identity::NodeId;
use agentrun_network_policy::Cidr;

use super::*;
use crate::hub::GuestLink;
use crate::ipam::{Ipam, IpamSettings};
use crate::names::HostNames;

fn plan(v6: bool) -> HubPlan {
    let pools = vec![
        Cidr::parse("10.240.0.0/16").unwrap(),
        Cidr::parse("fd42:7362:6e61::/48").unwrap(),
    ];
    let ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pools[0]),
        ipv6_pool: v6.then_some(pools[1]),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    HubPlan {
        names: HostNames::new(NodeId::parse("node-a").unwrap()),
        mtu: 1_500,
        uplink: ipam.uplink(),
        ipv4: Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap()),
        ipv6: v6.then(|| GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap()),
        pools: if v6 { pools } else { vec![pools[0]] },
        fragments: FragmentLimits::default(),
    }
}

fn has(list: &[Sysctl], path: &str, value: &str) -> bool {
    list.iter().any(|s| s.path == path && s.value == value)
}

#[test]
fn the_hubs_settings_follow_the_profile() {
    let dual = plan(true).hub_sysctls();
    assert!(has(&dual, "net/ipv4/conf/default/arp_ignore", "2"));
    assert!(has(&dual, "net/ipv4/conf/all/rp_filter", "0"));
    assert!(has(&dual, "net/ipv4/ip_unprivileged_port_start", "0"));
    assert!(has(&dual, "net/ipv4/ipfrag_high_thresh", "268435456"));
    assert!(has(&dual, "net/ipv4/ipfrag_low_thresh", "201326592"));
    assert!(has(&dual, "net/ipv6/conf/default/addr_gen_mode", "1"));
    assert!(has(&dual, "net/ipv6/icmp/ratemask", "0"));
    let v4 = plan(false).hub_sysctls();
    assert!(has(&v4, "net/ipv6/conf/all/disable_ipv6", "1"));
    assert!(!v4.iter().any(|s| s.path.ends_with("accept_ra")));
    let root = plan(true).root_end_sysctls();
    assert!(root[0].path.starts_with("net/ipv6/conf/av"));
    assert_eq!(plan(false).root_end_sysctls().len(), 1);
}

#[test]
fn the_uplink_and_routes_are_planned() {
    let plan = plan(true);
    let (root, hub) = plan.uplink_addresses();
    assert_eq!(root[0].address.to_string(), "10.240.0.0");
    assert_eq!(hub[0].address.to_string(), "10.240.0.1");
    assert!(hub[1].no_dad);
    let (root_n, hub_n) = plan.neighbours();
    assert_eq!(root_n.len(), 2);
    // The uplink's two entries and one steer entry per guest address.
    assert_eq!(hub_n.len(), 4);
    assert!(
        hub_n
            .iter()
            .any(|n| n.link == "steer0" && n.address.to_string() == "169.254.0.21")
    );
    let routes = plan.hub_routes();
    assert!(routes.iter().any(|r| r.destination.is_none()
        && r.target == RouteTarget::Gateway("10.240.0.0".parse().unwrap())));
    assert!(routes.iter().any(
        |r| r.link == "steer0" && r.destination == Some(("169.254.0.21".parse().unwrap(), 32))
    ));
    assert!(
        routes
            .iter()
            .any(|r| r.target == RouteTarget::Local(TPROXY_TABLE))
    );
    let root_routes = plan.root_routes();
    assert_eq!(root_routes.len(), 2);
    assert_eq!(
        root_routes[0].target,
        RouteTarget::Gateway("10.240.0.1".parse().unwrap())
    );
    assert_eq!(plan.tproxy_rules().len(), 2);
    assert_eq!(plan.listener_addresses().len(), 2);
}
