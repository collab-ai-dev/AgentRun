//! The part of the host's UDP ports that its workers lease, all of them together.
//!
//! The kernel hands out the ports of one range to whoever asks, so workers that take all they may
//! would leave the host's own programs none. Three quarters of the range are the workers', in
//! blocks of [`BLOCK`] ports; the rest is nobody's. A worker claims a block before it leases the
//! first port of it, and gives it back once it needs it no more. It is a number of ports that is
//! claimed and not the ports themselves, which the kernel picks.
//!
//! A claim is the name of an abstract Unix socket. A network namespace has each name once, as it
//! has each port once, and takes it back when the process ends. So workers that know nothing of
//! one another, of two versions or two nodes, share the host's ports with no file between them.
//!
//! The first who come may not take everything: the last quarter of the blocks goes to workers
//! that hold fewer than [`FEW`].

use std::io;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// The ports of a block.
pub const BLOCK: usize = 32;
/// The blocks of a family below which a worker may claim one of the last quarter.
pub const FEW: usize = 8;
/// The ports the kernel hands out where its range cannot be read: the kernel's own default.
const DEFAULT_RANGE: usize = 28_232;
/// How long a worker that found no block free waits before it looks again.
const AGAIN_AFTER: Duration = Duration::from_secs(1);

/// Claims blocks, of which each has one owner among all the workers.
pub trait Claims: Send + Sync {
    /// Holds a block until it is dropped.
    type Claim: Send;

    /// Claims the block `number` of the ports of IPv6 where `v6`, else of IPv4; none where another
    /// has it.
    fn claim(&self, v6: bool, number: usize) -> io::Result<Option<Self::Claim>>;
}

/// The claims of this host's network namespace.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostClaims;

#[cfg(target_os = "linux")]
impl Claims for HostClaims {
    type Claim = std::os::unix::net::UnixDatagram;

    fn claim(&self, v6: bool, number: usize) -> io::Result<Option<Self::Claim>> {
        use std::os::linux::net::SocketAddrExt;
        let family = if v6 { 6 } else { 4 };
        let name = format!("agentrun/udp-ports/{family}/{number}");
        let name = std::os::unix::net::SocketAddr::from_abstract_name(name)?;
        match std::os::unix::net::UnixDatagram::bind_addr(&name) {
            Ok(claim) => Ok(Some(claim)),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Only Linux has names that go with their socket, and only there a worker leases ports.
#[cfg(not(target_os = "linux"))]
impl Claims for HostClaims {
    type Claim = std::convert::Infallible;

    fn claim(&self, _v6: bool, _number: usize) -> io::Result<Option<Self::Claim>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a port lease needs Linux",
        ))
    }
}

/// What a worker holds of one family.
struct Held<C> {
    /// Its ports, at most [`BLOCK`] for each claim.
    ports: usize,
    claims: Vec<C>,
    /// No block was free a moment ago.
    none_until: Option<Instant>,
}

/// A worker's hold on the workers' part.
pub struct Part<C: Claims = HostClaims> {
    claims: C,
    /// The blocks of each family that all workers have between them.
    blocks: usize,
    /// Where this worker looks first: workers that look at the same block get in each other's way.
    start: usize,
    /// Of IPv4, then of IPv6.
    held: [Mutex<Held<C::Claim>>; 2],
}

impl<C: Claims> std::fmt::Debug for Part<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Part")
            .field("blocks", &self.blocks)
            .field("held", &[self.held(false), self.held(true)])
            .finish_non_exhaustive()
    }
}

impl Part {
    /// The part of the host's range as it is now.
    pub fn of_host() -> Self {
        let range = std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range");
        let range = range.ok().and_then(|range| ports_of(&range));
        let start = usize::try_from(std::process::id()).unwrap_or(0);
        Part::new(HostClaims, range.unwrap_or(DEFAULT_RANGE), start)
    }
}

/// The ports of a range as the kernel writes it: its first and its last port.
fn ports_of(range: &str) -> Option<usize> {
    let mut ends = range.split_ascii_whitespace().map(str::parse::<usize>);
    let (first, last) = (ends.next()?.ok()?, ends.next()?.ok()?);
    Some(last.checked_sub(first)? + 1)
}

impl<C: Claims> Part<C> {
    /// A hold on the part of a range of `range` ports, for a worker that looks for its blocks from
    /// `start` on.
    pub fn new(claims: C, range: usize, start: usize) -> Self {
        let none = || {
            Mutex::new(Held {
                ports: 0,
                claims: Vec::new(),
                none_until: None,
            })
        };
        Part {
            claims,
            blocks: (range / 4 * 3 / BLOCK).max(1),
            start,
            held: [none(), none()],
        }
    }

    /// Takes a port more at `now`. False where the workers' part has none left for this one.
    pub fn take(&self, v6: bool, now: Instant) -> io::Result<bool> {
        let mut held = self.held[usize::from(v6)].lock();
        if held.ports == held.claims.len() * BLOCK {
            if held.none_until.is_some_and(|until| now < until) {
                return Ok(false);
            }
            let common = self.blocks - self.blocks / 4;
            let last = match held.claims.len() < FEW {
                true => self.blocks,
                false => common,
            };
            let mut open = (0..common)
                .map(|at| (self.start + at) % common)
                .chain(common..last);
            let claim = open.find_map(|number| self.claims.claim(v6, number).transpose());
            let Some(claim) = claim else {
                held.none_until = Some(now + AGAIN_AFTER);
                return Ok(false);
            };
            held.claims.push(claim?);
        }
        held.ports += 1;
        Ok(true)
    }

    /// Gives a port back. A block goes back once a whole one is spare beside it, and the last with
    /// the last port.
    pub fn give_back(&self, v6: bool) {
        let mut held = self.held[usize::from(v6)].lock();
        held.ports = held.ports.saturating_sub(1);
        if held.ports == 0 {
            held.claims.clear();
        } else if held.claims.len() * BLOCK >= held.ports + 2 * BLOCK {
            held.claims.pop();
        }
    }

    /// The ports and the blocks held of a family.
    pub fn held(&self, v6: bool) -> (usize, usize) {
        let held = self.held[usize::from(v6)].lock();
        (held.ports, held.claims.len())
    }
}

#[cfg(test)]
#[path = "part.test.rs"]
mod tests;
