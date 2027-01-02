//! Succession records: what a pager keeps so a replacement remote process can take over its
//! VMM's descriptor, and what a capture reads of them.
//!
//! - `pager.vm.json`: the VMM's identity and regions, written before the pager serves.
//! - `pager.reading`: one byte mapped shared, set before every read of the descriptor and
//!   cleared once every removal the read returned is recorded; a removal that cannot be
//!   appended leaves it set for good.
//! - `pager.removals`: a journal of 16-byte records, first and end page as u64 little-endian, one
//!   `write` each.
//! - `pager.discarded`: the published bitmap of discarded pages. A journal that grew long is folded
//!   into it: the bitmap of every page discarded so far is published, and then the journal begins
//!   again. Who reads both reads **the journal first**: what it no longer holds, the bitmap does.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_artifact_format::GenerationBitmap;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{IoSnafu, PagerError, Result};
use crate::geometry::{GuestRegion, Regions};
use crate::peer::PeerIdentity;
use crate::sets::PageSet;

/// The bytes of one journal record.
pub const JOURNAL_RECORD: usize = 16;
/// The bytes of records after which the journal is folded into the bitmap: 65,536 discards.
pub const JOURNAL_FOLD_BYTES: u64 = 1 << 20;
/// A capture tries the journal's length this often...
pub const CAPTURE_RETRY: Duration = Duration::from_micros(50);
/// ...for at most this long.
pub const CAPTURE_WAIT: Duration = Duration::from_millis(5);

/// The succession records of one VM's pager, in a directory of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    dir: PathBuf,
}

/// What a replacement takes over of its predecessor.
#[derive(Debug)]
pub struct Inherited {
    /// Where the VMM holds the image.
    pub regions: Regions,
    /// Every page its guest discarded so far: [`crate::Pager::inherit`] takes them before it serves.
    pub removed: GenerationBitmap,
    /// The journal, which goes on.
    pub journal: RemovalJournal,
    /// The mark, clear.
    pub mark: ReadingMark,
}

impl Records {
    /// The records in `dir`.
    pub fn in_dir(dir: &Path) -> Self {
        Records {
            dir: dir.to_path_buf(),
        }
    }

    fn vm(&self) -> PathBuf {
        self.dir.join("pager.vm.json")
    }

    fn mark(&self) -> PathBuf {
        self.dir.join("pager.reading")
    }

    fn journal(&self) -> PathBuf {
        self.dir.join("pager.removals")
    }

    fn published(&self) -> PathBuf {
        self.dir.join("pager.discarded")
    }

    /// Begins the records of a VM's first pager, `vm` in the lead: a process that ends before the mark
    /// is there has no successor.
    pub fn begin(&self, vm: &VmRecord) -> Result<(RemovalJournal, ReadingMark)> {
        for stale in [self.mark(), self.journal(), self.published()] {
            match std::fs::remove_file(&stale) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(error).context(IoSnafu {
                        op: format!("remove {}", stale.display()),
                    });
                }
                _ => {}
            }
        }
        vm.write(&self.vm())?;
        let journal = RemovalJournal::open(&self.journal(), &self.published())?;
        Ok((journal, ReadingMark::create(&self.mark())?))
    }

    /// The VMM whose pager kept these records.
    pub fn vmm(&self) -> Result<PeerIdentity> {
        VmRecord::load(&self.vm()).map(|record| record.peer)
    }

    /// What the pager of the VMM `expected` left to its successor, for an image of `pages` pages. It
    /// is refused where the reading mark is not clear: what its predecessor read then is lost.
    pub fn inherit(&self, expected: &PeerIdentity, pages: u64) -> Result<Inherited> {
        let record = VmRecord::read(&self.vm(), expected)?;
        let regions = Regions::checked(
            "a VM record",
            record.regions.into_iter().map(GuestRegion::from).collect(),
            pages.saturating_mul(agentrun_artifact_format::PAGE_SIZE),
        )?;
        let mark = read_mark(&self.mark());
        if mark != MarkRead::Clear {
            return Err(PagerError::refused(
                "a takeover",
                format!("the reading mark is {mark:?}: a discard may be lost"),
            ));
        }
        let records = self.journal_bytes()?;
        let removed = PageSet::new(pages);
        let published = read_published(&self.published(), pages)?;
        load_removals(&removed, published.as_ref(), &records)?;
        Ok(Inherited {
            regions,
            removed: removed.to_bitmap(),
            journal: RemovalJournal::open(&self.journal(), &self.published())?,
            mark: ReadingMark::create(&self.mark())?,
        })
    }

    /// Whether the reading mark is clear: a process killed now leaves a whole record.
    pub fn is_whole(&self) -> bool {
        read_mark(&self.mark()) == MarkRead::Clear
    }

    fn journal_bytes(&self) -> Result<Vec<u8>> {
        let path = self.journal();
        match std::fs::read(&path) {
            Ok(records) => Ok(records),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error).context(IoSnafu {
                op: format!("read {}", path.display()),
            }),
        }
    }

    /// Every page that the guest gave back, of an image of `pages` pages, as a capture takes them
    /// **while the guest is stopped**: once it runs again, later discards join them.
    pub fn captured(&self, pages: u64) -> Result<GenerationBitmap> {
        let length = capture_journal_length(&self.mark(), &self.journal())?;
        let mut records = self.journal_bytes()?;
        records.truncate(usize::try_from(length).unwrap_or(usize::MAX));
        let removed = PageSet::new(pages);
        let published = read_published(&self.published(), pages)?;
        load_removals(&removed, published.as_ref(), &records)?;
        Ok(removed.to_bitmap())
    }
}

/// The journal of removals.
#[derive(Debug)]
pub struct RemovalJournal {
    file: File,
    /// Where the bitmap is published.
    published: PathBuf,
    bytes: u64,
    /// The length at which it is folded: later after a fold that failed.
    fold_at: u64,
}

impl RemovalJournal {
    /// Opens (creating) the journal at `path` for appends; its bitmap is published at `published`.
    pub fn open(path: &Path, published: &Path) -> Result<Self> {
        let op = || format!("open {}", path.display());
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .context(IoSnafu { op: op() })?;
        let bytes = file.metadata().context(IoSnafu { op: op() })?.len();
        Ok(RemovalJournal {
            file,
            published: published.to_path_buf(),
            bytes,
            fold_at: JOURNAL_FOLD_BYTES,
        })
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
        self.bytes += JOURNAL_RECORD as u64;
        Ok(())
    }

    /// Whether the journal grew long enough to be folded.
    pub fn is_long(&self) -> bool {
        self.bytes >= self.fold_at
    }

    /// Publishes `removed`, every page discarded so far, and begins the journal again. A process
    /// that ends between the two leaves both, which say the same. After a failure the journal goes
    /// on as it is, and is folded once it grew by as much again.
    pub fn fold(&mut self, removed: &PageSet) -> Result<()> {
        self.fold_at = self.bytes.saturating_add(JOURNAL_FOLD_BYTES);
        write_replacing(&self.published, &removed.to_bitmap().encode())?;
        self.file.set_len(0).context(IoSnafu {
            op: "begin the journal of removals again",
        })?;
        self.bytes = 0;
        self.fold_at = JOURNAL_FOLD_BYTES;
        Ok(())
    }
}

/// The bitmap published at `path` of an image of `pages` pages; none where no journal was folded
/// yet.
fn read_published(path: &Path, pages: u64) -> Result<Option<GenerationBitmap>> {
    let op = || format!("read {}", path.display());
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context(IoSnafu { op: op() }),
    };
    GenerationBitmap::decode(&bytes, pages)
        .map(Some)
        .map_err(|error| PagerError::refused("a bitmap of discarded pages", error.to_string()))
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

impl From<RecordedRegion> for GuestRegion {
    fn from(r: RecordedRegion) -> Self {
        GuestRegion {
            host: r.host,
            size: r.size,
            offset: r.offset,
        }
    }
}

impl VmRecord {
    /// The record of the VMM `peer`, which holds the image in `regions`.
    pub fn new(peer: PeerIdentity, regions: &Regions) -> Self {
        VmRecord {
            peer,
            regions: regions.regions().iter().map(|r| (*r).into()).collect(),
        }
    }

    /// Writes the record to `path` by a rename, so a reader finds it whole or not at all.
    pub fn write(&self, path: &Path) -> Result<()> {
        let body = serde_json::to_vec(self)
            .map_err(|e| PagerError::refused("a VM record", e.to_string()))?;
        write_replacing(path, &body)
    }

    fn load(path: &Path) -> Result<Self> {
        let body = std::fs::read(path).context(IoSnafu {
            op: format!("read {}", path.display()),
        })?;
        serde_json::from_slice(&body).map_err(|e| PagerError::refused("a VM record", e.to_string()))
    }

    /// Reads the record at `path`, which must name `expected`.
    pub fn read(path: &Path, expected: &PeerIdentity) -> Result<Self> {
        let record = VmRecord::load(path)?;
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
