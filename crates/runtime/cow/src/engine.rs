//! The engine a VMM runs over a local delta: reads through the chain, writes with copy-on-write
//! into the writer, owned zeros, flushes, the hold of the blocks a change runs on when several
//! queues share one image, allocate-ahead, and the drive updates (seal, switch to a new writer,
//! unseal) that every queue's engine joins.
//!
//! A drive's first queue opens the image ([`CowEngine::open`]); each other queue attaches to it
//! ([`CowEngine::attach`]) and runs its own engine on its own thread. An engine runs up to 128
//! requests at once ([`CowEngine::enqueue_read`] and its siblings); [`CowEngine::execute`] runs
//! one and waits for it. The engines of one image share its files and its live map, and hold the
//! blocks of their changes in it. A request's kernel operations go through the engine's
//! [`Submitter`]: calls of [`FileIo`] where they are asked on every platform
//! ([`PositionalFactory`]), or a ring for each engine on Linux (`uring::UringFactory`).

mod allocate;
mod below;
pub(crate) mod error;
mod gate;
pub mod io;
mod live;
mod mapping;
mod requests;
pub mod submit;
#[cfg(target_os = "linux")]
pub mod uring;

use std::fs::{self, File};
use std::io::{IoSlice, IoSliceMut};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use snafu::{OptionExt, ResultExt, ensure};

pub use allocate::{AllocateAhead, RECENT_CHUNKS};
pub use error::{EngineError, Result};
pub use io::{FileIo, FileRole, IoFactory, PositionalFactory, PositionalIo};
pub use requests::{Admission, DEPTH, Drain, Finished};
pub use submit::{Positional, Segment, SubmitCounts, Submitter};

use self::below::{Below, Layer, Source, attach_below, clone};
use self::error::{
    ChainFullSnafu, FatalSnafu, FileSnafu, IoSnafu, PathIoSnafu, RequestSnafu, UpdateSnafu,
};
use self::gate::{Gate, Joined};
use self::live::LiveMap;
use self::requests::Jobs;
use crate::delta::{
    BLOCK, DeltaHeader, DeltaLayout, FlushPolicy, MAX_LAYERS, Ownership, ParentKind, PayloadCache,
};
use crate::file::{
    check_length, check_writer, clear_stray, holds_only_its_header, lock_exclusive, recover_writer,
    unlock, write_map_pages, write_seal_tail, write_unseal,
};

/// Every request's offset and length are multiples of this.
pub const SECTOR: u64 = 512;
/// The largest discard or write-zeroes request.
pub const MAX_ZERO: u64 = 128 << 20;
/// The wait of a change whose blocks another change holds, before it tries again: about one
/// direct write of a block, which is about as long as the holder has left.
pub const HOLD_RETRY: Duration = Duration::from_micros(20);

const B: u64 = BLOCK;
const B_LEN: usize = BLOCK as usize;
/// How an engine opens and runs.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    /// Wraps each file the engine opens into the I/O it issues.
    pub factory: Arc<dyn IoFactory>,
    /// Hold blocks even with one engine: a drive that shares its image at open.
    pub always_hold: bool,
    /// The engine that opens the drive serves a queue. One that only takes part in the drive's
    /// updates has no ring.
    pub opener_serves: bool,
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
            opener_serves: true,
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
pub(crate) struct Align {
    pub(crate) memory: u64,
    pub(crate) offset: u64,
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
    /// Where `block` reads from.
    fn from(&self, block: u64) -> Result<From> {
        Ok(self.run(block, block + 1)?.0)
    }

    /// Where `block` reads from, and the end of a run from there that reads from the same place,
    /// at most `limit`: one step for the rest of a map page of 16 MiB in which nothing above the
    /// base owns a block.
    fn run(&self, block: u64, limit: u64) -> Result<(From, u64)> {
        let (ownership, end) = self.map.run(block, limit);
        Ok(match ownership {
            Ownership::Data => (From::Writer, end),
            Ownership::Zero => (From::Below(Source::Zero), end),
            Ownership::Inherit => {
                let (source, end) = self.below.run(block, end)?;
                (From::Below(source), end)
            }
        })
    }

    /// Where `block` reads from, and the end of the whole run from there that reads from the same
    /// place, at most `limit`.
    fn whole_run(&self, block: u64, limit: u64) -> Result<(From, u64)> {
        let (from, mut end) = self.run(block, limit)?;
        while end < limit {
            let (next, next_end) = self.run(end, limit)?;
            if next != from {
                break;
            }
            end = next_end;
        }
        Ok((from, end))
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

/// The engine of one queue of a drive.
#[derive(Debug)]
pub struct CowEngine {
    image: Arc<Image>,
    generation: Arc<Generation>,
    allocate: Option<AllocateAhead>,
    /// What runs the operations of its requests.
    io: Box<dyn Submitter>,
    jobs: Jobs,
    /// The update count when this engine joined an update it has not left.
    joined: Option<u64>,
}

impl CowEngine {
    /// Opens the writer that `drive` (a symlink in the VM's run directory) points at: takes its
    /// lock, rebuilds its map from its allocation and recorded zeros, walks the chain below it
    /// by its names and attaches the chain index of its parent.
    pub fn open(drive: &Path, options: EngineOptions) -> Result<Self> {
        let io = if options.opener_serves {
            submitter(&options)?
        } else {
            Box::new(Positional::default())
        };
        let (writer, map) = open_writer(drive, &options, None, recovered_map)?;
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
            map,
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
        Ok(Self::over(image, generation, io))
    }

    fn over(image: Arc<Image>, generation: Arc<Generation>, io: Box<dyn Submitter>) -> Self {
        let header = &generation.writer.header;
        CowEngine {
            allocate: AllocateAhead::new(header.allocate_ahead, generation.layout.blocks),
            image,
            generation,
            io,
            jobs: Jobs::default(),
            joined: None,
        }
    }

    /// The engine of another queue of the drive, over the same image: its files and its live
    /// map. Refused past 31 engines, while an update is joined, and while this engine runs a
    /// request: a lone engine holds no blocks.
    pub fn attach(&self) -> Result<Self> {
        ensure!(
            self.is_idle(),
            UpdateSnafu {
                reason: "an engine cannot attach while a request runs",
            }
        );
        let io = submitter(&self.image.options)?;
        self.image.gate.attach()?;
        Ok(Self::over(self.image.clone(), self.image.current(), io))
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

    /// Whether every request fails and no update runs: a sync of the drive failed, or the kernel
    /// takes no operation of this engine any more.
    pub fn is_fatal(&self) -> bool {
        self.jobs.broken || self.image.fatal.load(Ordering::Acquire)
    }

    /// The engines attached to the image.
    pub fn engines(&self) -> u64 {
        self.image.gate.attached()
    }

    /// Runs one request and waits for it; returns the bytes it moved. Refused while the engine
    /// holds another.
    #[allow(unsafe_code)]
    pub fn execute(&mut self, request: EngineRequest<'_, '_>) -> Result<u64> {
        ensure!(
            self.holds_nothing(),
            RequestSnafu {
                reason: "a request that is waited for runs alone",
            }
        );
        // The engine holds nothing, so it takes the request.
        let _ = match request {
            // SAFETY: the buffers are borrowed for the whole call, which returns once the request
            // ended.
            EngineRequest::Read { offset, bufs } => unsafe {
                self.enqueue_read(0, offset, bufs.iter_mut().map(Segment::of_mut))
            },
            // SAFETY: as above.
            EngineRequest::Write { offset, bufs } => unsafe {
                self.enqueue_write(0, offset, bufs.iter().map(Segment::of))
            },
            EngineRequest::Discard { offset, len } | EngineRequest::WriteZeroes { offset, len } => {
                self.enqueue_zero(0, offset, len)
            }
            EngineRequest::Flush => self.enqueue_flush(0),
        }?;
        self.wait_for_one()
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
        self.execute(EngineRequest::Flush).map(drop)
    }

    /// Flushes what completed and waits for it, while other requests may run: for a caller that
    /// answers a write once the write is flushed.
    pub fn flush_completed(&mut self) -> Result<()> {
        self.leave();
        ensure!(!self.is_fatal(), FatalSnafu);
        let writer = &self.generation.writer;
        match writer.header.flush_policy {
            FlushPolicy::Order => Ok(()),
            FlushPolicy::Sync => writer.io.sync_data().or_else(|error| {
                self.image.fatal.store(true, Ordering::Release);
                Err(error).context(IoSnafu {
                    op: "sync the writer",
                })
            }),
        }
    }

    /// Joins `update`. The last attached engine to join applies it and answers
    /// [`UpdateOutcome::Applied`]; the others answer [`UpdateOutcome::Joined`]. Every engine
    /// leaves the update ([`CowEngine::leave`]) before its next request.
    ///
    /// An engine that joined an earlier update and served no request since leaves it first:
    /// a VMM hands each update to every queue, idle or not. One that still runs a request is
    /// refused: its VMM drains it first ([`CowEngine::drain_within`]).
    pub fn join(&mut self, update: &DriveUpdate) -> Result<UpdateOutcome> {
        self.leave();
        ensure!(
            !self.is_fatal(),
            UpdateSnafu {
                reason: "the engine is fatal",
            }
        );
        ensure!(
            self.is_idle(),
            UpdateSnafu {
                reason: "a request of the engine still runs",
            }
        );
        // Held from before the join until the update is over: an engine that leaves meanwhile waits
        // here, and then serves what the update left.
        let image = Arc::clone(&self.image);
        let mut current = image
            .current
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let updates = image.updates.load(Ordering::Acquire);
        let joined = image.gate.join()?;
        self.joined = Some(updates);
        if joined == Joined::Waiting {
            return Ok(UpdateOutcome::Joined);
        }
        let result = self.apply(update, &mut current);
        let sealed = result.is_ok() && *update != DriveUpdate::Unseal;
        image.updates.fetch_add(1, Ordering::AcqRel);
        image.gate.applied(sealed);
        result.map(|()| UpdateOutcome::Applied)
    }

    /// Leaves the update this engine joined, and serves what the update left: the child after
    /// a switch. Waits for an update that another engine applies.
    pub fn leave(&mut self) {
        let Some(updates) = self.joined.take() else {
            return;
        };
        let image = Arc::clone(&self.image);
        let current = image.current.read().unwrap_or_else(PoisonError::into_inner);
        let applied = image.updates.load(Ordering::Acquire) != updates;
        image.gate.leave(applied);
        if current.number != self.generation.number {
            self.allocate =
                AllocateAhead::new(current.writer.header.allocate_ahead, current.layout.blocks);
        }
        self.generation = Arc::clone(&current);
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
        self.leave();
        self.image.gate.check_alone()?;
        let result = self.join(update);
        self.leave();
        result.map(drop)
    }

    /// Applies `update` to the drive, whose current writer is `current`.
    fn apply(&self, update: &DriveUpdate, current: &mut Arc<Generation>) -> Result<()> {
        let generation = Arc::clone(current);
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
                *current = Arc::new(next);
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
            new_child_map,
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
            .ok()
            // The guest's untouched blocks read the base: another file under its name is no base
            // of this disk, whatever its size.
            .filter(|below| below.has_base_of(&generation.below))
            .and_then(|below| {
                below
                    .over_sealed_writer(sealed.clone(), &generation.map)
                    .ok()
            })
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
            map,
            writer,
            below,
            sealed: AtomicBool::new(false),
        })
    }
}

impl Drop for CowEngine {
    fn drop(&mut self) {
        // The kernel may still write the memory of what runs.
        self.drain(Drain::Discard);
        self.leave();
        self.image.gate.detach();
    }
}

/// Whether `path` names the writer `writer` itself (same device and inode).
fn names_writer(path: &Path, writer: &WriterFile) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.dev() == writer.device && meta.ino() == writer.inode)
}

/// What runs the requests of one engine.
fn submitter(options: &EngineOptions) -> Result<Box<dyn Submitter>> {
    options.factory.submitter().context(IoSnafu {
        op: "set up the engine's ring",
    })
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

/// What a writer's file says of its blocks, as the live map of its engines. Every page that owns
/// a block counts as changed, so the next seal writes it from memory.
fn recovered_map(file: &File, io: &dyn FileIo, header: &DeltaHeader) -> Result<LiveMap> {
    let map = LiveMap::new(header.layout().blocks);
    recover_writer(file, io, header, &mut |blocks, ownership| {
        map.set(blocks, ownership);
        Ok(())
    })?;
    Ok(map)
}

/// The live map of a child to switch to, which must own nothing. The queues of a guest wait
/// meanwhile, so a file that nobody wrote to answers by one seek, whatever its size.
fn new_child_map(file: &File, io: &dyn FileIo, header: &DeltaHeader) -> Result<LiveMap> {
    if holds_only_its_header(file, header)? {
        return Ok(LiveMap::new(header.layout().blocks));
    }
    let map = recovered_map(file, io, header)?;
    ensure!(
        map.owned_pages().next().is_none(),
        UpdateSnafu {
            reason: "the child holds data",
        }
    );
    Ok(map)
}

/// Opens the writer at `path` (or the symlink to it): its lock, its header, its map as
/// `load_map` makes it, and its direct descriptor where its payload is direct, with the alignment
/// `inherit` names or else the one the filesystem reports.
fn open_writer(
    path: &Path,
    options: &EngineOptions,
    inherit: Option<Align>,
    load_map: fn(&File, &dyn FileIo, &DeltaHeader) -> Result<LiveMap>,
) -> Result<(WriterFile, LiveMap)> {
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
    let map = load_map(&file, io.as_ref(), &header)?;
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
pub(crate) mod direct {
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
    pub(crate) fn open(path: &Path, inherit: Option<Align>) -> Result<Option<(File, Align)>> {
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
pub(crate) mod direct {
    //! No `O_DIRECT` here: the payload goes through the page cache.

    use std::fs::File;
    use std::path::Path;

    use super::Align;
    use super::error::Result;

    pub(crate) fn open(_path: &Path, _inherit: Option<Align>) -> Result<Option<(File, Align)>> {
        Ok(None)
    }
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;
