use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

use agentrun_identity::NodeId;
use agentrun_network_policy::Cidr;

use super::*;
use crate::ipam::{Ipam, IpamSettings};
use crate::marks::{Claim, MarkRange};
use crate::names::HostNames;

fn names() -> HostNames {
    HostNames::new(NodeId::parse("node-a").unwrap())
}

fn settings(v6: bool) -> HubSettings {
    HubSettings {
        names: names(),
        ipv4: Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap()),
        ipv6: v6.then(|| GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap()),
        marks: MarkRange::DEFAULT,
        limits: HubLimits::default(),
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    }
}

fn inspects(inspected: bool) -> Binding {
    Binding {
        inspected,
        ..Binding::default()
    }
}

fn slot(index: u32) -> SlotElements {
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let generation = ipam.allocate(Instant::now()).unwrap();
    SlotElements {
        tap: names().stock_tap(&format!("s{index}")),
        index,
        generation,
    }
}

#[test]
fn the_guest_link_and_link_local_addresses_derive() {
    let link = GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap();
    assert_eq!(link.guest, "169.254.0.21".parse::<IpAddr>().unwrap());
    assert_eq!(link.gateway, "169.254.0.22".parse::<IpAddr>().unwrap());
    let link6 = GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap();
    assert_eq!(
        link6.guest,
        "fd42:7362:6e62:ffff::1".parse::<IpAddr>().unwrap()
    );
    assert!(GuestLink::of(Cidr::parse("169.254.0.0/29").unwrap()).is_err());
    assert!(GuestLink::of(Cidr::parse("192.0.0.8/30").unwrap()).is_err());
    assert_eq!(
        link_local(GUEST_MAC),
        "fe80::53:42ff:fe00:2".parse::<Ipv6Addr>().unwrap()
    );
}

#[test]
fn the_install_holds_every_chain_in_order() {
    let tables = HubTables::new(settings(true));
    let tx = tables.install();
    let text = tx.render();
    let tag = names().tag();
    let t = format!("at{tag}*");
    for line in [
        "add table inet ar_hub".to_string(),
        "add map inet ar_hub slot_zone { typeof iifname : ct zone; }".to_string(),
        "add set inet ar_hub fragments { type iface_index; size 65535; flags dynamic,timeout; timeout 60s; }".to_string(),
        "add chain inet ar_hub bounds { type filter hook prerouting priority -460; policy accept; }".to_string(),
        "add chain inet ar_hub input { type filter hook input priority 0; policy drop; }".to_string(),
        format!("add rule inet ar_hub bounds iifname != \"{t}\" return"),
        "add rule inet ar_hub bounds meta nfproto ipv4 ip frag-off & 0x3fff != 0 add @fragments { iif limit rate over 1000/second burst 200 packets } drop".to_string(),
        "add rule inet ar_hub slot ether saddr != 02:53:42:00:00:02 drop".to_string(),
        "add rule inet ar_hub slot meta nfproto ipv4 ip saddr != 169.254.0.21 drop".to_string(),
        "add rule inet ar_hub slot meta nfproto ipv6 ip6 saddr != { fd42:7362:6e62:ffff::1, fe80::53:42ff:fe00:2, :: } drop".to_string(),
        "add rule inet ar_hub slot meta mark set iifname map @slot_mark".to_string(),
        "add rule inet ar_hub slot ct original zone set iifname map @slot_zone".to_string(),
        "add rule inet ar_hub slot meta mark != @guest_open drop".to_string(),
        format!("add rule inet ar_hub generation iifname \"{t}\" meta nfproto ipv4 meta l4proto != {{ tcp, udp, icmp }} drop"),
        "add set inet ar_hub new_tcp { type iface_index; size 65535; flags dynamic,timeout; timeout 60s; }".to_string(),
        "add set inet ar_hub refused { type ifname; size 65535; flags dynamic,timeout; timeout 60s; }".to_string(),
        "add counter inet ar_hub refused_tcp".to_string(),
        "add set inet ar_hub own_tcp { type mark; size 65535; flags dynamic; }".to_string(),
        "add rule inet ar_hub interception meta l4proto tcp meta mark @own_tcp update @refused { iifname } counter name \"refused_tcp\" drop".to_string(),
        "add rule inet ar_hub interception meta l4proto != tcp ct mark @own_datagrams update @refused { iifname } counter name \"refused_datagrams\" drop".to_string(),
        "add rule inet ar_hub interception meta l4proto tcp meta mark != @own_tcp add @new_tcp { iif limit rate over 500/second burst 2000 packets } update @refused { iifname } counter name \"refused_tcp\" drop".to_string(),
        "add rule inet ar_hub interception meta l4proto != tcp ct mark != @own_datagrams add @new_datagrams { iif limit rate over 500/second burst 2000 packets } update @refused { iifname } counter name \"refused_datagrams\" drop".to_string(),
        "add rule inet ar_hub datagrams meta nfproto ipv4 meta l4proto udp meta mark @intercept_dns tproxy ip to 192.0.0.8 : meta mark map @listen_port meta mark set 0x00200000 accept".to_string(),
        // A guest's ping goes to the hub's own stack at a rate; none of its ICMP is forwarded.
        "add rule inet ar_hub datagrams meta l4proto { icmp, ipv6-icmp } jump guest_icmp".to_string(),
        "add rule inet ar_hub guest_icmp meta nfproto ipv4 ip daddr 169.254.0.22 return".to_string(),
        "add rule inet ar_hub guest_icmp meta nfproto ipv4 ip daddr 192.0.0.8 drop".to_string(),
        "add rule inet ar_hub guest_icmp icmpv6 type echo-request jump guest_ping".to_string(),
        "add rule inet ar_hub guest_ping add @echoes { iif limit rate over 10/second burst 20 packets } drop".to_string(),
        "add rule inet ar_hub guest_ping limit rate over 1000/second burst 1000 packets drop".to_string(),
        "add rule inet ar_hub guest_ping meta mark @intercept_inspected meta mark set 0x00200000 accept".to_string(),
        format!("add rule inet ar_hub input iifname \"{t}\" meta l4proto {{ udp, icmp, ipv6-icmp }} meta mark 0x00200000 accept"),
        format!("add rule inet ar_hub local_source iifname \"{t}\" meta nfproto ipv4 meta l4proto {{ udp, icmp }} meta mark 0x00200000 snat ip to ct mark map @snat4"),
        "add chain inet ar_hub forward { type filter hook forward priority 0; policy drop; }".to_string(),
        "add rule inet ar_hub output meta mark 0x00200000 meta l4proto { icmp, ipv6-icmp } drop".to_string(),
        "add rule inet ar_hub dns meta nfproto ipv6 meta l4proto tcp dnat ip6 to [100::1] : meta mark map @listen_port".to_string(),
        "add rule inet ar_hub dns meta nfproto ipv4 ip daddr 169.254.0.22 icmp type echo-request dnat ip to 192.0.0.8".to_string(),
        "add rule inet ar_hub output meta mark & 0x80000000 == 0x80000000 meta mark != @open drop".to_string(),
        "add rule inet ar_hub toguest oifname \"steer0\" ct mark != 0x00000000 meta mark set ct mark".to_string(),
        "add rule inet ar_hub toguest oifname \"steer0\" meta mark != @guest_open drop".to_string(),
        "add chain netdev ar_steer egress { type filter hook egress device \"steer0\" priority 0; policy accept; }".to_string(),
        "add rule netdev ar_steer egress ether saddr set 02:53:42:00:00:01 ether daddr set 02:53:42:00:00:02 fwd to meta mark map @steer".to_string(),
    ] {
        assert!(text.lines().any(|l| l == line), "missing: {line}\n{text}");
    }
    // Nothing is forwarded, a guest's packet no more than another's: the chain has no rule.
    assert!(!text.contains("add rule inet ar_hub forward"));
    // The base chains come before their rules and every statement encodes.
    let encoded = tx.encode();
    assert!(encoded.len() > 100);
    // A profile without IPv6 drops its packets and installs no solicitation rule.
    let v4_only = HubTables::new(settings(false)).install().render();
    assert!(v4_only.contains("add rule inet ar_hub slot meta nfproto ipv6 drop"));
    assert!(!v4_only.contains("nd-router-solicit"));
}

#[test]
fn a_slot_builds_recycles_and_retires_by_its_generation() {
    let tables = HubTables::new(settings(true));
    let first = slot(7);
    let build = tables.build(&first).render();
    let mark = first.generation.mark().get();
    assert!(build.contains(&format!(
        "add element inet ar_hub slot_mark {{ \"{}\" : {mark:#010x} }}",
        first.tap
    )));
    assert!(build.contains(&format!(
        "add element inet ar_hub listen_port {{ {mark:#010x} : {} }}",
        first.generation.listener_port()
    )));
    assert!(build.contains(&format!(
        "add element netdev ar_steer steer {{ {mark:#010x} : \"{}\" }}",
        first.tap
    )));
    let mut next = first.generation;
    next.zone = crate::marks::Zone::new(9).unwrap();
    let recycle = tables.regenerate(&first, &next).render();
    let lines: Vec<&str> = recycle.lines().collect();
    assert!(lines[0].starts_with("destroy element inet ar_hub slot_mark"));
    assert!(lines[2].starts_with("add element inet ar_hub slot_mark"));
    assert!(lines[2].contains("0x00100009"));
    assert!(recycle.contains(&format!(
        "destroy element inet ar_hub guest_open {{ {mark:#010x} }}"
    )));
    let destroy = tables.destroy_slot(&first).render();
    assert!(destroy.contains("destroy element netdev ar_steer steer"));
}

#[test]
fn gates_bindings_and_the_seal() {
    let tables = HubTables::new(settings(true));
    let admission = MarkRange::DEFAULT.mark(5).unwrap();
    let generation = slot(1).generation.mark();
    assert_eq!(
        tables.open(admission, generation, None).render(),
        "add element inet ar_hub open { 0x80000005 }\nadd element inet ar_hub guest_open { 0x00100001 }\n"
    );
    // A guest's own rate stands before its gate opens, and goes with it.
    assert_eq!(
        tables.open(admission, generation, Some(200)).render(),
        "add element inet ar_hub own_tcp { 0x00100001 limit rate over 200/second burst 800 packets }\n\
         add element inet ar_hub own_datagrams { 0x00100001 limit rate over 200/second burst 800 packets }\n\
         add element inet ar_hub open { 0x80000005 }\nadd element inet ar_hub guest_open { 0x00100001 }\n"
    );
    assert_eq!(
        tables.close(admission, generation).render(),
        "destroy element inet ar_hub open { 0x80000005 }\n\
         destroy element inet ar_hub guest_open { 0x00100001 }\n\
         destroy element inet ar_hub own_tcp { 0x00100001 }\n\
         destroy element inet ar_hub own_datagrams { 0x00100001 }\n"
    );
    assert_eq!(
        tables.bind(generation, inspects(true)).render(),
        "add element inet ar_hub intercept_inspected { 0x00100001 }\n"
    );
    // An unchanged profile's element stays.
    for same in [false, true].map(inspects) {
        assert!(tables.rebind(generation, same, same).is_empty());
    }
    assert_eq!(
        tables
            .rebind(generation, inspects(false), inspects(true))
            .render(),
        "destroy element inet ar_hub intercept_dns { 0x00100001 }\n\
         add element inet ar_hub intercept_inspected { 0x00100001 }\n"
    );
    let next = MarkRange::DEFAULT.mark(6).unwrap();
    assert_eq!(tables.transfer(admission, next).commands().len(), 2);
    let live = |new_flows_per_sec| LiveBinding {
        admission,
        generation,
        binding: inspects(false),
        new_flows_per_sec,
    };
    let seal = tables.seal(&[slot(2)], &[live(None)]).render();
    assert!(seal.starts_with("flush map inet ar_hub slot_mark\n"));
    assert!(seal.contains("flush map netdev ar_steer steer"));
    // The gates that stood are gone, but for the live run's.
    for set in ["guest_open", "open"] {
        assert!(seal.contains(&format!("flush set inet ar_hub {set}\n")));
    }
    assert!(seal.ends_with(
        "add element inet ar_hub intercept_dns { 0x00100001 }\n\
         add element inet ar_hub open { 0x80000005 }\n\
         add element inet ar_hub guest_open { 0x00100001 }\n"
    ));
    let names = settings(true).names;
    assert_eq!(
        seal_host_gates(&names, &[admission, next]).render(),
        format!(
            "flush set inet {0} open\nadd element inet {0} open {{ 0x80000005, 0x80000006 }}\n",
            names.claim_table()
        )
    );
    assert_eq!(seal_host_gates(&names, &[]).commands().len(), 1);
    // What a run that ended meanwhile left goes, and a live run's own rate is written again.
    for set in ["own_tcp", "own_datagrams"] {
        assert!(
            seal.contains(&format!("flush set inet ar_hub {set}\n")),
            "{seal}"
        );
        assert!(
            !seal.contains(&format!("add element inet ar_hub {set} ")),
            "{seal}"
        );
    }
    let seal = tables.seal(&[slot(2)], &[live(Some(5))]).render();
    for set in ["own_tcp", "own_datagrams"] {
        let own = format!(
            "add element inet ar_hub {set} {{ 0x00100001 limit rate over 5/second burst 20 packets }}\n"
        );
        assert!(seal.contains(&own), "{seal}");
    }
}

/// Tables of a node with 33 selectors, and what a policy permits that allows the networks `cidrs`.
fn with_selectors(cidrs: &str) -> (HubTables, DirectRoutes) {
    use agentrun_network_policy::{CanonicalPolicy, Composition, DenySet};

    let open = DenySet::new(&[Cidr::parse("10.0.0.0/8").unwrap()], &[], &[]).unwrap();
    let parsed = (0..33).map(|at| format!("10.1.{at}.0/24:443").parse().unwrap());
    let direct = DirectSelectors::new(parsed.collect(), &open, &[]).unwrap();
    let text = format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "cidrs": [{cidrs}]}}]}}, "deny": []}}"#
    );
    let policy = CanonicalPolicy::from_json(text.as_bytes()).unwrap();
    let composition = Composition::new(vec![policy.into()], None, None, None).unwrap();
    let routes = composition.direct_routes(&direct);
    let tables = HubTables::new(HubSettings {
        direct,
        node_addresses: ["10.1.3.1", "10.2.0.1", "fd12::1"]
            .map(|address| address.parse().unwrap())
            .into(),
        ..settings(true)
    });
    (tables, routes)
}

#[test]
fn a_node_with_selectors_forwards_to_them_and_one_without_has_no_trace_of_it() {
    let (tables, _) = with_selectors(r#""10.1.0.0/24""#);
    let text = tables.install().render();
    let t = format!("at{}*", names().tag());
    let places: Vec<usize> = [
        "add map inet ar_hub direct_0 { type mark : mark; }".to_owned(),
        "flush map inet ar_hub direct_0".to_owned(),
        "add set inet ar_hub direct_open { type mark; size 65535; flags dynamic; }".to_owned(),
        "add chain inet ar_hub direct_source { type nat hook postrouting priority 100; policy accept; }".to_owned(),
        // After the rates of new flows, and before what sends a flow to its worker.
        "add rule inet ar_hub interception meta l4proto != tcp ct mark != @own_datagrams".to_owned(),
        "add rule inet ar_hub interception meta l4proto tcp jump direct".to_owned(),
        format!("add rule inet ar_hub forward iifname \"{UPLINK_HUB}\" oifname \"{STEER}\" ct direction reply ct state established,related accept"),
        format!("add rule inet ar_hub forward iifname \"{t}\" oifname \"{UPLINK_HUB}\" meta l4proto tcp ct direction original jump direct"),
        format!("add rule inet ar_hub direct_source oifname \"{UPLINK_HUB}\" meta nfproto ipv4 meta l4proto tcp snat ip to ct mark map @snat4 fully-random"),
        // The node's own address in a selector's network, and no other of its.
        "add rule inet ar_hub direct meta nfproto ipv4 ip daddr 10.1.3.1 return\n".to_owned(),
        "add rule inet ar_hub direct meta nfproto ipv4 ip daddr 10.1.32.0/24 meta l4proto tcp th dport 443 meta mark map @direct_1 & 0x00000001 ".to_owned(),
        "add rule inet ar_hub interception meta mark @intercept_inspected jump inspected".to_owned(),
    ]
    .iter()
    .map(|line| text.find(line.as_str()).unwrap_or_else(|| panic!("missing: {line}\n{text}")))
    .collect();
    assert!(places.is_sorted(), "{places:?}\n{text}");
    assert!(!text.contains("direct_2"));
    assert!(!text.contains("delete chain"));
    assert!(tables.install().encode().len() > 100);

    // What an earlier start with selectors left goes: no rule is written, and the chains go.
    let text = HubTables::new(settings(true)).install().render();
    for chain in ["direct", "direct_flow", "direct_source"] {
        assert!(!text.contains(&format!("add rule inet ar_hub {chain} ")));
        assert!(text.contains(&format!("delete chain inet ar_hub {chain}\n")));
    }
    assert!(!text.contains("direct_0") && !text.contains("direct_open"));
}

#[test]
fn permissions_come_with_a_binding_and_go_with_its_generation() {
    let (tables, direct) = with_selectors(r#""10.1.1.0/24", "10.1.2.0/24""#);
    let (_, other) = with_selectors(r#""10.1.32.0/24""#);
    let generation = slot(1).generation.mark();
    let binding = Binding {
        inspected: true,
        direct,
    };
    let bind = tables.bind(generation, binding).render();
    assert_eq!(
        bind,
        "add element inet ar_hub intercept_inspected { 0x00100001 }\n\
         add element inet ar_hub direct_0 { 0x00100001 : 0x00000006 }\n"
    );
    // Whatever the kernel holds of the generation goes first.
    let permit = "destroy element inet ar_hub direct_0 { 0x00100001 }\n\
                  destroy element inet ar_hub direct_1 { 0x00100001 }\n\
                  add element inet ar_hub direct_1 { 0x00100001 : 0x00000001 }\n";
    assert_eq!(tables.permit(generation, &other).render(), permit);
    let next = Binding {
        inspected: true,
        direct: other,
    };
    assert_eq!(tables.rebind(generation, binding, next).render(), permit);
    let live = LiveBinding {
        admission: MarkRange::DEFAULT.mark(5).unwrap(),
        generation,
        binding,
        new_flows_per_sec: None,
    };
    assert!(tables.seal(&[slot(1)], &[live]).render().contains(&bind));
    let destroy = tables.destroy_slot(&slot(1)).render();
    for set in ["direct_0", "direct_1", "direct_open"] {
        let gone = format!("destroy element inet ar_hub {set} {{ 0x00100001 }}\n");
        assert!(destroy.contains(&gone), "{destroy}");
    }
}

#[test]
fn a_seal_joins_the_slots_of_a_map_into_few_messages() {
    let tables = HubTables::new(settings(true));
    let (slots, bound) = (3_000_u32, 2);
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: slots,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let elements: Vec<SlotElements> = (0..slots)
        .map(|index| SlotElements {
            tap: names().stock_tap(&format!("s{index}")),
            index,
            generation: ipam.allocate(Instant::now()).unwrap(),
        })
        .collect();
    let live: Vec<_> = elements
        .iter()
        .take(bound)
        .map(|slot| LiveBinding {
            admission: MarkRange::DEFAULT.mark(u64::from(slot.index) + 1).unwrap(),
            generation: slot.generation.mark(),
            binding: inspects(true),
            new_flows_per_sec: Some(5),
        })
        .collect();
    let seal = tables.seal(&elements, &live);
    // Every map's flush, then six maps' elements, 256 a message, one of the bound slots, one for
    // each set of rates and one for each set of gates: the kernel acknowledges each message, and all of them wait in the
    // socket's buffer.
    assert_eq!(
        seal.encode().len(),
        12 + 6 * slots.div_ceil(256) as usize + 1 + 2 + 2
    );
    let text = seal.render();
    // Its TAP names a slot in `slot_mark`, `slot_zone` and `steer`.
    for slot in elements.iter().step_by(101) {
        assert_eq!(text.matches(slot.tap.as_str()).count(), 3, "{}", slot.tap);
    }
}

#[test]
fn the_claim_table_installs_its_gates() {
    let claim = Claim {
        node: NodeId::parse("node-a").unwrap(),
        range: MarkRange::DEFAULT,
        net_uid: 990,
    };
    let text = claim_install(&names(), &claim).render();
    assert!(text.starts_with(
        "add table inet ar_marks_node-a { comment \"v1:node-a:2147483648:2147483648:990\"; }\n"
    ));
    assert!(text.contains(
        "add rule inet ar_marks_node-a marks meta mark & 0x80000000 == 0x80000000 meta mark != @open drop"
    ));
    assert!(text.contains(
        "add rule inet ar_marks_node-a role meta skuid 990 ct direction original meta mark & 0x80000000 != 0x80000000 drop"
    ));
    // The evidence of live updates outlives an install, as the open admissions do.
    for set in ["open", "binding_fences", "binding_states"] {
        assert!(text.contains(&format!(
            "add set inet ar_marks_node-a {set} {{ type mark; }}\n"
        )));
        assert!(!text.contains(&format!("flush set inet ar_marks_node-a {set}")));
    }
    let gate = host_gate(&names(), MarkRange::DEFAULT.mark(1).unwrap(), true).render();
    assert_eq!(
        gate,
        "add element inet ar_marks_node-a open { 0x80000001 }\n"
    );
}
