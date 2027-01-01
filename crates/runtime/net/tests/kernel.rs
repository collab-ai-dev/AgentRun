#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The encoder against a kernel: every ruleset applied in a throwaway namespace.

/// Needs Linux (network namespaces, nf_tables 6.3 or later, a dummy device) and root: it makes
/// a namespace, applies the hub's tables, a slot's build and gates, and the policy table over one
/// of another form, and checks that a refused transaction applies nothing. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn the_rulesets_apply_in_a_fresh_namespace() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::nft::model::{Command, TableRef, Transaction};
    use agentrun_net::sys::{NetNamespace, NfSocket, apply_alone};
    use agentrun_net::{
        GuestLink, HostNames, HubLimits, HubSettings, HubTables, IfName, Ipam, IpamSettings,
        MarkRange, NewDummy, PolicyTable, PolicyTableSettings, SlotElements,
    };
    use agentrun_network_policy::{Cidr, DenySet, DirectSelectors};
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
        limits: HubLimits::default(),
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let policy_settings = PolicyTableSettings {
        names: names.clone(),
        pools,
        deny: Arc::new(DenySet::new(&[], &[], &[]).unwrap()),
        marks: MarkRange::DEFAULT,
        resolver: "1.1.1.1:53".parse().unwrap(),
        direct: DirectSelectors::default(),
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
        apply_alone(
            &mut nf,
            &hub.open(admission, generation.mark(), None),
            "a gate",
        )
        .unwrap();
        apply_alone(&mut nf, &hub.close(admission, generation.mark()), "a gate").unwrap();
        // The policy table replaces whatever a start of another form left of it.
        let policy_table = TableRef::inet(names.policy_table());
        let old_chain = |command: fn(TableRef, String) -> Command| {
            let mut tx = Transaction::new();
            tx.push(Command::AddTable {
                table: policy_table.clone(),
                comment: None,
            });
            tx.push(command(policy_table.clone(), "of_another_form".into()));
            tx
        };
        let made = old_chain(|table, name| Command::AddChain {
            table,
            name,
            base: None,
        });
        apply_alone(&mut nf, &made, "a chain of another form").unwrap();
        let table = PolicyTable::new(policy_settings);
        for _ in 0..2 {
            apply_alone(&mut nf, &table.install(), "the policy table").unwrap();
        }
        let gone = old_chain(|table, name| Command::DeleteChain { table, name });
        apply_alone(&mut nf, &gone, "the chain of another form").unwrap_err();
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

/// Needs Linux (network namespaces, nf_tables) and root: a node that stops with its stock full
/// starts again, so the seal of every slot it can hold goes to the kernel as one batch, however
/// far past a socket's default send buffer. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn the_seal_of_a_full_stock_is_one_batch() {
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::nft::model::TableRef;
    use agentrun_net::sys::{NetNamespace, NfSocket, apply_alone, set_elements};
    use agentrun_net::{
        GuestLink, HostNames, HubLimits, HubSettings, HubTables, IfName, Ipam, IpamSettings,
        MarkRange, NewDummy, SlotElements,
    };
    use agentrun_network_policy::{Cidr, DirectSelectors};
    use agentrun_rtnl::NetlinkSocket;

    // Above the stock's high watermark (2,048) with as many live slots beside it.
    const SLOTS: u32 = 4_096;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-seal-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let names = HostNames::new(NodeId::parse("kernel-seal").unwrap());
    let hub = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4: Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap()),
        ipv6: Some(GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap()),
        marks: MarkRange::DEFAULT,
        limits: HubLimits::default(),
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(Cidr::parse("10.240.0.0/16").unwrap()),
        ipv6_pool: Some(Cidr::parse("fd42:7362:6e61::/48").unwrap()),
        max_network_slots: SLOTS,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let slots: Vec<SlotElements> = (0..SLOTS)
        .map(|n| SlotElements {
            tap: names.stock_tap(&format!("s{n}")),
            index: 1,
            generation: ipam.allocate(Instant::now()).unwrap(),
        })
        .collect();
    let result = namespace.run(move || {
        // The install hooks the steer device.
        let steer = IfName::new("steer0").unwrap();
        NetlinkSocket::open()
            .unwrap()
            .execute(&NewDummy {
                name: &steer,
                mtu: 1_500,
            })
            .unwrap();
        let mut nf = NfSocket::root();
        apply_alone(&mut nf, &hub.install(), "the hub's install").unwrap();
        // Twice: a later start finds the elements of the earlier one.
        for _ in 0..2 {
            apply_alone(&mut nf, &hub.seal(&slots, &[]), "the hub's seal").unwrap();
            for map in ["slot_mark", "slot_zone", "snat4", "snat6", "listen_port"] {
                let held = set_elements(&TableRef::inet("ar_hub"), map).unwrap();
                assert_eq!(held.len(), SLOTS as usize, "{map}");
            }
        }
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, `/dev/net/tun`, veth, nf_tables) and root: in a scratch
/// namespace standing in for the host's, it makes the hub over its plan, builds a slot (its TAP
/// with the queue that made it, then its elements in one transaction), binds its generation in
/// the hub's interception set, opens and closes an admission's gates, lends the queue, and
/// destroys the slot. Skipped where not root.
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
        Binding, DeleteMulticastRoute, FragmentLimits, GuestLink, HostNames, HubLimits, HubPlan,
        HubSettings, HubTables, IfName, Ipam, IpamSettings, MarkRange, SlotElements, TapSettings,
        host_gate, no_route,
    };
    use agentrun_network_policy::{Cidr, DirectSelectors};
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
        pools,
        fragments: FragmentLimits::default(),
        solicited: false,
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4,
        ipv6,
        marks: MarkRange::DEFAULT,
        limits: HubLimits::default(),
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let generation = ipam.allocate(Instant::now()).unwrap();
    let hub_names = names.clone();
    let result = scratch.run(move || {
        // The hub, made over its plan, then ensured again over what is there: with other
        // fragment limits, smaller and larger, and at last its own.
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        for memory_mib in [64, 512, plan.fragments.memory_mib] {
            let mut plan = plan.clone();
            plan.fragments.memory_mib = memory_mib;
            drop(ensure_hub(&plan, &tables).unwrap());
            let read = hub
                .run(|| {
                    [
                        "net/ipv4/ipfrag_high_thresh",
                        "net/ipv6/ip6frag_high_thresh",
                        "net/netfilter/nf_conntrack_frag6_high_thresh",
                        "net/netfilter/nf_conntrack_frag6_low_thresh",
                        "net/netfilter/nf_conntrack_frag6_timeout",
                        "net/core/somaxconn",
                    ]
                    .map(|path| {
                        let text = std::fs::read_to_string(format!("/proc/sys/{path}")).unwrap();
                        text.trim().parse::<u64>().unwrap()
                    })
                })
                .unwrap();
            let high = memory_mib << 20;
            assert_eq!(read, [high, high, high, high / 4 * 3, 2, 4_096]);
        }
        let mut rtnl = NetlinkSocket::open().unwrap();
        rtnl.link_index(hub_names.uplink_root().as_str())
            .expect("the uplink's root end is in the host's namespace");
        let threads = HubThreads::new(Arc::clone(&hub));
        let tap_settings = plan.tap();
        // A slot's build: its TAP in the hub, then its elements in one transaction.
        let tap = hub_names.stock_tap("hub-test");
        let made = tap.clone();
        let queue = threads
            .run(move || TapQueue::create(&made, tap_settings))
            .unwrap()
            .unwrap();
        assert_eq!(queue.name(), &tap);
        // Its packets go to the VMM's queue with no queue of the kernel's before it.
        let shown = tap.clone();
        let link = threads
            .run(move || {
                std::process::Command::new("ip")
                    .args(["-o", "link", "show", "dev", shown.as_str()])
                    .output()
            })
            .unwrap()
            .unwrap();
        let link = String::from_utf8(link.stdout).unwrap();
        assert!(link.contains(" qdisc noqueue "), "{link}");
        // It has lost the multicast route that the kernel gave it, which a TAP of guests that
        // solicit a router keeps. To take one that is gone is told apart from a failure.
        assert!(tap_settings.without_multicast_route);
        let keeps = hub_names.stock_tap("hub-solicits");
        let settings = TapSettings::alone(1_500);
        let keeping = threads
            .run(move || TapQueue::create(&keeps, settings))
            .unwrap()
            .unwrap();
        let routes = threads
            .run(|| {
                std::process::Command::new("ip")
                    .args(["-6", "route", "show", "table", "local", "ff00::/8"])
                    .output()
            })
            .unwrap()
            .unwrap();
        let routes = String::from_utf8(routes.stdout).unwrap();
        let of = |tap: &IfName| routes.contains(&format!(" dev {tap} "));
        assert!(of(keeping.name()) && !of(&tap), "{routes}");
        let gone = DeleteMulticastRoute {
            index: queue.index(),
        };
        let again = threads
            .run(move || NetlinkSocket::open().unwrap().execute(&gone))
            .unwrap();
        assert!(no_route(&again.unwrap_err()));
        threads.run(move || keeping.destroy()).unwrap().unwrap();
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
                .run(move || TapQueue::create(&again, tap_settings))
                .unwrap()
                .is_err()
        );
        // The generation's binding.
        apply_alone(
            &mut hub_tables,
            &tables.bind(generation.mark(), Binding::default()),
            "the interception",
        )
        .unwrap();
        // An admission's gates: the hub's, then the host's (its claim table installed first).
        let mut root_tables = NfSocket::root();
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
            &tables.open(mark, generation.mark(), Some(5)),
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
        apply_alone(
            &mut hub_tables,
            &tables.rebind(
                generation.mark(),
                Binding::default(),
                Binding {
                    inspected: true,
                    ..Binding::default()
                },
            ),
            "another profile",
        )
        .unwrap();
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

/// Needs Linux (network namespaces, nf_tables 6.3 or later) and root: in a throwaway namespace,
/// a live update's stage, commit, evidence read-back and close apply to the claim table, a later
/// install of the table keeps them, and a retired generation's evidence goes. Skipped where not
/// root.
#[cfg(target_os = "linux")]
#[test]
fn a_live_update_stages_commits_reads_its_evidence_back_and_closes() {
    use agentrun_identity::NodeId;
    use agentrun_net::sys::{NetNamespace, NfSocket, apply_alone, set_element, set_elements};
    use agentrun_net::{
        Evidence, EvidencePhase, HostNames, MarkRange, Zone, close_update, commit_update,
        forget_evidence, read_evidence, write_evidence,
    };
    use agentrun_network_policy::PolicyDigest;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-update-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let names = HostNames::new(NodeId::parse("update-test").unwrap());
    let generation = Zone::new(1).unwrap().mark();
    let result = namespace.run(move || {
        let mut nf = NfSocket::root();
        let claim = agentrun_net::Claim {
            node: names.node().clone(),
            range: MarkRange::DEFAULT,
            net_uid: 991,
        };
        let install = agentrun_net::claim_install(&names, &claim);
        apply_alone(&mut nf, &install, "the claim table").unwrap();
        let table = agentrun_net::nft::model::TableRef::inet(names.claim_table());
        let previous = MarkRange::DEFAULT.mark(1).unwrap();
        let next = MarkRange::DEFAULT.mark(2).unwrap();
        let gate = agentrun_net::host_gate(&names, previous, true);
        apply_alone(&mut nf, &gate, "the gate").unwrap();
        let staged = Evidence {
            fence: [5; 32],
            operation: [6; 16],
            revision: 2,
            mark: next,
            phase: EvidencePhase::Staged,
            digest: PolicyDigest::of(b"a policy"),
        };
        let read = || {
            read_evidence(generation, MarkRange::DEFAULT, |set, key| {
                let one = set_element(&table, set, key)?;
                // The kernel answers by the key what a listing of the whole set holds.
                let mut all = set_elements(&table, set)?.into_iter();
                assert_eq!(one, all.find(|element| element.key == key));
                Ok::<_, agentrun_net::NetError>(one)
            })
            .unwrap()
        };
        // Before the first stage, neither set holds the key; and there may be no such set.
        assert_eq!(read(), None);
        let missing = set_element(&table, "no_such_set", &[0; 4]).unwrap();
        assert_eq!(missing, None);
        // A stage sent again over what it wrote applies.
        for _ in 0..2 {
            let stage = write_evidence(&table, generation, &staged);
            apply_alone(&mut nf, &stage, "a stage").unwrap();
            assert_eq!(read(), Some(staged.clone()));
        }
        let open = || -> Vec<_> {
            let open = set_elements(&table, "open").unwrap().into_iter();
            open.map(|element| element.key).collect()
        };
        assert_eq!(open(), [previous.get().to_ne_bytes()]);
        let committed = Evidence {
            phase: EvidencePhase::Committed,
            ..staged
        };
        let commit = commit_update(&table, generation, previous, &committed);
        apply_alone(&mut nf, &commit, "a commit").unwrap();
        assert_eq!(read(), Some(committed.clone()));
        assert_eq!(open(), [next.get().to_ne_bytes()]);
        // The next start installs the table again: what it holds of an update stands.
        apply_alone(&mut nf, &install, "the claim table again").unwrap();
        assert_eq!(read(), Some(committed.clone()));
        assert_eq!(open(), [next.get().to_ne_bytes()]);
        // A close cuts both marks and records `closed`.
        let closed = Evidence {
            phase: EvidencePhase::Closed,
            ..committed
        };
        let close = close_update(&table, generation, &[previous, next], &closed);
        apply_alone(&mut nf, &close, "a close").unwrap();
        assert_eq!(read(), Some(closed));
        assert!(open().is_empty());
        let other = Zone::new(2).unwrap().mark();
        let forget = forget_evidence(&table, &[generation, other]);
        apply_alone(&mut nf, &forget, "a sweep's evidence").unwrap();
        assert_eq!(read(), None);
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, `/dev/net/tun`) and root: in a throwaway namespace, a copy of
/// one TAP's queue is held again as that TAP's queue, and a copy of another TAP's is refused.
/// Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_queue_of_another_tap_is_not_taken_back() {
    use agentrun_net::sys::{NetNamespace, TapQueue};
    use agentrun_net::{IfName, TapSettings};

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-back-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let result = namespace.run(|| {
        let first = IfName::new("artback0").unwrap();
        let second = IfName::new("artback1").unwrap();
        let a = TapQueue::create(&first, TapSettings::alone(1_500)).unwrap();
        let b = TapQueue::create(&second, TapSettings::alone(1_500)).unwrap();
        let refused = TapQueue::taken_back(&first, a.index(), b.lend().unwrap()).unwrap_err();
        assert!(
            matches!(refused, agentrun_net::NetError::Channel { .. }),
            "{refused:?}"
        );
        let held = TapQueue::taken_back(&first, a.index(), a.lend().unwrap()).unwrap();
        assert_eq!((held.name(), held.index()), (&first, a.index()));
        drop(held);
        a.destroy().unwrap();
        b.destroy().unwrap();
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, nf_tables and conntrack), `nft` and root: in a throwaway
/// namespace, guests' entries are made as the hub makes them, their zone set by a rule on the
/// original direction alone. The sweep and the purge at start find them by that zone and delete
/// them, and leave every other. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn the_sweep_and_the_purge_delete_the_entries_of_a_zone_and_no_other() {
    use std::io::Write;
    use std::net::UdpSocket;
    use std::time::{Duration, Instant};

    use agentrun_net::sys::{NetNamespace, NetlinkQuery, destroys_sockets, purge_hub, sweep_hub};
    use agentrun_net::{CtEntry, Ipam, IpamSettings, Purge, SweepPass, SweptHub};
    use agentrun_network_policy::{Cidr, Family};

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the conntrack test needs root");
        return;
    }
    let pool = Cidr::parse("10.240.0.0/16").unwrap();
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pool),
        ipv6_pool: None,
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let generations: Vec<_> = (0..3)
        .map(|_| ipam.allocate(Instant::now()).unwrap())
        .collect();
    let ruleset = format!(
        "add table inet zones
         add chain inet zones out {{ type filter hook output priority -300; policy accept; }}
         add rule inet zones out ip daddr 127.0.0.1 udp dport 20000-20199 ct original zone set {}
         add rule inet zones out ip daddr 127.0.0.1 udp dport 21000-21002 ct original zone set {}
         add rule inet zones out ip6 daddr ::1 udp dport 20000-20199 ct original zone set {}
         add chain inet zones in {{ type filter hook input priority 0; policy accept; }}
         add rule inet zones in ct state new accept
",
        generations[0].zone.get(),
        generations[1].zone.get(),
        generations[0].zone.get(),
    );
    let run = |program: &str, arguments: &[&str], input: &str| {
        let mut child = std::process::Command::new(program)
            .args(arguments)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success(), "{program} {arguments:?}");
    };
    let name = format!("artest-zone-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let result = namespace.run(|| {
        run("ip", &["link", "set", "lo", "up"], "");
        run("nft", &["-f", "-"], &ruleset);
        let guest = UdpSocket::bind("127.0.0.1:0").unwrap();
        for port in (20_000..20_130).chain(21_000..21_003).chain(22_000..22_002) {
            let _ = guest.send_to(b"x", ("127.0.0.1", port));
        }
        let guest = UdpSocket::bind("[::1]:0").unwrap();
        for port in 20_000..20_004 {
            let _ = guest.send_to(b"x", ("::1", port));
        }
        let entries = || -> Vec<CtEntry> {
            NetlinkQuery::conntrack()
                .unwrap()
                .conntrack_dump(None)
                .unwrap()
        };
        let of_v6 = || entries().iter().filter(|e| e.family == Family::V6).count();
        let in_zone = |place: usize| {
            let zone = generations[place].zone.get();
            entries()
                .iter()
                .filter(|entry| entry.zones.original == zone)
                .count()
        };
        let in_none = || {
            entries()
                .iter()
                .filter(|e| e.zones.original == 0 && e.source.is_loopback())
                .count()
        };
        // One walk of the table finds the entries of both families.
        assert_eq!((in_zone(0), in_zone(1), in_none()), (134, 3, 2));
        assert_eq!(of_v6(), 4);
        assert!(destroys_sockets().unwrap());

        let pass = SweepPass::new(vec![generations[0]]);
        let mut diag = NetlinkQuery::sock_diag().unwrap();
        let mut conntrack = NetlinkQuery::conntrack().unwrap();
        let swept = sweep_hub(&mut diag, &mut conntrack, &pass).unwrap();
        assert_eq!(swept, SweptHub::default());
        assert_eq!((in_zone(0), in_zone(1), in_none()), (0, 3, 2));
        assert_eq!(of_v6(), 0);

        // The start that holds the third generation purges the second's.
        let held = &generations[2];
        let purge = Purge::new([held.zone.get()]);
        let purged = purge_hub(&purge).unwrap();
        assert_eq!((purged.deleted, purged.refused.len()), (3, 0));
        assert_eq!((in_zone(1), in_none()), (0, 2));
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, nf_tables, conntrack), `nft` and root: in a throwaway
/// namespace, one guest holds 900 datagram flows and five open TCP connections, and another 15
/// datagram flows. A trim cuts the first to what every guest keeps, from its datagram flows
/// alone; a second trim finds nothing; and every flow goes on. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_trim_takes_from_the_guest_that_holds_the_most_and_leaves_connections() {
    use std::io::Write;
    use std::net::{TcpListener, TcpStream, UdpSocket};

    use agentrun_net::sys::{NetNamespace, NetlinkQuery};
    use agentrun_net::{TRIM_KEEPS, trim_hub};
    use agentrun_network_policy::Family;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the trim test needs root");
        return;
    }
    let ruleset = "add table inet zones
        add chain inet zones out { type filter hook output priority -300; policy accept; }
        add rule inet zones out udp dport 20000-20999 ct original zone set 1
        add rule inet zones out tcp dport 30000 ct original zone set 1
        add rule inet zones out udp dport 21000-21099 ct original zone set 2
";
    let name = format!("artest-trim-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let result = namespace.run(|| {
        let up = std::process::Command::new("ip")
            .args(["link", "set", "lo", "up"])
            .status()
            .unwrap();
        assert!(up.success());
        let mut nft = std::process::Command::new("nft")
            .args(["-f", "-"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = nft.stdin.take().unwrap();
        input.write_all(ruleset.as_bytes()).unwrap();
        drop(input);
        assert!(nft.wait().unwrap().success());
        // One socket takes every datagram: a listener for each port would be a thousand.
        let sink = UdpSocket::bind("127.0.0.1:19999").unwrap();
        sink.set_nonblocking(true).unwrap();
        let guest = UdpSocket::bind("127.0.0.1:0").unwrap();
        for port in (20_000..20_900).chain(21_000..21_015) {
            let _ = guest.send_to(b"x", ("127.0.0.1", port));
        }
        let listener = TcpListener::bind("127.0.0.1:30000").unwrap();
        let mut connections: Vec<(TcpStream, TcpStream)> = (0..5)
            .map(|_| {
                let near = TcpStream::connect("127.0.0.1:30000").unwrap();
                (near, listener.accept().unwrap().0)
            })
            .collect();
        let held = || {
            let entries = NetlinkQuery::conntrack()
                .unwrap()
                .conntrack_dump(Some(Family::V4))
                .unwrap();
            let count = |zone: u16, tcp: bool| {
                entries
                    .iter()
                    .filter(|e| e.zones.original == zone && e.tcp_state.is_some() == tcp)
                    .count() as u64
            };
            [count(1, false), count(1, true), count(2, false)]
        };
        assert_eq!(held(), [900, 5, 15]);
        let mut dumps = NetlinkQuery::conntrack().unwrap();
        let mut deletes = NetlinkQuery::conntrack().unwrap();
        let trimmed = trim_hub(&mut dumps, &mut deletes, 920).unwrap();
        assert_eq!(trimmed.deleted, 900 - TRIM_KEEPS);
        assert_eq!(trimmed.level, TRIM_KEEPS);
        assert_eq!(trimmed.zones, [(1, 900 - TRIM_KEEPS)]);
        assert_eq!(held(), [TRIM_KEEPS, 5, 15]);
        let again = trim_hub(&mut dumps, &mut deletes, 920).unwrap();
        assert_eq!((again.deleted, again.zones.len()), (0, 0));
        // The next datagram of a flow makes its entry again, and the connections carry on.
        for port in 20_000..20_900 {
            let _ = guest.send_to(b"x", ("127.0.0.1", port));
        }
        assert_eq!(held()[0], 900);
        for (near, far) in &mut connections {
            near.write_all(b"y").unwrap();
            let mut byte = [0];
            std::io::Read::read_exact(far, &mut byte).unwrap();
        }
        drop(sink);
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (a TUN driver, network namespaces, nf_tables 6.3 or later) and root: two guests of
/// one hub, each a TAP that frames are written to as a VMM writes them, under limits a test
/// reaches. One spends its rates; the hub keeps no entry of what it refused, a flow under way is
/// never held up, and its neighbour opens what it wants. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_opens_flows_at_its_rate_and_its_neighbour_does_not_notice() {
    use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::sys::{
        HubThreads, NetNamespace, NetlinkQuery, NfSocket, TapQueue, apply_alone, ensure_hub,
    };
    use agentrun_net::{
        Binding, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GuestLink, HostNames, HubLimits, HubPlan,
        HubSettings, HubTables, IfName, Ipam, IpamSettings, LISTENER4, MarkRange, SlotElements,
        SlotGeneration, look_at_hub,
    };
    use agentrun_network_policy::{Cidr, DirectSelectors, Family};

    /// A frame of a guest with its virtio-net header: `segment` of `protocol` from the guest's
    /// address to `to`, with checksums.
    fn frame(protocol: u8, to: Ipv4Addr, segment: &[u8]) -> Vec<u8> {
        fn sum(parts: &[&[u8]]) -> u16 {
            let mut total = 0u32;
            for part in parts {
                for pair in part.chunks(2) {
                    let low = pair.get(1).copied().unwrap_or(0);
                    total += u32::from(u16::from_be_bytes([pair[0], low]));
                }
            }
            while total > 0xffff {
                total = (total & 0xffff) + (total >> 16);
            }
            !(total as u16)
        }
        let from = Ipv4Addr::new(169, 254, 0, 21);
        let mut segment = segment.to_vec();
        let (place, pseudo) = match protocol {
            1 => (2, Vec::new()),
            _ => {
                let mut pseudo = [from.octets(), to.octets()].concat();
                pseudo.extend_from_slice(&[0, protocol]);
                pseudo.extend_from_slice(&(segment.len() as u16).to_be_bytes());
                (if protocol == 6 { 16 } else { 6 }, pseudo)
            }
        };
        let check = sum(&[&pseudo, &segment]);
        segment[place..place + 2].copy_from_slice(&check.to_be_bytes());
        let mut ip = vec![0x45, 0];
        ip.extend_from_slice(&(20 + segment.len() as u16).to_be_bytes());
        ip.extend_from_slice(&[0, 0, 0x40, 0, 64, protocol, 0, 0]);
        ip.extend_from_slice(&from.octets());
        ip.extend_from_slice(&to.octets());
        let check = sum(&[&ip]);
        ip[10..12].copy_from_slice(&check.to_be_bytes());
        let mut out = vec![0u8; 12];
        out.extend_from_slice(&GATEWAY_MAC);
        out.extend_from_slice(&GUEST_MAC);
        out.extend_from_slice(&[8, 0]);
        out.extend_from_slice(&ip);
        out.extend_from_slice(&segment);
        out
    }
    fn syn(from: u16) -> Vec<u8> {
        let mut segment = [from.to_be_bytes(), 443u16.to_be_bytes()].concat();
        segment.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0x50, 2, 0xff, 0xff, 0, 0, 0, 0]);
        frame(6, Ipv4Addr::new(198, 51, 100, 7), &segment)
    }
    fn datagram(from: u16) -> Vec<u8> {
        let mut segment = [from.to_be_bytes(), 53u16.to_be_bytes()].concat();
        segment.extend_from_slice(&[0, 9, 0, 0, b'x']);
        frame(17, Ipv4Addr::new(198, 51, 100, 7), &segment)
    }

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the rate test needs root");
        return;
    }
    let pid = std::process::id();
    let scratch_name = format!("artest-rate-{pid}");
    let scratch = NetNamespace::create(&scratch_name).unwrap();
    let names = HostNames::new(NodeId::parse(&format!("ratetest{pid}")).unwrap());
    let hub_path = format!("/run/netns/{}", names.hub());
    let pool = Cidr::parse("10.240.0.0/16").unwrap();
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pool),
        ipv6_pool: None,
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let ipv4 = Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap());
    let plan = HubPlan {
        names: names.clone(),
        mtu: 1_500,
        uplink: ipam.uplink(),
        ipv4,
        ipv6: None,
        pools: vec![pool],
        fragments: FragmentLimits::default(),
        solicited: false,
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4,
        ipv6: None,
        marks: MarkRange::DEFAULT,
        limits: HubLimits {
            flows_per_second: 5,
            flow_burst: 20,
            ..HubLimits::default()
        },
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let hub_names = names.clone();
    let result = scratch.run(move || {
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        // A second start over a living hub: the sets, the counters and the rules are there.
        drop(ensure_hub(&plan, &tables).unwrap());
        let threads = HubThreads::new(Arc::clone(&hub));
        let tap_settings = plan.tap();
        let mut hub_tables = NfSocket::hub(hub_path.clone(), hub.identity());
        let mut next_tables = NfSocket::hub(hub_path.clone(), hub.identity());
        let hub_rules = tables.clone();
        let mut slot = |name: &str,
                        own: Option<u32>|
         -> (TapQueue, SlotGeneration, UdpSocket, socket2::Socket) {
            let generation = ipam.allocate(Instant::now()).unwrap();
            let tap: IfName = hub_names.stock_tap(name);
            let queue = threads
                .run(move || TapQueue::create(&tap, tap_settings))
                .unwrap()
                .unwrap();
            let elements = SlotElements {
                tap: queue.name().clone(),
                index: queue.index(),
                generation,
            };
            let mark = generation.mark();
            let admission = MarkRange::DEFAULT
                .mark(generation.zone.get().into())
                .unwrap();
            apply_alone(&mut hub_tables, &tables.build(&elements), "a build").unwrap();
            apply_alone(
                &mut hub_tables,
                &tables.bind(mark, Binding::default()),
                "a bind",
            )
            .unwrap();
            apply_alone(
                &mut hub_tables,
                &tables.open(admission, mark, own),
                "the gates",
            )
            .unwrap();
            // The generation's two listeners, as a worker binds them. A connection nobody takes is
            // answered by a reset, and the hub drops its entry with it.
            let address = SocketAddrV4::new(LISTENER4, generation.listener_port());
            let (accepts, listener) = threads
                .run(move || {
                    let bound = |kind| {
                        let socket =
                            socket2::Socket::new(socket2::Domain::IPV4, kind, None).unwrap();
                        socket.set_mark(admission.get()).unwrap();
                        socket.set_ip_transparent_v4(true).unwrap();
                        socket.bind(&address.into()).unwrap();
                        socket
                    };
                    let accepts = bound(socket2::Type::STREAM);
                    accepts.listen(64).unwrap();
                    (accepts, UdpSocket::from(bound(socket2::Type::DGRAM)))
                })
                .unwrap();
            listener.set_nonblocking(true).unwrap();
            (queue, generation, listener, accepts)
        };
        let (a, a_generation, a_listener, _a_accepts) = slot("rate-a", None);
        let (b, b_generation, _b_listener, _b_accepts) = slot("rate-b", None);
        // C has a rate of its own, below the node's.
        let (c, c_generation, c_listener, _c_accepts) = slot("rate-c", Some(1));
        let send = |queue: &TapQueue, frame: &[u8]| {
            assert_eq!(rustix::io::write(queue.fd(), frame).unwrap(), frame.len());
        };
        let received =
            |listener: &UdpSocket| std::iter::from_fn(|| listener.recv(&mut [0; 16]).ok()).count();
        let mut query = threads.run(NetlinkQuery::conntrack).unwrap().unwrap();
        let mut entries = |generation: &SlotGeneration, tcp: bool| {
            let zone = generation.zone.get();
            let all = query.conntrack_dump(Some(Family::V4)).unwrap();
            all.iter()
                .filter(|e| e.zones.original == zone && e.tcp_state.is_some() == tcp)
                .count()
        };

        // One flow with no answer sends on: only its first packet is a new flow.
        for _ in 0..200 {
            send(&a, &datagram(9_000));
        }
        assert_eq!(received(&a_listener), 200);
        assert_eq!(entries(&a_generation, false), 1);
        // A opens 40 connections, then sends from 40 ports: each has its own rate.
        for port in 10_000..10_040 {
            send(&a, &syn(port));
        }
        let opened = entries(&a_generation, true);
        assert!((20..=30).contains(&opened), "{opened} connections");
        for port in 10_000..10_040 {
            send(&a, &datagram(port));
        }
        let passed = received(&a_listener);
        assert!((19..=30).contains(&passed), "{passed} datagrams");
        assert_eq!(entries(&a_generation, false), 1 + passed);
        // The flow of before still sends.
        send(&a, &datagram(9_000));
        assert_eq!(received(&a_listener), 1);
        // B opens what it wants.
        for port in 10_000..10_010 {
            send(&b, &syn(port));
        }
        assert_eq!(entries(&b_generation, true), 10);
        // C gets four seconds of its own rate at once, and no more.
        for port in 10_000..10_015 {
            send(&c, &syn(port));
        }
        let held = entries(&c_generation, true);
        assert!((4..=6).contains(&held), "{held} connections");
        for port in 10_000..10_015 {
            send(&c, &datagram(port));
        }
        let heard = received(&c_listener);
        assert!((4..=6).contains(&heard), "{heard} datagrams");

        let mut looks = threads.run(NetlinkQuery::conntrack).unwrap().unwrap();
        let look = look_at_hub(&mut looks).unwrap();
        assert_eq!(look.refused_tcp, (40 - opened + 15 - held) as u64);
        assert_eq!(look.refused_datagrams, (40 - passed + 15 - heard) as u64);
        let refused_taps: std::collections::BTreeSet<_> =
            look.refused_taps.iter().cloned().collect();
        let expected = [&a, &c].map(|queue| queue.name().to_string());
        assert_eq!(refused_taps, expected.into());
        assert!(look.fill.entries >= (opened + passed + 11) as u64);
        // C's slot goes to the next run, whose generation has the same mark: it has the node's
        // rate, since the close took C's own.
        let c_mark = c_generation.mark();
        let c_admission = MarkRange::DEFAULT
            .mark(c_generation.zone.get().into())
            .unwrap();
        let gates = [
            hub_rules.close(c_admission, c_mark),
            hub_rules.open(c_admission, c_mark, None),
        ];
        for gate in &gates {
            apply_alone(&mut next_tables, gate, "the next run's gates").unwrap();
        }
        for port in 12_000..12_015 {
            send(&c, &syn(port));
        }
        assert_eq!(entries(&c_generation, true), held + 15);
        // A's rate comes back.
        std::thread::sleep(Duration::from_millis(1_100));
        for port in 11_000..11_003 {
            send(&a, &syn(port));
        }
        assert_eq!(entries(&a_generation, true), opened + 3);
        assert_eq!(
            look_at_hub(&mut looks).unwrap().refused_tcp,
            look.refused_tcp
        );

        let read = hub
            .run(|| {
                [
                    "syn_sent",
                    "syn_recv",
                    "time_wait",
                    "fin_wait",
                    "close_wait",
                ]
                .map(|state| {
                    let path = format!("/proc/sys/net/netfilter/nf_conntrack_tcp_timeout_{state}");
                    let text = std::fs::read_to_string(path).unwrap();
                    text.trim().parse::<u32>().unwrap()
                })
            })
            .unwrap();
        assert_eq!(read, [30, 30, 30, 120, 60]);
        for queue in [a, b, c] {
            threads.run(move || queue.destroy()).unwrap().unwrap();
        }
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

/// Needs Linux (a TUN driver, network namespaces, nf_tables 6.3 or later) and root: a guest asks
/// for the hub's addresses in the name of neighbours it made up, announces them, and sends to as
/// many. The kernel's neighbour table is one for the whole host, so the hub must learn none.
/// Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_s_made_up_neighbours_reach_no_table_of_the_host() {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_identity::NodeId;
    use agentrun_net::sys::{
        HubThreads, NetNamespace, NfSocket, TapQueue, apply_alone, ensure_hub,
    };
    use agentrun_net::{
        Binding, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GuestLink, HostNames, HubLimits, HubPlan,
        HubSettings, HubTables, IfName, Ipam, IpamSettings, LISTENER4, LISTENER6, MarkRange,
        SlotElements,
    };
    use agentrun_network_policy::{Cidr, DirectSelectors};

    /// More than the kernel holds for a host whose limits nobody raised.
    const MADE_UP: u16 = 2_000;

    fn ethernet(to: [u8; 6], kind: u16, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 12];
        out.extend_from_slice(&to);
        out.extend_from_slice(&GUEST_MAC);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }
    /// An ARP packet: `from` asks for `to` (1), or tells that it has its address (2).
    fn arp(operation: u16, from: Ipv4Addr, to: Ipv4Addr) -> Vec<u8> {
        let mut packet = vec![0, 1, 8, 0, 6, 4];
        packet.extend_from_slice(&operation.to_be_bytes());
        packet.extend_from_slice(&GUEST_MAC);
        packet.extend_from_slice(&from.octets());
        packet.extend_from_slice(&[0; 6]);
        packet.extend_from_slice(&to.octets());
        ethernet([0xff; 6], 0x0806, &packet)
    }
    fn sum(parts: &[&[u8]]) -> [u8; 2] {
        let mut total = 0u32;
        for part in parts {
            for pair in part.chunks(2) {
                let low = pair.get(1).copied().unwrap_or(0);
                total += u32::from(u16::from_be_bytes([pair[0], low]));
            }
        }
        while total > 0xffff {
            total = (total & 0xffff) + (total >> 16);
        }
        (!(total as u16)).to_be_bytes()
    }
    /// A neighbour message of `from` about `target`: a solicitation (135) or an advertisement
    /// (136) that overrides, with the guest's link address.
    fn discovery(kind: u8, from: Ipv6Addr, to: Ipv6Addr, target: Ipv6Addr) -> Vec<u8> {
        let (flags, option) = if kind == 136 { (0x20, 2) } else { (0, 1) };
        let mut message = vec![kind, 0, 0, 0, flags, 0, 0, 0];
        message.extend_from_slice(&target.octets());
        message.extend_from_slice(&[option, 1]);
        message.extend_from_slice(&GUEST_MAC);
        let length = (message.len() as u16).to_be_bytes();
        let pseudo = [
            &from.octets()[..],
            &to.octets(),
            &[0, 0],
            &length,
            &[0, 0, 0, 58],
        ]
        .concat();
        let check = sum(&[&pseudo, &message]);
        message[2..4].copy_from_slice(&check);
        let mut packet = vec![0x60, 0, 0, 0];
        packet.extend_from_slice(&length);
        packet.extend_from_slice(&[58, 255]);
        packet.extend_from_slice(&from.octets());
        packet.extend_from_slice(&to.octets());
        packet.extend_from_slice(&message);
        ethernet(GATEWAY_MAC, 0x86dd, &packet)
    }
    /// A datagram of the guest to `to`.
    fn datagram(from: Ipv4Addr, to: Ipv4Addr) -> Vec<u8> {
        let mut packet = vec![0x45, 0, 0, 29, 0, 0, 0x40, 0, 64, 17, 0, 0];
        packet.extend_from_slice(&from.octets());
        packet.extend_from_slice(&to.octets());
        let check = sum(&[&packet]);
        packet[10..12].copy_from_slice(&check);
        // No checksum of its own, which IPv4 allows.
        packet.extend_from_slice(&[0x23, 0x28, 0, 53, 0, 9, 0, 0, b'x']);
        ethernet(GATEWAY_MAC, 0x0800, &packet)
    }
    /// The entries of the calling thread's namespace, permanent ones and those that failed too.
    fn neighbours() -> Vec<String> {
        let mut entries = Vec::new();
        for family in ["-4", "-6"] {
            let shown = std::process::Command::new("ip")
                .args([family, "neigh", "show", "nud", "all"])
                .output()
                .unwrap();
            assert!(shown.status.success(), "{shown:?}");
            let text = String::from_utf8(shown.stdout).unwrap();
            entries.extend(text.lines().map(str::to_owned));
        }
        entries
    }

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the neighbour test needs root");
        return;
    }
    let pid = std::process::id();
    let scratch_name = format!("artest-neigh-{pid}");
    let scratch = NetNamespace::create(&scratch_name).unwrap();
    let names = HostNames::new(NodeId::parse(&format!("neightest{pid}")).unwrap());
    let hub_path = format!("/run/netns/{}", names.hub());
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
    let ipv4 = Some(GuestLink::of(Cidr::parse("169.254.0.20/30").unwrap()).unwrap());
    let ipv6 = Some(GuestLink::of(Cidr::parse("fd42:7362:6e62:ffff::/126").unwrap()).unwrap());
    let plan = HubPlan {
        names: names.clone(),
        mtu: 1_500,
        uplink: ipam.uplink(),
        ipv4,
        ipv6,
        pools,
        fragments: FragmentLimits::default(),
        solicited: false,
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4,
        ipv6,
        marks: MarkRange::DEFAULT,
        limits: HubLimits::default(),
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let hub_names = names.clone();
    let result = scratch.run(move || {
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        let threads = HubThreads::new(Arc::clone(&hub));
        let tap_settings = plan.tap();
        let mut hub_tables = NfSocket::hub(hub_path.clone(), hub.identity());
        let generation = ipam.allocate(Instant::now()).unwrap();
        let tap: IfName = hub_names.stock_tap("neigh");
        let queue = threads
            .run(move || TapQueue::create(&tap, tap_settings))
            .unwrap()
            .unwrap();
        let elements = SlotElements {
            tap: queue.name().clone(),
            index: queue.index(),
            generation,
        };
        let mark = generation.mark();
        let admission = MarkRange::DEFAULT.mark(1).unwrap();
        for (batch, what) in [
            (tables.build(&elements), "a build"),
            (tables.bind(mark, Binding::default()), "a bind"),
            (tables.open(admission, mark, None), "the gates"),
        ] {
            apply_alone(&mut hub_tables, &batch, what).unwrap();
        }
        let of_hub = || {
            let mut entries = threads.run(neighbours).unwrap();
            entries.sort();
            entries
        };
        let (hub_before, host_before) = (of_hub(), neighbours());
        assert!(
            !hub_before.is_empty(),
            "the uplink's and the steer device's"
        );
        let send = |frame: &[u8]| {
            assert_eq!(rustix::io::write(queue.fd(), frame).unwrap(), frame.len());
        };
        let guest4 = Ipv4Addr::new(169, 254, 0, 21);
        let gateway4 = Ipv4Addr::new(169, 254, 0, 22);
        let gateway6: Ipv6Addr = "fd42:7362:6e62:ffff::2".parse().unwrap();
        for at in 0..MADE_UP {
            let [high, low] = at.to_be_bytes();
            let made4 = Ipv4Addr::new(169, 254, 64 + high, low);
            let made6 = Ipv6Addr::new(0xfd42, 0x7362, 0x6e62, 0xffff, 0, 0, 1, at);
            for to in [gateway4, LISTENER4] {
                send(&arp(1, made4, to));
                send(&arp(2, made4, to));
            }
            // An announcement of itself, which names no other.
            send(&arp(1, made4, made4));
            for to in [gateway6, LISTENER6] {
                send(&discovery(135, made6, to, to));
                send(&discovery(136, made6, to, made6));
            }
            send(&datagram(guest4, made4));
        }
        assert_eq!(of_hub(), hub_before);
        assert_eq!(neighbours(), host_before);
        threads.run(move || queue.destroy()).unwrap().unwrap();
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

/// Needs Linux (network namespaces, nf_tables, socket marks) and root: in a namespace of its own,
/// with 127.0.0.0/8 in the deny set as on every node and a resolver there, what a socket with an
/// admission mark reaches. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_marked_socket_reaches_no_denied_address_but_the_two_that_workers_need() {
    use std::net::UdpSocket;
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_identity::NodeId;
    use agentrun_net::nft::model::TableRef;
    use agentrun_net::sys::{NetNamespace, NetlinkQuery, NfSocket, apply_alone};
    use agentrun_net::{DENIED_DIALS, HostNames, MarkRange, PolicyTable, PolicyTableSettings};
    use agentrun_network_policy::{Cidr, DenySet, DirectSelectors, FORWARD_SOURCE};
    use agentrun_rtnl::{LinkRequest, NetlinkSocket};

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-out-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let names = HostNames::new(NodeId::parse("kernel-out").unwrap());
    let result = namespace.run(move || {
        NetlinkSocket::open()
            .unwrap()
            .execute(&LinkRequest {
                index: 1,
                up: Some(true),
                mtu: None,
                ipv6_addr_gen_mode: None,
            })
            .unwrap();
        let open = Cidr::parse("10.9.0.0/16").unwrap();
        let settings = PolicyTableSettings {
            names: names.clone(),
            pools: vec![Cidr::parse("10.240.0.0/16").unwrap()],
            deny: Arc::new(DenySet::new(&[open], &[], &[]).unwrap()),
            marks: MarkRange::DEFAULT,
            resolver: "127.0.0.2:5353".parse().unwrap(),
            direct: DirectSelectors::default(),
        };
        let table = PolicyTable::new(settings);
        let mut nf = NfSocket::root();
        // Twice, as a later start installs it over what is there.
        for _ in 0..2 {
            apply_alone(&mut nf, &table.install(), "the policy table").unwrap();
        }
        let worker = MarkRange::DEFAULT.mark(1).unwrap().get();
        let arrives = |mark: u32, source: std::net::Ipv4Addr, to: &str| {
            let server = UdpSocket::bind(to).unwrap();
            server
                .set_read_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            let client = UdpSocket::bind((source, 0)).unwrap();
            socket2::SockRef::from(&client).set_mark(mark).unwrap();
            let _ = client.send_to(b"x", to);
            server.recv(&mut [0; 8]).is_ok()
        };
        let any = std::net::Ipv4Addr::UNSPECIFIED;
        assert!(!arrives(worker, any, "127.0.0.1:2049"));
        assert!(arrives(worker, FORWARD_SOURCE, "127.0.0.1:2049"));
        assert!(arrives(worker, any, "127.0.0.2:5353"));
        assert!(!arrives(worker, any, "127.0.0.2:53"));
        // The host's own, and a mark that is no admission's.
        assert!(arrives(0, any, "127.0.0.1:2049"));
        assert!(arrives(1, any, "127.0.0.1:2049"));
        let counters = NetlinkQuery::conntrack()
            .unwrap()
            .counters(&TableRef::inet(names.policy_table()))
            .unwrap();
        assert_eq!(counters, [(DENIED_DIALS.to_owned(), 2)]);
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}

/// Needs Linux (network namespaces, nf_tables, socket marks) and root: in a namespace of its own,
/// what leaves the host under the claim table. Skipped where not root.
#[cfg(target_os = "linux")]
#[test]
fn a_worker_s_packets_leave_the_host_by_an_open_mark_alone() {
    use std::net::UdpSocket;
    use std::time::Duration;

    use agentrun_identity::NodeId;
    use agentrun_net::sys::{NetNamespace, NfSocket, apply_alone};
    use agentrun_net::{HostNames, MarkRange, host_gate};
    use agentrun_rtnl::{LinkRequest, NetlinkSocket};

    const WORKER: u32 = 991;

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the kernel test needs root");
        return;
    }
    let name = format!("artest-claim-{}", std::process::id());
    let namespace = NetNamespace::create(&name).unwrap();
    let names = HostNames::new(NodeId::parse("kernel-claim").unwrap());
    let result = namespace.run(move || {
        NetlinkSocket::open()
            .unwrap()
            .execute(&LinkRequest {
                index: 1,
                up: Some(true),
                mtu: None,
                ipv6_addr_gen_mode: None,
            })
            .unwrap();
        let claim = agentrun_net::Claim {
            node: names.node().clone(),
            range: MarkRange::DEFAULT,
            net_uid: WORKER,
        };
        let mut nf = NfSocket::root();
        let install = agentrun_net::claim_install(&names, &claim);
        apply_alone(&mut nf, &install, "the claim table").unwrap();
        let [open, closed] = [1, 2].map(|index| MarkRange::DEFAULT.mark(index).unwrap());
        apply_alone(&mut nf, &host_gate(&names, open, true), "the gate").unwrap();

        // A socket is of the account of the thread that made it.
        let socket = |account: u32, mark: u32| {
            let bind = move || {
                let account = rustix::process::Uid::from_raw(account);
                rustix::thread::set_thread_res_uid(account, account, account).unwrap();
                UdpSocket::bind("127.0.0.1:0").unwrap()
            };
            let socket = std::thread::spawn(bind).join().unwrap();
            let wait = Some(Duration::from_millis(200));
            socket.set_read_timeout(wait).unwrap();
            socket2::SockRef::from(&socket).set_mark(mark).unwrap();
            socket
        };
        let arrives = |account: u32, mark: u32| {
            let server = socket(0, 0);
            let client = socket(account, mark);
            let _ = client.send_to(b"x", server.local_addr().unwrap());
            server.recv(&mut [0; 8]).is_ok()
        };
        assert!(arrives(WORKER, open.get()));
        assert!(!arrives(WORKER, closed.get()));
        assert!(!arrives(WORKER, 0));
        // The mark decides, whoever sends with it; what other accounts send without one is theirs.
        assert!(!arrives(0, closed.get()));
        assert!(arrives(0, 0));
        // The worker's account answers what it was asked, as on its metrics' port.
        let (server, client) = (socket(WORKER, 0), socket(0, 0));
        client.send_to(b"?", server.local_addr().unwrap()).unwrap();
        let (_, asked) = server.recv_from(&mut [0; 8]).unwrap();
        server.send_to(b"!", asked).unwrap();
        assert!(client.recv(&mut [0; 8]).is_ok());

        apply_alone(&mut nf, &host_gate(&names, open, false), "the gate").unwrap();
        assert!(!arrives(WORKER, open.get()));
    });
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
    result.unwrap();
}
