//! Delta files on disk: the header, the writer's map rebuilt from its allocation, the sealed
//! map loaded page by page, the creation of a writer, the seal and the unseal of a writer no
//! engine holds, and the writer's lock.

use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_block_sys::{DataExtents, FileMapping, data_from};
use snafu::{ResultExt, ensure};

use crate::delta::{
    BLOCK, DeltaHeader, DeltaLayout, HEADER, MAP_PAGE, Ownership, OwnershipMap, PartKind,
    ZERO_MAP_PAGE_CRC, check_map_bytes,
};
use crate::engine::error::{
    BlockSnafu, FileSnafu, FormatSnafu, IoSnafu, LockedSnafu, PathIoSnafu, Result, ShortSnafu,
};
use crate::engine::io::{FileIo, PositionalIo};
use crate::error::{ChecksumSnafu, Format, FormatError};

const PAGE: usize = MAP_PAGE as usize;
/// A sealed map is read at most this many pages after each seek for data.
const MAP_READ_PAGES: u64 = 16;
/// A writer's recorded map is read in pieces of at most this many bytes.
const RECORDED_PIECE: u64 = 256 << 10;
/// A seal writes at most this many map pages in one write: 1 MiB.
const SEAL_RUN_PAGES: u64 = 256;

/// Reads all of `buf` at `offset`, or fails with a short transfer.
pub(crate) fn read_full(
    io: &dyn FileIo,
    buf: &mut [u8],
    offset: u64,
    op: &'static str,
) -> Result<()> {
    let n = io.read_at(buf, offset).context(IoSnafu { op })?;
    ensure!(
        n == buf.len(),
        ShortSnafu {
            op,
            expected: buf.len() as u64,
            actual: n as u64,
        }
    );
    Ok(())
}

/// Writes all of `buf` at `offset`, or fails with a short transfer.
pub(crate) fn write_full(io: &dyn FileIo, buf: &[u8], offset: u64, op: &'static str) -> Result<()> {
    let n = io.write_at(buf, offset).context(IoSnafu { op })?;
    ensure!(
        n == buf.len(),
        ShortSnafu {
            op,
            expected: buf.len() as u64,
            actual: n as u64,
        }
    );
    Ok(())
}

/// Reads and decodes the header of the delta `io` reads.
pub fn read_header(io: &dyn FileIo) -> Result<DeltaHeader> {
    let mut bytes = vec![0u8; HEADER as usize];
    read_full(io, &mut bytes, 0, "read the delta header")?;
    DeltaHeader::decode(&bytes).context(FormatSnafu)
}

/// The header of the delta that `file` is; none where it is no delta: no regular file, one
/// shorter than a header, or one of another magic. A header of this format that does not read or
/// decode is an error, so a damaged writer is never taken for a raw disk.
pub fn delta_header(file: &File) -> Result<Option<DeltaHeader>> {
    let meta = file.metadata().context(IoSnafu {
        op: "stat the drive's file",
    })?;
    if !meta.is_file() || meta.len() < HEADER {
        return Ok(None);
    }
    let mut bytes = vec![0u8; HEADER as usize];
    file.read_exact_at(&mut bytes, 0).context(IoSnafu {
        op: "read the delta header",
    })?;
    match DeltaHeader::decode(&bytes) {
        Ok(header) => Ok(Some(header)),
        Err(FormatError::Magic { .. }) => Ok(None),
        Err(error) => Err(error).context(FormatSnafu),
    }
}

/// Refuses a file whose length is not exactly the one its header makes it.
pub fn check_length(file: &File, header: &DeltaHeader) -> Result<()> {
    let length = file
        .metadata()
        .context(IoSnafu {
            op: "stat the delta",
        })?
        .len();
    header.check_file_length(length).context(FormatSnafu)
}

/// Gives `mark` every run of blocks whose byte in a writer's map, as it lies on disk, is not
/// `inherit`, in order. Only the parts of the map that hold data are read: a hole reads as
/// `inherit`.
fn recorded_runs(
    file: &File,
    io: &dyn FileIo,
    layout: &DeltaLayout,
    mark: &mut dyn FnMut(Range<u64>, Ownership) -> Result<()>,
) -> Result<()> {
    let start = layout.map_offset();
    let mut bytes = Vec::new();
    for run in DataExtents::new(file, start..start + layout.map_len) {
        let run = run.context(BlockSnafu)?;
        let mut at = run.start;
        while at < run.end {
            let end = run.end.min(at + RECORDED_PIECE);
            bytes.resize((end - at) as usize, 0);
            read_full(io, &mut bytes, at, "read the writer's map")?;
            let mut block = at - start;
            check_map_bytes(layout.blocks, block, &bytes).context(FormatSnafu)?;
            for same in bytes.chunk_by(|a, b| a == b) {
                let next = block + same.len() as u64;
                if let Some(ownership @ (Ownership::Data | Ownership::Zero)) =
                    same.first().copied().and_then(Ownership::from_byte)
                {
                    mark(block..next, ownership)?;
                }
                block = next;
            }
            at = end;
        }
    }
    Ok(())
}

/// The block ranges of a writer's written allocation: each data run of its payload, less the
/// extents allocated ahead and never written where the writer allocates ahead.
pub fn written_blocks(file: &File, header: &DeltaHeader) -> Result<Vec<Range<u64>>> {
    let layout = header.layout();
    let payload = layout.payload_offset..layout.file_length();
    let runs = if header.allocate_ahead > 0 {
        FileMapping::written(file, payload).context(BlockSnafu)?
    } else {
        DataExtents::collect(file, payload).context(BlockSnafu)?
    };
    Ok(runs
        .into_iter()
        .map(|run| {
            let first = (run.start - layout.payload_offset) / BLOCK;
            let end = (run.end - layout.payload_offset).div_ceil(BLOCK);
            first..end.min(layout.blocks)
        })
        .filter(|blocks| !blocks.is_empty())
        .collect())
}

/// Whether a writer records its data writes in its map as well as by their allocation.
///
/// On Linux the payload's allocation records a data write exactly (`SEEK_DATA` at block
/// granularity, `FS_IOC_FIEMAP` for extents allocated ahead), so a data write writes no metadata.
/// Elsewhere a filesystem may report a closed file's holes as data (APFS does, in chunks of
/// several blocks), so the engine also writes the map bytes of a data write after its payload,
/// and a rebuild takes those bytes as the written allocation.
pub const RECORDS_DATA: bool = !cfg!(target_os = "linux");

/// Gives `mark` what a writer's file says of its blocks, whether the writer closed or died:
/// every recorded byte that is not `inherit` as `zero`, then every written block of the payload
/// as `data`; what comes later wins. The work follows what the writer changed and not the size of
/// its disk.
pub(crate) fn recover_writer(
    file: &File,
    io: &dyn FileIo,
    header: &DeltaHeader,
    mark: &mut dyn FnMut(Range<u64>, Ownership) -> Result<()>,
) -> Result<()> {
    let layout = header.layout();
    if RECORDS_DATA {
        // The map's own `data` bytes are the written allocation.
        return recorded_runs(file, io, &layout, mark);
    }
    recorded_runs(file, io, &layout, &mut |blocks, _| {
        mark(blocks, Ownership::Zero)
    })?;
    for blocks in written_blocks(file, header)? {
        mark(blocks, Ownership::Data)?;
    }
    Ok(())
}

/// Rebuilds a writer's map ([`recover_writer`]).
pub fn rebuild_writer_map(
    file: &File,
    io: &dyn FileIo,
    header: &DeltaHeader,
) -> Result<OwnershipMap> {
    let mut map = OwnershipMap::new(header.size).context(FormatSnafu)?;
    recover_writer(file, io, header, &mut |blocks, ownership| {
        map.set_range(blocks, ownership).context(FormatSnafu)
    })?;
    Ok(map)
}

/// Loads the map of a writer whose map its only writer wrote whole, page by page as a seal writes
/// it, and left unsealed: every recorded byte as it lies, `data` included, whatever the payload's
/// allocation says. A layer filled in steps leaves its map so between them; a writer an engine
/// wrote is rebuilt instead ([`rebuild_writer_map`]).
pub fn load_written_map(
    file: &File,
    io: &dyn FileIo,
    header: &DeltaHeader,
) -> Result<OwnershipMap> {
    ensure!(
        !header.sealed,
        FileSnafu {
            reason: "a sealed delta's map loads with its CRCs",
        }
    );
    let mut map = OwnershipMap::new(header.size).context(FormatSnafu)?;
    recorded_runs(file, io, &header.layout(), &mut |blocks, ownership| {
        map.set_range(blocks, ownership).context(FormatSnafu)
    })?;
    Ok(map)
}

/// Whether nothing at all was written to the delta `file` after its header: one seek. A file that
/// answers no may still own nothing, where the filesystem's own blocks are larger than the header
/// or where it does not seek for data.
pub(crate) fn holds_only_its_header(file: &File, header: &DeltaHeader) -> Result<bool> {
    DataExtents::new(file, HEADER..header.file_length())
        .next()
        .transpose()
        .context(BlockSnafu)
        .map(|run| run.is_none())
}

/// Loads a sealed delta's complete map, after its exact length: one seek to the next map page
/// that holds data and one read of it and of up to 15 after it, whatever holes are among them, each
/// page's CRC checked as it loads. A page passed over is a hole, whose CRC must be the CRC of a page
/// of zeros. The restores of one checkpoint seek in one file at once, under its inode's lock.
pub fn load_sealed_map(file: &File, io: &dyn FileIo, header: &DeltaHeader) -> Result<OwnershipMap> {
    ensure!(
        header.sealed,
        FileSnafu {
            reason: "the file is a writer, not a sealed delta",
        }
    );
    check_length(file, header)?;
    let layout = header.layout();
    let mut crcs = vec![0u8; layout.crc_len as usize];
    read_full(io, &mut crcs, layout.crc_offset(), "read the map CRC table")?;
    let mut map = OwnershipMap::new(header.size).context(FormatSnafu)?;
    let pages = layout.map_pages();
    let mut loaded = vec![false; pages as usize];
    let start = layout.map_offset();
    let end = start + layout.map_len;
    let mut batch = vec![0u8; (MAP_READ_PAGES * MAP_PAGE) as usize];
    let mut next = 0u64;
    while let Some(data) = data_from(file, start + next * MAP_PAGE, end).context(BlockSnafu)? {
        let page = (data - start) / MAP_PAGE;
        let count = MAP_READ_PAGES.min(pages.saturating_sub(page));
        if count == 0 {
            break;
        }
        let bytes = &mut batch[..(count * MAP_PAGE) as usize];
        read_full(io, bytes, start + page * MAP_PAGE, "read the sealed map")?;
        for (i, chunk) in bytes.chunks_exact(PAGE).enumerate() {
            // A page of zeros is checked with the pages passed over.
            if chunk.iter().all(|b| *b == 0) {
                continue;
            }
            let p = page + i as u64;
            map.load_sealed_page(p, chunk, &crcs).context(FormatSnafu)?;
            loaded[p as usize] = true;
        }
        next = page + count;
    }
    for (page, loaded) in loaded.iter().enumerate() {
        if *loaded {
            continue;
        }
        let at = page * 4;
        let stored = u32::from_le_bytes([crcs[at], crcs[at + 1], crcs[at + 2], crcs[at + 3]]);
        if stored != ZERO_MAP_PAGE_CRC {
            let refused = ChecksumSnafu {
                format: Format::OwnershipMap,
                field: "map_crc",
                stored,
                computed: ZERO_MAP_PAGE_CRC,
            }
            .build();
            return Err(refused).context(FormatSnafu);
        }
    }
    Ok(map)
}

/// Creates a new delta at `path` (mode 0600; the call fails if the name exists): its header,
/// then its exact length, sparse.
pub fn create_delta(path: &Path, header: &DeltaHeader) -> Result<File> {
    create_with(path, header, |file, bytes| {
        let io = PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "dup the delta",
        })?);
        write_full(&io, bytes, 0, "write the delta header")
    })
}

/// [`create_delta`] that leaves no page of the file in the page cache, where the filesystem takes
/// direct I/O: the kernel has the cgroup that first makes a page of a file dirty write the whole
/// file back, and that is to be the one of whoever writes the payload.
pub fn create_uncached_delta(path: &Path, header: &DeltaHeader) -> Result<File> {
    create_with(path, header, |file, bytes| {
        let direct = crate::engine::direct::open(path, None)?;
        let io = PositionalIo::new(match direct {
            Some((direct, _)) => direct,
            None => file.try_clone().context(IoSnafu {
                op: "dup the delta",
            })?,
        });
        let mut room = vec![0u8; 2 * BLOCK as usize];
        let from = room.as_ptr().align_offset(BLOCK as usize);
        let aligned = room.get_mut(from..from.saturating_add(bytes.len()));
        let bytes = match aligned {
            Some(aligned) => {
                aligned.copy_from_slice(bytes);
                &*aligned
            }
            None => bytes,
        };
        write_full(&io, bytes, 0, "write the delta header past the page cache")
    })
}

fn create_with(
    path: &Path,
    header: &DeltaHeader,
    write: impl FnOnce(&File, &[u8]) -> Result<()>,
) -> Result<File> {
    let bytes = header.encode().context(FormatSnafu)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .context(PathIoSnafu {
            op: "create the delta",
            path,
        })?;
    let result = (|| {
        write(&file, &bytes[..])?;
        file.set_len(header.file_length()).context(IoSnafu {
            op: "set the delta's length",
        })
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}

/// Writes a remote part's descriptor at `path` (mode 0600; the call fails if the name exists):
/// `header`, sealed and naming its part, over the map `map` and no payload, at the file's exact
/// length; its map, its map's CRC table, then its header. A descriptor a write left torn is
/// refused by its header or its CRCs, and is written again by its holder.
pub fn write_descriptor(path: &Path, header: &DeltaHeader, map: &OwnershipMap) -> Result<File> {
    ensure!(
        header.part_kind == PartKind::RemoteDescriptor && header.sealed && header.remote.is_some(),
        FileSnafu {
            reason: "a descriptor is sealed and names its part",
        }
    );
    // The header refuses itself before anything is written.
    header.encode().context(FormatSnafu)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .context(PathIoSnafu {
            op: "create the descriptor",
            path,
        })?;
    let result = (|| {
        file.set_len(header.file_length()).context(IoSnafu {
            op: "set the descriptor's length",
        })?;
        let io = PositionalIo::new(file.try_clone().context(IoSnafu {
            op: "dup the descriptor",
        })?);
        let layout = header.layout();
        let pages = (0..layout.map_pages()).filter(|page| !map.page_is_inherit(*page));
        write_map_pages(&io, &layout, pages, |page, out| {
            if let Some(bytes) = map.page(page) {
                out.copy_from_slice(bytes);
            }
        })?;
        write_seal_tail(&io, header, &map.encode_crc_table()).map(|_| ())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}

/// Writes map pages `pages` (in order) of a seal, coalesced into runs of at most 256
/// consecutive pages per write; `fill` writes page `p`'s bytes into its buffer.
pub fn write_map_pages(
    io: &dyn FileIo,
    layout: &DeltaLayout,
    pages: impl IntoIterator<Item = u64>,
    mut fill: impl FnMut(u64, &mut [u8]),
) -> Result<()> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut run: Option<Range<u64>> = None;
    let flush = |run: &Range<u64>, buffer: &mut Vec<u8>| -> Result<()> {
        write_full(
            io,
            buffer,
            layout.map_offset() + run.start * MAP_PAGE,
            "write the sealed map",
        )?;
        buffer.clear();
        Ok(())
    };
    for page in pages {
        match &mut run {
            Some(r) if r.end == page && r.end - r.start < SEAL_RUN_PAGES => r.end += 1,
            Some(r) => {
                let done = r.clone();
                flush(&done, &mut buffer)?;
                run = Some(page..page + 1);
            }
            None => run = Some(page..page + 1),
        }
        let at = buffer.len();
        buffer.resize(at + PAGE, 0);
        fill(page, &mut buffer[at..]);
    }
    if let Some(r) = run {
        flush(&r, &mut buffer)?;
    }
    Ok(())
}

/// Writes the end of a seal: the map CRC table, then the header with `sealed = 1`. Returns the
/// sealed header.
pub fn write_seal_tail(io: &dyn FileIo, header: &DeltaHeader, crcs: &[u8]) -> Result<DeltaHeader> {
    let layout = header.layout();
    write_full(io, crcs, layout.crc_offset(), "write the map CRC table")?;
    let mut sealed = header.clone();
    sealed.sealed = true;
    let bytes = sealed.encode().context(FormatSnafu)?;
    write_full(io, &bytes[..], 0, "write the sealed header")?;
    Ok(sealed)
}

/// Seals the writer `io` reads and writes, which no engine holds (the caller holds its lock):
/// rebuilds its map from its allocation and recorded zeros, writes every map page that holds
/// an owned block, the CRC table, then the header with `sealed = 1`. A sealed file is left as
/// it is. Map pages are idempotent: a seal interrupted before its header is sealed again whole.
pub fn seal_file(file: &File, io: &dyn FileIo) -> Result<DeltaHeader> {
    let header = read_header(io)?;
    if header.sealed {
        return Ok(header);
    }
    check_writer(&header)?;
    check_length(file, &header)?;
    let map = rebuild_writer_map(file, io, &header)?;
    let layout = header.layout();
    let pages = (0..layout.map_pages()).filter(|p| !map.page_is_inherit(*p));
    write_map_pages(io, &layout, pages, |p, out| {
        if let Some(bytes) = map.page(p) {
            out.copy_from_slice(bytes);
        }
    })?;
    write_seal_tail(io, &header, &map.encode_crc_table())
}

/// Unseals a sealed writer no other chain links (the caller holds its lock): gives back any
/// allocation under a block that is not `data`, then rewrites the header with `sealed = 0` and
/// zeroes the map CRC table. The complete map stays: with nothing allocated under its `zero`
/// and `inherit` blocks it is a valid writer's map, and the writer's rebuild reads as the
/// sealed file did.
pub fn unseal_file(file: &File, io: &dyn FileIo) -> Result<DeltaHeader> {
    let header = read_header(io)?;
    if !header.sealed {
        return Ok(header);
    }
    check_writer(&header)?;
    let map = load_sealed_map(file, io, &header)?;
    clear_stray(file, io, &header.layout(), |block| {
        map.get(block) == Some(Ownership::Data)
    })?;
    write_unseal(io, &header)
}

/// Punches the payload of each allocated block that `is_data` does not call `data`: a failed
/// punch or a failed write may have left allocation there, which a writer's rebuild would read
/// as data. Where the map records data writes too ([`RECORDS_DATA`]), a rebuild does not read
/// the allocation, and nothing is punched.
pub(crate) fn clear_stray(
    file: &File,
    io: &dyn FileIo,
    layout: &DeltaLayout,
    is_data: impl Fn(u64) -> bool,
) -> Result<()> {
    if RECORDS_DATA {
        return Ok(());
    }
    let payload = layout.payload_offset..layout.file_length();
    for run in DataExtents::collect(file, payload).context(BlockSnafu)? {
        let first = (run.start - layout.payload_offset) / BLOCK;
        let end = (run.end - layout.payload_offset)
            .div_ceil(BLOCK)
            .min(layout.blocks);
        let mut block = first;
        while block < end {
            if is_data(block) {
                block += 1;
                continue;
            }
            let start = block;
            while block < end && !is_data(block) {
                block += 1;
            }
            io.punch_hole(layout.block_offset(start), (block - start) * BLOCK)
                .context(IoSnafu {
                    op: "punch a stray allocation",
                })?;
        }
    }
    Ok(())
}

/// Writes an unseal: the header with `sealed = 0`, then a zero map CRC table.
pub(crate) fn write_unseal(io: &dyn FileIo, header: &DeltaHeader) -> Result<DeltaHeader> {
    let mut writer = header.clone();
    writer.sealed = false;
    let bytes = writer.encode().context(FormatSnafu)?;
    write_full(io, &bytes[..], 0, "write the writer's header")?;
    let layout = header.layout();
    let zeros = vec![0u8; layout.crc_len as usize];
    write_full(io, &zeros, layout.crc_offset(), "zero the map CRC table")?;
    Ok(writer)
}

/// Refuses a file a disk engine, a fold and an unseal refuse: a remote part's descriptor or a
/// file that names a remote part.
pub(crate) fn check_writer(header: &DeltaHeader) -> Result<()> {
    ensure!(
        header.part_kind == PartKind::Payload && header.remote.is_none(),
        FileSnafu {
            reason: "a remote part's file holds no payload a disk engine writes",
        }
    );
    Ok(())
}

/// Takes the writer's exclusive lock (`flock`), retrying for at most `wait`, backing off from
/// 100 µs to 10 ms: a ring drops its file references only after its last completion, and a
/// child forked between `open` and `exec` holds the descriptor until it executes.
pub fn lock_exclusive(file: &File, path: &Path, wait: Duration) -> Result<()> {
    use rustix::fs::{FlockOperation, flock};
    let deadline = Instant::now() + wait;
    let mut backoff = Duration::from_micros(100);
    loop {
        match flock(file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => return Ok(()),
            Err(rustix::io::Errno::WOULDBLOCK) if Instant::now() < deadline => {
                std::thread::sleep(backoff.min(deadline.saturating_duration_since(Instant::now())));
                backoff = (backoff * 2).min(Duration::from_millis(10));
            }
            Err(rustix::io::Errno::WOULDBLOCK) => return LockedSnafu { path }.fail(),
            Err(errno) => {
                return Err(std::io::Error::from(errno)).context(PathIoSnafu { op: "flock", path });
            }
        }
    }
}

/// Releases the writer's lock.
pub(crate) fn unlock(file: &File) -> Result<()> {
    use rustix::fs::{FlockOperation, flock};
    flock(file, FlockOperation::Unlock)
        .map_err(std::io::Error::from)
        .context(IoSnafu { op: "flock" })
}

#[cfg(test)]
#[path = "file.test.rs"]
mod tests;
