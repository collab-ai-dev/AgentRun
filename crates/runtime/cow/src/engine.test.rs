use std::fs;
use std::io;
use std::os::unix::fs::{FileExt, symlink};
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64};

use super::*;
use crate::chain_index::ChainIndex;
use crate::delta::{FlushPolicy, HEADER, MAX_LAYERS, PartKind};
use crate::file::{create_delta, load_sealed_map, read_header};

const BLOCKS: u64 = 64;
pub(super) const SIZE: u64 = BLOCKS * B;

/// What the faulty I/O of the writer does.
#[derive(Debug, Default)]
struct Faults {
    /// An errno every payload write fails with, 0 for none.
    payload_write_errno: AtomicI32,
    /// An errno every map write (below the payload) fails with, 0 for none.
    map_write_errno: AtomicI32,
    fail_punch: AtomicBool,
    fail_sync: AtomicBool,
    short_reads: AtomicBool,
    map_writes: AtomicU64,
    /// Payload writes so far.
    payload_writes: AtomicU64,
    /// The payload write (counted from 1) that finds the filesystem full after its first block, 0
    /// for none.
    fail_payload_write_at: AtomicU64,
    punches: AtomicU64,
    allocations: AtomicU64,
    payload_offset: AtomicU64,
}

#[derive(Debug)]
struct FaultyIo {
    inner: PositionalIo,
    faults: Arc<Faults>,
    role: FileRole,
}

impl FileIo for FaultyIo {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        let n = self.inner.read_at(buf, offset)?;
        if self.faults.short_reads.load(Ordering::Relaxed) && self.role == FileRole::Base {
            return Ok(n / 2);
        }
        Ok(n)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
        let payload = self.faults.payload_offset.load(Ordering::Relaxed);
        let errno = if offset >= payload {
            let n = self.faults.payload_writes.fetch_add(1, Ordering::Relaxed) + 1;
            if n == self.faults.fail_payload_write_at.load(Ordering::Relaxed) {
                if buf.len() > B_LEN {
                    return self.inner.write_at(&buf[..B_LEN], offset);
                }
                rustix::io::Errno::NOSPC.raw_os_error()
            } else {
                self.faults.payload_write_errno.load(Ordering::Relaxed)
            }
        } else {
            self.faults.map_writes.fetch_add(1, Ordering::Relaxed);
            self.faults.map_write_errno.load(Ordering::Relaxed)
        };
        if errno != 0 {
            return Err(io::Error::from_raw_os_error(errno));
        }
        self.inner.write_at(buf, offset)
    }

    fn punch_hole(&self, offset: u64, len: u64) -> io::Result<()> {
        self.faults.punches.fetch_add(1, Ordering::Relaxed);
        if self.faults.fail_punch.load(Ordering::Relaxed) {
            return Err(io::Error::from_raw_os_error(
                rustix::io::Errno::IO.raw_os_error(),
            ));
        }
        self.inner.punch_hole(offset, len)
    }

    fn allocate(&self, offset: u64, len: u64) -> io::Result<()> {
        self.faults.allocations.fetch_add(1, Ordering::Relaxed);
        self.inner.allocate(offset, len)
    }

    fn sync_data(&self) -> io::Result<()> {
        if self.faults.fail_sync.load(Ordering::Relaxed) {
            return Err(io::Error::from_raw_os_error(
                rustix::io::Errno::IO.raw_os_error(),
            ));
        }
        self.inner.sync_data()
    }
}

#[derive(Debug, Default)]
struct FaultyFactory(Arc<Faults>);

impl IoFactory for FaultyFactory {
    fn wrap(&self, file: File, role: FileRole) -> Arc<dyn FileIo> {
        Arc::new(FaultyIo {
            inner: PositionalIo::new(file),
            faults: self.0.clone(),
            role,
        })
    }
}

/// The byte every byte of block `block` of the base holds.
pub(super) fn base_byte(block: u64) -> u8 {
    (block * 7 + 0x11) as u8
}

pub(super) struct Fixture {
    dir: tempfile::TempDir,
    faults: Arc<Faults>,
}

fn writer_header(parent_kind: ParentKind, parent: &str, size: u64) -> DeltaHeader {
    DeltaHeader {
        size,
        sealed: false,
        parent_kind,
        parent_name: parent.to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    }
}

impl Fixture {
    /// A raw base of `size` bytes and a writer `drive-0.cow` over it, with `header` edits.
    pub(super) fn new(size: u64, edit: impl FnOnce(&mut DeltaHeader)) -> Self {
        let dir = crate::testkit::extent_dir();
        let base = File::create(dir.path().join("drive-0.base")).unwrap();
        base.set_len(size).unwrap();
        for block in 0..(size / B).min(BLOCKS) {
            base.write_all_at(&[base_byte(block); B_LEN], block * B)
                .unwrap();
        }
        let mut header = writer_header(ParentKind::RawFile, "drive-0.base", size);
        edit(&mut header);
        create_delta(&dir.path().join("drive-0.cow"), &header).unwrap();
        symlink(dir.path().join("drive-0.cow"), dir.path().join("drive")).unwrap();
        let faults = Arc::new(Faults::default());
        faults
            .payload_offset
            .store(header.payload_offset(), Ordering::Relaxed);
        Fixture { dir, faults }
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn options(&self) -> EngineOptions {
        EngineOptions {
            factory: Arc::new(FaultyFactory(self.faults.clone())),
            ..EngineOptions::default()
        }
    }

    fn open(&self) -> CowEngine {
        CowEngine::open(&self.path("drive"), self.options()).unwrap()
    }

    /// Links the writer `writer` as `sealed` and creates the child `child` over it.
    fn child(&self, writer: &str, sealed: &str, child: &str, rebase: bool) -> PathBuf {
        if !self.path(sealed).exists() {
            fs::hard_link(self.path(writer), self.path(sealed)).unwrap();
        }
        let size = read_header(&PositionalIo::new(File::open(self.path(writer)).unwrap()))
            .unwrap()
            .size;
        let mut header = writer_header(ParentKind::SealedDelta, sealed, size);
        header.rebase = rebase;
        create_delta(&self.path(child), &header).unwrap();
        self.path(child)
    }
}

fn read_all(engine: &mut CowEngine) -> Vec<u8> {
    let mut buf = vec![0u8; engine.size() as usize];
    engine.read(0, &mut buf).unwrap();
    buf
}

pub(super) fn base_image(size: u64) -> Vec<u8> {
    let mut image = vec![0u8; size as usize];
    for block in 0..(size / B).min(BLOCKS) {
        image[(block * B) as usize..((block + 1) * B) as usize].fill(base_byte(block));
    }
    image
}

fn header_of(path: &Path) -> DeltaHeader {
    read_header(&PositionalIo::new(File::open(path).unwrap())).unwrap()
}

#[test]
fn a_fresh_writer_reads_its_base() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    assert_eq!(engine.size(), SIZE);
    assert_eq!(engine.depth(), 0);
    assert_eq!(read_all(&mut engine), base_image(SIZE));
    assert_eq!(engine.ownership(3), Ownership::Inherit);
}

#[test]
fn a_whole_block_write_is_data_and_survives_a_reopen() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(2 * B, &[0xEE; 2 * B_LEN]).unwrap();
    let mut expected = base_image(SIZE);
    expected[2 * B_LEN..4 * B_LEN].fill(0xEE);
    assert_eq!(read_all(&mut engine), expected);
    assert_eq!(engine.ownership(2), Ownership::Data);
    assert_eq!(engine.ownership(3), Ownership::Data);
    assert_eq!(engine.ownership(4), Ownership::Inherit);
    // No metadata is written for a data write where the allocation records it.
    if !crate::file::RECORDS_DATA {
        assert_eq!(fixture.faults.map_writes.load(Ordering::Relaxed), 0);
    }
    drop(engine);
    let mut engine = fixture.open();
    assert_eq!(engine.ownership(2), Ownership::Data);
    assert_eq!(read_all(&mut engine), expected);
}

#[test]
fn the_worked_partial_write_merges_the_inherited_block() {
    // 512 bytes of 0xAB at offset 4196: block 1, byte 100, over a base block of 0x11.
    let fixture = Fixture::new(1 << 20, |_| {});
    let base = File::options()
        .write(true)
        .open(fixture.path("drive-0.base"))
        .unwrap();
    base.write_all_at(&[0x11; B_LEN], B).unwrap();
    let mut engine = fixture.open();
    // Offset 4196 is not a multiple of 512, which a request must be: the merge of the example
    // runs at the first sector offset inside block 1 instead.
    assert!(matches!(
        engine.write(4196, &[0xAB; 512]),
        Err(EngineError::Request { .. })
    ));
    engine.write(B + 512, &[0xAB; 512]).unwrap();
    let mut block = vec![0u8; B_LEN];
    engine.read(B, &mut block).unwrap();
    assert!(block[..512].iter().all(|b| *b == 0x11));
    assert!(block[512..1024].iter().all(|b| *b == 0xAB));
    assert!(block[1024..].iter().all(|b| *b == 0x11));
    assert_eq!(engine.ownership(1), Ownership::Data);
    // The merged block sits at payload_offset + 4096, the allocation records the ownership.
    let payload = header_of(&fixture.path("drive-0.cow")).payload_offset();
    assert_eq!(payload, 12288);
    let writer = File::open(fixture.path("drive-0.cow")).unwrap();
    let mut on_disk = vec![0u8; B_LEN];
    writer.read_exact_at(&mut on_disk, payload + B).unwrap();
    assert_eq!(on_disk, block);
    drop(engine);
    let mut engine = fixture.open();
    engine.read(B, &mut on_disk).unwrap();
    assert_eq!(on_disk, block);
}

#[test]
fn a_partial_write_keeps_the_bytes_the_writer_already_owns() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(5 * B, &[1; B_LEN]).unwrap();
    engine.write(5 * B + 1024, &[2; 1024]).unwrap();
    // Spanning two blocks, both edges partial.
    engine.write(6 * B + 3584, &[3; 1024]).unwrap();
    let mut got = vec![0u8; 3 * B_LEN];
    engine.read(5 * B, &mut got).unwrap();
    let mut expected = vec![1u8; B_LEN];
    expected[1024..2048].fill(2);
    expected.extend(std::iter::repeat_n(base_byte(6), B_LEN));
    expected.extend(std::iter::repeat_n(base_byte(7), B_LEN));
    expected[B_LEN + 3584..B_LEN + 4608].fill(3);
    assert_eq!(got, expected);
    assert_eq!(engine.ownership(7), Ownership::Data);
}

#[test]
fn a_partial_write_over_many_blocks_writes_its_middle_from_the_guest() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    let data: Vec<u8> = (0..(5 * B_LEN)).map(|i| (i % 251) as u8).collect();
    let segments = [
        IoSlice::new(&data[..1000 + 24]),
        IoSlice::new(&data[1024..3 * B_LEN]),
        IoSlice::new(&data[3 * B_LEN..5 * B_LEN]),
    ];
    let offset = 10 * B + 1024;
    engine
        .execute(EngineRequest::Write {
            offset,
            bufs: &segments,
        })
        .unwrap();
    let mut expected = base_image(SIZE);
    expected[offset as usize..offset as usize + data.len()].copy_from_slice(&data);
    assert_eq!(read_all(&mut engine), expected);
    for block in 10..=15 {
        assert_eq!(engine.ownership(block), Ownership::Data, "block {block}");
    }
    // A vectored read across segments and owners.
    let mut a = vec![0u8; 1536];
    let mut b = vec![0u8; 3 * B_LEN - 1536];
    let mut bufs = [IoSliceMut::new(&mut a), IoSliceMut::new(&mut b)];
    engine
        .execute(EngineRequest::Read {
            offset: 9 * B,
            bufs: &mut bufs,
        })
        .unwrap();
    let mut got = a.clone();
    got.extend_from_slice(&b);
    assert_eq!(got, expected[9 * B_LEN..12 * B_LEN]);
}

#[test]
fn a_zero_over_inherited_data_is_recorded_in_the_map() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.discard(0, 2 * B).unwrap();
    let mut got = vec![1u8; 2 * B_LEN];
    engine.read(0, &mut got).unwrap();
    assert!(got.iter().all(|b| *b == 0));
    assert_eq!(engine.ownership(0), Ownership::Zero);
    // The two map bytes, and nothing else, at offset 4096 and 4097; no punch: no block was data.
    let writer = File::open(fixture.path("drive-0.cow")).unwrap();
    let mut map = [9u8; 3];
    writer.read_exact_at(&mut map, HEADER).unwrap();
    assert_eq!(map, [2, 2, 0]);
    assert_eq!(fixture.faults.punches.load(Ordering::Relaxed), 0);
    // A zero of blocks that are all zero already completes at once.
    let writes = fixture.faults.map_writes.load(Ordering::Relaxed);
    engine.discard(0, 2 * B).unwrap();
    assert_eq!(fixture.faults.map_writes.load(Ordering::Relaxed), writes);
    drop(engine);
    let mut engine = fixture.open();
    assert_eq!(engine.ownership(1), Ownership::Zero);
    engine.read(0, &mut got).unwrap();
    assert!(got.iter().all(|b| *b == 0));
}

#[test]
fn a_zero_over_the_writers_own_data_punches_it() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(8 * B, &[5; 2 * B_LEN]).unwrap();
    engine
        .execute(EngineRequest::WriteZeroes {
            offset: 8 * B,
            len: B,
        })
        .unwrap();
    assert_eq!(fixture.faults.punches.load(Ordering::Relaxed), 1);
    let mut got = vec![1u8; 2 * B_LEN];
    engine.read(8 * B, &mut got).unwrap();
    assert!(got[..B_LEN].iter().all(|b| *b == 0));
    assert!(got[B_LEN..].iter().all(|b| *b == 5));
    drop(engine);
    let mut engine = fixture.open();
    engine.read(8 * B, &mut got).unwrap();
    assert!(got[..B_LEN].iter().all(|b| *b == 0));
    assert!(got[B_LEN..].iter().all(|b| *b == 5));
    if cfg!(target_os = "linux") {
        assert_eq!(engine.ownership(8), Ownership::Zero);
    }
}

#[test]
fn an_unaligned_zero_writes_zero_edges_and_owns_the_middle_as_zero() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.discard(20 * B + 512, 3 * B).unwrap();
    let mut expected = base_image(SIZE);
    expected[(20 * B + 512) as usize..(23 * B + 512) as usize].fill(0);
    assert_eq!(read_all(&mut engine), expected);
    assert_eq!(engine.ownership(20), Ownership::Data);
    assert_eq!(engine.ownership(21), Ownership::Zero);
    assert_eq!(engine.ownership(22), Ownership::Zero);
    assert_eq!(engine.ownership(23), Ownership::Data);
    drop(engine);
    let mut engine = fixture.open();
    assert_eq!(read_all(&mut engine), expected);
}

#[test]
fn requests_outside_the_rules_are_refused() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    let refused = |result: Result<u64>| matches!(result, Err(EngineError::Request { .. }));
    assert!(refused(engine.write(100, &[0; 512])));
    assert!(refused(engine.write(0, &[0; 100])));
    assert!(refused(engine.write(SIZE - 512, &[0; 1024])));
    assert!(refused(engine.read(SIZE, &mut [0; 512])));
    assert!(refused(engine.discard(u64::MAX - 511, 512)));
    assert_eq!(engine.read(0, &mut []).unwrap(), 0);
    let big = Fixture::new(MAX_ZERO + 2 * B, |_| {});
    let mut engine = big.open();
    assert!(refused(engine.discard(0, MAX_ZERO + B)));
    engine.discard(B, MAX_ZERO).unwrap();
    assert_eq!(engine.ownership(1), Ownership::Zero);
    assert_eq!(engine.ownership(MAX_ZERO / B), Ownership::Zero);
    assert_eq!(engine.ownership(MAX_ZERO / B + 1), Ownership::Inherit);
}

#[test]
fn a_second_engine_cannot_open_a_locked_writer() {
    let fixture = Fixture::new(SIZE, |_| {});
    let _engine = fixture.open();
    let error = CowEngine::open(&fixture.path("drive"), fixture.options()).unwrap_err();
    assert!(matches!(error, EngineError::Locked { .. }), "{error:?}");
}

#[test]
fn a_seal_writes_the_map_and_its_crcs_then_the_sealed_header() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(B, &[1; B_LEN]).unwrap();
    engine.discard(3 * B, B).unwrap();
    engine.seal().unwrap();
    assert!(engine.is_sealed());
    let header = header_of(&fixture.path("drive-0.cow"));
    assert!(header.sealed);
    let file = File::open(fixture.path("drive-0.cow")).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    let sealed = load_sealed_map(&file, &io, &header).unwrap();
    assert_eq!(sealed, engine.ownership_map().unwrap());
    assert_eq!(sealed.get(1), Some(Ownership::Data));
    assert_eq!(sealed.get(3), Some(Ownership::Zero));
    // A sealed writer takes no change; a read still works.
    assert!(matches!(
        engine.write(0, &[0; 512]),
        Err(EngineError::Sealed { .. })
    ));
    assert!(matches!(
        engine.discard(0, 512),
        Err(EngineError::Sealed { .. })
    ));
    engine.read(0, &mut [0; 512]).unwrap();
    // A second seal of an unchanged writer writes nothing.
    let writes = fixture.faults.map_writes.load(Ordering::Relaxed);
    engine.seal().unwrap();
    assert_eq!(fixture.faults.map_writes.load(Ordering::Relaxed), writes);
    // The sealed file reads as the engine did, through the format's reader.
    let bytes = fs::read(fixture.path("drive-0.cow")).unwrap();
    let base = fs::read(fixture.path("drive-0.base")).unwrap();
    let raw = crate::RawFile::new(&base, SIZE).unwrap();
    let delta = crate::SealedDelta::decode(&bytes).unwrap();
    let chain = crate::Chain::new(vec![delta], &raw).unwrap();
    let mut block = [0u8; B_LEN];
    for b in 0..BLOCKS {
        use crate::BlockSource;
        chain.read_block(b, &mut block).unwrap();
        let mut expected = [0u8; B_LEN];
        engine.read(b * B, &mut expected).unwrap();
        assert_eq!(block, expected, "block {b}");
    }
}

#[test]
fn an_unseal_gives_the_writer_back() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    engine.seal().unwrap();
    engine.unseal().unwrap();
    assert!(!engine.is_sealed());
    let header = header_of(&fixture.path("drive-0.cow"));
    assert!(!header.sealed);
    let layout = header.layout();
    let mut crcs = vec![1u8; layout.crc_len as usize];
    File::open(fixture.path("drive-0.cow"))
        .unwrap()
        .read_exact_at(&mut crcs, layout.crc_offset())
        .unwrap();
    assert!(crcs.iter().all(|b| *b == 0));
    engine.write(B, &[2; B_LEN]).unwrap();
    engine.seal().unwrap();
    let file = File::open(fixture.path("drive-0.cow")).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    let sealed = load_sealed_map(&file, &io, &header_of(&fixture.path("drive-0.cow"))).unwrap();
    assert_eq!(sealed.get(0), Some(Ownership::Data));
    assert_eq!(sealed.get(1), Some(Ownership::Data));
}

#[test]
fn a_switch_seals_the_writer_and_serves_the_child() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    engine.discard(B, B).unwrap();
    let before = read_all(&mut engine);
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    engine.switch_to(&child).unwrap();
    assert_eq!(engine.writer_path(), fs::canonicalize(&child).unwrap());
    assert_eq!(engine.depth(), 1);
    assert!(header_of(&fixture.path("c1.d0.cow")).sealed);
    assert_eq!(read_all(&mut engine), before);
    assert_eq!(engine.ownership(0), Ownership::Inherit);
    engine.write(2 * B, &[3; B_LEN]).unwrap();
    engine.write(0, &[4; 512]).unwrap();
    let mut expected = before.clone();
    expected[2 * B_LEN..3 * B_LEN].fill(3);
    expected[..512].fill(4);
    assert_eq!(read_all(&mut engine), expected);
    // The sealed writer's lock went with the switch.
    let old = File::open(fixture.path("drive-0.cow")).unwrap();
    lock_exclusive(&old, &fixture.path("drive-0.cow"), Duration::ZERO).unwrap();
    // The sealed delta never changed after the switch.
    let sealed = fs::read(fixture.path("c1.d0.cow")).unwrap();
    engine.write(B, &[9; B_LEN]).unwrap();
    assert_eq!(fs::read(fixture.path("c1.d0.cow")).unwrap(), sealed);
}

#[test]
fn a_switch_to_a_child_that_breaks_a_rule_is_refused_and_the_writer_stays() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    fs::hard_link(fixture.path("drive-0.cow"), fixture.path("c1.d0.cow")).unwrap();
    // Another size.
    let mut header = writer_header(ParentKind::SealedDelta, "c1.d0.cow", 2 * SIZE);
    create_delta(&fixture.path("bad-size.cow"), &header).unwrap();
    // A parent that is not the writer.
    header = writer_header(ParentKind::SealedDelta, "drive-0.base", SIZE);
    create_delta(&fixture.path("bad-parent.cow"), &header).unwrap();
    // A child that holds data.
    header = writer_header(ParentKind::SealedDelta, "c1.d0.cow", SIZE);
    create_delta(&fixture.path("bad-data.cow"), &header).unwrap();
    let bad = File::options()
        .write(true)
        .open(fixture.path("bad-data.cow"))
        .unwrap();
    bad.write_all_at(&[1; B_LEN], header.payload_offset())
        .unwrap();
    bad.write_all_at(&[1], HEADER).unwrap();
    // A child whose map records one zero and that holds no payload.
    create_delta(&fixture.path("bad-zero.cow"), &header)
        .unwrap()
        .write_all_at(&[2], HEADER + 5)
        .unwrap();
    for name in [
        "bad-size.cow",
        "bad-parent.cow",
        "bad-data.cow",
        "bad-zero.cow",
        "missing.cow",
    ] {
        let error = engine.switch_to(&fixture.path(name)).unwrap_err();
        assert!(!engine.is_sealed(), "{name}: {error:?}");
        assert!(!header_of(&fixture.path("drive-0.cow")).sealed, "{name}");
        engine.write(B, &[2; B_LEN]).unwrap();
    }
}

/// A filesystem whose blocks are larger than the header gives a new file more than the header.
#[test]
fn a_switch_takes_a_child_whose_map_was_written_and_owns_nothing() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    File::options()
        .write(true)
        .open(&child)
        .unwrap()
        .write_all_at(&[0; B_LEN], HEADER)
        .unwrap();
    engine.switch_to(&child).unwrap();
    assert_eq!(read_all(&mut engine)[..B_LEN], [1; B_LEN]);
}

#[test]
fn the_depth_limit_refuses_a_switch_before_the_writer_is_sealed() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    let mut writer = "drive-0.cow".to_owned();
    for i in 1..MAX_LAYERS {
        engine
            .write((i as u64 % BLOCKS) * B, &[i as u8; B_LEN])
            .unwrap();
        let sealed = format!("c{i}.d0.cow");
        let child = format!("drive-0.{i}.cow");
        let path = fixture.child(&writer, &sealed, &child, false);
        engine.switch_to(&path).unwrap();
        writer = child;
    }
    assert_eq!(engine.depth(), MAX_LAYERS - 1);
    let expected = read_all(&mut engine);
    let path = fixture.child(&writer, "full.d0.cow", "drive-0.full.cow", false);
    let error = engine.switch_to(&path).unwrap_err();
    assert!(matches!(error, EngineError::ChainFull { .. }), "{error:?}");
    assert!(!header_of(&fixture.path(&writer)).sealed);
    assert_eq!(read_all(&mut engine), expected);
}

/// Writes the chain index of `head` from the maps of its chain.
fn write_index(fixture: &Fixture, chain: &[&str]) {
    let mut owners = vec![0u8; BLOCKS as usize];
    let mut inodes = Vec::new();
    for (k, name) in chain.iter().enumerate() {
        let file = File::open(fixture.path(name)).unwrap();
        inodes.push(file.metadata().unwrap().ino());
        let io = PositionalIo::new(file.try_clone().unwrap());
        let header = read_header(&io).unwrap();
        let map = load_sealed_map(&file, &io, &header).unwrap();
        for (block, ownership) in map.owned() {
            if owners[block as usize] == 0 {
                owners[block as usize] = match ownership {
                    Ownership::Zero => 255,
                    _ => (k + 1) as u8,
                };
            }
        }
    }
    let bytes = ChainIndex::encode(SIZE, &inodes, &owners).unwrap();
    fs::write(fixture.path(&format!("{}.index", chain[0])), bytes).unwrap();
}

#[test]
fn a_writer_over_sealed_deltas_attaches_their_index() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; 2 * B_LEN]).unwrap();
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    engine.switch_to(&child).unwrap();
    engine.write(B, &[2; B_LEN]).unwrap();
    engine.discard(4 * B, B).unwrap();
    let child = fixture.child("drive-0.1.cow", "c2.d0.cow", "drive-0.2.cow", false);
    engine.switch_to(&child).unwrap();
    let expected = read_all(&mut engine);
    drop(engine);
    fs::remove_file(fixture.path("drive")).unwrap();
    symlink(&child, fixture.path("drive")).unwrap();
    // No index: refused.
    let error = CowEngine::open(&fixture.path("drive"), fixture.options()).unwrap_err();
    assert!(matches!(error, EngineError::PathIo { .. }), "{error:?}");
    // The index of another chain: refused.
    write_index(&fixture, &["c2.d0.cow"]);
    let error = CowEngine::open(&fixture.path("drive"), fixture.options()).unwrap_err();
    assert!(matches!(error, EngineError::Index { .. }), "{error:?}");
    write_index(&fixture, &["c2.d0.cow", "c1.d0.cow"]);
    let mut engine = fixture.open();
    assert_eq!(engine.depth(), 2);
    assert_eq!(read_all(&mut engine), expected);
}

#[test]
fn a_rebase_switch_stands_on_the_files_the_names_give() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    engine.switch_to(&child).unwrap();
    engine.write(B, &[2; B_LEN]).unwrap();
    write_index(&fixture, &["c1.d0.cow"]);
    let child = fixture.child("drive-0.1.cow", "c2.d0.cow", "drive-0.2.cow", true);
    let expected = read_all(&mut engine);
    engine.switch_to(&child).unwrap();
    assert_eq!(engine.depth(), 2);
    assert_eq!(read_all(&mut engine), expected);
    // Without an index the rebase stands on what it read before.
    engine.write(2 * B, &[3; B_LEN]).unwrap();
    let child = fixture.child("drive-0.2.cow", "c3.d0.cow", "drive-0.3.cow", true);
    let expected = read_all(&mut engine);
    engine.switch_to(&child).unwrap();
    assert_eq!(engine.depth(), 3);
    assert_eq!(read_all(&mut engine), expected);
}

#[test]
fn a_rebase_never_stands_on_another_base() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    engine.switch_to(&child).unwrap();
    write_index(&fixture, &["c1.d0.cow"]);
    // Another file of the same size took the base's name.
    File::create(fixture.path("other"))
        .unwrap()
        .set_len(SIZE)
        .unwrap();
    fs::rename(fixture.path("other"), fixture.path("drive-0.base")).unwrap();
    let child = fixture.child("drive-0.1.cow", "c2.d0.cow", "drive-0.2.cow", true);
    let expected = read_all(&mut engine);
    engine.switch_to(&child).unwrap();
    assert_eq!(engine.depth(), 2);
    assert_eq!(read_all(&mut engine), expected);
}

#[test]
fn a_failed_payload_write_keeps_the_old_owner() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    fixture
        .faults
        .payload_write_errno
        .store(rustix::io::Errno::NOSPC.raw_os_error(), Ordering::Relaxed);
    let error = engine.write(0, &[1; B_LEN]).unwrap_err();
    assert!(error.is_no_space(), "{error:?}");
    assert!(engine.write(B + 512, &[1; 512]).is_err());
    assert_eq!(engine.ownership(0), Ownership::Inherit);
    assert_eq!(engine.ownership(1), Ownership::Inherit);
    fixture
        .faults
        .payload_write_errno
        .store(0, Ordering::Relaxed);
    assert_eq!(read_all(&mut engine), base_image(SIZE));
}

#[test]
fn a_failed_zero_reads_as_zero_and_makes_every_later_zero_write_again() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    fixture.faults.fail_punch.store(true, Ordering::Relaxed);
    assert!(engine.discard(0, B).is_err());
    let mut got = vec![1u8; B_LEN];
    engine.read(0, &mut got).unwrap();
    assert!(got.iter().all(|b| *b == 0));
    fixture.faults.fail_punch.store(false, Ordering::Relaxed);
    // Already zero, but a zero failed: it writes its map byte and punches again.
    let writes = fixture.faults.map_writes.load(Ordering::Relaxed);
    let punches = fixture.faults.punches.load(Ordering::Relaxed);
    engine.discard(0, B).unwrap();
    assert_eq!(
        fixture.faults.map_writes.load(Ordering::Relaxed),
        writes + 1
    );
    assert_eq!(fixture.faults.punches.load(Ordering::Relaxed), punches + 1);
    // A failed map write fails the zero too.
    fixture
        .faults
        .map_write_errno
        .store(rustix::io::Errno::IO.raw_os_error(), Ordering::Relaxed);
    assert!(engine.discard(5 * B, B).is_err());
    engine.read(5 * B, &mut got).unwrap();
    assert!(got.iter().all(|b| *b == 0));
}

#[test]
fn a_failed_sync_flush_makes_the_engine_fatal() {
    let fixture = Fixture::new(SIZE, |h| h.flush_policy = FlushPolicy::Sync);
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    engine.flush().unwrap();
    fixture.faults.fail_sync.store(true, Ordering::Relaxed);
    assert!(engine.flush().is_err());
    assert!(engine.is_fatal());
    assert!(matches!(
        engine.read(0, &mut [0; 512]),
        Err(EngineError::Fatal { .. })
    ));
    assert!(engine.seal().is_err());
    assert!(!header_of(&fixture.path("drive-0.cow")).sealed);
    // An order flush waits for nothing and never fails.
    let ordered = Fixture::new(SIZE, |_| {});
    let mut engine = ordered.open();
    ordered.faults.fail_sync.store(true, Ordering::Relaxed);
    engine.execute(EngineRequest::Flush).unwrap();
}

#[test]
fn a_short_read_fails_the_request_alone() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    fixture.faults.short_reads.store(true, Ordering::Relaxed);
    let error = engine.read(0, &mut [0; B_LEN]).unwrap_err();
    assert!(matches!(error, EngineError::Short { .. }), "{error:?}");
    fixture.faults.short_reads.store(false, Ordering::Relaxed);
    engine.read(0, &mut [0; B_LEN]).unwrap();
}

#[test]
fn a_small_write_allocates_its_chunk_ahead_once() {
    let fixture = Fixture::new(SIZE, |h| h.allocate_ahead = 3);
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 1);
    engine.write(B, &[1; B_LEN]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 1);
    // A write of a whole chunk allocates its own blocks.
    engine.write(8 * B, &[1; 8 * B_LEN]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 1);
    // A chunk that holds data is not allocated ahead.
    engine.write(9 * B, &[1; B_LEN]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 1);
    engine.write(16 * B + 512, &[1; 512]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 2);
    drop(engine);
    // Whatever the platform allocated, a reopen finds only the written blocks.
    let engine = fixture.open();
    assert_eq!(engine.ownership(2), Ownership::Inherit);
    assert_eq!(engine.ownership(17), Ownership::Inherit);
    assert_eq!(engine.ownership(16), Ownership::Data);
    // A page-cache payload never allocates ahead.
    let cached = Fixture::new(SIZE, |h| {
        h.allocate_ahead = 3;
        h.payload_cache = PayloadCache::PageCache;
    });
    let mut engine = cached.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    assert_eq!(cached.faults.allocations.load(Ordering::Relaxed), 0);
}

/// Runs `f` on each engine on a thread of its own, and gives the engines back.
fn on_threads<T: Send + 'static>(
    engines: Vec<CowEngine>,
    f: impl Fn(usize, &mut CowEngine) -> T + Send + Sync + Clone + 'static,
) -> Vec<(CowEngine, T)> {
    let handles: Vec<_> = engines
        .into_iter()
        .enumerate()
        .map(|(q, mut engine)| {
            let f = f.clone();
            std::thread::spawn(move || {
                let out = f(q, &mut engine);
                (engine, out)
            })
        })
        .collect();
    handles.into_iter().map(|h| h.join().unwrap()).collect()
}

#[test]
fn the_queues_of_a_drive_share_one_image_and_update_together() {
    let fixture = Fixture::new(SIZE, |_| {});
    let first = fixture.open();
    let mut engines = vec![first];
    for _ in 0..3 {
        let next = engines[0].attach().unwrap();
        engines.push(next);
    }
    assert_eq!(engines[0].engines(), 4);
    // Every queue writes 512 bytes of its own into each of blocks 0..8 (partial writes of one
    // block from four queues at once), whole blocks of its own, and a zero of its own.
    let start = Arc::new(Barrier::new(4));
    let engines: Vec<CowEngine> = on_threads(engines, move |q, engine| {
        start.wait();
        for round in 0..50u64 {
            for block in 0..8u64 {
                let at = block * B + (q as u64) * 1024;
                engine.write(at, &[q as u8 + 1; 512]).unwrap();
            }
            let own = 8 + q as u64 * 4 + round % 4;
            engine.write(own * B, &[q as u8 + 10; B_LEN]).unwrap();
            engine.discard((24 + q as u64) * B, B).unwrap();
        }
    })
    .into_iter()
    .map(|(engine, ())| engine)
    .collect();
    // Each queue joins the switch; the last to join applies it.
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    let update = DriveUpdate::Switch { child };
    let joined = on_threads(engines, move |_, engine| engine.join(&update).unwrap());
    let applied = joined
        .iter()
        .filter(|(_, o)| *o == UpdateOutcome::Applied)
        .count();
    assert_eq!(applied, 1);
    // Each leaves before its next request and writes into the child.
    let engines: Vec<CowEngine> = joined.into_iter().map(|(engine, _)| engine).collect();
    let mut engines: Vec<CowEngine> = on_threads(engines, |q, engine| {
        engine.leave();
        for block in 0..8u64 {
            let at = block * B + (q as u64) * 1024 + 512;
            engine.write(at, &[q as u8 + 100; 512]).unwrap();
        }
    })
    .into_iter()
    .map(|(engine, ())| engine)
    .collect();
    let mut engine = engines.remove(0);
    assert_eq!(engine.depth(), 1);
    let mut expected = base_image(SIZE);
    for block in 0..8usize {
        for q in 0..4usize {
            let at = block * B_LEN + q * 1024;
            expected[at..at + 512].fill(q as u8 + 1);
            expected[at + 512..at + 1024].fill(q as u8 + 100);
        }
    }
    for q in 0..4usize {
        for k in 0..4usize {
            let own = (8 + q * 4 + k) * B_LEN;
            expected[own..own + B_LEN].fill(q as u8 + 10);
        }
        let zero = (24 + q) * B_LEN;
        expected[zero..zero + B_LEN].fill(0);
    }
    assert_eq!(read_all(&mut engine), expected);
    drop(engines);
    drop(engine);
    // The sealed writer and the child, reopened, read the same.
    let mut reopened = CowEngine::open(&fixture.path("drive-0.1.cow"), fixture.options());
    if reopened.is_err() {
        // The child stands on the sealed writer, whose index a node writes; without one the
        // open is refused, and the content is checked through the sealed file instead.
        write_index(&fixture, &["c1.d0.cow"]);
        reopened = CowEngine::open(&fixture.path("drive-0.1.cow"), fixture.options());
    }
    assert_eq!(read_all(&mut reopened.unwrap()), expected);
}

#[test]
fn the_gate_refuses_a_lone_engine_and_a_round_left_before_it_applied() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut first = fixture.open();
    let mut second = first.attach().unwrap();
    let error = first.seal().unwrap_err();
    assert!(matches!(error, EngineError::Update { .. }), "{error:?}");
    // One joins; an attach is refused while an update is joined.
    assert_eq!(
        first.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Joined
    );
    assert!(first.attach().is_err());
    // It leaves before the update applied, taking its join back; the round waits for it
    // again.
    first.leave();
    assert_eq!(
        first.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Joined
    );
    assert_eq!(
        second.join(&DriveUpdate::Seal).unwrap(),
        UpdateOutcome::Applied
    );
    first.leave();
    second.leave();
    assert!(first.is_sealed() && second.is_sealed());
    drop(second);
    first.unseal().unwrap();
    first.write(0, &[1; 512]).unwrap();
}

#[test]
fn a_failed_seal_is_refused_and_the_next_seal_writes_again() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[1; B_LEN]).unwrap();
    fixture
        .faults
        .map_write_errno
        .store(rustix::io::Errno::NOSPC.raw_os_error(), Ordering::Relaxed);
    // The seal's map page write fails: the seal is refused and the engine runs on.
    assert!(engine.seal().is_err());
    assert!(!engine.is_sealed());
    fixture.faults.map_write_errno.store(0, Ordering::Relaxed);
    engine.write(B, &[2; B_LEN]).unwrap();
    engine.seal().unwrap();
    let file = File::open(fixture.path("drive-0.cow")).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    let map = load_sealed_map(&file, &io, &header_of(&fixture.path("drive-0.cow"))).unwrap();
    assert_eq!(map.get(0), Some(Ownership::Data));
    assert_eq!(map.get(1), Some(Ownership::Data));
}

#[test]
fn the_writer_file_follows_a_switch() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    let first = engine.writer_file().metadata().unwrap();
    assert_eq!(
        first.ino(),
        fs::metadata(fixture.path("drive-0.cow")).unwrap().ino()
    );
    let child = fixture.child("drive-0.cow", "drive-0.0.cow", "drive-0.1.cow", false);
    engine.switch_to(&child).unwrap();
    let second = engine.writer_file().metadata().unwrap();
    assert_eq!(second.ino(), fs::metadata(&child).unwrap().ino());
    assert_ne!(first.ino(), second.ino());
}

#[cfg(target_os = "linux")]
#[test]
fn a_direct_open_takes_the_alignment_it_inherits() {
    // A switch opens its child with the writer's alignment and asks the filesystem nothing.
    let dir = crate::testkit::extent_dir();
    let path = dir.path().join("writer.cow");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(1 << 20)
        .unwrap();
    let inherited = Align {
        memory: 512,
        offset: 512,
    };
    // A filesystem without direct I/O (tmpfs on older kernels) answers none either way.
    if let Some((_, align)) = super::direct::open(&path, Some(inherited)).unwrap() {
        assert_eq!((align.memory, align.offset), (512, 512));
    }
}

#[test]
fn a_multi_queue_drive_updates_twice_without_a_request_between() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut a = fixture.open();
    let mut b = a.attach().unwrap();
    a.write(0, &[1; B_LEN]).unwrap();
    // A seal both queues join; neither serves a request afterwards.
    assert_eq!(a.join(&DriveUpdate::Seal).unwrap(), UpdateOutcome::Joined);
    assert_eq!(b.join(&DriveUpdate::Seal).unwrap(), UpdateOutcome::Applied);
    assert!(a.is_sealed() || b.is_sealed());
    // The next update (a switch) joins on both all the same.
    let child = fixture.child("drive-0.cow", "c1.d0.cow", "drive-0.1.cow", false);
    let update = DriveUpdate::Switch {
        child: child.clone(),
    };
    let outcomes = [a.join(&update).unwrap(), b.join(&update).unwrap()];
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| **o == UpdateOutcome::Applied)
            .count(),
        1
    );
    // A queue that joined last time computes its update from the writer it served then: a
    // switch to the writer the drive serves now is that writer's seal.
    a.leave();
    a.write(B, &[2; B_LEN]).unwrap();
    assert_eq!(b.join(&DriveUpdate::Seal).unwrap(), UpdateOutcome::Joined);
    assert_eq!(
        a.join(&DriveUpdate::Switch { child }).unwrap(),
        UpdateOutcome::Applied
    );
    a.leave();
    b.leave();
    assert!(a.is_sealed() && b.is_sealed());
    let mut expected = base_image(SIZE);
    expected[..B_LEN].fill(1);
    expected[B_LEN..2 * B_LEN].fill(2);
    assert_eq!(read_all(&mut a), expected);
}

#[test]
fn an_aborted_round_does_not_wedge_the_next_update() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut a = fixture.open();
    let mut b = a.attach().unwrap();
    let mut c = a.attach().unwrap();
    // Two of three queues join; the VMM gives up on the third and resumes the queues.
    assert_eq!(a.join(&DriveUpdate::Seal).unwrap(), UpdateOutcome::Joined);
    assert_eq!(b.join(&DriveUpdate::Seal).unwrap(), UpdateOutcome::Joined);
    // One queue serves a request (it leaves the round); the other stays idle.
    a.write(0, &[3; B_LEN]).unwrap();
    c.write(B, &[4; B_LEN]).unwrap();
    // The next round goes through with every queue, the idle one included.
    let outcomes = [
        a.join(&DriveUpdate::Seal).unwrap(),
        b.join(&DriveUpdate::Seal).unwrap(),
        c.join(&DriveUpdate::Seal).unwrap(),
    ];
    assert_eq!(outcomes[2], UpdateOutcome::Applied);
    assert_eq!(outcomes[..2], [UpdateOutcome::Joined; 2]);
    for engine in [&mut a, &mut b, &mut c] {
        engine.leave();
        assert!(engine.is_sealed());
    }
}

#[test]
fn a_zero_over_a_failed_write_reads_zero_after_a_reopen() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    // A write of two blocks that finds no space after its first: the first block's payload is
    // allocated, its owner stays the parent's.
    fixture
        .faults
        .fail_payload_write_at
        .store(1, Ordering::Relaxed);
    let first = [0xD1; B_LEN];
    let second = [0xD2; B_LEN];
    let bufs = [IoSlice::new(&first), IoSlice::new(&second)];
    engine
        .execute(EngineRequest::Write {
            offset: 4 * B,
            bufs: &bufs,
        })
        .unwrap_err();
    fixture
        .faults
        .fail_payload_write_at
        .store(0, Ordering::Relaxed);
    assert_eq!(engine.ownership(4), Ownership::Inherit);
    // The guest zeroes both blocks: the zero must punch what the failed write allocated.
    let punches = fixture.faults.punches.load(Ordering::Relaxed);
    engine.discard(4 * B, 2 * B).unwrap();
    assert!(fixture.faults.punches.load(Ordering::Relaxed) > punches);
    let mut expected = base_image(SIZE);
    expected[4 * B_LEN..6 * B_LEN].fill(0);
    assert_eq!(read_all(&mut engine), expected);
    // A reopen, and the node's seal of the writer no engine holds, read the zero.
    drop(engine);
    let mut engine = fixture.open();
    assert_eq!(read_all(&mut engine), expected);
    drop(engine);
    let file = File::options()
        .read(true)
        .write(true)
        .open(fixture.path("drive-0.cow"))
        .unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    crate::file::seal_file(&file, &io).unwrap();
    let map = load_sealed_map(&file, &io, &header_of(&fixture.path("drive-0.cow"))).unwrap();
    assert_eq!(map.get(4), Some(Ownership::Zero));
    assert_eq!(map.get(5), Some(Ownership::Zero));
}

#[test]
fn an_unseal_reads_as_the_sealed_file_after_a_rebuild() {
    let fixture = Fixture::new(SIZE, |_| {});
    let mut engine = fixture.open();
    engine.write(0, &[0xA1; 4 * B_LEN]).unwrap();
    // A zero whose punch fails reads as zero, and the seal records it so.
    fixture.faults.fail_punch.store(true, Ordering::Relaxed);
    engine.discard(B, B).unwrap_err();
    fixture.faults.fail_punch.store(false, Ordering::Relaxed);
    // A write that fails after its first block leaves allocation under an inherited block.
    fixture.faults.fail_payload_write_at.store(
        fixture.faults.payload_writes.load(Ordering::Relaxed) + 1,
        Ordering::Relaxed,
    );
    let pieces = [[0xB1; B_LEN], [0xB2; B_LEN]];
    let bufs = [IoSlice::new(&pieces[0]), IoSlice::new(&pieces[1])];
    engine
        .execute(EngineRequest::Write {
            offset: 8 * B,
            bufs: &bufs,
        })
        .unwrap_err();
    fixture
        .faults
        .fail_payload_write_at
        .store(0, Ordering::Relaxed);
    let expected = read_all(&mut engine);
    assert!(expected[B_LEN..2 * B_LEN].iter().all(|b| *b == 0));
    assert_eq!(expected[8 * B_LEN], base_byte(8));
    engine.seal().unwrap();
    drop(engine);
    // The node gives the writer back unsealed: it reads as it did sealed, after a rebuild.
    let file = File::options()
        .read(true)
        .write(true)
        .open(fixture.path("drive-0.cow"))
        .unwrap();
    crate::file::unseal_file(&file, &PositionalIo::new(file.try_clone().unwrap())).unwrap();
    drop(file);
    let mut engine = fixture.open();
    assert_eq!(read_all(&mut engine), expected);
    // The engine's own unseal keeps that too.
    engine.seal().unwrap();
    engine.unseal().unwrap();
    drop(engine);
    let mut engine = fixture.open();
    assert_eq!(read_all(&mut engine), expected);
}

/// `SEEK_DATA` reports an unwritten extent as data once a read brought its pages into the page
/// cache (ext4 does): the rebuild must still find an allocated-ahead block unowned. Linux only:
/// it needs `fallocate` and `FS_IOC_FIEMAP`.
#[cfg(target_os = "linux")]
#[test]
fn an_unwritten_chunk_read_into_the_page_cache_rebuilds_unowned() {
    let fixture = Fixture::new(SIZE, |h| h.allocate_ahead = 3);
    let mut engine = fixture.open();
    engine.write(B, &[0x42; B_LEN]).unwrap();
    assert_eq!(fixture.faults.allocations.load(Ordering::Relaxed), 1);
    drop(engine);
    // A buffered read of the whole chunk's payload pulls the unwritten blocks into the cache.
    let header = header_of(&fixture.path("drive-0.cow"));
    let file = File::open(fixture.path("drive-0.cow")).unwrap();
    let mut chunk = vec![0u8; 8 * B_LEN];
    file.read_exact_at(&mut chunk, header.payload_offset())
        .unwrap();
    assert!(chunk[..B_LEN].iter().all(|b| *b == 0));
    let mut engine = fixture.open();
    for block in 0..8 {
        let expected = if block == 1 {
            Ownership::Data
        } else {
            Ownership::Inherit
        };
        assert_eq!(engine.ownership(block), expected, "block {block}");
    }
    let mut expected = base_image(SIZE);
    expected[B_LEN..2 * B_LEN].fill(0x42);
    assert_eq!(read_all(&mut engine), expected);
    // The node's seal of the writer finds the same.
    drop(engine);
    let file = File::options()
        .read(true)
        .write(true)
        .open(fixture.path("drive-0.cow"))
        .unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    crate::file::seal_file(&file, &io).unwrap();
    let map = load_sealed_map(&file, &io, &header_of(&fixture.path("drive-0.cow"))).unwrap();
    assert_eq!(map.get(0), Some(Ownership::Inherit));
    assert_eq!(map.get(1), Some(Ownership::Data));
    assert_eq!(map.get(2), Some(Ownership::Inherit));
}

#[test]
fn a_writer_over_a_remote_part_reads_the_part_s_blocks_from_its_device() {
    let fixture = Fixture::new(SIZE, |header| {
        header.parent_kind = ParentKind::SealedDelta;
        header.parent_name = "part.m.cow".to_owned();
    });
    // The part owns blocks 4..6 as data, 6 as zero and 9 as data: its device packs 4..7 at 0
    // and 9 at 3.
    let mut map = crate::OwnershipMap::new(SIZE).unwrap();
    map.set_range(4..6, Ownership::Data).unwrap();
    map.set_range(6..7, Ownership::Zero).unwrap();
    map.set_range(9..10, Ownership::Data).unwrap();
    let mut header = writer_header(ParentKind::RawFile, "drive-0.base", SIZE);
    header.sealed = true;
    header.part_kind = PartKind::RemoteDescriptor;
    header.remote = Some(crate::delta::RemotePart {
        digest: [7; 32],
        first: 1,
        last: 2,
    });
    crate::file::write_descriptor(&fixture.path("part.m.cow"), &header, &map).unwrap();
    write_index(&fixture, &["part.m.cow"]);
    let device = File::create(fixture.path(&crate::delta::part_device_name(0))).unwrap();
    for (at, byte) in [(0u64, 0xA4u8), (1, 0xA5), (2, 0), (3, 0xA9)] {
        device.write_all_at(&[byte; B_LEN], at * B).unwrap();
    }
    let mut engine = fixture.open();
    let mut expected = base_image(SIZE);
    expected[4 * B_LEN..5 * B_LEN].fill(0xA4);
    expected[5 * B_LEN..6 * B_LEN].fill(0xA5);
    expected[6 * B_LEN..7 * B_LEN].fill(0);
    expected[9 * B_LEN..10 * B_LEN].fill(0xA9);
    assert_eq!(read_all(&mut engine), expected);
    // A partial write over a part's block merges the block the device holds.
    engine.write(9 * B + 512, &[0xEE; 512]).unwrap();
    let mut block = vec![0u8; B_LEN];
    engine.read(9 * B, &mut block).unwrap();
    assert!(block[..512].iter().all(|b| *b == 0xA9));
    assert!(block[512..1024].iter().all(|b| *b == 0xEE));
}

#[test]
fn a_remote_part_with_no_device_beside_it_is_refused() {
    let fixture = Fixture::new(SIZE, |header| {
        header.parent_kind = ParentKind::SealedDelta;
        header.parent_name = "part.m.cow".to_owned();
    });
    let mut map = crate::OwnershipMap::new(SIZE).unwrap();
    map.set_range(4..6, Ownership::Data).unwrap();
    let mut header = writer_header(ParentKind::RawFile, "drive-0.base", SIZE);
    header.sealed = true;
    header.part_kind = PartKind::RemoteDescriptor;
    header.remote = Some(crate::delta::RemotePart {
        digest: [7; 32],
        first: 1,
        last: 2,
    });
    crate::file::write_descriptor(&fixture.path("part.m.cow"), &header, &map).unwrap();
    write_index(&fixture, &["part.m.cow"]);
    assert!(CowEngine::open(&fixture.path("drive"), fixture.options()).is_err());
}
