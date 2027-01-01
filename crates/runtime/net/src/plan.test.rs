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
        solicited: false,
    }
}

fn has(list: &[Sysctl], path: &str, value: &str) -> bool {
    list.iter().any(|s| s.path == path && s.value == value)
}

#[test]
fn a_tap_keeps_the_multicast_route_only_where_guests_solicit_a_router() {
    let without = |plan: &HubPlan| {
        let tap = plan.tap();
        assert_eq!(tap.mtu, 1_500);
        tap.without_multicast_route
    };
    assert!(without(&plan(true)));
    // The kernel gives none to a link of a hub without IPv6.
    assert!(!without(&plan(false)));
    assert!(!without(&HubPlan {
        solicited: true,
        ..plan(true)
    }));
}

#[test]
fn the_hubs_settings_follow_the_profile() {
    let dual = plan(true).hub_sysctls(true);
    assert!(has(&dual, "net/ipv4/conf/default/arp_ignore", "2"));
    assert!(has(&dual, "net/ipv4/conf/all/rp_filter", "0"));
    assert!(has(&dual, "net/ipv4/ip_unprivileged_port_start", "0"));
    assert!(has(&dual, "net/core/somaxconn", "4096"));
    assert!(has(&dual, "net/ipv6/conf/default/addr_gen_mode", "1"));
    assert!(has(&dual, "net/ipv6/icmp/ratemask", "0"));
    let v4 = plan(false).hub_sysctls(true);
    assert!(has(&v4, "net/ipv6/conf/all/disable_ipv6", "1"));
    assert!(!v4.iter().any(|s| s.path.ends_with("accept_ra")));
    let root = plan(true).root_end_sysctls(true);
    assert!(root[0].path.starts_with("net/ipv6/conf/av"));
    assert_eq!(plan(false).root_end_sysctls(true).len(), 1);
}

/// The marks of the fragment queues as a kernel holds them, refusing what it refuses.
#[derive(Default)]
struct Queues(std::collections::BTreeMap<String, u64>);

impl Queues {
    fn write(&mut self, setting: &Sysctl) {
        let Some((queue, mark)) = setting
            .path
            .strip_suffix("_thresh")
            .and_then(|path| path.rsplit_once('_'))
        else {
            return;
        };
        let value: u64 = setting.value.parse().unwrap();
        let held = |mark: &str| self.0.get(&format!("{queue}_{mark}")).copied();
        match mark {
            "low" => assert!(value <= held("high").unwrap_or(u64::MAX), "{setting:?}"),
            "high" => assert!(value >= held("low").unwrap_or(0), "{setting:?}"),
            _ => return,
        }
        self.0.insert(format!("{queue}_{mark}"), value);
    }
}

#[test]
fn every_fragment_queue_takes_its_marks_over_smaller_and_larger_ones() {
    let mut queues = Queues::default();
    for memory_mib in [256, 64, 1_024, 1, 256] {
        let mut plan = plan(true);
        plan.fragments.memory_mib = memory_mib;
        for setting in plan
            .hub_sysctls(true)
            .iter()
            .chain(&plan.conntrack_sysctls())
        {
            queues.write(setting);
        }
        let high = memory_mib << 20;
        for queue in [
            "net/ipv4/ipfrag",
            "net/ipv6/ip6frag",
            "net/netfilter/nf_conntrack_frag6",
        ] {
            assert_eq!(queues.0[&format!("{queue}_high")], high);
            assert_eq!(queues.0[&format!("{queue}_low")], high / 4 * 3);
        }
    }
}

#[test]
fn connection_trackings_own_queue_follows_the_hubs_limits() {
    let dual = plan(true).conntrack_sysctls();
    assert!(has(&dual, "net/netfilter/nf_conntrack_frag6_timeout", "2"));
    let v4 = plan(false).conntrack_sysctls();
    assert!(v4.iter().all(|s| !s.path.contains("frag6")));
}

#[test]
fn a_connection_that_is_not_open_leaves_the_table_soon() {
    for settings in [plan(true), plan(false)].map(|plan| plan.conntrack_sysctls()) {
        for state in ["syn_sent", "syn_recv", "time_wait"] {
            let path = format!("net/netfilter/nf_conntrack_tcp_timeout_{state}");
            assert!(has(&settings, &path, "30"));
        }
        assert!(settings.iter().all(|s| !s.path.contains("close_wait")));
        assert!(
            has(&settings, "net/netfilter/nf_conntrack_tcp_loose", "1"),
            "the first segment of a resumed guest's old connection is reset"
        );
    }
}

#[test]
fn a_kernel_without_ipv6_runs_an_ipv4_plan_alone() {
    let v4 = plan(false);
    v4.check_kernel(false).unwrap();
    let settings = v4.hub_sysctls(false);
    assert!(settings.iter().all(|s| !s.path.contains("ipv6")));
    assert!(v4.root_end_sysctls(false).is_empty());
    let refused = plan(true).check_kernel(false).unwrap_err().to_string();
    assert!(refused.contains("ipv6.disable=1"), "{refused}");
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
