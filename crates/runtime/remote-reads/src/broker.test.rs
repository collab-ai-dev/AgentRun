use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_origin::FirstByteTimes;
use ahash::AHashMap;
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::time::Instant;

use super::*;
use crate::cache::SparseCache;
use crate::discovery::{Holder, PeerEndpoint};
use crate::engine::{Engine, EngineSettings};
use crate::local::{CompleteDirectory, Naming};
use crate::source::{BoxFuture, FetchRequest, SourceBody, SourceFailure, SourceFault, SourceKind};

/// What the fake does with one request.
#[derive(Clone, Copy, Debug)]
enum Step {
    Serve,
    Fail(SourceFault),
    /// Answers the head, delivers this many bytes, then stays silent.
    StallAfter(u64),
    /// Serves after this first-byte latency.
    Slow(Duration),
}

#[derive(Debug)]
struct Behavior {
    latency: Duration,
    frame: usize,
    frame_delay: Duration,
    script: VecDeque<Step>,
    /// The step once the script is spent.
    then: Step,
}

/// A source over objects in memory, with injected latency, faults and stalls, logging each
/// request.
#[derive(Debug)]
struct Fake {
    kind: SourceKind,
    data: AHashMap<ObjectName, Bytes>,
    behavior: Mutex<Behavior>,
    log: Mutex<Vec<(ObjectName, u64, u64)>>,
    times: Option<FirstByteTimes>,
}

impl Fake {
    fn new(objects: &[(ObjectRef, &Bytes)]) -> Self {
        Fake {
            kind: SourceKind::ObjectStorage,
            data: objects
                .iter()
                .map(|(o, b)| (o.name, (*b).clone()))
                .collect(),
            behavior: Mutex::new(Behavior {
                latency: Duration::from_millis(1),
                frame: 8192,
                frame_delay: Duration::ZERO,
                script: VecDeque::new(),
                then: Step::Serve,
            }),
            log: Mutex::new(Vec::new()),
            times: None,
        }
    }

    fn script(&self, steps: &[Step]) {
        self.behavior.lock().script.extend(steps.iter().copied());
    }

    fn requests(&self) -> Vec<(u64, u64)> {
        self.log.lock().iter().map(|(_, o, l)| (*o, *l)).collect()
    }

    fn requests_of(&self, name: &ObjectName) -> Vec<(u64, u64)> {
        self.log
            .lock()
            .iter()
            .filter(|(n, _, _)| n == name)
            .map(|(_, o, l)| (*o, *l))
            .collect()
    }
}

struct FakeBody {
    bytes: Bytes,
    at: usize,
    frame: usize,
    delay: Duration,
    stall_after: Option<usize>,
}

impl SourceBody for FakeBody {
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move {
            if self.at >= self.bytes.len() {
                return Ok(None);
            }
            if let Some(limit) = self.stall_after
                && self.at >= limit
            {
                std::future::pending::<()>().await;
            }
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            let mut end = (self.at + self.frame).min(self.bytes.len());
            if let Some(limit) = self.stall_after {
                end = end.min(limit.max(self.at + 1));
            }
            let frame = self.bytes.slice(self.at..end);
            self.at = end;
            Ok(Some(frame))
        })
    }
}

impl RemoteSource for Fake {
    fn kind(&self) -> SourceKind {
        self.kind.clone()
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            self.log
                .lock()
                .push((request.object.name, request.offset, request.length));
            let (step, latency, frame, delay) = {
                let mut behavior = self.behavior.lock();
                let step = behavior.script.pop_front().unwrap_or(behavior.then);
                (step, behavior.latency, behavior.frame, behavior.frame_delay)
            };
            let started = Instant::now();
            let latency = match step {
                Step::Slow(latency) => latency,
                _ => latency,
            };
            tokio::time::sleep(latency).await;
            if let Some(times) = &self.times {
                times.record(started.elapsed());
            }
            let stall_after = match step {
                Step::Fail(fault) => return Err(SourceFailure::new(fault, "injected")),
                Step::StallAfter(n) => Some(n as usize),
                Step::Serve | Step::Slow(_) => None,
            };
            let Some(data) = self.data.get(&request.object.name) else {
                return Err(SourceFailure::new(SourceFault::NotHere, "no such object"));
            };
            let start = request.offset as usize;
            let end = start + request.length as usize;
            Ok(Box::new(FakeBody {
                bytes: data.slice(start..end),
                at: 0,
                frame,
                delay,
                stall_after,
            }) as Box<dyn SourceBody>)
        })
    }

    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        self.times.as_ref()
    }
}

fn pattern(len: usize, seed: u8) -> Bytes {
    (0..len)
        .map(|i| ((i / 7) as u8).wrapping_add(seed).wrapping_mul(31) ^ (i as u8))
        .collect::<Vec<_>>()
        .into()
}

fn object(n: u8, size: u64) -> ObjectRef {
    ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([n; 32])), size)
}

struct Rig {
    _dir: tempfile::TempDir,
    engine: Arc<Engine>,
    broker: RangeBroker,
    cache: Arc<SparseCache>,
}

fn rig_with(
    settings: BrokerSettings,
    engine: EngineSettings,
    sources: Vec<Arc<dyn RemoteSource>>,
    peers: Option<Arc<dyn PeerSources>>,
    complete: Vec<Arc<dyn CompleteObjects>>,
) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(SparseCache::new(&dir.path().join("cache")).unwrap());
    let engine = Engine::new(engine);
    let broker = RangeBroker::new(
        Arc::clone(&engine),
        BrokerConfig {
            settings,
            complete,
            cache: Some(Arc::clone(&cache) as Arc<dyn ChunkStore>),
            sources,
            peers,
        },
        Handle::current(),
    )
    .unwrap();
    Rig {
        _dir: dir,
        engine,
        broker,
        cache,
    }
}

fn single(kind: BrokerKind, fake: &Arc<Fake>) -> Rig {
    rig_with(
        BrokerSettings {
            kind,
            ..BrokerSettings::default()
        },
        EngineSettings::default(),
        vec![Arc::clone(fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    )
}

async fn read(
    broker: &RangeBroker,
    o: &ObjectRef,
    offset: u64,
    len: usize,
    kind: ReadKind,
) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    broker.read(o, offset, &mut buf, kind).await?;
    Ok(buf)
}

/// Lets fetch tasks and cache writes finish.
async fn settle(broker: &RangeBroker, o: &ObjectRef) {
    for _ in 0..200 {
        if broker.flights_of(o).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("flights never settled: {:?}", broker.flights_of(o));
}

const K: u64 = CHUNK;

#[tokio::test(start_paused = true)]
async fn a_miss_widens_to_its_window_and_the_next_read_hits_the_cache() {
    let o = object(1, 64 * K);
    let data = pattern(64 * K as usize, 1);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Disk, &fake);
    let got = read(&rig.broker, &o, 3 * K + 5, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[(3 * K + 5) as usize..(3 * K + 105) as usize]);
    // The miss widened forward to the end of its 256 KiB aligned window.
    assert_eq!(fake.requests(), vec![(3 * K, 13 * K)]);
    settle(&rig.broker, &o).await;
    let again = read(&rig.broker, &o, 10 * K, 2 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(again, &data[10 * K as usize..12 * K as usize]);
    assert_eq!(fake.requests().len(), 1);
    let stats = rig.broker.stats();
    assert_eq!(stats.cache_hit_chunks, 2);
    assert_eq!(stats.fetched_bytes, 13 * K);
    assert_eq!(stats.faulted_bytes, 100 + 2 * K);
}

#[tokio::test(start_paused = true)]
async fn a_memory_broker_fetches_only_what_it_lacks() {
    let o = object(2, 64 * K);
    let data = pattern(64 * K as usize, 2);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    read(
        &rig.broker,
        &o,
        3 * K + 5,
        (2 * K) as usize,
        ReadKind::Guest,
    )
    .await
    .unwrap();
    assert_eq!(fake.requests(), vec![(3 * K, 3 * K)]);
    settle(&rig.broker, &o).await;
    // Chunks 3 to 5 are cached: a read across them fetches only chunk 6.
    let got = read(&rig.broker, &o, 4 * K, (3 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[4 * K as usize..7 * K as usize]);
    assert_eq!(fake.requests(), vec![(3 * K, 3 * K), (6 * K, K)]);
}

#[tokio::test(start_paused = true)]
async fn readers_of_one_window_join_one_flight() {
    let o = object(3, 64 * K);
    let data = pattern(64 * K as usize, 3);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().latency = Duration::from_millis(20);
    let rig = single(BrokerKind::Disk, &fake);
    let mut tasks = Vec::new();
    for i in 0..50u64 {
        let broker = rig.broker.clone();
        let data = data.clone();
        tasks.push(tokio::spawn(async move {
            let offset = (i * 977) % (15 * K);
            let got = read(&broker, &o, offset, 1000, ReadKind::Guest)
                .await
                .unwrap();
            assert_eq!(got, &data[offset as usize..offset as usize + 1000]);
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(fake.requests(), vec![(0, 16 * K)]);
    assert!(rig.broker.stats().single_flight_waits >= 40);
}

#[tokio::test(start_paused = true)]
async fn a_corrupt_chunk_is_fetched_again_alone() {
    use std::os::unix::fs::FileExt;
    let o = object(4, 32 * K);
    let data = pattern(32 * K as usize, 4);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Disk, &fake);
    read(&rig.broker, &o, 0, 10, ReadKind::Guest).await.unwrap();
    settle(&rig.broker, &o).await;
    // A byte of chunk 7 rots on disk.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(rig.cache.entry_dir(&o.name).join("data"))
        .unwrap();
    let at = 7 * K + 123;
    file.write_all_at(&[data[at as usize] ^ 0x5a], at).unwrap();
    let got = read(&rig.broker, &o, 0, (16 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..16 * K as usize]);
    assert_eq!(fake.requests(), vec![(0, 16 * K), (7 * K, K)]);
    assert_eq!(rig.broker.stats().cache_corrupt_chunks, 1);
    settle(&rig.broker, &o).await;
    // The repaired chunk is served from the cache again.
    read(&rig.broker, &o, 7 * K, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn not_now_is_retried_after_a_backoff() {
    let o = object(5, 16 * K);
    let data = pattern(16 * K as usize, 5);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[
        Step::Fail(SourceFault::NotNow),
        Step::Fail(SourceFault::NotNow),
    ]);
    let rig = single(BrokerKind::Memory, &fake);
    let started = Instant::now();
    let got = read(&rig.broker, &o, 100, 200, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[100..300]);
    assert_eq!(fake.requests().len(), 3);
    // Backoffs of 10 then 20 ms, half of each drawn at random.
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(3 + 5 + 10), "{elapsed:?}");
    assert!(elapsed <= Duration::from_millis(3 + 10 + 20), "{elapsed:?}");
    assert_eq!(rig.broker.stats().source_retries, 2);
}

#[tokio::test(start_paused = true)]
async fn not_here_leaves_the_plan_and_the_next_source_answers() {
    let o = object(6, 16 * K);
    let data = pattern(16 * K as usize, 6);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.behavior.lock().then = Step::Fail(SourceFault::NotHere);
    let mut registry = Fake::new(&[(o, &data)]);
    registry.kind = SourceKind::Registry;
    let registry = Arc::new(registry);
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        EngineSettings::default(),
        vec![
            Arc::clone(&origin) as Arc<dyn RemoteSource>,
            Arc::clone(&registry) as Arc<dyn RemoteSource>,
        ],
        None,
        Vec::new(),
    );
    let got = read(&rig.broker, &o, 0, 10, ReadKind::Fill).await.unwrap();
    assert_eq!(got, &data[..10]);
    assert_eq!(origin.requests().len(), 1);
    assert_eq!(registry.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn every_source_failing_is_unavailable_and_retryable() {
    use agentrun_error::ErrorExt;
    let o = object(7, 16 * K);
    let data = pattern(16 * K as usize, 7);
    for fault in [SourceFault::NotHere, SourceFault::Refused] {
        let fake = Arc::new(Fake::new(&[(o, &data)]));
        fake.behavior.lock().then = Step::Fail(fault);
        let rig = single(BrokerKind::Memory, &fake);
        let error = read(&rig.broker, &o, 0, 10, ReadKind::Guest)
            .await
            .unwrap_err();
        assert!(error.is_retryable(), "{error:?}");
        assert!(error.to_string().contains("unavailable"), "{error}");
        assert_eq!(
            fake.requests().len(),
            1,
            "{fault:?} is never retried at that source"
        );
        assert!(rig.broker.flights_of(&o).is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_guest_read_that_never_succeeds_fails_at_its_attempt_limit_or_deadline() {
    let o = object(8, 16 * K);
    let data = pattern(16 * K as usize, 8);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().then = Step::Fail(SourceFault::NotNow);
    let rig = single(BrokerKind::Memory, &fake);
    let error = read(&rig.broker, &o, 0, 10, ReadKind::Guest)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("attempts failed"), "{error}");
    assert_eq!(fake.requests().len(), 8);
    // A source whose credential is pending spends no attempt: the deadline ends it.
    let pending = Arc::new(Fake::new(&[(o, &data)]));
    pending.behavior.lock().then = Step::Fail(SourceFault::NotReady);
    let second = single(BrokerKind::Memory, &pending);
    let started = Instant::now();
    let error = read(&second.broker, &o, 0, 10, ReadKind::Guest)
        .await
        .unwrap_err();
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_secs(30), "{elapsed:?} {error}");
    assert!(elapsed <= Duration::from_secs(32), "{elapsed:?} {error}");
    assert!(pending.requests().len() > 8);
}

#[tokio::test(start_paused = true)]
async fn a_silent_attempt_ends_at_five_seconds_and_resumes_from_its_chunk() {
    let o = object(9, 16 * K);
    let data = pattern(16 * K as usize, 9);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::StallAfter(K + 100)]);
    let rig = single(BrokerKind::Memory, &fake);
    let started = Instant::now();
    let got = read(&rig.broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..4 * K as usize]);
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(6),
        "{elapsed:?}"
    );
    // The retry asks from the chunk where the delivered bytes stop.
    assert_eq!(fake.requests(), vec![(0, 4 * K), (K, 3 * K)]);
}

#[tokio::test(start_paused = true)]
async fn a_silent_origin_is_hedged_at_its_p95() {
    let o = object(10, 16 * K);
    let data = pattern(16 * K as usize, 10);
    let mut fake = Fake::new(&[(o, &data)]);
    fake.times = Some(FirstByteTimes::new());
    let fake = Arc::new(fake);
    for _ in 0..100 {
        fake.times
            .as_ref()
            .unwrap()
            .record(Duration::from_millis(2));
    }
    fake.script(&[Step::Slow(Duration::from_secs(4))]);
    let rig = single(BrokerKind::Memory, &fake);
    for _ in 0..20 {
        rig.engine.hedges().earn();
    }
    let started = Instant::now();
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..100]);
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_millis(20), "{elapsed:?}");
    assert_eq!(rig.broker.stats().hedges, 1);
    assert_eq!(fake.requests(), vec![(0, K), (0, K)]);
    // With no hedge held, the read waits for its silent request.
    assert!(rig.engine.hedges().held() < 100);
    let other = object(11, 16 * K);
    let data2 = pattern(16 * K as usize, 11);
    let mut slow = Fake::new(&[(other, &data2)]);
    slow.times = Some(FirstByteTimes::new());
    let slow = Arc::new(slow);
    for _ in 0..100 {
        slow.times
            .as_ref()
            .unwrap()
            .record(Duration::from_millis(2));
    }
    slow.script(&[Step::Slow(Duration::from_secs(4))]);
    let second = single(BrokerKind::Memory, &slow);
    let started = Instant::now();
    read(&second.broker, &other, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(4));
    assert_eq!(second.broker.stats().hedges, 0);
}

#[derive(Debug)]
struct Peers(AHashMap<String, Arc<dyn RemoteSource>>);

impl PeerSources for Peers {
    fn source(&self, holder: &Holder) -> Option<Arc<dyn RemoteSource>> {
        self.0.get(holder.endpoint.endpoint_id()).cloned()
    }
}

fn peer_fake(o: ObjectRef, data: &Bytes, n: u8) -> (PeerEndpoint, Arc<Fake>) {
    let endpoint =
        PeerEndpoint::parse(&format!("{n:064x}"), &format!("node{n}/i"), vec![]).unwrap();
    let mut fake = Fake::new(&[(o, data)]);
    fake.kind = SourceKind::Peer(endpoint.provider());
    (endpoint, Arc::new(fake))
}

fn peer_rig(o: ObjectRef, origin: &Arc<Fake>, peers: &[(PeerEndpoint, Arc<Fake>)]) -> Rig {
    let map = peers
        .iter()
        .map(|(e, f)| {
            (
                e.endpoint_id().to_owned(),
                Arc::clone(f) as Arc<dyn RemoteSource>,
            )
        })
        .collect();
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        EngineSettings::default(),
        vec![Arc::clone(origin) as Arc<dyn RemoteSource>],
        Some(Arc::new(Peers(map))),
        Vec::new(),
    );
    let ObjectName::Content(digest) = o.name else {
        unreachable!()
    };
    let holders = peers
        .iter()
        .map(|(e, _)| Holder {
            endpoint: e.clone(),
            weight: 1,
            expires: Instant::now() + Duration::from_secs(60),
        })
        .collect();
    rig.engine
        .discovery()
        .lock()
        .apply_hints(digest, holders, Instant::now());
    rig
}

#[tokio::test(start_paused = true)]
async fn a_foreground_read_races_the_origin_and_a_peer() {
    let o = object(12, 16 * K);
    let data = pattern(16 * K as usize, 12);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.behavior.lock().latency = Duration::from_millis(300);
    let (endpoint, peer) = peer_fake(o, &data, 1);
    peer.behavior.lock().latency = Duration::from_millis(5);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let started = Instant::now();
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..100]);
    assert!(started.elapsed() < Duration::from_millis(50));
    assert_eq!(origin.requests().len(), 1);
    assert_eq!(peer.requests().len(), 1);
    // The peer's record learned its latency.
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(record.latency_us().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_busy_or_failing_peer_is_passed_over() {
    let o = object(13, 16 * K);
    let data = pattern(16 * K as usize, 13);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    // The origin leads a background read; its first answer is "not now", so the pass asks the
    // peer next, which is busy; the next pass's origin answers.
    origin.script(&[Step::Fail(SourceFault::NotNow)]);
    let (busy_endpoint, busy) = peer_fake(o, &data, 2);
    busy.behavior.lock().then = Step::Fail(SourceFault::Busy);
    let rig = peer_rig(o, &origin, &[(busy_endpoint.clone(), Arc::clone(&busy))]);
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Fill).await.unwrap();
    assert_eq!(got, &data[..100]);
    assert_eq!(origin.requests().len(), 2);
    assert_eq!(busy.requests().len(), 1);
    let record = rig.engine.providers().record(&busy_endpoint.provider(), 1);
    // A busy answer to a background read passes it over for background reads only.
    let now = Instant::now();
    assert!(!record.available(true, now));
    assert!(record.available(false, now));
    assert!(record.available(true, now + Duration::from_millis(100)));
    // An object no peer is hinted for becomes an interest.
    let other = object(14, 16 * K);
    let data2 = pattern(16 * K as usize, 14);
    let origin2 = Arc::new(Fake::new(&[(other, &data2)]));
    let rig2 = peer_rig(o, &origin2, &[]);
    read(&rig2.broker, &other, 0, 10, ReadKind::Guest)
        .await
        .unwrap();
    let ObjectName::Content(digest) = other.name else {
        unreachable!()
    };
    let interests = rig2.engine.discovery().lock().interests();
    assert_eq!(
        interests
            .iter()
            .map(|interest| (interest.digest, interest.blob.clone()))
            .collect::<Vec<_>>(),
        vec![(digest, other.name.to_string())]
    );
}

#[tokio::test(start_paused = true)]
async fn a_withdrawn_span_is_fetched_again() {
    let o = object(15, 32 * K);
    let data = pattern(32 * K as usize, 15);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    read(&rig.broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    rig.broker.withdraw(&o, K, 2 * K).await.unwrap();
    let records = rig.cache.records(&o, 0..4).unwrap();
    assert_eq!(
        records.iter().map(|r| r.is_present()).collect::<Vec<_>>(),
        vec![true, false, false, true]
    );
    let got = read(&rig.broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..4 * K as usize]);
    assert_eq!(fake.requests(), vec![(0, 4 * K), (K, 2 * K)]);
    // A withdrawal of a span in flight stops its write.
    fake.behavior.lock().latency = Duration::from_millis(50);
    let reader = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 8 * K, 10, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(10)).await;
    rig.broker.withdraw(&o, 8 * K, 1).await.unwrap();
    // The reader looks again and fetches again.
    let got = reader.await.unwrap().unwrap();
    assert_eq!(got, &data[8 * K as usize..8 * K as usize + 10]);
    assert_eq!(fake.requests().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn with_no_write_behind_room_a_guests_run_is_not_written() {
    let o = object(16, 32 * K);
    let data = pattern(32 * K as usize, 16);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        EngineSettings {
            guest_write_behind: K,
            ..EngineSettings::default()
        },
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    read(&rig.broker, &o, 0, (2 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    assert_eq!(rig.broker.stats().cache_writes_skipped, 1);
    read(&rig.broker, &o, 0, (2 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(fake.requests().len(), 2, "the next read fetches it again");
    // A run that fits is written.
    read(&rig.broker, &o, 10 * K, 10, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    read(&rig.broker, &o, 10 * K, 10, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(fake.requests().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_guest_promotes_the_background_flight_it_joins() {
    let o = object(17, 64 * K);
    let data = pattern(64 * K as usize, 17);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    {
        let mut behavior = fake.behavior.lock();
        behavior.frame = K as usize;
        behavior.frame_delay = Duration::from_millis(10);
    }
    let rig = single(BrokerKind::Memory, &fake);
    let background = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, (8 * K) as usize, ReadKind::Fill).await })
    };
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(rig.engine.scheduler().snapshot().in_flight[1], 1);
    let started = Instant::now();
    // A guest needs the second chunk only: it waits for that, not the whole run.
    let got = read(&rig.broker, &o, K, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..K as usize + 100]);
    assert!(
        started.elapsed() < Duration::from_millis(20),
        "{:?}",
        started.elapsed()
    );
    let snapshot = rig.engine.scheduler().snapshot();
    assert_eq!(snapshot.promoted, 1);
    assert_eq!(snapshot.in_flight[1], 0);
    assert!(!background.is_finished());
    let whole = background.await.unwrap().unwrap();
    assert_eq!(whole, &data[..8 * K as usize]);
    assert_eq!(fake.requests(), vec![(0, 8 * K)]);
}

#[tokio::test(start_paused = true)]
async fn a_sequential_reader_doubles_its_windows_and_reads_ahead() {
    let size = 16 << 20;
    let o = object(18, size);
    let data = pattern(size as usize, 18);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().frame = 256 << 10;
    let rig = single(BrokerKind::Disk, &fake);
    let step = 64 << 10;
    let mut offset = 0;
    while offset < 8 << 20 {
        let got = read(&rig.broker, &o, offset, step as usize, ReadKind::Guest)
            .await
            .unwrap();
        assert_eq!(got, &data[offset as usize..(offset + step) as usize]);
        offset += step;
    }
    let requests = fake.requests();
    // The windows: 256 KiB aligned, 256 KiB, then doubling; each doubled window asks the next.
    let sizes: Vec<u64> = requests.iter().map(|(_, len)| len / K).collect();
    assert_eq!(&sizes[..3], &[16, 16, 32], "{requests:?}");
    assert!(sizes.iter().all(|&s| s <= 256), "{sizes:?}");
    assert!(rig.broker.stats().readaheads > 0);
    // No byte is fetched twice.
    let mut covered = vec![0u8; o.chunks() as usize];
    for (offset, len) in &requests {
        for c in offset / K..(offset + len) / K {
            covered[c as usize] += 1;
        }
    }
    assert!(covered.iter().all(|&n| n <= 1), "{requests:?}");
    // Far fewer requests than reads.
    assert!(requests.len() < 20, "{}", requests.len());
}

#[tokio::test(start_paused = true)]
async fn a_complete_local_object_is_read_with_no_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(19, 4 * K);
    let data = pattern(4 * K as usize, 19);
    std::fs::write(dir.path().join(o.name.to_string()), &data).unwrap();
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = rig_with(
        BrokerSettings::default(),
        EngineSettings::default(),
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        vec![Arc::new(CompleteDirectory::new(dir.path(), Naming::Name))],
    );
    let got = read(&rig.broker, &o, 100, 5000, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[100..5100]);
    assert!(fake.requests().is_empty());
    assert_eq!(rig.broker.stats().local_reads, 1);
}

#[tokio::test(start_paused = true)]
async fn reads_outside_the_object_and_with_no_source_are_refused() {
    let o = object(20, 10);
    let fake = Arc::new(Fake::new(&[]));
    let rig = single(BrokerKind::Disk, &fake);
    assert!(read(&rig.broker, &o, 5, 6, ReadKind::Guest).await.is_err());
    assert!(
        read(&rig.broker, &o, u64::MAX, 2, ReadKind::Guest)
            .await
            .is_err()
    );
    assert_eq!(
        read(&rig.broker, &o, 10, 0, ReadKind::Guest).await.unwrap(),
        Vec::<u8>::new()
    );
    let alone = rig_with(
        BrokerSettings::default(),
        EngineSettings::default(),
        Vec::new(),
        None,
        Vec::new(),
    );
    let error = read(&alone.broker, &o, 0, 5, ReadKind::Guest)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("no remote source"), "{error}");
    assert!(
        BrokerSettings {
            max_window_bytes: 100,
            ..BrokerSettings::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        BrokerSettings {
            guest_deadline: Duration::ZERO,
            ..BrokerSettings::default()
        }
        .validate()
        .is_err()
    );
}

/// Many guests and background readers over several objects, no fault: each chunk crosses once.
#[tokio::test(start_paused = true)]
async fn under_many_readers_a_chunk_crosses_once() {
    let objects: Vec<(ObjectRef, Bytes)> = (0..3u8)
        .map(|n| {
            (
                object(30 + n, 96 * K + 77),
                pattern(96 * K as usize + 77, 30 + n),
            )
        })
        .collect();
    let pairs: Vec<(ObjectRef, &Bytes)> = objects.iter().map(|(o, b)| (*o, b)).collect();
    let fake = Arc::new(Fake::new(&pairs));
    {
        let mut behavior = fake.behavior.lock();
        behavior.frame = 4096;
        behavior.frame_delay = Duration::from_micros(300);
    }
    let rig = single(BrokerKind::Disk, &fake);
    let mut rng = crate::provider::SplitMix64::new(42);
    let mut tasks = Vec::new();
    for i in 0..300u64 {
        let (o, data) = objects[(rng.below(3)) as usize].clone();
        let len = 1 + rng.below(3 * K) as usize;
        let offset = rng.below(o.size - len as u64);
        let delay = Duration::from_micros(rng.below(20_000));
        let kind = if i % 5 == 0 {
            ReadKind::Fill
        } else {
            ReadKind::Guest
        };
        let broker = rig.broker.clone();
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let got = read(&broker, &o, offset, len, kind).await.unwrap();
            assert_eq!(
                got,
                &data[offset as usize..offset as usize + len],
                "read {i}"
            );
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    for (o, _) in &objects {
        settle(&rig.broker, o).await;
    }
    for (o, _) in &objects {
        let mut covered = vec![0u8; o.chunks() as usize];
        let requests = fake.requests_of(&o.name);
        for (offset, len) in &requests {
            for c in offset / K..(offset + len).div_ceil(K) {
                covered[c as usize] += 1;
            }
        }
        assert!(covered.iter().all(|&n| n <= 1), "{} {requests:?}", o.name);
    }
    let total: u64 = objects.iter().map(|(o, _)| o.size).sum();
    assert!(
        rig.broker.stats().fetched_bytes <= total,
        "{:?}",
        rig.broker.stats()
    );
    let s = rig.engine.scheduler().snapshot();
    assert_eq!(
        (s.demand_in_flight, s.demand_outside, s.in_flight),
        (0, 0, [0, 0, 0])
    );
    assert_eq!(
        rig.engine.window_budget().free(),
        rig.engine.window_budget().capacity() / 1024 * 1024
    );
}

/// Many readers with every fault kind injected at random: every read answers its bytes.
#[tokio::test(start_paused = true)]
async fn under_every_fault_kind_every_read_answers_its_bytes() {
    let o = object(40, 128 * K + 3);
    let data = pattern(128 * K as usize + 3, 40);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    let mut rng = crate::provider::SplitMix64::new(7);
    let mut steps = Vec::new();
    for _ in 0..400 {
        steps.push(match rng.below(10) {
            0 => Step::Fail(SourceFault::NotNow),
            1 => Step::Fail(SourceFault::NotReady),
            2 => Step::StallAfter(rng.below(2 * K)),
            3 => Step::Slow(Duration::from_millis(rng.below(3000))),
            _ => Step::Serve,
        });
    }
    origin.script(&steps);
    {
        let mut behavior = origin.behavior.lock();
        behavior.frame = 2048;
        behavior.frame_delay = Duration::from_micros(200);
    }
    let (endpoint, peer) = peer_fake(o, &data, 9);
    let mut peer_steps = Vec::new();
    for _ in 0..400 {
        peer_steps.push(match rng.below(6) {
            0 => Step::Fail(SourceFault::Busy),
            1 => Step::Fail(SourceFault::NotNow),
            2 => Step::StallAfter(rng.below(K)),
            _ => Step::Serve,
        });
    }
    peer.script(&peer_steps);
    let rig = peer_rig(o, &origin, &[(endpoint, Arc::clone(&peer))]);
    let mut tasks = Vec::new();
    for i in 0..120u64 {
        let len = 1 + rng.below(2 * K) as usize;
        let offset = rng.below(o.size - len as u64);
        let delay = Duration::from_micros(rng.below(50_000));
        let kind = if i % 4 == 0 {
            ReadKind::Fill
        } else {
            ReadKind::Guest
        };
        let broker = rig.broker.clone();
        let data = data.clone();
        tasks.push(tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let got = read(&broker, &o, offset, len, kind).await;
            let got = got.unwrap_or_else(|e| panic!("read {i} at {offset}+{len}: {e:?}"));
            assert_eq!(
                got,
                &data[offset as usize..offset as usize + len],
                "read {i}"
            );
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    settle(&rig.broker, &o).await;
    let s = rig.engine.scheduler().snapshot();
    assert_eq!(
        (s.demand_in_flight, s.demand_outside, s.in_flight),
        (0, 0, [0, 0, 0])
    );
    assert_eq!(s.blocked_guests, 0);
}

/// A broker holds the cache entry of each object it read until it is dropped: another broker over
/// the same cache keeps the entry open after the first goes, and once both went the node's
/// eviction may take it.
#[tokio::test]
async fn a_dropped_broker_lets_go_of_the_cache_entries_it_read() {
    let o = object(1, 16 * K);
    let data = pattern(16 * K as usize, 1);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Disk, &fake);
    read(&rig.broker, &o, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    let second = RangeBroker::new(
        Arc::clone(&rig.engine),
        BrokerConfig {
            settings: BrokerSettings::default(),
            complete: Vec::new(),
            cache: Some(Arc::clone(&rig.cache) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    let got = read(&second, &o, 0, 100, ReadKind::Guest).await.unwrap();
    assert_eq!(got, &data[..100]);
    assert_eq!(fake.requests().len(), 1, "the second read the cache");
    let Rig { broker, cache, .. } = rig;
    drop(broker);
    assert!(!cache.evict(&o.name).unwrap(), "the second broker holds it");
    drop(second);
    assert!(cache.evict(&o.name).unwrap());
}
