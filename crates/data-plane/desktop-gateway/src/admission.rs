//! Who gets a place, in two stages.
//!
//! A socket that has proved nothing holds a place among the few that negotiate, of which one
//! client's address has a share. A session has a place of its own only once the owner accepted its
//! ticket, and one sandbox has a share of those.

use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use agentrun_desktop_protocol::CertificatePin;
use agentrun_sdk::SandboxId;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use crate::metrics::METRICS;
use crate::refusal::Refusal;

/// How long a new session of a desktop counts as the reason for the end of an older one.
const REPLACES: Duration = Duration::from_secs(60);

/// The sockets that negotiate.
#[derive(Debug)]
pub(crate) struct Negotiators {
    places: Arc<Semaphore>,
    bound: usize,
    per_client: usize,
    clients: Mutex<AHashMap<IpAddr, usize>>,
}

/// A socket that negotiates, until it drops.
#[derive(Debug)]
pub(crate) struct Negotiating {
    of: Arc<Negotiators>,
    client: Option<IpAddr>,
    _place: OwnedSemaphorePermit,
}

impl Negotiators {
    pub(crate) fn new(places: usize, per_client: usize) -> Arc<Self> {
        Arc::new(Negotiators {
            places: Arc::new(Semaphore::new(places)),
            bound: places,
            per_client,
            clients: Mutex::default(),
        })
    }

    /// The sockets that negotiate now.
    pub(crate) fn len(&self) -> usize {
        self.bound.saturating_sub(self.places.available_permits())
    }

    /// A place for a socket of `client`, which is `None` where the address is not known; `None`
    /// where there is no place, or the client has its share.
    pub(crate) fn enter(self: &Arc<Self>, client: Option<IpAddr>) -> Option<Negotiating> {
        let place = Arc::clone(&self.places).try_acquire_owned().ok()?;
        let client = client.map(host);
        if let Some(address) = client {
            let mut clients = self.clients.lock();
            let count = clients.entry(address).or_insert(0);
            if *count >= self.per_client {
                return None;
            }
            *count += 1;
        }
        METRICS.negotiations.inc();
        Some(Negotiating {
            of: Arc::clone(self),
            client,
            _place: place,
        })
    }
}

/// The address, or the network of 64 bits that a site gives one host.
fn host(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) >> 64 << 64)),
        v4 => v4,
    }
}

impl Drop for Negotiating {
    fn drop(&mut self) {
        METRICS.negotiations.dec();
        let Some(client) = self.client else { return };
        let mut clients = self.of.clients.lock();
        if let Some(count) = clients.get_mut(&client) {
            *count -= 1;
            if *count == 0 {
                clients.remove(&client);
            }
        }
    }
}

/// One session of a sandbox.
#[derive(Debug)]
struct Entry {
    number: u64,
    pin: CertificatePin,
    /// When its relay began.
    relays: Option<Instant>,
}

#[derive(Debug, Default)]
struct Open {
    next: u64,
    by_sandbox: AHashMap<SandboxId, Vec<Entry>>,
}

/// The sessions whose tickets the owner accepted.
#[derive(Debug)]
pub(crate) struct Sessions {
    places: Arc<Semaphore>,
    bound: usize,
    per_sandbox: usize,
    open: Mutex<Open>,
}

/// A session, until it drops.
#[derive(Debug)]
pub(crate) struct Session {
    of: Arc<Sessions>,
    sandbox: SandboxId,
    number: u64,
    began: Instant,
    _place: OwnedSemaphorePermit,
}

impl Sessions {
    pub(crate) fn new(bound: usize, per_sandbox: usize) -> Arc<Self> {
        METRICS
            .sessions_limit
            .set(i64::try_from(bound).unwrap_or(i64::MAX));
        Arc::new(Sessions {
            places: Arc::new(Semaphore::new(bound)),
            bound,
            per_sandbox,
            open: Mutex::default(),
        })
    }

    /// A place for a session of `sandbox`, whose listener has `pin`.
    pub(crate) fn admit(
        self: &Arc<Self>,
        sandbox: SandboxId,
        pin: CertificatePin,
    ) -> Result<Session, Refusal> {
        let place = Arc::clone(&self.places)
            .try_acquire_owned()
            .map_err(|_| Refusal::Admission)?;
        let mut open = self.open.lock();
        let number = open.next;
        let of_sandbox = open.by_sandbox.entry(sandbox).or_default();
        if of_sandbox.len() >= self.per_sandbox {
            return Err(Refusal::SandboxSessions);
        }
        of_sandbox.push(Entry {
            number,
            pin,
            relays: None,
        });
        open.next += 1;
        METRICS.sessions.inc();
        Ok(Session {
            of: Arc::clone(self),
            sandbox,
            number,
            began: Instant::now(),
            _place: place,
        })
    }

    /// The sessions open.
    pub(crate) fn len(&self) -> usize {
        self.bound.saturating_sub(self.places.available_permits())
    }
}

impl Session {
    /// The session's relay begins.
    pub(crate) fn relays(&self) {
        let mut open = self.of.open.lock();
        let of_sandbox = open.by_sandbox.get_mut(&self.sandbox);
        for entry in of_sandbox.into_iter().flatten() {
            if entry.number == self.number {
                entry.relays = Some(Instant::now());
            }
        }
    }

    /// Whether a newer session of the same desktop began a moment ago: a desktop has one
    /// connection, and the guest ends the one it had.
    pub(crate) fn is_replaced(&self) -> bool {
        let open = self.of.open.lock();
        let Some(of_sandbox) = open.by_sandbox.get(&self.sandbox) else {
            return false;
        };
        let Some(own) = of_sandbox.iter().find(|entry| entry.number == self.number) else {
            return false;
        };
        of_sandbox.iter().any(|entry| {
            entry.number > self.number
                && entry.pin == own.pin
                && entry.relays.is_some_and(|at| at.elapsed() < REPLACES)
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        METRICS.sessions.dec();
        METRICS
            .session_seconds
            .observe_duration(self.began.elapsed());
        let mut open = self.of.open.lock();
        if let Some(of_sandbox) = open.by_sandbox.get_mut(&self.sandbox) {
            of_sandbox.retain(|entry| entry.number != self.number);
            if of_sandbox.is_empty() {
                open.by_sandbox.remove(&self.sandbox);
            }
        }
    }
}

#[cfg(test)]
#[path = "admission.test.rs"]
mod tests;
