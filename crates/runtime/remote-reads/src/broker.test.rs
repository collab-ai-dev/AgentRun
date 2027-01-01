use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_origin::{FirstByteTimes, Outage};
use ahash::AHashMap;
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::time::Instant;

use super::*;
use crate::cache::SparseCache;
use crate::discovery::{Holder, PeerEndpoint};
use crate::engine::{Engine, EngineSettings};
use crate::error::ReadError;
use crate::lane::BlockingLane;
use crate::local::{CompleteDirectory, Naming};
use crate::provider::ProviderOutcome;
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
    /// Serves with the bits of this mask turned in byte [`TURNED`] of the object.
    Turned(u8),
}

/// The byte that is damaged where one is.
const TURNED: usize = 1000;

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
    /// Fed by its answers, as an HTTP origin's is by its client.
    outage: Option<Outage>,
    /// Refuses every request until then.
    down_until: Option<Instant>,
    /// The times its kind may still be asked before it panics.
    panics_after: Mutex<Option<u32>>,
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
            outage: None,
            down_until: None,
            panics_after: Mutex::new(None),
        }
    }

    /// An origin that refuses every request for `long`, and knows it.
    fn down_for(mut self, long: Duration) -> Self {
        self.outage = Some(Outage::default());
        self.down_until = Some(Instant::now() + long);
        self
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
        let mut panics_after = self.panics_after.lock();
        if let Some(left) = panics_after.as_mut() {
            if *left == 0 {
                *panics_after = None;
                drop(panics_after);
                panic!("injected");
            }
            *left -= 1;
        }
        self.kind.clone()
    }

    fn outage(&self) -> Option<&Outage> {
        self.outage.as_ref()
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            self.log
                .lock()
                .push((request.object.name, request.offset, request.length));
            let is_down = self.down_until.is_some_and(|until| Instant::now() < until);
            if let Some(outage) = &self.outage {
                if is_down {
                    outage.failed();
                } else {
                    outage.answered();
                }
            }
            if is_down {
                return Err(SourceFailure::new(SourceFault::NotNow, "refused"));
            }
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
                Step::Serve | Step::Slow(_) | Step::Turned(_) => None,
            };
            let Some(data) = self.data.get(&request.object.name) else {
                return Err(SourceFailure::new(SourceFault::NotHere, "no such object"));
            };
            let start = request.offset as usize;
            let end = start + request.length as usize;
            let mut bytes = data.slice(start..end);
            if let Step::Turned(mask) = step
                && (start..end).contains(&TURNED)
            {
                let mut bad = bytes.to_vec();
                bad[TURNED - start] ^= mask;
                bytes = Bytes::from(bad);
            }
            Ok(Box::new(FakeBody {
                bytes,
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
    // On a file system that can refuse to wait for a read, as a node's sparse cache is: a miss's
    // widening and the readahead see only the records they can read without waiting.
    let dir = crate::nowait::nowait_tempdir();
    let cache = Arc::new(SparseCache::new(&dir.path().join("cache")));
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

/// Another backing of the process of `rig`: a broker of its own over the same engine and cache.
fn beside(rig: &Rig, kind: BrokerKind, source: &Arc<Fake>) -> RangeBroker {
    RangeBroker::new(
        Arc::clone(&rig.engine),
        BrokerConfig {
            settings: BrokerSettings {
                kind,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(Arc::clone(&rig.cache) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(source) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap()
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

/// Lets fetch tasks and cache writes finish: a run whose reader was answered may still stream on
/// past a silent attempt, which ends at the attempt timeout (5 s) and asks again.
async fn settle(broker: &RangeBroker, o: &ObjectRef) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if broker.flights_of(o).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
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
async fn a_warm_fetches_what_the_cache_lacks_in_runs_of_the_largest_request_and_copies_nothing() {
    let o = object(41, 40 * K);
    let data = pattern(40 * K as usize, 41);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Fill,
            max_request_bytes: 4 * K,
            ..BrokerSettings::default()
        },
        EngineSettings::default(),
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    // The cache holds chunks 10 to 13 already.
    rig.broker.warm(&o, 10 * K, 4 * K).await.unwrap();
    settle(&rig.broker, &o).await;
    fake.log.lock().clear();

    rig.broker.warm(&o, 0, 40 * K).await.unwrap();
    settle(&rig.broker, &o).await;
    let requests = fake.requests();
    assert!(
        requests.iter().all(|&(_, len)| len > 0 && len <= 4 * K),
        "a request past the largest: {requests:?}"
    );
    // Every chunk the cache lacked is asked once, and no chunk it held.
    let mut asked = [0u32; 40];
    for &(offset, len) in &requests {
        for chunk in offset / K..(offset + len).div_ceil(K) {
            asked[chunk as usize] += 1;
        }
    }
    for (chunk, times) in asked.iter().enumerate() {
        let want = u32::from(!(10..14).contains(&chunk));
        assert_eq!(*times, want, "chunk {chunk}: {requests:?}");
    }
    assert!(rig.broker.holds(&o, 0, 40 * K), "the whole object is held");
    let stats = rig.broker.stats();
    assert_eq!(
        (stats.faulted_bytes, stats.local_reads),
        (0, 0),
        "a warm copies nothing out"
    );
}

#[tokio::test(start_paused = true)]
async fn every_broker_of_an_engine_counts_into_its_families_which_outlive_the_brokers() {
    let o = object(43, 16 * K);
    let data = pattern(16 * K as usize, 43);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let kinds = [ReadsKind::Memory, ReadsKind::Rootfs];
    let before = kinds.map(|kind| METRICS.reads_of(kind));
    let memory = single(BrokerKind::Memory, &fake);
    // A second broker of the same engine, over the same cache.
    let disk = RangeBroker::new(
        Arc::clone(&memory.engine),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Disk,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(Arc::clone(&memory.cache) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    let got = read(&memory.broker, &o, 0, (2 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..2 * K as usize]);
    let got = read(&disk, &o, 8 * K, (2 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[8 * K as usize..10 * K as usize]);
    settle(&memory.broker, &o).await;
    settle(&disk, &o).await;
    let own = [memory.broker.stats(), disk.stats()];
    drop(disk);
    drop(memory);

    // Other tests count into the same families at once: each grew by its broker's counts at
    // least, and keeps them with the brokers gone.
    for ((kind, before), own) in kinds.into_iter().zip(before).zip(own) {
        assert!(own.faulted_bytes >= 2 * K, "{kind:?}: {own:?}");
        assert!(own.fetched_bytes > 0, "{kind:?}: {own:?}");
        let after = METRICS.reads_of(kind);
        assert!(after.faulted_bytes >= before.faulted_bytes + own.faulted_bytes);
        assert!(after.fetched_bytes >= before.fetched_bytes + own.fetched_bytes);
        assert!(after.flights >= before.flights + own.flights);
    }
}

/// The playback of one restore has many requests waiting: the first request of another restore
/// starts after at most one more of them.
#[tokio::test(start_paused = true)]
async fn the_brokers_of_an_engine_take_turns_inside_a_class() {
    let (long, short) = (object(44, 1024 * K), object(45, 16 * K));
    let (data, other) = (pattern(1024 * K as usize, 44), pattern(16 * K as usize, 45));
    let fake = Arc::new(Fake::new(&[(long, &data), (short, &other)]));
    fake.behavior.lock().latency = Duration::from_millis(20);
    let mut engine = EngineSettings::default();
    engine.scheduler.background_budget = 1;
    engine.scheduler.startup_floor = 1;
    engine.scheduler.memory_fill_floor = 0;
    engine.scheduler.disk_fill_floor = 0;
    engine.scheduler.publish_floor = 0;
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        engine,
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    let second = beside(&rig, BrokerKind::Memory, &fake);
    let mut warms = Vec::new();
    for i in 0..12u64 {
        let broker = rig.broker.clone();
        warms.push(tokio::spawn(async move {
            broker.warm(&long, i * 64 * K, 4 * K).await.unwrap();
        }));
    }
    tokio::time::sleep(Duration::from_millis(5)).await;
    second.warm(&short, 0, 4 * K).await.unwrap();
    for warm in warms {
        warm.await.unwrap();
    }
    let log = fake.log.lock();
    let at = log.iter().position(|(name, ..)| *name == short.name);
    assert!(at.unwrap() <= 2, "{at:?} of {}", log.len());
    assert_eq!(log.len(), 13);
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
        // A miss widens forward only and the readers' looks end in any order, so the reader of the
        // window's first chunk asks before the others come.
        while i == 0 && fake.requests().is_empty() {
            tokio::task::yield_now().await;
        }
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
async fn a_guest_read_that_never_succeeds_fails_at_its_deadline_and_says_what_was_answered() {
    let o = object(8, 16 * K);
    let data = pattern(16 * K as usize, 8);
    for fault in [SourceFault::NotNow, SourceFault::NotReady] {
        let fake = Arc::new(Fake::new(&[(o, &data)]));
        fake.behavior.lock().then = Step::Fail(fault);
        let rig = single(BrokerKind::Memory, &fake);
        let started = Instant::now();
        let error = read(&rig.broker, &o, 0, 10, ReadKind::Guest)
            .await
            .unwrap_err();
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_secs(30), "{elapsed:?} {error}");
        assert!(elapsed <= Duration::from_secs(31), "{elapsed:?} {error}");
        assert!(error.to_string().contains("injected"), "{error}");
        // Six steps to the backoff's second, and then one or two in each.
        let asked = fake.requests().len();
        assert!((20..=70).contains(&asked), "{asked} requests");
    }
    // Silence after an answer does not hide the answer.
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::Fail(SourceFault::NotNow)]);
    fake.behavior.lock().then = Step::StallAfter(0);
    let rig = single(BrokerKind::Memory, &fake);
    let error = read(&rig.broker, &o, 0, 10, ReadKind::Guest)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("the origin: "), "{error}");
    assert!(
        error.contains("injected, and then no answer in time"),
        "{error}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_guest_read_outlasts_a_bad_minute_of_the_origin_and_background_work_gives_up() {
    let o = object(8, 16 * K);
    let data = pattern(16 * K as usize, 8);
    let mut down = Fake::new(&[(o, &data)]);
    down.down_until = Some(Instant::now() + Duration::from_secs(20));
    let fake = Arc::new(down);
    let rig = single(BrokerKind::Disk, &fake);
    let started = Instant::now();
    let failed = read(&rig.broker, &o, 0, 10, ReadKind::Fill)
        .await
        .unwrap_err();
    assert!(failed.to_string().contains("8 attempts failed"), "{failed}");
    assert_eq!(fake.requests().len(), 8);
    assert!(started.elapsed() < Duration::from_secs(3));
    let got = read(&rig.broker, &o, 0, 10, ReadKind::Guest).await.unwrap();
    assert_eq!(got, &data[..10]);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_secs(20), "{elapsed:?}");
    assert!(elapsed <= Duration::from_millis(21_500), "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn the_readers_of_an_origin_that_is_down_share_one_request_a_second() {
    let objects: Vec<_> = (0..100u8)
        .map(|n| (object(n, 4 * K), pattern(4 * K as usize, n)))
        .collect();
    let held: Vec<_> = objects.iter().map(|(o, data)| (*o, data)).collect();
    let down = Duration::from_secs(10);
    let fake = Arc::new(Fake::new(&held).down_for(down));
    let rig = Arc::new(single(BrokerKind::Memory, &fake));
    let started = Instant::now();
    let readers: Vec<_> = objects
        .iter()
        .map(|(o, data)| {
            let (rig, o, data) = (Arc::clone(&rig), *o, data.clone());
            tokio::spawn(async move {
                let got = read(&rig.broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
                    .await
                    .unwrap();
                assert_eq!(got, data);
            })
        })
        .collect();
    for reader in readers {
        reader.await.unwrap();
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed >= down && elapsed <= down + Duration::from_secs(2),
        "{elapsed:?}"
    );
    // About seven of each reader before the state opens, one a second then, and each one's own.
    let asked = fake.requests().len();
    assert!(asked <= 1_010, "{asked} requests");
    // A place is held by none of those that wait: another guest's read was not behind them.
    assert!(!fake.outage.as_ref().unwrap().is_down());
}

#[tokio::test(start_paused = true)]
async fn a_read_that_joined_a_flight_does_not_fail_with_the_one_who_fetched() {
    let o = object(9, 16 * K);
    let data = pattern(16 * K as usize, 9);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::Fail(SourceFault::NotNow); 8]);
    let rig = Arc::new(single(BrokerKind::Disk, &fake));
    let first = {
        let (rig, o) = (Arc::clone(&rig), o);
        tokio::spawn(async move { read(&rig.broker, &o, 0, 10, ReadKind::Fill).await })
    };
    while fake.requests().len() < 5 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let joined = read(&rig.broker, &o, 0, 10, ReadKind::Fill).await.unwrap();
    assert_eq!(joined, &data[..10]);
    assert!(first.await.unwrap().is_err());
    assert_eq!(fake.requests().len(), 9);
}

#[tokio::test(start_paused = true)]
async fn fifty_readers_of_an_object_that_is_not_there_make_one_request() {
    let o = object(9, 16 * K);
    let fake = Arc::new(Fake::new(&[]));
    let rig = Arc::new(single(BrokerKind::Memory, &fake));
    let readers: Vec<_> = (0..50)
        .map(|_| {
            let rig = Arc::clone(&rig);
            tokio::spawn(async move { read(&rig.broker, &o, 0, 10, ReadKind::Guest).await })
        })
        .collect();
    for reader in readers {
        let error = reader.await.unwrap().unwrap_err();
        assert!(error.to_string().contains("no such object"), "{error}");
    }
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_readers_of_a_fetch_whose_task_died_look_again() {
    let o = object(9, 16 * K);
    let data = pattern(16 * K as usize, 9);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = Arc::new(single(BrokerKind::Memory, &fake));
    *fake.panics_after.lock() = Some(0);
    let (one, other) = tokio::join!(
        read(&rig.broker, &o, 0, 10, ReadKind::Guest),
        read(&rig.broker, &o, 0, 10, ReadKind::Guest),
    );
    assert_eq!(one.unwrap(), &data[..10]);
    assert_eq!(other.unwrap(), &data[..10]);
    assert_eq!(fake.requests().len(), 1);
    settle(&rig.broker, &o).await;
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
    // The overtaken request has 50 ms to end, then counts with the time it had waited, as the one
    // that overtook it does.
    tokio::time::sleep(Duration::from_millis(60)).await;
    let times = fake.times.as_ref().unwrap();
    assert_eq!(times.recorded(), 102);
    let stats = rig.broker.stats();
    assert_eq!(
        (stats.hedges_won, stats.losers_cut, stats.losers_drained),
        (1, 1, 0)
    );
    // With no hedge held, the read waits for its silent request.
    assert!(rig.engine.hedges().held() < 1_000_000);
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

#[tokio::test(start_paused = true)]
async fn each_pass_of_a_read_may_hedge_once() {
    let o = object(20, 16 * K);
    let data = pattern(16 * K as usize, 20);
    let mut fake = Fake::new(&[(o, &data)]);
    let times = FirstByteTimes::new();
    for _ in 0..100 {
        times.record(Duration::from_millis(2));
    }
    fake.times = Some(times);
    let fake = Arc::new(fake);
    // Both requests of the first pass stay silent until they time out, and so does the first of
    // the second.
    fake.script(&[Step::StallAfter(0); 3]);
    let rig = single(BrokerKind::Memory, &fake);
    for _ in 0..60 {
        rig.engine.hedges().earn();
    }
    let started = Instant::now();
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Guest).await;
    assert_eq!(got.unwrap(), &data[..100]);
    assert_eq!((fake.requests().len(), rig.broker.stats().hedges), (4, 2));
    let pass = BrokerSettings::default().attempt_timeout;
    assert!(started.elapsed() < pass + Duration::from_millis(100));
}

/// Where the node file turns hedges off, a silent origin gets one request.
#[tokio::test(start_paused = true)]
async fn an_origin_that_may_not_be_hedged_is_waited_for() {
    let o = object(13, 16 * K);
    let data = pattern(16 * K as usize, 13);
    let mut fake = Fake::new(&[(o, &data)]);
    fake.times = Some(FirstByteTimes::new());
    let fake = Arc::new(fake);
    let times = fake.times.as_ref().unwrap();
    for _ in 0..100 {
        times.record(Duration::from_millis(2));
    }
    fake.script(&[Step::Slow(Duration::from_secs(4))]);
    let terms = ReadTerms {
        hedge: false,
        ..ReadTerms::default()
    };
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::under(&terms)
        },
        EngineSettings::default(),
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    for _ in 0..20 {
        rig.engine.hedges().earn();
    }
    let started = Instant::now();
    read(&rig.broker, &o, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(4));
    assert_eq!(rig.broker.stats().hedges, 0);
    assert_eq!(fake.requests(), vec![(0, K)]);
}

/// Every tenth request is late and overtaken by its hedge: the times keep the late ones.
#[tokio::test(start_paused = true)]
async fn overtaken_requests_stay_in_the_tail_of_the_first_byte_times() {
    let o = object(12, 1024 * K);
    let data = pattern(1024 * K as usize, 12);
    let mut fake = Fake::new(&[(o, &data)]);
    fake.times = Some(FirstByteTimes::new());
    let fake = Arc::new(fake);
    let times = fake.times.as_ref().unwrap();
    // The p95 of a slow time before: a hedge goes out after one second of silence.
    for _ in 0..100 {
        times.record(Duration::from_secs(1));
    }
    let rig = single(BrokerKind::Memory, &fake);
    for i in 0..60u64 {
        rig.engine.hedges().earn();
        if i % 10 == 9 {
            for _ in 0..20 {
                rig.engine.hedges().earn();
            }
            fake.script(&[Step::Slow(Duration::from_secs(4))]);
        }
        read(&rig.broker, &o, i * 16 * K, 100, ReadKind::Guest)
            .await
            .unwrap();
    }
    assert_eq!(rig.broker.stats().hedges, 6);
    tokio::time::sleep(Duration::from_millis(60)).await;
    // 60 reads, and the 6 requests that never answered.
    assert_eq!(times.recorded(), 100 + 60 + 6);
    assert!(times.quantile(0.97).unwrap() >= Duration::from_secs(1));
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

/// A chain's holder is asked for both kinds of its objects by their names, and serves both.
#[tokio::test(start_paused = true)]
async fn a_holder_of_a_chain_serves_what_its_writer_named_as_well() {
    let o = object(17, 16 * K);
    let assigned = ObjectRef::new(
        ObjectName::parse("uuid7:t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        16 * K,
    );
    let data = pattern(16 * K as usize, 17);
    // The origin has neither.
    let origin = Arc::new(Fake::new(&[]));
    let endpoint = peer_fake(o, &data, 1).0;
    let mut peer = Fake::new(&[(o, &data), (assigned, &data)]);
    peer.kind = SourceKind::Peer(endpoint.provider());
    let peer = Arc::new(peer);
    let ObjectName::Content(source) = o.name else {
        unreachable!()
    };
    let engine_settings = EngineSettings::default();
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Disk,
            holder_source: Some(source),
            ..BrokerSettings::default()
        },
        engine_settings,
        vec![Arc::clone(&origin) as Arc<dyn RemoteSource>],
        Some(Arc::new(Peers(
            [(
                endpoint.endpoint_id().to_owned(),
                Arc::clone(&peer) as Arc<dyn RemoteSource>,
            )]
            .into_iter()
            .collect(),
        ))),
        Vec::new(),
    );
    let holder = Holder {
        endpoint: endpoint.clone(),
        weight: 1,
        expires: Instant::now() + Duration::from_secs(60),
    };
    (rig.engine.discovery().lock()).apply_hints(source, vec![holder], Instant::now());
    for object in [&assigned, &o] {
        let got = read(&rig.broker, object, 0, 100, ReadKind::Guest)
            .await
            .unwrap();
        assert_eq!(got, &data[..100]);
    }
    assert_eq!(peer.requests().len(), 2);
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(!record.cooled(Instant::now()));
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
    let from_peers = crate::metrics::METRICS.peer_fetched_bytes();
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..100]);
    assert!(started.elapsed() < Duration::from_millis(50));
    // At least this read's: the process's other tests count there too.
    assert!(crate::metrics::METRICS.peer_fetched_bytes() - from_peers >= 100);
    assert_eq!(origin.requests().len(), 1);
    assert_eq!(peer.requests().len(), 1);
    // The peer's record learned its latency.
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(record.latency_us().is_some());
}

/// The origin loses each race. With little left its answer is read to the end, so its connection
/// is used again; an answer with more left, or one that does not come soon, is cancelled.
#[tokio::test(start_paused = true)]
async fn a_losing_request_is_read_to_its_end_where_little_is_left() {
    let o = object(16, 128 * K);
    let data = pattern(128 * K as usize, 16);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    let (endpoint, peer) = peer_fake(o, &data, 6);
    peer.behavior.lock().latency = Duration::from_millis(5);
    let rig = peer_rig(o, &origin, &[(endpoint, Arc::clone(&peer))]);
    let lost = |stats: ReadStatsSnapshot| {
        (
            stats.losers_drained,
            stats.losers_cut,
            stats.discarded_bytes / K,
        )
    };
    let read = async |offset: u64, len: u64, latency: u64| {
        origin.behavior.lock().latency = Duration::from_millis(latency);
        let started = Instant::now();
        let got = read(
            &rig.broker,
            &o,
            offset * K,
            (len * K) as usize,
            ReadKind::Guest,
        )
        .await
        .unwrap();
        assert_eq!(
            got,
            &data[(offset * K) as usize..((offset + len) * K) as usize]
        );
        // No reader waits for a loser.
        assert!(started.elapsed() < Duration::from_millis(10));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(rig.engine.losers.available_permits(), crate::fetch::LOSERS);
        lost(rig.broker.stats())
    };
    assert_eq!(read(0, 4, 20).await, (1, 0, 4));
    // 512 KiB are left.
    assert_eq!(read(32, 32, 20).await, (1, 1, 4));
    // Its answer would come after 300 ms.
    assert_eq!(read(80, 4, 300).await, (1, 2, 4));
    // With every place taken a loser is cancelled at once.
    let all = u32::try_from(crate::fetch::LOSERS).unwrap();
    let places = Arc::clone(&rig.engine.losers).try_acquire_many_owned(all);
    origin.behavior.lock().latency = Duration::from_millis(20);
    let mut buf = vec![0u8; K as usize];
    rig.broker
        .read(&o, 100 * K, &mut buf, ReadKind::Guest)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(lost(rig.broker.stats()), (1, 3, 4));
    drop(places);
    assert_eq!(rig.broker.stats().fetched_bytes, 41 * K);
}

/// A rig whose background reads lead with a known peer.
fn peer_first(rig: Rig, origin: &Arc<Fake>, peer: &Arc<Fake>, endpoint: &PeerEndpoint) -> Rig {
    let map = [(
        endpoint.endpoint_id().to_owned(),
        Arc::clone(peer) as Arc<dyn RemoteSource>,
    )];
    let broker = RangeBroker::new(
        Arc::clone(&rig.engine),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                background_peer_first: true,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(Arc::clone(&rig.cache) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(origin) as Arc<dyn RemoteSource>],
            peers: Some(Arc::new(Peers(map.into_iter().collect()))),
        },
        Handle::current(),
    )
    .unwrap();
    Rig { broker, ..rig }
}

#[tokio::test(start_paused = true)]
async fn a_burst_of_background_reads_waits_for_the_peer_it_leads_with() {
    const READS: u64 = 40;
    let o = object(15, READS * 16 * K);
    let data = pattern((READS * 16 * K) as usize, 15);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    let (endpoint, peer) = peer_fake(o, &data, 5);
    peer.behavior.lock().latency = Duration::from_millis(20);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let rig = peer_first(rig, &origin, &peer, &endpoint);
    let rig = Arc::new(rig);
    let reads: Vec<_> = (0..READS)
        .map(|n| {
            let rig = Arc::clone(&rig);
            let len = (16 * K) as usize;
            tokio::spawn(
                async move { read(&rig.broker, &o, n * 16 * K, len, ReadKind::Fill).await },
            )
        })
        .collect();
    for (n, got) in (0..READS).zip(reads) {
        let at = (n * 16 * K) as usize;
        let got = got.await.unwrap().unwrap();
        assert_eq!(got, &data[at..at + (16 * K) as usize]);
    }
    assert_eq!(peer.requests().len() as u64, READS);
    assert!(origin.requests().is_empty(), "{:?}", origin.requests());
}

#[tokio::test(start_paused = true)]
async fn a_guest_does_not_wait_for_a_place_at_a_peer() {
    let o = object(16, 16 * 16 * K);
    let data = pattern((16 * 16 * K) as usize, 16);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    let (endpoint, peer) = peer_fake(o, &data, 6);
    peer.behavior.lock().then = Step::Slow(Duration::from_secs(2));
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let rig = Arc::new(peer_first(rig, &origin, &peer, &endpoint));
    let fill = |n: u64| {
        let rig = Arc::clone(&rig);
        tokio::spawn(async move {
            let len = (16 * K) as usize;
            read(&rig.broker, &o, n * 16 * K, len, ReadKind::Fill).await
        })
    };
    // Eight hold every place of the peer; the ninth waits for one.
    let mut fills: Vec<_> = (0..8).map(fill).collect();
    tokio::time::sleep(Duration::from_millis(5)).await;
    fills.push(fill(8));
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!((peer.requests().len(), origin.requests().len()), (8, 0));

    let asked = Instant::now();
    let got = read(&rig.broker, &o, 8 * 16 * K, 100, ReadKind::Guest).await;
    let at = (8 * 16 * K) as usize;
    assert_eq!(got.unwrap(), &data[at..at + 100]);
    assert!(asked.elapsed() < Duration::from_millis(20));
    for fill in fills {
        fill.await.unwrap().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn a_peer_with_no_read_left_spends_none_of_the_attempts() {
    let o = object(17, 16 * K);
    let data = pattern(16 * K as usize, 17);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    let (endpoint, peer) = peer_fake(o, &data, 7);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let rig = peer_first(rig, &origin, &peer, &endpoint);
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    let mut taken = Vec::new();
    while let Some(read) = record.start(1, Instant::now()) {
        taken.push(read);
    }
    // The origin fails seven of the eight attempts of the read; each pass asks the peer first.
    origin.script(&[Step::Fail(SourceFault::NotNow); 7]);
    let got = read(&rig.broker, &o, 0, 100, ReadKind::Fill).await.unwrap();
    assert_eq!(got, &data[..100]);
    assert_eq!((origin.requests().len(), peer.requests().len()), (8, 0));
    assert_eq!(rig.broker.stats().source_attempts, 8);
}

#[tokio::test(start_paused = true)]
async fn a_background_read_s_deadline_counts_from_its_place_on_the_wire() {
    let o = object(18, 32 * K);
    let data = pattern(32 * K as usize, 18);
    let silent = object(19, K);
    let fake = Arc::new(Fake::new(&[(o, &data), (silent, &data)]));
    let mut engine = EngineSettings::default();
    engine.scheduler.background_budget = 1;
    engine.scheduler.startup_floor = 1;
    engine.scheduler.memory_fill_floor = 0;
    engine.scheduler.disk_fill_floor = 0;
    engine.scheduler.publish_floor = 0;
    let source = Arc::clone(&fake) as Arc<dyn RemoteSource>;
    let settings = BrokerSettings::default();
    let within = settings.background_deadline;
    let rig = rig_with(settings, engine, vec![source], None, Vec::new());
    let scheduler = rig.engine.scheduler().clone();
    let place = scheduler
        .acquire(crate::RequestClass::DiskFill, 7, false, false)
        .await;
    let asked: Vec<_> = [ReadKind::Fill, ReadKind::Startup { urgent: false }]
        .into_iter()
        .enumerate()
        .map(|(n, kind)| {
            let broker = rig.broker.clone();
            tokio::spawn(async move {
                let at = n as u64 * 16 * K;
                broker.warm_as(&o, at, K, kind).await?;
                read(&broker, &o, at, K as usize, kind).await
            })
        })
        .collect();
    tokio::time::sleep(within * 2).await;
    assert!(fake.requests().is_empty());
    drop(place);
    for (n, got) in asked.into_iter().enumerate() {
        let at = n * 16 * K as usize;
        assert_eq!(got.await.unwrap().unwrap(), &data[at..at + K as usize]);
    }
    // With its place, a read that gets no byte ends inside its deadline.
    fake.behavior.lock().then = Step::StallAfter(0);
    let began = Instant::now();
    let unread = read(&rig.broker, &silent, 0, 1, ReadKind::Fill).await;
    assert!(unread.is_err());
    assert!(began.elapsed() <= within + Duration::from_secs(1));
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
    let rig2 = rig_with(
        BrokerSettings {
            tenant: Some(agentrun_identity::TenantId::parse("t0a1b2c3").unwrap()),
            ..BrokerSettings::default()
        },
        EngineSettings::default(),
        vec![Arc::clone(&origin2) as Arc<dyn RemoteSource>],
        Some(Arc::new(Peers(AHashMap::new()))),
        Vec::new(),
    );
    read(&rig2.broker, &other, 0, 10, ReadKind::Guest)
        .await
        .unwrap();
    let ObjectName::Content(digest) = other.name else {
        unreachable!()
    };
    let interests = rig2.engine.discovery().lock().interests(Instant::now());
    assert_eq!(
        interests
            .iter()
            .map(|interest| (interest.digest, interest.blob.clone()))
            .collect::<Vec<_>>(),
        vec![(digest, other.name.to_string())]
    );
}

/// What a peer does to the reads that ask it, how often a second's reads may ask it, and whether it
/// is passed over for its failures.
struct Trouble {
    what: &'static str,
    step: Step,
    asked_at_most: usize,
    cooled: bool,
}

/// Guests read from the origin while their peer is in trouble: each has its bytes about as soon as
/// from the origin alone, the peer is soon asked no more, and it is asked again once it is well.
#[tokio::test(start_paused = true)]
async fn a_peer_in_trouble_costs_the_guests_no_time() {
    const ROUNDS: u64 = 12;
    const GUESTS: u64 = 8;
    const APART: u64 = 16;
    let origins = Duration::from_millis(30);
    let hour = Duration::from_secs(3600);
    let first_reads = crate::provider::INITIAL_CONCURRENCY as usize;
    let troubles = [
        Trouble {
            what: "killed",
            step: Step::Fail(SourceFault::NotNow),
            asked_at_most: first_reads,
            cooled: true,
        },
        Trouble {
            what: "stopped",
            step: Step::Slow(hour),
            asked_at_most: 2 * first_reads,
            cooled: false,
        },
        Trouble {
            what: "behind a slow link",
            step: Step::Slow(Duration::from_millis(200)),
            asked_at_most: 2 * first_reads,
            cooled: false,
        },
        Trouble {
            what: "stopped amid its answers",
            step: Step::StallAfter(100),
            asked_at_most: (ROUNDS * GUESTS) as usize,
            cooled: false,
        },
        Trouble {
            what: "full",
            step: Step::Fail(SourceFault::Busy),
            asked_at_most: (ROUNDS * GUESTS) as usize,
            cooled: false,
        },
    ];
    for (n, trouble) in (0u8..).zip(troubles) {
        let what = trouble.what;
        let size = (ROUNDS + 2) * GUESTS * APART * K;
        let o = object(140 + n, size);
        let data = pattern(size as usize, n);
        let origin = Arc::new(Fake::new(&[(o, &data)]));
        origin.behavior.lock().latency = origins;
        let (endpoint, peer) = peer_fake(o, &data, 1);
        peer.behavior.lock().then = trouble.step;
        let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
        let record = rig.engine.providers().record(&endpoint.provider(), 1);
        // Guests that read far apart: no read finds what another one brought.
        let round = async |round: u64| {
            let reads: Vec<_> = (0..GUESTS)
                .map(|guest| {
                    let broker = rig.broker.clone();
                    let at = (round * GUESTS + guest) * APART * K;
                    tokio::spawn(async move {
                        let asked = Instant::now();
                        let got = read(&broker, &o, at, 4096, ReadKind::Guest).await;
                        (at as usize, got, asked.elapsed())
                    })
                })
                .collect();
            for one in reads {
                let (at, got, took) = one.await.unwrap();
                assert_eq!(got.unwrap(), &data[at..at + 4096], "{what}");
                assert!(took < origins * 2, "{what}: {took:?}");
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        for n in 0..ROUNDS {
            round(n).await;
        }
        let asked = peer.requests().len();
        assert!(
            asked >= 1 && asked <= trouble.asked_at_most,
            "{what}: {asked}"
        );
        assert_eq!(record.cooled(Instant::now()), trouble.cooled, "{what}");
        // Well again: once the time it is left out for is over, it answers before the origin does.
        peer.behavior.lock().then = Step::Serve;
        tokio::time::sleep(crate::provider::MAX_COOLDOWN).await;
        round(ROUNDS).await;
        round(ROUNDS + 1).await;
        assert!(peer.requests().len() > asked, "{what}");
        let now = Instant::now();
        assert!(!record.cooled(now) && !record.is_outrun(now), "{what}");
    }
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

/// `data` with one byte turned.
fn turned(data: &Bytes) -> Bytes {
    let mut bad = data.to_vec();
    bad[TURNED] ^= 0xff;
    Bytes::from(bad)
}

/// A reader whose format's check takes `data` alone, reading `[0, 8 KiB)` of `o` again.
async fn again(broker: &RangeBroker, o: &ObjectRef, data: &Bytes) -> crate::Result<Option<Bytes>> {
    let want = data.slice(..(8 * K) as usize);
    let mut buf = vec![0u8; want.len()];
    let check = |bytes: &[u8]| bytes == &want[..];
    let passed = broker.read_again(o, 0, &mut buf, ReadKind::Guest, &check);
    Ok(passed.await?.then(|| Bytes::from(buf)))
}

/// A peer that serves damaged bytes is near and fast and wins each race. What it brought is not
/// asked of it again, for this read and for the ones after it.
#[tokio::test(start_paused = true)]
async fn bytes_that_fail_their_check_are_read_again_from_another_source_than_brought_them() {
    let o = object(40, 64 * K);
    let data = pattern(64 * K as usize, 40);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.behavior.lock().latency = Duration::from_millis(50);
    let (endpoint, peer) = peer_fake(o, &turned(&data), 1);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let got = read(&rig.broker, &o, 0, (8 * K) as usize, ReadKind::Guest);
    assert_ne!(got.await.unwrap(), &data[..(8 * K) as usize]);
    assert_eq!((origin.requests().len(), peer.requests().len()), (1, 1));

    let good = again(&rig.broker, &o, &data).await.unwrap().unwrap();
    assert_eq!(good, data[..(8 * K) as usize]);
    assert_eq!((origin.requests().len(), peer.requests().len()), (2, 1));
    let stats = rig.broker.stats();
    assert_eq!((stats.format_failures, stats.format_unrecovered), (1, 0));
    // What passed is in the cache, and the rest of the object is not asked of the peer.
    for _ in 0..100 {
        if rig.broker.holds(&o, 0, 8 * K) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let got = read(&rig.broker, &o, 0, (16 * K) as usize, ReadKind::Guest);
    assert_eq!(got.await.unwrap(), &data[..(16 * K) as usize]);
    assert_eq!(origin.requests()[2], (8 * K, 8 * K));
    assert_eq!(peer.requests().len(), 1);
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(record.lacks(&o.name, Instant::now()));
    assert!(record.available(false, Instant::now()), "its other objects");
}

/// The origin's own bytes are the damaged ones. With nothing known of who brought them each source is
/// asked once, the origin first, until bytes pass.
#[tokio::test(start_paused = true)]
async fn each_source_is_asked_alone_until_its_bytes_pass() {
    let o = object(41, 64 * K);
    let data = pattern(64 * K as usize, 41);
    let origin = Arc::new(Fake::new(&[(o, &turned(&data))]));
    let (endpoint, peer) = peer_fake(o, &data, 1);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let good = again(&rig.broker, &o, &data).await.unwrap().unwrap();
    assert_eq!(good, data[..(8 * K) as usize]);
    assert_eq!((origin.requests().len(), peer.requests().len()), (1, 1));
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(!record.lacks(&o.name, Instant::now()));
}

/// Where every source's bytes are refused nothing says which of them is wrong, or whether the check
/// is: the reader is told, as of no outage, and no peer is passed over.
#[tokio::test(start_paused = true)]
async fn bytes_that_no_source_has_right_are_no_outage() {
    let o = object(42, 64 * K);
    let data = pattern(64 * K as usize, 42);
    let origin = Arc::new(Fake::new(&[(o, &turned(&data))]));
    let (endpoint, peer) = peer_fake(o, &turned(&data), 1);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    assert_eq!(again(&rig.broker, &o, &data).await.unwrap(), None);
    // The origin's are the same a second time: they lie so in it.
    assert_eq!((origin.requests().len(), peer.requests().len()), (2, 1));
    let stats = rig.broker.stats();
    assert_eq!((stats.format_failures, stats.format_unrecovered), (1, 1));
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    assert!(!record.lacks(&o.name, Instant::now()));
}

/// A store that is the only source, and a line on which each answer is damaged in another way: the
/// store's own bytes are good, so it is asked until they come whole.
#[tokio::test(start_paused = true)]
async fn bytes_damaged_on_their_way_are_asked_of_the_only_source_again() {
    let o = object(46, 64 * K);
    let data = pattern(64 * K as usize, 46);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.script(&[1, 2, 4, 2].map(Step::Turned));
    let rig = single(BrokerKind::Memory, &origin);
    let good = again(&rig.broker, &o, &data).await.unwrap().unwrap();
    assert_eq!(good, data[..(8 * K) as usize]);
    assert_eq!(origin.requests().len(), 5);
    let stats = rig.broker.stats();
    assert_eq!((stats.format_failures, stats.format_unrecovered), (1, 0));
    // The same damage twice in a row lies in the store.
    origin.script(&[1, 2, 2].map(Step::Turned));
    assert_eq!(again(&rig.broker, &o, &data).await.unwrap(), None);
    assert_eq!(origin.requests().len(), 8);
}

/// A source that cannot answer now is asked again until the deadline.
#[tokio::test(start_paused = true)]
async fn a_read_again_outlasts_a_source_that_cannot_answer_now() {
    let o = object(43, 64 * K);
    let data = pattern(64 * K as usize, 43);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.script(&[
        Step::Fail(SourceFault::NotNow),
        Step::Fail(SourceFault::NotNow),
    ]);
    let rig = single(BrokerKind::Memory, &origin);
    let good = again(&rig.broker, &o, &data).await.unwrap().unwrap();
    assert_eq!(good, data[..(8 * K) as usize]);
    assert_eq!(origin.requests().len(), 3);
    origin.behavior.lock().then = Step::Fail(SourceFault::NotHere);
    let error = again(&rig.broker, &o, &data).await.unwrap_err();
    assert!(error.to_string().contains("failed their check"), "{error}");
}

/// One damaged frame of a template is met by all its guests at the same moment.
#[tokio::test(start_paused = true)]
async fn the_readers_of_one_damaged_span_share_one_read_again() {
    const GUESTS: usize = 20;
    let o = object(44, 64 * K);
    let data = pattern(64 * K as usize, 44);
    let origin = Arc::new(Fake::new(&[(o, &data)]));
    origin.behavior.lock().latency = Duration::from_millis(20);
    let (endpoint, peer) = peer_fake(o, &turned(&data), 1);
    let rig = peer_rig(o, &origin, &[(endpoint, Arc::clone(&peer))]);
    let mut guests = tokio::task::JoinSet::new();
    for _ in 0..GUESTS {
        let (broker, data) = (rig.broker.clone(), data.clone());
        guests.spawn(async move {
            let got = read(&broker, &o, 0, (8 * K) as usize, ReadKind::Guest).await;
            assert_ne!(got.unwrap(), &data[..(8 * K) as usize]);
            again(&broker, &o, &data).await.unwrap().unwrap()
        });
    }
    while let Some(good) = guests.join_next().await {
        assert_eq!(good.unwrap(), data[..(8 * K) as usize]);
    }
    assert_eq!((origin.requests().len(), peer.requests().len()), (2, 1));
    assert_eq!(rig.broker.stats().format_failures, 1);
}

/// The same from a thread that blocks, as the readers of layers do.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_layer_reader_gets_the_bytes_that_pass() {
    let o = object(45, 64 * K);
    let data = pattern(64 * K as usize, 45);
    let origin = Arc::new(Fake::new(&[(o, &turned(&data))]));
    let (endpoint, peer) = peer_fake(o, &data, 1);
    let rig = peer_rig(o, &origin, &[(endpoint, Arc::clone(&peer))]);
    let source = rig.broker.byte_source(o, ReadKind::Guest);
    let want = data.clone();
    let good = tokio::task::spawn_blocking(move || {
        use agentrun_layer_codec::ByteSource as _;
        let mut buf = vec![0u8; 5000];
        let mut check = |bytes: &[u8]| bytes == &want[100..5100];
        source.read_again(100, &mut buf, &mut check).unwrap()
    });
    assert!(good.await.unwrap());
    assert_eq!((origin.requests().len(), peer.requests().len()), (1, 1));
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
    assert_eq!(rig.engine.scheduler().snapshot().in_flight[2], 1);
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
    assert_eq!(snapshot.in_flight[2], 0);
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
    // A window asked ahead is a request once its task runs.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let requests = fake.requests();
    // The windows: 256 KiB aligned, 256 KiB, then doubling, up to 4 MiB; from the first doubled
    // window on each is asked while the reader is in the one before it.
    let sizes: Vec<u64> = requests.iter().map(|(_, len)| len / K).collect();
    assert_eq!(sizes, [16, 16, 32, 64, 128, 256, 256], "{requests:?}");
    let stats = rig.broker.stats();
    assert_eq!((stats.readaheads, stats.readaheads_reached), (4, 3));
    // The first doubled window is a miss's, the others are asked ahead.
    assert_eq!((stats.windows_doubled, stats.windows_cut), (1, 0));
    // A reader that stopped leaves one window ahead of it, and nothing goes on asking.
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(fake.requests().len(), requests.len());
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

/// Reads `len` bytes of `o` from `from` in order, 64 KiB at a time.
async fn read_in_order(rig: &Rig, o: &ObjectRef, data: &Bytes, from: u64, len: u64) {
    let step = 64 << 10;
    for offset in (from..from + len).step_by(step) {
        let got = read(&rig.broker, o, offset, step, ReadKind::Guest)
            .await
            .unwrap();
        assert_eq!(got, &data[offset as usize..offset as usize + step]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_sequential_reader_with_no_window_budget_goes_on_in_first_windows() {
    let o = object(18, 4 << 20);
    let data = pattern(4 << 20, 18);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Disk, &fake);
    let room = rig.engine.window_budget();
    let held = room.try_take(room.capacity()).unwrap();
    read_in_order(&rig, &o, &data, 0, 1 << 20).await;
    // A window asked ahead is a request once its task runs.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let sizes: Vec<u64> = fake.requests().iter().map(|(_, len)| len / K).collect();
    // Four windows for the 1 MiB read, and the one ahead of its last.
    assert_eq!(sizes, [16; 5]);
    let cut = rig.broker.stats().windows_cut;
    assert!(cut >= 3, "{cut}");
    // The windows grow again once there is room.
    drop(held);
    read_in_order(&rig, &o, &data, 1 << 20, 2 << 20).await;
    let sizes: Vec<u64> = fake.requests().iter().map(|(_, len)| len / K).collect();
    assert_eq!(sizes, [16, 16, 16, 16, 16, 32, 64, 80], "{sizes:?}");
    assert_eq!(rig.broker.stats().windows_cut, cut);
    // What the windows held of the budget came back with them.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(room.free(), room.capacity());
}

#[tokio::test(start_paused = true)]
async fn two_readers_of_one_object_keep_their_own_windows() {
    let o = object(18, 16 << 20);
    let data = pattern(16 << 20, 18);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Disk, &fake);
    let half = 8 << 20;
    read_in_order(&rig, &o, &data, 0, 1 << 20).await;
    for at in (0..1 << 20).step_by(256 << 10) {
        read_in_order(&rig, &o, &data, half + at, 256 << 10).await;
        read_in_order(&rig, &o, &data, (1 << 20) + at, 256 << 10).await;
    }
    let of = |from: u64| -> Vec<u64> {
        (fake.requests().iter())
            .filter(|(offset, _)| (from..from + half).contains(offset))
            .map(|(_, len)| len / K)
            .collect()
    };
    assert_eq!(of(0), [16, 16, 32, 64, 128]);
    assert_eq!(of(half), [16, 16, 32, 64]);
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

/// A complete store whose read fails.
#[derive(Debug, Default)]
struct Unreadable {
    retired: AtomicU64,
}

impl CompleteObjects for Unreadable {
    fn read(&self, _: &ObjectRef, _: u64, _: &mut [u8]) -> std::io::Result<bool> {
        if self.retired.load(Ordering::SeqCst) > 0 {
            return Ok(false);
        }
        Err(std::io::Error::other("a bad sector"))
    }

    fn retire(&self, _: &ObjectRef) {
        self.retired.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test(start_paused = true)]
async fn a_complete_local_object_that_cannot_be_read_is_read_from_the_sources() {
    let o = object(23, 4 * K);
    let data = pattern(4 * K as usize, 23);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let unreadable = Arc::new(Unreadable::default());
    let rig = rig_with(
        BrokerSettings::default(),
        EngineSettings::default(),
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        vec![Arc::clone(&unreadable) as Arc<dyn CompleteObjects>],
    );
    for _ in 0..2 {
        let got = read(&rig.broker, &o, 100, 5000, ReadKind::Guest)
            .await
            .unwrap();
        assert_eq!(got, &data[100..5100]);
    }
    let stats = rig.broker.stats();
    assert_eq!(
        stats.local_read_errors, 1,
        "the file is let go at its first error"
    );
    assert_eq!(stats.local_reads, 0);
    assert_eq!(unreadable.retired.load(Ordering::SeqCst), 1);
    assert!(!fake.requests().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_span_of_a_complete_local_object_that_fails_its_check_is_read_again_from_the_sources() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(24, 4 * K);
    let data = pattern(4 * K as usize, 24);
    let mut damaged = data.to_vec();
    damaged[200] ^= 0xff;
    std::fs::write(dir.path().join(o.name.to_string()), &damaged).unwrap();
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
    assert_ne!(got, &data[100..5100], "the damaged file answers first");
    rig.broker.withdraw(&o, 100, 5000).await.unwrap();
    let got = read(&rig.broker, &o, 100, 5000, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[100..5100]);
    let stats = rig.broker.stats();
    assert_eq!((stats.local_reads, stats.local_damaged), (1, 1));
    assert!(!fake.requests().is_empty());
    // A withdrawal of an object no store holds lets nothing go.
    rig.broker.withdraw(&o, 100, 5000).await.unwrap();
    assert_eq!(rig.broker.stats().local_damaged, 1);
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

#[tokio::test(start_paused = true)]
async fn two_backings_that_miss_the_same_chunk_ask_for_it_once() {
    let o = object(70, 64 * K);
    let data = pattern(64 * K as usize, 70);
    let (one, two) = (
        Arc::new(Fake::new(&[(o, &data)])),
        Arc::new(Fake::new(&[(o, &data)])),
    );
    let rig = single(BrokerKind::Disk, &one);
    let other = beside(&rig, BrokerKind::Disk, &two);
    let (a, b) = tokio::join!(
        read(&rig.broker, &o, 0, 4096, ReadKind::Guest),
        read(&other, &o, 8192, 4096, ReadKind::Guest),
    );
    assert_eq!(a.unwrap(), &data[..4096]);
    assert_eq!(b.unwrap(), &data[8192..8192 + 4096]);
    assert_eq!(one.requests().len() + two.requests().len(), 1);
    // Either may look first: one of them made the fetch and the other waited for it.
    let (first, second) = (rig.broker.stats(), other.stats());
    assert_eq!(first.fetched_bytes + second.fetched_bytes, 16 * K);
    assert_eq!(first.flights + second.flights, 1);
    assert_eq!(first.single_flight_waits + second.single_flight_waits, 1);
}

#[tokio::test(start_paused = true)]
async fn a_guest_joins_and_promotes_a_fetch_of_a_fill_of_the_process() {
    let o = object(71, 64 * K);
    let data = pattern(64 * K as usize, 71);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().frame_delay = Duration::from_millis(10);
    let rig = single(BrokerKind::Disk, &fake);
    let filling = beside(&rig, BrokerKind::Fill, &fake);
    let fill = {
        let filling = filling.clone();
        tokio::spawn(async move { read(&filling, &o, 0, 64 * K as usize, ReadKind::Fill).await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    let flights = rig.broker.flights_of(&o);
    assert_eq!(flights.len(), 1);
    assert!(!flights[0].is_demand());
    let got = read(&rig.broker, &o, 4 * K, 4096, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[4 * K as usize..4 * K as usize + 4096]);
    assert!(flights[0].is_demand());
    assert!(flights[0].end().is_none(), "it waited for its bytes alone");
    fill.await.unwrap().unwrap();
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_fetch_another_backing_joined_outlives_the_one_that_began_it() {
    let o = object(72, 16 * K);
    let data = pattern(16 * K as usize, 72);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().frame_delay = Duration::from_millis(10);
    let rig = single(BrokerKind::Disk, &fake);
    let owner = beside(&rig, BrokerKind::Disk, &fake);
    let begun = tokio::spawn(async move { read(&owner, &o, 0, 4096, ReadKind::Guest).await });
    tokio::time::sleep(Duration::from_millis(5)).await;
    let joined = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, 16 * K as usize, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(1)).await;
    begun.abort();
    assert!(begun.await.unwrap_err().is_cancelled());
    assert_eq!(joined.await.unwrap().unwrap(), &data[..]);
    assert_eq!(fake.requests().len(), 1);
    settle(&rig.broker, &o).await;
    assert!(rig.broker.holds(&o, 0, 16 * K), "its run was written");
}

#[tokio::test(start_paused = true)]
async fn a_withdrawal_reaches_the_fetches_of_every_backing() {
    let o = object(73, 16 * K);
    let data = pattern(16 * K as usize, 73);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::StallAfter(K)]);
    let rig = single(BrokerKind::Disk, &fake);
    let other = beside(&rig, BrokerKind::Disk, &fake);
    let got = read(&other, &o, 0, 4096, ReadKind::Guest).await.unwrap();
    assert_eq!(got, &data[..4096]);
    let flight = Arc::clone(&rig.broker.flights_of(&o)[0]);
    rig.broker.withdraw(&o, 0, 4096).await.unwrap();
    assert!(flight.is_withdrawn());
    assert!(other.flights_of(&o).is_empty());
    let again = read(&other, &o, 0, 4096, ReadKind::Guest).await.unwrap();
    assert_eq!(again, &data[..4096]);
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_read_does_not_fail_with_the_sources_of_another_backing() {
    let o = object(74, 16 * K);
    let data = pattern(16 * K as usize, 74);
    for kind in [ReadKind::Guest, ReadKind::Startup { urgent: false }] {
        let (refused, good) = (
            Arc::new(Fake::new(&[(o, &data)])),
            Arc::new(Fake::new(&[(o, &data)])),
        );
        refused.behavior.lock().then = Step::Fail(SourceFault::Refused);
        refused.behavior.lock().latency = Duration::from_millis(20);
        let rig = single(BrokerKind::Disk, &refused);
        let other = beside(&rig, BrokerKind::Disk, &good);
        let first = {
            let broker = rig.broker.clone();
            tokio::spawn(async move { read(&broker, &o, 0, 4096, ReadKind::Guest).await })
        };
        tokio::time::sleep(Duration::from_millis(5)).await;
        let got = read(&other, &o, 0, 4096, kind).await.unwrap();
        assert_eq!(got, &data[..4096], "{kind:?}");
        assert_eq!(other.stats().single_flight_waits, 1);
        // Its own backing's read fails, as it does alone.
        assert!(first.await.unwrap().is_err());
        assert_eq!((refused.requests().len(), good.requests().len()), (1, 1));
        // A warm looks past the failure too.
        assert!(other.warm(&o, 0, 4096).await.is_ok());
    }
}

#[tokio::test(start_paused = true)]
async fn a_guest_does_not_wait_on_a_silent_source_of_another_backing() {
    let o = object(75, 16 * K);
    let data = pattern(16 * K as usize, 75);
    let (silent, good) = (
        Arc::new(Fake::new(&[(o, &data)])),
        Arc::new(Fake::new(&[(o, &data)])),
    );
    // One byte came, and none with the attempts after it: a byte of theirs would be progress.
    silent.script(&[Step::StallAfter(1)]);
    silent.behavior.lock().then = Step::StallAfter(0);
    let rig = single(BrokerKind::Disk, &silent);
    let other = beside(&rig, BrokerKind::Disk, &good);
    let first = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, 4096, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    let asked = Instant::now();
    let got = read(&other, &o, 0, 4096, ReadKind::Guest).await.unwrap();
    assert_eq!(got, &data[..4096]);
    let took = asked.elapsed();
    let attempt = BrokerSettings::default().attempt_timeout;
    assert!(took >= attempt && took < attempt * 2, "{took:?}");
    // The other backing's read takes the bytes that came for this one.
    assert_eq!(first.await.unwrap().unwrap(), &data[..4096]);
    assert_eq!(good.requests().len(), 1);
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
    // The backings of one process: the rule holds over all their readers.
    let mut brokers = vec![rig.broker.clone()];
    for _ in 0..5 {
        brokers.push(beside(&rig, BrokerKind::Disk, &fake));
    }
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
        let broker = brokers[rng.below(6) as usize].clone();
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
        (0, 0, [0; 4])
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
        (0, 0, [0; 4])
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

/// A chunk store that counts how often each of its classes is probed.
#[derive(Debug)]
struct Counting {
    inner: Arc<SparseCache>,
    records: std::sync::atomic::AtomicU64,
    reads: std::sync::atomic::AtomicU64,
    known: std::sync::atomic::AtomicU64,
}

impl Counting {
    fn new(inner: Arc<SparseCache>) -> Self {
        Counting {
            inner,
            records: AtomicU64::new(0),
            reads: AtomicU64::new(0),
            known: AtomicU64::new(0),
        }
    }

    fn probes(&self) -> (u64, u64, u64) {
        (
            self.known.load(Ordering::Relaxed),
            self.records.load(Ordering::Relaxed),
            self.reads.load(Ordering::Relaxed),
        )
    }
}

impl ChunkStore for Counting {
    fn records(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        self.records.fetch_add(1, Ordering::Relaxed);
        self.inner.records(object, range)
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.inner.read(object, offset, buf)
    }

    fn write_run(&self, object: &ObjectRef, first: u64, run: &[Bytes]) -> std::io::Result<()> {
        self.inner.write_run(object, first, run)
    }

    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> std::io::Result<()> {
        self.inner.clear(object, range)
    }

    fn known_present(&self, object: &ObjectRef, range: Range<u64>) -> bool {
        self.known.fetch_add(1, Ordering::Relaxed);
        self.inner.known_present(object, range)
    }

    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.known.fetch_add(1, Ordering::Relaxed);
        let read = self.inner.read_known(object, offset, buf)?;
        if read {
            self.reads.fetch_add(1, Ordering::Relaxed);
        }
        Ok(read)
    }

    fn read_known_now(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        self.known.fetch_add(1, Ordering::Relaxed);
        let read = self.inner.read_known_now(object, offset, buf)?;
        if read {
            self.reads.fetch_add(1, Ordering::Relaxed);
        }
        Ok(read)
    }

    fn records_now(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        self.records.fetch_add(1, Ordering::Relaxed);
        self.inner.records_now(object, range)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.inner.read_now(object, offset, buf)
    }
}

fn counting_broker(
    dir: &tempfile::TempDir,
    fake: &Arc<Fake>,
    complete: Vec<Arc<dyn CompleteObjects>>,
) -> (RangeBroker, Arc<Counting>) {
    let cache = Arc::new(SparseCache::new(&dir.path().join("cache")));
    let counting = Arc::new(Counting::new(cache));
    let broker = RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                ..BrokerSettings::default()
            },
            complete,
            cache: Some(Arc::clone(&counting) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    (broker, counting)
}

#[tokio::test(start_paused = true)]
async fn holds_answers_from_the_cache_and_a_complete_store_counting_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(50, 8 * K);
    let whole = object(51, 4 * K);
    let data = pattern(8 * K as usize, 50);
    let whole_data = pattern(4 * K as usize, 51);
    std::fs::write(dir.path().join(whole.name.to_string()), &whole_data).unwrap();
    let fake = Arc::new(Fake::new(&[(o, &data), (whole, &whole_data)]));
    let (broker, _) = counting_broker(
        &dir,
        &fake,
        vec![Arc::new(CompleteDirectory::new(dir.path(), Naming::Name))],
    );
    assert!(broker.holds(&whole, 0, 4 * K));
    assert!(!broker.holds(&o, 0, K));
    read(&broker, &o, 0, 2 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let before = broker.stats();
    assert!(broker.holds(&o, 100, K));
    assert!(!broker.holds(&o, K, 2 * K));
    assert_eq!(broker.stats(), before, "holds counts nothing");
    // Past the object is held: the read fails at once.
    assert!(broker.holds(&o, 8 * K, 1));
}

#[tokio::test(start_paused = true)]
async fn a_held_read_probes_each_class_once_and_declines_what_it_lacks() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(52, 8 * K);
    let data = pattern(8 * K as usize, 52);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, counting) = counting_broker(&dir, &fake, Vec::new());
    let mut buf = vec![0u8; K as usize];
    assert!(!broker.read_held(&o, 0, &mut buf, ReadKind::Guest).unwrap());
    // Not self-checked: no presence probe; one records probe; no data read.
    assert_eq!(counting.probes(), (0, 1, 0));
    assert!(fake.requests().is_empty(), "a held read fetches nothing");

    read(&broker, &o, 0, 2 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let (_, records, reads) = counting.probes();
    let hits = broker.stats().cache_hit_chunks;
    assert!(broker.read_held(&o, 10, &mut buf, ReadKind::Guest).unwrap());
    assert_eq!(buf, &data[10..10 + K as usize]);
    assert_eq!(counting.probes(), (0, records + 1, reads + 1));
    assert_eq!(broker.stats().cache_hit_chunks, hits + 2);
}

#[tokio::test(start_paused = true)]
async fn a_self_checked_read_of_chunks_known_present_reads_no_record() {
    let dir = crate::nowait::nowait_tempdir();
    let o = ObjectRef {
        self_checked: true,
        ..object(53, 8 * K)
    };
    let data = pattern(8 * K as usize, 53);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, counting) = counting_broker(&dir, &fake, Vec::new());
    read(&broker, &o, 0, 3 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let (_, records, reads) = counting.probes();
    let got = read(&broker, &o, 100, 2 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[100..100 + 2 * K as usize]);
    let mut held = vec![0u8; K as usize];
    assert!(broker.read_held(&o, K, &mut held, ReadKind::Guest).unwrap());
    assert_eq!(held, &data[K as usize..2 * K as usize]);
    let (_, records_after, reads_after) = counting.probes();
    assert_eq!(records_after, records, "no record is read");
    assert_eq!(reads_after, reads + 2, "one read of each extent");
    assert!(broker.holds(&o, 0, 3 * K));
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_mark_of_one_backing_spares_every_backing_the_second_checksum() {
    let o = object(57, 64 * K);
    let data = pattern(64 * K as usize, 57);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Fill, &fake);
    let other = beside(&rig, BrokerKind::Fill, &fake);
    let kinds = |range: Range<u64>| rig.cache.records(&o, range).unwrap();
    // Before the mark each chunk's checksum is recorded.
    rig.broker
        .warm_as(&o, 0, 2 * K, ReadKind::Fill)
        .await
        .unwrap();
    assert!(!rig.broker.answers_unchecked(&o));
    assert!(matches!(
        kinds(0..2)[..],
        [ChunkRecord::Checked { .. }, ChunkRecord::Checked { .. }]
    ));
    // After it, whoever fetches records that the format checks the chunk; a broker that never
    // read the object learns it with its first fetch.
    rig.broker.mark_format_checked(&o);
    other
        .warm_as(&o, 2 * K, 2 * K, ReadKind::Fill)
        .await
        .unwrap();
    rig.broker
        .warm_as(&o, 4 * K, K, ReadKind::Fill)
        .await
        .unwrap();
    assert_eq!(kinds(2..5), [ChunkRecord::FormatChecked; 3]);
    assert!(other.answers_unchecked(&o));
    // Both kinds of record are read as one extent.
    let mut held = vec![0u8; 5 * K as usize];
    assert!(rig.broker.holds(&o, 0, 5 * K));
    assert!(
        rig.broker
            .read_held(&o, 0, &mut held, ReadKind::Guest)
            .unwrap()
    );
    assert_eq!(held, &data[..5 * K as usize]);
    // A process that starts again finds it in the records.
    let restarted = Rig {
        _dir: tempfile::tempdir().unwrap(),
        engine: Engine::new(EngineSettings::default()),
        broker: rig.broker.clone(),
        cache: Arc::clone(&rig.cache),
    };
    assert!(beside(&restarted, BrokerKind::Fill, &fake).answers_unchecked(&o));
}

#[tokio::test(start_paused = true)]
async fn a_held_read_that_finds_a_corrupt_chunk_declines_and_clears_nothing() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(54, 4 * K);
    let data = pattern(4 * K as usize, 54);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, counting) = counting_broker(&dir, &fake, Vec::new());
    read(&broker, &o, 0, 2 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let path = counting.inner.entry_dir(&o.name).join("data");
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&file, &[0xff ^ data[5]], 5).unwrap();
    let mut buf = vec![0u8; K as usize];
    let corrupt = broker.stats().cache_corrupt_chunks;
    assert!(!broker.read_held(&o, 0, &mut buf, ReadKind::Guest).unwrap());
    // Clearing the record writes the file, which may wait: the held read leaves it.
    assert!(counting.inner.records(&o, 0..1).unwrap()[0].is_present());
    assert_eq!(broker.stats().cache_corrupt_chunks, corrupt);
    // The read that may wait clears and fetches it again.
    let fetched = fake.requests().len();
    let got = read(&broker, &o, 0, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[..K as usize]);
    assert_eq!(broker.stats().cache_corrupt_chunks, corrupt + 1);
    assert!(
        fake.requests().len() > fetched,
        "the chunk is fetched again"
    );
}

#[tokio::test(start_paused = true)]
async fn a_held_read_of_an_entry_not_open_declines_and_opens_nothing() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(56, 4 * K);
    let data = pattern(4 * K as usize, 56);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    {
        // An earlier process cached the object.
        let (broker, _) = counting_broker(&dir, &fake, Vec::new());
        read(&broker, &o, 0, 4 * K as usize, ReadKind::Guest)
            .await
            .unwrap();
        settle(&broker, &o).await;
    }
    let fetched = fake.requests().len();
    let (broker, counting) = counting_broker(&dir, &fake, Vec::new());
    let opened = || counting.inner.counters().opened.load(Ordering::Relaxed);
    assert_eq!(opened(), 0);
    let mut buf = vec![0u8; K as usize];
    assert!(!broker.read_held(&o, K, &mut buf, ReadKind::Guest).unwrap());
    assert_eq!(opened(), 0, "a held read opens no entry");
    // The read that may wait opens it, and the cache serves it.
    let got = read(&broker, &o, K, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..2 * K as usize]);
    assert_eq!(opened(), 1);
    assert_eq!(fake.requests().len(), fetched, "nothing is fetched");
    // Open now, the held read answers.
    assert!(
        broker
            .read_held(&o, 2 * K, &mut buf, ReadKind::Guest)
            .unwrap()
    );
    assert_eq!(buf, &data[2 * K as usize..3 * K as usize]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn eight_readers_of_one_entry_read_together() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(55, 16 * K);
    let data = pattern(16 * K as usize, 55);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, _) = counting_broker(&dir, &fake, Vec::new());
    read(&broker, &o, 0, 16 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    for _ in 0..200 {
        if broker.holds(&o, 0, 16 * K) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let broker = broker.clone();
            let data = data.clone();
            std::thread::spawn(move || {
                for i in 0..200u64 {
                    let at = ((n * 977 + i * 131) % (15 * K)) as usize;
                    let mut buf = vec![0u8; K as usize];
                    assert!(
                        broker
                            .read_held(&o, at as u64, &mut buf, ReadKind::Guest)
                            .unwrap()
                    );
                    assert_eq!(buf, &data[at..at + K as usize]);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn a_read_that_fails_names_its_object() {
    let o = object(56, 4 * K);
    let rig = rig_with(
        BrokerSettings::default(),
        EngineSettings::default(),
        Vec::new(),
        None,
        Vec::new(),
    );
    let mut buf = vec![0u8; 10];
    let error = rig
        .broker
        .read_held(&o, 4 * K, &mut buf, ReadKind::Guest)
        .unwrap_err();
    assert!(error.to_string().contains(&o.name.to_string()), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_disk_brokers_counts_go_to_rootfs_alone_and_the_sum_is_the_whole() {
    let families: &'static crate::metrics::EngineMetrics =
        Box::leak(Box::new(crate::metrics::EngineMetrics::new()));
    let o = object(91, 64 * K);
    let data = pattern(64 * K as usize, 91);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let mut rig = single(BrokerKind::Disk, &fake);
    rig.broker = rig.broker.counting_into(families);
    read(&rig.broker, &o, 3 * K + 5, 100, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    let stats = rig.broker.stats();
    assert_eq!(families.reads_of(crate::metrics::ReadsKind::Rootfs), stats);
    assert_eq!(
        families.reads_of(crate::metrics::ReadsKind::Memory),
        ReadStatsSnapshot::default()
    );
    assert_eq!(
        families.reads_of(crate::metrics::ReadsKind::Fill),
        ReadStatsSnapshot::default()
    );
    // A memory broker's counts go to `memory`; the process's sum is the whole.
    let other = object(92, 64 * K);
    let fake = Arc::new(Fake::new(&[(other, &data)]));
    let mut memory = single(BrokerKind::Memory, &fake);
    memory.broker = memory.broker.counting_into(families);
    read(&memory.broker, &other, 0, 4096, ReadKind::Guest)
        .await
        .unwrap();
    settle(&memory.broker, &other).await;
    assert_eq!(
        families.reads_of(crate::metrics::ReadsKind::Memory),
        memory.broker.stats()
    );
    assert_eq!(families.reads(), stats.plus(&memory.broker.stats()));
    assert_eq!(families.reads().fetched_bytes, 13 * K + K);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reads_asked_at_once_fetch_together_and_answer_in_order() {
    let a = object(93, 64 * K);
    let b = object(94, 64 * K);
    let (data_a, data_b) = (pattern(64 * K as usize, 93), pattern(64 * K as usize, 94));
    let fake = Arc::new(Fake::new(&[(a, &data_a), (b, &data_b)]));
    fake.behavior.lock().latency = Duration::from_millis(300);
    let rig = single(BrokerKind::Fill, &fake);
    let broker = rig.broker.clone();
    let began = std::time::Instant::now();
    // A thread of no runtime asks both at once.
    let answered = std::thread::spawn(move || {
        broker.read_all_blocking(&[(b, 5, 100), (a, K, 200)], ReadKind::Guest)
    })
    .join()
    .unwrap()
    .unwrap();
    let took = began.elapsed();
    assert_eq!(answered.len(), 2);
    assert_eq!(answered[0], &data_b[5..105]);
    assert_eq!(answered[1], &data_a[K as usize..K as usize + 200]);
    assert_eq!(fake.requests().len(), 2);
    assert!(
        took < Duration::from_millis(550),
        "two fetches of 300 ms took {took:?}: they ran one after the other"
    );
    assert!(
        rig.broker
            .read_all_blocking(&[], ReadKind::Guest)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn a_warm_fetches_what_the_cache_lacks_and_a_read_after_it_fetches_nothing() {
    let o = object(95, 64 * K);
    let data = pattern(64 * K as usize, 95);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    read(&rig.broker, &o, 4 * K, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&rig.broker, &o).await;
    // Chunk 4 is held: the warm of chunks 2 to 7 claims the runs either side of it.
    rig.broker.warm(&o, 2 * K + 9, 6 * K - 9).await.unwrap();
    assert_eq!(
        fake.requests(),
        vec![(4 * K, K), (2 * K, 2 * K), (5 * K, 3 * K)]
    );
    settle(&rig.broker, &o).await;
    assert!(rig.broker.holds(&o, 2 * K, 6 * K));
    let got = read(&rig.broker, &o, 2 * K, (6 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[2 * K as usize..8 * K as usize]);
    assert_eq!(fake.requests().len(), 3, "the read after the warm fetched");
    // A warm of what is held asks nothing.
    rig.broker.warm(&o, 3 * K, K).await.unwrap();
    assert_eq!(fake.requests().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_warm_joins_the_flight_that_holds_its_chunks() {
    let o = object(96, 64 * K);
    let data = pattern(64 * K as usize, 96);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().latency = Duration::from_millis(50);
    let rig = single(BrokerKind::Memory, &fake);
    let broker = rig.broker.clone();
    let reader = tokio::spawn(async move {
        read(&broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
            .await
            .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(rig.broker.flights_of(&o).len(), 1);
    rig.broker.warm(&o, K, 2 * K).await.unwrap();
    assert_eq!(reader.await.unwrap(), &data[..4 * K as usize]);
    assert_eq!(
        fake.requests(),
        vec![(0, 4 * K)],
        "the warm claimed a flight of its own"
    );
}

#[tokio::test(start_paused = true)]
async fn a_warm_of_the_last_chunk_reaches_the_objects_end_and_no_further() {
    // The last chunk holds 100 bytes.
    let size = 8 * K + 100;
    let o = object(97, size);
    let data = pattern(size as usize, 97);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    rig.broker.warm(&o, 8 * K + 10, 50).await.unwrap();
    assert_eq!(fake.requests(), vec![(8 * K, 100)]);
    settle(&rig.broker, &o).await;
    assert!(rig.broker.holds(&o, 8 * K, 100));
    assert!(rig.broker.warm(&o, 8 * K, 101).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_guest_promotes_the_background_flight_it_joins_while_it_waits_for_its_place() {
    let o = object(19, 64 * K);
    let data = pattern(64 * K as usize, 19);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    let scheduler = rig.engine.scheduler().clone();
    // The fill class at its floor while a guest reads: a fill waits for its place.
    let _held = scheduler
        .acquire(RequestClass::DiskFill, u64::MAX, false, false)
        .await;
    let blocked = scheduler.guest_blocked();
    let background = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, (8 * K) as usize, ReadKind::Fill).await })
    };
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(scheduler.snapshot().waiting[3], 1, "the fill waits");
    assert!(fake.requests().is_empty());
    // A guest joins it: it starts at once as demand, and is counted a promotion.
    let got = read(&rig.broker, &o, K, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..K as usize + 100]);
    assert_eq!(scheduler.snapshot().promoted, 1);
    drop(blocked);
    assert_eq!(background.await.unwrap().unwrap(), &data[..8 * K as usize]);
}

#[tokio::test(start_paused = true)]
async fn a_start_lifts_the_fill_it_waits_for_out_of_the_fills_queue() {
    let o = object(98, 64 * K);
    let data = pattern(64 * K as usize, 98);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let rig = single(BrokerKind::Memory, &fake);
    let scheduler = rig.engine.scheduler().clone();
    let _held = scheduler
        .acquire(RequestClass::DiskFill, u64::MAX, false, false)
        .await;
    let _blocked = scheduler.guest_blocked();
    let fill = |from: u64| {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, from, (8 * K) as usize, ReadKind::Fill).await })
    };
    let joined = fill(0);
    let named = fill(16 * K);
    let left = fill(32 * K);
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(scheduler.snapshot().waiting[3], 3, "the fills wait");
    assert!(fake.requests().is_empty());
    // A start's read of the same bytes joins the first.
    let got = read(&rig.broker, &o, K, 100, ReadKind::Startup { urgent: true })
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..K as usize + 100]);
    assert_eq!(joined.await.unwrap().unwrap(), &data[..8 * K as usize]);
    // The second is named by whoever fetches it for a start by now.
    rig.broker.start_waits(&o, 16 * K..24 * K, false);
    assert_eq!(
        named.await.unwrap().unwrap(),
        &data[16 * K as usize..24 * K as usize]
    );
    // Nobody waits for the third, and no guest was promoted.
    assert_eq!(scheduler.snapshot().waiting[3], 1);
    assert_eq!(scheduler.snapshot().promoted, 0);
    assert!(!left.is_finished());
    left.abort();
}

/// A sparse cache whose run writes wait while its gate is shut: a write-behind that lags.
#[derive(Debug)]
struct Lagging {
    inner: Arc<SparseCache>,
    shut: Mutex<bool>,
    opened: parking_lot::Condvar,
}

impl Lagging {
    fn shut(&self, shut: bool) {
        *self.shut.lock() = shut;
        self.opened.notify_all();
    }
}

impl ChunkStore for Lagging {
    fn records(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        self.inner.records(object, range)
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.inner.read(object, offset, buf)
    }

    fn write_run(&self, object: &ObjectRef, first: u64, run: &[Bytes]) -> std::io::Result<()> {
        let mut shut = self.shut.lock();
        while *shut {
            self.opened.wait(&mut shut);
        }
        drop(shut);
        self.inner.write_run(object, first, run)
    }

    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> std::io::Result<()> {
        self.inner.clear(object, range)
    }

    fn records_now(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        self.inner.records_now(object, range)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.inner.read_now(object, offset, buf)
    }

    fn hold(&self, name: &ObjectName) {
        self.inner.hold(name);
    }

    fn let_go(&self, name: &ObjectName) {
        self.inner.let_go(name);
    }
}

fn lagging_broker(
    dir: &tempfile::TempDir,
    fake: &Arc<Fake>,
    engine: EngineSettings,
) -> (RangeBroker, Arc<Lagging>) {
    let cache = Arc::new(Lagging {
        inner: Arc::new(SparseCache::new(&dir.path().join("cache"))),
        shut: Mutex::new(false),
        opened: parking_lot::Condvar::new(),
    });
    let broker = RangeBroker::new(
        Engine::new(engine),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(Arc::clone(&cache) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    (broker, cache)
}

/// A held read of `len` bytes at `offset` of `o`, inside `delivered`'s serve or not.
fn held(
    broker: &RangeBroker,
    o: &ObjectRef,
    offset: u64,
    len: usize,
    delivered: Option<&mut Delivered>,
) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; len];
    let read = |buf: &mut [u8]| broker.read_held(o, offset, buf, ReadKind::Guest).unwrap();
    let answered = match delivered {
        Some(delivered) => delivered.serve(|| read(&mut buf)),
        None => read(&mut buf),
    };
    answered.then_some(buf)
}

// The tests below hold a run's write on a blocking thread: while it is held, paused time does
// not move, so they never sleep before the gate opens.

#[tokio::test(start_paused = true)]
async fn a_guests_warm_hands_its_read_the_bytes_whose_write_lags() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(98, 32 * K);
    let data = pattern(32 * K as usize, 98);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, cache) = lagging_broker(&dir, &fake, EngineSettings::default());
    cache.shut(true);
    let mut delivered = broker.warm_guest(&o, 2 * K + 10, 3 * K).await.unwrap();
    assert_eq!(delivered.len(), 1);
    assert!(
        !broker.holds(&o, 2 * K + 10, 3 * K),
        "the run is not in the cache"
    );
    let faulted = broker.stats().faulted_bytes;
    let got = held(
        &broker,
        &o,
        2 * K + 10,
        3 * K as usize,
        Some(&mut delivered),
    );
    assert_eq!(
        got.as_deref(),
        Some(&data[2 * K as usize + 10..5 * K as usize + 10])
    );
    assert_eq!(broker.stats().faulted_bytes, faulted + 3 * K);
    // A held read of bytes no flight holds and the cache lacks still declines.
    assert!(held(&broker, &o, 10 * K, 10, Some(&mut delivered)).is_none());
    assert_eq!(fake.requests(), vec![(2 * K, 4 * K)], "fetched once");
    cache.shut(false);
    drop(delivered);
    settle(&broker, &o).await;
    assert!(broker.holds(&o, 2 * K, 4 * K), "the run is written behind");
}

#[tokio::test(start_paused = true)]
async fn a_guests_warm_whose_run_finds_no_write_behind_room_still_hands_its_bytes_back() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(99, 32 * K);
    let data = pattern(32 * K as usize, 99);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, _) = lagging_broker(
        &dir,
        &fake,
        EngineSettings {
            guest_write_behind: K,
            ..EngineSettings::default()
        },
    );
    let mut delivered = broker.warm_guest(&o, 0, 2 * K).await.unwrap();
    // The run is never written and its flight goes at once.
    settle(&broker, &o).await;
    assert_eq!(broker.stats().cache_writes_skipped, 1);
    assert!(held(&broker, &o, 0, 2 * K as usize, None).is_none());
    let got = held(&broker, &o, 100, K as usize, Some(&mut delivered));
    assert_eq!(got.as_deref(), Some(&data[100..100 + K as usize]));
    assert_eq!(fake.requests().len(), 1, "its bytes are not fetched again");
    // Once the read lets them go, the next read fetches them again.
    drop(delivered);
    read(&broker, &o, 0, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_withdrawn_run_a_guests_warm_handed_back_serves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(100, 32 * K);
    let data = pattern(32 * K as usize, 100);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, cache) = lagging_broker(&dir, &fake, EngineSettings::default());
    cache.shut(true);
    let mut delivered = broker.warm_guest(&o, 0, 2 * K).await.unwrap();
    let withdrawing = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.withdraw(&o, K, 10).await })
    };
    // It stays in the table until its write is over.
    while !broker
        .flights_of(&o)
        .iter()
        .all(|flight| flight.is_withdrawn())
    {
        tokio::task::yield_now().await;
    }
    assert!(held(&broker, &o, K, 10, Some(&mut delivered)).is_none());
    cache.shut(false);
    withdrawing.await.unwrap().unwrap();
    assert!(
        !broker.holds(&o, 0, 2 * K),
        "the withdrawn run is not written"
    );
    // A warm after it fetches the run again.
    let mut again = broker.warm_guest(&o, 0, 2 * K).await.unwrap();
    let got = held(&broker, &o, K, 10, Some(&mut again));
    assert_eq!(got.as_deref(), Some(&data[K as usize..K as usize + 10]));
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_guests_warm_waits_only_for_the_bytes_it_lacks_and_promotes_the_flight_it_joins() {
    let o = object(101, 64 * K);
    let data = pattern(64 * K as usize, 101);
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
    let started = Instant::now();
    let mut delivered = rig.broker.warm_guest(&o, K, 100).await.unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(20),
        "{:?}",
        started.elapsed()
    );
    let got = held(&rig.broker, &o, K, 100, Some(&mut delivered));
    assert_eq!(got.as_deref(), Some(&data[K as usize..K as usize + 100]));
    assert_eq!(rig.engine.scheduler().snapshot().promoted, 1);
    assert!(!background.is_finished());
    assert_eq!(background.await.unwrap().unwrap(), &data[..8 * K as usize]);
    assert_eq!(fake.requests(), vec![(0, 8 * K)]);
}

#[tokio::test(start_paused = true)]
async fn a_guests_warm_with_no_sparse_cache_still_hands_its_bytes_back() {
    let o = object(102, 32 * K);
    let data = pattern(32 * K as usize, 102);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let broker = RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: None,
            sources: vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    broker.warm(&o, 0, K).await.unwrap();
    assert!(fake.requests().is_empty(), "background work warms nothing");
    let mut delivered = broker.warm_guest(&o, 0, K).await.unwrap();
    let got = held(&broker, &o, 0, K as usize, Some(&mut delivered));
    assert_eq!(got.as_deref(), Some(&data[..K as usize]));
    assert_eq!(fake.requests().len(), 1);
}

/// A read whose bytes lie partly in the cache and partly in a flight handed back takes each
/// part from where it is. Linux only: off Linux a held read of the cache never answers, as no
/// read there can refuse to wait.
#[cfg(target_os = "linux")]
#[tokio::test(start_paused = true)]
async fn a_held_read_takes_its_parts_from_the_cache_and_the_flights_handed_back() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(103, 32 * K);
    let data = pattern(32 * K as usize, 103);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, cache) = lagging_broker(&dir, &fake, EngineSettings::default());
    read(&broker, &o, 0, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    cache.shut(true);
    let mut delivered = broker.warm_guest(&o, K, K).await.unwrap();
    assert!(!broker.holds(&o, K, K), "the run is not in the cache");
    let got = held(&broker, &o, K - 100, 200, Some(&mut delivered));
    assert_eq!(
        got.as_deref(),
        Some(&data[K as usize - 100..K as usize + 100])
    );
    assert_eq!(fake.requests().len(), 2);
    cache.shut(false);
    drop(delivered);
    settle(&broker, &o).await;
}

// The two tests below open the gate before they assert: a runtime dropped while a write it
// holds waits would wait for it for good.

/// Whether `task` finishes within `rounds` turns of the clock moved on by hand: a write held
/// shut on a blocking thread keeps the paused clock from moving by itself.
async fn finishes<T>(task: &tokio::task::JoinHandle<T>, rounds: usize) -> bool {
    for _ in 0..rounds {
        if task.is_finished() {
            return true;
        }
        tokio::time::advance(Duration::from_millis(1)).await;
        std::thread::sleep(Duration::from_micros(100));
    }
    task.is_finished()
}

#[tokio::test(start_paused = true)]
async fn a_held_read_takes_the_bytes_of_a_run_whose_write_is_behind_it_from_the_table() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(104, 32 * K);
    let data = pattern(32 * K as usize, 104);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, cache) = lagging_broker(&dir, &fake, EngineSettings::default());
    cache.shut(true);
    // Another read fetched the run; its cache write is behind it.
    let got = read(&broker, &o, 2 * K, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    let in_table = broker.flights_of(&o).len();
    let cached = broker.holds(&o, 2 * K, K);
    // A held read made outside any serve finds the flight in the table and takes its bytes.
    let faulted = broker.stats().faulted_bytes;
    let from_flight = held(&broker, &o, 2 * K + 10, 100, None);
    let faulted_after = broker.stats().faulted_bytes;
    // Bytes no flight holds and the cache lacks still decline.
    let lacking = held(&broker, &o, 20 * K, 10, None);
    let requests = fake.requests().len();
    // A withdrawn run serves nothing.
    let withdrawing = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.withdraw(&o, 2 * K, 10).await })
    };
    // It stays in the table until its write is over.
    while !broker
        .flights_of(&o)
        .iter()
        .all(|flight| flight.is_withdrawn())
    {
        tokio::task::yield_now().await;
    }
    let withdrawn = held(&broker, &o, 2 * K + 10, 100, None);
    cache.shut(false);
    withdrawing.await.unwrap().unwrap();
    assert_eq!(got, &data[2 * K as usize..3 * K as usize]);
    assert_eq!(in_table, 1);
    assert!(!cached, "the run is not in the cache");
    assert_eq!(
        from_flight.as_deref(),
        Some(&data[2 * K as usize + 10..2 * K as usize + 110])
    );
    assert_eq!(faulted_after, faulted + 100);
    assert!(lacking.is_none());
    assert_eq!(requests, 1, "fetched once");
    assert!(withdrawn.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_playback_warm_answers_once_its_run_lands_and_a_fill_s_once_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(105, 32 * K);
    let data = pattern(32 * K as usize, 105);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, cache) = lagging_broker(&dir, &fake, EngineSettings::default());
    cache.shut(true);
    // Playback waits for the whole run, not for its write.
    let playback = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.warm(&o, 0, 2 * K).await })
    };
    let landed = finishes(&playback, 2_000).await;
    let written_behind = !broker.holds(&o, 0, 2 * K);
    // A fill's warm answers only once its run is in the cache: its whole copy reads the records.
    let filling = {
        let broker = broker.clone();
        tokio::spawn(async move { broker.warm_as(&o, 8 * K, 2 * K, ReadKind::Fill).await })
    };
    let fill_waited = !finishes(&filling, 200).await;
    cache.shut(false);
    playback.await.unwrap().unwrap();
    filling.await.unwrap().unwrap();
    let fill_held = broker.holds(&o, 8 * K, 2 * K);
    assert!(landed, "a playback warm answers once its run lands");
    assert!(written_behind, "its run is written behind");
    assert!(fill_waited, "a fill's warm waits for the write");
    assert!(
        fill_held,
        "the fill's run is in the cache once its warm answers"
    );
    settle(&broker, &o).await;
    assert!(broker.holds(&o, 0, 2 * K));
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_fill_s_warm_that_joined_a_run_never_written_fetches_it_into_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(106, 32 * K);
    let data = pattern(32 * K as usize, 106);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().latency = Duration::from_millis(50);
    // No write-behind room for a guest's run: it is never written.
    let (broker, _) = lagging_broker(
        &dir,
        &fake,
        EngineSettings {
            guest_write_behind: K,
            ..EngineSettings::default()
        },
    );
    let guest = {
        let broker = broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, (2 * K) as usize, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(broker.flights_of(&o).len(), 1);
    // The fill's warm joins the guest's run, which is not written.
    broker.warm_as(&o, 0, 2 * K, ReadKind::Fill).await.unwrap();
    assert_eq!(guest.await.unwrap().unwrap(), &data[..2 * K as usize]);
    assert_eq!(broker.stats().cache_writes_skipped, 1);
    assert!(
        broker.holds(&o, 0, 2 * K),
        "the fill's warm answers once the run is in the cache"
    );
    assert_eq!(
        fake.requests().len(),
        2,
        "the fill fetched what was not written"
    );
}

/// A gate blocking threads wait at until it opens, counting those that came to it.
#[derive(Debug, Default)]
struct Gate {
    open: Mutex<bool>,
    opened: parking_lot::Condvar,
    came: AtomicU64,
}

impl Gate {
    fn opened() -> Self {
        Gate {
            open: Mutex::new(true),
            ..Gate::default()
        }
    }

    fn pass(&self) {
        self.came.fetch_add(1, Ordering::SeqCst);
        let mut open = self.open.lock();
        while !*open {
            self.opened.wait(&mut open);
        }
    }

    fn open(&self) {
        *self.open.lock() = true;
        self.opened.notify_all();
    }

    fn came(&self) -> u64 {
        self.came.load(Ordering::SeqCst)
    }
}

/// A chunk store whose reads that may wait and whose writes wait at gates; it notes the threads
/// those reads ran on and each object's looks at its whole records.
#[derive(Debug)]
struct Gated {
    inner: Arc<SparseCache>,
    records: Arc<Gate>,
    writes: Arc<Gate>,
    threads: Mutex<Vec<std::thread::ThreadId>>,
    whole: Mutex<AHashMap<ObjectName, u64>>,
    /// Whether no record is ever in memory: a read of records without waiting cannot tell.
    forgets: std::sync::atomic::AtomicBool,
}

impl Gated {
    fn new(inner: Arc<SparseCache>, records: Gate, writes: Gate) -> Self {
        Gated {
            inner,
            records: Arc::new(records),
            writes: Arc::new(writes),
            threads: Mutex::new(Vec::new()),
            whole: Mutex::new(AHashMap::new()),
            forgets: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn whole_looks(&self, name: &ObjectName) -> u64 {
        self.whole.lock().get(name).copied().unwrap_or(0)
    }

    fn ran_on(&self, thread: std::thread::ThreadId) -> bool {
        self.threads.lock().contains(&thread)
    }
}

impl ChunkStore for Gated {
    fn records(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        self.threads.lock().push(std::thread::current().id());
        if range == (0..object.chunks()) {
            *self.whole.lock().entry(object.name).or_insert(0) += 1;
        }
        self.records.pass();
        self.inner.records(object, range)
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.threads.lock().push(std::thread::current().id());
        self.inner.read(object, offset, buf)
    }

    fn write_run(&self, object: &ObjectRef, first: u64, run: &[Bytes]) -> std::io::Result<()> {
        self.writes.pass();
        self.inner.write_run(object, first, run)
    }

    fn clear(&self, object: &ObjectRef, range: Range<u64>) -> std::io::Result<()> {
        self.threads.lock().push(std::thread::current().id());
        self.inner.clear(object, range)
    }

    fn known_present(&self, object: &ObjectRef, range: Range<u64>) -> bool {
        self.inner.known_present(object, range)
    }

    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.inner.read_known(object, offset, buf)
    }

    fn read_known_now(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        self.inner.read_known_now(object, offset, buf)
    }

    fn records_now(
        &self,
        object: &ObjectRef,
        range: Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        if self.forgets.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.inner.records_now(object, range)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.inner.read_now(object, offset, buf)
    }

    fn hold(&self, name: &ObjectName) {
        self.inner.hold(name);
    }

    fn let_go(&self, name: &ObjectName) {
        self.inner.let_go(name);
    }
}

fn gated_broker(
    dir: &tempfile::TempDir,
    fake: &Arc<Fake>,
    engine: EngineSettings,
    records: Gate,
    writes: Gate,
) -> (RangeBroker, Arc<Gated>) {
    let cache = Arc::new(SparseCache::new(&dir.path().join("cache")));
    let gated = Arc::new(Gated::new(cache, records, writes));
    let broker = RangeBroker::new(
        Engine::new(engine),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(Arc::clone(&gated) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    (broker, gated)
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("the condition never held");
}

/// While the disk takes nothing, background runs go on to be fetched until their room is full, and
/// then no more than have places.
#[tokio::test]
async fn a_background_run_gives_its_place_back_as_soon_as_it_has_room_to_wait_for_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(114, 80 * K);
    let data = pattern(80 * K as usize, 114);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let mut settings = EngineSettings {
        background_write_behind: 8 * K,
        ..EngineSettings::default()
    };
    settings.scheduler.background_budget = 2;
    settings.scheduler.startup_floor = 1;
    settings.scheduler.memory_fill_floor = 0;
    settings.scheduler.disk_fill_floor = 0;
    settings.scheduler.publish_floor = 0;
    let (broker, gated) = gated_broker(&dir, &fake, settings, Gate::opened(), Gate::default());
    let warms: Vec<_> = (0..20u64)
        .map(|i| {
            let broker = broker.clone();
            tokio::spawn(async move { broker.warm(&o, i * 4 * K, K).await })
        })
        .collect();
    // Eight have room and wait for the disk, two wait for room in their places.
    until(|| fake.requests().len() == 10).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fake.requests().len(), 10);
    gated.writes.open();
    for warm in warms {
        warm.await.unwrap().unwrap();
    }
    assert_eq!(fake.requests().len(), 20);
}

#[tokio::test]
async fn a_read_that_may_wait_runs_on_a_blocking_thread_and_past_its_permits_holds_none() {
    let here = std::thread::current().id();
    let dir = tempfile::tempdir().unwrap();
    let objects: Vec<(ObjectRef, Bytes)> = (0..3u8)
        .map(|n| (object(110 + n, 4 * K), pattern(4 * K as usize, 110 + n)))
        .collect();
    let served: Vec<(ObjectRef, &Bytes)> = objects.iter().map(|(o, d)| (*o, d)).collect();
    let fake = Arc::new(Fake::new(&served));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            waiting_read_threads: 1,
            ..EngineSettings::default()
        },
        Gate::default(),
        Gate::opened(),
    );
    let reads: Vec<_> = objects
        .iter()
        .map(|(o, _)| {
            let (broker, o) = (broker.clone(), *o);
            tokio::spawn(async move { read(&broker, &o, 0, K as usize, ReadKind::Guest).await })
        })
        .collect();
    until(|| gated.records.came() == 1).await;
    // The other two reads wait for the one permit as tasks: neither was handed a thread.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gated.records.came(), 1, "one read that may wait at once");
    assert_eq!(broker.engine().waiting_reads().free(), 0);
    gated.records.open();
    for ((_, data), read) in objects.iter().zip(reads) {
        assert_eq!(read.await.unwrap().unwrap(), &data[..K as usize]);
    }
    assert_eq!(gated.records.came(), 3);
    assert!(
        !gated.ran_on(here),
        "no read that may wait ran on the async worker"
    );
    assert_eq!(broker.engine().waiting_reads().free(), 1);
}

#[tokio::test]
async fn a_held_read_answers_where_it_runs_while_every_waiting_permit_is_held() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(113, 4 * K);
    let data = pattern(4 * K as usize, 113);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, _) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            waiting_read_threads: 1,
            ..EngineSettings::default()
        },
        Gate::opened(),
        Gate::opened(),
    );
    read(&broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let gate = Arc::new(Gate::default());
    let holder = {
        let (lane, gate) = (broker.engine().waiting_reads().clone(), Arc::clone(&gate));
        tokio::spawn(async move { lane.run(&Handle::current(), move || gate.pass()).await })
    };
    until(|| gate.came() == 1).await;
    let got = tokio::time::timeout(
        Duration::from_secs(5),
        read(&broker, &o, K, K as usize, ReadKind::Guest),
    )
    .await;
    // Before anything may fail: the runtime ends with the thread that waits at the gate.
    gate.open();
    let got = got.expect("a held read takes no permit").unwrap();
    assert_eq!(got, &data[K as usize..2 * K as usize]);
    holder.await.unwrap().unwrap();
}

/// The process has looked at the object and knows that it lacks the bytes: asking the disk again
/// says nothing new, so the read goes to its source past the reads that wait for a disk.
#[tokio::test]
async fn a_read_of_bytes_known_absent_is_fetched_while_every_waiting_permit_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(114, 4 * K);
    let data = pattern(4 * K as usize, 114);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, _) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            waiting_read_threads: 1,
            ..EngineSettings::default()
        },
        Gate::opened(),
        Gate::opened(),
    );
    read(&broker, &o, 0, K as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    let gate = Arc::new(Gate::default());
    let holder = {
        let (lane, gate) = (broker.engine().waiting_reads().clone(), Arc::clone(&gate));
        tokio::spawn(async move { lane.run(&Handle::current(), move || gate.pass()).await })
    };
    until(|| gate.came() == 1).await;
    let got = tokio::time::timeout(
        Duration::from_secs(5),
        read(&broker, &o, 2 * K, K as usize, ReadKind::Guest),
    )
    .await;
    // Before anything may fail: the runtime ends with the thread that waits at the gate.
    gate.open();
    let got = got.expect("a cold read takes no permit").unwrap();
    assert_eq!(got, &data[2 * K as usize..3 * K as usize]);
    holder.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_warm_s_look_takes_a_permit_of_its_own_and_every_warm_of_an_object_waits_for_one() {
    let here = std::thread::current().id();
    let dir = tempfile::tempdir().unwrap();
    let objects: Vec<(ObjectRef, Bytes)> = (0..3u8)
        .map(|n| (object(120 + n, 8 * K), pattern(8 * K as usize, 120 + n)))
        .collect();
    let served: Vec<(ObjectRef, &Bytes)> = objects.iter().map(|(o, d)| (*o, d)).collect();
    let fake = Arc::new(Fake::new(&served));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            waiting_read_threads: 1,
            cache_looks: 2,
            ..EngineSettings::default()
        },
        Gate::default(),
        Gate::opened(),
    );
    // Every waiting-read permit is held: a look does not take one.
    let held = Arc::new(Gate::default());
    let holder = {
        let (lane, held) = (broker.engine().waiting_reads().clone(), Arc::clone(&held));
        tokio::spawn(async move { lane.run(&Handle::current(), move || held.pass()).await })
    };
    until(|| held.came() == 1).await;
    let warm = |o: ObjectRef, offset: u64| {
        let broker = broker.clone();
        tokio::spawn(async move { broker.warm(&o, offset, K).await })
    };
    let (first, _) = objects[0];
    let mut warms: Vec<_> = (0..4).map(|n| warm(first, n * K)).collect();
    until(|| gated.records.came() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        gated.records.came(),
        1,
        "four warms of one object wait for one look"
    );
    // Two looks run at once, each for another object; the third waits as a task.
    warms.push(warm(objects[1].0, 0));
    warms.push(warm(objects[2].0, 0));
    until(|| gated.records.came() == 2).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gated.records.came(), 2, "the look permits bound the looks");
    assert_eq!(broker.engine().looks().free(), 0);
    gated.records.open();
    for warm in warms {
        warm.await.unwrap().unwrap();
    }
    for (o, _) in &objects {
        assert_eq!(gated.whole_looks(&o.name), 1, "one look for each object");
    }
    assert_eq!(
        gated.records.came(),
        3,
        "the warms answered again without a look"
    );
    assert!(!gated.ran_on(here), "no look ran on the async worker");
    assert_eq!(broker.engine().waiting_reads().free(), 0);
    held.open();
    holder.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_warm_whose_records_left_memory_looks_at_its_own_span_under_a_look_permit() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(125, 8 * K);
    let data = pattern(8 * K as usize, 125);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            waiting_read_threads: 1,
            ..EngineSettings::default()
        },
        Gate::opened(),
        Gate::opened(),
    );
    gated.forgets.store(true, Ordering::SeqCst);
    let held = Arc::new(Gate::default());
    let holder = {
        let (lane, held) = (broker.engine().waiting_reads().clone(), Arc::clone(&held));
        tokio::spawn(async move { lane.run(&Handle::current(), move || held.pass()).await })
    };
    until(|| held.came() == 1).await;
    tokio::time::timeout(Duration::from_secs(5), broker.warm(&o, 2 * K, K))
        .await
        .expect("a warm's looks take no waiting-read permit")
        .unwrap();
    assert_eq!(gated.whole_looks(&o.name), 1, "the look for the object");
    assert_eq!(gated.records.came(), 2, "then its own span's");
    assert_eq!(fake.requests_of(&o.name), vec![(2 * K, K)]);
    held.open();
    holder.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_warm_of_an_object_a_complete_store_holds_fetches_nothing_and_reads_no_record() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(126, 4 * K);
    let data = pattern(4 * K as usize, 126);
    std::fs::write(dir.path().join(o.name.to_string()), &data).unwrap();
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let cache = Arc::new(SparseCache::new(&dir.path().join("cache")));
    let gated = Arc::new(Gated::new(cache, Gate::opened(), Gate::opened()));
    let broker = RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings: BrokerSettings::default(),
            complete: vec![Arc::new(CompleteDirectory::new(dir.path(), Naming::Name))],
            cache: Some(Arc::clone(&gated) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
            peers: None,
        },
        Handle::current(),
    )
    .unwrap();
    broker.warm(&o, 0, 4 * K).await.unwrap();
    // Its file is open now: the next warm answers where it runs.
    broker.warm(&o, K, K).await.unwrap();
    assert_eq!(gated.records.came(), 0);
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn a_warm_of_an_entry_whose_records_are_in_memory_answers_with_no_look() {
    let dir = crate::nowait::nowait_tempdir();
    let o = object(124, 8 * K);
    let data = pattern(8 * K as usize, 124);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings::default(),
        Gate::opened(),
        Gate::opened(),
    );
    broker.warm_as(&o, 0, 2 * K, ReadKind::Fill).await.unwrap();
    let looked = gated.records.came();
    broker.warm(&o, 0, 2 * K).await.unwrap();
    broker.warm(&o, 4 * K, 2 * K).await.unwrap();
    settle(&broker, &o).await;
    assert_eq!(
        gated.records.came(),
        looked,
        "the open entry's records answered"
    );
    assert_eq!(fake.requests().len(), 2);
}

#[tokio::test]
async fn a_cache_write_past_its_class_s_permits_waits_as_a_task() {
    let dir = tempfile::tempdir().unwrap();
    let objects: Vec<(ObjectRef, Bytes)> = (0..4u8)
        .map(|n| (object(130 + n, 2 * K), pattern(2 * K as usize, 130 + n)))
        .collect();
    let served: Vec<(ObjectRef, &Bytes)> = objects.iter().map(|(o, d)| (*o, d)).collect();
    let fake = Arc::new(Fake::new(&served));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings {
            background_cache_writes: 1,
            ..EngineSettings::default()
        },
        Gate::opened(),
        Gate::default(),
    );
    // Playback warms answer once their runs land; their writes follow behind, one at once.
    for (o, _) in &objects[..3] {
        broker.warm(o, 0, 2 * K).await.unwrap();
    }
    until(|| gated.writes.came() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(gated.writes.came(), 1, "one background write at once");
    // A guest's write has a class of its own: it is handed a thread while the background class
    // is full.
    let (guest, guest_data) = &objects[3];
    assert_eq!(
        read(&broker, guest, 0, (2 * K) as usize, ReadKind::Guest)
            .await
            .unwrap(),
        &guest_data[..]
    );
    until(|| gated.writes.came() == 2).await;
    gated.writes.open();
    for (o, _) in &objects {
        settle(&broker, o).await;
        assert!(broker.holds(o, 0, 2 * K));
    }
    assert_eq!(gated.writes.came(), 4);
}

#[tokio::test]
async fn a_withdrawal_clears_the_cache_off_the_async_worker() {
    let here = std::thread::current().id();
    let dir = tempfile::tempdir().unwrap();
    let o = object(134, 4 * K);
    let data = pattern(4 * K as usize, 134);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (broker, gated) = gated_broker(
        &dir,
        &fake,
        EngineSettings::default(),
        Gate::opened(),
        Gate::opened(),
    );
    read(&broker, &o, 0, (4 * K) as usize, ReadKind::Guest)
        .await
        .unwrap();
    settle(&broker, &o).await;
    broker.withdraw(&o, K, K).await.unwrap();
    assert!(!gated.ran_on(here), "no clear ran on the async worker");
    assert!(!broker.holds(&o, K, K));
    assert!(broker.holds(&o, 0, K));
}

/// A fetch whose reads left without a byte ends, with its place, and not at its attempts' end.
#[tokio::test(start_paused = true)]
async fn a_fetch_nobody_waits_for_ends_and_gives_its_place_back() {
    let o = object(120, 16 * K);
    let data = pattern(16 * K as usize, 120);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::StallAfter(1)]);
    let rig = single(BrokerKind::Memory, &fake);
    let begun = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, K, 4096, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(rig.broker.flights_of(&o).len(), 1);
    begun.abort();
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(rig.broker.flights_of(&o).is_empty());
    assert_eq!(rig.engine.scheduler().snapshot().demand_in_flight, 0);
    let stats = rig.broker.stats();
    assert_eq!((stats.fetches_left, stats.source_failures), (1, 0));
    // The next read asks again.
    let got = read(&rig.broker, &o, K, 4096, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..K as usize + 4096]);
    assert_eq!(fake.requests().len(), 2);
}

/// What a backing asked ahead of its guest ends with the backing.
#[tokio::test(start_paused = true)]
async fn the_fetches_of_a_backing_that_is_gone_end() {
    let o = object(121, 16 * K);
    let data = pattern(16 * K as usize, 121);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.script(&[Step::StallAfter(5000)]);
    let rig = single(BrokerKind::Disk, &fake);
    let owner = beside(&rig, BrokerKind::Disk, &fake);
    let held = owner.clone();
    // The read has its bytes, and the rest of its run stays behind.
    let got = read(&owner, &o, 0, 4096, ReadKind::Guest).await.unwrap();
    assert_eq!(got, &data[..4096]);
    drop(owner);
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(rig.broker.flights_of(&o).len(), 1, "it is held still");
    drop(held);
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(rig.broker.flights_of(&o).is_empty());
}

/// A window that waits for its place keeps nothing of the budget from the windows that move bytes.
#[tokio::test(start_paused = true)]
async fn a_window_ahead_takes_its_budget_with_its_place() {
    let o = object(122, 8 << 20);
    let data = pattern(8 << 20, 122);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let mut engine = EngineSettings::default();
    engine.scheduler.background_budget = 1;
    engine.scheduler.startup_floor = 1;
    engine.scheduler.memory_fill_floor = 0;
    engine.scheduler.disk_fill_floor = 0;
    engine.scheduler.publish_floor = 0;
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Disk,
            ..BrokerSettings::default()
        },
        engine,
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    let scheduler = rig.engine.scheduler().clone();
    let held = scheduler
        .acquire(RequestClass::Startup, u64::MAX, false, false)
        .await;
    read_in_order(&rig, &o, &data, 0, 1 << 20).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(scheduler.snapshot().waiting[1], 1, "the window waits");
    let room = rig.engine.window_budget();
    assert_eq!(room.free(), room.capacity());
    drop(held);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fake.requests().last(), Some(&(1 << 20, 64 * K)));
    assert_eq!(room.free(), room.capacity());
}

/// A reader served from a window that is still on its way keeps the windows coming, though it never
/// waits on one.
#[tokio::test(start_paused = true)]
async fn a_held_read_of_a_window_ahead_asks_the_next() {
    let o = object(123, 8 << 20);
    let data = pattern(8 << 20, 123);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().frame_delay = Duration::from_millis(1);
    let rig = single(BrokerKind::Disk, &fake);
    read_in_order(&rig, &o, &data, 0, 1 << 20).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let before = rig.broker.stats();
    assert_eq!(fake.requests().last(), Some(&(1 << 20, 64 * K)));
    let mut buf = vec![0; 4096];
    for _ in 0..2 {
        let held = rig.broker.read_held(&o, 1 << 20, &mut buf, ReadKind::Guest);
        assert!(held.unwrap());
        assert_eq!(buf, &data[1 << 20..(1 << 20) + 4096]);
    }
    tokio::time::sleep(Duration::from_millis(10)).await;
    let after = rig.broker.stats();
    assert_eq!(after.readaheads_reached, before.readaheads_reached + 1);
    assert_eq!(after.readaheads, before.readaheads + 1);
    assert_eq!(fake.requests().last(), Some(&(2 << 20, 128 * K)));
}

/// A guest that joins a background run lends it no room of the guests' runs, and the run waits for
/// no other: it is not written.
#[tokio::test(start_paused = true)]
async fn a_background_run_a_guest_joined_takes_no_room_of_the_guests() {
    let o = object(124, 16 * K);
    let data = pattern(16 * K as usize, 124);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().frame_delay = Duration::from_millis(1);
    let rig = rig_with(
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        EngineSettings {
            background_write_behind: K,
            ..EngineSettings::default()
        },
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    let background = {
        let broker = rig.broker.clone();
        let kind = ReadKind::Startup { urgent: false };
        tokio::spawn(async move { read(&broker, &o, 0, 16 * K as usize, kind).await })
    };
    tokio::time::sleep(Duration::from_millis(3)).await;
    let got = read(&rig.broker, &o, K, 100, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(got, &data[K as usize..K as usize + 100]);
    assert_eq!(background.await.unwrap().unwrap(), &data[..]);
    settle(&rig.broker, &o).await;
    let stats = rig.broker.stats();
    assert_eq!((stats.flights, stats.cache_writes_skipped), (1, 1));
    assert!(!rig.broker.holds(&o, 0, 16 * K));
}

/// The times of an origin that answers after 100 ms, and hedges after 200 ms of silence.
fn slow_times() -> FirstByteTimes {
    let times = FirstByteTimes::new();
    for n in 0..100 {
        times.record(Duration::from_millis(if n % 10 == 9 { 200 } else { 100 }));
    }
    times
}

/// With no place for a race the quicker source is asked alone, and the other once that one was
/// silent for as long as a hedge waits.
#[tokio::test(start_paused = true)]
async fn a_read_with_no_place_for_a_race_asks_the_quicker_source_first() {
    let o = object(125, 64 * K);
    let data = pattern(64 * K as usize, 125);
    let mut origin = Fake::new(&[(o, &data)]);
    origin.times = Some(slow_times());
    let origin = Arc::new(origin);
    let (endpoint, peer) = peer_fake(o, &data, 1);
    let rig = peer_rig(o, &origin, &[(endpoint.clone(), Arc::clone(&peer))]);
    let record = rig.engine.providers().record(&endpoint.provider(), 1);
    let now = Instant::now();
    let served = record.start(K, now).unwrap();
    record.finish(served, ProviderOutcome::Served { granted: None }, now);
    let races = Arc::clone(&rig.engine.races);
    let all = u32::try_from(races.available_permits()).unwrap();
    let held = Arc::clone(&races).acquire_many_owned(all).await.unwrap();
    let ask = async |at: u64| {
        read(&rig.broker, &o, at * K, 100, ReadKind::Guest)
            .await
            .unwrap();
        settle(&rig.broker, &o).await;
        (origin.requests().len(), peer.requests().len())
    };
    assert_eq!(ask(0).await, (0, 1));
    assert_eq!(rig.broker.stats().races_held_back, 1);
    // A peer that stays silent is not waited for any longer than an origin would be.
    peer.script(&[Step::StallAfter(0)]);
    let asked = Instant::now();
    assert_eq!(ask(8).await, (1, 2));
    assert!(
        asked.elapsed() < Duration::from_millis(400),
        "{:?}",
        asked.elapsed()
    );
    // With a place again both are asked at once, and the place is given back.
    drop(held);
    assert_eq!(ask(16).await, (2, 3));
    assert_eq!(rig.broker.stats().races_held_back, 2);
    assert_eq!(races.available_permits(), all as usize);
}

/// A guest that needs two runs which wait in the background's queue lifts both at once.
#[tokio::test(start_paused = true)]
async fn a_guest_promotes_every_flight_it_waits_for_at_once() {
    let o = object(126, 32 * K);
    let data = pattern(32 * K as usize, 126);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    fake.behavior.lock().latency = Duration::from_millis(100);
    let rig = single(BrokerKind::Memory, &fake);
    let scheduler = rig.engine.scheduler().clone();
    let _held = scheduler
        .acquire(RequestClass::DiskFill, u64::MAX, false, false)
        .await;
    let _blocked = scheduler.guest_blocked();
    let fills: Vec<_> = [0, 8]
        .map(|at| {
            let broker = rig.broker.clone();
            tokio::spawn(
                async move { read(&broker, &o, at * K, 8 * K as usize, ReadKind::Fill).await },
            )
        })
        .into();
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(scheduler.snapshot().waiting[3], 2);
    let asked = Instant::now();
    let got = read(&rig.broker, &o, 4 * K, 8 * K as usize, ReadKind::Guest);
    assert_eq!(got.await.unwrap(), &data[4 * K as usize..12 * K as usize]);
    assert!(
        asked.elapsed() < Duration::from_millis(150),
        "{:?}",
        asked.elapsed()
    );
    for fill in fills {
        fill.await.unwrap().unwrap();
    }
}

/// Takes every place of `lane`, so that what it is given waits; the places go back with the
/// answer.
async fn occupy(lane: &BlockingLane) -> Vec<std::sync::mpsc::Sender<()>> {
    let held = (0..lane.permits())
        .map(|_| {
            let (hold, held) = std::sync::mpsc::channel::<()>();
            let lane = lane.clone();
            tokio::spawn(async move {
                let wait = move || {
                    let _ = held.recv();
                };
                lane.run(&Handle::current(), wait).await
            });
            hold
        })
        .collect();
    until(|| lane.free() == 0).await;
    held
}

/// A broker that read the first chunks of an object, whose run waits for the disk.
async fn being_written(o: ObjectRef, fake: &Arc<Fake>) -> (Rig, Vec<std::sync::mpsc::Sender<()>>) {
    let engine = EngineSettings {
        guest_cache_writes: 2,
        ..EngineSettings::default()
    };
    let rig = rig_with(
        BrokerSettings::default(),
        engine,
        vec![Arc::clone(fake) as Arc<dyn RemoteSource>],
        None,
        Vec::new(),
    );
    let held = occupy(&rig.engine.guest_writes).await;
    read(&rig.broker, &o, 0, 4 * K as usize, ReadKind::Guest)
        .await
        .unwrap();
    until(|| {
        let flights = rig.broker.flights_of(&o);
        flights.iter().any(|flight| flight.is_being_written())
    })
    .await;
    (rig, held)
}

/// While the write of a withdrawn run goes on nobody fetches its chunks beside it, a second
/// withdrawal waits for it too, and what it wrote is cleared.
#[tokio::test]
async fn a_withdrawn_run_stays_until_its_write_is_over_and_leaves_nothing() {
    let o = object(127, 16 * K);
    let data = pattern(16 * K as usize, 127);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (rig, held) = being_written(o, &fake).await;
    let asked = fake.requests().len();
    let withdrawals: Vec<_> = (0..2)
        .map(|_| {
            let broker = rig.broker.clone();
            tokio::spawn(async move { broker.withdraw(&o, 0, K).await })
        })
        .collect();
    let is_withdrawn = |broker: &RangeBroker| {
        let flights = broker.flights_of(&o);
        !flights.is_empty() && flights.iter().all(|flight| flight.is_withdrawn())
    };
    until(|| is_withdrawn(&rig.broker)).await;
    let reader = {
        let broker = rig.broker.clone();
        tokio::spawn(async move { read(&broker, &o, 0, 4 * K as usize, ReadKind::Guest).await })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    let is_over = withdrawals.iter().any(|one| one.is_finished()) || reader.is_finished();
    let asked_meanwhile = fake.requests().len() - asked;
    drop(held);
    assert!(!is_over, "the write goes on");
    assert_eq!(asked_meanwhile, 0);
    for one in withdrawals {
        one.await.unwrap().unwrap();
    }
    assert_eq!(reader.await.unwrap().unwrap(), &data[..4 * K as usize]);
    assert_eq!(fake.requests().len(), asked + 1);
}

/// A disk that takes no write holds a withdrawal back no longer than its deadline, and the write
/// clears what it wrote when it ends.
#[tokio::test]
async fn a_withdrawal_ends_at_its_deadline_and_its_run_is_cleared_all_the_same() {
    let o = object(128, 16 * K);
    let data = pattern(16 * K as usize, 128);
    let fake = Arc::new(Fake::new(&[(o, &data)]));
    let (rig, held) = being_written(o, &fake).await;
    let by = Instant::now() + Duration::from_millis(50);
    let withdrawn = rig.broker.let_go(&o, 0, K, by).await;
    drop(held);
    assert!(matches!(withdrawn, Err(ReadError::DeadlineExceeded { .. })));
    until(|| rig.broker.flights_of(&o).is_empty()).await;
    assert!(!rig.broker.holds(&o, 0, K));
}
