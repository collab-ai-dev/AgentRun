//! The engine at every commit point. A process that dies after its k-th write, punch or
//! allocation leaves on disk what those calls wrote, in program order (the page cache keeps
//! that order for a process that dies), and the call it died in wrote a whole-page prefix of its
//! bytes (the kernel checks for a fatal signal between pages). Recovery is what a node does: it
//! reopens the writer, seals it where no engine holds it, or gives a sealed writer back.
//!
//! Invariants after every crash: every acknowledged change reads back; each block of the change
//! in flight reads as before it or as after it; a writer that recovery seals decodes and reads
//! as the writer did; an unseal reads as the sealed file did; and a writer recovered from a crash
//! takes further changes that survive a reopen.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::{self, File};
use std::io::{self, IoSlice};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use agentrun_block_sys::ExtentCopy;
use agentrun_cow::delta::{
    BLOCK, FlushPolicy, ParentKind, PartKind, PayloadCache, RawFile, SealedDelta,
};
use agentrun_cow::file::{create_delta, read_header, seal_file, unseal_file};
use agentrun_cow::{
    BlockSource, Chain, CowEngine, DeltaHeader, DriveUpdate, EngineOptions, EngineRequest, FileIo,
    FileRole, IoFactory, PositionalIo, UpdateOutcome,
};

const B: usize = BLOCK as usize;
const BLOCKS: u64 = 48;
const SIZE: u64 = BLOCKS * BLOCK;
/// How long an open waits for the writer's lock: a node's writer open waits as long.
const LOCK_WAIT: Duration = Duration::from_secs(1);

/// The calls a process may still make before it dies; negative for no limit.
#[derive(Debug)]
struct Budget {
    left: AtomicI64,
    /// How many whole pages the call that dies writes, at most.
    torn_pages: AtomicI64,
}

impl Budget {
    fn unlimited() -> Arc<Self> {
        Arc::new(Budget {
            left: AtomicI64::new(-1),
            torn_pages: AtomicI64::new(0),
        })
    }

    /// Takes one call: `Some(())` to run it whole, `None` when the process dies in it.
    fn take(&self) -> Option<()> {
        let left = self.left.load(Ordering::SeqCst);
        if left < 0 {
            return Some(());
        }
        if left == 0 {
            return None;
        }
        self.left.store(left - 1, Ordering::SeqCst);
        Some(())
    }

    fn dead(&self) -> bool {
        self.left.load(Ordering::SeqCst) == 0
    }
}

fn died() -> io::Error {
    io::Error::from_raw_os_error(rustix::io::Errno::IO.raw_os_error())
}

#[derive(Debug)]
struct CrashIo {
    inner: PositionalIo,
    budget: Arc<Budget>,
}

impl FileIo for CrashIo {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        if self.budget.dead() {
            return Err(died());
        }
        self.inner.read_at(buf, offset)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
        if self.budget.take().is_some() {
            return self.inner.write_at(buf, offset);
        }
        // The call it died in: a prefix that ends on a page boundary of the file.
        let pages = self.budget.torn_pages.load(Ordering::SeqCst).max(0) as u64;
        let end = (offset / BLOCK + pages) * BLOCK;
        let len = end.saturating_sub(offset).min(buf.len() as u64) as usize;
        if len > 0 {
            self.inner.write_at(&buf[..len], offset)?;
        }
        Err(died())
    }

    fn punch_hole(&self, offset: u64, len: u64) -> io::Result<()> {
        self.budget.take().ok_or_else(died)?;
        self.inner.punch_hole(offset, len)
    }

    fn allocate(&self, offset: u64, len: u64) -> io::Result<()> {
        self.budget.take().ok_or_else(died)?;
        self.inner.allocate(offset, len)
    }

    fn sync_data(&self) -> io::Result<()> {
        self.budget.take().ok_or_else(died)?;
        self.inner.sync_data()
    }
}

#[derive(Debug)]
struct CrashFactory(Arc<Budget>);

impl IoFactory for CrashFactory {
    fn wrap(&self, file: File, _role: FileRole) -> Arc<dyn FileIo> {
        Arc::new(CrashIo {
            inner: PositionalIo::new(file),
            budget: self.0.clone(),
        })
    }
}

/// A small deterministic generator, so a failure names its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn base_byte(block: u64) -> u8 {
    (block * 5 + 0x31) as u8
}

struct Disk {
    dir: tempfile::TempDir,
    base: Vec<u8>,
}

/// A scratch directory on a filesystem that maps a file's extents: a writer that allocates ahead
/// reads its written allocation by them.
fn extent_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(agentrun_block_sys::test_support::extent_scratch_root().unwrap()).unwrap()
}

impl Disk {
    fn new(allocate_ahead: u8, payload_cache: PayloadCache) -> Self {
        let dir = extent_dir();
        let mut base = vec![0u8; SIZE as usize];
        for block in 0..BLOCKS {
            base[block as usize * B..(block as usize + 1) * B].fill(base_byte(block));
        }
        fs::write(dir.path().join("drive-0.base"), &base).unwrap();
        let header = DeltaHeader {
            size: SIZE,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "drive-0.base".to_owned(),
            flush_policy: FlushPolicy::Order,
            payload_cache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead,
            rebase: false,
            remote: None,
        };
        create_delta(&dir.path().join("drive-0.cow"), &header).unwrap();
        symlink(dir.path().join("drive-0.cow"), dir.path().join("drive")).unwrap();
        Disk { dir, base }
    }

    fn writer(&self) -> PathBuf {
        self.dir.path().join("drive-0.cow")
    }

    /// Opens the drive as a process that starts after the last one died: waiting for the
    /// writer's lock as a node's open does, since the kernel may release a closed descriptor's
    /// lock a moment after its close returns. A writer the test leaks still fails the open.
    fn open(&self, budget: &Arc<Budget>) -> CowEngine {
        CowEngine::open(
            &self.dir.path().join("drive"),
            EngineOptions {
                factory: Arc::new(CrashFactory(budget.clone())),
                lock_wait: LOCK_WAIT,
                ..EngineOptions::default()
            },
        )
        .unwrap()
    }

    fn sealed(&self) -> bool {
        read_header(&PositionalIo::new(File::open(self.writer()).unwrap()))
            .unwrap()
            .sealed
    }

    /// The writer's content through the sealed-file reader.
    fn read_sealed(&self) -> Vec<u8> {
        let bytes = fs::read(self.writer()).unwrap();
        let delta = SealedDelta::decode(&bytes).unwrap();
        let base = RawFile::new(&self.base, SIZE).unwrap();
        let chain = Chain::new(vec![delta], &base).unwrap();
        let mut out = vec![0u8; SIZE as usize];
        for block in 0..BLOCKS {
            let mut buf = [0u8; B];
            chain.read_block(block, &mut buf).unwrap();
            out[block as usize * B..(block as usize + 1) * B].copy_from_slice(&buf);
        }
        out
    }
}

fn read_all(engine: &mut CowEngine) -> Vec<u8> {
    let mut out = vec![0u8; SIZE as usize];
    engine.read(0, &mut out).unwrap();
    out
}

fn open_rw(path: &Path) -> (File, PositionalIo) {
    let file = File::options().read(true).write(true).open(path).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    (file, io)
}

/// The bytes a change writes: its offset and its new bytes.
type Change = (u64, Vec<u8>);

/// One change of the workload.
#[derive(Clone, Debug)]
enum Op {
    Write {
        offset: u64,
        len: u64,
        byte: u8,
    },
    /// Two segments of one request.
    Write2 {
        offset: u64,
        first: u64,
        second: u64,
        byte: u8,
    },
    Zero {
        offset: u64,
        len: u64,
    },
    Flush,
    SealUnseal,
}

impl Op {
    fn random(rng: &mut Rng) -> Op {
        let sector = 512;
        match rng.below(10) {
            0..=2 => {
                let blocks = 1 + rng.below(4);
                Op::Write {
                    offset: rng.below(BLOCKS - blocks) * BLOCK,
                    len: blocks * BLOCK,
                    byte: 1 + rng.below(250) as u8,
                }
            }
            3..=4 => {
                let offset = rng.below(SIZE / sector - 32) * sector;
                Op::Write {
                    offset,
                    len: (1 + rng.below(24)) * sector,
                    byte: 1 + rng.below(250) as u8,
                }
            }
            5 => {
                let first = (1 + rng.below(3)) * BLOCK;
                let second = (1 + rng.below(3)) * BLOCK;
                Op::Write2 {
                    offset: rng.below(BLOCKS - 6) * BLOCK,
                    first,
                    second,
                    byte: 1 + rng.below(250) as u8,
                }
            }
            6 => {
                let blocks = 1 + rng.below(6);
                Op::Zero {
                    offset: rng.below(BLOCKS - blocks) * BLOCK,
                    len: blocks * BLOCK,
                }
            }
            7 => Op::Zero {
                offset: rng.below(SIZE / sector - 40) * sector,
                len: (1 + rng.below(32)) * sector,
            },
            8 => Op::Flush,
            _ => Op::SealUnseal,
        }
    }

    /// The bytes it changes: (offset, new bytes).
    fn effect(&self) -> Option<Change> {
        match *self {
            Op::Write { offset, len, byte } => Some((offset, vec![byte; len as usize])),
            Op::Write2 {
                offset,
                first,
                second,
                byte,
            } => {
                let mut bytes = vec![byte; first as usize];
                bytes.extend(vec![byte.wrapping_add(1); second as usize]);
                Some((offset, bytes))
            }
            Op::Zero { offset, len } => Some((offset, vec![0; len as usize])),
            Op::Flush | Op::SealUnseal => None,
        }
    }

    fn run(&self, engine: &mut CowEngine) -> Result<(), agentrun_cow::EngineError> {
        match *self {
            Op::Write { offset, len, byte } => {
                engine.write(offset, &vec![byte; len as usize]).map(drop)
            }
            Op::Write2 {
                offset,
                first,
                second,
                byte,
            } => {
                let a = vec![byte; first as usize];
                let b = vec![byte.wrapping_add(1); second as usize];
                let bufs = [IoSlice::new(&a), IoSlice::new(&b)];
                engine
                    .execute(EngineRequest::Write {
                        offset,
                        bufs: &bufs,
                    })
                    .map(drop)
            }
            Op::Zero { offset, len } => engine.discard(offset, len).map(drop),
            Op::Flush => engine.flush(),
            Op::SealUnseal => engine.seal().and_then(|()| engine.unseal()),
        }
    }
}

/// Checks `found` against the committed image, allowing each block of the change in flight
/// to read as before or as after it.
fn check(found: &[u8], committed: &[u8], inflight: Option<&Change>, what: &str) {
    let mut after = committed.to_vec();
    if let Some((offset, bytes)) = inflight {
        after[*offset as usize..*offset as usize + bytes.len()].copy_from_slice(bytes);
    }
    for block in 0..BLOCKS as usize {
        let range = block * B..(block + 1) * B;
        let got = &found[range.clone()];
        assert!(
            got == &committed[range.clone()] || got == &after[range],
            "{what}: block {block} reads neither as before nor as after the change in flight"
        );
    }
}

/// Runs `ops` on two engines of one image, alternately, dying after `budget` calls; returns
/// the committed image and the change in flight.
fn run_until_death(
    disk: &Disk,
    ops: &[Op],
    budget: i64,
    torn_pages: i64,
) -> (Vec<u8>, Option<Change>, bool) {
    let calls = Budget::unlimited();
    let mut first = disk.open(&calls);
    let mut second = first.attach().unwrap();
    calls.torn_pages.store(torn_pages, Ordering::SeqCst);
    calls.left.store(budget, Ordering::SeqCst);
    let mut committed = disk.base.clone();
    for (i, op) in ops.iter().enumerate() {
        let result = match op {
            // An update joins every engine of the image; the last to join applies it.
            Op::SealUnseal => update(&mut first, &mut second, &DriveUpdate::Seal)
                .and_then(|()| update(&mut first, &mut second, &DriveUpdate::Unseal)),
            _ if i % 2 == 0 => op.run(&mut first),
            _ => op.run(&mut second),
        };
        match result {
            Ok(()) => {
                if let Some((offset, bytes)) = op.effect() {
                    committed[offset as usize..offset as usize + bytes.len()]
                        .copy_from_slice(&bytes);
                }
            }
            Err(_) if calls.dead() => return (committed, op.effect(), true),
            Err(error) => panic!("op {i} {op:?} failed before the process died: {error:?}"),
        }
    }
    (committed, None, false)
}

/// Both engines join `update`; the second applies it.
fn update(
    first: &mut CowEngine,
    second: &mut CowEngine,
    update: &DriveUpdate,
) -> Result<(), agentrun_cow::EngineError> {
    first.join(update)?;
    let applied = second.join(update)?;
    assert_eq!(applied, UpdateOutcome::Applied);
    first.leave();
    second.leave();
    Ok(())
}

/// What recovery finds and does, and the invariants it keeps.
fn recover_and_check(disk: &Disk, committed: &[u8], inflight: Option<&Change>, seed: u64) {
    let what = format!("seed {seed}");
    let unlimited = Budget::unlimited();
    let found = if disk.sealed() {
        // Died between a seal and its unseal: the sealed file reads as the writer did, and the
        // node gives it back unsealed.
        let sealed = disk.read_sealed();
        check(&sealed, committed, inflight, &format!("{what}, sealed"));
        let (file, io) = open_rw(&disk.writer());
        unseal_file(&file, &io).unwrap();
        let mut engine = disk.open(&unlimited);
        let unsealed = read_all(&mut engine);
        assert_eq!(unsealed, sealed, "{what}: an unseal changed the content");
        unsealed
    } else {
        let mut engine = disk.open(&unlimited);
        let found = read_all(&mut engine);
        check(&found, committed, inflight, &format!("{what}, reopened"));
        found
    };
    // The recovered writer takes more changes, which survive a reopen and a node's seal.
    let mut expected = found;
    {
        let mut engine = disk.open(&unlimited);
        engine.discard(2 * BLOCK, 3 * BLOCK).unwrap();
        engine.write(10 * BLOCK + 512, &[0x5A; 1024]).unwrap();
        engine.write(20 * BLOCK, &[0x6B; 2 * B]).unwrap();
    }
    expected[2 * B..5 * B].fill(0);
    expected[10 * B + 512..10 * B + 1536].fill(0x5A);
    expected[20 * B..22 * B].fill(0x6B);
    let mut engine = disk.open(&unlimited);
    assert_eq!(read_all(&mut engine), expected, "{what}: after recovery");
    drop(engine);
    let (file, io) = open_rw(&disk.writer());
    seal_file(&file, &io).unwrap();
    assert_eq!(disk.read_sealed(), expected, "{what}: the node's seal");
}

fn crash_everywhere(allocate_ahead: u8, payload_cache: PayloadCache, seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let ops: Vec<Op> = (0..24).map(|_| Op::random(&mut rng)).collect();
        // Count the calls of a whole run, then die after each of them in turn.
        let calls = count_calls(&ops, allocate_ahead, payload_cache);
        for budget in 0..=calls {
            let torn = (budget as u64 + seed) % 3;
            let disk = Disk::new(allocate_ahead, payload_cache);
            let (committed, inflight, _) = run_until_death(&disk, &ops, budget, torn as i64);
            recover_and_check(&disk, &committed, inflight.as_ref(), seed);
        }
    }
}

/// The calls a whole run of `ops` makes.
fn count_calls(ops: &[Op], allocate_ahead: u8, payload_cache: PayloadCache) -> i64 {
    // Raise the budget until a run no longer dies.
    let mut budget = 0;
    loop {
        let disk = Disk::new(allocate_ahead, payload_cache);
        let (_, _, died) = run_until_death(&disk, ops, budget, 0);
        if !died {
            return budget;
        }
        budget += 1;
    }
}

#[test]
fn a_writer_recovers_from_a_death_at_every_call() {
    crash_everywhere(0, PayloadCache::Direct, 1..9);
}

#[test]
fn a_writer_that_allocates_ahead_recovers_from_a_death_at_every_call() {
    crash_everywhere(3, PayloadCache::Direct, 20..26);
}

#[test]
fn a_page_cache_writer_recovers_from_a_death_at_every_call() {
    crash_everywhere(0, PayloadCache::PageCache, 40..44);
}

/// A node's seal and unseal of a writer no engine holds, dying at each call.
#[test]
fn a_node_seal_and_unseal_recover_from_a_death_at_every_call() {
    for seed in 60..64u64 {
        let mut rng = Rng(seed | 1);
        let ops: Vec<Op> = (0..16)
            .map(|_| Op::random(&mut rng))
            .filter(|op| !matches!(op, Op::SealUnseal))
            .collect();
        let disk = Disk::new(0, PayloadCache::Direct);
        let (expected, _, _) = run_until_death(&disk, &ops, -1, 0);
        let writer = disk.writer();
        // The writer as the engines left it, its holes kept.
        let pristine = disk.dir.path().join("pristine");
        ExtentCopy::new().copy_to(&writer, &pristine).unwrap();
        for budget in 0.. {
            fs::remove_file(&writer).unwrap();
            ExtentCopy::new().copy_to(&pristine, &writer).unwrap();
            let calls = Budget::unlimited();
            calls.left.store(budget, Ordering::SeqCst);
            calls.torn_pages.store(budget % 2, Ordering::SeqCst);
            let (file, inner) = open_rw(&writer);
            let io = CrashIo {
                inner,
                budget: calls.clone(),
            };
            let sealed = seal_file(&file, &io);
            drop(file);
            // Recovery seals again; the sealed file reads as the writer did.
            let (file, io) = open_rw(&writer);
            seal_file(&file, &io).unwrap();
            assert_eq!(
                disk.read_sealed(),
                expected,
                "seed {seed}: seal, budget {budget}"
            );
            // An unseal dying at each call: the file reads the same sealed or unsealed.
            let calls = Budget::unlimited();
            calls.left.store(budget, Ordering::SeqCst);
            let io = CrashIo {
                inner: PositionalIo::new(file.try_clone().unwrap()),
                budget: calls,
            };
            let unsealed = unseal_file(&file, &io);
            if disk.sealed() {
                assert_eq!(disk.read_sealed(), expected, "seed {seed}: unseal {budget}");
            }
            let (file, io) = open_rw(&writer);
            unseal_file(&file, &io).unwrap();
            let mut engine = disk.open(&Budget::unlimited());
            assert_eq!(
                read_all(&mut engine),
                expected,
                "seed {seed}: unsealed {budget}"
            );
            if sealed.is_ok() && unsealed.is_ok() {
                break;
            }
        }
    }
}
