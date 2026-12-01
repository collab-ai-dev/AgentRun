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
