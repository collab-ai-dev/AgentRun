//! The connections of clients: a place for each before it is accepted, and the connections of each
//! client address that have not shown a ticket yet.
//!
//! Opening a connection costs a client nothing, and each costs the replica a descriptor, so one
//! address may keep only so many before one of them carried a request whose ticket passed. One more
//! closes the oldest of them that has no request in hand. A connection leaves the table with its
//! first ticket, and then counts as a client's like any other.
//!
//! A client is an IPv4 address or an IPv6 network of 64 bits, which one host may have whole.
//! Addresses of trusted proxies are no clients and have no bound.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use ahash::{AHashMap, RandomState};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use crate::connection::Presence;
use crate::metrics::METRICS;

const SHARDS: usize = 64;

/// At most one line for each address in this time.
const LOG_PERIOD: Duration = Duration::from_secs(60);

/// The bounds of a replica's client connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientBounds {
    /// At once; the next ones wait in the listener's backlog.
    pub connections: usize,
    /// Of one client address before any of them carried a request whose ticket passed; 0 for no
    /// bound.
    pub per_address: usize,
}

/// A connection's place in the replica, for as long as its socket is open.
#[derive(Debug)]
pub(crate) struct Slot(#[allow(dead_code)] OwnedSemaphorePermit);

impl Slot {
    fn new(permit: OwnedSemaphorePermit) -> Self {
        METRICS.client_connections.inc();
        Slot(permit)
    }

    #[cfg(test)]
    pub(crate) fn free() -> Self {
        let slots = Arc::new(Semaphore::new(1));
        Slot::new(slots.try_acquire_owned().unwrap())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        METRICS.client_connections.dec();
    }
}

/// The client connections of a replica.
#[derive(Debug)]
pub(crate) struct Clients {
    slots: Arc<Semaphore>,
    pub(crate) crowd: Arc<Crowd>,
}

impl Clients {
    pub(crate) fn new(bounds: ClientBounds) -> Self {
        Clients {
            slots: Arc::new(Semaphore::new(bounds.connections)),
            crowd: Crowd::new(bounds.per_address),
        }
    }

    /// Waits for a place. Taken before the connection is accepted: what waits is in the backlog,
    /// where a balancer sees it, and costs this process nothing.
    pub(crate) async fn slot(&self) -> Option<Slot> {
        let permit = match Arc::clone(&self.slots).try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                METRICS.accept_waits_total.inc();
                Arc::clone(&self.slots).acquire_owned().await.ok()?
            }
        };
        Some(Slot::new(permit))
    }
}

/// What counts as one client.
fn client_of(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V4(address) => IpAddr::V4(address),
        IpAddr::V6(address) => {
            IpAddr::V6(Ipv6Addr::from_bits(address.to_bits() & (u128::MAX << 64)))
        }
    }
}

#[derive(Debug, Default)]
struct Client {
    /// In the order they opened.
    connections: BTreeMap<u64, Arc<Presence>>,
    logged: Option<Instant>,
}

#[derive(Debug, Default)]
struct Shard {
    clients: AHashMap<IpAddr, Client>,
    next: u64,
}

/// The table.
#[derive(Debug)]
pub(crate) struct Crowd {
    /// The connections of one client; 0 for no bound.
    bound: usize,
    shards: Vec<CachePadded<Mutex<Shard>>>,
    hasher: RandomState,
}

/// A connection's entry in the table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    client: IpAddr,
    number: u64,
}

impl Crowd {
    pub(crate) fn new(bound: usize) -> Arc<Self> {
        Arc::new(Crowd {
            bound,
            shards: (0..SHARDS).map(|_| CachePadded::default()).collect(),
            hasher: RandomState::new(),
        })
    }

    fn shard(&self, client: &IpAddr) -> &Mutex<Shard> {
        let index = usize::try_from(self.hasher.hash_one(client) % SHARDS as u64).unwrap_or(0);
        &self.shards[index]
    }

    /// Notes a new connection from `address`; at the bound another one of that client ends.
    pub(crate) fn enter(&self, address: IpAddr, connection: &Arc<Presence>) -> Option<Place> {
        if self.bound == 0 {
            return None;
        }
        let client = client_of(address);
        let mut guard = self.shard(&client).lock();
        let shard = &mut *guard;
        let number = shard.next;
        shard.next += 1;
        let entry = shard.clients.entry(client).or_default();
        let mut ended = None;
        if entry.connections.len() >= self.bound {
            // The new one itself, where every other has a request in hand.
            ended = entry
                .connections
                .iter()
                .find(|(_, connection)| connection.has_no_request())
                .map(|(number, connection)| (*number, Arc::clone(connection)))
                .or_else(|| Some((number, Arc::clone(connection))));
            METRICS.crowded_connections_total.inc();
            if entry.logged.is_none_or(|at| at.elapsed() >= LOG_PERIOD) {
                entry.logged = Some(Instant::now());
                tracing::warn!(%client, bound = self.bound, "a client has too many connections that showed no ticket");
            }
        }
        entry.connections.insert(number, Arc::clone(connection));
        if let Some((number, _)) = &ended {
            entry.connections.remove(number);
        }
        drop(guard);
        // Outside of the lock: what this wakes comes back to leave the table.
        if let Some((_, connection)) = ended {
            connection.stop().cancel();
        }
        Some(Place { client, number })
    }

    /// The connection showed a ticket, or ended.
    pub(crate) fn leave(&self, place: Place) {
        let mut shard = self.shard(&place.client).lock();
        if let Some(client) = shard.clients.get_mut(&place.client) {
            client.connections.remove(&place.number);
            if client.connections.is_empty() {
                shard.clients.remove(&place.client);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn connections(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| {
                let clients = &shard.lock().clients;
                clients.values().map(|c| c.connections.len()).sum::<usize>()
            })
            .sum()
    }
}

#[cfg(test)]
#[path = "crowd.test.rs"]
mod tests;
