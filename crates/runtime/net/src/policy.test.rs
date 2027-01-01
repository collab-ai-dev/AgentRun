use std::sync::Arc;

use agentrun_identity::NodeId;
use agentrun_network_policy::Cidr;

use super::*;
use crate::deny::DenySet;
use crate::marks::MarkRange;
use crate::names::HostNames;

/// A table with one selector forwards to it and back, and nothing else of the hub's.
#[test]
fn a_node_with_a_selector_forwards_a_transit_address_to_it() {
    let open = DenySet::new(&[Cidr::parse("10.0.0.0/8").unwrap()], &[], &[]).unwrap();
    let selector = "10.1.0.0/16:443".parse().unwrap();
    let table = PolicyTable::new(PolicyTableSettings {
        direct: DirectSelectors::new(vec![selector], &open, &[]).unwrap(),
        ..settings()
    });
    let text = table.install().render();
    let up = format!("av{}*", table.settings.names.tag());
    for line in [
        "add chain inet ar_policy_node-a direct\n".to_owned(),
        "add chain inet ar_policy_node-a leaves { type nat hook postrouting priority 100; policy accept; }\n".to_owned(),
        format!("add rule inet ar_policy_node-a forward iifname \"{up}\" jump direct\n"),
        format!("add rule inet ar_policy_node-a forward oifname \"{up}\" drop\n"),
        "add rule inet ar_policy_node-a direct drop\n".to_owned(),
    ] {
        assert!(text.contains(&line), "missing: {line}\n{text}");
    }
    assert!(!text.contains(&format!("forward iifname \"{up}\" drop")));
    assert!(table.install().encode().len() >= table.install().commands().len());
}

fn settings() -> PolicyTableSettings {
    PolicyTableSettings {
        names: HostNames::new(NodeId::parse("node-a").unwrap()),
        pools: vec![
            Cidr::parse("10.240.0.0/16").unwrap(),
            Cidr::parse("fd42:7362:6e61::/48").unwrap(),
        ],
        deny: Arc::new(DenySet::new(&[], &[], &[]).unwrap()),
        marks: MarkRange::DEFAULT,
        resolver: "1.1.1.1:53".parse().unwrap(),
        direct: DirectSelectors::default(),
    }
}

#[test]
fn the_install_writes_the_table_whole_and_it_names_no_sandbox() {
    let table = PolicyTable::new(settings());
    let install = table.install();
    let text = install.render();
    let up = format!("av{}*", table.settings.names.tag());
    let start = "add table inet ar_policy_node-a\ndelete table inet ar_policy_node-a\nadd table inet ar_policy_node-a\n";
    assert!(text.starts_with(start), "{text}");
    let of = |kind: &str| -> Vec<&str> {
        let start = format!("add {kind} inet ar_policy_node-a ");
        text.lines()
            .filter_map(|line| line.strip_prefix(start.as_str()))
            .collect()
    };
    assert_eq!(
        of("chain"),
        [
            "input { type filter hook input priority -500; policy accept; }",
            "forward { type filter hook forward priority -500; policy accept; }",
            "output { type filter hook output priority -300; policy accept; }",
            "from_hub",
        ]
    );
    let rules = of("rule");
    assert_eq!(
        rules[..10],
        [
            "from_hub ct state established,related accept".to_owned(),
            "from_hub meta l4proto ipv6-icmp icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept".to_owned(),
            "from_hub drop".to_owned(),
            format!("input iifname \"{up}\" jump from_hub"),
            "input iifname != \"lo\" meta nfproto ipv4 ip saddr 10.240.0.0/16 drop".to_owned(),
            "input iifname != \"lo\" meta nfproto ipv4 ip daddr 10.240.0.0/16 drop".to_owned(),
            "input iifname != \"lo\" meta nfproto ipv6 ip6 saddr fd42:7362:6e61::/48 drop".to_owned(),
            "input iifname != \"lo\" meta nfproto ipv6 ip6 daddr fd42:7362:6e61::/48 drop".to_owned(),
            format!("forward iifname \"{up}\" drop"),
            format!("forward oifname \"{up}\" drop"),
        ]
    );
    assert!(rules[10..].iter().all(|rule| rule.starts_with("output ")));
    assert_eq!(rules.len(), 13);
    // Nothing in it could hold an element of a sandbox, a policy or an update.
    assert!(of("map").is_empty() && of("set").is_empty() && of("element").is_empty());
    assert_eq!(of("counter"), ["denied_dials"]);
    // Every statement encodes.
    assert!(install.encode().len() >= install.commands().len());
}

/// What a marked packet meets on its way out, whatever the worker that sent it judged.
#[test]
fn a_worker_reaches_no_denied_destination_but_the_resolver_and_the_servers_of_live_mounts() {
    let output = |settings: PolicyTableSettings| {
        let text = PolicyTable::new(settings).install().render();
        let start = "add rule inet ar_policy_node-a output ";
        let rules = text.lines().filter_map(|line| line.strip_prefix(start));
        rules.map(str::to_owned).collect::<Vec<String>>()
    };
    let rules = output(settings());
    assert_eq!(
        rules[0], "meta mark & 0x80000000 != 0x80000000 return",
        "the only rule the host's own packets pay"
    );
    let [_, v4, v6] = &rules[..] else {
        panic!("{rules:?}")
    };
    assert!(v4.starts_with("meta nfproto ipv4 ip daddr { "), "{v4}");
    assert!(v4.contains(" 127.0.0.0/8, "), "{v4}");
    let from = "ip saddr != 127.77.0.2 counter name \"denied_dials\" drop";
    assert!(v4.ends_with(from), "{v4}");
    // The well-known form of 169.254.0.0/16 and of 10.0.0.0/8 lie in one range each.
    assert!(v6.contains(" 64:ff9b::a9fe:0/112, "), "{v6}");
    assert!(v6.contains(" 64:ff9b::a00:0/104, "), "{v6}");
    assert!(v6.ends_with("} counter name \"denied_dials\" drop"), "{v6}");

    let own = PolicyTableSettings {
        marks: MarkRange::new(0x8001_0000, 0xffff_0000).unwrap(),
        resolver: "127.0.0.53:5353".parse().unwrap(),
        ..settings()
    };
    let rules = output(own.clone());
    assert_eq!(rules[0], "meta mark & 0xffff0000 != 0x80010000 return");
    assert_eq!(
        rules[1],
        "meta nfproto ipv4 ip daddr 127.0.0.53 meta l4proto { tcp, udp } th dport 5353 accept"
    );
    assert_eq!(rules.len(), 4);
    let install = PolicyTable::new(own).install();
    assert!(install.encode().len() >= install.commands().len());
}
