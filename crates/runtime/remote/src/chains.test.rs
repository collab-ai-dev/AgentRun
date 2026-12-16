use std::sync::Arc;

use agentrun_layer_codec::{ByteSource, ReadScratch};
use agentrun_pager::PageSource;
use agentrun_remote_reads::{CompleteDirectory, Naming, ObjectRef};

use super::{open_disk, open_disk_kept, open_memory, read_whole};
use crate::flatten::LocalObject;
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
    assert!(open_disk("{}", |o| LocalObject::over(Arc::clone(&dirs), o)).is_err());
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
    let (_, plain) = open_disk(&text, source).unwrap();
    let (_, kept) = open_disk_kept(&text, Some(&blocks), source).unwrap();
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
    let held: std::collections::HashMap<_, _> = objects.into_iter().collect();
    let log = Arc::new(parking_lot::Mutex::new(Vec::new()));
    open_disk(&text, |object: ObjectRef| Logged {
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
        let (document, reader) = super::open_disk_kept_with(
            &text,
            None,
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

#[test]
fn a_memory_chain_reads_its_bitmaps_and_indexes_in_one_ask() {
    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(16);
    chain.write_to(dir.path());
    let dirs = Arc::new(vec![CompleteDirectory::new(dir.path(), Naming::Name)]);
    let asks = parking_lot::Mutex::new(Vec::new());
    let opened = super::open_memory_with(
        &chain.text,
        |objects| {
            asks.lock().push(objects.len());
            objects
                .iter()
                .map(|object| read_whole(&LocalObject::over(Arc::clone(&dirs), *object)))
                .collect()
        },
        |object| LocalObject::over(Arc::clone(&dirs), object),
    )
    .unwrap();
    // Two generations: each an owned and a zero bitmap, and no frame index.
    assert_eq!(*asks.lock(), vec![4]);
    assert_eq!(opened.chain.pages(), 16);
    // An answer short of an object is refused.
    let short = super::open_memory_with(
        &chain.text,
        |objects| Ok(objects.iter().map(|_| Vec::new()).collect()),
        |object| LocalObject::over(Arc::clone(&dirs), object),
    );
    assert!(short.is_err());
}
