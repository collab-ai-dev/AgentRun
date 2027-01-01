#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The broker in a multi-threaded process: layer readers on blocking threads read through its
//! byte source, the durable origin is read by the copy a root names, an object-storage origin by
//! name, and many readers meet every fault kind in real time.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_layer_codec::{ChainReader, LayerEncoder, OpenLayer, ReadScratch};
use agentrun_origin::{DirectoryOrigin, NoPermits, Origin, OriginClient, PhysicalCopy, Upload};
use agentrun_remote_reads::{
    BoxFuture, BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings,
    FetchRequest, ObjectRef, ObjectStorageAuth, ObjectStorageSource, OriginSource, RangeBroker,
    ReadError, ReadKind, RemoteSource, SourceBody, SourceFailure, SourceFault, SourceKind,
    SparseCache, SplitMix64,
};
use bytes::Bytes;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Copy, Debug)]
enum Step {
    Serve,
    Fail(SourceFault),
    StallAfter(usize),
    Slow(Duration),
}

#[derive(Debug)]
struct Fake {
    name: ObjectName,
    data: Bytes,
    script: Mutex<VecDeque<Step>>,
    requests: Mutex<Vec<(u64, u64)>>,
}

impl Fake {
    fn new(name: ObjectName, data: Bytes) -> Arc<Self> {
        Arc::new(Fake {
            name,
            data,
            script: Mutex::new(VecDeque::new()),
            requests: Mutex::new(Vec::new()),
        })
    }
}

struct Body {
    bytes: Bytes,
    at: usize,
    stall_after: Option<usize>,
}

impl SourceBody for Body {
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move {
            if self.at >= self.bytes.len() {
                return Ok(None);
            }
            if self.stall_after.is_some_and(|limit| self.at >= limit) {
                std::future::pending::<()>().await;
            }
            let mut end = (self.at + 16384).min(self.bytes.len());
            if let Some(limit) = self.stall_after {
                end = end.min(limit.max(self.at + 1));
            }
            let frame = self.bytes.slice(self.at..end);
            self.at = end;
            tokio::time::sleep(Duration::from_micros(100)).await;
            Ok(Some(frame))
        })
    }
}

impl RemoteSource for Fake {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            assert_eq!(request.object.name, self.name);
            self.requests.lock().push((request.offset, request.length));
            let step = self.script.lock().pop_front().unwrap_or(Step::Serve);
            let latency = match step {
                Step::Slow(latency) => latency,
                _ => Duration::from_millis(1),
            };
            tokio::time::sleep(latency).await;
            let stall_after = match step {
                Step::Fail(fault) => return Err(SourceFailure::new(fault, "injected")),
                Step::StallAfter(n) => Some(n),
                Step::Serve | Step::Slow(_) => None,
            };
            let start = request.offset as usize;
            let end = start + request.length as usize;
            Ok(Box::new(Body {
                bytes: self.data.slice(start..end),
                at: 0,
                stall_after,
            }) as Box<dyn SourceBody>)
        })
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap()
}

fn broker(
    runtime: &tokio::runtime::Runtime,
    settings: BrokerSettings,
    sources: Vec<Arc<dyn RemoteSource>>,
    cache_dir: &std::path::Path,
) -> RangeBroker {
    let cache = Arc::new(SparseCache::new(cache_dir));
    RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings,
            complete: Vec::new(),
            cache: Some(cache as Arc<dyn ChunkStore>),
            sources,
            peers: None,
        },
        runtime.handle().clone(),
    )
    .unwrap()
}

fn pattern(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = SplitMix64::new(seed);
    (0..len).map(|_| rng.next_u64() as u8).collect()
}

#[test]
fn a_layer_reads_through_the_broker_from_blocking_threads() {
    let runtime = runtime();
    // A layer of a 64 MiB disk with data and zero extents.
    let virtual_size = 64u64 << 20;
    let mut encoder = LayerEncoder::new(Vec::new(), virtual_size).unwrap();
    let first = pattern(3 << 20, 1);
    let second = pattern(1 << 20, 2);
    encoder.data(1 << 20, &first).unwrap();
    encoder.zero(8 << 20, 4 << 20).unwrap();
    encoder.data(40 << 20, &second).unwrap();
    let (file, _) = encoder.finish().unwrap();
    let file = Bytes::from(file);
    let name = ObjectName::Content(ObjectDigest::of_bytes(&file));
    let object = ObjectRef::new(name, file.len() as u64);
    let fake = Fake::new(name, file.clone());
    let dir = tempfile::tempdir().unwrap();
    let broker = broker(
        &runtime,
        BrokerSettings::default(),
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        dir.path(),
    );
    // The expected disk, read from the file's bytes directly.
    let local =
        ChainReader::from_layers(virtual_size, vec![OpenLayer::open(file.to_vec()).unwrap()])
            .unwrap();
    let threads: Vec<_> = (0..8u64)
        .map(|t| {
            let broker = broker.clone();
            let local_file = file.to_vec();
            std::thread::spawn(move || {
                let source = broker.byte_source(object, ReadKind::Guest);
                let layer = OpenLayer::open(source).unwrap();
                let reader = ChainReader::from_layers(virtual_size, vec![layer]).unwrap();
                let expected = ChainReader::from_layers(
                    virtual_size,
                    vec![OpenLayer::open(local_file).unwrap()],
                )
                .unwrap();
                let mut rng = SplitMix64::new(100 + t);
                let mut scratch = ReadScratch::new();
                let mut expected_scratch = ReadScratch::new();
                for _ in 0..40 {
                    let len = 512 * (1 + rng.below(64)) as usize;
                    let offset = 512 * rng.below((virtual_size - len as u64) / 512);
                    let mut got = vec![0u8; len];
                    reader.read(offset, &mut got, &mut scratch).unwrap();
                    let mut want = vec![0u8; len];
                    expected
                        .read(offset, &mut want, &mut expected_scratch)
                        .unwrap();
                    assert_eq!(got, want, "thread {t} at {offset}+{len}");
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    let mut scratch = ReadScratch::new();
    let mut head = vec![0u8; 4096];
    local.read(1 << 20, &mut head, &mut scratch).unwrap();
    assert_eq!(&head[..], &first[..4096]);
    // Every chunk crossed at most once.
    let mut covered = vec![0u8; object.chunks() as usize];
    for (offset, len) in fake.requests.lock().iter() {
        for c in offset / 16384..(offset + len).div_ceil(16384) {
            covered[c as usize] += 1;
        }
    }
    assert!(covered.iter().all(|&n| n <= 1));
}

#[test]
fn a_blocking_read_from_a_blocking_lane_of_a_runtime_is_served() {
    let runtime = runtime();
    let name = ObjectName::Content(ObjectDigest::from_bytes([1; 32]));
    let bytes = pattern(100_000, 3);
    let fake = Fake::new(name, Bytes::from(bytes.clone()));
    let dir = tempfile::tempdir().unwrap();
    let broker = Arc::new(broker(
        &runtime,
        BrokerSettings::default(),
        vec![fake as Arc<dyn RemoteSource>],
        dir.path(),
    ));
    let object = ObjectRef::new(name, 100_000);
    let lane = Arc::clone(&broker);
    let read = runtime
        .block_on(runtime.spawn_blocking(move || {
            let mut buf = vec![0u8; 50_000];
            lane.read_blocking(&object, 1_000, &mut buf, ReadKind::Guest)
                .map(|()| buf)
        }))
        .unwrap()
        .unwrap();
    assert_eq!(read, bytes[1_000..51_000]);
    // A current-thread runtime's own thread is refused: no task runs while it waits.
    let current = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = current.block_on(async {
        let mut buf = [0u8; 10];
        broker.read_blocking(&object, 60_000, &mut buf, ReadKind::Guest)
    });
    assert!(
        matches!(error, Err(ReadError::OnRuntimeThread { .. })),
        "{error:?}"
    );
}

#[test]
fn a_blocking_read_on_a_runtime_thread_is_refused() {
    let runtime = runtime();
    let name = ObjectName::Content(ObjectDigest::from_bytes([1; 32]));
    let fake = Fake::new(name, Bytes::from(pattern(100_000, 3)));
    let dir = tempfile::tempdir().unwrap();
    let broker = broker(
        &runtime,
        BrokerSettings::default(),
        vec![fake as Arc<dyn RemoteSource>],
        dir.path(),
    );
    let object = ObjectRef::new(name, 100_000);
    let current = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = current.block_on(async {
        let mut buf = [0u8; 10];
        broker.read_blocking(&object, 0, &mut buf, ReadKind::Guest)
    });
    assert!(matches!(error, Err(ReadError::OnRuntimeThread { .. })));
    // Off the runtime it reads.
    let mut buf = [0u8; 10];
    broker
        .read_blocking(&object, 0, &mut buf, ReadKind::Guest)
        .unwrap();
}

#[test]
fn the_durable_origin_is_read_by_the_copy_its_root_names() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let origin =
        Origin::Directory(DirectoryOrigin::new("drill", &dir.path().join("origin")).unwrap());
    let data = Bytes::from(pattern(200_000, 4));
    let name = ObjectName::Content(ObjectDigest::of_bytes(&data));
    let copy = PhysicalCopy::mint(name);
    runtime
        .block_on(
            Upload {
                origin: &origin,
                copy,
                size: data.len() as u64,
                resume: None,
                minted: true,
            }
            .send(Arc::new(data.clone()), Arc::new(NoPermits)),
        )
        .unwrap();
    let broker = broker(
        &runtime,
        BrokerSettings::default(),
        vec![Arc::new(OriginSource::new(origin)) as Arc<dyn RemoteSource>],
        &dir.path().join("cache"),
    );
    let object = ObjectRef::new(name, data.len() as u64).with_copy(copy.copy);
    let mut buf = vec![0u8; 50_000];
    broker
        .read_blocking(&object, 123_456, &mut buf[..50_000], ReadKind::Guest)
        .unwrap();
    assert_eq!(&buf[..], &data[123_456..173_456]);
    // With no known copy, the origin cannot be read: the read fails as unavailable.
    let unknown = ObjectRef::new(name, data.len() as u64);
    let error = broker
        .read_blocking(&unknown, 0, &mut buf[..10], ReadKind::Guest)
        .unwrap_err();
    assert!(error.to_string().contains("no known copy"), "{error}");
}

#[test]
fn an_object_storage_origin_is_read_by_name_with_its_authorization_file() {
    let runtime = runtime();
    let data = Bytes::from(pattern(70_000, 5));
    let name = ObjectName::Content(ObjectDigest::of_bytes(&data));
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let addr = runtime.block_on({
        let data = data.clone();
        let seen = Arc::clone(&seen);
        async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                loop {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let data = data.clone();
                    let seen = Arc::clone(&seen);
                    tokio::spawn(async move {
                        let mut head = Vec::new();
                        let mut byte = [0u8; 1];
                        while !head.ends_with(b"\r\n\r\n") {
                            if stream.read(&mut byte).await.unwrap_or(0) == 0 {
                                return;
                            }
                            head.push(byte[0]);
                        }
                        let text = String::from_utf8_lossy(&head).into_owned();
                        seen.lock().push(text.clone());
                        let range = text
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_owned))
                            .unwrap();
                        let (a, b) = range.trim().split_once('-').unwrap();
                        let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
                        let body = &data[a..=b];
                        let response = format!(
                            "HTTP/1.1 206 Partial\r\ncontent-range: bytes {a}-{b}/{}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                            data.len(),
                            body.len()
                        );
                        stream.write_all(response.as_bytes()).await.unwrap();
                        stream.write_all(body).await.unwrap();
                    });
                }
            });
            addr
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let auth_path = dir.path().join("authorization");
    std::fs::write(&auth_path, "  Bearer from-file\n").unwrap();
    let client = runtime
        .block_on(async { OriginClient::plain(Default::default()) })
        .unwrap();
    let source = ObjectStorageSource::new(
        client,
        &format!("http://{addr}/base/"),
        "pre/",
        ObjectStorageAuth::AuthorizationFile(auth_path.clone()),
    );
    let object = ObjectRef::new(name, data.len() as u64);
    assert_eq!(
        source.url_of(&object),
        format!(
            "http://{addr}/base/pre/{}",
            name.to_string().replace(':', "%3A")
        )
    );
    let broker = broker(
        &runtime,
        BrokerSettings {
            kind: BrokerKind::Memory,
            ..BrokerSettings::default()
        },
        vec![Arc::new(source) as Arc<dyn RemoteSource>],
        &dir.path().join("cache"),
    );
    let mut buf = vec![0u8; 1000];
    broker
        .read_blocking(&object, 20_000, &mut buf, ReadKind::Guest)
        .unwrap();
    assert_eq!(&buf[..], &data[20_000..21_000]);
    let request = seen.lock()[0].clone();
    assert!(request.contains("/base/pre/sha256%3A"), "{request}");
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: bearer from-file"),
        "{request}"
    );
    // A file that cannot be read refuses the request: the source is not ready.
    std::fs::remove_file(&auth_path).unwrap();
    let other = ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([7; 32])), 10);
    let error = runtime.block_on(async {
        let mut buf = [0u8; 10];
        tokio::time::timeout(
            Duration::from_millis(500),
            broker.read(&other, 0, &mut buf, ReadKind::Guest),
        )
        .await
    });
    assert!(
        error.is_err(),
        "a pending credential keeps retrying within the deadline"
    );
}

#[test]
fn many_threads_and_tasks_under_every_fault_kind_answer_their_bytes() {
    let runtime = runtime();
    let size = 3 << 20;
    let data = Bytes::from(pattern(size, 6));
    let name = ObjectName::Content(ObjectDigest::of_bytes(&data));
    let object = ObjectRef::new(name, size as u64);
    let fake = Fake::new(name, data.clone());
    let mut rng = SplitMix64::new(99);
    {
        let mut script = fake.script.lock();
        for _ in 0..2000 {
            script.push_back(match rng.below(12) {
                0 => Step::Fail(SourceFault::NotNow),
                1 => Step::Fail(SourceFault::NotReady),
                2 => Step::StallAfter(rng.below(40_000) as usize),
                3 => Step::Slow(Duration::from_millis(rng.below(150))),
                _ => Step::Serve,
            });
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let broker = broker(
        &runtime,
        BrokerSettings {
            attempt_timeout: Duration::from_millis(250),
            first_backoff: Duration::from_millis(1),
            max_backoff: Duration::from_millis(20),
            ..BrokerSettings::default()
        },
        vec![Arc::clone(&fake) as Arc<dyn RemoteSource>],
        dir.path(),
    );
    let mut threads = Vec::new();
    for t in 0..8u64 {
        let broker = broker.clone();
        let data = data.clone();
        threads.push(std::thread::spawn(move || {
            let mut rng = SplitMix64::new(1000 + t);
            for i in 0..30 {
                let len = 1 + rng.below(100_000) as usize;
                let offset = rng.below((size - len) as u64);
                let mut buf = vec![0u8; len];
                let kind = if i % 3 == 0 {
                    ReadKind::Fill
                } else {
                    ReadKind::Guest
                };
                broker
                    .read_blocking(&object, offset, &mut buf, kind)
                    .unwrap_or_else(|e| panic!("thread {t} read {i}: {e:?}"));
                assert_eq!(&buf[..], &data[offset as usize..offset as usize + len]);
            }
        }));
    }
    let tasks: Vec<_> = (0..64u64)
        .map(|t| {
            let broker = broker.clone();
            let data = data.clone();
            runtime.spawn(async move {
                let mut rng = SplitMix64::new(5000 + t);
                for i in 0..4 {
                    let len = 1 + rng.below(50_000) as usize;
                    let offset = rng.below((size - len) as u64);
                    let mut buf = vec![0u8; len];
                    broker
                        .read(&object, offset, &mut buf, ReadKind::Guest)
                        .await
                        .unwrap_or_else(|e| panic!("task {t} read {i}: {e:?}"));
                    assert_eq!(&buf[..], &data[offset as usize..offset as usize + len]);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    runtime.block_on(async {
        for task in tasks {
            task.await.unwrap();
        }
        // Every place and every room is given back once the flights settle.
        for _ in 0..500 {
            if broker.flights_of(&object).is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    });
    assert!(broker.flights_of(&object).is_empty());
    let snapshot = broker.engine().scheduler().snapshot();
    assert_eq!(snapshot.demand_in_flight + snapshot.demand_outside, 0);
    assert_eq!(snapshot.in_flight, [0; 4]);
    assert_eq!(snapshot.blocked_guests, 0);
    let engine = broker.engine();
    assert_eq!(
        engine.window_budget().free(),
        engine.window_budget().capacity()
    );
    assert_eq!(engine.guest_room().free(), engine.guest_room().capacity());
}
