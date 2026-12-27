use std::sync::atomic::{AtomicUsize, Ordering};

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

fn at(last: u8) -> Resolution {
    Resolution {
        addresses: vec![address(last)],
        aliases: Arc::default(),
    }
}

#[tokio::test(start_paused = true)]
async fn entries_expire_at_their_ttl_capped_at_an_hour_and_zero_is_not_kept() {
    let cache = ResolverCache::new();
    let now = Instant::now();
    cache.insert(key("a.test"), Arc::new(at(1)), Duration::from_secs(30), now);
    cache.insert(key("zero.test"), Arc::new(at(2)), Duration::ZERO, now);
    cache.insert(
        key("long.test"),
        Arc::new(at(3)),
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
            Arc::new(at(1)),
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
                    Ok((at(9), 60))
                })
                .await
        }));
    }
    for waiter in waiting {
        assert_eq!(*waiter.await.unwrap().unwrap(), at(9));
    }
    assert_eq!(fetches.load(Ordering::SeqCst), 1);

    let failed = cache
        .lookup(key("fail.test"), || async {
            Err(ResolveFailure::Unanswered)
        })
        .await;
    assert_eq!(failed.unwrap_err(), ResolveFailure::Unanswered);
    let again = cache
        .lookup(key("fail.test"), || async { Ok((at(1), 5)) })
        .await;
    assert!(again.is_ok());
}

/// The flow that flies may be cut: its sandbox is none of those that wait.
#[tokio::test(start_paused = true)]
async fn a_flight_that_is_cut_is_flown_again_by_one_of_those_who_wait() {
    let cache = Arc::new(ResolverCache::new());
    let fetches = Arc::new(AtomicUsize::new(0));
    let mut callers: Vec<_> = (0..4)
        .map(|_| {
            let (cache, fetches) = (Arc::clone(&cache), Arc::clone(&fetches));
            tokio::spawn(async move {
                let fetch = || async move {
                    fetches.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    Ok((at(9), 60))
                };
                cache.lookup(key("shared.test"), fetch).await
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    callers.remove(0).abort();
    for caller in callers {
        assert_eq!(*caller.await.unwrap().unwrap(), at(9));
    }
    assert_eq!(fetches.load(Ordering::SeqCst), 2);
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
    let resolution = resolve(&resolver, &table, "www.test").await.unwrap();
    assert_eq!(resolution.addresses, [address(50)]);
    assert_eq!(resolution.aliases[..], [name("edge.test")]);
    assert_eq!(table.tcp_asked.load(Ordering::SeqCst), 1);
    assert_eq!(resolver.cache().len(), 1);
}

fn name(text: &str) -> DomainName {
    DomainName::parse(text).unwrap()
}

/// Resolves `text` in IPv4 with the node's resolver.
async fn resolve(resolver: &Resolver, transport: &impl DnsTransport, text: &str) -> Resolved {
    let servers = Arc::default();
    let permitted = || Some(Arc::default());
    resolver
        .resolve(transport, &name(text), address(1), &servers, permitted)
        .await
}

/// A server that answers a query for `n<i>.test` with an alias to the next one alone, up to the
/// last, which leads to `end`; each answer takes `takes`.
struct OneByOne {
    last: usize,
    end: crate::support::Answer<'static>,
    takes: Duration,
    ids: Mutex<Vec<u16>>,
}

impl DnsTransport for OneByOne {
    async fn udp(&self, _server: SocketAddr, message: &[u8]) -> io::Result<Vec<u8>> {
        tokio::time::sleep(self.takes).await;
        let query = dns::parse_query(message).unwrap();
        self.ids.lock().push(query.id);
        let asked = &query.question.name;
        let number: usize = asked[1..].strip_suffix(".test").unwrap().parse().unwrap();
        let next = wire_name(&format!("n{}.test", number + 1));
        let answer = match number == self.last {
            true => self.end.clone(),
            false => (asked.as_str(), rtype::CNAME, 100, next),
        };
        Ok(response(message, 0, &[answer]))
    }

    async fn tcp(&self, _server: SocketAddr, _query: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::ConnectionRefused.into())
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_is_followed_over_several_answers_within_one_bound() {
    let fresh = || Resolver::new("192.0.2.53:53".parse().unwrap(), Duration::from_secs(2));
    let resolver = fresh();
    let server = |last, takes| OneByOne {
        last,
        end: ("n3.test", rtype::A, 20, vec![192, 0, 2, 50]),
        takes: Duration::from_millis(takes),
        ids: Mutex::default(),
    };
    let quick = server(3, 100);
    let found = resolve(&resolver, &quick, "n0.test").await.unwrap();
    assert_eq!(found.addresses, [address(50)]);
    let aliases = ["n1.test", "n2.test", "n3.test"].map(name);
    assert_eq!(found.aliases[..], aliases);
    let ids = quick.ids.lock().clone();
    assert_eq!(ids.len(), 4);
    assert!(
        ids.windows(2).any(|two| two[1] != two[0].wrapping_add(1)),
        "{ids:?}"
    );
    // It is kept for the smallest TTL of all the answers.
    let kept = |secs| async move { tokio::time::sleep(Duration::from_secs(secs)).await };
    kept(19).await;
    resolve(&resolver, &quick, "n0.test").await.unwrap();
    assert_eq!(quick.ids.lock().len(), 4);
    kept(1).await;
    resolve(&resolver, &quick, "n0.test").await.unwrap();
    assert_eq!(quick.ids.lock().len(), 8);

    // One bound for the whole of it, 16 aliases, and no way round in a circle.
    let began = Instant::now();
    let slow = resolve(&fresh(), &server(3, 900), "n0.test").await;
    assert_eq!(slow.unwrap_err(), ResolveFailure::Unanswered);
    assert_eq!(began.elapsed(), Duration::from_secs(2));
    let long = resolve(&fresh(), &server(17, 0), "n0.test").await;
    assert_eq!(long.unwrap_err(), ResolveFailure::Malformed);
    let mut circle = server(3, 0);
    circle.end = ("n3.test", rtype::CNAME, 20, wire_name("n0.test"));
    let circle = resolve(&fresh(), &circle, "n0.test").await;
    assert_eq!(circle.unwrap_err(), ResolveFailure::Malformed);
}
