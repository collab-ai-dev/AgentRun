#![allow(clippy::unwrap_used, clippy::expect_used)]
// Needs Linux (network namespaces, `/dev/net/tun`, veth, nf_tables 6.3 or later) and root: every
// test makes namespaces of its own and leaves none. Each is skipped where not root.
#![cfg(target_os = "linux")]

//! A start over what an earlier one left in the kernel: the hub's name, its uplink, the gates and
//! the listeners of runs that ended, and the host's own routes and tables beside it.

use std::net::{IpAddr, TcpListener, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::NodeId;
use agentrun_net::nft::model::{
    BaseChain, ChainType, Command, DataType, Hook, Item, SetDecl, TableRef, Transaction, Value,
};
use agentrun_net::sys::{
    NetNamespace, NfSocket, TapQueue, apply_alone, dropping_chains, ensure_hub, host_tables,
    purge_hub, remove_routes, routes_beside, set_elements,
};
use agentrun_net::{
    BatchError, BatchSender as _, Binding, Claim, DeviceRoute, FragmentLimits, GuestLink,
    HostNames, HubLimits, HubPlan, HubSettings, HubTables, IfName, Ipam, IpamSettings, LISTENER4,
    LinkSetup, LinkView, LiveBinding, MarkRange, NewDummy, Purge, SlotElements, SlotGeneration,
    UPLINK_HUB, claim_install, host_gate, prove_network, seal_host_gates,
};
use agentrun_network_policy::{Cidr, DirectSelectors};
use agentrun_rtnl::{AddressRequest, NetlinkSocket};

/// A host of a test's own: a namespace in place of the host's, and the names of one node in it.
struct Host {
    name: String,
    namespace: NetNamespace,
    plan: HubPlan,
    tables: HubTables,
    generations: Vec<SlotGeneration>,
}

/// The host of the test `of`; none where the test does not run as root.
fn host(of: &str) -> Option<Host> {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the hub's start needs root");
        return None;
    }
    let name = format!("artest-{of}-{}", std::process::id());
    let names = HostNames::new(NodeId::parse(&name).unwrap());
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
    Some(Host {
        namespace: NetNamespace::create(&name).unwrap(),
        plan: HubPlan {
            names: names.clone(),
            mtu: 1_500,
            uplink: ipam.uplink(),
            ipv4,
            ipv6,
            pools,
            fragments: FragmentLimits::default(),
            solicited: false,
        },
        tables: HubTables::new(HubSettings {
            names,
            ipv4,
            ipv6,
            marks: MarkRange::DEFAULT,
            limits: HubLimits::default(),
            direct: DirectSelectors::default(),
            node_addresses: Vec::new(),
        }),
        generations: (0..2)
            .map(|_| ipam.allocate(Instant::now()).unwrap())
            .collect(),
        name,
    })
}

impl Host {
    fn hub_path(&self) -> String {
        format!("/run/netns/{}", self.plan.names.hub())
    }

    fn ensure(&self) -> agentrun_net::Result<NetNamespace> {
        ensure_hub(&self.plan, &self.tables)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for path in [self.hub_path(), format!("/run/netns/{}", self.name)] {
            unname(&path);
        }
    }
}

fn unname(path: &str) {
    let _ = rustix::mount::unmount(path, rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(path);
}

/// Whether a datagram of the calling thread's namespace arrives at the hub's end of the uplink,
/// `end` by its address: the hub takes none for itself, so its link's count says it.
fn reaches(hub: &NetNamespace, end: IpAddr) -> bool {
    let view = hub.run(LinkView::of_current_namespace).unwrap().unwrap();
    let name = IfName::new(UPLINK_HUB).unwrap();
    let arrived = || view.counters(&name).unwrap().rx_packets;
    let before = arrived();
    let any: IpAddr = if end.is_ipv4() {
        "0.0.0.0".parse().unwrap()
    } else {
        "::".parse().unwrap()
    };
    let outside = UdpSocket::bind((any, 0)).unwrap();
    outside.send_to(b"hello", (end, 4_000)).unwrap();
    let until = Instant::now() + Duration::from_secs(1);
    while arrived() == before && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    arrived() > before
}

#[test]
fn a_hub_whose_name_or_uplink_is_half_there_is_made_whole() {
    let Some(host) = host("half") else {
        return;
    };
    let path = host.hub_path();
    host.namespace
        .run(|| {
            // A maker that ended between the file and the bind left an empty file.
            std::fs::create_dir_all("/run/netns").unwrap();
            std::fs::write(&path, b"").unwrap();
            let first = host.ensure().unwrap();
            let (root, hub_ends) = (
                host.plan.names.uplink_root(),
                host.plan.uplink_addresses().1,
            );
            for end in &hub_ends {
                assert!(reaches(&first, end.address), "{}", end.address);
            }
            // Ensured over what is there, it is the same one.
            let same = host.ensure().unwrap();
            assert_eq!(same.identity(), first.identity());
            drop(same);

            // Its name goes: the next is another, and the uplink's root end, whose other end
            // stands in the hub without a name, is made again.
            let index = |name: &str| NetlinkSocket::open().unwrap().link_index(name).unwrap();
            let before = index(root.as_str());
            unname(&path);
            let second = host.ensure().unwrap();
            assert_ne!(second.identity(), first.identity());
            assert_ne!(index(root.as_str()), before);
            for end in &hub_ends {
                assert!(reaches(&second, end.address), "{}", end.address);
            }
            drop((first, second));
        })
        .unwrap();
}

#[test]
fn a_name_that_is_no_hub_of_the_nodes_is_left_as_it_is() {
    let Some(host) = host("other") else {
        return;
    };
    let path = host.hub_path();
    host.namespace
        .run(|| {
            std::fs::write(&path, b"an operator's").unwrap();
            let refused = host.ensure().unwrap_err().to_string();
            assert!(refused.contains("it is no network namespace"), "{refused}");
            assert_eq!(std::fs::read(&path).unwrap(), b"an operator's");

            // The namespace the node runs in, under the hub's name: its settings would be the
            // host's.
            rustix::mount::mount_bind("/proc/thread-self/ns/net", path.as_str()).unwrap();
            let refused = host.ensure().unwrap_err().to_string();
            assert!(refused.contains("the node itself runs in"), "{refused}");
        })
        .unwrap();
}

#[test]
fn a_start_leaves_no_gate_and_no_listener_of_a_run_that_ended() {
    let Some(host) = host("ended") else {
        return;
    };
    let names = &host.plan.names;
    host.namespace
        .run(|| {
            let hub = host.ensure().unwrap();
            let mut root = NfSocket::root();
            let claim = Claim {
                node: names.node().clone(),
                range: MarkRange::DEFAULT,
                net_uid: 990,
            };
            apply_alone(&mut root, &claim_install(names, &claim), "the claim").unwrap();
            // Two runs with open gates, and a worker that listens for both.
            let [lives, ended] = [0, 1].map(|at| host.generations[at]);
            let marks = [1, 2].map(|mark| MarkRange::DEFAULT.mark(mark).unwrap());
            let mut tables = NfSocket::hub(host.hub_path(), hub.identity());
            for (generation, mark) in [lives, ended].into_iter().zip(marks) {
                let open = host.tables.open(mark, generation.mark(), None);
                apply_alone(&mut tables, &open, "a gate").unwrap();
                apply_alone(&mut root, &host_gate(names, mark, true), "a gate").unwrap();
            }
            let listen = |generation: SlotGeneration| {
                let bind = move || TcpListener::bind((LISTENER4, generation.listener_port()));
                hub.run(bind).unwrap().unwrap()
            };
            let (stays, goes) = (listen(lives), listen(ended));

            // The next process holds the slot of the first alone.
            let slot = SlotElements {
                tap: names.stock_tap("lives"),
                index: 1,
                generation: lives,
            };
            let live = LiveBinding {
                admission: marks[0],
                generation: lives.mark(),
                binding: Binding::default(),
                new_flows_per_sec: None,
            };
            let seal = host.tables.seal(&[slot], &[live]);
            apply_alone(&mut tables, &seal, "the seal").unwrap();
            apply_alone(&mut root, &seal_host_gates(names, &marks[..1]), "the gates").unwrap();
            let purge = Purge::new([lives.zone.get()]);
            let purged = hub.run(|| purge_hub(&purge)).unwrap().unwrap();
            assert_eq!((purged.sockets, purged.refused.len()), (1, 0));

            let keys = |table: &TableRef, set: &str| -> Vec<u32> {
                let elements = set_elements(table, set).unwrap();
                let key = |key: Vec<u8>| u32::from_ne_bytes(key[..4].try_into().unwrap());
                elements
                    .into_iter()
                    .map(|element| key(element.key))
                    .collect()
            };
            assert_eq!(
                keys(&TableRef::inet(names.claim_table()), "open"),
                [marks[0].get()]
            );
            let hub_keys = |set: &str| hub.run(|| keys(host.tables.hub(), set)).unwrap();
            assert_eq!(hub_keys("open"), [marks[0].get()]);
            assert_eq!(hub_keys("guest_open"), [lives.mark().get()]);

            // The worker hears of the listener that went, for good; the port is free, and the
            // other accepts.
            let refused = goes.accept().unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
            drop(listen(ended));
            let port = lives.listener_port();
            let dial = move || std::net::TcpStream::connect((LISTENER4, port));
            hub.run(dial).unwrap().unwrap();
            stays.accept().unwrap();
        })
        .unwrap();
}

#[test]
fn the_routes_of_others_are_named_and_the_nodes_own_old_ones_removed() {
    let Some(host) = host("routes") else {
        return;
    };
    host.namespace
        .run(|| {
            host.ensure().unwrap();
            let beside = || routes_beside(&host.plan).unwrap();
            // The hub's own routes to its pools are nobody else's.
            assert_eq!(beside(), agentrun_net::RoutesBeside::default());

            let mut rtnl = NetlinkSocket::open().unwrap();
            let dummy = IfName::new("office0").unwrap();
            let made = NewDummy {
                name: &dummy,
                mtu: 1_500,
            };
            rtnl.execute(&made).unwrap();
            let route = |index, destination: (IpAddr, u8)| DeviceRoute {
                index,
                destination,
                table: None,
                local: false,
            };
            let office = rtnl.index_of("office0").unwrap();
            rtnl.execute(&LinkSetup {
                index: office,
                mac: None,
                mtu: None,
                up: true,
            })
            .unwrap();
            let inside = route(office, ("10.240.7.0".parse().unwrap(), 24));
            rtnl.execute(&inside).unwrap();
            // An earlier pool of this node, still routed into its hub.
            let uplink = rtnl
                .index_of(host.plan.names.uplink_root().as_str())
                .unwrap();
            let earlier = route(uplink, ("10.99.0.0".parse().unwrap(), 16));
            rtnl.execute(&earlier).unwrap();

            let found = beside();
            let [conflict] = &found.conflicts[..] else {
                panic!("one conflict: {found:?}");
            };
            assert!(
                conflict.contains("10.240.7.0/24") && conflict.contains("office0"),
                "{conflict}"
            );
            assert_eq!(found.stale.len(), 1, "{found:?}");
            remove_routes(&found.stale).unwrap();
            assert!(beside().stale.is_empty());
            // Asked again of a route that is gone, it is done.
            remove_routes(&found.stale).unwrap();
        })
        .unwrap();
}

/// The addresses and the routes of the calling thread's namespace: IPv4 as it is written, IPv6 in
/// hexadecimal digits.
fn addresses_and_routes() -> String {
    ["fib_trie", "if_inet6", "ipv6_route"]
        .map(|file| std::fs::read_to_string(format!("/proc/thread-self/net/{file}")).unwrap())
        .concat()
}

#[test]
fn a_start_with_other_pools_leaves_no_address_and_no_route_of_the_old_ones() {
    let Some(host) = host("repooled") else {
        return;
    };
    let pools = vec![
        Cidr::parse("10.99.0.0/16").unwrap(),
        Cidr::parse("fd42:7362:6e63::/48").unwrap(),
    ];
    let uplink = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pools[0]),
        ipv6_pool: Some(pools[1]),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap()
    .uplink();
    let next = HubPlan {
        pools,
        uplink,
        ..host.plan.clone()
    };
    host.namespace
        .run(|| {
            let hub = host.ensure().unwrap();
            let before = hub.run(addresses_and_routes).unwrap();
            assert!(before.contains("10.240.0.1") && before.contains("fd4273626e61"));
            // An address in the old pool, on a link that the node did not make.
            let mut rtnl = NetlinkSocket::open().unwrap();
            let office = IfName::new("office0").unwrap();
            rtnl.execute(&NewDummy {
                name: &office,
                mtu: 1_500,
            })
            .unwrap();
            let index = rtnl.index_of("office0").unwrap();
            rtnl.execute(&AddressRequest {
                index,
                address: "10.240.9.1".parse().unwrap(),
                prefix_len: 24,
                no_dad: false,
            })
            .unwrap();

            let same = ensure_hub(&next, &host.tables).unwrap();
            assert_eq!(same.identity(), hub.identity());
            remove_routes(&routes_beside(&next).unwrap().stale).unwrap();
            let inside = hub.run(addresses_and_routes).unwrap();
            assert!(!inside.contains("10.240."), "{inside}");
            let root = addresses_and_routes();
            assert!(!root.contains("10.240.0."), "{root}");
            assert!(root.contains("10.240.9.1"), "{root}");
            for held in [&inside, &root] {
                assert!(!held.contains("fd4273626e61"), "{held}");
                assert!(held.contains("10.99.0.") && held.contains("fd4273626e63"));
            }
            for end in &next.uplink_addresses().1 {
                assert!(reaches(&hub, end.address), "{}", end.address);
            }
        })
        .unwrap();
}

#[test]
fn the_tables_and_the_dropping_chains_of_a_host_are_read() {
    let Some(host) = host("tables") else {
        return;
    };
    host.namespace
        .run(|| {
            assert_eq!(host_tables().unwrap(), []);
            let table = |name: &str, comment: Option<&str>, drops: Option<bool>| {
                let table = TableRef::inet(name);
                let mut all = Transaction::new();
                all.push(Command::AddTable {
                    table: table.clone(),
                    comment: comment.map(str::to_owned),
                });
                if let Some(drop) = drops {
                    all.push(Command::AddChain {
                        table,
                        name: "forward".into(),
                        base: Some(BaseChain::new(ChainType::Filter, Hook::Forward, 0, drop)),
                    });
                }
                apply_alone(&mut NfSocket::root(), &all, "a table").unwrap();
            };
            table("theirs", Some("v1:node-b:1:2:3"), None);
            table("firewall", None, Some(true));
            table("accepts", None, Some(false));
            let mut tables = host_tables().unwrap();
            tables.sort();
            let expected = [
                ("accepts", None),
                ("firewall", None),
                ("theirs", Some("v1:node-b:1:2:3")),
            ];
            let expected = expected.map(|(name, of)| (name.to_owned(), of.map(str::to_owned)));
            assert_eq!(tables, expected);
            let chains = dropping_chains("av0").unwrap();
            let named: Vec<_> = chains.iter().map(ToString::to_string).collect();
            assert_eq!(named, ["inet firewall/forward"]);
        })
        .unwrap();
}

#[test]
fn a_joined_batch_is_acknowledged_once_and_names_the_transaction_refused() {
    let Some(host) = host("batch") else {
        return;
    };
    host.namespace
        .run(|| {
            let table = TableRef::inet("batch");
            let add = |command: Command| {
                let mut one = Transaction::new();
                one.push(command);
                Arc::new(one.encode())
            };
            let new_table = add(Command::AddTable {
                table: table.clone(),
                comment: None,
            });
            let new_set = add(Command::AddSet {
                table: table.clone(),
                set: SetDecl::set("marks", &[DataType::Mark], "type mark;"),
            });
            let element = |set: &str, mark: u32| {
                add(Command::AddElements {
                    table: table.clone(),
                    set: set.into(),
                    items: vec![Item::key(Value::mark(mark))],
                })
            };
            let mut socket = NfSocket::root();
            // Far more messages than one datagram each would leave room for in a queue.
            let mut all = vec![new_table, new_set];
            all.extend((1..=3_000).map(|mark| element("marks", mark)));
            socket.send(&all).unwrap();
            assert_eq!(set_elements(&table, "marks").unwrap().len(), 3_000);

            let refused = socket.send(&[
                element("marks", 4_001),
                element("absent", 1),
                element("marks", 4_002),
            ]);
            assert!(
                matches!(
                    refused,
                    Err(BatchError::Refused {
                        transaction: Some(1),
                        ..
                    })
                ),
                "{refused:?}"
            );
            // Nothing of it applied, and the socket's next batch has its own answer.
            assert_eq!(set_elements(&table, "marks").unwrap().len(), 3_000);
            socket.send(&[element("marks", 4_001)]).unwrap();
            assert_eq!(set_elements(&table, "marks").unwrap().len(), 3_001);
        })
        .unwrap();
}

#[test]
fn a_proof_of_the_host_passes_and_leaves_nothing() {
    let Some(host) = host("proof") else {
        return;
    };
    host.namespace
        .run(|| {
            let links = || {
                let view = LinkView::of_current_namespace().unwrap();
                let mut links = view.links().unwrap();
                links.sort_by_key(|(_, index)| *index);
                links
            };
            let (before, tables) = (links(), host_tables().unwrap());
            let proof = prove_network(&host.plan, &host.tables).unwrap();
            proof.destroys.unwrap();
            proof.builds.unwrap();
            assert_eq!((links(), host_tables().unwrap()), (before, tables));
            assert!(!std::path::Path::new(&host.hub_path()).exists());
        })
        .unwrap();
}

#[test]
fn a_tap_is_built_with_its_own_index_and_a_queue_that_never_blocks() {
    let Some(host) = host("tap") else {
        return;
    };
    host.namespace
        .run(|| {
            let hub = Arc::new(host.ensure().unwrap());
            let threads = agentrun_net::sys::HubThreads::new(Arc::clone(&hub));
            let (name, settings) = (host.plan.names.stock_tap("one"), host.plan.tap());
            let made = name.clone();
            let queue = threads
                .run(move || TapQueue::create(&made, settings))
                .unwrap()
                .unwrap();
            let view = threads
                .run(LinkView::of_current_namespace)
                .unwrap()
                .unwrap();
            let links = view.links().unwrap();
            assert!(links.contains(&(name.clone(), queue.index())), "{links:?}");
            let flags = rustix::fs::fcntl_getfl(queue.fd()).unwrap();
            assert!(flags.contains(rustix::fs::OFlags::NONBLOCK));
            assert_eq!(queue.drain().unwrap(), 0, "nothing waits on a new queue");
            threads.run(move || queue.destroy()).unwrap().unwrap();
            assert!(!view.links().unwrap().iter().any(|(link, _)| *link == name));
        })
        .unwrap();
}
