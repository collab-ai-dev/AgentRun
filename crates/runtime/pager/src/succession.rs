//! Succession records: what a pager keeps so a replacement remote process can take over its
//! VMM's descriptor, and what a capture reads of them.
//!
//! - `pager.vm.json`: the VMM's identity and regions, written before the pager serves.
//! - `pager.reading`: one byte mapped shared, set before every read of the descriptor and
//!   cleared once every removal the read returned is recorded; a removal that cannot be
//!   appended leaves it set for good.
//! - `pager.removals`: an append-only journal of 16-byte records, first and end page as u64
//!   little-endian, one `write` each.
//! - `pager.discarded`: the published bitmap of discarded pages.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_artifact_format::GenerationBitmap;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{IoSnafu, PagerError, Result};
use crate::geometry::GuestRegion;
use crate::peer::PeerIdentity;
use crate::sets::PageSet;

/// The bytes of one journal record.
pub const JOURNAL_RECORD: usize = 16;
/// A capture tries the journal's length this often...
pub const CAPTURE_RETRY: Duration = Duration::from_micros(50);
/// ...for at most this long.
pub const CAPTURE_WAIT: Duration = Duration::from_millis(5);

/// The journal of removals.
#[derive(Debug)]
pub struct RemovalJournal {
    file: File,
}

impl RemovalJournal {
    /// Opens (creating) the journal at `path` for appends.
    pub fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .context(IoSnafu {
                op: format!("open {}", path.display()),
            })?;
        Ok(RemovalJournal { file })
    }

    /// Appends the removal of pages `range` in one `write`.
    pub fn append(&mut self, range: Range<u64>) -> io::Result<()> {
        let mut record = [0u8; JOURNAL_RECORD];
        record[..8].copy_from_slice(&range.start.to_le_bytes());
        record[8..].copy_from_slice(&range.end.to_le_bytes());
        let n = self.file.write(&record)?;
        if n != JOURNAL_RECORD {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "a short record"));
        }
        Ok(())
    }
}

/// The records of a journal's bytes. A torn one is refused: the pages it names were discarded, and
/// a pager that does not know them would bring them back.
pub fn journal_records(bytes: &[u8]) -> Result<Vec<Range<u64>>> {
    if !bytes.len().is_multiple_of(JOURNAL_RECORD) {
        return Err(PagerError::refused(
            "a removal journal",
            format!("{} bytes, whose last record is torn", bytes.len()),
        ));
    }
    Ok(bytes
        .chunks_exact(JOURNAL_RECORD)
        .map(|r| {
            let word = |at: usize| {
                let mut w = [0u8; 8];
                w.copy_from_slice(&r[at..at + 8]);
                u64::from_le_bytes(w)
            };
            word(0)..word(8)
        })
        .collect())
}

/// Loads a predecessor's removals into `removed`: its published bitmap (of the image's page
/// count), then every journal record.
pub fn load_removals(
    removed: &PageSet,
    published: Option<&GenerationBitmap>,
    journal: &[u8],
) -> Result<()> {
    if let Some(bitmap) = published {
        removed.insert_bitmap(bitmap)?;
    }
    for range in journal_records(journal)? {
        if range.start > range.end || range.end > removed.pages() {
            return Err(PagerError::refused(
                "a removal journal",
                format!("a record {range:?} outside {} pages", removed.pages()),
            ));
        }
        removed.insert(range);
    }
    Ok(())
}

/// The reading mark.
#[derive(Debug)]
pub struct ReadingMark {
    #[cfg(unix)]
    flag: agentrun_uffd_sys::SharedFlag,
}

impl ReadingMark {
    /// Creates the mark at `path`, clear.
    #[cfg(unix)]
    pub fn create(path: &Path) -> Result<Self> {
        let op = || format!("create {}", path.display());
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .context(IoSnafu { op: op() })?;
        file.write_all(&[0]).context(IoSnafu { op: op() })?;
        let flag = agentrun_uffd_sys::SharedFlag::map(&file).context(IoSnafu { op: op() })?;
        Ok(ReadingMark { flag })
    }

    /// Sets the mark: a read of the descriptor begins.
    pub fn set(&self) {
        #[cfg(unix)]
        self.flag.set();
    }

    /// Clears the mark: every removal read is recorded.
    pub fn clear(&self) {
        #[cfg(unix)]
        self.flag.clear();
    }

    /// Whether the mark is set.
    pub fn is_set(&self) -> bool {
        #[cfg(unix)]
        return self.flag.is_set();
        #[cfg(not(unix))]
        false
    }
}

/// The mark as a successor or a capture reads it from its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkRead {
    Clear,
    Set,
    Missing,
    Unreadable,
}

/// Reads the mark at `path`. A replacement serves only where it reads `Clear`.
pub fn read_mark(path: &Path) -> MarkRead {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return MarkRead::Missing,
        Err(_) => return MarkRead::Unreadable,
    };
    let mut byte = [0u8; 1];
    match file.read(&mut byte) {
        Ok(1) if byte[0] == 0 => MarkRead::Clear,
        Ok(1) => MarkRead::Set,
        _ => MarkRead::Unreadable,
    }
}

/// The journal's length a capture takes: read with the mark clear on both sides of the read,
/// trying every 50 µs for at most 5 ms; whole records only.
pub fn capture_journal_length(mark: &Path, journal: &Path) -> Result<u64> {
    let begun = Instant::now();
    loop {
        if read_mark(mark) == MarkRead::Clear {
            let len = match std::fs::metadata(journal) {
                Ok(meta) => meta.len(),
                Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
                Err(error) => {
                    return Err(error).context(IoSnafu {
                        op: format!("stat {}", journal.display()),
                    });
                }
            };
            if read_mark(mark) == MarkRead::Clear {
                return Ok(len - len % JOURNAL_RECORD as u64);
            }
        }
        if begun.elapsed() >= CAPTURE_WAIT {
            return Err(PagerError::refused(
                "a capture of the removals",
                "the reading mark stayed set for 5 ms",
            ));
        }
        std::thread::sleep(CAPTURE_RETRY);
    }
}

/// `pager.vm.json`: the VMM a pager serves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VmRecord {
    pub peer: PeerIdentity,
    pub regions: Vec<RecordedRegion>,
}

/// A region as the record keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedRegion {
    pub host: u64,
    pub size: u64,
    pub offset: u64,
}

impl From<GuestRegion> for RecordedRegion {
    fn from(r: GuestRegion) -> Self {
        RecordedRegion {
            host: r.host,
            size: r.size,
            offset: r.offset,
        }
    }
}

impl VmRecord {
    /// Writes the record to `path` by a rename, so a reader finds it whole or not at all.
    pub fn write(&self, path: &Path) -> Result<()> {
        let body = serde_json::to_vec(self)
            .map_err(|e| PagerError::refused("a VM record", e.to_string()))?;
        write_replacing(path, &body)
    }

    /// Reads the record at `path`, which must name `expected`.
    pub fn read(path: &Path, expected: &PeerIdentity) -> Result<Self> {
        let body = std::fs::read(path).context(IoSnafu {
            op: format!("read {}", path.display()),
        })?;
        let record: VmRecord = serde_json::from_slice(&body)
            .map_err(|e| PagerError::refused("a VM record", e.to_string()))?;
        if record.peer != *expected {
            return Err(PagerError::refused(
                "a VM record",
                "it names another VMM than the one expected",
            ));
        }
        Ok(record)
    }
}

/// Writes `body` to `path` by a staging file and a rename.
pub fn write_replacing(path: &Path, body: &[u8]) -> Result<()> {
    let staging = path.with_extension("tmp");
    let op = || format!("write {}", path.display());
    std::fs::write(&staging, body).context(IoSnafu { op: op() })?;
    std::fs::rename(&staging, path).context(IoSnafu { op: op() })
}

#[cfg(test)]
#[path = "succession.test.rs"]
mod tests;
