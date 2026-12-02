#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The encoder against a kernel: every ruleset applied in a throwaway namespace.

/// Needs Linux (network namespaces, nf_tables 6.3 or later, a dummy device) and root: it makes
/// a namespace, applies the hub's tables, a slot's build and gates, the policy table, a bind,
/// and checks that a refused transaction applies nothing. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn the_rulesets_apply_in_a_fresh_namespace() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::nft::model::{Command, TableRef, Transaction};
    use agentrun_net::sys::{NetNamespace, NfSocket, apply_alone};
    use agentrun_net::{
        Binding, GuestLink, HostNames, HubLimits, HubSettings, HubTables, IfName, Ipam,
        IpamSettings, MarkRange, NewDummy, PolicyTable, PolicyTableSettings, SlotElements,
        TrustedDirect,
    };
    use agentrun_network_policy::{CanonicalPolicy, Cidr, DenySet};
    use agentrun_rtnl::NetlinkSocket;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let names = HostNames::new(NodeId::parse("kernel-test").unwrap());
    let pools = vec![
        Cidr::parse("10.240.0.0/16").unwrap(),
        Cidr::parse("fd42:7362:6e61::/48").unwrap(),
    ];
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pools[0]),
        ipv6_pool: Some(pools[1]),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let generation = ipam.allocate(Instant::now()).unwrap();
    let hub = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4: Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap()),
        ipv6: Some(GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap()),
        marks: MarkRange::DEFAULT,
        direct: TrustedDirect::default(),
        limits: HubLimits::default(),
    });
    let policy_settings = PolicyTableSettings {
        names: names.clone(),
        pools,
        masquerade_v4: true,
        masquerade_v6: true,
        nat64: Vec::new(),
        deny: Arc::new(DenySet::new(&[], &[]).unwrap()),
    };
    let result = namespace.run(move || {
        let mut rtnl = NetlinkSocket::open().unwrap();
        let steer = IfName::new("steer0").unwrap();
        rtnl.execute(&NewDummy {
            name: &steer,
            mtu: 1_500,
        })
        .unwrap();
        let index = rtnl.link_index("steer0").unwrap();
        let mut nf = NfSocket::root();
        apply_alone(&mut nf, &hub.install(), "the hub's install").unwrap();
        // A second install over what is there keeps working.
        apply_alone(&mut nf, &hub.install(), "the hub's install again").unwrap();
        let slot = SlotElements {
            tap: names.stock_tap("kernel"),
            index,
            generation,
        };
        apply_alone(&mut nf, &hub.build(&slot), "a slot's build").unwrap();
        let admission = MarkRange::DEFAULT.mark(1).unwrap();
        apply_alone(&mut nf, &hub.open(admission, generation.mark()), "a gate").unwrap();
        apply_alone(&mut nf, &hub.close(admission, generation.mark()), "a gate").unwrap();
        let mut table = PolicyTable::new(policy_settings);
        apply_alone(&mut nf, &table.install(), "the policy table").unwrap();
        let document = CanonicalPolicy::from_json(
            br#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["198.51.100.0/24"], "ports": [{"first": 443, "last": 443}]}]}, "deny": [{"transport": "any", "cidrs": ["203.0.113.0/24"]}]}"#,
        )
        .unwrap();
        let binding = Binding {
            generation,
            digest: *document.digest(),
            restrictions: vec![Arc::new(document)],
            grants: None,
        };
        let plan = table.plan_bind(&binding);
        apply_alone(&mut nf, &plan.full, "a bind").unwrap();
        table.bound(&binding);
        let (unbind, _) = table.unbind(&generation);
        apply_alone(&mut nf, &unbind, "an unbind").unwrap();
        // A refused transaction applies nothing and answers the kernel's errno.
        let mut refused = Transaction::new();
        refused.push(Command::DeleteChain {
            table: TableRef::inet("ar_hub"),
            name: "no_such_chain".into(),
        });
        let error = apply_alone(&mut nf, &refused, "a refused delete").unwrap_err();
        assert!(error.errno().is_some());
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, `/dev/net/tun`, veth, nf_tables) and root: in a scratch
/// namespace standing in for the host's, it makes the hub over its plan, builds a slot (its TAP
/// with the queue that made it, then its elements in one transaction), binds its generation in
/// the policy table and the hub's interception set, opens and closes an admission's gates,
/// lends the queue, and destroys the slot. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_hub_and_a_slot_are_built_in_a_scratch_namespace_and_a_generation_binds() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::sys::{
        HubThreads, NetNamespace, NfSocket, TapQueue, apply_alone, ensure_hub,
    };
    use agentrun_net::{
        Binding, FragmentLimits, GuestLink, HostNames, HubLimits, HubPlan, HubSettings, HubTables,
        Ipam, IpamSettings, MarkRange, PolicyTable, PolicyTableSettings, SlotElements,
        TrustedDirect, host_gate,
    };
    use agentrun_network_policy::{CanonicalPolicy, Cidr, DenySet};
    use agentrun_rtnl::NetlinkSocket;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the hub test needs root");
        return;
    }
    let pid = std::process::id();
    let scratch_name = format!("artest-host-{pid}");
    let scratch = NetNamespace::create(&scratch_name).unwrap();
    let names = HostNames::new(NodeId::parse(&format!("hubtest{pid}")).unwrap());
    let hub_path = format!("/run/netns/{}", names.hub());
    let pools = vec![
        Cidr::parse("10.240.0.0/16").unwrap(),
        Cidr::parse("fd42:7362:6e61::/48").unwrap(),
    ];
    let ipam_settings = IpamSettings {
        ipv4_pool: Some(pools[0]),
        ipv6_pool: Some(pools[1]),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    };
    let mut ipam = Ipam::new(&ipam_settings).unwrap();
    let ipv4 = Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap());
    let ipv6 = Some(GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap());
    let plan = HubPlan {
        names: names.clone(),
        mtu: 1_500,
        uplink: ipam.uplink(),
        ipv4,
        ipv6,
        pools: pools.clone(),
        fragments: FragmentLimits::default(),
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4,
        ipv6,
        marks: MarkRange::DEFAULT,
        direct: TrustedDirect::default(),
        limits: HubLimits::default(),
    });
    let policy_settings = PolicyTableSettings {
        names: names.clone(),
        pools,
        masquerade_v4: true,
        masquerade_v6: true,
        nat64: Vec::new(),
        deny: Arc::new(DenySet::new(&[], &[]).unwrap()),
    };
    let generation = ipam.allocate(Instant::now()).unwrap();
    let hub_names = names.clone();
    let result = scratch.run(move || {
        // The hub, made over its plan, then ensured again over what is there.
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        drop(ensure_hub(&plan, &tables).unwrap());
        let mut rtnl = NetlinkSocket::open().unwrap();
        rtnl.link_index(hub_names.uplink_root().as_str())
            .expect("the uplink's root end is in the host's namespace");
        let threads = HubThreads::new(Arc::clone(&hub));
        // A slot's build: its TAP in the hub, then its elements in one transaction.
        let tap = hub_names.stock_tap("hub-test");
        let made = tap.clone();
        let queue = threads
            .run(move || TapQueue::create(&made, 1_500))
            .unwrap()
            .unwrap();
        assert_eq!(queue.name(), &tap);
        let slot = SlotElements {
            tap: tap.clone(),
            index: queue.index(),
            generation,
        };
        let mut hub_tables = NfSocket::hub(hub_path.clone(), hub.identity());
        apply_alone(&mut hub_tables, &tables.build(&slot), "a slot's build").unwrap();
        // A second build of the same name is refused: no link resolves a missing name.
        let again = tap.clone();
        assert!(
            threads
                .run(move || TapQueue::create(&again, 1_500))
                .unwrap()
                .is_err()
        );
        // The generation's binding: the policy table's elements and the interception set.
        let mut root_tables = NfSocket::root();
        let mut policy = PolicyTable::new(policy_settings);
        apply_alone(&mut root_tables, &policy.install(), "the policy table").unwrap();
        let document =
            CanonicalPolicy::from_json(br#"{"allow": {"mode": "unrestricted"}, "deny": []}"#)
                .unwrap();
        let binding = Binding {
            generation,
            digest: *document.digest(),
            restrictions: vec![Arc::new(document)],
            grants: None,
        };
        apply_alone(&mut root_tables, &policy.plan_bind(&binding).full, "a bind").unwrap();
        policy.bound(&binding);
        apply_alone(
            &mut hub_tables,
            &tables.bind(generation.mark(), false),
            "the interception",
        )
        .unwrap();
        // An admission's gates: the hub's, then the host's (its claim table installed first).
        let claim = agentrun_net::Claim {
            node: hub_names.node().clone(),
            range: MarkRange::DEFAULT,
            net_uid: 990,
        };
        apply_alone(
            &mut root_tables,
            &agentrun_net::claim_install(&hub_names, &claim),
            "the claim table",
        )
        .unwrap();
        let mark = MarkRange::DEFAULT.mark(1).unwrap();
        apply_alone(
            &mut hub_tables,
            &tables.open(mark, generation.mark()),
            "gates",
        )
        .unwrap();
        apply_alone(&mut root_tables, &host_gate(&hub_names, mark, true), "gate").unwrap();
        apply_alone(
            &mut hub_tables,
            &tables.close(mark, generation.mark()),
            "gates",
        )
        .unwrap();
        apply_alone(
            &mut root_tables,
            &host_gate(&hub_names, mark, false),
            "gate",
        )
        .unwrap();
        // The VMM's copy of the queue, and the slot's destroy.
        let lent = queue.lend().unwrap();
        drop(lent);
        let (unbind, _) = policy.unbind(&generation);
        apply_alone(&mut root_tables, &unbind, "an unbind").unwrap();
        apply_alone(&mut hub_tables, &tables.destroy_slot(&slot), "a destroy").unwrap();
        threads.run(move || queue.destroy()).unwrap().unwrap();
        let gone = tap.clone();
        let lookup = threads
            .run(move || NetlinkSocket::open().unwrap().link_index(gone.as_str()))
            .unwrap();
        assert!(lookup.is_err(), "the TAP is gone");
    });
    for path in [
        format!("/run/netns/{}", names.hub()),
        format!("/run/netns/{scratch_name}"),
    ] {
        let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
        let _ = std::fs::remove_file(&path);
    }
    result.unwrap();
}
