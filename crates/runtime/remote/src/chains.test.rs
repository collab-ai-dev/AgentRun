use std::sync::Arc;

use agentrun_layer_codec::{ByteSource, ReadScratch};
use agentrun_pager::PageSource;
use agentrun_remote_reads::{CompleteDirectory, Naming, ObjectRef};

use super::{open_disk, open_disk_kept, open_memory, read_whole};
use crate::flatten::LocalObject;
use crate::indexes::ChainIndexes;
use crate::testkit::memory_chain;

#[test]
fn a_memory_chain_opens_with_its_bitmaps_and_readers() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(dir.path());
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    let opened = open_memory(&chain.text, |object| {
        LocalObject::over(Arc::clone(&dirs), object)
    })
    .unwrap();
    assert_eq!(opened.chain.pages(), 16);
    assert_eq!(opened.readers.len(), 2);
    assert!(opened.readers.iter().all(|(_, source)| source.is_some()));
    assert_eq!(opened.chain.resolve(0), PageSource::Zero { generation: 0 });
    assert!(matches!(
        opened.chain.resolve(1),
        PageSource::Data { generation: 1, .. }
    ));
    assert_eq!(opened.chain.resolve(5), PageSource::Zero { generation: 1 });
    let (_, data) = &opened.readers[0];
    let source = data.as_ref().unwrap();
    assert_eq!(read_whole(source).unwrap().len() as u64, source.len());
}

#[test]
fn a_chain_whose_objects_are_absent_or_whose_document_is_broken_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    assert!(open_memory(&chain.text, |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
    assert!(open_memory("{}", |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
    assert!(
        open_disk("{}", &ChainIndexes::default(), |o| LocalObject::over(
            Arc::clone(&dirs),
            o
        ))
        .is_err()
    );
}

#[test]
fn a_chain_of_layers_stored_whole_keeps_no_block_and_reads_the_same() {
    let cache = Arc::new(crate::decoded::DecodedCache::new(8 << 20));
    let blocks: Arc<dyn agentrun_layer_codec::DecodedBlocks> = Arc::clone(&cache) as _;
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    let held: std::collections::HashMap<_, _> = objects.into_iter().collect();
    let reads = Arc::new(parking_lot::Mutex::new(0usize));
    let source = |object: ObjectRef| Counting {
        bytes: held.get(&object.name).cloned().unwrap_or_default(),
        reads: Arc::clone(&reads),
    };
    let indexes = ChainIndexes::default();
    let (_, plain, _) = open_disk(&text, &indexes, source).unwrap();
    let (_, kept, _) = open_disk_kept(&text, Some(&blocks), &indexes, source).unwrap();
    let mut scratch = ReadScratch::new();
    let size = 256 << 10;
    let mut one = vec![0u8; size];
    let mut two = vec![0u8; size];
    plain.read(0, &mut one, &mut scratch).unwrap();
    kept.read(0, &mut two, &mut scratch).unwrap();
    assert_eq!(one, two);
    // A layer stored whole is read in place: nothing is decoded, so nothing is kept.
    let report = cache.report();
    assert_eq!(report.blocks, 0);
    assert_eq!(report.held_bytes, 0);
    // Its bytes are held by the source itself, so such a chain reads on the ring path.
    let mut held_read = vec![0u8; size];
    assert!(kept.holds(0, size as u64));
    assert!(kept.read_held(0, &mut held_read, &mut scratch).unwrap());
    assert_eq!(held_read, one);
}

/// An object in memory that counts the reads of its bytes.
struct Counting {
    bytes: Vec<u8>,
    reads: std::sync::Arc<parking_lot::Mutex<usize>>,
}

impl ByteSource for Counting {
    type Error = agentrun_layer_codec::SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        *self.reads.lock() += 1;
        self.bytes.as_slice().read_exact_at(offset, buf)
    }

    /// Its bytes are in memory, as a complete local object's are.
    fn holds(&self, _offset: u64, _length: u64) -> bool {
        true
    }
}

/// An object in memory that logs each read of its bytes with its name.
struct Logged {
    name: agentrun_artifact_format::ObjectName,
    bytes: Vec<u8>,
    log: std::sync::Arc<parking_lot::Mutex<Vec<(agentrun_artifact_format::ObjectName, u64, u64)>>>,
}

impl ByteSource for Logged {
    type Error = agentrun_layer_codec::SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        self.log.lock().push((self.name, offset, buf.len() as u64));
        self.bytes.as_slice().read_exact_at(offset, buf)
    }
}

/// A disk chain whose bootstrap declares every extent its open reads, carried inline or not.
fn bootstrapped_chain(
    inline: bool,
) -> (
    String,
    std::collections::HashMap<agentrun_artifact_format::ObjectName, Vec<u8>>,
) {
    let (text, objects) = crate::testkit::disk_chain(4 << 20, &[]);
    with_bootstrap(&text, objects, inline)
}

/// The chain `text` over `objects` with a bootstrap that declares every extent its open reads,
/// carried inline or not.
fn with_bootstrap(
    text: &str,
    objects: Vec<(agentrun_artifact_format::ObjectName, Vec<u8>)>,
    inline: bool,
) -> (
    String,
    std::collections::HashMap<agentrun_artifact_format::ObjectName, Vec<u8>>,
) {
    let held: std::collections::HashMap<_, _> = objects.into_iter().collect();
    let log = Arc::new(parking_lot::Mutex::new(Vec::new()));
    open_disk(text, &ChainIndexes::default(), |object: ObjectRef| Logged {
        name: object.name,
        bytes: held.get(&object.name).cloned().unwrap_or_default(),
        log: Arc::clone(&log),
    })
    .unwrap();
    let mut document = agentrun_artifact_format::DiskChainDocument::decode(text.as_bytes())
        .unwrap()
        .document()
        .clone();
    document.bootstrap = log
        .lock()
        .iter()
        .map(
            |(name, offset, length)| agentrun_artifact_format::BootstrapExtent {
                object: *name,
                extent: agentrun_artifact_format::Extent {
                    offset: *offset,
                    length: *length,
                },
                bytes: inline
                    .then(|| held[name][*offset as usize..(*offset + *length) as usize].to_vec()),
            },
        )
        .collect();
    let frozen = document.freeze().unwrap();
    (String::from_utf8(frozen.bytes().to_vec()).unwrap(), held)
}

#[test]
fn a_disk_chain_opens_over_its_bootstrap_read_in_one_ask_and_reads_its_sources_after() {
    for inline in [false, true] {
        let (text, held) = bootstrapped_chain(inline);
        let log = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let asks = parking_lot::Mutex::new(Vec::new());
        let (document, reader, _room) = super::open_disk_kept_with(
            &text,
            None,
            None,
            &ChainIndexes::default(),
            |wanted| {
                asks.lock().push(wanted.len());
                Ok(wanted
                    .iter()
                    .map(|(object, offset, length)| {
                        held[&object.name][*offset as usize..*offset as usize + *length].to_vec()
                    })
                    .collect())
            },
            |object: ObjectRef| Logged {
                name: object.name,
                bytes: held.get(&object.name).cloned().unwrap_or_default(),
                log: Arc::clone(&log),
            },
        )
        .unwrap();
        let declared = document.bootstrap.len();
        assert_eq!(
            *asks.lock(),
            vec![if inline { 0 } else { declared }],
            "one ask, of every extent not carried inline"
        );
        assert!(log.lock().is_empty(), "the open read no source");
        // Its reads after go to the sources: the bootstrap was let go.
        let mut scratch = ReadScratch::new();
        let mut buf = vec![0u8; 4096];
        reader.read(0, &mut buf, &mut scratch).unwrap();
        assert!(!log.lock().is_empty());
    }
}

/// A disk in memory that a chain's layers lie on.
#[derive(Debug)]
struct HeldDisk(Vec<u8>);

impl agentrun_layer_codec::HeldDisk for HeldDisk {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(
        &self,
        offset: u64,
        buf: &mut [u8],
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        (self.0.as_slice())
            .read_exact_at(offset, buf)
            .map_err(agentrun_error::BoxError::new)
    }

    fn read_now(
        &self,
        offset: u64,
        buf: &mut [u8],
    ) -> std::result::Result<bool, agentrun_error::BoxError> {
        self.read_at(offset, buf).map(|()| true)
    }
}

#[test]
fn a_disk_chain_over_its_lowest_layers_asks_nothing_of_them() {
    const SIZE: usize = 4 << 20;
    let (plain, objects) = crate::testkit::disk_chain(SIZE as u64, &[]);
    let lowest = objects[0].0;
    let (text, held) = with_bootstrap(&plain, objects, false);
    let asked = parking_lot::Mutex::new(Vec::new());
    let open = |lowest| {
        asked.lock().clear();
        super::open_disk_kept_with(
            &text,
            lowest,
            None,
            &ChainIndexes::default(),
            |wanted| {
                asked.lock().extend(wanted.iter().map(|one| one.0.name));
                Ok(wanted
                    .iter()
                    .map(|(object, offset, length)| {
                        held[&object.name][*offset as usize..*offset as usize + *length].to_vec()
                    })
                    .collect())
            },
            |object: ObjectRef| {
                asked.lock().push(object.name);
                held[&object.name].clone()
            },
        )
        .unwrap()
    };
    let read = |reader: &agentrun_layer_codec::ChainReader<_>| {
        let mut disk = vec![0xffu8; SIZE];
        (reader.read(0, &mut disk, &mut ReadScratch::new())).unwrap();
        disk
    };
    let (document, whole, _room) = open(None);
    assert_eq!(document.lowers.len(), 2);
    assert!(asked.lock().contains(&lowest));
    let expected = read(&whole);

    let mut below = vec![0u8; SIZE];
    below[..64 << 10].fill(0x11);
    below[1 << 20..(1 << 20) + (64 << 10)].fill(0x22);
    let on = |bytes: Vec<u8>, layers| {
        Some(super::LowestLayers {
            disk: Arc::new(HeldDisk(bytes)),
            layers,
        })
    };
    let (document, over, _room) = open(on(below.clone(), 1));
    assert_eq!(document.lowers.len(), 1);
    assert!(!asked.lock().is_empty() && !asked.lock().contains(&lowest));
    assert!(read(&over) == expected);

    // The whole chain is one image: nothing is asked at all.
    let (document, over, _room) = open(on(expected.clone(), 2));
    assert!(document.lowers.is_empty() && document.bootstrap.is_empty());
    assert!(asked.lock().is_empty());
    assert!(read(&over) == expected);

    // What is not the disk of its lowest layers is left aside.
    let short = below[..SIZE - 4096].to_vec();
    for unfit in [on(short, 1), on(below.clone(), 0), on(below, 3)] {
        let (document, whole, _room) = open(unfit);
        assert_eq!(document.lowers.len(), 2);
        assert!(read(&whole) == expected);
    }
}

#[test]
fn a_memory_chain_reads_its_bitmaps_and_indexes_in_one_ask() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(dir.path());
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    let asks = parking_lot::Mutex::new(Vec::new());
    let opened = super::open_memory_with(
        &chain.text,
        None,
        |objects| {
            asks.lock().push(objects.len());
            objects
                .iter()
                .map(|object| read_whole(&LocalObject::over(Arc::clone(&dirs), *object)))
                .collect()
        },
        |object| object,
        |object| LocalObject::over(Arc::clone(&dirs), object),
    )
    .unwrap();
    // Two generations: each an owned and a zero bitmap, and no frame index.
    assert_eq!(*asks.lock(), vec![4]);
    assert_eq!(opened.chain.pages(), 16);
    // An answer short of an object is refused.
    let short = super::open_memory_with(
        &chain.text,
        None,
        |objects| Ok(objects.iter().map(|_| Vec::new()).collect()),
        |object| object,
        |object| LocalObject::over(Arc::clone(&dirs), object),
    );
    assert!(short.is_err());
}

#[test]
fn a_chain_s_data_objects_are_named_under_their_granted_copy() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(dir.path());
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    // The base's data is granted a copy; the top's is not.
    let copies = vec![(chain.data[0], crate::testkit::copy())];
    let made = parking_lot::Mutex::new(Vec::new());
    let opened = super::open_memory_with(
        &chain.text,
        None,
        |objects| {
            objects
                .iter()
                .map(|object| read_whole(&LocalObject::over(Arc::clone(&dirs), *object)))
                .collect()
        },
        |object| crate::driver::granted(object, &copies),
        |object| {
            made.lock().push(object);
            LocalObject::over(Arc::clone(&dirs), object)
        },
    )
    .unwrap();
    let named: Vec<ObjectRef> = opened
        .readers
        .iter()
        .map(|(fetch, _)| *fetch.object().unwrap())
        .collect();
    assert_eq!(named[0].name, chain.data[0]);
    assert_eq!(named[0].copy, Some(crate::testkit::copy()));
    assert_eq!(named[1].name, chain.data[1]);
    assert_eq!(
        named[1].copy, None,
        "an object no grant names keeps no copy"
    );
    assert_eq!(
        *made.lock(),
        named,
        "each source is made of the object as it was named"
    );
}

/// An origin that answers only while its gate is open.
#[derive(Debug)]
struct Gated {
    inner: Arc<crate::testkit::MemorySource>,
    open: tokio::sync::watch::Receiver<bool>,
}

impl agentrun_remote_reads::RemoteSource for Gated {
    fn kind(&self) -> agentrun_remote_reads::SourceKind {
        agentrun_remote_reads::SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: agentrun_remote_reads::FetchRequest,
    ) -> agentrun_remote_reads::BoxFuture<
        '_,
        std::result::Result<
            Box<dyn agentrun_remote_reads::SourceBody>,
            agentrun_remote_reads::SourceFailure,
        >,
    > {
        let mut open = self.open.clone();
        Box::pin(async move {
            let _ = open.wait_for(|open| *open).await;
            agentrun_remote_reads::RemoteSource::fetch(self.inner.as_ref(), request).await
        })
    }
}

#[test]
fn a_chain_read_that_waits_holds_no_pool_thread() {
    use agentrun_remote_reads::{
        BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings, RangeBroker,
        ReadKind, RemoteSource, SparseCache,
    };
    use agentrun_ublk::{BlockBacking, Detached, Handed};

    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    // The device reads' runtime: one worker, which a read that blocked would take whole.
    let reads = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    // A base of 4 MiB of data whose every 4 KiB block names itself: the reads below lie far
    // from the layer file's head and index, which the chain's open reads.
    let mut data = vec![0u8; 4 << 20];
    for (index, block) in data.chunks_mut(4096).enumerate() {
        block.fill((index % 251) as u8 + 1);
    }
    let mut lower = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    lower.data(0, &data).unwrap();
    let lower = lower.finish().unwrap().0;
    let (text, objects) = crate::testkit::disk_chain_of(8 << 20, vec![lower], &[]);
    let object = ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
    let (gate, gated) = tokio::sync::watch::channel(true);
    let origin = Arc::new(Gated {
        inner: crate::testkit::MemorySource::with(objects),
        open: gated,
    });
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let broker = {
        let _entered = serving.enter();
        RangeBroker::new(
            Engine::new(EngineSettings::default()),
            BrokerConfig {
                // No read-ahead: the open's reads hold the layer's head and index alone.
                settings: BrokerSettings {
                    kind: BrokerKind::Disk,
                    readahead: false,
                    ..BrokerSettings::default()
                },
                complete: Vec::new(),
                cache: Some(cache),
                sources: vec![origin as Arc<dyn RemoteSource>],
                peers: None,
            },
            serving.handle().clone(),
        )
        .unwrap()
    };
    let (_, reader, room) = super::open_disk_kept_with(
        &text,
        None,
        None,
        &ChainIndexes::default(),
        |wanted| crate::driver::read_granted_at_once(&broker, &[], wanted),
        |object| broker.byte_source(object, ReadKind::Guest),
    )
    .unwrap();
    // From here the origin answers nothing until the gate opens.
    gate.send(false).unwrap();
    let backing = super::ChainBacking::waiting(
        reader,
        room,
        super::WaitingReads {
            broker: broker.clone(),
            objects: vec![object],
            runtime: reads.handle().clone(),
            rooms: crate::rooms::ReadRooms::default(),
            blocking: serving.handle().clone(),
            kind: crate::metrics::WaitingKind::Disk,
        },
    );
    let (answered, answers) = std::sync::mpsc::channel();
    for index in 0..100u64 {
        let offset = (2 << 20) + index * 4096;
        let answered = answered.clone();
        let done = Detached::new(move |buf, read| {
            let _ = answered.send((offset, buf, read.is_ok()));
        });
        assert!(
            matches!(backing.read_detached(offset, 4096, done), Handed::Started),
            "a read that lacks its bytes is started at {offset}"
        );
    }
    // The device reads' one worker still runs a task: no read holds it.
    let (probed, probe) = std::sync::mpsc::channel();
    reads.spawn(async move {
        let _ = probed.send(());
    });
    probe
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the worker runs a task while 100 reads wait");
    assert!(
        answers.try_recv().is_err(),
        "no read is answered while the origin answers nothing"
    );
    gate.send(true).unwrap();
    for _ in 0..100 {
        let (offset, buf, read) = answers
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("every read is answered once the gate opens");
        assert!(read, "the read at {offset} failed");
        let at = offset as usize;
        assert!(buf == data[at..at + 4096], "the read at {offset}");
    }
}

/// A sparse cache whose run writes wait while its gate is shut: a write-behind that lags.
#[derive(Debug)]
struct Lagging {
    inner: Arc<agentrun_remote_reads::SparseCache>,
    shut: parking_lot::Mutex<bool>,
    opened: parking_lot::Condvar,
}

impl Lagging {
    fn shut(&self, shut: bool) {
        *self.shut.lock() = shut;
        self.opened.notify_all();
    }
}

impl agentrun_remote_reads::ChunkStore for Lagging {
    fn records(
        &self,
        object: &ObjectRef,
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        self.inner.records(object, range)
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.inner.read(object, offset, buf)
    }

    fn write_run(
        &self,
        object: &ObjectRef,
        first: u64,
        run: &[bytes::Bytes],
    ) -> std::io::Result<()> {
        let mut shut = self.shut.lock();
        while *shut {
            self.opened.wait(&mut shut);
        }
        drop(shut);
        self.inner.write_run(object, first, run)
    }

    fn clear(&self, object: &ObjectRef, range: std::ops::Range<u64>) -> std::io::Result<()> {
        self.inner.clear(object, range)
    }

    fn known_present(&self, object: &ObjectRef, range: std::ops::Range<u64>) -> bool {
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
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        self.inner.records_now(object, range)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.inner.read_now(object, offset, buf)
    }

    fn copy_whole(
        &self,
        object: &ObjectRef,
        to: &std::fs::File,
    ) -> std::io::Result<agentrun_remote_reads::WholeCopy> {
        self.inner.copy_whole(object, to)
    }

    fn hold(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.hold(name);
    }

    fn let_go(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.let_go(name);
    }
}

/// A layer's object read through its broker, counting the reads that may block.
struct Blocking<S> {
    inner: S,
    reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl<S: ByteSource> ByteSource for Blocking<S> {
    type Error = S::Error;

    fn len(&self) -> u64 {
        self.inner.len()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        self.inner.holds(offset, length)
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, Self::Error> {
        self.inner.read_held(offset, buf)
    }

    fn withdraw(&self, offset: u64, length: u64) -> std::result::Result<(), Self::Error> {
        self.inner.withdraw(offset, length)
    }

    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> std::result::Result<bool, Self::Error> {
        self.inner.read_again(offset, buf, check)
    }
}

/// A disk of 8 MiB over one layer, whose object is in no cache yet, read as a guest's device reads it.
struct Waited {
    broker: agentrun_remote_reads::RangeBroker,
    backing:
        super::ChainBacking<super::Bootstrapped<Blocking<agentrun_remote_reads::BrokerObject>>>,
    origin: Arc<crate::testkit::MemorySource>,
    /// The reads that may block.
    blocking: Arc<std::sync::atomic::AtomicUsize>,
    _runtimes: [tokio::runtime::Runtime; 2],
}

impl Waited {
    /// Over `layer`, with room for `behind` bytes of runs that are written behind their answers.
    fn new(
        layer: Vec<u8>,
        cache: Arc<dyn agentrun_remote_reads::ChunkStore>,
        behind: u64,
    ) -> Waited {
        use agentrun_remote_reads::{
            BrokerConfig, BrokerKind, BrokerSettings, Engine, EngineSettings, RangeBroker,
            ReadKind, RemoteSource,
        };
        let runtime = |threads| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(threads)
                .enable_all()
                .build()
                .unwrap()
        };
        let (serving, reads) = (runtime(2), runtime(1));
        let (text, objects) = crate::testkit::disk_chain_of(8 << 20, vec![layer], &[]);
        let object = ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
        let origin = crate::testkit::MemorySource::with(objects);
        let broker = {
            let _entered = serving.enter();
            RangeBroker::new(
                Engine::new(EngineSettings {
                    guest_write_behind: behind,
                    ..EngineSettings::default()
                }),
                BrokerConfig {
                    // No read-ahead: the read's warm is the one fetch it makes.
                    settings: BrokerSettings {
                        kind: BrokerKind::Disk,
                        readahead: false,
                        ..BrokerSettings::default()
                    },
                    complete: Vec::new(),
                    cache: Some(cache),
                    sources: vec![Arc::clone(&origin) as Arc<dyn RemoteSource>],
                    peers: None,
                },
                serving.handle().clone(),
            )
            .unwrap()
        };
        let blocking = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (_, reader, room) = super::open_disk_kept_with(
            &text,
            None,
            None,
            &ChainIndexes::default(),
            |wanted| crate::driver::read_granted_at_once(&broker, &[], wanted),
            |object| Blocking {
                inner: broker.byte_source(object, ReadKind::Guest),
                reads: Arc::clone(&blocking),
            },
        )
        .unwrap();
        let waiting = super::WaitingReads {
            broker: broker.clone(),
            objects: vec![object],
            runtime: reads.handle().clone(),
            rooms: crate::rooms::ReadRooms::default(),
            blocking: serving.handle().clone(),
            kind: crate::metrics::WaitingKind::Disk,
        };
        Waited {
            backing: super::ChainBacking::waiting(reader, room, waiting),
            broker,
            origin,
            blocking,
            _runtimes: [serving, reads],
        }
    }

    /// The fetches so far, and the reads that may block.
    fn counts(&self) -> (u32, usize) {
        use std::sync::atomic::Ordering::SeqCst;
        (self.origin.fetches.load(SeqCst), self.blocking.load(SeqCst))
    }

    /// The 4 KiB at `offset`, which the node does not hold, or why there are none.
    fn read(&self, offset: u64) -> std::result::Result<Vec<u8>, String> {
        use agentrun_ublk::{BlockBacking as _, Detached, Handed};
        let (answered, answer) = std::sync::mpsc::channel();
        let done = Detached::new(move |buf, read| {
            let _ = answered.send(read.map(|()| buf).map_err(|error| format!("{error:?}")));
        });
        assert!(matches!(
            self.backing.read_detached(offset, 4096, done),
            Handed::Started
        ));
        answer
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the read is answered")
    }
}

#[test]
fn a_chain_read_whose_run_is_not_in_the_cache_answers_from_the_bytes_its_warm_delivered() {
    let mut data = vec![0u8; 4 << 20];
    for (index, block) in data.chunks_mut(4096).enumerate() {
        block.fill((index % 251) as u8 + 1);
    }
    let mut layer = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    layer.data(0, &data).unwrap();
    let layer = layer.finish().unwrap().0;
    // The run's cache write lags behind its answer; then a run that finds no write-behind room,
    // which is never written and whose flight goes at once.
    for lagging in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(Lagging {
            inner: Arc::new(agentrun_remote_reads::SparseCache::new(
                &dir.path().join("sparse"),
            )),
            shut: parking_lot::Mutex::new(false),
            opened: parking_lot::Condvar::new(),
        });
        let behind = if lagging { 256 << 20 } else { 1024 };
        let disk = Waited::new(layer.clone(), Arc::clone(&cache) as _, behind);
        cache.shut(lagging);
        let (fetches, blocked) = disk.counts();
        let at = (2 << 20) + 5 * 4096;
        let read = disk.read(at as u64);
        cache.shut(false);
        assert!(
            read.expect("the read failed") == data[at..at + 4096],
            "the read's bytes (lagging {lagging})"
        );
        assert_eq!(
            disk.counts(),
            (fetches + 1, blocked),
            "one fetch, whose bytes the read took without a read that may block (lagging {lagging})"
        );
        if !lagging {
            assert!(disk.broker.stats().cache_writes_skipped > 0);
        }
    }
}

/// A line that damages answers, each in another way, before an origin that is the only source. What
/// a warm delivers fails its check, and as no run is written the chain lacks it still, each time. The
/// read that may block asks the origin until the bytes come whole.
#[test]
fn a_chain_read_over_a_line_that_damages_its_answers_gets_the_right_bytes() {
    use std::sync::atomic::Ordering;
    let data: Vec<u8> = (0u32..4 << 20)
        .map(|at| (at.wrapping_mul(0x9e37_79b9) >> 24) as u8)
        .collect();
    let mut layer = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    layer.data(0, &data).unwrap();
    // A layer stored whole carries no check of its blocks.
    let mut checked = agentrun_layer_codec::ZFileEncoder::new(Vec::new(), 16_384).unwrap();
    checked.push(&layer.finish().unwrap().0).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = agentrun_remote_reads::SparseCache::new(&dir.path().join("sparse"));
    let disk = Waited::new(checked.finish().unwrap().0, Arc::new(cache), 1024);
    let (fetches, blocked) = disk.counts();
    // One for each warm, the plain read and the first of the reads again.
    disk.origin
        .damages
        .store(super::WARM_AGAIN as u32 + 3, Ordering::SeqCst);
    let at = (2 << 20) + 5 * 4096;
    let read = disk
        .read(at as u64)
        .expect("a read whose bytes the origin has");
    assert!(read == data[at..at + 4096], "its bytes");
    assert_eq!(disk.origin.damages.load(Ordering::SeqCst), 0);
    let (fetched, blocking) = disk.counts();
    assert_eq!(fetched - fetches, super::WARM_AGAIN as u32 + 4);
    assert!(blocking > blocked, "the read that may block");
}

/// A sparse cache that counts its calls that may open an entry or wait on the disk.
#[derive(Debug)]
struct Waits {
    inner: Arc<agentrun_remote_reads::SparseCache>,
    waits: std::sync::atomic::AtomicUsize,
}

impl Waits {
    fn wait(&self) {
        self.waits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn waited(&self) -> usize {
        self.waits.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl agentrun_remote_reads::ChunkStore for Waits {
    fn records(
        &self,
        object: &ObjectRef,
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Vec<agentrun_artifact_format::ChunkRecord>> {
        self.wait();
        self.inner.records(object, range)
    }

    fn read(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.wait();
        self.inner.read(object, offset, buf)
    }

    fn write_run(
        &self,
        object: &ObjectRef,
        first: u64,
        run: &[bytes::Bytes],
    ) -> std::io::Result<()> {
        self.wait();
        self.inner.write_run(object, first, run)
    }

    fn clear(&self, object: &ObjectRef, range: std::ops::Range<u64>) -> std::io::Result<()> {
        self.wait();
        self.inner.clear(object, range)
    }

    fn known_present(&self, object: &ObjectRef, range: std::ops::Range<u64>) -> bool {
        self.inner.known_present(object, range)
    }

    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.wait();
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
        range: std::ops::Range<u64>,
    ) -> std::io::Result<Option<Vec<agentrun_artifact_format::ChunkRecord>>> {
        self.inner.records_now(object, range)
    }

    fn read_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> std::io::Result<bool> {
        self.inner.read_now(object, offset, buf)
    }

    fn copy_whole(
        &self,
        object: &ObjectRef,
        to: &std::fs::File,
    ) -> std::io::Result<agentrun_remote_reads::WholeCopy> {
        self.wait();
        self.inner.copy_whole(object, to)
    }

    fn hold(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.hold(name);
    }

    fn let_go(&self, name: &agentrun_artifact_format::ObjectName) {
        self.inner.let_go(name);
    }
}

#[test]
fn a_ring_thread_s_look_at_a_chain_read_opens_no_entry_and_waits_on_nothing() {
    use agentrun_remote_reads::{
        BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings, RangeBroker,
        ReadKind, RemoteSource, SparseCache,
    };
    use agentrun_ublk::{Detached, Handed};
    use std::sync::atomic::Ordering;

    let mut data = vec![0u8; 4 << 20];
    for (index, block) in data.chunks_mut(4096).enumerate() {
        block.fill((index % 251) as u8 + 1);
    }
    let mut lower = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    lower.data(0, &data).unwrap();
    let lower = lower.finish().unwrap().0;
    let (text, objects) = crate::testkit::disk_chain_of(8 << 20, vec![lower], &[]);
    let object = ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
    // Its open reads only what its document carries: no read of the broker opens the entry.
    let (text, _) = with_bootstrap(&text, objects.clone(), true);
    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let dir = crate::testkit::nowait_tempdir();
    let origin = crate::testkit::MemorySource::with(objects);
    let broker_over = |cache: Arc<dyn ChunkStore>| {
        let _entered = serving.enter();
        RangeBroker::new(
            Engine::new(EngineSettings::default()),
            BrokerConfig {
                settings: BrokerSettings {
                    kind: BrokerKind::Disk,
                    readahead: false,
                    ..BrokerSettings::default()
                },
                complete: Vec::new(),
                cache: Some(cache),
                sources: vec![Arc::clone(&origin) as Arc<dyn RemoteSource>],
                peers: None,
            },
            serving.handle().clone(),
        )
        .unwrap()
    };
    {
        // An earlier process cached the layer whole.
        let earlier = broker_over(Arc::new(SparseCache::new(&dir.path().join("sparse"))));
        serving
            .block_on(earlier.warm_as(&object, 0, object.size, ReadKind::Fill))
            .unwrap();
    }
    let fetched = origin.fetches.load(Ordering::SeqCst);
    let inner = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let cache = Arc::new(Waits {
        inner: Arc::clone(&inner),
        waits: std::sync::atomic::AtomicUsize::new(0),
    });
    let broker = broker_over(Arc::clone(&cache) as Arc<dyn ChunkStore>);
    let (_, reader, room) = super::open_disk_kept_with(
        &text,
        None,
        None,
        &ChainIndexes::default(),
        |wanted| crate::driver::read_granted_at_once(&broker, &[], wanted),
        |object| broker.byte_source(object, ReadKind::Guest),
    )
    .unwrap();
    let opened = || inner.counters().opened.load(Ordering::SeqCst);
    assert_eq!(opened(), 0, "the chain opened over its bootstrap alone");
    // The device reads' runtime, driven only once the ring thread's look is over.
    let reads = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backing = super::ChainBacking::waiting(
        reader,
        room,
        super::WaitingReads {
            broker: broker.clone(),
            objects: vec![object],
            runtime: reads.handle().clone(),
            rooms: crate::rooms::ReadRooms::default(),
            blocking: serving.handle().clone(),
            kind: crate::metrics::WaitingKind::Disk,
        },
    );
    let offset = (2 << 20) + 3 * 4096;
    let (answered, answer) = tokio::sync::oneshot::channel();
    let done = Detached::new(move |buf, read| {
        let _ = answered.send((buf, read.is_ok()));
    });
    assert!(
        matches!(
            agentrun_ublk::BlockBacking::read_detached(&backing, offset, 4096, done),
            Handed::Started
        ),
        "bytes it cannot tell are held without waiting are lacking"
    );
    assert_eq!(opened(), 0, "the ring thread's look opens no entry");
    assert_eq!(cache.waited(), 0, "nor makes a call that may wait");
    // The task looks where it may wait, finds the bytes held and fetches nothing.
    let (buf, read) = reads.block_on(answer).unwrap();
    assert!(read, "the read failed");
    let at = offset as usize;
    assert!(buf == data[at..at + 4096], "the read's bytes");
    assert_eq!(
        origin.fetches.load(Ordering::SeqCst),
        fetched,
        "nothing is fetched"
    );
    assert_eq!(opened(), 1);
}

/// A served disk's read whose fetch fails or hangs is answered within its one deadline with
/// the fetch's failure, and never runs the read that may block (which would fetch again under a
/// waiting-read permit, with a deadline of its own).
#[test]
fn a_chain_read_whose_fetch_fails_or_hangs_fails_by_its_deadline_and_takes_no_permit() {
    use agentrun_remote_reads::{
        BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings, RangeBroker,
        ReadKind, RemoteSource, SparseCache,
    };
    use agentrun_ublk::{Detached, Handed};
    use std::sync::atomic::Ordering;

    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let reads = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut data = vec![0u8; 4 << 20];
    for (index, block) in data.chunks_mut(4096).enumerate() {
        block.fill((index % 251) as u8 + 1);
    }
    let mut lower = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    lower.data(0, &data).unwrap();
    let lower = lower.finish().unwrap().0;
    let (text, objects) = crate::testkit::disk_chain_of(8 << 20, vec![lower], &[]);
    let object = ObjectRef::new(objects[0].0, objects[0].1.len() as u64);
    let origin = crate::testkit::MemorySource::with(objects);
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let deadline = std::time::Duration::from_secs(1);
    let broker = {
        let _entered = serving.enter();
        RangeBroker::new(
            Engine::new(EngineSettings::default()),
            BrokerConfig {
                settings: BrokerSettings {
                    kind: BrokerKind::Disk,
                    readahead: false,
                    guest_deadline: deadline,
                    ..BrokerSettings::default()
                },
                complete: Vec::new(),
                cache: Some(cache),
                sources: vec![Arc::clone(&origin) as Arc<dyn RemoteSource>],
                peers: None,
            },
            serving.handle().clone(),
        )
        .unwrap()
    };
    let blocking = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (_, reader, room) = super::open_disk_kept_with(
        &text,
        None,
        None,
        &ChainIndexes::default(),
        |wanted| crate::driver::read_granted_at_once(&broker, &[], wanted),
        |object| Blocking {
            inner: broker.byte_source(object, ReadKind::Guest),
            reads: Arc::clone(&blocking),
        },
    )
    .unwrap();
    let backing = super::ChainBacking::waiting(
        reader,
        room,
        super::WaitingReads {
            broker: broker.clone(),
            objects: vec![object],
            runtime: reads.handle().clone(),
            rooms: crate::rooms::ReadRooms::default(),
            blocking: serving.handle().clone(),
            kind: crate::metrics::WaitingKind::Disk,
        },
    );
    let blocked = blocking.load(Ordering::SeqCst);
    let read_at = |offset: u64| {
        let (answered, answers) = std::sync::mpsc::channel();
        let done = Detached::new(move |_, read| {
            let _ = answered.send(read.is_ok());
        });
        let started = std::time::Instant::now();
        assert!(matches!(
            agentrun_ublk::BlockBacking::read_detached(&backing, offset, 4096, done),
            Handed::Started
        ));
        let read = answers
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the read is answered");
        (read, started.elapsed())
    };
    // An origin that hangs: the read fails by its deadline.
    origin.stalled.store(true, Ordering::SeqCst);
    let (read, took) = read_at((2 << 20) + 5 * 4096);
    assert!(!read, "a read with no bytes fails");
    assert!(
        took < deadline + std::time::Duration::from_millis(700),
        "one deadline, not two: {took:?}"
    );
    // An origin that has lost the object: the read fails at once.
    origin.stalled.store(false, Ordering::SeqCst);
    let held = origin.take_away(&object.name).unwrap();
    let (read, took) = read_at((3 << 20) + 9 * 4096);
    assert!(!read);
    assert!(
        took < deadline + std::time::Duration::from_millis(700),
        "{took:?}"
    );
    assert_eq!(
        blocking.load(Ordering::SeqCst),
        blocked,
        "no read that may block ran"
    );
    // The origin back: the read is answered.
    origin.give_back(object.name, held);
    let (read, _) = read_at((3 << 20) + 9 * 4096);
    assert!(read);
}

#[test]
fn a_chain_read_s_last_resort_waits_for_a_waiting_read_permit_holding_no_thread() {
    use agentrun_remote_reads::{
        BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings, RangeBroker,
        ReadKind, RemoteSource, SparseCache,
    };
    use agentrun_ublk::{Detached, Handed};

    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let reads = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut data = vec![0u8; 4 << 20];
    for (index, block) in data.chunks_mut(4096).enumerate() {
        block.fill((index % 251) as u8 + 1);
    }
    let mut lower = agentrun_layer_codec::LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    lower.data(0, &data).unwrap();
    let lower = lower.finish().unwrap().0;
    let (text, objects) = crate::testkit::disk_chain_of(8 << 20, vec![lower], &[]);
    let origin = crate::testkit::MemorySource::with(objects);
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let broker = {
        let _entered = serving.enter();
        RangeBroker::new(
            Engine::new(EngineSettings {
                waiting_read_threads: 1,
                ..EngineSettings::default()
            }),
            BrokerConfig {
                settings: BrokerSettings {
                    kind: BrokerKind::Disk,
                    readahead: false,
                    ..BrokerSettings::default()
                },
                complete: Vec::new(),
                cache: Some(cache),
                sources: vec![origin as Arc<dyn RemoteSource>],
                peers: None,
            },
            serving.handle().clone(),
        )
        .unwrap()
    };
    let (_, reader, room) = super::open_disk_kept_with(
        &text,
        None,
        None,
        &ChainIndexes::default(),
        |wanted| crate::driver::read_granted_at_once(&broker, &[], wanted),
        |object| broker.byte_source(object, ReadKind::Guest),
    )
    .unwrap();
    // No layer object is named to warm through: the read goes to its last resort at once.
    let backing = super::ChainBacking::waiting(
        reader,
        room,
        super::WaitingReads {
            broker: broker.clone(),
            objects: Vec::new(),
            runtime: reads.handle().clone(),
            rooms: crate::rooms::ReadRooms::default(),
            blocking: serving.handle().clone(),
            kind: crate::metrics::WaitingKind::Disk,
        },
    );
    // The one waiting-read permit is held.
    let (open, shut) = (
        Arc::new(parking_lot::Mutex::new(false)),
        Arc::new(parking_lot::Condvar::new()),
    );
    let (held, holding) = std::sync::mpsc::channel();
    let lane = broker.engine().waiting_reads().clone();
    let holder = {
        let (open, shut) = (Arc::clone(&open), Arc::clone(&shut));
        let handle = serving.handle().clone();
        serving.spawn(async move {
            lane.run(&handle, move || {
                let _ = held.send(());
                let mut open = open.lock();
                while !*open {
                    shut.wait(&mut open);
                }
            })
            .await
        })
    };
    holding
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the permit is taken");
    let offset = (2 << 20) + 7 * 4096;
    let (answered, answers) = std::sync::mpsc::channel();
    let done = Detached::new(move |buf, read| {
        let _ = answered.send((buf, read.is_ok()));
    });
    assert!(matches!(
        agentrun_ublk::BlockBacking::read_detached(&backing, offset, 4096, done),
        Handed::Started
    ));
    assert!(
        answers
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "the last resort waits for its permit"
    );
    // The device reads' one worker still runs a task: the read waits as a task.
    let (probed, probe) = std::sync::mpsc::channel();
    reads.spawn(async move {
        let _ = probed.send(());
    });
    probe
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the worker runs a task while the read waits for its permit");
    *open.lock() = true;
    shut.notify_all();
    let (buf, read) = answers
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the read is answered once the permit is free");
    assert!(read, "the read failed");
    let at = offset as usize;
    assert!(buf == data[at..at + 4096], "the read's bytes");
    serving.block_on(holder).unwrap().unwrap();
}
