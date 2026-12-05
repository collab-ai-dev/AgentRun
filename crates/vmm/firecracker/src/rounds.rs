//! Dirty page rounds: the sets of pages a running guest wrote, taken while it runs, journaled,
//! copied out of the VMM's memory, and given back before a capture.
//!
//! For each request the node lends a fresh directory `round-set/` (mode 0711) holding the file
//! `set`, made for the VMM's account; the VMM writes a harvest into it whole, or reads a set to
//! give back from it. A harvested set moves into the VM's journal (`rounds/NNNNNNNN.set`) by
//! rename before any page is read; the journal is the node's alone. A harvest whose answer never
//! came stays unsettled: before the next exchange of the dirty record the node sends one request
//! the VMM answers at once, and only its answer proves the harvest ended.
//!
//! The file format is the dirty set of `agentrun-cow`.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use agentrun_cow::{DirtySet, DirtySlot};
use agentrun_vmm_driver::round_owned::OwnedRuns;
use snafu::ResultExt;

use crate::error::{FirecrackerError, FormatSnafu, Result};
use crate::memory_layout::MemoryLayout;

/// The directory a round's request is lent, in the run directory.
pub const ROUND_SET_DIR: &str = "round-set";
/// The file in it.
pub const SET_FILE: &str = "set";
/// The journal of sets, in the run directory.
pub const JOURNAL_DIR: &str = "rounds";
/// The pages a round copies, in the round's directory, at their image offsets.
pub const ROUND_MEMORY_FILE: &str = "round.memory";
/// The set a round copied, in the round's directory.
pub const ROUND_SET_FILE: &str = "round.set";
/// The most bytes one copy reads.
pub const COPY_BATCH_BYTES: usize = 8 << 20;
/// The most runs one copy reads.
pub const COPY_BATCH_RUNS: usize = 1024;

/// The path a request names, relative to the run directory.
pub fn bitmap_path() -> String {
    format!("{ROUND_SET_DIR}/{SET_FILE}")
}

/// A VM's rounds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rounds {
    /// The rounds taken since the journal was last given back.
    pub taken: u32,
    /// The sets in the journal, oldest first.
    pub journal: Vec<PathBuf>,
    /// A harvest whose answer never came.
    pub unsettled: bool,
    /// The rounds ended as failed: the stop captures every page.
    pub failed: bool,
    /// The slots of the last harvest, which a set derived from a file's extents names.
    pub slots: Option<(u64, Vec<DirtySlot>)>,
}

/// The directory lent for one request.
#[derive(Debug)]
pub struct LentSet {
    dir: PathBuf,
}

impl LentSet {
    /// Makes `round-set/` fresh in `run_dir`, with `set` made for `owner` (none where the node
    /// does not change owners) holding `contents`, or empty for a harvest.
    pub fn prepare(run_dir: &Path, owner: Option<(u32, u32)>, contents: &[u8]) -> io::Result<Self> {
        let dir = run_dir.join(ROUND_SET_DIR);
        remove_tree(&dir)?;
        fs::DirBuilder::new().mode(0o711).create(&dir)?;
        let file = dir.join(SET_FILE);
        let handle = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)?;
        if !contents.is_empty() {
            handle.write_all_at(contents, 0)?;
        }
        if let Some((uid, gid)) = owner {
            std::os::unix::fs::fchown(&handle, Some(uid), Some(gid))?;
        }
        Ok(LentSet { dir })
    }

    /// The lent directory at `run_dir` as a dead control process left it.
    pub fn left_in(run_dir: &Path) -> Option<Self> {
        let dir = run_dir.join(ROUND_SET_DIR);
        dir.is_dir().then_some(LentSet { dir })
    }

    /// The set the VMM wrote, where it decodes whole.
    pub fn read(&self) -> Result<DirtySet> {
        let bytes = fs::read(self.dir.join(SET_FILE))
            .map_err(|error| FirecrackerError::host("read a harvested set", error))?;
        DirtySet::decode(&bytes).context(FormatSnafu {
            what: "a harvested set",
        })
    }

    /// Moves the set into the journal of `run_dir` as set `number` by rename.
    pub fn journal(&self, run_dir: &Path, number: u32) -> io::Result<PathBuf> {
        let journal = run_dir.join(JOURNAL_DIR);
        match fs::DirBuilder::new().mode(0o700).create(&journal) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let target = journal.join(format!("{number:08}.set"));
        fs::rename(self.dir.join(SET_FILE), &target)?;
        Ok(target)
    }

    /// Removes the lent directory.
    pub fn remove(self) -> io::Result<()> {
        remove_tree(&self.dir)
    }
}

fn remove_tree(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The next journal number after the sets already in it.
pub fn next_number(rounds: &Rounds) -> u32 {
    rounds
        .journal
        .iter()
        .filter_map(|path| path.file_stem()?.to_str()?.parse::<u32>().ok())
        .max()
        .map_or(1, |n| n.saturating_add(1))
}

/// The journal's sets on disk, oldest first: what an adoption finds.
pub fn read_journal(run_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut sets = Vec::new();
    let listing = match fs::read_dir(run_dir.join(JOURNAL_DIR)) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(sets),
        Err(error) => return Err(error),
    };
    for entry in listing {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "set") {
            sets.push(path);
        }
    }
    sets.sort();
    Ok(sets)
}

/// A run of written pages of one slot: the host address, the image offset and the length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRun {
    pub host_address: u64,
    pub file_offset: u64,
    pub len: u64,
}

/// The runs of written pages of a set, in slot and page order, each placed in the image by the
/// layout. A page whose guest address the layout does not hold refuses the set.
pub fn page_runs(set: &DirtySet, layout: &MemoryLayout) -> Result<Vec<PageRun>> {
    let page = set.page_size;
    let mut runs: Vec<PageRun> = Vec::new();
    for slot in &set.slots {
        for index in slot.written_pages() {
            let delta = index.saturating_mul(page);
            let guest = slot.guest_address.saturating_add(delta);
            let Some(file_offset) = layout.file_offset(guest) else {
                return Err(FirecrackerError::refused(format!(
                    "a written page at guest address {guest:#x} is outside the guest's memory"
                )));
            };
            let host_address = slot.host_address.saturating_add(delta);
            match runs.last_mut() {
                Some(last)
                    if last.host_address + last.len == host_address
                        && last.file_offset + last.len == file_offset =>
                {
                    last.len += page;
                }
                _ => runs.push(PageRun {
                    host_address,
                    file_offset,
                    len: page,
                }),
            }
        }
    }
    Ok(runs)
}

/// The set of the pages a file of the image holds data at, in the slots of `slots`: what a held
/// capture gives back of its own pages. `extents` are the file's data ranges, image offsets.
pub fn set_of_extents(
    page_size: u64,
    slots: &[DirtySlot],
    layout: &MemoryLayout,
    extents: &[std::ops::Range<u64>],
) -> Result<DirtySet> {
    let mut out: Vec<DirtySlot> = slots
        .iter()
        .map(|slot| {
            DirtySlot::new(
                slot.slot,
                slot.guest_address,
                slot.size,
                slot.host_address,
                page_size,
            )
        })
        .collect::<agentrun_cow::Result<_>>()
        .context(FormatSnafu {
            what: "a set of a file's pages",
        })?;
    for extent in extents {
        let mut offset = extent.start - extent.start % page_size;
        while offset < extent.end {
            if let Some(guest) = layout.guest_address(offset)
                && let Some(slot) = out.iter_mut().find(|slot| {
                    guest >= slot.guest_address && guest - slot.guest_address < slot.size
                })
            {
                slot.mark((guest - slot.guest_address) / page_size)
                    .context(FormatSnafu {
                        what: "a set of a file's pages",
                    })?;
            }
            offset = offset.saturating_add(page_size);
        }
    }
    Ok(DirtySet {
        page_size,
        slots: out,
    })
}

/// What a copy of a set read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyReport {
    /// Pages copied.
    pub pages: u64,
    /// Pages that faulted (the guest gave them back): left out.
    pub unreadable: u64,
    /// The byte runs of the image the copy wrote.
    pub owned: OwnedRuns,
}

/// Copies each run of a set from the VMM's memory into `out` at its image offset, in batches of
/// at most 8 MiB and 1,024 runs; a short read falls back to one page at a time, and a page that
/// faults is counted and left out.
pub fn copy_runs(
    reader: &dyn RemoteMemory,
    runs: &[PageRun],
    page_size: u64,
    out: &File,
) -> Result<CopyReport> {
    let mut report = CopyReport::default();
    let mut buffer: Vec<u8> = Vec::new();
    let mut start = 0;
    while start < runs.len() {
        let mut end = start;
        let mut bytes = 0usize;
        while end < runs.len() && end - start < COPY_BATCH_RUNS {
            let len = usize::try_from(runs[end].len).unwrap_or(usize::MAX);
            if bytes > 0 && bytes.saturating_add(len) > COPY_BATCH_BYTES {
                break;
            }
            bytes = bytes.saturating_add(len);
            end += 1;
        }
        let batch = &runs[start..end];
        buffer.resize(bytes, 0);
        let remote: Vec<(u64, usize)> = batch
            .iter()
            .map(|run| {
                (
                    run.host_address,
                    usize::try_from(run.len).unwrap_or(usize::MAX),
                )
            })
            .collect();
        match reader.read(&remote, &mut buffer) {
            Ok(read) if read == bytes => {
                let mut at = 0usize;
                for run in batch {
                    let len = usize::try_from(run.len).unwrap_or(usize::MAX);
                    out.write_all_at(&buffer[at..at + len], run.file_offset)
                        .map_err(|error| FirecrackerError::host("write a round's pages", error))?;
                    at += len;
                    report.pages += run.len / page_size;
                    report
                        .owned
                        .push(run.file_offset..run.file_offset + run.len);
                }
            }
            _ => {
                let page = usize::try_from(page_size).unwrap_or(4096);
                buffer.resize(page, 0);
                for run in batch {
                    let mut offset = 0u64;
                    while offset < run.len {
                        match reader.read(&[(run.host_address + offset, page)], &mut buffer) {
                            Ok(read) if read == page => {
                                out.write_all_at(&buffer, run.file_offset + offset)
                                    .map_err(|error| {
                                        FirecrackerError::host("write a round's pages", error)
                                    })?;
                                report.pages += 1;
                                let at = run.file_offset + offset;
                                report.owned.push(at..at + page_size);
                            }
                            _ => report.unreadable += 1,
                        }
                        offset += page_size;
                    }
                }
            }
        }
        start = end;
    }
    Ok(report)
}

/// Reads another process's memory.
pub trait RemoteMemory {
    /// Reads the remote ranges `(address, length)` into `local`, in order; answers the bytes read.
    fn read(&self, remote: &[(u64, usize)], local: &mut [u8]) -> io::Result<usize>;
}

/// The memory of a VMM process, read with `process_vm_readv`.
#[derive(Clone, Copy, Debug)]
pub struct ProcessMemory {
    pub pid: u32,
}

#[cfg(target_os = "linux")]
impl RemoteMemory for ProcessMemory {
    #[allow(unsafe_code)]
    fn read(&self, remote: &[(u64, usize)], local: &mut [u8]) -> io::Result<usize> {
        let pid = libc::pid_t::try_from(self.pid)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let local_iov = libc::iovec {
            iov_base: local.as_mut_ptr().cast(),
            iov_len: local.len(),
        };
        let remote_iov: Vec<libc::iovec> = remote
            .iter()
            .map(|(address, len)| libc::iovec {
                iov_base: *address as usize as *mut libc::c_void,
                iov_len: *len,
            })
            .collect();
        let count = libc::c_ulong::try_from(remote_iov.len())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: the one local iovec covers `local`, a buffer this call borrows exclusively for
        // its whole length; the remote iovecs name addresses of another process, which the kernel
        // reads under its own checks and never through this process's memory; both arrays live
        // until the call returns.
        let read =
            unsafe { libc::process_vm_readv(pid, &local_iov, 1, remote_iov.as_ptr(), count, 0) };
        if read < 0 {
            return Err(io::Error::last_os_error());
        }
        usize::try_from(read).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    }
}

#[cfg(not(target_os = "linux"))]
impl RemoteMemory for ProcessMemory {
    fn read(&self, remote: &[(u64, usize)], local: &mut [u8]) -> io::Result<usize> {
        let _ = (remote, local, self.pid);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "another process's memory is read only on Linux",
        ))
    }
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
