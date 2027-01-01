//! Trusted direct routes on a real kernel: a guest's TCP goes past its worker to a selector its
//! policy permits whole, and no other way. Needs Linux (a TUN driver, network namespaces, nf_tables
//! 6.3 or later), `ip` and root; skipped where not root. Every namespace is the test's own.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::NodeId;
use agentrun_net::sys::{
    HubThreads, NetNamespace, NetlinkQuery, NfSocket, TapQueue, apply_alone, ensure_hub, sweep_hub,
};
use agentrun_net::{
    Binding, CtEntry, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GuestLink, HostNames, HubLimits,
    HubPlan, HubSettings, HubTables, Ipam, IpamSettings, LISTENER4, LISTENER6, LiveBinding,
    MarkRange, PolicyTable, PolicyTableSettings, SlotElements, SweepPass, look_at_hub,
};
use agentrun_network_policy::{
    CanonicalPolicy, Cidr, Composition, DenySet, DirectRoutes, DirectSelectors,
};

/// How long what should come is waited for.
const SOON: Duration = Duration::from_secs(3);
/// How long what should not come is waited for.
const NEVER: Duration = Duration::from_millis(300);

const SYN: u8 = 2;
const PUSH: u8 = 8;
const ACK: u8 = 16;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

fn cidr(text: &str) -> Cidr {
    Cidr::parse(text).unwrap()
}

fn octets(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    }
}

fn checksum(parts: &[&[u8]]) -> [u8; 2] {
    let mut total = 0u32;
    for pair in parts.iter().flat_map(|part| part.chunks(2)) {
        let low = pair.get(1).copied().unwrap_or(0);
        total += u32::from(u16::from_be_bytes([pair[0], low]));
    }
    while total > 0xffff {
        total = (total & 0xffff) + (total >> 16);
    }
    (!(total as u16)).to_be_bytes()
}

/// A frame of a guest with its virtio-net header, which carries `segment` of TCP.
fn frame(from: IpAddr, to: IpAddr, mut segment: Vec<u8>) -> Vec<u8> {
    let length = segment.len() as u16;
    let pseudo = [
        octets(from),
        octets(to),
        vec![0, 6],
        length.to_be_bytes().to_vec(),
    ]
    .concat();
    let check = checksum(&[&pseudo, &segment]);
    segment[16..18].copy_from_slice(&check);
    let (kind, header) = match from {
        IpAddr::V4(_) => {
            let mut header = vec![0x45, 0];
            header.extend_from_slice(&(20 + length).to_be_bytes());
            header.extend_from_slice(&[0, 0, 0x40, 0, 64, 6, 0, 0]);
            header.extend_from_slice(&[octets(from), octets(to)].concat());
            let check = checksum(&[&header]);
            header[10..12].copy_from_slice(&check);
            ([8, 0], header)
        }
        IpAddr::V6(_) => {
            let mut header = vec![0x60, 0, 0, 0];
            header.extend_from_slice(&length.to_be_bytes());
            header.extend_from_slice(&[6, 64]);
            header.extend_from_slice(&[octets(from), octets(to)].concat());
            ([0x86, 0xdd], header)
        }
    };
    [
        &[0u8; 12][..],
        &GATEWAY_MAC,
        &GUEST_MAC,
        &kind,
        &header,
        &segment,
    ]
    .concat()
}

/// A segment of TCP that a guest was sent.
struct Segment {
    from: SocketAddr,
    to: u16,
    sequence: u32,
    flags: u8,
    data: Vec<u8>,
}

fn segment_of(frame: &[u8]) -> Option<Segment> {
    let packet = frame.get(12 + 14..)?;
    let (from, segment) = match frame.get(12 + 12..12 + 14)? {
        [8, 0] => {
            let header = usize::from(packet.first()? & 15) * 4;
            let whole = usize::from(u16::from_be_bytes([*packet.get(2)?, *packet.get(3)?]));
            let from: [u8; 4] = packet.get(12..16)?.try_into().ok()?;
            let tcp = *packet.get(9)? == 6;
            (
                IpAddr::from(from),
                packet.get(header..whole).filter(|_| tcp)?,
            )
        }
        [0x86, 0xdd] => {
            let length = usize::from(u16::from_be_bytes([*packet.get(4)?, *packet.get(5)?]));
            let from: [u8; 16] = packet.get(8..24)?.try_into().ok()?;
            let tcp = *packet.get(6)? == 6;
            (
                IpAddr::from(from),
                packet.get(40..40 + length).filter(|_| tcp)?,
            )
        }
        _ => return None,
    };
    let port = |at: usize| {
        Some(u16::from_be_bytes(
            segment.get(at..at + 2)?.try_into().ok()?,
        ))
    };
    Some(Segment {
        from: SocketAddr::new(from, port(0)?),
        to: port(2)?,
        sequence: u32::from_be_bytes(segment.get(4..8)?.try_into().ok()?),
        flags: *segment.get(13)?,
        data: segment
            .get(usize::from(segment.get(12)? >> 4) * 4..)?
            .to_vec(),
    })
}

/// A connection as its guest keeps it.
struct Flow {
    from: u16,
    to: SocketAddr,
    /// The next byte the guest sends, and the next it expects.
    next: u32,
    expected: u32,
}

/// A guest: its slot and its worker's listeners.
struct Guest {
    slot: SlotElements,
    queue: TapQueue,
    worker: Vec<TcpListener>,
    last_port: RefCell<u16>,
}

impl Guest {
    fn send(&self, flow: &Flow, flags: u8, data: &[u8]) {
        let from = match flow.to {
            SocketAddr::V4(_) => ip("169.254.0.21"),
            SocketAddr::V6(_) => ip("fd42:7362:6e62:ffff::1"),
        };
        let mut segment = [flow.from.to_be_bytes(), flow.to.port().to_be_bytes()].concat();
        segment.extend_from_slice(&flow.next.to_be_bytes());
        segment.extend_from_slice(&flow.expected.to_be_bytes());
        segment.extend_from_slice(&[0x50, flags, 0xff, 0xff, 0, 0, 0, 0]);
        segment.extend_from_slice(data);
        let frame = frame(from, flow.to.ip(), segment);
        assert_eq!(
            rustix::io::write(self.queue.fd(), &frame).unwrap(),
            frame.len()
        );
    }

    /// The next segment of `flow` that `wanted` takes, within `time`.
    fn hear(
        &self,
        flow: &Flow,
        time: Duration,
        wanted: impl Fn(&Segment) -> bool,
    ) -> Option<Segment> {
        let until = Instant::now() + time;
        let mut buffer = vec![0u8; 70_000];
        loop {
            let left = until.checked_duration_since(Instant::now())?;
            let left = rustix::event::Timespec::try_from(left).unwrap();
            let mut polled = [rustix::event::PollFd::from_borrowed_fd(
                self.queue.fd(),
                rustix::event::PollFlags::IN,
            )];
            if rustix::event::poll(&mut polled, Some(&left)).unwrap() == 0 {
                return None;
            }
            let read = rustix::io::read(self.queue.fd(), &mut buffer[..]).unwrap();
            let heard = segment_of(&buffer[..read]);
            let of_flow = heard.filter(|heard| heard.from == flow.to && heard.to == flow.from);
            if let Some(heard) = of_flow.filter(&wanted) {
                return Some(heard);
            }
        }
    }

    /// Opens a connection to `to`, if anybody answers.
    fn open(&self, to: SocketAddr) -> Option<Flow> {
        let mut last = self.last_port.borrow_mut();
        *last += 1;
        let mut flow = Flow {
            from: *last,
            to,
            next: 1,
            expected: 0,
        };
        // Once more, as a guest does whose first packet was lost on the way.
        let answer = [NEVER, SOON].into_iter().find_map(|time| {
            self.send(&flow, SYN, &[]);
            self.hear(&flow, time.min(NEVER * 2), |heard| heard.flags & SYN != 0)
        })?;
        flow.next = 2;
        flow.expected = answer.sequence.wrapping_add(1);
        self.send(&flow, ACK, &[]);
        Some(flow)
    }

    /// Sends `data`, which the other end reads, and hears its answer.
    fn talk(&self, flow: &mut Flow, other: &mut TcpStream, data: &[u8]) -> bool {
        self.send(flow, ACK | PUSH, data);
        let mut read = vec![0; data.len()];
        if other.read_exact(&mut read).is_err() {
            return false;
        }
        assert_eq!(read, data);
        flow.next += data.len() as u32;
        other.write_all(b"yes").unwrap();
        let next = flow.expected;
        let heard = self.hear(flow, SOON, |heard| {
            heard.sequence == next && heard.data == b"yes"
        });
        flow.expected += 3;
        self.send(flow, ACK, &[]);
        heard.is_some()
    }
}

fn accepted(listeners: &[TcpListener], time: Duration) -> Option<(TcpStream, SocketAddr)> {
    let until = Instant::now() + time;
    loop {
        for listener in listeners {
            if let Ok((stream, peer)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(NEVER)).unwrap();
                return Some((stream, peer));
            }
        }
        if Instant::now() > until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn run(program: &str, arguments: &str) {
    let status = std::process::Command::new(program)
        .args(arguments.split_whitespace())
        .status()
        .unwrap();
    assert!(status.success(), "{program} {arguments}");
}

/// The namespaces of one test, gone with it.
struct Scratch {
    names: Vec<String>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for name in &self.names {
            let path = format!("/run/netns/{name}");
            let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// A node in a namespace of its own, with a hub, and a neighbour that runs the services.
struct Node {
    plan: HubPlan,
    ipam: Ipam,
    threads: HubThreads,
    tables: HubTables,
    limits: HubLimits,
    hub_rules: NfSocket,
    root_rules: NfSocket,
    services: Vec<TcpListener>,
}

/// The node's links to the services: what a masqueraded flow comes from.
const LEAVES_BY: [&str; 2] = ["10.1.0.1", "fd12::1"];

impl Node {
    fn settings(plan: &HubPlan, limits: HubLimits, selectors: &DirectSelectors) -> HubTables {
        HubTables::new(HubSettings {
            names: plan.names.clone(),
            ipv4: plan.ipv4,
            ipv6: plan.ipv6,
            marks: MarkRange::DEFAULT,
            limits,
            direct: selectors.clone(),
            node_addresses: LEAVES_BY.map(ip).into(),
        })
    }

    /// The node, built in the namespace of the calling thread.
    fn new(tag: &str, neighbour: &str, limits: HubLimits, selectors: &DirectSelectors) -> Node {
        let pools = vec![cidr("10.240.0.0/16"), cidr("fd42:7362:6e61::/48")];
        let ipam = Ipam::new(&IpamSettings {
            ipv4_pool: Some(pools[0]),
            ipv6_pool: Some(pools[1]),
            max_network_slots: 8,
            pooled_jails: 0,
            reuse_delay: Duration::from_secs(30),
        })
        .unwrap();
        let plan = HubPlan {
            names: HostNames::new(NodeId::parse(tag).unwrap()),
            mtu: 1_500,
            uplink: ipam.uplink(),
            ipv4: Some(GuestLink::of(cidr("169.254.0.20/30")).unwrap()),
            ipv6: Some(GuestLink::of(cidr("fd42:7362:6e62:ffff::/126")).unwrap()),
            pools,
            fragments: FragmentLimits::default(),
            solicited: false,
        };
        let services = NetNamespace::create(neighbour).unwrap();
        run(
            "ip",
            &format!("link add out0 type veth peer name in0 netns {neighbour}"),
        );
        for address in ["10.1.0.1/24", "10.2.0.1/24"] {
            run("ip", &format!("address add {address} dev out0"));
        }
        run("ip", "address add fd12::1/64 dev out0 nodad");
        run("ip", "link set out0 up");
        std::fs::write("/proc/sys/net/ipv4/ip_forward", "1").unwrap();
        std::fs::write("/proc/sys/net/ipv6/conf/all/forwarding", "1").unwrap();
        // The services know no way to a transit address: an answer shows who the flow came from.
        let services: Vec<TcpListener> = services
            .run(|| {
                for address in ["10.1.0.2/24", "10.1.0.3/24", "10.2.0.2/24"] {
                    run("ip", &format!("address add {address} dev in0"));
                }
                run("ip", "address add fd12::2/64 dev in0 nodad");
                run("ip", "link set in0 up");
                ["0.0.0.0:443", "0.0.0.0:444", "[::]:445"]
                    .map(|address| {
                        let listener = TcpListener::bind(address).unwrap();
                        listener.set_nonblocking(true).unwrap();
                        listener
                    })
                    .into()
            })
            .unwrap();
        // The link is up on both sides, and IPv6 on it, once the node itself reaches them.
        let until = Instant::now() + SOON;
        for (at, service) in ["10.1.0.2:443", "[fd12::2]:445"].into_iter().enumerate() {
            let listener = at * 2..at * 2 + 1;
            while TcpStream::connect_timeout(&service.parse().unwrap(), NEVER).is_err() {
                assert!(Instant::now() < until, "the node does not reach {service}");
            }
            assert!(accepted(&services[listener], SOON).is_some(), "{service}");
        }
        let tables = Node::settings(&plan, limits, selectors);
        let hub = Arc::new(ensure_hub(&plan, &tables).unwrap());
        let path = format!("/run/netns/{}", plan.names.hub());
        let mut node = Node {
            hub_rules: NfSocket::hub(path, hub.identity()),
            threads: HubThreads::new(Arc::clone(&hub)),
            plan,
            ipam,
            tables,
            limits,
            root_rules: NfSocket::root(),
            services,
        };
        node.forward_to(selectors);
        node
    }

    /// Writes the host's own table over, for `selectors`.
    fn forward_to(&mut self, selectors: &DirectSelectors) {
        let table = PolicyTable::new(PolicyTableSettings {
            names: self.plan.names.clone(),
            pools: self.plan.pools.clone(),
            deny: Arc::new(deny()),
            marks: MarkRange::DEFAULT,
            resolver: "1.1.1.1:53".parse().unwrap(),
            direct: selectors.clone(),
        });
        apply_alone(&mut self.root_rules, &table.install(), "the policy table").unwrap();
    }

    /// Starts the hub's tables again, for `selectors`, over what is there.
    fn start_again(&mut self, selectors: &DirectSelectors) {
        self.tables = Node::settings(&self.plan, self.limits, selectors);
        drop(ensure_hub(&self.plan, &self.tables).unwrap());
    }

    fn admission(slot: &SlotElements) -> agentrun_net::AdmissionMark {
        MarkRange::DEFAULT
            .mark(slot.generation.zone.get().into())
            .unwrap()
    }

    fn guest(&mut self, name: &str, direct: DirectRoutes) -> Guest {
        let generation = self.ipam.allocate(Instant::now()).unwrap();
        let (tap, settings) = (self.plan.names.stock_tap(name), self.plan.tap());
        let queue = self
            .threads
            .run(move || TapQueue::create(&tap, settings))
            .unwrap()
            .unwrap();
        let slot = SlotElements {
            tap: queue.name().clone(),
            index: queue.index(),
            generation,
        };
        let admission = Node::admission(&slot);
        let port = generation.listener_port();
        let worker = self
            .threads
            .run(move || {
                let listeners = [IpAddr::V4(LISTENER4), IpAddr::V6(LISTENER6)].map(|address| {
                    let address = SocketAddr::new(address, port);
                    let domain = socket2::Domain::for_address(address);
                    let socket = socket2::Socket::new(domain, socket2::Type::STREAM, None).unwrap();
                    socket.set_mark(admission.get()).unwrap();
                    if address.is_ipv6() {
                        socket.set_only_v6(true).unwrap();
                    }
                    socket.bind(&address.into()).unwrap();
                    socket.listen(64).unwrap();
                    socket.set_nonblocking(true).unwrap();
                    TcpListener::from(socket)
                });
                Vec::from(listeners)
            })
            .unwrap();
        let binding = Binding {
            direct,
            ..Binding::default()
        };
        let mark = generation.mark();
        for (rules, what) in [
            (self.tables.build(&slot), "a build"),
            (self.tables.bind(mark, binding), "a bind"),
            (self.tables.open(admission, mark, None), "the gates"),
        ] {
            apply_alone(&mut self.hub_rules, &rules, what).unwrap();
        }
        Guest {
            slot,
            queue,
            worker,
            last_port: RefCell::new(20_000),
        }
    }

    /// Opens a connection of `guest` and says who has it at its other end.
    fn opened(&self, guest: &Guest, to: &str) -> Opened {
        let Some(mut flow) = guest.open(to.parse().unwrap()) else {
            eprintln!("nobody took {to}; the host has {:?}", self.host_flows());
            return Opened::Nobody;
        };
        let until = Instant::now() + SOON;
        while Instant::now() < until {
            let direct = accepted(&self.services, Duration::ZERO);
            if let Some((mut stream, peer)) = direct {
                let leaves_by =
                    LEAVES_BY.map(ip).contains(&peer.ip()) || peer.ip() == ip("10.2.0.1");
                assert!(leaves_by, "the service sees {peer}");
                assert!(guest.talk(&mut flow, &mut stream, b"direct"), "{to}");
                return Opened::Service(flow, stream);
            }
            if let Some((mut stream, _)) = accepted(&guest.worker, Duration::ZERO) {
                assert!(guest.talk(&mut flow, &mut stream, b"worker"), "{to}");
                return Opened::Worker;
            }
        }
        panic!("{to} answered, and nobody has the connection");
    }

    fn permit(&mut self, guest: &Guest, direct: DirectRoutes) {
        let rules = self.tables.permit(guest.slot.generation.mark(), &direct);
        apply_alone(&mut self.hub_rules, &rules, "permissions").unwrap();
    }

    /// The host's own entries of flows from a transit address.
    fn host_flows(&self) -> Vec<CtEntry> {
        let mut query = NetlinkQuery::conntrack().unwrap();
        let entries = query.conntrack_dump(None).unwrap().into_iter();
        let of_guests = |source: IpAddr| self.plan.pools.iter().any(|pool| pool.contains(source));
        entries.filter(|entry| of_guests(entry.source)).collect()
    }

    fn host_entries(&self) -> usize {
        self.host_flows().len()
    }
}

#[derive(Debug)]
enum Opened {
    Service(Flow, TcpStream),
    Worker,
    Nobody,
}

impl std::fmt::Debug for Flow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} to {}", self.from, self.to)
    }
}

impl Opened {
    fn direct(self) -> (Flow, TcpStream) {
        match self {
            Opened::Service(flow, stream) => (flow, stream),
            other => panic!("not direct: {other:?}"),
        }
    }

    fn by_the_worker(&self) -> bool {
        matches!(self, Opened::Worker)
    }

    fn by_nobody(&self) -> bool {
        matches!(self, Opened::Nobody)
    }
}

fn deny() -> DenySet {
    DenySet::new(&[cidr("10.0.0.0/8"), cidr("fd12::/48")], &[], &[]).unwrap()
}

fn selectors(texts: &[&str]) -> DirectSelectors {
    let parsed = texts.iter().map(|text| text.parse().unwrap()).collect();
    let own = [cidr("10.240.0.0/16"), cidr("fd42:7362:6e61::/48")];
    DirectSelectors::new(parsed, &deny(), &own).unwrap()
}

/// What a policy that allows TCP to `cidrs` permits of `selectors`.
fn permitted(cidrs: &str, selectors: &DirectSelectors) -> DirectRoutes {
    let text = format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "cidrs": [{cidrs}]}}]}}, "deny": []}}"#
    );
    let policy = Arc::new(CanonicalPolicy::from_json(text.as_bytes()).unwrap());
    let composition = Composition::new(vec![policy], None, None, None).unwrap();
    composition.direct_routes(selectors)
}

/// Runs `test` on a node of its own; none where not root.
fn on_a_node(
    tag: &str,
    limits: HubLimits,
    selectors: DirectSelectors,
    test: impl FnOnce(Node) + Send + 'static,
) {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the direct routes' tests need root");
        return;
    }
    let pid = std::process::id();
    let (host, neighbour) = (
        format!("artest-{tag}-{pid}"),
        format!("artest-{tag}-s-{pid}"),
    );
    let node = format!("{tag}test{pid}");
    let names = HostNames::new(NodeId::parse(&node).unwrap());
    let scratch = NetNamespace::create(&host).unwrap();
    let _scratch = Scratch {
        names: vec![names.hub().to_string(), neighbour.clone(), host],
    };
    scratch
        .run(move || test(Node::new(&node, &neighbour, limits, &selectors)))
        .unwrap();
}

/// The hub counts nobody's flows: the kernel's part for it need not be loaded.
const UNCOUNTED: HubLimits = HubLimits {
    direct_flows: None,
    fragments_per_second: 1_000,
    fragment_burst: 200,
    errors_per_second: 50,
    error_burst: 20,
    flows_per_second: 500,
    flow_burst: 2_000,
    echoes_per_second: 10,
    echo_burst: 20,
    all_echoes_per_second: 1_000,
};

#[test]
fn a_flow_is_direct_where_the_policy_permits_its_whole_selector() {
    let list = selectors(&[
        "10.1.0.0/24:443-444",
        "10.1.0.2/32:443",
        "10.2.0.0/24:443",
        "[fd12::/64]:445",
    ]);
    on_a_node("whole", UNCOUNTED, list.clone(), move |mut node| {
        let whole = permitted(r#""10.1.0.0/24", "fd12::/64""#, &list);
        let a = node.guest("whole-a", whole);
        // Its policy allows one address of the first selector, which is the whole second one.
        let b = node.guest("whole-b", permitted(r#""10.1.0.2/32""#, &list));
        for to in [
            "10.1.0.2:443",
            "10.1.0.3:443",
            "10.1.0.3:444",
            "[fd12::2]:445",
        ] {
            node.opened(&a, to).direct();
        }
        // No selector holds the port, the policy allows none of the network.
        for to in ["10.1.0.2:80", "10.2.0.2:443", "[fd12::2]:443"] {
            assert!(node.opened(&a, to).by_the_worker(), "{to}");
        }
        // The node's own addresses, in the networks that it permits.
        for to in ["10.1.0.1:443", "[fd12::1]:445"] {
            assert!(node.opened(&a, to).by_the_worker(), "{to}");
        }
        node.opened(&b, "10.1.0.2:443").direct();
        for to in ["10.1.0.3:443", "10.1.0.2:444", "[fd12::2]:445"] {
            assert!(node.opened(&b, to).by_the_worker(), "{to}");
        }

        // The host has an entry of each direct flow, which goes with the guest's own.
        assert_eq!(node.host_entries(), 5);
        let pass = SweepPass::new(vec![a.slot.generation]);
        let (mut sockets, mut entries) = node
            .threads
            .run(|| {
                let sockets = NetlinkQuery::sock_diag().unwrap();
                (sockets, NetlinkQuery::conntrack().unwrap())
            })
            .unwrap();
        let swept = sweep_hub(&mut sockets, &mut entries, &pass).unwrap();
        assert!(swept.refused.is_empty(), "{:?}", swept.refused);
        assert_eq!(swept.onward.len(), 4);
        let mut host = NetlinkQuery::conntrack().unwrap();
        assert_eq!(host.delete_onward(&swept.onward).unwrap(), 0);
        assert_eq!(node.host_entries(), 1);
        // Once more is no refusal: they are gone.
        assert_eq!(host.delete_onward(&swept.onward).unwrap(), 0);
    });
}

#[test]
fn a_permission_that_goes_ends_an_open_flow_at_its_next_packet() {
    let list = selectors(&["10.1.0.0/24:443", "10.2.0.0/24:443"]);
    on_a_node("ends", UNCOUNTED, list.clone(), move |mut node| {
        let both = permitted(r#""10.0.0.0/8""#, &list);
        let guest = node.guest("ends-a", both);
        let (mut flow, mut stream) = node.opened(&guest, "10.1.0.2:443").direct();
        let (mut other, mut other_stream) = node.opened(&guest, "10.2.0.2:443").direct();
        assert!(guest.talk(&mut flow, &mut stream, b"before"));

        node.permit(&guest, permitted(r#""10.2.0.0/16""#, &list));
        assert!(!guest.talk(&mut flow, &mut stream, b"after"));
        assert!(guest.talk(&mut other, &mut other_stream, b"stays"));
        assert!(node.opened(&guest, "10.1.0.2:443").by_the_worker());

        // The permission comes back, and the flow goes on with what the guest sends again.
        node.permit(&guest, both);
        assert!(guest.talk(&mut flow, &mut stream, b"after"));

        // A closed gate silences the guest whatever it is permitted, and nothing reaches it.
        let mark = guest.slot.generation.mark();
        let close = node.tables.close(Node::admission(&guest.slot), mark);
        apply_alone(&mut node.hub_rules, &close, "the gates").unwrap();
        assert!(!guest.talk(&mut flow, &mut stream, b"closed"));
        stream.write_all(b"late").unwrap();
        assert!(guest.hear(&flow, NEVER, |_| true).is_none());

        // The slot goes, and the next generation of its mark has no permission of it.
        let destroy = node.tables.destroy_slot(&guest.slot);
        apply_alone(&mut node.hub_rules, &destroy, "a destroy").unwrap();
        let builds = [
            node.tables.build(&guest.slot),
            node.tables.bind(mark, Binding::default()),
            node.tables.open(Node::admission(&guest.slot), mark, None),
        ];
        for build in &builds {
            apply_alone(&mut node.hub_rules, build, "the next run's").unwrap();
        }
        assert!(node.opened(&guest, "10.2.0.2:443").by_the_worker());
    });
}

#[test]
fn a_start_with_another_list_leaves_no_permission_of_the_one_before() {
    let first = selectors(&["10.1.0.0/24:443", "10.2.0.0/24:443"]);
    on_a_node("lists", UNCOUNTED, first.clone(), move |mut node| {
        let guest = node.guest("lists-a", permitted(r#""10.1.0.0/16""#, &first));
        let (mut flow, mut stream) = node.opened(&guest, "10.1.0.2:443").direct();
        // The place that stood for the first network stands for the second now.
        let second = selectors(&["10.2.0.0/24:443", "10.1.0.0/24:443"]);
        node.start_again(&second);
        node.forward_to(&second);
        assert!(!guest.talk(&mut flow, &mut stream, b"unsealed"));
        for to in ["10.1.0.2:443", "10.2.0.2:443"] {
            assert!(node.opened(&guest, to).by_the_worker(), "{to}");
        }
        let live = LiveBinding {
            admission: Node::admission(&guest.slot),
            generation: guest.slot.generation.mark(),
            binding: Binding {
                direct: permitted(r#""10.1.0.0/16""#, &second),
                ..Binding::default()
            },
            new_flows_per_sec: None,
        };
        let seal = node.tables.seal(std::slice::from_ref(&guest.slot), &[live]);
        apply_alone(&mut node.hub_rules, &seal, "the seal").unwrap();
        assert!(guest.talk(&mut flow, &mut stream, b"unsealed"));
        node.opened(&guest, "10.1.0.2:443").direct();
        assert!(node.opened(&guest, "10.2.0.2:443").by_the_worker());

        // The host forwards to a selector of its own table alone, whatever the hub permits.
        node.permit(&guest, permitted(r#""10.0.0.0/8""#, &second));
        node.forward_to(&selectors(&["10.1.0.0/24:443"]));
        assert!(node.opened(&guest, "10.2.0.2:443").by_nobody());
        node.opened(&guest, "10.1.0.2:443").direct();
        node.forward_to(&DirectSelectors::default());
        assert!(node.opened(&guest, "10.1.0.2:443").by_nobody());

        // A node with no such route sends every flow to its worker.
        node.start_again(&DirectSelectors::default());
        assert!(node.opened(&guest, "10.1.0.2:443").by_the_worker());
    });
}

/// Needs the kernel's `nft_connlimit` beside the rest, and never has it loaded: skipped where it
/// is not.
#[test]
fn a_guest_holds_as_many_direct_flows_as_the_node_allows() {
    if !std::path::Path::new("/sys/module/nft_connlimit").exists() {
        eprintln!("skipped: nft_connlimit is not loaded");
        return;
    }
    let limits = HubLimits {
        direct_flows: Some(3),
        ..UNCOUNTED
    };
    let list = selectors(&["10.1.0.0/24:443"]);
    on_a_node("counts", limits, list.clone(), move |mut node| {
        let all = permitted(r#""10.1.0.0/24""#, &list);
        let (a, b) = (node.guest("counts-a", all), node.guest("counts-b", all));
        let mut held: Vec<_> = (0..3)
            .map(|_| node.opened(&a, "10.1.0.2:443").direct())
            .collect();
        assert!(node.opened(&a, "10.1.0.2:443").by_nobody());
        let (first, stream) = &mut held[0];
        assert!(a.talk(first, stream, b"open"));
        node.opened(&b, "10.1.0.2:443").direct();
        let mut looks = node.threads.run(NetlinkQuery::conntrack).unwrap().unwrap();
        let look = look_at_hub(&mut looks).unwrap();
        // A refused guest asks twice.
        assert_eq!((look.refused_direct, look.refused_tcp), (2, 0));
        assert_eq!(look.refused_taps, [a.slot.tap.to_string()]);
    });
}

/// The guest's IPv4 address is one the frames above name.
#[test]
fn the_frames_come_from_the_guest_s_address() {
    let link = GuestLink::of(cidr("169.254.0.20/30")).unwrap();
    assert_eq!(link.guest, IpAddr::V4(Ipv4Addr::new(169, 254, 0, 21)));
}
