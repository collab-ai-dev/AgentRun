//! The engine a VMM runs over a local delta: reads through the chain, writes with copy-on-write
//! into the writer, owned zeros, flushes, the hold of the blocks a change runs on when several
//! queues share one image, allocate-ahead, and the drive updates (seal, switch to a new writer,
//! unseal) that every queue's engine joins.
//!
//! A drive's first queue opens the image ([`CowEngine::open`]); each other queue attaches to it
//! ([`CowEngine::attach`]) and runs its own engine on its own thread. An engine runs one request
//! at a time ([`CowEngine::execute`]), so its requests start and end in arrival order; the
//! engines of one image share its files and its live map, and hold the blocks of their changes
//! in it. Every kernel call goes through [`FileIo`], one call in flight per request: positional
//! calls on every platform ([`PositionalFactory`]), or a ring per queue thread on Linux
//! (`uring::UringFactory`).

mod allocate;
mod below;
pub(crate) mod error;
mod gate;
pub mod io;
mod live;
mod mapping;
#[cfg(target_os = "linux")]
pub mod uring;

use std::fs::{self, File};
use std::io::{IoSlice, IoSliceMut};
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use snafu::{OptionExt, ResultExt, ensure};

pub use allocate::{AllocateAhead, RECENT_CHUNKS};
pub use error::{EngineError, Result};
pub use io::{FileIo, FileRole, IoFactory, PositionalFactory, PositionalIo};

use self::below::{Below, Layer, Source, attach_below, clone};
use self::error::{
    ChainFullSnafu, FatalSnafu, FileSnafu, IoSnafu, PathIoSnafu, RequestSnafu, SealedSnafu,
    UpdateSnafu,
};
use self::gate::{Gate, Joined};
use self::live::{Hold, LiveMap};
use crate::delta::{
    BLOCK, DeltaHeader, DeltaLayout, FlushPolicy, HEADER, MAX_LAYERS, Ownership, ParentKind,
    PayloadCache,
};
use crate::file::{
    check_length, check_writer, clear_stray, lock_exclusive, read_full, rebuild_writer_map, unlock,
    write_full, write_map_pages, write_seal_tail, write_unseal,
};

/// Every request's offset and length are multiples of this.
pub const SECTOR: u64 = 512;
/// The largest discard or write-zeroes request: it runs whole on its queue's thread.
pub const MAX_ZERO: u64 = 128 << 20;
/// The wait of a change whose blocks another change holds, before it tries again: about one
/// direct write of a block, which is about as long as the holder has left.
pub const HOLD_RETRY: Duration = Duration::from_micros(20);

const B: u64 = BLOCK;
const B_LEN: usize = BLOCK as usize;
/// The map bytes of a zero's blocks, written as they are: one `zero` byte per block.
static ZERO_RECORD: [u8; 32 << 10] = [Ownership::Zero.as_byte(); 32 << 10];
/// The map bytes of a data write's blocks where the map records data writes too.
static DATA_RECORD: [u8; 32 << 10] = [Ownership::Data.as_byte(); 32 << 10];

/// How an engine opens and runs.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    /// Wraps each file the engine opens into the I/O it issues.
    pub factory: Arc<dyn IoFactory>,
    /// Hold blocks even with one engine: a drive that shares its image at open.
    pub always_hold: bool,
    /// The wait of a change whose blocks another change holds.
    pub hold_retry: Duration,
    /// How long an open waits for the writer's lock; zero tries once.
    pub lock_wait: Duration,
}

impl Default for EngineOptions {
    fn default() -> Self {
        EngineOptions {
            factory: Arc::new(PositionalFactory),
            always_hold: false,
            hold_retry: HOLD_RETRY,
            lock_wait: Duration::ZERO,
        }
    }
}

/// A request of a drive's queue.
#[derive(Debug)]
pub enum EngineRequest<'r, 'b> {
    /// `IN`: read into the guest's buffers.
    Read {
        offset: u64,
        bufs: &'r mut [IoSliceMut<'b>],
    },
    /// `OUT`: write from the guest's buffers.
    Write {
        offset: u64,
        bufs: &'r [IoSlice<'b>],
    },
    /// `DISCARD`: an owned zero of the range.
    Discard { offset: u64, len: u64 },
    /// `WRITE_ZEROES`: an owned zero of the range.
    WriteZeroes { offset: u64, len: u64 },
    /// `FLUSH`.
    Flush,
}

/// An update of a drive that every engine of the image joins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriveUpdate {
    /// Seal the writer where it is.
    Seal,
    /// Seal the writer and serve the child delta at this path, made over it.
    Switch { child: PathBuf },
    /// Give back a writer this engine sealed, unsealed.
    Unseal,
}

/// What a join of an update did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// This engine joined; another engine applies the update when every one has joined.
    Joined,
    /// This engine was the last to join and applied the update.
    Applied,
}

/// Direct I/O alignment of the writer's payload.
#[derive(Clone, Copy, Debug)]
struct Align {
    memory: u64,
    offset: u64,
}

/// The writer an image serves.
#[derive(Debug)]
struct WriterFile {
    path: PathBuf,
    dir: PathBuf,
    /// The descriptor that holds the writer's lock.
    lock: File,
    io: Arc<dyn FileIo>,
    direct: Option<(Arc<dyn FileIo>, Align)>,
    device: u64,
    inode: u64,
    /// The writer's header, unsealed.
    header: DeltaHeader,
}

/// One writer and the chain below it: what every engine of the image serves until a switch.
#[derive(Debug)]
struct Generation {
    number: u64,
    writer: WriterFile,
    layout: DeltaLayout,
    map: LiveMap,
    below: Below,
    /// The engine sealed the writer in place.
    sealed: AtomicBool,
}

/// Where a block reads from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    Writer,
    Below(Source),
}

impl Generation {
    fn from(&self, block: u64) -> Result<From> {
        Ok(match self.map.get(block) {
            Ownership::Data => From::Writer,
            Ownership::Zero => From::Below(Source::Zero),
            Ownership::Inherit => From::Below(self.below.source(block)?),
        })
    }

    /// The writer's payload descriptor for a transfer of `len` bytes at `memory` to or from
    /// file offset `offset`: the direct one where both meet its alignment.
    fn payload_io(&self, memory: usize, len: usize, offset: u64) -> &dyn FileIo {
        match &self.writer.direct {
            Some((direct, align))
                if offset.is_multiple_of(align.offset)
                    && (len as u64).is_multiple_of(align.offset)
                    && (memory as u64).is_multiple_of(align.memory) =>
            {
                direct.as_ref()
            }
            _ => self.writer.io.as_ref(),
        }
    }

    /// Reads `buf.len()` bytes at disk offset `at`, all from `from`.
    fn read_from(&self, from: From, buf: &mut [u8], at: u64) -> Result<()> {
        match from {
            From::Writer => {
                let offset = self.layout.payload_offset + at;
                let io = self.payload_io(buf.as_ptr() as usize, buf.len(), offset);
                read_full(io, buf, offset, "read the writer's payload")
            }
            From::Below(Source::Zero) => {
                buf.fill(0);
                Ok(())
            }
            From::Below(Source::Layer(i)) => {
                let layer = self.below.layers().get(i).context(FileSnafu {
                    reason: "a block's owner is past the chain",
                })?;
                read_full(
                    layer.io.as_ref(),
                    buf,
                    layer.offset_of(at)?,
                    "read a sealed delta",
                )
            }
            From::Below(Source::Base) => {
                read_full(self.below.base().as_ref(), buf, at, "read the base")
            }
        }
    }

    /// Writes `buf` to the writer's payload at disk offset `at`.
    fn write_payload(&self, buf: &[u8], at: u64) -> Result<()> {
        let offset = self.layout.payload_offset + at;
        let io = self.payload_io(buf.as_ptr() as usize, buf.len(), offset);
        write_full(io, buf, offset, "write the writer's payload")
    }

    /// Writes `record`'s byte as the map byte of each block of `blocks`, never a whole map page:
    /// two queues' records in one page lose nothing of each other.
    fn record(&self, record: &[u8], blocks: Range<u64>, op: &'static str) -> Result<()> {
        let mut first = blocks.start;
        while first < blocks.end {
            let n = (blocks.end - first).min(record.len() as u64);
            write_full(
                self.writer.io.as_ref(),
                &record[..n as usize],
                HEADER + first,
                op,
            )?;
            first += n;
        }
        Ok(())
    }

    /// Records `blocks` as written where the platform's allocation does not.
    fn record_data(&self, blocks: Range<u64>) -> Result<()> {
        if crate::file::RECORDS_DATA {
            self.record(&DATA_RECORD, blocks, "record a write in the writer's map")?;
        }
        Ok(())
    }

    /// Reads block `block` from its current owner, the writer's own payload included.
    fn read_block(&self, block: u64, out: &mut [u8]) -> Result<()> {
        let from = self.from(block)?;
        self.read_from(from, out, block * B)
    }
}

/// The state the engines of one drive share.
#[derive(Debug)]
struct Image {
    gate: Gate,
    current: RwLock<Arc<Generation>>,
    /// A zero or a data write failed after it may have reached the payload: a block that is not
    /// `data` may hold allocated payload, which a rebuilt map would read as data. Every later
    /// zero writes its map bytes and punches again, and an unseal punches such blocks.
    stray: AtomicBool,
    /// A sync failed: every request fails, and no update runs.
    fatal: AtomicBool,
    /// Counts the updates applied or failed, so a leaving engine knows whether its update ran.
    updates: AtomicU64,
    generations: AtomicU64,
    options: EngineOptions,
}

impl Image {
    fn current(&self) -> Arc<Generation> {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn holds(&self) -> bool {
        self.options.always_hold || self.gate.attached() > 1
    }
}

/// A hold of blocks, released when dropped.
struct HoldGuard<'a> {
    map: &'a LiveMap,
    blocks: Range<u64>,
    hold: Hold,
    active: bool,
}

impl<'a> HoldGuard<'a> {
    /// Holds `blocks` of `map`, waiting while another change holds any of them; takes no hold
    /// where the image has one engine.
    fn take(image: &Image, map: &'a LiveMap, blocks: Range<u64>, hold: Hold) -> Self {
        let active = image.holds();
        if active {
            while !map.try_hold(blocks.clone(), hold) {
                std::thread::sleep(image.options.hold_retry);
            }
        }
        HoldGuard {
            map,
            blocks,
            hold,
            active,
        }
    }
}

impl Drop for HoldGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            self.map.release(self.blocks.clone(), self.hold);
        }
    }
}

/// The engine of one queue of a drive.
#[derive(Debug)]
pub struct CowEngine {
    image: Arc<Image>,
    generation: Arc<Generation>,
    allocate: Option<AllocateAhead>,
    /// Three blocks, two of them aligned for direct I/O: the edges of a partial write.
    scratch: Box<[u8]>,
    /// The update count when this engine joined an update it has not left.
    joined: Option<u64>,
}

impl CowEngine {
    /// Opens the writer that `drive` (a symlink in the VM's run directory) points at: takes its
    /// lock, rebuilds its map from its allocation and recorded zeros, walks the chain below it
    /// by its names and attaches the chain index of its parent.
    pub fn open(drive: &Path, options: EngineOptions) -> Result<Self> {
        let (writer, map) = open_writer(drive, &options, None)?;
        let header = &writer.header;
        let below = attach_below(
            &writer.dir,
            header.parent_kind,
            &header.parent_name,
            header.size,
            options.factory.as_ref(),
        )?;
        let generation = Arc::new(Generation {
            number: 0,
            layout: header.layout(),
            map: LiveMap::from_map(&map),
            writer,
            below,
            sealed: AtomicBool::new(false),
        });
        let image = Arc::new(Image {
            gate: Gate::new(),
            current: RwLock::new(generation.clone()),
            stray: AtomicBool::new(false),
            fatal: AtomicBool::new(false),
            updates: AtomicU64::new(0),
            generations: AtomicU64::new(0),
            options,
        });
        Ok(Self::over(image, generation))
    }

    fn over(image: Arc<Image>, generation: Arc<Generation>) -> Self {
        let header = &generation.writer.header;
        CowEngine {
            allocate: AllocateAhead::new(header.allocate_ahead, generation.layout.blocks),
            image,
            generation,
            scratch: vec![0u8; 3 * B_LEN].into_boxed_slice(),
            joined: None,
        }
    }

    /// The engine of another queue of the drive, over the same image: its files and its live
    /// map. Refused past 31 engines and while an update is joined.
    pub fn attach(&self) -> Result<Self> {
        self.image.gate.attach()?;
        Ok(Self::over(self.image.clone(), self.image.current()))
    }

    /// The disk's logical size in bytes.
    pub fn size(&self) -> u64 {
        self.generation.layout.size
    }

    /// The path that the writer the engine serves was opened by. After an update of the drive an
    /// engine that has not left it ([`CowEngine::leave`]) still names the writer before, whose
    /// name may be gone: a caller that asks which file it is asks [`CowEngine::writer_file`].
    pub fn writer_path(&self) -> &Path {
        &self.generation.writer.path
    }

    /// The writer the engine serves, as the descriptor that holds its lock: a drive answers its
    /// descriptor and its allocation from it, so after a switch both name the new writer.
    pub fn writer_file(&self) -> &File {
        &self.generation.writer.lock
    }

    /// The sealed deltas below the writer.
    pub fn depth(&self) -> usize {
        self.generation.below.layers().len()
    }

    /// The ownership of `block` in the writer's live map.
    pub fn ownership(&self, block: u64) -> Ownership {
        self.generation.map.get(block)
    }

    /// The writer's ownership map as the engine holds it.
    pub fn ownership_map(&self) -> Result<crate::delta::OwnershipMap> {
        self.generation
            .map
            .to_map(self.generation.layout.size)
            .context(error::FormatSnafu)
    }

    /// Whether the engine sealed its writer in place.
    pub fn is_sealed(&self) -> bool {
        self.generation.sealed.load(Ordering::Acquire)
    }

    /// Whether a sync failed: every request fails and no update runs.
    pub fn is_fatal(&self) -> bool {
        self.image.fatal.load(Ordering::Acquire)
    }

    /// The engines attached to the image.
    pub fn engines(&self) -> u64 {
        self.image.gate.attached()
    }

    /// Runs one request; returns the bytes it transferred.
    pub fn execute(&mut self, request: EngineRequest<'_, '_>) -> Result<u64> {
        if self.joined.is_some() {
            self.leave();
        }
        ensure!(!self.is_fatal(), FatalSnafu);
        match request {
            EngineRequest::Read { offset, bufs } => self.read_vectored(offset, bufs),
            EngineRequest::Write { offset, bufs } => self.write_vectored(offset, bufs),
            EngineRequest::Discard { offset, len } | EngineRequest::WriteZeroes { offset, len } => {
                self.zero(offset, len).map(|()| len)
            }
            EngineRequest::Flush => self.flush().map(|()| 0),
        }
    }

    /// Reads `buf.len()` bytes at `offset`.
    pub fn read(&mut self, offset: u64, buf: &mut [u8]) -> Result<u64> {
        self.execute(EngineRequest::Read {
            offset,
            bufs: &mut [IoSliceMut::new(buf)],
        })
    }

    /// Writes `buf` at `offset`.
    pub fn write(&mut self, offset: u64, buf: &[u8]) -> Result<u64> {
        self.execute(EngineRequest::Write {
            offset,
            bufs: &[IoSlice::new(buf)],
        })
    }

    /// Discards `len` bytes at `offset`: they read as zero, whatever the parent holds.
    pub fn discard(&mut self, offset: u64, len: u64) -> Result<u64> {
        self.execute(EngineRequest::Discard { offset, len })
    }

    /// Flushes the drive.
    pub fn flush(&mut self) -> Result<()> {
        if self.joined.is_some() {
            self.leave();
        }
        ensure!(!self.is_fatal(), FatalSnafu);
        let generation = &self.generation;
        match generation.writer.header.flush_policy {
            FlushPolicy::Order => Ok(()),
            FlushPolicy::Sync => generation.writer.io.sync_data().or_else(|error| {
                self.image.fatal.store(true, Ordering::Release);
                Err(error).context(IoSnafu {
                    op: "sync the writer",
                })
            }),
        }
    }

    fn check_range(&self, offset: u64, len: u64) -> Result<()> {
        ensure!(
            offset.is_multiple_of(SECTOR) && len.is_multiple_of(SECTOR),
            RequestSnafu {
                reason: "the offset and the length are not multiples of 512 bytes",
            }
        );
        ensure!(
            offset
                .checked_add(len)
                .is_some_and(|end| end <= self.size()),
            RequestSnafu {
                reason: "the request ends past the disk",
            }
        );
        Ok(())
    }

    /// Refuses a change of a sealed writer, and marks the writer changed.
    fn begin_change(&self) -> Result<()> {
        ensure!(!self.generation.sealed.load(Ordering::Acquire), SealedSnafu);
        self.image.gate.mark_mutated();
        Ok(())
    }

    fn read_vectored(&mut self, offset: u64, bufs: &mut [IoSliceMut<'_>]) -> Result<u64> {
        let total: u64 = bufs.iter().map(|b| b.len() as u64).sum();
        self.check_range(offset, total)?;
        let generation = &self.generation;
        let mut pos = offset;
        for seg in bufs.iter_mut() {
            let seg: &mut [u8] = seg;
            let end = pos + seg.len() as u64;
            let mut at = pos;
            while at < end {
                let block = at / B;
                let from = generation.from(block)?;
                let mut next = block + 1;
                while next * B < end && generation.from(next)? == from {
                    next += 1;
                }
                let run_end = (next * B).min(end);
                let piece = &mut seg[(at - pos) as usize..(run_end - pos) as usize];
                generation.read_from(from, piece, at)?;
                at = run_end;
            }
            pos = end;
        }
        Ok(total)
    }

    fn write_vectored(&mut self, offset: u64, bufs: &[IoSlice<'_>]) -> Result<u64> {
        let total: u64 = bufs.iter().map(|b| b.len() as u64).sum();
        self.check_range(offset, total)?;
        if total == 0 {
            return Ok(0);
        }
        self.begin_change()?;
        let end = offset + total;
        let result = if offset.is_multiple_of(B) && end.is_multiple_of(B) {
            self.write_whole(offset, bufs)
        } else {
            self.write_partial(offset, end, Some(bufs))
        };
        self.after_change(result).map(|()| total)
    }

    /// A change that failed may have allocated payload under blocks whose owner it left as it
    /// was: the image remembers it, so every later zero punches and an unseal clears them.
    fn after_change(&self, result: Result<()>) -> Result<()> {
        if result.is_err() {
            self.image.stray.store(true, Ordering::Release);
        }
        result
    }

    /// A write of whole blocks: holds them shared, writes the guest's data into the payload,
    /// and records them `data` once it completes. No metadata is written: the allocation
    /// records the ownership.
    fn write_whole(&mut self, offset: u64, bufs: &[IoSlice<'_>]) -> Result<()> {
        let generation = self.generation.clone();
        let total: u64 = bufs.iter().map(|b| b.len() as u64).sum();
        let blocks = offset / B..(offset + total) / B;
        let _hold = HoldGuard::take(&self.image, &generation.map, blocks.clone(), Hold::Shared);
        self.allocate_ahead(&generation, offset, total);
        let mut pos = offset;
        for seg in bufs {
            generation.write_payload(seg, pos)?;
            pos += seg.len() as u64;
        }
        generation.record_data(blocks.clone())?;
        generation.map.set(blocks, Ownership::Data);
        Ok(())
    }

    /// A write (or, with no buffers, a zero) whose start or end is not on a block boundary:
    /// holds every block alone, reads the two edge blocks from their current owner, merges the
    /// guest's bytes into them, and writes the edges and the whole blocks between them. A zero
    /// makes its edges `data` and its whole blocks between them owned zeros.
    fn write_partial(&mut self, offset: u64, end: u64, bufs: Option<&[IoSlice<'_>]>) -> Result<()> {
        let generation = self.generation.clone();
        let blocks = offset / B..end.div_ceil(B);
        let _hold = HoldGuard::take(&self.image, &generation.map, blocks.clone(), Hold::Alone);
        if bufs.is_some() {
            self.allocate_ahead(&generation, offset, end - offset);
        }
        let head = (!offset.is_multiple_of(B)).then_some(blocks.start);
        let tail = (!end.is_multiple_of(B))
            .then_some(blocks.end - 1)
            .filter(|t| Some(*t) != head);
        let aligned = self.scratch.as_ptr().align_offset(B_LEN).min(B_LEN);
        let (first, second) = self.scratch[aligned..aligned + 2 * B_LEN].split_at_mut(B_LEN);
        for (block, buf) in [(head, first), (tail, second)] {
            if let Some(block) = block {
                generation.read_block(block, buf)?;
                merge_edge(block, buf, offset, end, bufs);
                generation.write_payload(buf, block * B)?;
            }
        }
        // The whole blocks between the edges; empty where one block holds the request.
        let middle = head.map_or(offset, |h| (h + 1) * B)..tail.map_or(end, |t| t * B);
        let edge_blocks = [head, tail];
        match bufs {
            Some(bufs) => {
                let mut pos = offset;
                for seg in bufs.iter() {
                    let seg_end = pos + seg.len() as u64;
                    let from = pos.max(middle.start);
                    let to = seg_end.min(middle.end);
                    if from < to {
                        generation.write_payload(
                            &seg[(from - pos) as usize..(to - pos) as usize],
                            from,
                        )?;
                    }
                    pos = seg_end;
                }
                generation.record_data(blocks.clone())?;
                generation.map.set(blocks, Ownership::Data);
            }
            None => {
                for block in edge_blocks.into_iter().flatten() {
                    generation.record_data(block..block + 1)?;
                    generation.map.set(block..block + 1, Ownership::Data);
                }
                if middle.start < middle.end {
                    self.zero_whole(&generation, middle.start / B..middle.end / B, false)?;
                }
            }
        }
        Ok(())
    }

    /// Allocates ahead the chunks a write of `len` bytes at `offset` starts.
    fn allocate_ahead(&mut self, generation: &Generation, offset: u64, len: u64) {
        if generation.writer.header.payload_cache != PayloadCache::Direct {
            return;
        }
        let Some(policy) = self.allocate.as_mut() else {
            return;
        };
        let chunks = policy.plan(offset, len, |blocks| {
            generation.map.any_is(blocks, Ownership::Data)
        });
        for blocks in chunks.into_iter().flatten() {
            // A failed allocation is ignored: the write allocates its own blocks.
            let _ = generation.writer.io.allocate(
                generation.layout.payload_offset + blocks.start * B,
                (blocks.end - blocks.start) * B,
            );
        }
    }

    fn zero(&mut self, offset: u64, len: u64) -> Result<()> {
        self.check_range(offset, len)?;
        ensure!(
            len <= MAX_ZERO,
            RequestSnafu {
                reason: "a discard or write-zeroes request is at most 128 MiB",
            }
        );
        if len == 0 {
            return Ok(());
        }
        self.begin_change()?;
        let end = offset + len;
        let result = if offset.is_multiple_of(B) && end.is_multiple_of(B) {
            let generation = self.generation.clone();
            self.zero_whole(&generation, offset / B..end / B, true)
        } else {
            self.write_partial(offset, end, None)
        };
        self.after_change(result)
    }

    /// An owned zero of whole blocks: sets them `zero` in the live map, writes their map bytes
    /// only, then punches the payload where a block was `data` or after a change failed. A
    /// failed zero reads as zero, and marks the image so every later zero writes and punches
    /// again.
    fn zero_whole(&self, generation: &Generation, blocks: Range<u64>, hold: bool) -> Result<()> {
        let _hold = hold
            .then(|| HoldGuard::take(&self.image, &generation.map, blocks.clone(), Hold::Shared));
        let failed_before = self.image.stray.load(Ordering::Acquire);
        if !failed_before && generation.map.all_are(blocks.clone(), Ownership::Zero) {
            return Ok(());
        }
        let had_data = generation.map.set(blocks.clone(), Ownership::Zero);
        let result = (|| {
            generation.record(
                &ZERO_RECORD,
                blocks.clone(),
                "record a zero in the writer's map",
            )?;
            if had_data || failed_before {
                generation
                    .writer
                    .io
                    .punch_hole(
                        generation.layout.payload_offset + blocks.start * B,
                        (blocks.end - blocks.start) * B,
                    )
                    .context(IoSnafu {
                        op: "punch the writer's payload",
                    })?;
            }
            Ok(())
        })();
        if result.is_err() {
            self.image.stray.store(true, Ordering::Release);
        }
        result
    }

    /// Joins `update`. The last attached engine to join applies it and answers
    /// [`UpdateOutcome::Applied`]; the others answer [`UpdateOutcome::Joined`]. Every engine
    /// leaves the update ([`CowEngine::leave`]) before its next request.
    ///
    /// An engine that joined an earlier update and served no request since leaves it first:
    /// a VMM hands each update to every queue, idle or not.
    pub fn join(&mut self, update: &DriveUpdate) -> Result<UpdateOutcome> {
        if self.joined.is_some() {
            self.leave();
        }
        ensure!(
            !self.is_fatal(),
            UpdateSnafu {
                reason: "the engine is fatal",
            }
        );
        let updates = self.image.updates.load(Ordering::Acquire);
        let joined = self.image.gate.join()?;
        self.joined = Some(updates);
        if joined == Joined::Waiting {
            return Ok(UpdateOutcome::Joined);
        }
        let result = self.apply(update);
        let sealed = result.is_ok() && *update != DriveUpdate::Unseal;
        // The count moves before the round closes, so an engine that leaves meanwhile knows the
        // round applied and does not take back a join the close already cleared.
        self.image.updates.fetch_add(1, Ordering::AcqRel);
        self.image.gate.applied(sealed);
        result.map(|()| UpdateOutcome::Applied)
    }

    /// Leaves the update this engine joined, and serves what the update left: the child after
    /// a switch.
    pub fn leave(&mut self) {
        let Some(updates) = self.joined.take() else {
            return;
        };
        let applied = self.image.updates.load(Ordering::Acquire) != updates;
        self.image.gate.leave(applied);
        let current = self.image.current();
        if current.number != self.generation.number {
            self.allocate =
                AllocateAhead::new(current.writer.header.allocate_ahead, current.layout.blocks);
        }
        self.generation = current;
    }

    /// Seals the writer in place; only the drive's only engine updates alone.
    pub fn seal(&mut self) -> Result<()> {
        self.update_alone(&DriveUpdate::Seal)
    }

    /// Seals the writer and serves the child at `child`; only the drive's only engine updates
    /// alone.
    pub fn switch_to(&mut self, child: &Path) -> Result<()> {
        self.update_alone(&DriveUpdate::Switch {
            child: child.to_path_buf(),
        })
    }

    /// Gives back the writer this engine sealed, unsealed; only the drive's only engine updates
    /// alone.
    pub fn unseal(&mut self) -> Result<()> {
        self.update_alone(&DriveUpdate::Unseal)
    }

    fn update_alone(&mut self, update: &DriveUpdate) -> Result<()> {
        if self.joined.is_some() {
            self.leave();
        }
        self.image.gate.check_alone()?;
        let result = self.join(update);
        self.leave();
        result.map(drop)
    }

    fn apply(&mut self, update: &DriveUpdate) -> Result<()> {
        let generation = self.image.current();
        match update {
            DriveUpdate::Seal => self.apply_seal(&generation),
            // A switch to the writer the drive serves is its seal: a queue that joined the
            // update before computes it from the writer it served then.
            DriveUpdate::Switch { child } if names_writer(child, &generation.writer) => {
                self.apply_seal(&generation)
            }
            DriveUpdate::Unseal => {
                if !generation.sealed.load(Ordering::Acquire) {
                    return Ok(());
                }
                if self.image.stray.load(Ordering::Acquire) {
                    // The writer's next rebuild must read as its sealed map: no allocation under
                    // a block that is not `data`.
                    clear_stray(
                        &generation.writer.lock,
                        generation.writer.io.as_ref(),
                        &generation.layout,
                        |block| generation.map.get(block) == Ownership::Data,
                    )?;
                }
                write_unseal(generation.writer.io.as_ref(), &generation.writer.header)?;
                generation.sealed.store(false, Ordering::Release);
                Ok(())
            }
            DriveUpdate::Switch { child } => {
                let next = self.prepare_switch(&generation, child)?;
                if !generation.sealed.load(Ordering::Acquire) || self.image.gate.mutated() {
                    seal_generation(&generation)?;
                }
                // The sealed writer stays open as a sealed delta the child stands on; its lock
                // goes, so the node may take it.
                let _ = unlock(&generation.writer.lock);
                *self
                    .image
                    .current
                    .write()
                    .unwrap_or_else(PoisonError::into_inner) = Arc::new(next);
                // The child is new: nothing of a failed change lies in its payload.
                self.image.stray.store(false, Ordering::Release);
                Ok(())
            }
        }
    }

    fn apply_seal(&self, generation: &Generation) -> Result<()> {
        if generation.sealed.load(Ordering::Acquire) && !self.image.gate.mutated() {
            return Ok(());
        }
        seal_generation(generation)
    }

    /// Opens and checks the child of a switch, and builds what it stands on; writes nothing.
    fn prepare_switch(&self, generation: &Generation, child: &Path) -> Result<Generation> {
        let options = &self.image.options;
        // The child is in the writer's directory: its direct descriptor takes the writer's
        // alignment, so a switch asks the filesystem nothing (a VMM switches under a seccomp
        // filter that allows no `statx`).
        let (writer, map) = open_writer(
            child,
            &EngineOptions {
                lock_wait: Duration::ZERO,
                ..options.clone()
            },
            generation.writer.direct.as_ref().map(|(_, align)| *align),
        )?;
        let header = &writer.header;
        ensure!(
            header.size == generation.layout.size,
            UpdateSnafu {
                reason: "the child's size differs from the writer's",
            }
        );
        ensure!(
            header.parent_kind == ParentKind::SealedDelta,
            UpdateSnafu {
                reason: "the child's parent is not a sealed delta",
            }
        );
        ensure!(
            map.owned().next().is_none(),
            UpdateSnafu {
                reason: "the child holds data",
            }
        );
        let parent = writer.dir.join(&header.parent_name);
        let meta = fs::metadata(&parent).context(PathIoSnafu {
            op: "stat the child's parent",
            path: &parent,
        })?;
        ensure!(
            meta.dev() == generation.writer.device && meta.ino() == generation.writer.inode,
            UpdateSnafu {
                reason: "the child's parent is not the writer",
            }
        );
        ensure!(
            generation.below.layers().len() < MAX_LAYERS - 1 || header.rebase,
            ChainFullSnafu {
                sealed: generation.below.layers().len(),
            }
        );
        let sealed = Arc::new(Layer {
            io: generation.writer.io.clone(),
            payload_offset: generation.layout.payload_offset,
            inode: generation.writer.inode,
            name: header.parent_name.clone(),
            packing: None,
        });
        let rebased = if header.rebase {
            let old = &generation.writer.header;
            attach_below(
                &writer.dir,
                old.parent_kind,
                &old.parent_name,
                old.size,
                options.factory.as_ref(),
            )
            .and_then(|below| below.over_sealed_writer(sealed.clone(), &generation.map))
            .ok()
        } else {
            None
        };
        let below = match rebased {
            Some(below) => below,
            // Where the names give no chain this engine can stand on by its index, it stands on
            // the sealed writer and on each ancestor it read before.
            None => generation
                .below
                .over_sealed_writer(sealed, &generation.map)?,
        };
        let number = self.image.generations.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(Generation {
            number,
            layout: header.layout(),
            map: LiveMap::new(header.layout().blocks),
            writer,
            below,
            sealed: AtomicBool::new(false),
        })
    }
}

impl Drop for CowEngine {
    fn drop(&mut self) {
        self.leave();
        self.image.gate.detach();
    }
}

/// Whether `path` names the writer `writer` itself (same device and inode).
fn names_writer(path: &Path, writer: &WriterFile) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.dev() == writer.device && meta.ino() == writer.inode)
}

/// Copies the guest's bytes (or zeros, with no buffers) of the request `offset..end` that fall
/// in `block` into `buf`, the block's current bytes.
fn merge_edge(block: u64, buf: &mut [u8], offset: u64, end: u64, bufs: Option<&[IoSlice<'_>]>) {
    let block_range = block * B..(block + 1) * B;
    match bufs {
        None => {
            let from = offset.max(block_range.start);
            let to = end.min(block_range.end);
            if from < to {
                buf[(from - block_range.start) as usize..(to - block_range.start) as usize].fill(0);
            }
        }
        Some(bufs) => {
            let mut pos = offset;
            for seg in bufs {
                let seg_end = pos + seg.len() as u64;
                let from = pos.max(block_range.start);
                let to = seg_end.min(block_range.end);
                if from < to {
                    buf[(from - block_range.start) as usize..(to - block_range.start) as usize]
                        .copy_from_slice(&seg[(from - pos) as usize..(to - pos) as usize]);
                }
                pos = seg_end;
            }
        }
    }
}

/// Writes the seal of a writer an engine holds, from the map it holds: each map page the
/// writer changed, coalesced into runs of at most 256 pages a write, then the map CRC table,
/// then the header with `sealed = 1`. Nothing scans the payload; nothing is synced.
fn seal_generation(generation: &Generation) -> Result<()> {
    let io = generation.writer.io.as_ref();
    let pages: Vec<u64> = generation.map.changed_pages().collect();
    write_map_pages(io, &generation.layout, pages, |page, out| {
        generation.map.page_bytes(page, out);
    })?;
    let crcs = generation.map.crc_table(&generation.layout);
    write_seal_tail(io, &generation.writer.header, &crcs)?;
    generation.map.clear_changed();
    generation.sealed.store(true, Ordering::Release);
    Ok(())
}

/// Opens the writer at `path` (or the symlink to it): its lock, its header, its rebuilt map,
/// and its direct descriptor where its payload is direct, with the alignment `inherit` names or
/// else the one the filesystem reports.
fn open_writer(
    path: &Path,
    options: &EngineOptions,
    inherit: Option<Align>,
) -> Result<(WriterFile, crate::delta::OwnershipMap)> {
    let path = fs::canonicalize(path).context(PathIoSnafu {
        op: "resolve the drive",
        path,
    })?;
    let dir = path
        .parent()
        .context(FileSnafu {
            reason: "the writer has no directory",
        })?
        .to_path_buf();
    let file = File::options()
        .read(true)
        .write(true)
        .open(&path)
        .context(PathIoSnafu {
            op: "open the writer",
            path: &path,
        })?;
    lock_exclusive(&file, &path, options.lock_wait)?;
    let meta = file.metadata().context(PathIoSnafu {
        op: "stat the writer",
        path: &path,
    })?;
    let io = options.factory.wrap(clone(&file, &path)?, FileRole::Writer);
    let header = crate::file::read_header(io.as_ref())?;
    ensure!(
        !header.sealed,
        FileSnafu {
            reason: "the writer is sealed",
        }
    );
    check_writer(&header)?;
    check_length(&file, &header)?;
    let map = rebuild_writer_map(&file, io.as_ref(), &header)?;
    let direct = if header.payload_cache == PayloadCache::Direct {
        direct::open(&path, inherit)?
            .map(|(file, align)| (options.factory.wrap(file, FileRole::WriterDirect), align))
    } else {
        None
    };
    Ok((
        WriterFile {
            path,
            dir,
            lock: file,
            io,
            direct,
            device: meta.dev(),
            inode: meta.ino(),
            header,
        },
        map,
    ))
}

#[cfg(target_os = "linux")]
mod direct {
    //! The writer's second descriptor, with `O_DIRECT`, and its alignment (`STATX_DIOALIGN`).

    use std::fs::File;
    use std::path::Path;

    use rustix::fs::{AtFlags, Mode, OFlags, StatxFlags};
    use snafu::ResultExt;

    use super::Align;
    use super::error::{PathIoSnafu, Result};

    /// The direct descriptor of the writer at `path`, or none where the filesystem takes no
    /// direct I/O: every request then goes through the page cache. The alignment is `inherit`
    /// where given, and otherwise the one `statx` reports.
    pub(super) fn open(path: &Path, inherit: Option<Align>) -> Result<Option<(File, Align)>> {
        let fd = match rustix::fs::open(
            path,
            OFlags::RDWR | OFlags::DIRECT | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::INVAL) => return Ok(None),
            Err(errno) => {
                return Err(std::io::Error::from(errno)).context(PathIoSnafu {
                    op: "open the writer for direct I/O",
                    path,
                });
            }
        };
        let file = File::from(fd);
        if let Some(align) = inherit {
            return Ok(Some((file, align)));
        }
        let align = match rustix::fs::statx(&file, "", AtFlags::EMPTY_PATH, StatxFlags::DIOALIGN) {
            Ok(statx) if statx.stx_mask & StatxFlags::DIOALIGN.bits() != 0 => {
                if statx.stx_dio_mem_align == 0 || statx.stx_dio_offset_align == 0 {
                    return Ok(None);
                }
                Align {
                    memory: u64::from(statx.stx_dio_mem_align),
                    offset: u64::from(statx.stx_dio_offset_align),
                }
            }
            // A kernel without the field: the largest alignment the node's probe admits.
            _ => Align {
                memory: 4096,
                offset: 4096,
            },
        };
        Ok(Some((file, align)))
    }
}

#[cfg(not(target_os = "linux"))]
mod direct {
    //! No `O_DIRECT` here: the payload goes through the page cache.

    use std::fs::File;
    use std::path::Path;

    use super::Align;
    use super::error::Result;

    pub(super) fn open(_path: &Path, _inherit: Option<Align>) -> Result<Option<(File, Align)>> {
        Ok(None)
    }
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;
