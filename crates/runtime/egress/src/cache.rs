//! The resolver HTTP requests and new TLS connections validate their claimed names through,
//! and its cache, shared within the worker. Guest DNS forwarding does not fill it.
//!
//! Keyed by normalized name, query type and the network's server list. Only associated answer
//! records establish membership; aliases are followed through a bounded chain, over more than one
//! answer where need be, and cycles are refused; a truncated UDP answer is asked again over TCP. Positive entries expire at the
//! minimum TTL of the chain, capped at one hour; zero-TTL answers and failures are not cached;
//! expired entries never serve. At most 4,096 entries and 4 MiB across 16 shards; same-key
//! lookups share a bounded flight (16 a shard, past which a lookup fetches alone and is never
//! refused). No lock is held across DNS I/O.

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use agentrun_network_policy::DomainName;
use ahash::AHashMap;
use parking_lot::Mutex;
use ring::rand::SecureRandom;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::dns::{self, rtype};
use crate::metrics::{LookupOutcome, METRICS};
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
    fn cost(&self, resolution: &Resolution) -> usize {
        // The key, the addresses, the aliases and the entry's own overhead.
        let aliases = resolution.aliases.iter();
        let aliases: usize = aliases.map(|alias| alias.as_str().len() + 32).sum();
        let addresses = resolution.addresses.len() * 17;
        self.name.len() + self.servers.len() * 32 + addresses + aliases + 128
    }
}

/// What a name resolved to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    /// Its addresses, of the family asked for.
    pub addresses: Vec<IpAddr>,
    /// The aliases it went through, in order. One that is no name a rule could hold is left out.
    pub aliases: Arc<[DomainName]>,
}

/// Why a name did not resolve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveFailure {
    /// No server answered.
    Unanswered,
    /// The answer was malformed or refused.
    Malformed,
}

type Resolved = Result<Arc<Resolution>, ResolveFailure>;

#[derive(Debug)]
struct Entry {
    resolution: Arc<Resolution>,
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
    pub fn get(&self, key: &CacheKey, now: Instant) -> Option<Arc<Resolution>> {
        let mut shard = self.shard(key).lock();
        let entry = shard.entries.get(key)?;
        if entry.expires > now {
            return Some(Arc::clone(&entry.resolution));
        }
        if let Some(gone) = shard.entries.remove(key) {
            shard.bytes -= gone.cost;
        }
        None
    }

    /// Keeps `resolution` for `ttl` (capped at an hour); a zero TTL keeps nothing.
    pub fn insert(&self, key: CacheKey, resolution: Arc<Resolution>, ttl: Duration, now: Instant) {
        if ttl.is_zero() {
            return;
        }
        let cost = key.cost(&resolution);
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
                resolution,
                expires: now + ttl.min(MAX_TTL),
                cost,
            },
        );
    }

    /// What `key` resolves to: the live entry, a flight of the same key, or `fetch` (which
    /// answers it with the chain's TTL). No lock is held while `fetch` runs.
    ///
    /// A failure is the answer of all who wait for its flight. A flight that ended without one,
    /// its flow cut, has told nothing: one of those who waited flies again.
    pub async fn lookup<F, Fut>(&self, key: CacheKey, fetch: F) -> Resolved
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(Resolution, u32), ResolveFailure>>,
    {
        enum Next {
            Join(watch::Receiver<Option<Resolved>>),
            Fly(watch::Sender<Option<Resolved>>),
            Alone,
        }
        loop {
            if let Some(found) = self.get(&key, Instant::now()) {
                count_lookup(LookupOutcome::Cached);
                return Ok(found);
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
                Next::Fly(sender) => return self.fly(key, fetch, sender).await,
                Next::Join(mut flight) => {
                    let landed = flight.wait_for(Option::is_some).await;
                    if let Some(result) = landed.ok().and_then(|answer| answer.clone()) {
                        count_lookup(LookupOutcome::Joined);
                        return result;
                    }
                }
                // Past the shard's flights: fetch alone, never refused.
                Next::Alone => return self.settle(&key, fetch().await),
            }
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
        Fut: Future<Output = Result<(Resolution, u32), ResolveFailure>>,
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
        fetched: Result<(Resolution, u32), ResolveFailure>,
    ) -> Resolved {
        count_lookup(match &fetched {
            Ok(_) => LookupOutcome::Resolved,
            Err(_) => LookupOutcome::Failed,
        });
        let (resolution, ttl) = fetched?;
        let resolution = Arc::new(resolution);
        self.insert(
            key.clone(),
            Arc::clone(&resolution),
            Duration::from_secs(u64::from(ttl)),
            Instant::now(),
        );
        Ok(resolution)
    }
}

fn count_lookup(outcome: LookupOutcome) {
    METRICS.lookups_total.with(outcome).inc();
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
}

impl Resolver {
    /// A resolver asking `resolver` where a network names no servers, each lookup bounded by
    /// `timeout`.
    pub fn new(resolver: SocketAddr, timeout: Duration) -> Self {
        Resolver {
            cache: ResolverCache::new(),
            resolver,
            timeout,
        }
    }

    /// The cache.
    pub fn cache(&self) -> &ResolverCache {
        &self.cache
    }

    /// What `name` resolves to in the family of `family`, through the network's `servers`. Where a
    /// query is due, `permitted` answers those of them that may be asked now, or none.
    pub async fn resolve<T: DnsTransport>(
        &self,
        transport: &T,
        name: &DomainName,
        family: IpAddr,
        servers: &Arc<[SocketAddr]>,
        permitted: impl FnOnce() -> Option<Arc<[SocketAddr]>>,
    ) -> Resolved {
        let qtype = if family.is_ipv4() {
            rtype::A
        } else {
            rtype::AAAA
        };
        let key = CacheKey {
            name: Arc::from(name.as_str()),
            qtype,
            servers: Arc::clone(servers),
        };
        let fetch = || async {
            let servers = permitted().ok_or(ResolveFailure::Unanswered)?;
            self.fetch(transport, name.as_str(), qtype, &servers).await
        };
        self.cache.lookup(key, fetch).await
    }

    /// Asks for `name`, and for the last alias again while an answer names aliases and no address
    /// at their end, all of it within the lookup's bound.
    async fn fetch<T: DnsTransport>(
        &self,
        transport: &T,
        name: &str,
        qtype: u16,
        servers: &[SocketAddr],
    ) -> Result<(Resolution, u32), ResolveFailure> {
        let deadline = Instant::now() + self.timeout;
        let mut names = vec![name.to_owned()];
        let mut ttl = u32::MAX;
        let addresses = loop {
            let asked = names.last().map_or(name, String::as_str);
            let response = self.ask(transport, asked, qtype, servers, deadline).await?;
            let found = dns::chain_of(asked, &response.answers);
            let found = found.map_err(|_| ResolveFailure::Malformed)?;
            ttl = ttl.min(found.ttl);
            let leads_on = !found.aliases.is_empty();
            for alias in found.aliases {
                if names.contains(&alias) || names.len() > dns::MAX_ALIASES {
                    return Err(ResolveFailure::Malformed);
                }
                names.push(alias);
            }
            if !found.addresses.is_empty() || !leads_on {
                break found.addresses;
            }
        };
        let wanted = |address: &IpAddr| address.is_ipv4() == (qtype == rtype::A);
        let addresses: Vec<IpAddr> = addresses.into_iter().filter(wanted).collect();
        // That there is no address is not kept.
        let ttl = if addresses.is_empty() { 0 } else { ttl };
        let aliases = names[1..].iter();
        let aliases = aliases.filter_map(|alias| DomainName::parse(alias).ok());
        let resolution = Resolution {
            addresses,
            aliases: aliases.collect(),
        };
        Ok((resolution, ttl))
    }

    /// One query and its answer, asked again over TCP where it is truncated.
    async fn ask<T: DnsTransport>(
        &self,
        transport: &T,
        name: &str,
        qtype: u16,
        servers: &[SocketAddr],
        deadline: Instant,
    ) -> Result<dns::Response, ResolveFailure> {
        // Nobody on the way to the server is to guess what its answer carries.
        let mut id = [0; 2];
        let random = ring::rand::SystemRandom::new();
        (random.fill(&mut id)).map_err(|_| ResolveFailure::Unanswered)?;
        let query = dns::build_query(u16::from_be_bytes(id), name, qtype);
        let parsed_query = dns::parse_query(&query).map_err(|_| ResolveFailure::Malformed)?;
        let left = deadline.saturating_duration_since(Instant::now());
        let ask = |server| transport.udp(server, &query);
        let (answer, server) = ask_in_order(servers, self.resolver, left, ask)
            .await
            .map_err(|_| ResolveFailure::Unanswered)?;
        let mut response = dns::parse_response(&answer).map_err(|_| ResolveFailure::Malformed)?;
        if response.truncated {
            let answer = tokio::time::timeout_at(deadline, transport.tcp(server, &query))
                .await
                .map_err(|_| ResolveFailure::Unanswered)?
                .map_err(|_| ResolveFailure::Unanswered)?;
            response = dns::parse_response(&answer).map_err(|_| ResolveFailure::Malformed)?;
        }
        dns::check_answers(&parsed_query, &response).map_err(|_| ResolveFailure::Malformed)?;
        if response.rcode != dns::rcode::NOERROR {
            return Err(ResolveFailure::Unanswered);
        }
        Ok(response)
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
