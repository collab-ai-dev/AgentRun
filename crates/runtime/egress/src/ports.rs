//! The source ports of a worker's UDP sessions. A lease holds a port of the host for as long as a
//! tuple of it (the port, and the address and port it sends to) is open or cools: no other program
//! gets the port, so none gets a late answer to a guest. Sessions share a lease as long as their
//! destinations differ.
//!
//! A lease is one of the ports that all the workers of the host share ([`crate::part`]). Where they
//! have none left, sessions go on with the leases the worker has.
//!
//! The kernel tells connected sockets of one port apart by their remote address. It looks at every
//! socket of the port for each datagram, so a lease serves [`SESSIONS_A_PORT`] and no more.
//!
//! A tuple is a place of its sandbox from its session's begin until it has cooled, long after the
//! session: a sandbox cannot open and close its way through the ports of all. The upper half of
//! the ports to one destination stays for the sandboxes that are inside their part.

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::Mutex;

use crate::metrics::METRICS;
use crate::part::Part;
use crate::places::{FlowRefusal, Place, SandboxPlaces};

/// The source ports a worker leases of each address family.
pub const MAX_PORTS: usize = 8_192;
/// The tuples of a worker, open or cooling.
pub const MAX_TUPLES: u32 = 32_768;
/// The tuples of one sandbox, open or cooling.
pub const MAX_TUPLES_PER_SANDBOX: u32 = 8_192;
/// The sessions that share one port.
pub const SESSIONS_A_PORT: usize = 64;
/// The ports tried where a program of the host stands in the way of one.
const TRIES: usize = 8;
/// The tuples one pass over the cooled ones lets go, so it holds the lock for a short time.
const PASS: usize = 1_024;

/// Makes the sockets of a pool.
pub trait Sockets: Send + Sync {
    /// Holds a port of the host.
    type Lease: Send;
    /// A session's socket.
    type Session;

    /// Takes a port of the host that nobody has, of IPv6 where `v6`, and holds it; none where the
    /// host has none left for this worker.
    fn lease(&self, v6: bool) -> io::Result<Option<Self::Lease>>;

    /// A socket on the port of `lease`, connected to `destination` and marked with `mark`.
    fn session(
        &self,
        lease: &Self::Lease,
        destination: SocketAddr,
        mark: u32,
    ) -> io::Result<Self::Session>;
}

/// The sockets of the host's namespace, on ports of the workers' part.
#[derive(Debug)]
pub struct HostSockets {
    part: Arc<Part>,
}

impl HostSockets {
    /// Sockets on the workers' part of the host's ports as they are now.
    pub fn new() -> Self {
        HostSockets {
            part: Arc::new(Part::of_host()),
        }
    }
}

impl Default for HostSockets {
    fn default() -> Self {
        HostSockets::new()
    }
}

/// A port of the host, given back with its last holder.
#[derive(Debug)]
pub struct HostLease {
    /// Closed first: the port is the host's again before it counts as such.
    socket: std::net::UdpSocket,
    _counted: Counted,
}

/// One port of a part.
#[derive(Debug)]
struct Counted {
    part: Arc<Part>,
    v6: bool,
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.part.give_back(self.v6);
    }
}

impl Sockets for HostSockets {
    type Lease = HostLease;
    type Session = std::net::UdpSocket;

    fn lease(&self, v6: bool) -> io::Result<Option<HostLease>> {
        if !self.part.take(v6, Instant::now())? {
            return Ok(None);
        }
        let counted = Counted {
            part: Arc::clone(&self.part),
            v6,
        };
        match crate::sys::port_lease(v6) {
            Ok(socket) => Ok(Some(HostLease {
                socket,
                _counted: counted,
            })),
            // The host's own programs have the rest.
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn session(
        &self,
        lease: &HostLease,
        destination: SocketAddr,
        mark: u32,
    ) -> io::Result<std::net::UdpSocket> {
        crate::sys::udp_on(&lease.socket, destination, Some(mark))
    }
}

struct Lease<L> {
    held: L,
    /// Its tuples, open or cooling.
    tuples: usize,
}

/// A set of small numbers, 64 of them in a word.
#[derive(Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn word(&self, at: usize) -> u64 {
        self.0.get(at).copied().unwrap_or(0)
    }

    fn insert(&mut self, number: usize) {
        let at = number / 64;
        if self.0.len() <= at {
            self.0.resize(at + 1, 0);
        }
        self.0[at] |= 1 << (number % 64);
    }

    fn remove(&mut self, number: usize) {
        if let Some(word) = self.0.get_mut(number / 64) {
            *word &= !(1 << (number % 64));
        }
    }
}

struct Family<L> {
    leases: Vec<Option<Lease<L>>>,
    /// The indexes that have a lease.
    leased: Bits,
    /// The leases without room.
    full: Bits,
}

impl<L> Default for Family<L> {
    fn default() -> Self {
        Family {
            leases: Vec::new(),
            leased: Bits::default(),
            full: Bits::default(),
        }
    }
}

impl<L> Family<L> {
    fn is_leased(&self, index: usize) -> bool {
        self.leases.get(index).is_some_and(Option::is_some)
    }

    /// Counts one tuple more on the lease.
    fn fill(&mut self, index: usize) {
        if let Some(lease) = self.leases.get_mut(index).and_then(Option::as_mut) {
            lease.tuples += 1;
            if lease.tuples >= SESSIONS_A_PORT {
                self.full.insert(index);
            }
        }
    }

    /// Lets one tuple of the lease go, and the lease with its last.
    fn let_go(&mut self, index: usize) {
        if let Some(place) = self.leases.get_mut(index)
            && let Some(lease) = place
        {
            lease.tuples -= 1;
            self.full.remove(index);
            if lease.tuples == 0 {
                *place = None;
                self.leased.remove(index);
                METRICS.udp_ports_leased.dec();
            }
        }
    }
}

/// The ports of one destination, by their index among the leases.
#[derive(Default)]
struct Peer {
    /// Its tuples, open or cooling.
    tuples: usize,
    /// Their indexes.
    taken: Bits,
}

impl Peer {
    /// The lowest index below `limit` that the destination has no tuple on and whose lease has
    /// room, or is yet to be made where `new`.
    fn next<L>(&self, family: &Family<L>, limit: usize, new: bool) -> Option<usize> {
        (0..limit.div_ceil(64)).find_map(|at| {
            let mut free = !(self.taken.word(at) | family.full.word(at));
            if !new {
                free &= family.leased.word(at);
            }
            let index = at * 64 + free.trailing_zeros() as usize;
            (free != 0 && index < limit).then_some(index)
        })
    }

    fn fill(&mut self, index: usize) {
        self.taken.insert(index);
        self.tuples += 1;
    }
}

/// A tuple nobody opens until it has cooled.
struct Cooling {
    until: Instant,
    destination: SocketAddr,
    index: usize,
    /// Its sandbox's place; none of a port that a program of the host holds.
    _place: Option<Place>,
}

struct State<L> {
    /// Of IPv4, then of IPv6.
    families: [Family<L>; 2],
    peers: AHashMap<SocketAddr, Peer>,
    /// The cooling tuples. Each cools for the same time, so the first is free first.
    cooling: VecDeque<Cooling>,
}

/// The source ports of a worker.
pub struct PortPool<S: Sockets = HostSockets> {
    sockets: S,
    ports: usize,
    cooldown: Duration,
    state: Mutex<State<S::Lease>>,
}

impl<S: Sockets> std::fmt::Debug for PortPool<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("PortPool")
            .field("destinations", &state.peers.len())
            .field("cooling", &state.cooling.len())
            .finish_non_exhaustive()
    }
}

impl<S: Sockets> PortPool<S> {
    /// A pool of at most `ports` ports of each family, whose tuples cool for `cooldown`.
    pub fn new(sockets: S, ports: usize, cooldown: Duration) -> Arc<Self> {
        Arc::new(PortPool {
            sockets,
            ports,
            cooldown,
            state: Mutex::new(State {
                families: [Family::default(), Family::default()],
                peers: AHashMap::new(),
                cooling: VecDeque::new(),
            }),
        })
    }

    /// Opens a tuple of `owner` to `destination` with its socket, marked with `mark`, or says
    /// which bound refuses it. The tuple is to outlive the socket. Until the socket is connected
    /// it takes any datagram for its port, a late answer to another sandbox too: its reader drops
    /// what `destination` did not send.
    #[allow(clippy::type_complexity)]
    pub fn open(
        self: &Arc<Self>,
        owner: &Arc<SandboxPlaces>,
        destination: SocketAddr,
        mark: u32,
    ) -> io::Result<Result<(OpenTuple<S>, S::Session), FlowRefusal>> {
        let place = match owner.take() {
            Ok(place) => place,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let limit = match place.of_part() {
            true => self.ports,
            false => self.ports.div_ceil(2),
        };
        let v6 = destination.is_ipv6();
        let mut state = self.state.lock();
        let State {
            families,
            peers,
            cooling,
        } = &mut *state;
        let family = &mut families[usize::from(v6)];
        let peer = peers.entry(destination).or_default();
        let mut opened = Ok(Err(FlowRefusal::UdpPorts));
        let mut new = true;
        for _ in 0..TRIES {
            let Some(index) = peer.next(family, limit, new) else {
                break;
            };
            match self.open_at(family, index, destination, mark) {
                // The host has no port more for this worker: a lease it has may serve.
                Ok(None) => {
                    METRICS.udp_port_shortages_total.inc();
                    new = false;
                }
                Ok(Some(session)) => {
                    family.fill(index);
                    peer.fill(index);
                    let tuple = OpenTuple {
                        pool: Arc::clone(self),
                        destination,
                        index,
                        place: Some(place),
                    };
                    return Ok(Ok((tuple, session)));
                }
                // A program of the host took the number for an address of its own since the lease
                // was made: the pair rests as if it had been used, and another port is tried.
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    if family.is_leased(index) {
                        family.fill(index);
                        peer.fill(index);
                        cooling.push_back(Cooling {
                            until: Instant::now() + self.cooldown,
                            destination,
                            index,
                            _place: None,
                        });
                    }
                    opened = Err(error);
                }
                Err(error) => {
                    opened = Err(error);
                    break;
                }
            }
        }
        if peer.tuples == 0 {
            peers.remove(&destination);
        }
        opened
    }

    /// A session on the lease `index`, made where nobody holds it; none where the host has no port
    /// for it. A lease made for a session that fails goes with it.
    fn open_at(
        &self,
        family: &mut Family<S::Lease>,
        index: usize,
        destination: SocketAddr,
        mark: u32,
    ) -> io::Result<Option<S::Session>> {
        if let Some(Some(lease)) = family.leases.get(index) {
            let session = self.sockets.session(&lease.held, destination, mark)?;
            return Ok(Some(session));
        }
        let Some(held) = self.sockets.lease(destination.is_ipv6())? else {
            return Ok(None);
        };
        let session = self.sockets.session(&held, destination, mark)?;
        if family.leases.len() <= index {
            family.leases.resize_with(index + 1, || None);
        }
        family.leases[index] = Some(Lease { held, tuples: 0 });
        family.leased.insert(index);
        METRICS.udp_ports_leased.inc();
        Ok(Some(session))
    }

    /// Lets the tuples go that have cooled at `now`, and each lease with its last tuple. Answers
    /// whether more are due: one pass takes [`PASS`] at most.
    pub fn let_cooled_go(&self, now: Instant) -> bool {
        let mut state = self.state.lock();
        let State {
            families,
            peers,
            cooling,
        } = &mut *state;
        for _ in 0..PASS {
            let Some(tuple) = cooling.pop_front_if(|tuple| tuple.until <= now) else {
                return false;
            };
            families[usize::from(tuple.destination.is_ipv6())].let_go(tuple.index);
            if let Some(peer) = peers.get_mut(&tuple.destination) {
                peer.tuples -= 1;
                peer.taken.remove(tuple.index);
                if peer.tuples == 0 {
                    peers.remove(&tuple.destination);
                }
            }
        }
        true
    }

    /// The ports leased and the tuples that cool.
    pub fn held(&self) -> (usize, usize) {
        let state = self.state.lock();
        let leases = state.families.iter().flat_map(|family| &family.leases);
        (leases.flatten().count(), state.cooling.len())
    }
}

/// An open tuple: it cools once it is dropped, after its session's socket.
pub struct OpenTuple<S: Sockets = HostSockets> {
    pool: Arc<PortPool<S>>,
    destination: SocketAddr,
    index: usize,
    place: Option<Place>,
}

impl<S: Sockets> std::fmt::Debug for OpenTuple<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenTuple")
            .field("destination", &self.destination)
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl<S: Sockets> Drop for OpenTuple<S> {
    fn drop(&mut self) {
        let mut state = self.pool.state.lock();
        let until = Instant::now() + self.pool.cooldown;
        state.cooling.push_back(Cooling {
            until,
            destination: self.destination,
            index: self.index,
            _place: self.place.take(),
        });
    }
}

/// Lets cooled tuples go once a second, for as long as the pool is there.
pub(crate) async fn keep(pool: std::sync::Weak<PortPool>) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        every.tick().await;
        let Some(pool) = pool.upgrade() else {
            return;
        };
        while pool.let_cooled_go(Instant::now()) {
            tokio::task::yield_now().await;
        }
    }
}

#[cfg(test)]
#[path = "ports.test.rs"]
mod tests;
