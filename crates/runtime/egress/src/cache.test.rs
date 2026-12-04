use std::sync::atomic::AtomicUsize;

use super::*;
use crate::support::{response, wire_name};

fn key(name: &str) -> CacheKey {
    CacheKey {
        name: Arc::from(name),
        qtype: rtype::A,
        servers: Arc::from(Vec::new()),
    }
}

fn address(last: u8) -> IpAddr {
    IpAddr::from([192, 0, 2, last])
}

#[tokio::test(start_paused = true)]
async fn entries_expire_at_their_ttl_capped_at_an_hour_and_zero_is_not_kept() {
    let cache = ResolverCache::new();
    let now = Instant::now();
    cache.insert(
        key("a.test"),
        Arc::from(vec![address(1)]),
        Duration::from_secs(30),
        now,
    );
    cache.insert(
        key("zero.test"),
        Arc::from(vec![address(2)]),
        Duration::ZERO,
        now,
    );
    cache.insert(
        key("long.test"),
        Arc::from(vec![address(3)]),
        Duration::from_secs(86_400),
        now,
    );
    assert!(cache.get(&key("a.test"), now).is_some());
    assert!(cache.get(&key("zero.test"), now).is_none());
    assert!(
        cache
            .get(&key("a.test"), now + Duration::from_secs(30))
            .is_none(),
        "expired never serves"
    );
    assert!(
        cache
            .get(&key("long.test"), now + MAX_TTL - Duration::from_secs(1))
            .is_some()
    );
    assert!(cache.get(&key("long.test"), now + MAX_TTL).is_none());
}

#[tokio::test]
async fn a_shard_keeps_its_bound() {
    let cache = ResolverCache::new();
    let now = Instant::now();
    for n in 0..(CACHE_ENTRIES * 2) {
        cache.insert(
            key(&format!("n{n}.test")),
            Arc::from(vec![address(1)]),
            Duration::from_secs(60),
            now,
        );
    }
    assert!(cache.len() <= CACHE_ENTRIES);
}

#[tokio::test]
async fn same_key_lookups_share_one_flight_and_failures_are_not_cached() {
    let cache = Arc::new(ResolverCache::new());
    let fetches = Arc::new(AtomicUsize::new(0));
    let mut waiting = Vec::new();
    for _ in 0..8 {
        let cache = Arc::clone(&cache);
        let fetches = Arc::clone(&fetches);
        waiting.push(tokio::spawn(async move {
            cache
                .lookup(key("shared.test"), || async move {
                    fetches.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    Ok((vec![address(9)], 60))
                })
                .await
        }));
    }
    for waiter in waiting {
        assert_eq!(&*waiter.await.unwrap().unwrap(), &[address(9)]);
    }
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    let failed = cache
        .lookup(key("fail.test"), || async {
            Err(ResolveFailure::Unanswered)
        })
        .await;
    assert_eq!(failed.unwrap_err(), ResolveFailure::Unanswered);
    let again = cache
        .lookup(key("fail.test"), || async { Ok((vec![address(1)], 5)) })
        .await;
    assert!(again.is_ok());
}

/// A transport answering every query from a fixed table, truncated over UDP where asked.
struct Table {
    truncate: bool,
    tcp_asked: AtomicUsize,
}

impl DnsTransport for Table {
    async fn udp(&self, _server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        let mut answer = response(
            query,
            0,
            &[
                ("www.test", rtype::CNAME, 120, wire_name("edge.test")),
                ("edge.test", rtype::A, 50, vec![192, 0, 2, 50]),
                (
                    "edge.test",
                    rtype::AAAA,
                    50,
                    vec![0x20, 1, 0xd, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
                ),
            ],
        );
        if self.truncate {
            answer[2] |= 0x02;
        }
        Ok(answer)
    }

    async fn tcp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        self.tcp_asked.fetch_add(1, Ordering::SeqCst);
        let plain = Table {
            truncate: false,
            tcp_asked: AtomicUsize::new(0),
        };
        plain.udp(server, query).await
    }
}

#[tokio::test]
async fn the_resolver_follows_aliases_keeps_the_family_and_retries_truncation_over_tcp() {
    let resolver = Resolver::new("192.0.2.53:53".parse().unwrap(), Duration::from_secs(2));
    let table = Table {
        truncate: true,
        tcp_asked: AtomicUsize::new(0),
    };
    let addresses = resolver
        .resolve(&table, "www.test", address(1), Arc::from(Vec::new()))
        .await
        .unwrap();
    assert_eq!(&*addresses, &[address(50)]);
    assert_eq!(table.tcp_asked.load(Ordering::SeqCst), 1);
    assert_eq!(resolver.cache().len(), 1);
}
