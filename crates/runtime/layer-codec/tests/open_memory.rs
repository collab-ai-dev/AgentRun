#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the open of a deep chain asks of the allocator at once, against what its document alone
//! says before a byte is read. A test of its own, since it counts every allocation of its process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::{
    BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName, RootRole,
};
use agentrun_identity::ObjectDigest;
use agentrun_layer_codec::{
    ByteSource, ChainReader, FLAG_DATA, FLAG_HEADER, FLAG_SEALED, LSMT_SLOT, LsmtRecord,
    MAPPING_BYTES, SECTOR, SegmentMapping, SliceError, open_bytes,
};

/// Counts the bytes that are allocated, and the most that ever were.
struct Counting;

static LIVE: AtomicU64 = AtomicU64::new(0);
static MOST: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call goes to the system allocator as it came. The default `realloc` allocates the
// new size beside the old, which is the most that a growth may hold.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size() as u64;
        let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
        MOST.fetch_max(live, Ordering::Relaxed);
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// A layer file whose data is zeros that nobody keeps: only its records and its index are here.
struct Layer {
    header: Vec<u8>,
    /// The index and the trailer, and where they begin.
    tail: Vec<u8>,
    tail_at: u64,
}

impl ByteSource for Layer {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.tail_at + self.tail.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        let whole = [(0, &self.header), (self.tail_at, &self.tail)];
        for (at, bytes) in whole {
            if offset >= at && offset + buf.len() as u64 <= at + bytes.len() as u64 {
                let from = (offset - at) as usize;
                buf.copy_from_slice(&bytes[from..from + buf.len()]);
                return Ok(());
            }
        }
        unreachable!("an open read {} bytes of data at {offset}", buf.len());
    }
}

/// A layer of `runs` (the first sector and the length of each), and the document's word of it.
fn layer(virtual_size: u64, runs: impl Iterator<Item = (u64, u64)>) -> (Layer, DiskLayer) {
    let mut media = LSMT_SLOT / SECTOR;
    let mut tail = Vec::new();
    for (offset, length) in runs {
        let mapping = SegmentMapping::new(offset, length, media, false).unwrap();
        tail.extend_from_slice(&mapping.to_bytes());
        media += length;
    }
    let index = Extent {
        offset: media * SECTOR,
        length: tail.len() as u64,
    };
    let record = |flags| LsmtRecord {
        flags,
        index_offset: index.offset,
        index_entries: index.length / MAPPING_BYTES,
        virtual_size,
    };
    tail.resize(tail.len().next_multiple_of(LSMT_SLOT as usize), 0);
    tail.extend_from_slice(&record(FLAG_DATA | FLAG_SEALED).encode());
    let layer = Layer {
        header: record(FLAG_HEADER | FLAG_DATA | FLAG_SEALED)
            .encode()
            .to_vec(),
        tail,
        tail_at: index.offset,
    };
    let described = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".to_owned(),
        name: ObjectName::Content(ObjectDigest::of_bytes(&index.offset.to_le_bytes())),
        encoded_size: layer.len(),
        payload: Extent {
            offset: 0,
            length: layer.len(),
        },
        layer_size: layer.len(),
        index,
        index_entries: index.length / MAPPING_BYTES,
    };
    (layer, described)
}

#[test]
fn the_open_of_128_layers_of_4_kib_runs_holds_no_more_than_its_document_says() {
    const LAYERS: u64 = 128;
    const RUNS: u64 = 2_048;
    /// The sectors from one run to the next: no two touch, so each splits what lies under it.
    const STEP: u64 = 64;
    let sectors = LAYERS * RUNS * STEP;
    let virtual_size = sectors * SECTOR;
    let long = 16_376;
    let base = (0..sectors.div_ceil(long)).map(|n| (n * long, long.min(sectors - n * long)));
    let mut chain = vec![layer(virtual_size, base)];
    for upper in 1..LAYERS {
        let runs = (0..RUNS).map(|run| ((run * LAYERS + upper) * STEP, 8));
        chain.push(layer(virtual_size, runs));
    }
    let (sources, lowers): (Vec<_>, Vec<_>) = chain.into_iter().unzip();
    let first = lowers[0].name;
    let document = DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4_096,
        virtual_size,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4_096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        lowers,
        writable_upper_alignment: 4_096,
        max_layer_depth: 128,
        producer: "test".to_owned(),
        bootstrap: vec![BootstrapExtent {
            object: first,
            extent: Extent {
                offset: 0,
                length: 4_096,
            },
            bytes: None,
        }],
        prefetch: Vec::new(),
    };

    let planned = open_bytes(&document);
    let before = LIVE.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let reader = ChainReader::open(&document, sources).unwrap();
    let most = MOST.load(Ordering::Relaxed) - before;

    // Every run stands between two rests of the base.
    assert!(reader.view().len() as u64 > 2 * (LAYERS - 1) * RUNS);
    assert!(most <= planned, "{most} bytes, and {planned} were planned");
    assert!(most * 3 > planned, "{planned} bytes are far above {most}");
    assert!(reader.index_bytes() as u64 <= most);
}
