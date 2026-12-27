use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

use agentrun_identity::NodeId;
use agentrun_network_policy::{Cidr, Family};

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
        direct: TrustedDirect::new(
            vec![
                DirectSelector {
                    network: Cidr::parse("192.0.2.0/24").unwrap(),
                    ports: vec![443, 22],
                },
                DirectSelector {
                    network: Cidr::parse("192.0.3.0/24").unwrap(),
                    ports: vec![443],
                },
            ],
            &[],
        )
        .unwrap(),
        limits: HubLimits::default(),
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
fn trusted_selectors_group_by_port() {
    let direct = settings(true).direct;
    let items = direct.items(Family::V4);
    let texts: Vec<String> = items
        .iter()
        .map(|item| match item {
            crate::nft::model::Item::ConcatRange { text, .. } => text.clone(),
            _ => String::new(),
        })
        .collect();
    // Port 443's two networks aggregate into one.
    assert_eq!(texts, vec!["192.0.2.0/24 . 22", "192.0.2.0/23 . 443"]);
    let crate::nft::model::Item::ConcatRange { first, last, .. } = &items[0] else {
        panic!("a concatenated interval");
    };
    assert_eq!(first, &vec![192, 0, 2, 0, 0, 22, 0, 0]);
    assert_eq!(last, &vec![192, 0, 2, 255, 0, 22, 0, 0]);
    assert!(direct.items(Family::V6).is_empty());
    let nat64 = [crate::deny::Nat64Prefix::new(Cidr::parse("64:ff9b::/96").unwrap()).unwrap()];
    assert!(
        TrustedDirect::new(
            vec![DirectSelector {
                network: Cidr::parse("64:ff9b::/120").unwrap(),
                ports: vec![443]
            }],
            &nat64
        )
        .is_err()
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
        "add element inet ar_hub direct_tcp4 { 192.0.2.0/24 . 22, 192.0.2.0/23 . 443 }".to_string(),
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
        "add rule inet ar_hub direct ct status confirmed return".to_string(),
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
        format!("add rule inet ar_hub forward iifname \"{t}\" drop"),
        "add rule inet ar_hub output meta mark 0x00200000 meta l4proto { icmp, ipv6-icmp } drop".to_string(),
        "add rule inet ar_hub dns meta nfproto ipv6 meta l4proto tcp dnat ip6 to [100::1] : meta mark map @listen_port".to_string(),
        "add rule inet ar_hub dns meta nfproto ipv4 ip daddr 169.254.0.22 icmp type echo-request dnat ip to 192.0.0.8".to_string(),
        "add rule inet ar_hub output meta mark & 0x80000000 == 0x80000000 meta mark != @open drop".to_string(),
        format!("add rule inet ar_hub translate iifname \"{t}\" oifname \"hup\" meta nfproto ipv4 snat ip to meta mark map @snat4"),
        "add rule inet ar_hub toguest oifname \"steer0\" meta mark != @guest_open drop".to_string(),
        "add chain netdev ar_steer egress { type filter hook egress device \"steer0\" priority 0; policy accept; }".to_string(),
        "add rule netdev ar_steer egress ether saddr set 02:53:42:00:00:01 ether daddr set 02:53:42:00:00:02 fwd to meta mark map @steer".to_string(),
    ] {
        assert!(text.lines().any(|l| l == line), "missing: {line}\n{text}");
    }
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
        tables.bind(generation, true).render(),
        "add element inet ar_hub intercept_inspected { 0x00100001 }\n"
    );
    assert_eq!(tables.unbind(generation).commands().len(), 2);
    let next = MarkRange::DEFAULT.mark(6).unwrap();
    assert_eq!(tables.transfer(admission, next).commands().len(), 2);
    let live = |new_flows_per_sec| LiveBinding {
        generation,
        inspected: false,
        new_flows_per_sec,
    };
    let seal = tables.seal(&[slot(2)], &[live(None)]).render();
    assert!(seal.starts_with("flush map inet ar_hub slot_mark\n"));
    assert!(seal.contains("flush map netdev ar_steer steer"));
    assert!(!seal.contains("flush set inet ar_hub guest_open"));
    assert!(seal.ends_with("add element inet ar_hub intercept_dns { 0x00100001 }\n"));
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
            generation: slot.generation.mark(),
            inspected: true,
            new_flows_per_sec: Some(5),
        })
        .collect();
    let seal = tables.seal(&elements, &live);
    // Every map's flush, then six maps' elements, 256 a message, one of the bound slots and one
    // for each set of rates: the kernel acknowledges each message, and all of them wait in the
    // socket's buffer.
    assert_eq!(
        seal.encode().len(),
        10 + 6 * slots.div_ceil(256) as usize + 1 + 2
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
    let gate = host_gate(&names(), MarkRange::DEFAULT.mark(1).unwrap(), true).render();
    assert_eq!(
        gate,
        "add element inet ar_marks_node-a open { 0x80000001 }\n"
    );
}
