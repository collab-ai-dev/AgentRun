#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A guest's pings against a kernel: the hub's real rules, an admission of the egress worker in it,
//! and a far host behind a router. Two guests of one snapshot ping the same address with the same
//! identifier, each gets its own replies, and one that pings too fast gets a few.
//!
//! Needs Linux (a TUN driver, network namespaces, nf_tables, ping sockets), root and the `ip` tool.
//! Skipped, saying why, where one is missing.

#[cfg(target_os = "linux")]
mod guest {
    //! What a guest's network stack writes to its TAP and reads from it.

    use std::net::IpAddr;
    use std::time::{Duration, Instant};

    use agentrun_net::sys::TapQueue;
    use agentrun_net::{GATEWAY_MAC, GUEST_MAC};

    /// The virtio-net header and the Ethernet header before a packet.
    const LINK: usize = 12 + 14;

    /// An ICMP message as a guest sends or receives it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Message {
        pub from: IpAddr,
        pub to: IpAddr,
        /// Type, code, a sum that is not looked at (0), and the rest.
        pub bytes: Vec<u8>,
    }

    fn sum(parts: &[&[u8]]) -> u16 {
        let bytes = parts.concat();
        let pairs = bytes.chunks(2);
        let mut total: u32 = pairs
            .map(|pair| u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0)))
            .sum();
        while total > 0xffff {
            total = (total & 0xffff) + (total >> 16);
        }
        !(total as u16)
    }

    /// An echo request, its sum still 0.
    pub fn request(to: IpAddr, identifier: u16, sequence: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![if to.is_ipv4() { 8 } else { 128 }, 0, 0, 0];
        bytes.extend(identifier.to_be_bytes());
        bytes.extend(sequence.to_be_bytes());
        bytes.extend(data);
        bytes
    }

    /// Writes `message` with the hop limit `hops` to the guest's TAP, in fragments where it is
    /// larger than a packet of 1,500 bytes.
    pub fn send(tap: &TapQueue, message: &Message, hops: u8) {
        let mut icmp = message.bytes.clone();
        let (kind, packets): (_, Vec<Vec<u8>>) = match (message.from, message.to) {
            (IpAddr::V4(from), IpAddr::V4(to)) => {
                let check = sum(&[&icmp]);
                icmp[2..4].copy_from_slice(&check.to_be_bytes());
                let packet = |(at, part): (usize, &[u8])| {
                    let more = (at + 1) * 1_480 < icmp.len();
                    let place = (at * 1_480 / 8) as u16 | if more { 0x2000 } else { 0 };
                    let mut ip = vec![0x45, 0];
                    ip.extend((20 + part.len() as u16).to_be_bytes());
                    ip.extend([0, 77]);
                    ip.extend(place.to_be_bytes());
                    ip.extend([hops, 1, 0, 0]);
                    ip.extend(from.octets());
                    ip.extend(to.octets());
                    let check = sum(&[&ip]);
                    ip[10..12].copy_from_slice(&check.to_be_bytes());
                    [&ip, part].concat()
                };
                let parts = icmp.chunks(1_480).enumerate();
                ([8, 0], parts.map(packet).collect())
            }
            (IpAddr::V6(from), IpAddr::V6(to)) => {
                let ends = [from.octets(), to.octets()].concat();
                let length = (icmp.len() as u32).to_be_bytes();
                let check = sum(&[&ends, &length, &[0, 0, 0, 58], &icmp]);
                icmp[2..4].copy_from_slice(&check.to_be_bytes());
                let whole = icmp.len() <= 1_460;
                let packet = |(at, part): (usize, &[u8])| {
                    let more = (at + 1) * 1_448 < icmp.len();
                    let place = (at * 1_448) as u16 | u16::from(more);
                    let mut fragment = vec![58, 0];
                    fragment.extend(place.to_be_bytes());
                    fragment.extend([0, 0, 0, 77]);
                    let (next, extra) = if whole {
                        (58, &[][..])
                    } else {
                        (44, &fragment[..])
                    };
                    let mut ip = vec![0x60, 0, 0, 0];
                    ip.extend((extra.len() as u16 + part.len() as u16).to_be_bytes());
                    ip.extend([next, hops]);
                    [&ip, &ends[..], extra, part].concat()
                };
                let parts = icmp.chunks(if whole { 1_460 } else { 1_448 }).enumerate();
                ([0x86, 0xdd], parts.map(packet).collect())
            }
            _ => panic!("two families in {message:?}"),
        };
        for packet in packets {
            let mut frame = vec![0; 12];
            frame.extend([&GATEWAY_MAC[..], &GUEST_MAC, &kind, &packet].concat());
            assert_eq!(rustix::io::write(tap.fd(), &frame).unwrap(), frame.len());
        }
    }

    /// The packets the hub sends the guest, the fragments of one after the other.
    #[derive(Default)]
    struct Inbox {
        partial: Vec<u8>,
        messages: Vec<Message>,
    }

    impl Inbox {
        /// Takes a frame. What is no ICMP, and what the hub's own stack asks of its neighbours, is
        /// passed over.
        fn take(&mut self, frame: &[u8]) {
            let packet = &frame[LINK..];
            let number = |at: usize| usize::from(u16::from_be_bytes([packet[at], packet[at + 1]]));
            let (from, to, place, part) = match frame[LINK - 2..LINK] {
                [8, 0] if packet[9] == 1 => {
                    assert_eq!(sum(&[&packet[..20]]), 0);
                    let address = |at: usize| {
                        let octets: [u8; 4] = packet[at..at + 4].try_into().unwrap();
                        IpAddr::from(octets)
                    };
                    let place = ((number(6) & 0x1fff) * 8, number(6) & 0x2000 != 0);
                    (address(12), address(16), place, &packet[20..number(2)])
                }
                [0x86, 0xdd] if packet[6] == 58 || packet[6] == 44 => {
                    let address = |at: usize| {
                        let octets: [u8; 16] = packet[at..at + 16].try_into().unwrap();
                        IpAddr::from(octets)
                    };
                    let (place, start) = match packet[6] {
                        44 => ((number(42) & !7, number(42) & 1 != 0), 48),
                        _ => ((0, false), 40),
                    };
                    let part = &packet[start..40 + number(4)];
                    (address(8), address(24), place, part)
                }
                _ => return,
            };
            if place.0 == 0 {
                self.partial.clear();
            }
            assert_eq!(place.0, self.partial.len(), "a fragment out of its order");
            self.partial.extend_from_slice(part);
            if place.1 {
                return;
            }
            let mut bytes = std::mem::take(&mut self.partial);
            if from.is_ipv6() && bytes[0] >= 130 {
                return;
            }
            let size = (bytes.len() as u32).to_be_bytes();
            let check = match (from, to) {
                (IpAddr::V6(from), IpAddr::V6(to)) => {
                    sum(&[&from.octets(), &to.octets(), &size, &[0, 0, 0, 58], &bytes])
                }
                _ => sum(&[&bytes]),
            };
            assert_eq!(check, 0);
            bytes[2..4].fill(0);
            self.messages.push(Message { from, to, bytes });
        }
    }

    /// Every ICMP message that reaches the guest until `count` have, or two seconds have passed;
    /// then what comes in the next tenth of a second, which is what should not.
    pub async fn received(tap: &TapQueue, count: usize) -> Vec<Message> {
        let mut inbox = Inbox::default();
        let mut until = Instant::now() + Duration::from_secs(if count == 0 { 0 } else { 2 });
        let mut last = count == 0;
        if last {
            until += Duration::from_millis(100);
        }
        let mut frame = [0; 2_048];
        while Instant::now() < until {
            match rustix::io::read(tap.fd(), &mut frame[..]) {
                Ok(length) => inbox.take(&frame[..length]),
                Err(error) => {
                    assert_eq!(error, rustix::io::Errno::AGAIN);
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            }
            if !last && inbox.messages.len() >= count {
                last = true;
                until = Instant::now() + Duration::from_millis(100);
            }
        }
        inbox.messages
    }
}

#[cfg(target_os = "linux")]
#[test]
fn each_guest_gets_the_answers_to_its_own_pings() {
    use std::net::IpAddr;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_egress::exports::ExportService;
    use agentrun_egress::ports::HostSockets;
    use agentrun_egress::{
        Admission, AuditLog, Binder, Budget, Counted, HubBinder, Judge, Policy, Resolver,
        WorkerPlaces, WorkerSettings, audit_path,
    };
    use agentrun_identity::NodeId;
    use agentrun_net::sys::{
        HubThreads, NetNamespace, NfSocket, TapQueue, apply_alone, ensure_hub, write_sysctl,
    };
    use agentrun_net::{
        FragmentLimits, GuestLink, HostNames, HubLimits, HubPlan, HubSettings, HubTables, Ipam,
        IpamSettings, LISTENER4, LISTENER6, MarkRange, SlotElements, Sysctl,
    };
    use agentrun_network_policy::{CanonicalPolicy, Cidr, DenySet};
    use agentrun_node_channel::net::v1 as wire;
    use guest::{Message, received, request, send};

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the ping test needs root");
        return;
    }
    if Command::new("ip").arg("-V").output().is_err() {
        eprintln!("skipped: ip is not installed");
        return;
    }
    let ip = |line: &str| {
        let out = Command::new("ip").args(line.split(' ')).output().unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "ip {line}: {error}");
    };
    let pid = std::process::id();
    let (host_name, far_name) = (format!("artest-ping-{pid}"), format!("artest-far-{pid}"));
    let host = NetNamespace::create(&host_name).unwrap();
    let far = NetNamespace::create(&far_name).unwrap();
    // The far host: a router that holds one address of each family and sends the others back.
    ip(&format!(
        "-n {host_name} link add up0 type veth peer name up1 netns {far_name}"
    ));
    for line in [
        "link set lo up",
        "addr add 10.99.0.1/30 dev up0",
        "addr add fd99::1/64 dev up0 nodad",
        "link set up0 up",
    ] {
        ip(&format!("-n {host_name} {line}"));
    }
    for line in [
        "link set lo up",
        "addr add 10.99.0.2/30 dev up1",
        "addr add fd99::2/64 dev up1 nodad",
        "addr add 93.184.215.14/32 dev lo",
        "addr add 2606:2800::14/128 dev lo nodad",
        "link set up1 up",
        "route add default via 10.99.0.1",
        "-6 route add default via fd99::1",
    ] {
        ip(&format!("-n {far_name} {line}"));
    }
    ip(&format!("-n {host_name} route add default via 10.99.0.2"));
    ip(&format!("-n {host_name} -6 route add default via fd99::2"));
    let set = |path: &str, value: &str| {
        write_sysctl(&Sysctl {
            path: path.to_owned(),
            value: value.to_owned(),
        })
        .unwrap();
    };
    far.run(|| {
        set("net/ipv4/ip_forward", "1");
        set("net/ipv6/conf/all/forwarding", "1");
    })
    .unwrap();

    let names = HostNames::new(NodeId::parse(&format!("pingtest{pid}")).unwrap());
    let hub_path = format!("/run/netns/{}", names.hub());
    let cidr = |text: &str| Cidr::parse(text).unwrap();
    let (pool4, pool6) = (cidr("10.240.0.0/16"), cidr("fd42:7362:6e61::/48"));
    let mut ipam = Ipam::new(&IpamSettings {
        ipv4_pool: Some(pool4),
        ipv6_pool: Some(pool6),
        max_network_slots: 8,
        pooled_jails: 0,
        reuse_delay: Duration::from_secs(30),
    })
    .unwrap();
    let ipv4 = GuestLink::of(cidr("169.254.0.20/30")).unwrap();
    let ipv6 = GuestLink::of(cidr("fd42:7362:6e62:ffff::/126")).unwrap();
    let plan = HubPlan {
        names: names.clone(),
        mtu: 1_500,
        uplink: ipam.uplink(),
        ipv4: Some(ipv4),
        ipv6: Some(ipv6),
        pools: vec![pool4, pool6],
        fragments: FragmentLimits::default(),
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4: Some(ipv4),
        ipv6: Some(ipv6),
        marks: MarkRange::DEFAULT,
        limits: HubLimits::default(),
    });
    let hub_names = names.clone();
    let records = tempfile::tempdir().unwrap();
    let audit_file = records.path().join("audit");
    let audited = br#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#;
    let document = Arc::new(CanonicalPolicy::from_json(audited).unwrap());
    let audited = wire::PolicyBinding {
        restrictions: vec![document.digest().to_string()],
        inspection: true,
        ..wire::PolicyBinding::default()
    };
    let audited = Policy::from_binding(&audited, |_| Some(Arc::clone(&document)));
    let audited = Arc::new(audited.unwrap());
    let result = host.run(move || {
        set("net/ipv4/ping_group_range", "0 2147483647");
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        let threads = HubThreads::new(Arc::clone(&hub));
        let mut rules = NfSocket::hub(hub_path, hub.identity());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let settings = Arc::new(WorkerSettings::default());
            let resolver = Resolver::new(settings.dns_resolver, settings.dns_timeout());
            let audit = AuditLog::open(&audit_file, "w", 1 << 20, 1_024).unwrap();
            let audit = Some(Arc::new(audit));
            let binder = HubBinder::new(settings, Arc::new(resolver), audit, HostSockets::new());
            let mut guests = Vec::new();
            for (name, denied) in [("ping-a", ""), ("ping-b", ""), ("ping-c", "93.184.0.0/16")] {
                let generation = ipam.allocate(Instant::now()).unwrap();
                let tap = hub_names.stock_tap(name);
                let queue = threads
                    .run(move || TapQueue::create(&tap, 1_500))
                    .unwrap()
                    .unwrap();
                rustix::io::ioctl_fionbio(queue.fd(), true).unwrap();
                let elements = SlotElements {
                    tap: queue.name().clone(),
                    index: queue.index(),
                    generation,
                };
                let mark = generation.mark();
                let admitted = MarkRange::DEFAULT
                    .mark(generation.zone.get().into())
                    .unwrap();
                for (rule, what) in [
                    (tables.build(&elements), "a build"),
                    (tables.bind(mark, true), "a bind"),
                    (tables.open(admitted, mark, None), "the gates"),
                ] {
                    apply_alone(&mut rules, &rule, what).unwrap();
                }
                let port = generation.listener_port();
                let listener = |address: Vec<u8>| wire::Listener {
                    address,
                    port: port.into(),
                };
                let admit = wire::Admit {
                    identity: Some(wire::AdmissionIdentity {
                        network_epoch: "e1".into(),
                        sandbox_id: name.into(),
                        generation: 1,
                        admission: 1,
                        mark: admitted.get(),
                        policy_digest: String::new(),
                    }),
                    interface: queue.name().to_string(),
                    listeners: vec![
                        listener(LISTENER4.octets().to_vec()),
                        listener(LISTENER6.octets().to_vec()),
                    ],
                    ..wire::Admit::default()
                };
                let judge = Judge {
                    denials: Arc::new(DenySet::of_lists("", denied, &[]).unwrap()),
                    policy: Arc::clone(&audited),
                };
                let places = |counted| WorkerPlaces::new(counted, 64, 1).sandbox(32);
                let admission = Admission::from_admit(
                    &admit,
                    judge,
                    Budget::new(places(Counted::Flows), places(Counted::Tuples)),
                    &ExportService::new(),
                    Arc::new(|_, _| Ok(())),
                    0,
                );
                let admission = Arc::new(admission.unwrap());
                let identity = hub.identity();
                let jail = wire::NamespaceIdentity {
                    device: identity.device,
                    inode: identity.inode,
                };
                let lent = hub.fd().try_clone_to_owned().unwrap();
                let bound = binder.bind(Some(lent), Some(&jail), &admission);
                let bound = bound.await.unwrap();
                guests.push((queue, admission, bound));
            }
            let [a, b, c] = [0, 1, 2].map(|at: usize| &guests[at].0);
            let address = |text: &str| text.parse::<IpAddr>().unwrap();
            let from = |to: IpAddr| if to.is_ipv4() { ipv4.guest } else { ipv6.guest };
            let ping = |to: IpAddr, bytes: Vec<u8>| Message {
                from: from(to),
                to,
                bytes,
            };
            let answer = |to: IpAddr, mut bytes: Vec<u8>| {
                bytes[0] = if to.is_ipv4() { 0 } else { 129 };
                Message {
                    from: to,
                    to: from(to),
                    bytes,
                }
            };

            for (far, beyond) in [
                ("93.184.215.14", "93.184.215.99"),
                ("2606:2800::14", "2606:2800::99"),
            ] {
                let (far, beyond) = (address(far), address(beyond));
                // Two guests that agree in all but what they say: one answer each, its own.
                let (from_a, from_b) = (request(far, 7, 1, b"of a"), request(far, 7, 1, b"of b"));
                send(a, &ping(far, from_a.clone()), 64);
                send(b, &ping(far, from_b.clone()), 64);
                assert_eq!(received(a, 1).await, [answer(far, from_a)]);
                assert_eq!(received(b, 1).await, [answer(far, from_b)]);
                // A large one travels as fragments both ways, and none is lost of it.
                let large = request(far, 7, 2, &[7; 3_000]);
                send(a, &ping(far, large.clone()), 64);
                assert_eq!(received(a, 1).await, [answer(far, large)]);
                // The router's error to a request whose hops it uses up quotes the guest's own.
                let traced = request(beyond, 9, 1, b"");
                send(a, &ping(beyond, traced.clone()), 1);
                let errors = received(a, 1).await;
                assert_eq!(errors.len(), 1, "{errors:?}");
                let kind = if far.is_ipv4() { 11 } else { 3 };
                assert_eq!(errors[0].bytes[..2], [kind, 0]);
                assert_eq!((errors[0].from, errors[0].to), (beyond, from(beyond)));
                let quoted = &errors[0].bytes[8 + if far.is_ipv4() { 20 } else { 40 }..];
                assert_eq!((quoted[0], &quoted[4..8]), (traced[0], &traced[4..8]));
                // The gateway answers its own.
                let gateway = if far.is_ipv4() {
                    ipv4.gateway
                } else {
                    ipv6.gateway
                };
                let near = request(gateway, 7, 3, b"near");
                send(b, &ping(gateway, near.clone()), 64);
                assert_eq!(received(b, 1).await, [answer(gateway, near)]);
            }

            // An address its policy denies, and an ICMP message that is no echo request.
            let far = address("93.184.215.14");
            send(c, &ping(far, request(far, 7, 1, b"denied")), 64);
            let mut timestamp = request(far, 7, 1, &[0; 12]);
            timestamp[0] = 13;
            send(b, &ping(far, timestamp), 64);
            assert_eq!(received(c, 0).await, []);
            assert_eq!(received(b, 0).await, []);

            // A burst: what the hub lets through at once is answered, and the rest is dropped.
            for sequence in 0..40 {
                send(b, &ping(far, request(far, 8, sequence, b"fast")), 64);
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let answered = received(b, 40).await.len();
            assert!((10..=22).contains(&answered), "{answered} answers");
            // Its neighbour does not notice.
            let calm = request(far, 7, 4, b"calm");
            send(a, &ping(far, calm.clone()), 64);
            assert_eq!(received(a, 1).await, [answer(far, calm)]);

            // An admission that ends answers no more.
            guests[0].1.cut.cancel();
            tokio::time::sleep(Duration::from_millis(20)).await;
            send(a, &ping(far, request(far, 7, 5, b"late")), 64);
            assert_eq!(received(a, 0).await, []);
            // Each session of it has a decision and one end; a refused one has no end.
            let said = |guest: &str| {
                let text = std::fs::read_to_string(audit_path(&audit_file, "w")).unwrap();
                let records = text.lines().map(|line| serde_json::from_str(line).unwrap());
                let of = |record: &serde_json::Value| record["sandbox"] == guest;
                let mut records: Vec<serde_json::Value> = records.filter(of).collect();
                records.sort_by_key(|record| record["flow"].as_u64());
                records
            };
            let records = said("ping-a");
            assert!(records.len() >= 8, "{records:?}");
            for session in records.chunks(2) {
                let [decision, end] = session else {
                    panic!("{records:?}");
                };
                assert_eq!(decision["flow"], end["flow"]);
                assert_eq!(
                    (&decision["event"], &end["event"]),
                    (&"decision".into(), &"end".into())
                );
                assert_eq!(decision["decision"], "allow");
                assert_eq!(
                    (&end["protocol"], &end["port"]),
                    (&"icmp".into(), &serde_json::Value::Null)
                );
                assert_eq!(end["reason"], "cut");
                assert!(end["bytes_up"].as_u64() >= Some(8), "{end}");
            }
            let refused = said("ping-c");
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert_eq!(refused[0]["reason"], "deny_set");
            for (queue, admission, bound) in guests {
                admission.cut.cancel();
                drop(bound);
                threads.run(move || queue.destroy()).unwrap().unwrap();
            }
        });
    });
    for path in [
        format!("/run/netns/{}", names.hub()),
        format!("/run/netns/{host_name}"),
        format!("/run/netns/{far_name}"),
    ] {
        let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
        let _ = std::fs::remove_file(&path);
    }
    result.unwrap();
}
