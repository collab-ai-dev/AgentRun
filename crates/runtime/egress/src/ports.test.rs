use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::*;
use crate::places::{Counted, WorkerPlaces};

const COOL: Duration = Duration::from_secs(120);

/// Ports by number, with none of the host's.
#[derive(Default)]
struct Numbers {
    next: AtomicU32,
    /// The host has no port more.
    none: AtomicBool,
    /// The mark whose sessions fail, and how.
    fails: Mutex<Option<(u32, io::ErrorKind)>>,
}

impl Sockets for Numbers {
    type Lease = u32;
    type Session = u32;

    fn lease(&self, _v6: bool) -> io::Result<Option<u32>> {
        let none = self.none.load(Ordering::Relaxed);
        Ok((!none).then(|| self.next.fetch_add(1, Ordering::Relaxed)))
    }

    fn session(&self, lease: &u32, _destination: SocketAddr, mark: u32) -> io::Result<u32> {
        match *self.fails.lock() {
            Some((fails, kind)) if fails == mark => Err(kind.into()),
            _ => Ok(*lease),
        }
    }
}

fn pool(ports: usize) -> Arc<PortPool<Numbers>> {
    PortPool::new(Numbers::default(), ports, COOL)
}

/// A sandbox with places to spare.
fn owner() -> Arc<SandboxPlaces> {
    WorkerPlaces::new(Counted::Tuples, 100_000, 1).sandbox(100_000)
}

fn at(host: u16, port: u16) -> SocketAddr {
    let [a, b] = host.to_be_bytes();
    ([192, 0, a, b], port).into()
}

type Tuples = Vec<OpenTuple<Numbers>>;

/// The tuples `owner` opens to `destination` until it is refused, at most `most`, and why.
fn fill(
    pool: &Arc<PortPool<Numbers>>,
    owner: &Arc<SandboxPlaces>,
    destination: SocketAddr,
    most: usize,
) -> (Tuples, Option<FlowRefusal>) {
    let mut tuples = Vec::new();
    while tuples.len() < most {
        match pool.open(owner, destination, 1).unwrap() {
            Ok((tuple, _)) => tuples.push(tuple),
            Err(refusal) => return (tuples, Some(refusal)),
        }
    }
    (tuples, None)
}

#[test]
fn sessions_share_a_port_while_their_destinations_differ_and_64_at_most() {
    let (pool, owner) = (pool(MAX_PORTS), owner());
    let mut held = Vec::new();
    let mut ports = std::collections::BTreeMap::new();
    for host in 0..1_000 {
        let (tuple, port) = pool.open(&owner, at(host, 443), 1).unwrap().unwrap();
        *ports.entry(port).or_insert(0) += 1;
        held.push(tuple);
    }
    // 15 full ones and a last one of 40.
    assert_eq!(ports.len(), 16);
    assert!(ports.values().all(|sessions| *sessions <= SESSIONS_A_PORT));
    // Two sessions to one destination have two ports, and so has one of the other family.
    let (_a, first) = pool.open(&owner, at(1, 53), 1).unwrap().unwrap();
    let (_b, second) = pool.open(&owner, at(1, 53), 1).unwrap().unwrap();
    assert_ne!(first, second);
    let v6 = "[2001:db8::1]:53".parse().unwrap();
    let (_c, other) = pool.open(&owner, v6, 1).unwrap().unwrap();
    assert!(![first, second].contains(&other));
    assert_eq!(pool.held(), (18, 0));
}

#[test]
fn a_closed_tuple_cools_with_its_place_and_its_port() {
    let pool = pool(MAX_PORTS);
    let worker = WorkerPlaces::new(Counted::Tuples, 4, 1);
    let owner = worker.sandbox(2);
    let destination = at(9, 7_010);
    let (tuple, first) = pool.open(&owner, destination, 1).unwrap().unwrap();
    drop(tuple);
    // Another session to the destination gets another port, and the place stays the owner's.
    let (tuple, second) = pool.open(&owner, destination, 1).unwrap().unwrap();
    assert_ne!(first, second);
    assert_eq!(owner.taken(), 2);
    let refused = pool.open(&owner, destination, 1).unwrap().unwrap_err();
    assert_eq!(refused, FlowRefusal::SandboxTuples);
    assert!(!pool.let_cooled_go(Instant::now() + COOL / 2));
    assert_eq!(pool.held(), (2, 1));
    // Cooled: the place comes back, and the lease goes with its last tuple.
    assert!(!pool.let_cooled_go(Instant::now() + COOL));
    assert_eq!((pool.held(), owner.taken()), ((1, 0), 1));
    // The lowest index is taken again first, on a port of its own.
    let (again, third) = pool.open(&owner, destination, 1).unwrap().unwrap();
    assert_eq!(again.index, 0);
    assert!(![first, second].contains(&third));
    drop((tuple, again));
    pool.let_cooled_go(Instant::now() + COOL);
    assert_eq!((pool.held(), owner.taken()), ((0, 0), 0));
    assert!(pool.state.lock().peers.is_empty());
}

/// What one sandbox opens and closes never refuses another its part, to a busy server too.
#[test]
fn a_greedy_sandbox_leaves_every_other_its_part_and_the_upper_half_of_the_ports() {
    let pool = pool(MAX_PORTS);
    let worker = WorkerPlaces::new(Counted::Tuples, MAX_TUPLES, 50);
    let greedy = worker.sandbox(MAX_TUPLES_PER_SANDBOX);
    let busy = at(1, 443);
    let (tuples, refusal) = fill(&pool, &greedy, busy, 10_000);
    assert_eq!(refusal, Some(FlowRefusal::UdpPorts));
    assert_eq!(tuples.len(), MAX_PORTS / 2, "the lower half");
    // It opens to others until it is at its own bound; closing gives it nothing back.
    drop(tuples);
    let mut open = Vec::new();
    let refused = loop {
        let host = 2 + (open.len() / 1_000) as u16;
        match pool.open(&greedy, at(host, 443), 1).unwrap() {
            Ok((tuple, _)) => open.push(tuple),
            Err(refusal) => break refusal,
        }
    };
    assert_eq!(refused, FlowRefusal::SandboxTuples);
    assert_eq!(greedy.taken(), MAX_TUPLES_PER_SANDBOX);
    // Three more as greedy take every common place.
    let others: Vec<_> = (0..3)
        .map(|_| worker.sandbox(MAX_TUPLES_PER_SANDBOX))
        .collect();
    for (n, other) in others.iter().enumerate() {
        for m in 0..8 {
            open.extend(fill(&pool, other, at(100 + 10 * n as u16 + m, 443), 1_024).0);
        }
    }
    let refused = others[2].take().unwrap_err();
    assert_eq!(refused, FlowRefusal::WorkerTuples);
    // Each sandbox that comes still opens its part, all of it to the busy server.
    for _ in 0..12 {
        let next = worker.sandbox(MAX_TUPLES_PER_SANDBOX);
        let (part, refusal) = fill(&pool, &next, busy, 10_000);
        assert_eq!(part.len(), 327);
        assert_eq!(refusal, Some(FlowRefusal::WorkerTuples));
        open.extend(part);
    }
}

#[test]
fn a_session_that_fails_leaves_no_lease_and_no_place() {
    let (pool, owner) = (pool(4), owner());
    let destination = at(9, 7_010);
    *pool.sockets.fails.lock() = Some((7, io::ErrorKind::NetworkUnreachable));
    let error = pool.open(&owner, destination, 7).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NetworkUnreachable);
    assert_eq!((pool.held(), owner.taken()), ((0, 0), 0));
    assert!(pool.state.lock().peers.is_empty());
    // On a lease that others share as well.
    let (_shared, port) = pool.open(&owner, at(8, 7_010), 1).unwrap().unwrap();
    pool.open(&owner, destination, 7).unwrap_err();
    assert_eq!((pool.held(), owner.taken()), ((1, 0), 1));
    let (_tuple, same) = pool.open(&owner, destination, 1).unwrap().unwrap();
    assert_eq!(same, port);
    // A port that a program of the host stands in the way of rests, and the next is tried; it
    // costs the sandbox no place.
    *pool.sockets.fails.lock() = Some((7, io::ErrorKind::AddrInUse));
    let error = pool.open(&owner, at(7, 7_010), 7).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    assert_eq!((pool.held(), owner.taken()), ((1, 1), 2));
    pool.let_cooled_go(Instant::now() + COOL);
    assert_eq!(pool.held(), (1, 0));
}

/// A host without a port left refuses a session only where no lease has room for it.
#[test]
fn sessions_go_on_with_the_leases_there_are_where_the_host_has_no_port_more() {
    let (pool, owner) = (pool(MAX_PORTS), owner());
    let busy = at(1, 443);
    let (mut tuples, _) = fill(&pool, &owner, busy, 3);
    // A gap before the last lease.
    drop(tuples.remove(1));
    pool.let_cooled_go(Instant::now() + COOL);
    assert_eq!(pool.held(), (2, 0));
    pool.sockets.none.store(true, Ordering::Relaxed);
    let before = METRICS.udp_port_shortages_total.value();
    let (others, refused) = fill(&pool, &owner, at(2, 443), 10);
    assert_eq!((others.len(), refused), (2, Some(FlowRefusal::UdpPorts)));
    assert!(METRICS.udp_port_shortages_total.value() > before);
    assert_eq!(pool.held(), (2, 0));
    pool.sockets.none.store(false, Ordering::Relaxed);
    pool.open(&owner, busy, 1).unwrap().unwrap();
    assert_eq!(pool.held(), (3, 1));
}

/// Ports of the host, unmarked: a mark needs a privilege.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct Unmarked;

// Needs Linux: only it keeps datagrams from a lease.
#[cfg(target_os = "linux")]
impl Sockets for Unmarked {
    type Lease = std::net::UdpSocket;
    type Session = std::net::UdpSocket;

    fn lease(&self, v6: bool) -> io::Result<Option<std::net::UdpSocket>> {
        crate::sys::port_lease(v6).map(Some)
    }

    fn session(
        &self,
        lease: &std::net::UdpSocket,
        destination: SocketAddr,
        _mark: u32,
    ) -> io::Result<std::net::UdpSocket> {
        crate::sys::udp_on(lease, destination, None)
    }
}

/// The host's own port rules: a lease keeps its port from every other program for as long as a
/// tuple of it cools, and each session on it hears its own server alone.
#[cfg(target_os = "linux")]
#[test]
fn a_leased_port_is_nobody_else_s_until_its_last_tuple_has_cooled() {
    use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
    let owner = owner();
    let pool = PortPool::new(Unmarked, 16, COOL);
    for local in [
        std::net::IpAddr::from(Ipv4Addr::LOCALHOST),
        Ipv6Addr::LOCALHOST.into(),
    ] {
        let servers = [(); 2].map(|()| UdpSocket::bind((local, 0)).unwrap());
        let [one, two] = servers
            .each_ref()
            .map(|server| server.local_addr().unwrap());
        let (first, a) = pool.open(&owner, one, 0).unwrap().unwrap();
        let (second, b) = pool.open(&owner, two, 0).unwrap().unwrap();
        let port = a.local_addr().unwrap().port();
        assert_eq!(b.local_addr().unwrap().port(), port, "they share it");
        let mut buffer = [0; 16];
        for (server, session, text) in [(&servers[0], &a, b"to a"), (&servers[1], &b, b"to b")] {
            server.send_to(text, (local, port)).unwrap();
            session.set_nonblocking(false).unwrap();
            let timeout = Some(Duration::from_secs(5));
            session.set_read_timeout(timeout).unwrap();
            let (length, _) = session.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[..length], text);
        }
        // Closed, the port stays the worker's, and a late answer reaches nobody.
        drop((a, b));
        drop((first, second));
        servers[0].send_to(b"late", (local, port)).unwrap();
        assert!(UdpSocket::bind((local, port)).is_err());
        let (next, c) = pool.open(&owner, one, 0).unwrap().unwrap();
        assert_ne!(c.local_addr().unwrap().port(), port);
        drop(c);
        drop(next);
        while pool.let_cooled_go(Instant::now() + COOL) {}
        assert_eq!(pool.held(), (0, 0));
        UdpSocket::bind((local, port)).unwrap();
    }
}
