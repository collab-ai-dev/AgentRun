//! What a file system must do before deltas are kept on it. A delta's map is rebuilt from what
//! its file has allocated, so a file system that reports a hole as data, that keeps a block of
//! zeros as a hole, or that takes no direct I/O serves a guest wrong bytes or costs it its
//! memory, and says nothing. Each is tried on real files, before a guest writes.

use std::fs::{self, File};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_block_sys::DataExtents;
use snafu::{OptionExt, ResultExt, ensure};

use crate::delta::{BLOCK, DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use crate::engine::error::{
    BlockSnafu, EngineError, FileSystemSnafu, IoSnafu, PathIoSnafu, Result,
};
use crate::engine::io::{FileIo, PositionalIo};
use crate::file::{create_delta, read_full, write_full, written_blocks};

/// The blocks of a probe's disk.
const BLOCKS: u64 = 16;
/// The allocate-ahead shift of the second probe: chunks of four blocks.
const AHEAD: u8 = 2;

/// Checks that the file system of the directory `dir` holds deltas:
///
/// 1. its own blocks divide a delta's block;
/// 2. it takes direct I/O at an alignment of at most a block;
/// 3. a written block of zeros, and only it, is found as data;
/// 4. a punch gives a block back;
/// 5. it has hard links;
/// 6. where writers allocate ahead (`allocate_ahead`), a block allocated and never written is
///    told from a written one, also while the page cache holds both.
///
/// Each check runs on files of a directory of its own in `dir`, which is removed.
pub fn probe(dir: &Path, allocate_ahead: bool) -> Result<()> {
    static PROBES: AtomicU64 = AtomicU64::new(0);
    let own = dir.join(format!(
        ".probe-{}-{}",
        std::process::id(),
        PROBES.fetch_add(1, Ordering::Relaxed)
    ));
    // One that a process of the same number left when it died within a probe.
    let _ = fs::remove_dir_all(&own);
    fs::create_dir(&own).context(PathIoSnafu {
        op: "create the probe's directory",
        path: &own,
    })?;
    let checked = check(dir, &own, allocate_ahead);
    let removed = fs::remove_dir_all(&own).context(PathIoSnafu {
        op: "remove the probe's directory",
        path: &own,
    });
    checked.and(removed)
}

/// `result`, with the failure of a call that the file system does not have as its refusal for
/// `reason`.
fn needs<T>(dir: &Path, reason: &'static str, result: Result<T>) -> Result<T> {
    use rustix::io::Errno;
    let absent = |error: &EngineError| {
        let answers = [Errno::OPNOTSUPP, Errno::NOTTY, Errno::NOSYS, Errno::PERM];
        let errno = error.raw_os_error();
        errno.is_some_and(|errno| answers.iter().any(|of| of.raw_os_error() == errno))
            || matches!(error, EngineError::Io { error, .. }
                if error.kind() == std::io::ErrorKind::Unsupported)
    };
    match result {
        Err(error) if absent(&error) => FileSystemSnafu { dir, reason }.fail(),
        other => other,
    }
}

fn check(dir: &Path, own: &Path, allocate_ahead: bool) -> Result<()> {
    let refuse = |reason: &'static str| FileSystemSnafu { dir, reason };
    let stat = rustix::fs::statvfs(own)
        .map_err(std::io::Error::from)
        .context(PathIoSnafu {
            op: "stat the file system",
            path: own,
        })?;
    ensure!(
        stat.f_frsize > 0 && BLOCK.is_multiple_of(stat.f_frsize),
        refuse("its blocks do not divide 4 KiB")
    );

    let written = Probed::create(dir, own, "written", 0)?;
    written.write(1, 0)?;
    ensure!(
        written.data()? == [written.at(1..2)],
        refuse("SEEK_DATA and SEEK_HOLE do not find a written block of zeros, and only it")
    );
    let punched = written.cached.punch_hole(written.at(1..2).start, BLOCK);
    let op = "punch a block of the probe";
    needs(dir, "it punches no holes", punched.context(IoSnafu { op }))?;
    ensure!(
        written.data()?.is_empty(),
        refuse("a punched block is not given back")
    );
    let link = own.join("link");
    let linked = fs::hard_link(&written.path, &link).context(PathIoSnafu {
        op: "link a file of the probe",
        path: &link,
    });
    needs(dir, "it has no hard links", linked)?;

    if !allocate_ahead {
        return Ok(());
    }
    let ahead = Probed::create(dir, own, "ahead", AHEAD)?;
    let chunk = ahead.at(0..1 << AHEAD);
    let len = chunk.end - chunk.start;
    let allocated = ahead.cached.allocate(chunk.start, len);
    let op = "allocate a chunk of the probe ahead";
    needs(
        dir,
        "it allocates no blocks ahead",
        allocated.context(IoSnafu { op }),
    )?;
    ahead.write(1, 7)?;
    // Its pages in the page cache: an unwritten extent is then reported as data by a seek.
    let mut read = vec![0u8; len as usize];
    read_full(&ahead.cached, &mut read, chunk.start, "read the chunk back")?;
    let owned = written_blocks(&ahead.file, &ahead.header);
    let owned = needs(dir, "it has no extent map (FS_IOC_FIEMAP)", owned)?;
    ensure!(
        matches!(owned.as_slice(), [blocks] if *blocks == (1..2)),
        refuse("its extent map does not tell a block allocated ahead from a written one")
    );
    Ok(())
}

/// A delta of a probe: its file through the page cache and through direct I/O.
struct Probed {
    path: PathBuf,
    header: DeltaHeader,
    file: File,
    cached: PositionalIo,
    direct: PositionalIo,
}

impl Probed {
    /// The probe's file `name` in `own`, for the delta root `dir`.
    fn create(dir: &Path, own: &Path, name: &str, allocate_ahead: u8) -> Result<Self> {
        let refuse = |reason: &'static str| FileSystemSnafu { dir, reason };
        let header = DeltaHeader {
            size: BLOCKS * BLOCK,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "base".to_owned(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::Direct,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead,
            rebase: false,
            remote: None,
        };
        let path = own.join(name);
        let file = create_delta(&path, &header)?;
        let cached = PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "dup a file of the probe",
        })?);
        let (direct, align) =
            crate::engine::direct::open(&path, None)?.context(refuse("it takes no direct I/O"))?;
        ensure!(
            align.memory <= BLOCK && align.offset <= BLOCK,
            refuse("its direct I/O asks for an alignment above 4 KiB")
        );
        Ok(Probed {
            path,
            header,
            file,
            cached,
            direct: PositionalIo::new(direct),
        })
    }

    /// The payload's bytes of `blocks`.
    fn at(&self, blocks: Range<u64>) -> Range<u64> {
        let payload = self.header.layout().payload_offset;
        payload + blocks.start * BLOCK..payload + blocks.end * BLOCK
    }

    /// Writes `block` full of `byte` through direct I/O.
    fn write(&self, block: u64, byte: u8) -> Result<()> {
        let bytes = vec![byte; 2 * BLOCK as usize];
        let from = bytes.as_ptr().align_offset(BLOCK as usize);
        let aligned = bytes.get(from..from.saturating_add(BLOCK as usize));
        write_full(
            &self.direct,
            aligned.unwrap_or(&bytes),
            self.at(block..block + 1).start,
            "write a block of the probe through direct I/O",
        )
    }

    /// The payload's runs of data as the file system seeks them.
    fn data(&self) -> Result<Vec<Range<u64>>> {
        DataExtents::collect(&self.file, self.at(0..BLOCKS)).context(BlockSnafu)
    }
}

#[cfg(test)]
#[path = "probe.test.rs"]
mod tests;
