//! Guests of a hub without a VM: each is its TAP's queue, which a test writes and reads as a
//! guest's network stack does. The hub has its real rules, each guest an admission of the egress
//! worker in it, and behind a router stands a far host with one address of each family. Where a test
//! needs connections, [`Guest::stack`] gives a guest the network stack of a namespace.
//!
//! Needs Linux (a TUN driver, network namespaces, nf_tables), root and the `ip` tool; [`with`] says
//! why it skips where one is missing.

use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_egress::exports::ExportService;
use agentrun_egress::ports::HostSockets;
use agentrun_egress::{
    Admission, AuditLog, Binder, Binding, Bound, Budget, Counted, HubBinder, Judge, Policy,
    Resolver, WorkerPlaces, WorkerSettings, audit_path, sys as worker_sys,
};
use agentrun_identity::NodeId;
use agentrun_net::sys::{
    HubThreads, NetNamespace, NfSocket, TapQueue, apply_alone, ensure_hub, write_sysctl,
};
use agentrun_net::{
    AdmissionMark, FragmentLimits, GATEWAY_MAC, GUEST_MAC, GenerationMark, GuestLink, HostNames,
    HubLimits, HubPlan, HubSettings, HubTables, Ipam, IpamSettings, LISTENER4, LISTENER6,
    MarkRange, SlotElements, Sysctl, TapSettings,
};
use agentrun_network_policy::{CanonicalPolicy, Cidr, DenySet, DirectSelectors};
use agentrun_node_channel::net::v1 as wire;

/// The far host's addresses. Its router answers for every other one.
pub const FAR: [&str; 2] = ["93.184.215.14", "2606:2800::14"];

/// The virtio-net header and the Ethernet header before a packet.
const LINK: usize = 12 + 14;

/// ICMP, of either family.
pub const ICMP: u8 = 1;
pub const UDP: u8 = 17;
/// The ICMPv6 type of a router advertisement.
const ADVERTISEMENT: u8 = 134;

/// Runs `ip` with the words of `line`.
fn ip(line: &str) {
    let out = Command::new("ip").args(line.split(' ')).output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "ip {line}: {error}");
}

/// Takes the name of a namespace away, and with it the namespace once nothing else holds it.
fn forget(name: &str) {
    let path = format!("/run/netns/{name}");
    let _ = rustix::mount::unmount(path.as_str(), rustix::mount::UnmountFlags::DETACH);
    let _ = std::fs::remove_file(&path);
}

pub fn address(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// What a guest sends or receives in one packet, or in the fragments of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub from: IpAddr,
    pub to: IpAddr,
    /// [`ICMP`] or [`UDP`].
    pub protocol: u8,
    /// The message or the datagram with its header, its sum 0.
    pub bytes: Vec<u8>,
}

/// An echo request, its sum still 0.
pub fn request(to: IpAddr, identifier: u16, sequence: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![if to.is_ipv4() { 8 } else { 128 }, 0, 0, 0];
    bytes.extend(identifier.to_be_bytes());
    bytes.extend(sequence.to_be_bytes());
    bytes.extend(data);
    bytes
}

/// A datagram with its header, its sum still 0.
pub fn datagram(from: u16, to: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = [from.to_be_bytes(), to.to_be_bytes()].concat();
    bytes.extend((8 + data.len() as u16).to_be_bytes());
    bytes.extend([0, 0]);
    bytes.extend(data);
    bytes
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

/// The number of `protocol` in a header of the family of `address`.
fn number(protocol: u8, address: IpAddr) -> u8 {
    match protocol {
        ICMP if address.is_ipv6() => 58,
        other => other,
    }
}

/// The sum of `bytes`, whose own sum is as it stands there.
fn sum_of(from: IpAddr, to: IpAddr, protocol: u8, bytes: &[u8]) -> u16 {
    let number = [0, number(protocol, to)];
    let length = (bytes.len() as u32).to_be_bytes();
    match (from, to) {
        (IpAddr::V6(from), IpAddr::V6(to)) => {
            let ends = [from.octets(), to.octets()].concat();
            sum(&[&ends, &length, &[0, 0], &number, bytes])
        }
        (IpAddr::V4(from), IpAddr::V4(to)) if protocol != ICMP => {
            let ends = [from.octets(), to.octets()].concat();
            sum(&[&ends, &number, &length[2..], bytes])
        }
        _ => sum(&[bytes]),
    }
}

/// Where the sum of a message of `protocol` stands.
fn place_of_sum(protocol: u8) -> std::ops::Range<usize> {
    match protocol {
        UDP => 6..8,
        _ => 2..4,
    }
}

/// `packet` with the hop limit `hops`, as a guest's stack writes it: more frames than one where it
/// is larger than a packet of 1,500 bytes.
pub fn frames(packet: &Packet, hops: u8) -> Vec<Vec<u8>> {
    let mut bytes = packet.bytes.clone();
    let check = match sum_of(packet.from, packet.to, packet.protocol, &bytes) {
        0 if packet.protocol == UDP => 0xffff,
        check => check,
    };
    bytes[place_of_sum(packet.protocol)].copy_from_slice(&check.to_be_bytes());
    let protocol = number(packet.protocol, packet.to);
    let (kind, packets): (_, Vec<Vec<u8>>) = match (packet.from, packet.to) {
        (IpAddr::V4(from), IpAddr::V4(to)) => {
            let packet = |(at, part): (usize, &[u8])| {
                let more = (at + 1) * 1_480 < bytes.len();
                let place = (at * 1_480 / 8) as u16 | if more { 0x2000 } else { 0 };
                let mut ip = vec![0x45, 0];
                ip.extend((20 + part.len() as u16).to_be_bytes());
                ip.extend([0, 77]);
                ip.extend(place.to_be_bytes());
                ip.extend([hops, protocol, 0, 0]);
                ip.extend(from.octets());
                ip.extend(to.octets());
                let check = sum(&[&ip]);
                ip[10..12].copy_from_slice(&check.to_be_bytes());
                [&ip, part].concat()
            };
            let parts = bytes.chunks(1_480).enumerate();
            ([8, 0], parts.map(packet).collect())
        }
        (IpAddr::V6(from), IpAddr::V6(to)) => {
            let ends = [from.octets(), to.octets()].concat();
            let whole = bytes.len() <= 1_460;
            let packet = |(at, part): (usize, &[u8])| {
                let more = (at + 1) * 1_448 < bytes.len();
                let place = (at * 1_448) as u16 | u16::from(more);
                let mut fragment = vec![protocol, 0];
                fragment.extend(place.to_be_bytes());
                fragment.extend([0, 0, 0, 77]);
                let (next, extra) = if whole {
                    (protocol, &[][..])
                } else {
                    (44, &fragment[..])
                };
                let mut ip = vec![0x60, 0, 0, 0];
                ip.extend((extra.len() as u16 + part.len() as u16).to_be_bytes());
                ip.extend([next, hops]);
                [&ip, &ends[..], extra, part].concat()
            };
            let parts = bytes.chunks(if whole { 1_460 } else { 1_448 }).enumerate();
            ([0x86, 0xdd], parts.map(packet).collect())
        }
        _ => panic!("two families in {packet:?}"),
    };
    // A group of the link has a MAC of its own.
    let to = match packet.to {
        IpAddr::V6(group) if group.is_multicast() => {
            let [.., a, b, c, d] = group.octets();
            [0x33, 0x33, a, b, c, d]
        }
        _ => GATEWAY_MAC,
    };
    let link = [&[0; 12][..], &to, &GUEST_MAC, &kind].concat();
    let framed = packets.iter().map(|packet| [&link[..], packet].concat());
    framed.collect()
}

/// The packets the hub sends the guest, the fragments of one after the other.
#[derive(Default)]
struct Inbox {
    partial: Vec<u8>,
    packets: Vec<Packet>,
}

impl Inbox {
    /// Takes a frame. What is neither ICMP nor UDP, and what the hub's own stack asks of its
    /// neighbours, is passed over.
    fn take(&mut self, frame: &[u8]) {
        let packet = &frame[LINK..];
        let word = |at: usize| usize::from(u16::from_be_bytes([packet[at], packet[at + 1]]));
        let (from, to, place, protocol, part) = match frame[LINK - 2..LINK] {
            [8, 0] => {
                assert_eq!(sum(&[&packet[..20]]), 0);
                let address = |at: usize| {
                    let octets: [u8; 4] = packet[at..at + 4].try_into().unwrap();
                    IpAddr::from(octets)
                };
                let place = ((word(6) & 0x1fff) * 8, word(6) & 0x2000 != 0);
                let part = &packet[20..word(2)];
                (address(12), address(16), place, packet[9], part)
            }
            [0x86, 0xdd] => {
                let address = |at: usize| {
                    let octets: [u8; 16] = packet[at..at + 16].try_into().unwrap();
                    IpAddr::from(octets)
                };
                let (place, start, protocol) = match packet[6] {
                    44 => ((word(42) & !7, word(42) & 1 != 0), 48, packet[40]),
                    next => ((0, false), 40, next),
                };
                let part = &packet[start..40 + word(4)];
                (address(8), address(24), place, protocol, part)
            }
            _ => return,
        };
        let protocol = match protocol {
            1 | 58 => ICMP,
            17 => UDP,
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
        if from.is_ipv6() && protocol == ICMP && bytes[0] >= 130 {
            if bytes[0] != ADVERTISEMENT {
                return;
            }
            assert_eq!(packet[7], 255, "an advertisement that a guest drops");
        }
        // The first bit of the virtio-net header leaves the sum to the guest.
        if frame[0] & 1 == 0 {
            assert_eq!(sum_of(from, to, protocol, &bytes), 0);
        }
        bytes[place_of_sum(protocol)].fill(0);
        self.packets.push(Packet {
            from,
            to,
            protocol,
            bytes,
        });
    }
}

/// A guest.
pub struct Guest {
    pub tap: TapQueue,
    pub admission: Arc<Admission>,
    pub generation: GenerationMark,
    pub mark: AdmissionMark,
    /// The addresses that the hub gives its packets.
    pub transit: [IpAddr; 2],
    _bound: Bound,
}

impl Guest {
    /// Writes `packet` with the hop limit `hops`.
    pub fn send(&self, packet: &Packet, hops: u8) {
        for frame in frames(packet, hops) {
            self.write(&frame);
        }
    }

    /// Writes a frame as it is.
    pub fn write(&self, frame: &[u8]) {
        assert_eq!(
            rustix::io::write(self.tap.fd(), frame).unwrap(),
            frame.len()
        );
    }

    /// Every packet that reaches the guest until `count` have, or two seconds have passed; then
    /// what comes in the next tenth of a second, which is what should not.
    pub async fn received(&self, count: usize) -> Vec<Packet> {
        let mut inbox = Inbox::default();
        let mut until = Instant::now() + Duration::from_secs(if count == 0 { 0 } else { 2 });
        let mut last = count == 0;
        if last {
            until += Duration::from_millis(100);
        }
        let mut frame = vec![0; 70_000];
        while Instant::now() < until {
            match rustix::io::read(self.tap.fd(), &mut frame[..]) {
                Ok(length) => inbox.take(&frame[..length]),
                Err(error) => {
                    assert_eq!(error, rustix::io::Errno::AGAIN);
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            }
            if !last && inbox.packets.len() >= count {
                last = true;
                until = Instant::now() + Duration::from_millis(100);
            }
        }
        inbox.packets
    }
}

/// A guest's network stack: that of a namespace, whose link is a TAP of its own. What one TAP is
/// sent the other sends, as a VMM carries a guest's frames.
pub struct Stack {
    namespace: Arc<NetNamespace>,
    name: String,
    over: Arc<AtomicBool>,
    pumps: Vec<JoinHandle<()>>,
}

impl Guest {
    /// Gives the guest a stack with its link's addresses and routes. The guest sends and receives
    /// by it from now on.
    pub fn stack(&self, ipv4: GuestLink, ipv6: GuestLink) -> Stack {
        let name = format!("artest-{}-{}", self.tap.name(), std::process::id());
        let namespace = NetNamespace::create(&name).unwrap();
        let link = agentrun_net::IfName::new("eth0").unwrap();
        let queue = namespace.run(|| TapQueue::create(&link, TapSettings::alone(1_500)));
        let queue = queue.unwrap().unwrap();
        rustix::io::ioctl_fionbio(queue.fd(), true).unwrap();
        let mac = |mac: [u8; 6]| mac.map(|byte| format!("{byte:02x}")).join(":");
        ip(&format!("-n {name} link set lo up"));
        ip(&format!(
            "-n {name} link set eth0 address {}",
            mac(GUEST_MAC)
        ));
        for (link, prefix, family) in [(ipv4, "30", "-4"), (ipv6, "126 nodad", "-6")] {
            let gateway = link.gateway;
            let on = format!("-n {name} {family}");
            ip(&format!("{on} addr add {}/{prefix} dev eth0", link.guest));
            let to = format!("{gateway} lladdr {}", mac(GATEWAY_MAC));
            ip(&format!("{on} neigh replace {to} dev eth0 nud permanent"));
            ip(&format!("{on} route add default via {gateway}"));
        }
        let over = Arc::new(AtomicBool::new(false));
        let copy = |tap: &TapQueue| tap.fd().as_fd().try_clone_to_owned().unwrap();
        let ways = [
            (copy(&self.tap), copy(&queue)),
            (copy(&queue), copy(&self.tap)),
        ];
        let pumps = ways.map(|(from, to)| {
            let over = Arc::clone(&over);
            std::thread::spawn(move || pump(&from, &to, &over))
        });
        Stack {
            namespace: Arc::new(namespace),
            name,
            over,
            pumps: pumps.into(),
        }
    }
}

/// Writes what `from` is sent to `to`, until it is `over`.
fn pump(from: &OwnedFd, to: &OwnedFd, over: &AtomicBool) {
    let mut frame = vec![0; 70_000];
    let wait = rustix::event::Timespec {
        tv_sec: 0,
        tv_nsec: 20_000_000,
    };
    while !over.load(Ordering::Relaxed) {
        let mut readable = [rustix::event::PollFd::new(
            from,
            rustix::event::PollFlags::IN,
        )];
        let _ = rustix::event::poll(&mut readable, Some(&wait));
        while let Ok(length) = rustix::io::read(from, &mut frame[..]) {
            let _ = rustix::io::write(to, &frame[..length]);
        }
    }
}

impl Stack {
    /// What `job` answers, run in the guest beside the worker, which has the test's own thread.
    pub async fn run<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> T {
        let namespace = Arc::clone(&self.namespace);
        let ran = tokio::task::spawn_blocking(move || namespace.run(job).unwrap());
        ran.await.unwrap()
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        for pump in self.pumps.drain(..) {
            let _ = pump.join();
        }
        forget(&self.name);
    }
}

/// What a guest is to be: its name, the addresses its node denies, its policy, and whether the
/// worker inspects its connections.
#[derive(Clone, Copy)]
pub struct Wanted {
    pub name: &'static str,
    pub denied: &'static str,
    pub policy: &'static str,
    pub inspected: bool,
}

impl Wanted {
    /// A guest `name` that may reach everything, inspected.
    pub fn open(name: &'static str) -> Self {
        Wanted {
            name,
            denied: "",
            policy: OPEN,
            inspected: true,
        }
    }
}

/// A policy that allows everything and audits.
pub const OPEN: &str = r#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#;

/// The guests of a test and what is around them.
pub struct Guests {
    /// In the order they were asked for.
    pub guests: Vec<Guest>,
    pub ipv4: GuestLink,
    pub ipv6: GuestLink,
    pub tables: HubTables,
    pub rules: NfSocket,
    /// The name of the hub's namespace.
    pub hub: String,
    far: Arc<NetNamespace>,
    audit: PathBuf,
}

impl Guests {
    /// The guest's own address of the family of `to`.
    pub fn own(&self, to: IpAddr) -> IpAddr {
        if to.is_ipv4() {
            self.ipv4.guest
        } else {
            self.ipv6.guest
        }
    }

    /// The packet of a guest to `to`.
    pub fn packet(&self, to: IpAddr, protocol: u8, bytes: Vec<u8>) -> Packet {
        Packet {
            from: self.own(to),
            to,
            protocol,
            bytes,
        }
    }

    /// The packet a guest gets as from `from`.
    pub fn answer(&self, from: IpAddr, protocol: u8, bytes: Vec<u8>) -> Packet {
        Packet {
            from,
            to: self.own(from),
            protocol,
            bytes,
        }
    }

    /// The audit records of the guest `name`, those of one flow beside each other.
    pub fn records(&self, name: &str) -> Vec<serde_json::Value> {
        let text = std::fs::read_to_string(audit_path(&self.audit, "w")).unwrap();
        let records = text.lines().map(|line| serde_json::from_str(line).unwrap());
        let of = |record: &serde_json::Value| record["sandbox"] == name;
        let mut records: Vec<serde_json::Value> = records.filter(of).collect();
        records.sort_by_key(|record| record["flow"].as_u64());
        records
    }

    /// A UDP socket of the far host at `at`, which `answers` serves until the test ends: what it
    /// answers to a datagram goes back.
    pub fn far_serves(
        &self,
        at: SocketAddr,
        answers: impl Fn(&[u8], SocketAddr) -> Option<Vec<u8>> + Send + 'static,
    ) {
        let socket = self.far.run(move || UdpSocket::bind(at)).unwrap().unwrap();
        std::thread::spawn(move || {
            let mut buffer = vec![0; 70_000];
            while let Ok((length, peer)) = socket.recv_from(&mut buffer) {
                if let Some(answer) = answers(&buffer[..length], peer) {
                    let _ = socket.send_to(&answer, peer);
                }
            }
        });
    }

    /// The stack of the guest at `index`.
    pub fn stack(&self, index: usize) -> Stack {
        self.guests[index].stack(self.ipv4, self.ipv6)
    }

    /// Serves TCP connections to the far host at `at` until the test ends, each on a thread.
    pub fn far_accepts(&self, at: SocketAddr, serve: impl Fn(TcpStream) + Clone + Send + 'static) {
        let listener = self.far.run(move || TcpListener::bind(at));
        let listener = listener.unwrap().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let serve = serve.clone();
                std::thread::spawn(move || serve(stream));
            }
        });
    }
}

/// The policy of `document`, whose connections are `inspected`.
pub fn policy(document: &str, inspected: bool) -> Arc<Policy> {
    let document = Arc::new(CanonicalPolicy::from_json(document.as_bytes()).unwrap());
    let binding = wire::PolicyBinding {
        digest: document.digest().to_string(),
        restrictions: vec![document.digest().to_string()],
        inspection: inspected,
        ..wire::PolicyBinding::default()
    };
    Arc::new(Policy::from_binding(&binding, |_| Some(Arc::clone(&document))).unwrap())
}

/// `guest` under another policy and the mark `mark`, as a live update binds it.
pub fn replacement(guest: &Guest, mark: AdmissionMark, document: &str) -> Arc<Binding> {
    let standing = guest.admission.binding();
    let mut identity = standing.identity.clone();
    identity.admission += 1;
    identity.mark = mark.get();
    let judge = Judge {
        denials: Arc::clone(&standing.judge.denials),
        policy: policy(document, true),
    };
    Arc::new(Binding::new(identity, judge))
}

/// Runs `body` with the guests `wanted`, in namespaces of its own named for `test`, under a worker
/// of `settings`.
pub fn with(
    test: &str,
    settings: WorkerSettings,
    wanted: Vec<Wanted>,
    body: impl AsyncFnOnce(&mut Guests) + Send + 'static,
) {
    with_limits(test, settings, HubLimits::default(), wanted, body);
}

/// As [`with`], in a hub of `limits`.
pub fn with_limits(
    test: &str,
    settings: WorkerSettings,
    limits: HubLimits,
    wanted: Vec<Wanted>,
    body: impl AsyncFnOnce(&mut Guests) + Send + 'static,
) {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the {test} test needs root");
        return;
    }
    if Command::new("ip").arg("-V").output().is_err() {
        eprintln!("skipped: ip is not installed");
        return;
    }
    let pid = std::process::id();
    let (host_name, far_name) = (
        format!("artest-{test}-{pid}"),
        format!("artest-{test}f-{pid}"),
    );
    let host = NetNamespace::create(&host_name).unwrap();
    let far = Arc::new(NetNamespace::create(&far_name).unwrap());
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
        &format!("addr add {}/32 dev lo", FAR[0]),
        &format!("addr add {}/128 dev lo nodad", FAR[1]),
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
        // Every error is answered: what limits them is the hub.
        set("net/ipv4/icmp_ratemask", "0");
        set("net/ipv6/icmp/ratelimit", "0");
    })
    .unwrap();
    // The kernel tells a new link's far end up to a second late that the link is there. Until then
    // it answers no neighbour, and a first datagram would wait longer than its session lives. The
    // far host refuses this connection as soon as the two know each other.
    host.run(|| {
        for far in FAR.map(address) {
            let refused = TcpStream::connect_timeout(&(far, 9).into(), Duration::from_secs(5));
            assert_eq!(
                refused.unwrap_err().kind(),
                std::io::ErrorKind::ConnectionRefused
            );
        }
    })
    .unwrap();

    let names = HostNames::new(NodeId::parse(&format!("{test}test{pid}")).unwrap());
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
        solicited: settings.guests_solicit,
    };
    let tables = HubTables::new(HubSettings {
        names: names.clone(),
        ipv4: Some(ipv4),
        ipv6: Some(ipv6),
        marks: MarkRange::DEFAULT,
        limits,
        direct: DirectSelectors::default(),
        node_addresses: Vec::new(),
    });
    let (hub_names, tap_settings) = (names.clone(), plan.tap());
    let records = tempfile::tempdir().unwrap();
    let audit = records.path().join("audit");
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
            let settings = Arc::new(settings);
            let resolver = Resolver::new(settings.dns_resolver, settings.dns_timeout());
            let log = Arc::new(AuditLog::open(&audit, "w", 1 << 20, 1_024).unwrap());
            let binder =
                HubBinder::new(settings, Arc::new(resolver), Some(log), HostSockets::new());
            let mut guests = Vec::new();
            for wanted in wanted {
                let generation = ipam.allocate(Instant::now()).unwrap();
                let tap = hub_names.stock_tap(wanted.name);
                let queue = threads
                    .run(move || TapQueue::create(&tap, tap_settings))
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
                let binding = agentrun_net::Binding {
                    inspected: wanted.inspected,
                    ..Default::default()
                };
                for (rule, what) in [
                    (tables.build(&elements), "a build"),
                    (tables.bind(mark, binding), "a bind"),
                    (tables.open(admitted, mark, None), "the gates"),
                ] {
                    apply_alone(&mut rules, &rule, what).unwrap();
                }
                let port = generation.listener_port();
                let listener = |address: Vec<u8>| wire::Listener {
                    address,
                    port: port.into(),
                };
                let policy = policy(wanted.policy, wanted.inspected);
                let admit = wire::Admit {
                    identity: Some(wire::AdmissionIdentity {
                        network_epoch: "e1".into(),
                        sandbox_id: wanted.name.into(),
                        generation: 1,
                        admission: 1,
                        mark: admitted.get(),
                        policy_digest: policy.digest.clone(),
                    }),
                    interface: queue.name().to_string(),
                    listeners: vec![
                        listener(LISTENER4.octets().to_vec()),
                        listener(LISTENER6.octets().to_vec()),
                    ],
                    ..wire::Admit::default()
                };
                let judge = Judge {
                    denials: Arc::new(DenySet::of_lists("", wanted.denied, &[]).unwrap()),
                    policy,
                };
                let places = |counted| WorkerPlaces::new(counted, 64, 1).sandbox(32);
                let admission = Admission::from_admit(
                    &admit,
                    judge,
                    Budget::new(places(Counted::Flows), places(Counted::Tuples)),
                    &ExportService::new(),
                    Arc::new(worker_sys::set_mark),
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
                guests.push(Guest {
                    tap: queue,
                    admission,
                    generation: mark,
                    mark: admitted,
                    transit: [
                        generation.transit_v4.unwrap().into(),
                        generation.transit_v6.unwrap().into(),
                    ],
                    _bound: bound.await.unwrap(),
                });
            }
            let mut all = Guests {
                guests,
                ipv4,
                ipv6,
                tables,
                rules,
                hub: hub_names.hub().to_string(),
                far,
                audit,
            };
            body(&mut all).await;
            for guest in all.guests {
                guest.admission.cut.cancel();
                let queue = guest.tap;
                threads.run(move || queue.destroy()).unwrap().unwrap();
            }
        });
    });
    for name in [names.hub().as_ref(), &*host_name, &*far_name] {
        forget(name);
    }
    result.unwrap();
}
