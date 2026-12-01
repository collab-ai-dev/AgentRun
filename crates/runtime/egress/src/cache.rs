//! The resolver HTTP requests and new TLS connections validate their claimed names through,
//! and its cache, shared within the worker. Guest DNS forwarding does not fill it.
//!
//! Keyed by normalized name, query type and the network's server list. Only associated answer
//! records establish membership; aliases are followed through a bounded chain and cycles are
//! refused; a truncated UDP answer is asked again over TCP. Positive entries expire at the
//! minimum TTL of the chain, capped at one hour; zero-TTL answers and failures are not cached;
//! expired entries never serve. At most 4,096 entries and 4 MiB across 16 shards; same-key
//! lookups share a bounded flight (16 a shard, past which a lookup fetches alone and is never
//! refused). No lock is held across DNS I/O.

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::dns::{self, rtype};
use crate::servers::ask_in_order;

/// The shards of the cache.
pub const CACHE_SHARDS: usize = 16;
/// The most entries of the cache.
pub const CACHE_ENTRIES: usize = 4_096;
/// The most bytes of the cache.
pub const CACHE_BYTES: usize = 4 << 20;
/// The longest life of an entry.
pub const MAX_TTL: Duration = Duration::from_secs(3_600);
/// The flights of a shard; past them a lookup fetches alone.
pub const SHARD_FLIGHTS: usize = 16;

/// What a cache entry is found by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CacheKey {
    /// The normalized name.
    pub name: Arc<str>,
    /// The query type, A or AAAA.
    pub qtype: u16,
    /// The network's servers, in order; empty for the node's resolver.
    pub servers: Arc<[SocketAddr]>,
}

impl CacheKey {
    fn cost(&self, addresses: usize) -> usize {
        // The key, the addresses and the entry's own overhead.
        self.name.len() + self.servers.len() * 32 + addresses * 17 + 96
    }
}

/// Why a name did not resolve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveFailure {
    /// No server answered.
    Unanswered,
    /// The answer was malformed or refused.
    Malformed,
}

type Resolved = Result<Arc<[IpAddr]>, ResolveFailure>;

#[derive(Debug)]
struct Entry {
    addresses: Arc<[IpAddr]>,
    expires: Instant,
    cost: usize,
}

#[derive(Debug, Default)]
struct Shard {
    entries: AHashMap<CacheKey, Entry>,
    bytes: usize,
    flights: AHashMap<CacheKey, watch::Receiver<Option<Resolved>>>,
}

/// The resolver cache.
#[derive(Debug)]
pub struct ResolverCache {
    shards: Box<[Mutex<Shard>]>,
    hasher: ahash::RandomState,
}

impl Default for ResolverCache {
    fn default() -> Self {
        ResolverCache::new()
    }
}

impl ResolverCache {
    /// An empty cache.
    pub fn new() -> Self {
        ResolverCache {
            shards: (0..CACHE_SHARDS)
                .map(|_| Mutex::new(Shard::default()))
                .collect(),
            hasher: ahash::RandomState::new(),
        }
    }

    fn shard(&self, key: &CacheKey) -> &Mutex<Shard> {
        &self.shards[(self.hasher.hash_one(key) as usize) % CACHE_SHARDS]
    }

    /// The entries held.
    pub fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| shard.lock().entries.len())
            .sum()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The live entry of `key`.
    pub fn get(&self, key: &CacheKey, now: Instant) -> Option<Arc<[IpAddr]>> {
        let mut shard = self.shard(key).lock();
        let entry = shard.entries.get(key)?;
        if entry.expires > now {
            return Some(Arc::clone(&entry.addresses));
        }
        if let Some(gone) = shard.entries.remove(key) {
            shard.bytes -= gone.cost;
        }
        None
    }

    /// Keeps `addresses` for `ttl` (capped at an hour); a zero TTL keeps nothing.
    pub fn insert(&self, key: CacheKey, addresses: Arc<[IpAddr]>, ttl: Duration, now: Instant) {
        if ttl.is_zero() {
            return;
        }
        let cost = key.cost(addresses.len());
        let mut shard = self.shard(&key).lock();
        if let Some(old) = shard.entries.remove(&key) {
            shard.bytes -= old.cost;
        }
        let entry_bound = CACHE_ENTRIES / CACHE_SHARDS;
        let byte_bound = CACHE_BYTES / CACHE_SHARDS;
        if cost > byte_bound {
            return;
        }
        // Expired entries go first, then those nearest their end.
        shard.entries.retain(|_, entry| entry.expires > now);
        shard.bytes = shard.entries.values().map(|entry| entry.cost).sum();
        while shard.entries.len() >= entry_bound || shard.bytes + cost > byte_bound {
            let Some(victim) = shard
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.expires)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(gone) = shard.entries.remove(&victim) {
                shard.bytes -= gone.cost;
            }
        }
        shard.bytes += cost;
        shard.entries.insert(
            key,
            Entry {
                addresses,
                expires: now + ttl.min(MAX_TTL),
                cost,
            },
        );
    }

    /// The addresses of `key`: the live entry, a flight of the same key, or `fetch` (which
    /// answers the addresses and the chain's TTL). No lock is held while `fetch` runs.
    pub async fn lookup<F, Fut>(&self, key: CacheKey, fetch: F) -> Resolved
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(Vec<IpAddr>, u32), ResolveFailure>>,
    {
        let now = Instant::now();
        if let Some(addresses) = self.get(&key, now) {
            return Ok(addresses);
        }
        enum Next {
            Join(watch::Receiver<Option<Resolved>>),
            Fly(watch::Sender<Option<Resolved>>),
            Alone,
        }
        let next = {
            let mut shard = self.shard(&key).lock();
            if let Some(flight) = shard.flights.get(&key) {
                Next::Join(flight.clone())
            } else if shard.flights.len() >= SHARD_FLIGHTS {
                Next::Alone
            } else {
                let (sender, receiver) = watch::channel(None);
                shard.flights.insert(key.clone(), receiver);
                Next::Fly(sender)
            }
        };
        match next {
            Next::Fly(sender) => self.fly(key, fetch, sender).await,
            Next::Join(mut flight) => {
                let answered = flight.wait_for(Option::is_some).await;
                match answered.ok().and_then(|answer| answer.clone()) {
                    Some(result) => result,
                    None => Err(ResolveFailure::Unanswered),
                }
            }
            // Past the shard's flights: fetch alone, never refused.
            Next::Alone => self.settle(&key, fetch().await),
        }
    }

    async fn fly<F, Fut>(
        &self,
        key: CacheKey,
        fetch: F,
        sender: watch::Sender<Option<Resolved>>,
    ) -> Resolved
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(Vec<IpAddr>, u32), ResolveFailure>>,
    {
        // The flight ends however the fetch ends, a cancelled one included.
        struct Landing<'a> {
            cache: &'a ResolverCache,
            key: &'a CacheKey,
        }
        impl Drop for Landing<'_> {
            fn drop(&mut self) {
                self.cache.shard(self.key).lock().flights.remove(self.key);
            }
        }
        let landing = Landing {
            cache: self,
            key: &key,
        };
        let result = self.settle(&key, fetch().await);
        drop(landing);
        sender.send_replace(Some(result.clone()));
        result
    }

    fn settle(
        &self,
        key: &CacheKey,
        fetched: Result<(Vec<IpAddr>, u32), ResolveFailure>,
    ) -> Resolved {
        let (addresses, ttl) = fetched?;
        let addresses: Arc<[IpAddr]> = addresses.into();
        self.insert(
            key.clone(),
            Arc::clone(&addresses),
            Duration::from_secs(u64::from(ttl)),
            Instant::now(),
        );
        Ok(addresses)
    }
}

/// How the resolver reaches DNS servers: over UDP and TCP, on sockets that carry the
/// admission's mark.
pub trait DnsTransport: Send + Sync {
    /// One UDP exchange.
    fn udp(
        &self,
        server: SocketAddr,
        query: &[u8],
    ) -> impl Future<Output = io::Result<Vec<u8>>> + Send;
    /// One TCP exchange.
    fn tcp(
        &self,
        server: SocketAddr,
        query: &[u8],
    ) -> impl Future<Output = io::Result<Vec<u8>>> + Send;
}

/// The resolver of claimed names.
#[derive(Debug)]
pub struct Resolver {
    cache: ResolverCache,
    resolver: SocketAddr,
    timeout: Duration,
    next_id: AtomicU16,
}

impl Resolver {
    /// A resolver asking `resolver` where a network names no servers, each query bounded by
    /// `timeout`.
    pub fn new(resolver: SocketAddr, timeout: Duration) -> Self {
        Resolver {
            cache: ResolverCache::new(),
            resolver,
            timeout,
            next_id: AtomicU16::new(1),
        }
    }

    /// The cache.
    pub fn cache(&self) -> &ResolverCache {
        &self.cache
    }

    /// The addresses `name` resolves to in the family of `family`, through `servers`.
    pub async fn resolve<T: DnsTransport>(
        &self,
        transport: &T,
        name: &str,
        family: IpAddr,
        servers: Arc<[SocketAddr]>,
    ) -> Resolved {
        let qtype = if family.is_ipv4() {
            rtype::A
        } else {
            rtype::AAAA
        };
        let key = CacheKey {
            name: Arc::from(name),
            qtype,
            servers: Arc::clone(&servers),
        };
        self.cache
            .lookup(key, || self.fetch(transport, name, qtype, servers))
            .await
    }

    async fn fetch<T: DnsTransport>(
        &self,
        transport: &T,
        name: &str,
        qtype: u16,
        servers: Arc<[SocketAddr]>,
    ) -> Result<(Vec<IpAddr>, u32), ResolveFailure> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let query = dns::build_query(id, name, qtype);
        let parsed_query = dns::parse_query(&query).map_err(|_| ResolveFailure::Malformed)?;
        let (mut answer, server) = ask_in_order(&servers, self.resolver, self.timeout, |server| {
            transport.udp(server, &query)
        })
        .await
        .map_err(|_| ResolveFailure::Unanswered)?;
        let mut response = dns::parse_response(&answer).map_err(|_| ResolveFailure::Malformed)?;
        if response.truncated {
            answer = tokio::time::timeout(self.timeout, transport.tcp(server, &query))
                .await
                .map_err(|_| ResolveFailure::Unanswered)?
                .map_err(|_| ResolveFailure::Unanswered)?;
            response = dns::parse_response(&answer).map_err(|_| ResolveFailure::Malformed)?;
        }
        dns::check_answers(&parsed_query, &response).map_err(|_| ResolveFailure::Malformed)?;
        if response.rcode != dns::rcode::NOERROR {
            return Err(ResolveFailure::Unanswered);
        }
        let (addresses, ttl) =
            dns::chain_addresses(name, &response.answers).map_err(|_| ResolveFailure::Malformed)?;
        let wanted: Vec<IpAddr> = addresses
            .into_iter()
            .filter(|address| address.is_ipv4() == (qtype == rtype::A))
            .collect();
        Ok((wanted, ttl))
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
