//! Writers: the delta a guest writes, created empty over its parent, and the node's seal and
//! unseal of a writer no engine holds.

use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_block_sys::DataExtents;
use agentrun_cow::delta::{
    BLOCK, DeltaHeader, FlushPolicy, HEADER, Ownership, ParentKind, PartKind, PayloadCache,
};
use agentrun_cow::file::{
    create_delta, create_uncached_delta, lock_exclusive, seal_file, unseal_file,
};
use agentrun_cow::{FileIo as _, PositionalIo};
use snafu::{ResultExt, ensure};

use crate::chain::header_of;
use crate::error::{CopySnafu, DeltaSnafu, IoSnafu, RefusedSnafu, Result};
use crate::names::check_name;

/// How long the node waits for a writer's lock before it seals or folds a writer no engine
/// holds: a ring drops its file references only after its last completion, and a child forked
/// between `open` and `exec` holds the descriptor until it executes.
pub const LOCK_WAIT: Duration = Duration::from_secs(1);

/// The options of a new writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriterOptions {
    /// What a flush does: a guest disk orders.
    pub flush_policy: FlushPolicy,
    /// How the writer reaches its payload: a guest disk uses direct I/O.
    pub payload_cache: PayloadCache,
    /// The allocate-ahead shift: 2^k blocks a chunk, 0 for none.
    pub allocate_ahead: u8,
    /// A writer created to rebase: at its switch, the engine walks the chain below by its names.
    pub rebase: bool,
}

impl Default for WriterOptions {
    /// A guest disk's writer: flush `order`, direct payload, 32 KiB chunks allocated ahead.
    fn default() -> Self {
        WriterOptions {
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::Direct,
            allocate_ahead: 3,
            rebase: false,
        }
    }
}

/// The allocate-ahead shift of `local_cow.allocate_ahead_kib`: 0 for none; else a power of two
/// from 8 to 1024 KiB, of 4 KiB blocks.
pub fn allocate_ahead_shift(kib: u32) -> Result<u8> {
    if kib == 0 {
        return Ok(0);
    }
    ensure!(
        kib.is_power_of_two() && (8..=1024).contains(&kib),
        RefusedSnafu {
            reason: "the allocate-ahead chunk is 0 or a power of two from 8 to 1024 KiB",
        }
    );
    Ok((kib / 4).trailing_zeros() as u8)
}

/// A writer of a chain directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writer {
    /// Its path.
    pub path: PathBuf,
    /// Its header.
    pub header: DeltaHeader,
}

impl Writer {
    /// Creates the empty writer `name` in `dir` over the parent `parent_name` of kind
    /// `parent_kind`, of `size` bytes (mode 0600; the name must not exist).
    pub fn create(
        dir: &Path,
        name: &str,
        parent_kind: ParentKind,
        parent_name: &str,
        size: u64,
        options: WriterOptions,
    ) -> Result<Self> {
        Self::create_at(0, dir, name, parent_kind, parent_name, size, options)
    }

    /// Creates the empty file `name` in `dir` over the raw file `base_name`, for the content of
    /// a whole disk that comes from elsewhere: at the level of an import, which no fold by count
    /// takes in.
    pub fn create_import(
        dir: &Path,
        name: &str,
        base_name: &str,
        size: u64,
        options: WriterOptions,
    ) -> Result<Self> {
        let level = crate::versions::IMPORTED_LEVEL;
        let raw = ParentKind::RawFile;
        Self::create_at(level, dir, name, raw, base_name, size, options)
    }

    fn create_at(
        level: u8,
        dir: &Path,
        name: &str,
        parent_kind: ParentKind,
        parent_name: &str,
        size: u64,
        options: WriterOptions,
    ) -> Result<Self> {
        check_name(name)?;
        let header = DeltaHeader {
            size,
            sealed: false,
            parent_kind,
            parent_name: parent_name.to_owned(),
            flush_policy: options.flush_policy,
            payload_cache: options.payload_cache,
            level,
            part_kind: PartKind::Payload,
            allocate_ahead: options.allocate_ahead,
            rebase: options.rebase,
            remote: None,
        };
        let path = dir.join(name);
        create_delta(&path, &header).context(DeltaSnafu)?;
        Ok(Writer { path, header })
    }

    /// Creates the child of a cut: an empty writer over the sealed delta `parent` in `dir`,
    /// with the parent's size and options.
    pub fn create_child(dir: &Path, name: &str, parent: &str, rebase: bool) -> Result<Self> {
        let header = header_of(&dir.join(parent))?;
        Self::create(
            dir,
            name,
            ParentKind::SealedDelta,
            parent,
            header.size,
            WriterOptions {
                flush_policy: header.flush_policy,
                payload_cache: header.payload_cache,
                allocate_ahead: header.allocate_ahead,
                rebase,
            },
        )
    }
}

/// Makes the empty writer `name` of `dir` anew with no page of it in the page cache, in its place.
/// A process of another cgroup is to write it through the page cache, and its cgroup is to write
/// the file back too: the kernel gives that to the one that first makes a page dirty. Nobody has
/// the writer open. Answers whether it was made anew; one that is sealed or holds data stays.
pub fn make_uncached(dir: &Path, name: &str) -> Result<bool> {
    check_name(name)?;
    let path = dir.join(name);
    let header = header_of(&path)?;
    let file = File::open(&path).context(IoSnafu {
        op: "open a writer",
        path: &path,
    })?;
    let mut data = DataExtents::new(&file, HEADER..header.file_length());
    if header.sealed || data.next().transpose().context(CopySnafu)?.is_some() {
        return Ok(false);
    }
    let anew = dir.join(format!("{name}.anew"));
    // One that a crash left.
    let _ = std::fs::remove_file(&anew);
    create_uncached_delta(&anew, &header).context(DeltaSnafu)?;
    std::fs::rename(&anew, &path).context(IoSnafu {
        op: "put a writer in its place",
        path: &path,
    })?;
    Ok(true)
}

/// Stands an empty writer over the parent of the sealed writer `name` in `dir`, in its place:
/// what the sealed file holds was given back to the guest, which writes it again. The checkpoint
/// that links the sealed file keeps it. Answers whether `name` was sealed; an open writer stays.
pub fn stand_again(dir: &Path, name: &str) -> Result<bool> {
    let path = dir.join(name);
    let header = header_of(&path)?;
    if !header.sealed {
        return Ok(false);
    }
    std::fs::remove_file(&path).context(IoSnafu {
        op: "remove a sealed writer",
        path: &path,
    })?;
    Writer::create(
        dir,
        name,
        header.parent_kind,
        &header.parent_name,
        header.size,
        WriterOptions {
            flush_policy: header.flush_policy,
            payload_cache: header.payload_cache,
            allocate_ahead: header.allocate_ahead,
            rebase: false,
        },
    )?;
    Ok(true)
}

/// Whether the delta at `path` is sealed.
pub fn is_sealed(path: &Path) -> Result<bool> {
    Ok(header_of(path)?.sealed)
}

/// Opens the writer at `path` read-write and takes its lock, waiting at most `wait`.
fn lock_writer(path: &Path, wait: Duration) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .open(path)
        .context(IoSnafu {
            op: "open a writer",
            path,
        })?;
    lock_exclusive(&file, path, wait).context(DeltaSnafu)?;
    Ok(file)
}

/// The map bytes written at once by [`mark_zero`]: those of 128 MiB of the disk.
static ZERO_MARKS: [u8; 32 << 10] = [Ownership::Zero.as_byte(); 32 << 10];

/// Has the `blocks` of the writer at `path`, which no engine holds, read as zero whatever its
/// parent holds. An engine opens the whole chain to do so; here nothing below the writer is opened,
/// and it may be out of this process's reach. What the writer held of the blocks is given back.
pub fn mark_zero(path: &Path, blocks: &[std::ops::Range<u64>]) -> Result<()> {
    let file = lock_writer(path, LOCK_WAIT)?;
    let header = header_of(path)?;
    let layout = header.layout();
    ensure!(
        !header.sealed && blocks.iter().all(|range| range.end <= layout.blocks),
        RefusedSnafu {
            reason: "a sealed writer, or a block past the writer's end, is not marked as zero",
        }
    );
    let io = PositionalIo::new(file);
    for range in blocks {
        let mut at = range.start;
        while at < range.end {
            let count = (range.end - at).min(ZERO_MARKS.len() as u64);
            let marks = usize::try_from(count).unwrap_or(ZERO_MARKS.len());
            std::os::unix::fs::FileExt::write_all_at(
                io.file(),
                ZERO_MARKS.get(..marks).unwrap_or(&ZERO_MARKS),
                layout.map_offset() + at,
            )
            .context(IoSnafu {
                op: "record zeros in a writer's map",
                path,
            })?;
            // A block that keeps its payload would be data again once the map is rebuilt.
            let start = layout.payload_offset + at * BLOCK;
            let end = (start + count * BLOCK).min(layout.file_length());
            io.punch_hole(start, end - start).context(IoSnafu {
                op: "give back what a writer held",
                path,
            })?;
            at += count;
        }
    }
    Ok(())
}

/// Seals the writer at `path`, which no engine holds: takes its lock, rebuilds its map from its
/// allocation and recorded zeros, and writes the map pages, the CRC table and the sealed
/// header. A sealed file is left as it is; a seal that died before its header is sealed again.
pub fn seal(path: &Path) -> Result<DeltaHeader> {
    let file = lock_writer(path, LOCK_WAIT)?;
    let io = PositionalIo::new(file.try_clone().context(IoSnafu {
        op: "duplicate a descriptor",
        path,
    })?);
    seal_file(&file, &io).context(DeltaSnafu)
}

/// Gives back the sealed writer at `path`, which no engine holds and no other chain links:
/// rewrites its header unsealed and zeroes its map CRC table.
pub fn unseal(path: &Path) -> Result<DeltaHeader> {
    let file = lock_writer(path, LOCK_WAIT)?;
    let links = file
        .metadata()
        .context(IoSnafu {
            op: "stat a writer",
            path,
        })?
        .nlink();
    ensure!(
        links == 1,
        RefusedSnafu {
            reason: "another chain links the sealed writer: it is never unsealed",
        }
    );
    unseal_file(
        &file,
        &PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "duplicate a descriptor",
            path,
        })?),
    )
    .context(DeltaSnafu)
}

#[cfg(test)]
#[path = "writer.test.rs"]
mod tests;
