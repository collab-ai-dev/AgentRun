use std::ops::Range;
use std::sync::Arc;

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_artifact_format::{DiskLayer, Extent};
use agentrun_error::BoxError;

use super::{ChainReader, OpenLayer, merged, overlay};
use crate::error::Refusal;
use crate::lsmt::{LayerEncoder, SegmentMapping};
use crate::source::{ByteSource, HeldDisk, SliceError};
use crate::zfile::{ReadScratch, ZFileEncoder};

const DISK: u64 = 4 << 20;

fn m(offset: u64, length: u64, media: u64, zeroed: bool) -> SegmentMapping {
    SegmentMapping::new(offset, length, media, zeroed).unwrap()
}

fn spans(view: &[SegmentMapping]) -> Vec<(u64, u64, u64, bool, u8)> {
    view.iter()
        .map(|m| {
            (
                m.offset(),
                m.length(),
                m.media_offset(),
                m.zeroed(),
                m.tag(),
            )
        })
        .collect()
}

#[test]
fn a_later_layer_overwrites_what_it_covers() {
    let base = [m(0, 100, 8, false), m(200, 50, 0, true)];
    let upper = [m(10, 20, 8, false), m(90, 120, 30, true)].map(|m| m.with_tag(1));
    let view = overlay(&base, &upper, usize::MAX);
    assert_eq!(
        spans(&view),
        vec![
            (0, 10, 8, false, 0),
            (10, 20, 8, false, 1),
            (30, 60, 38, false, 0),
            (90, 120, 30, true, 1),
            (210, 40, 0, true, 0),
        ]
    );
}

#[test]
fn many_layers_merge_as_if_each_were_laid_on_in_turn() {
    // A small generator with a fixed start: runs of 1 to 9 sectors with gaps of 0 to 40, and
    // one layer of many short runs among them.
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = |below: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % below
    };
    const SECTORS: u64 = 2_000;
    for layers in [1usize, 2, 3, 8, 40, 128] {
        let mut views = Vec::new();
        // What each sector shows: its layer, its place in the layer, or a zero of the layer.
        let mut model: Vec<Option<(u8, u64, bool)>> = vec![None; SECTORS as usize];
        for tag in 0..layers {
            let gap = if tag == layers / 3 { 2 } else { 41 };
            let (mut view, mut at, mut media) = (Vec::new(), next(gap), 8);
            while at < SECTORS {
                let length = (1 + next(9)).min(SECTORS - at);
                let zeroed = next(4) == 0;
                view.push(m(at, length, media, zeroed).with_tag(tag as u8));
                for sector in at..at + length {
                    let place = if zeroed { 0 } else { media + sector - at };
                    model[sector as usize] = Some((tag as u8, place, zeroed));
                }
                media += if zeroed { 0 } else { length };
                at += length + next(gap);
            }
            views.push(view);
        }
        let view = merged(views);
        assert!(view.windows(2).all(|two| two[0].end() <= two[1].offset()));
        let mut shown = vec![None; SECTORS as usize];
        for piece in &view {
            for sector in piece.offset()..piece.end() {
                let place = match piece.zeroed() {
                    true => 0,
                    false => piece.media_offset() + sector - piece.offset(),
                };
                shown[sector as usize] = Some((piece.tag(), place, piece.zeroed()));
            }
        }
        assert_eq!(shown, model, "{layers} layers");
    }
}

fn layer(runs: &[(u64, Option<u8>, u64)]) -> Vec<u8> {
    let mut encoder = LayerEncoder::new(Vec::new(), DISK).unwrap();
    for &(offset, fill, length) in runs {
        match fill {
            Some(byte) => encoder.data(offset, &vec![byte; length as usize]).unwrap(),
            None => encoder.zero(offset, length).unwrap(),
        }
    }
    encoder.finish().unwrap().0
}

fn zfile(raw: &[u8], block: u32) -> Vec<u8> {
    let mut encoder = ZFileEncoder::new(Vec::new(), block).unwrap();
    encoder.push(raw).unwrap();
    encoder.finish().unwrap().0
}

#[test]
fn a_chain_reads_as_its_merged_disk() {
    let base = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    let top = layer(&[
        (4096, Some(3), 8192),
        (512 << 10, None, 4096),
        (2 << 20, None, 512),
    ]);
    let mut expected = vec![0u8; DISK as usize];
    expected[..1 << 20].fill(1);
    expected[2 << 20..(2 << 20) + 4096].fill(2);
    expected[4096..4096 + 8192].fill(3);
    expected[512 << 10..(512 << 10) + 4096].fill(0);
    expected[2 << 20..(2 << 20) + 512].fill(0);
    for encode in [None, Some(4096), Some(65_536)] {
        let store = |raw: &Vec<u8>| match encode {
            Some(block) => zfile(raw, block),
            None => raw.clone(),
        };
        let layers = vec![
            OpenLayer::open(store(&base)).unwrap(),
            OpenLayer::open(store(&top)).unwrap(),
        ];
        let chain = ChainReader::from_layers(DISK, layers).unwrap();
        let mut scratch = ReadScratch::new();
        let mut disk = vec![0xffu8; DISK as usize];
        chain.read(0, &mut disk, &mut scratch).unwrap();
        assert!(disk == expected, "{encode:?}");
        let mut piece = vec![0u8; 10_000];
        chain.read(4000, &mut piece, &mut scratch).unwrap();
        assert_eq!(piece, expected[4000..14_000]);
        let mut past = [0u8; 1];
        assert!(chain.read(DISK, &mut past, &mut scratch).is_err());
    }
}

/// A disk in memory, which may say that a read of it would wait.
#[derive(Debug)]
struct Held {
    bytes: Vec<u8>,
    waits: AtomicBool,
}

impl HeldDisk for Held {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
        (self.bytes.as_slice())
            .read_exact_at(offset, buf)
            .map_err(BoxError::new)
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> Result<bool, BoxError> {
        if self.waits.load(Ordering::SeqCst) {
            return Ok(false);
        }
        self.read_at(offset, buf).map(|()| true)
    }
}

#[test]
fn a_chain_over_the_disk_of_its_lowest_layers_reads_as_the_whole_chain() {
    let layers = [
        layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 65_536)]),
        layer(&[(8192, Some(3), 4096), (768 << 10, None, 4096)]),
        // Its zeroed runs hide data of both layers below it.
        layer(&[
            (4096, Some(4), 512),
            (8192, None, 2048),
            (512 << 10, None, 8192),
            (3 << 20, Some(5), 4096),
        ]),
    ];
    let open = |from: usize, to: usize| -> Vec<_> {
        (layers[from..to].iter())
            .map(|raw| OpenLayer::open(zfile(raw, 4096)).unwrap())
            .collect()
    };
    let mut scratch = ReadScratch::new();
    let mut read = |chain: &ChainReader<Vec<u8>>| {
        let mut disk = vec![0xffu8; DISK as usize];
        chain.read(0, &mut disk, &mut scratch).unwrap();
        disk
    };
    let whole = ChainReader::from_layers(DISK, open(0, 3)).unwrap();
    let expected = read(&whole);
    for under in 1..=3 {
        let held = Arc::new(Held {
            bytes: read(&ChainReader::from_layers(DISK, open(0, under)).unwrap()),
            waits: AtomicBool::new(false),
        });
        let base = Arc::clone(&held) as Arc<dyn HeldDisk>;
        let chain = ChainReader::assemble(DISK, open(under, 3), Some(base)).unwrap();
        assert!(read(&chain) == expected, "over {under} layers");
        let mut piece = vec![0xffu8; 12_000];
        let mut scratch = ReadScratch::new();
        chain.read(4000, &mut piece, &mut scratch).unwrap();
        assert_eq!(piece, expected[4000..16_000], "over {under} layers");

        // What lies below the layers is fetched from nowhere, and read at once where it is at hand.
        let below = 2 << 20;
        assert!(chain.holds(below, 65_536));
        assert!(chain.lacking(below, 65_536).is_empty());
        assert!(chain.object_extents(below, 65_536).unwrap().is_empty());
        assert_eq!(chain.unmapped(below, 65_536), 65_536);
        // A zero that a layer wrote is that layer's.
        assert_eq!(
            chain.unmapped(512 << 10, 16_384),
            if under < 3 { 8192 } else { 16_384 }
        );
        let mut now = vec![0xffu8; 65_536];
        assert!(chain.read_held(below, &mut now, &mut scratch).unwrap());
        assert_eq!(now, expected[2 << 20..(2 << 20) + 65_536]);
        held.waits.store(true, Ordering::SeqCst);
        assert!(!chain.read_held(below, &mut now, &mut scratch).unwrap());
    }
}

#[test]
fn a_disk_of_another_size_than_the_chain_s_lies_under_no_layer() {
    let base = |size: u64| {
        Some(Arc::new(Held {
            bytes: vec![1; size as usize],
            waits: AtomicBool::new(false),
        }) as Arc<dyn HeldDisk>)
    };
    let layers = || vec![OpenLayer::open(layer(&[(0, Some(2), 4096)])).unwrap()];
    for size in [DISK - 4096, DISK + 4096] {
        let refused = ChainReader::assemble(DISK, layers(), base(size)).unwrap_err();
        assert_eq!(refused.refusal(), Some(Refusal::VirtualSize));
    }
    assert!(ChainReader::assemble(DISK, layers(), base(DISK)).is_ok());
    // With nothing below it, a chain has a layer.
    assert!(ChainReader::<Vec<u8>>::assemble(DISK, Vec::new(), None).is_err());
}

/// An object's bytes that note each read made of them.
struct Noted {
    bytes: Vec<u8>,
    reads: RefCell<Vec<Range<u64>>>,
}

impl ByteSource for Noted {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.reads
            .borrow_mut()
            .push(offset..offset + buf.len() as u64);
        self.bytes.as_slice().read_exact_at(offset, buf)
    }
}

/// An object whose first byte reads damaged until it is let go, and that notes what its opener
/// says of its format.
struct Told {
    bytes: Vec<u8>,
    damaged: Cell<bool>,
    checked: Cell<bool>,
}

impl ByteSource for Told {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.bytes.as_slice().read_exact_at(offset, buf)?;
        if offset == 0 && self.damaged.get() {
            buf[0] ^= 0xff;
        }
        Ok(())
    }

    fn withdraw(&self, offset: u64, _length: u64) -> Result<(), SliceError> {
        if offset == 0 {
            self.damaged.set(false);
        }
        Ok(())
    }

    fn format_checked(&self) {
        self.checked.set(true);
    }
}

#[test]
fn an_opener_tells_the_source_of_a_layer_that_checks_every_byte() {
    let raw = layer(&[(0, Some(1), 1 << 20)]);
    let packed = zfile(&raw, 16_384);
    let told = |bytes: Vec<u8>, damaged: bool| Told {
        bytes,
        damaged: Cell::new(damaged),
        checked: Cell::new(false),
    };
    for (bytes, checks) in [(raw, false), (packed.clone(), true)] {
        for damaged in [false, true] {
            // A damaged start, which makes a ZFile look like none, is let go and read again.
            let source = told(bytes.clone(), damaged);
            let layer = OpenLayer::open(&source).unwrap();
            assert_eq!(layer.zfile().is_some(), checks);
            assert_eq!(source.checked.get(), checks);
            assert!(!source.damaged.get());
        }
    }
    // A layer file inside its object leaves bytes around it that it does not check.
    let mut archive = vec![7u8; 512];
    archive.extend_from_slice(&packed);
    let source = told(archive, false);
    let payload = Extent {
        offset: 512,
        length: packed.len() as u64,
    };
    assert!(OpenLayer::open_payload(&source, payload).is_ok());
    assert!(!source.checked.get());
}

#[test]
fn a_range_of_the_disk_lies_in_the_object_ranges_it_names() {
    let base = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    let top = layer(&[
        (4096, Some(3), 8192),
        (512 << 10, None, 4096),
        (2 << 20, None, 512),
    ]);
    for encode in [None, Some(4096), Some(65_536)] {
        let store = |raw: &Vec<u8>| Noted {
            bytes: match encode {
                Some(block) => zfile(raw, block),
                None => raw.clone(),
            },
            reads: RefCell::new(Vec::new()),
        };
        let layers = vec![
            OpenLayer::open(store(&base)).unwrap(),
            OpenLayer::open(store(&top)).unwrap(),
        ];
        let chain = ChainReader::from_layers(DISK, layers).unwrap();
        for (offset, length) in [
            (4000, 10_000),
            (0, DISK),
            (510 << 10, 8192),
            (3 << 20, 4096),
        ] {
            for layer in chain.layers() {
                layer.source().reads.borrow_mut().clear();
            }
            let extents = chain.object_extents(offset, length).unwrap();
            let mut scratch = ReadScratch::new();
            let mut buf = vec![0u8; length as usize];
            chain.read(offset, &mut buf, &mut scratch).unwrap();
            for (position, layer) in chain.layers().iter().enumerate() {
                for read in layer.source().reads.borrow().iter() {
                    assert!(
                        extents.iter().any(|(at, range)| *at == position
                            && range.start <= read.start
                            && read.end <= range.end),
                        "{encode:?} {offset}+{length}: layer {position} read {read:?} outside {extents:?}"
                    );
                }
            }
        }
        // Past the disk is refused; a range no layer maps lies nowhere.
        assert!(chain.object_extents(DISK - 1, 2).is_err());
        assert!(chain.object_extents(3 << 20, 4096).unwrap().is_empty());
    }
}

#[test]
fn a_held_read_of_a_chain_equals_its_read_and_declines_what_a_layer_lacks() {
    let base = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    let top = layer(&[(4096, Some(3), 8192), (512 << 10, None, 4096)]);
    for encode in [None, Some(4096), Some(65_536)] {
        let store = |raw: &Vec<u8>| match encode {
            Some(block) => zfile(raw, block),
            None => raw.clone(),
        };
        let layers = vec![
            OpenLayer::open(store(&base)).unwrap(),
            OpenLayer::open(store(&top)).unwrap(),
        ];
        let chain = ChainReader::from_layers(DISK, layers).unwrap();
        let mut scratch = ReadScratch::new();
        for (offset, length) in [(4000u64, 10_000usize), (0, 1 << 20), (3 << 20, 4096)] {
            assert!(chain.holds(offset, length as u64));
            let mut held = vec![0xeeu8; length];
            assert!(chain.read_held(offset, &mut held, &mut scratch).unwrap());
            let mut read = vec![0u8; length];
            chain.read(offset, &mut read, &mut scratch).unwrap();
            assert!(held == read, "{encode:?} {offset}");
        }
    }

    /// Bytes that hold nothing.
    struct Cold(Vec<u8>);
    impl ByteSource for Cold {
        type Error = SliceError;
        fn len(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
            self.0.as_slice().read_exact_at(offset, buf)
        }
    }
    let chain =
        ChainReader::from_layers(DISK, vec![OpenLayer::open(Cold(base.clone())).unwrap()]).unwrap();
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; 4096];
    assert!(!chain.holds(0, 4096));
    assert!(!chain.read_held(0, &mut buf, &mut scratch).unwrap());
    // What no layer maps reads as zero: held.
    assert!(chain.holds(3 << 20, 4096));
    assert!(chain.read_held(3 << 20, &mut buf, &mut scratch).unwrap());
    assert!(buf.iter().all(|&b| b == 0));
}

/// Decoded blocks kept in memory.
#[derive(Default)]
struct Shelf {
    blocks: parking_lot::Mutex<std::collections::HashMap<crate::BlockKey, Arc<crate::Decoded>>>,
}

impl crate::DecodedBlocks for Shelf {
    fn get(&self, key: &crate::BlockKey) -> Option<Arc<crate::Decoded>> {
        self.blocks.lock().get(key).cloned()
    }

    fn insert(&self, key: &crate::BlockKey, block: &Arc<crate::Decoded>) {
        self.blocks
            .lock()
            .entry(*key)
            .or_insert_with(|| Arc::clone(block));
    }

    fn contains(&self, key: &crate::BlockKey) -> bool {
        self.blocks.lock().contains_key(key)
    }
}

/// A content name made from `seed`.
fn name(seed: u8) -> agentrun_artifact_format::ObjectName {
    agentrun_artifact_format::ObjectName::parse(&format!(
        "sha256:{}",
        format!("{seed:02x}").repeat(32)
    ))
    .unwrap()
}

/// An object's bytes the node does not hold: a held read of them declines.
struct Cold(Vec<u8>);

impl ByteSource for Cold {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.0.as_slice().read_exact_at(offset, buf)
    }
}

#[test]
fn chains_over_one_object_share_its_kept_blocks() {
    let base = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    let top = layer(&[(4096, Some(3), 8192), (512 << 10, None, 4096)]);
    let mut expected = vec![0u8; DISK as usize];
    expected[..1 << 20].fill(1);
    expected[2 << 20..(2 << 20) + 4096].fill(2);
    expected[4096..4096 + 8192].fill(3);
    expected[512 << 10..(512 << 10) + 4096].fill(0);
    let cache: Arc<dyn crate::DecodedBlocks> = Arc::new(Shelf::default());
    let open = |cache: &Arc<dyn crate::DecodedBlocks>| {
        let layers = [(&base, 1u8), (&top, 2u8)]
            .into_iter()
            .map(|(raw, seed)| {
                let source = Noted {
                    bytes: zfile(raw, 16_384),
                    reads: RefCell::new(Vec::new()),
                };
                OpenLayer::open(source)
                    .unwrap()
                    .with_blocks(Arc::clone(cache), name(seed))
            })
            .collect();
        ChainReader::from_layers(DISK, layers).unwrap()
    };
    let first = open(&cache);
    let second = open(&cache);
    // Opening read each layer's records: only what the reads below make counts.
    for chain in [&first, &second] {
        for layer in chain.layers() {
            layer.source().reads.borrow_mut().clear();
        }
    }
    let mut scratch = ReadScratch::new();
    for (offset, length) in [(0, DISK), (4000, 10_000), ((2 << 20) - 100, 5000)] {
        let range = offset as usize..(offset + length) as usize;
        let mut buf = vec![0xa5u8; length as usize];
        first.read(offset, &mut buf, &mut scratch).unwrap();
        assert!(buf == expected[range.clone()], "{offset}+{length}");
        let mut again = vec![0x5au8; length as usize];
        second.read(offset, &mut again, &mut scratch).unwrap();
        assert!(again == expected[range], "{offset}+{length}");
    }
    assert!(
        first
            .layers()
            .iter()
            .any(|layer| !layer.source().reads.borrow().is_empty())
    );
    for layer in second.layers() {
        assert!(
            layer.source().reads.borrow().is_empty(),
            "the second chain read its object"
        );
    }
}

#[test]
fn a_layer_stored_whole_keeps_nothing() {
    let base = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    let shelf = Arc::new(Shelf::default());
    let cache: Arc<dyn crate::DecodedBlocks> = Arc::<Shelf>::clone(&shelf);
    let chain = ChainReader::from_layers(
        DISK,
        vec![OpenLayer::open(base).unwrap().with_blocks(cache, name(1))],
    )
    .unwrap();
    let mut disk = vec![0xffu8; DISK as usize];
    chain.read(0, &mut disk, &mut ReadScratch::new()).unwrap();
    assert!(disk[..1 << 20].iter().all(|&b| b == 1));
    assert!(disk[2 << 20..(2 << 20) + 4096].iter().all(|&b| b == 2));
    assert!(
        shelf.blocks.lock().is_empty(),
        "a raw layer has no block to keep"
    );
}

#[test]
fn a_chain_holds_a_span_once_its_blocks_are_kept() {
    let base = layer(&[(0, Some(1), 1 << 20)]);
    let cache: Arc<dyn crate::DecodedBlocks> = Arc::new(Shelf::default());
    let chain = ChainReader::from_layers(
        DISK,
        vec![
            OpenLayer::open(Cold(zfile(&base, 16_384)))
                .unwrap()
                .with_blocks(Arc::clone(&cache), name(1)),
        ],
    )
    .unwrap();
    let mut scratch = ReadScratch::new();
    // The node holds none of the object: the span waits, and its held read declines.
    assert!(!chain.holds(4096, 8192));
    let mut held = vec![0u8; 8192];
    assert!(!chain.read_held(4096, &mut held, &mut scratch).unwrap());

    // A read that may wait decodes the span's blocks and keeps them.
    let mut read = vec![0u8; 8192];
    chain.read(4096, &mut read, &mut scratch).unwrap();
    assert!(read.iter().all(|&b| b == 1));

    // Kept, the span waits on nothing, though the node still holds none of the object.
    assert!(chain.holds(4096, 8192));
    assert!(chain.read_held(4096, &mut held, &mut scratch).unwrap());
    assert_eq!(held, read);
    // A span whose blocks are not kept still waits.
    assert!(!chain.holds(512 << 10, 4096));
}

/// An object's bytes the node holds only in `held`, noting each read made of them.
struct Partly {
    bytes: Vec<u8>,
    held: RefCell<Vec<Range<u64>>>,
    reads: RefCell<Vec<Range<u64>>>,
}

impl ByteSource for Partly {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.reads
            .borrow_mut()
            .push(offset..offset + buf.len() as u64);
        self.bytes.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        let end = offset + length;
        self.held
            .borrow()
            .iter()
            .any(|range| range.start <= offset && end <= range.end)
    }
}

#[test]
fn lacking_names_only_what_the_source_and_the_kept_blocks_lack() {
    let base = layer(&[(0, Some(1), 1 << 20)]);
    let top = layer(&[(512 << 10, Some(3), 64 << 10)]);
    let cache: Arc<dyn crate::DecodedBlocks> = Arc::new(Shelf::default());
    let layers = [(&base, 1u8), (&top, 2u8)]
        .into_iter()
        .map(|(raw, seed)| {
            let source = Partly {
                bytes: zfile(raw, 16_384),
                held: RefCell::new(Vec::new()),
                reads: RefCell::new(Vec::new()),
            };
            OpenLayer::open(source)
                .unwrap()
                .with_blocks(Arc::clone(&cache), name(seed))
        })
        .collect();
    let chain = ChainReader::from_layers(DISK, layers).unwrap();
    let extents = |offset: u64, length: u64| -> Vec<(u8, Range<u64>)> {
        chain
            .object_extents(offset, length)
            .unwrap()
            .into_iter()
            .map(|(position, range)| (u8::try_from(position).unwrap(), range))
            .collect()
    };
    let overlaps = |a: &Range<u64>, b: &Range<u64>| a.start < b.end && b.start < a.end;
    // Nothing held, nothing kept: a span lacks the frames behind it, per layer.
    let (kept, held, cold, upper) = (
        (0u64, 64u64 << 10),
        (256u64 << 10, 64u64 << 10),
        (704u64 << 10, 64u64 << 10),
        ((512u64 + 16) << 10, 32u64 << 10),
    );
    assert_eq!(chain.lacking(kept.0, kept.1), extents(kept.0, kept.1));
    // A read keeps the blocks it decodes; the source holds another span's frames.
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; kept.1 as usize];
    chain.read(kept.0, &mut buf, &mut scratch).unwrap();
    let kept_frames = extents(kept.0, kept.1);
    let held_frames = extents(held.0, held.1);
    for (position, range) in &held_frames {
        chain.layers()[usize::from(*position)]
            .source()
            .held
            .borrow_mut()
            .push(range.clone());
    }
    for layer in chain.layers() {
        layer.source().reads.borrow_mut().clear();
    }
    assert!(
        chain.lacking(kept.0, kept.1).is_empty(),
        "its blocks are kept"
    );
    assert!(
        chain.lacking(held.0, held.1).is_empty(),
        "its frames are held"
    );
    assert_eq!(chain.lacking(cold.0, cold.1), extents(cold.0, cold.1));
    let lacking_upper = chain.lacking(upper.0, upper.1);
    assert_eq!(lacking_upper, extents(upper.0, upper.1));
    assert!(lacking_upper.iter().all(|(position, _)| *position == 1));
    // Across the disk: no kept or held frame is named, and every range lies in its layer's.
    let all = chain.lacking(0, DISK);
    let whole = extents(0, DISK);
    assert!(!all.is_empty());
    for (position, range) in &all {
        assert!(
            whole.iter().any(|(at, extent)| at == position
                && extent.start <= range.start
                && range.end <= extent.end),
            "{range:?} of layer {position} is outside {whole:?}"
        );
        for (at, frames) in kept_frames.iter().chain(&held_frames) {
            assert!(
                at != position || !overlaps(range, frames),
                "{range:?} of layer {position} names {frames:?}, kept or held"
            );
        }
    }
    // Past the disk lacks nothing; nothing was read.
    assert!(chain.lacking(DISK - 1, 2).is_empty());
    for layer in chain.layers() {
        assert!(
            layer.source().reads.borrow().is_empty(),
            "lacking read a byte"
        );
    }
}

/// An object whose bytes the node holds in `held`, of which it can tell without waiting only
/// those in `known`; it counts each look that may wait.
struct Known {
    bytes: Vec<u8>,
    held: Vec<Range<u64>>,
    known: Vec<Range<u64>>,
    waits: std::cell::Cell<usize>,
}

fn covers(ranges: &[Range<u64>], offset: u64, length: u64) -> bool {
    ranges
        .iter()
        .any(|range| range.start <= offset && offset + length <= range.end)
}

impl ByteSource for Known {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.bytes.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        self.waits.set(self.waits.get() + 1);
        covers(&self.held, offset, length)
    }

    fn holds_now(&self, offset: u64, length: u64) -> bool {
        covers(&self.known, offset, length)
    }
}

#[test]
fn lacking_now_makes_no_look_that_may_wait_and_takes_what_it_cannot_tell_as_lacking() {
    let base = layer(&[(0, Some(1), 1 << 20)]);
    let cache: Arc<dyn crate::DecodedBlocks> = Arc::new(Shelf::default());
    let plain = ChainReader::from_layers(
        DISK,
        vec![OpenLayer::open(Cold(zfile(&base, 16_384))).unwrap()],
    )
    .unwrap();
    let frames = |offset: u64, length: u64| -> Vec<(u8, Range<u64>)> {
        plain
            .object_extents(offset, length)
            .unwrap()
            .into_iter()
            .map(|(position, range)| (u8::try_from(position).unwrap(), range))
            .collect()
    };
    let (told, untold, kept) = (
        (0u64, 64u64 << 10),
        (256u64 << 10, 64u64 << 10),
        (512u64 << 10, 32u64 << 10),
    );
    let ranges = |span: (u64, u64)| -> Vec<Range<u64>> {
        frames(span.0, span.1)
            .into_iter()
            .map(|(_, range)| range)
            .collect()
    };
    // The source holds the frames of two spans, and can tell so without waiting of one.
    let source = Known {
        bytes: zfile(&base, 16_384),
        held: [ranges(told), ranges(untold)].concat(),
        known: ranges(told),
        waits: std::cell::Cell::new(0),
    };
    let chain = ChainReader::from_layers(
        DISK,
        vec![
            OpenLayer::open(source)
                .unwrap()
                .with_blocks(Arc::clone(&cache), name(1)),
        ],
    )
    .unwrap();
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; kept.1 as usize];
    chain.read(kept.0, &mut buf, &mut scratch).unwrap();
    let source = chain.layers()[0].source();
    source.waits.set(0);
    assert!(chain.lacking_now(told.0, told.1).is_empty());
    assert_eq!(
        chain.lacking_now(untold.0, untold.1),
        frames(untold.0, untold.1),
        "what it cannot tell without waiting is lacking"
    );
    assert!(
        chain.lacking_now(kept.0, kept.1).is_empty(),
        "kept blocks are held"
    );
    assert!(chain.lacking_now(DISK - 1, 2).is_empty());
    assert_eq!(source.waits.get(), 0, "no look that may wait");
    // The look that may wait finds the untold span held.
    assert!(chain.lacking(untold.0, untold.1).is_empty());
    assert!(source.waits.get() > 0);
}

/// What a document says of the layer file `raw`, stored as `object`.
fn described(raw: &[u8], object: &[u8]) -> DiskLayer {
    let open = OpenLayer::open(raw.to_vec()).unwrap();
    DiskLayer {
        media_type: "application/octet-stream".to_owned(),
        name: name(1),
        encoded_size: object.len() as u64,
        payload: Extent {
            offset: 0,
            length: object.len() as u64,
        },
        layer_size: raw.len() as u64,
        index: open.lsmt().index(),
        index_entries: open.lsmt().index_entries(),
    }
}

#[test]
fn a_layer_is_what_its_document_says_before_its_index_is_read() {
    let raw = layer(&[(0, Some(1), 1 << 20), (2 << 20, Some(2), 4096)]);
    for object in [raw.clone(), zfile(&raw, 16_384)] {
        let good = described(&raw, &object);
        OpenLayer::open_described(object.clone(), &good, DISK).unwrap();

        let asked = RefCell::new(Vec::new());
        let refused = |described: &DiskLayer, disk: u64| {
            asked.borrow_mut().clear();
            let source = Asked {
                bytes: &object,
                asked: &asked,
            };
            let error = OpenLayer::open_described(source, described, disk).unwrap_err();
            error.refusal().unwrap()
        };
        let index = Extent {
            length: good.index.length + 16,
            ..good.index
        };
        let longer = DiskLayer {
            index,
            index_entries: good.index_entries + 1,
            ..good.clone()
        };
        assert_eq!(refused(&longer, DISK), Refusal::Index);
        if object == raw {
            let index = good.index.offset..good.index.offset + good.index.length;
            let read = |range: &Range<u64>| range.start < index.end && index.start < range.end;
            assert!(!asked.borrow().iter().any(read), "{:?}", asked.borrow());
        }
        let shorter = DiskLayer {
            layer_size: good.layer_size - 512,
            ..good.clone()
        };
        assert_eq!(refused(&shorter, DISK), Refusal::Layout);
        let another = DiskLayer {
            encoded_size: good.encoded_size + 1,
            ..good.clone()
        };
        assert_eq!(refused(&another, DISK), Refusal::Layout);
        assert!(asked.borrow().is_empty());
        // A layer of a smaller disk leaves the chain's end to what lies beneath it.
        assert_eq!(refused(&good, DISK * 2), Refusal::VirtualSize);
        assert_eq!(refused(&good, DISK / 2), Refusal::VirtualSize);
    }
    let small = OpenLayer::open(raw).unwrap();
    let error = ChainReader::from_layers(DISK * 2, vec![small]).unwrap_err();
    assert_eq!(error.refusal(), Some(Refusal::VirtualSize));
}

/// Bytes that note what is read of them.
#[derive(Debug)]
struct Asked<'a> {
    bytes: &'a [u8],
    asked: &'a RefCell<Vec<Range<u64>>>,
}

impl ByteSource for Asked<'_> {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        let end = offset + buf.len() as u64;
        self.asked.borrow_mut().push(offset..end);
        self.bytes.read_exact_at(offset, buf)
    }
}
