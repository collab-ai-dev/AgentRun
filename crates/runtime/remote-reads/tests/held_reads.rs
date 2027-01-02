#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a device's read costs where the host holds every byte of it: no request of a source, and
//! no memory of the allocator where the layer is compressed, whose blocks carry their checksums.
//! Of one stored whole, the cache checks each chunk against its record: a read lists the records.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_layer_codec::{ChainReader, LayerEncoder, OpenLayer, ReadScratch, ZFileEncoder};
use agentrun_remote_reads::{
    BoxFuture, BrokerConfig, BrokerObject, BrokerSettings, ChunkStore, Engine, EngineSettings,
    FetchRequest, ObjectRef, RangeBroker, ReadKind, RemoteSource, SourceBody, SourceFailure,
    SourceKind, SparseCache, SplitMix64,
};
use bytes::Bytes;

thread_local! {
    /// What this thread asked its allocator for. The broker's own threads are not counted.
    static ASKED: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call goes to the system allocator as it came.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|asked| asked.set(asked.get() + 1));
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn asked() -> u64 {
    ASKED.with(Cell::get)
}

/// A store of one object that counts its requests.
#[derive(Debug)]
struct Store(Bytes, AtomicU64);

struct Body(Option<Bytes>);

impl SourceBody for Body {
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>> {
        let bytes = self.0.take();
        Box::pin(async move { Ok(bytes) })
    }
}

impl RemoteSource for Store {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        self.1.fetch_add(1, Ordering::SeqCst);
        let start = request.offset as usize;
        let bytes = self.0.slice(start..start + request.length as usize);
        Box::pin(async move { Ok(Box::new(Body(Some(bytes))) as Box<dyn SourceBody>) })
    }
}

const SIZE: u64 = 16 << 20;
/// Where the layer has data; what is before it is a hole.
const DATA: u64 = 1 << 20;
const DATA_BYTES: usize = 4 << 20;

/// Bytes that a compressor makes smaller, each 4 KiB of them different.
fn data() -> Vec<u8> {
    let mut random = SplitMix64::new(7);
    (0..DATA_BYTES / 64)
        .flat_map(|_| [random.next_u64() as u8; 64])
        .collect()
}

fn layer(compressed: bool) -> Bytes {
    let mut encoder = LayerEncoder::new(Vec::new(), SIZE).unwrap();
    encoder.data(DATA, &data()).unwrap();
    let (whole, _) = encoder.finish().unwrap();
    if !compressed {
        return whole.into();
    }
    let mut encoder = ZFileEncoder::new(Vec::new(), 4096).unwrap();
    std::io::Write::write_all(&mut encoder, &whole).unwrap();
    encoder.finish().unwrap().0.into()
}

fn chain(broker: &RangeBroker, object: ObjectRef) -> ChainReader<BrokerObject> {
    let source = broker.byte_source(object, ReadKind::Guest);
    ChainReader::from_layers(SIZE, vec![OpenLayer::open(source).unwrap()]).unwrap()
}

#[test]
fn a_read_of_what_the_host_holds_asks_for_nothing_but_the_records_it_checks() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    for compressed in [false, true] {
        let file = layer(compressed);
        let name = ObjectName::Content(ObjectDigest::of_bytes(&file));
        let object = ObjectRef::new(name, file.len() as u64);
        let store = Arc::new(Store(file, AtomicU64::new(0)));
        let dir = tempfile::tempdir().unwrap();
        let config = BrokerConfig {
            settings: BrokerSettings::default(),
            complete: Vec::new(),
            cache: Some(Arc::new(SparseCache::new(dir.path())) as Arc<dyn ChunkStore>),
            sources: vec![Arc::clone(&store) as Arc<dyn RemoteSource>],
            peers: None,
        };
        let engine = Engine::new(EngineSettings::default());
        let broker = RangeBroker::new(engine, config, runtime.handle().clone()).unwrap();
        let reader = chain(&broker, object);
        let mut scratch = ReadScratch::new();

        // The whole extent once: from here on the host holds it, and the scratch is as large as a
        // read of this length makes it.
        let (expected, mut disk) = (data(), vec![0u8; DATA_BYTES]);
        for (at, buf) in disk.chunks_mut(128 << 10).enumerate() {
            let offset = DATA + (at * (128 << 10)) as u64;
            reader.read(offset, buf, &mut scratch).unwrap();
        }
        assert!(disk == expected);
        // Until a run is in the cache, which is written behind the answer, its bytes come from the
        // fetch that brought them: such a read lists the fetches that it meets.
        let by = Instant::now() + Duration::from_secs(20);
        while !broker.flights_of(&object).is_empty() {
            assert!(Instant::now() < by, "the cache is not written");
            std::thread::sleep(Duration::from_millis(5));
        }
        let requests = store.1.load(Ordering::SeqCst);

        // As a device's ring thread reads, which must not wait. A file system that cannot say
        // whether a read would wait has every such read made by a thread that may.
        let probe = dir.path().join("probe");
        std::fs::write(&probe, b"x").unwrap();
        let file = std::fs::File::open(&probe).unwrap();
        let can_tell = agentrun_remote_reads::refuses_waits(&file).unwrap();
        let mut buf = vec![0u8; 128 << 10];
        for (length, reads) in [(4usize << 10, 64u64), (128 << 10, 16)] {
            let buf = &mut buf[..length];
            let offsets = || (0..reads).map(|n| n * 37 * 4096 % (DATA_BYTES - length) as u64);
            // The first one of a length may make the scratch larger.
            for round in 0..2 {
                let before = asked();
                for at in offsets() {
                    let held = reader.read_held(DATA + at, buf, &mut scratch).unwrap();
                    assert!(held || !can_tell, "a held read declined at {at}");
                    let waits = asked();
                    if !held {
                        reader.read(DATA + at, buf, &mut scratch).unwrap();
                    }
                    assert!(*buf == expected[at as usize..][..length]);
                    // What a read that may wait takes is not the matter here.
                    ASKED.with(|asked| asked.set(waits));
                }
                let asked = asked() - before;
                println!("compressed {compressed}, {length} bytes, round {round}: {asked} times");
                // The records as the file has them, and as they are read.
                let lists = if compressed { 0 } else { 2 * reads };
                assert!(
                    round == 0 || asked <= lists,
                    "{asked} times in {reads} reads"
                );
            }
        }
        // A hole is zeroes, and costs nothing either.
        let before = asked();
        assert!(reader.read_held(0, &mut buf, &mut scratch).unwrap());
        assert_eq!(asked(), before);
        assert!(buf.iter().all(|byte| *byte == 0));
        assert_eq!(store.1.load(Ordering::SeqCst), requests);
    }
}
