//! A flat memory image's directory and its entry.
//!
//! An **image directory** is `flat-memory/<image id>/` of a data directory. It holds the image
//! (a complete memory file, read only) and, written last, the **entry** (`entry.json`): the
//! chain the image realizes, the generations of that chain it holds (base first), the image ID,
//! the image file's name, length and identity (device and inode), and `read_first`, the runs a
//! restore reads ahead. A directory whose entry is missing is a build that did not finish.
//!
//! A generation is named by the names of its objects (owned and zero bitmaps, data and frame
//! index), as the chain document names them: two chains whose oldest generations name the same
//! objects hold the same pages there, so an image of one is a base of the other.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use agentrun_artifact_format::{
    ChainObject, Generation, GenerationData, MAX_GENERATIONS, MemoryChainDocument, ObjectName,
    PAGE_SIZE, PageRun,
};
use agentrun_identity::{ChainIdentity, Uuid};
use serde::{Deserialize, Serialize};

/// The entry's name in its image directory.
pub const ENTRY_FILE: &str = "entry.json";
/// The image's name in an image directory the node builds.
pub const IMAGE_FILE: &str = "memory.img";
/// The directory of builds in progress under each `flat-memory/`. A build writes its image
/// directory there and renames it into place whole; the reconcile never touches it.
pub const STAGING_DIR: &str = "staging";

/// The share of the guest's memory `read_first` holds at most: an eighth.
pub const READ_FIRST_SHARE: u64 = 8;
/// The least `read_first` may hold, whatever the guest's size: 128 MiB.
pub const READ_FIRST_FLOOR_BYTES: u64 = 128 << 20;
/// The most `read_first` holds: 1 GiB.
pub const READ_FIRST_CEILING_BYTES: u64 = 1 << 30;
/// The most runs `read_first` holds.
pub const READ_FIRST_MOST_RUNS: usize = 4_096;
/// Two reads apart by at most this many pages are one run of `read_first`.
pub const READ_FIRST_JOIN_PAGES: u64 = 8;

/// An image's ID: a UUIDv7, so the lowest is the oldest, and its text names the image's
/// directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ImageId(Uuid);

impl ImageId {
    /// A new ID.
    pub fn new() -> Self {
        ImageId(Uuid::now_v7())
    }

    /// The ID of `uuid`.
    pub const fn from_uuid(uuid: Uuid) -> Self {
        ImageId(uuid)
    }

    /// The ID a directory's name spells, in its one spelling.
    pub fn parse(name: &str) -> Option<Self> {
        Uuid::parse(name).ok().map(ImageId)
    }
}

impl Default for ImageId {
    fn default() -> Self {
        ImageId::new()
    }
}

impl std::fmt::Display for ImageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

/// One generation as the names of its objects.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerationNames {
    /// The owned bitmap.
    pub owned: String,
    /// The zero bitmap.
    pub zero: String,
    /// The data, where the generation holds any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The frame index of compressed data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
}

impl GenerationNames {
    /// The names of `generation`'s objects.
    pub fn of(generation: &Generation) -> Self {
        let name = |object: &ChainObject| object.name.to_string();
        let (data, index) = match &generation.data {
            GenerationData::Empty => (None, None),
            GenerationData::Raw { object } => (Some(name(object)), None),
            GenerationData::Zfile { object, index, .. } => (Some(name(object)), Some(name(index))),
        };
        GenerationNames {
            owned: name(&generation.owned),
            zero: name(&generation.zero),
            data,
            index,
        }
    }

    /// The generations of `document`, base first.
    pub fn of_chain(document: &MemoryChainDocument) -> Vec<Self> {
        document.generations.iter().map(Self::of).collect()
    }

    fn valid(&self) -> bool {
        let names = [
            Some(&self.owned),
            Some(&self.zero),
            self.data.as_ref(),
            self.index.as_ref(),
        ];
        names
            .into_iter()
            .flatten()
            .all(|text| ObjectName::parse(text).is_ok())
            && (self.index.is_none() || self.data.is_some())
    }
}

/// A run of the image a restore reads first, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRun {
    /// Its first byte.
    pub offset: u64,
    /// Its length.
    pub len: u64,
}

/// What an image directory's entry file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryFile {
    /// No entry: a build that did not finish.
    Missing,
    /// An entry that does not read or parse.
    Unparsed,
    /// The entry.
    Parsed(FlatEntry),
}

/// An image directory's entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlatEntry {
    /// The image's ID, which names its directory.
    pub image_id: ImageId,
    /// The chain the image was made of.
    pub chain: ChainIdentity,
    /// The generations of the chain the image holds, base first.
    pub generations: Vec<GenerationNames>,
    /// The image file's name in the directory.
    pub image: String,
    /// The image's length in bytes.
    pub length: u64,
    /// The image file's device.
    pub device: u64,
    /// The image file's inode.
    pub inode: u64,
    /// The runs a restore reads ahead, in file order.
    pub read_first: Vec<ReadRun>,
}

impl FlatEntry {
    /// The entry of the image file `dir`/`image`, as it stands now.
    pub fn describe(
        dir: &Path,
        image_id: ImageId,
        chain: ChainIdentity,
        generations: Vec<GenerationNames>,
        image: &str,
        read_first: Vec<ReadRun>,
    ) -> io::Result<Self> {
        let meta = fs::symlink_metadata(dir.join(image))?;
        Ok(FlatEntry {
            image_id,
            chain,
            generations,
            image: image.to_owned(),
            length: meta.len(),
            device: meta.dev(),
            inode: meta.ino(),
            read_first,
        })
    }

    /// Writes the entry into `dir`, whole: a temporary file renamed over the entry's name.
    pub fn write(&self, dir: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        let temporary = dir.join(format!(".{ENTRY_FILE}.tmp"));
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, dir.join(ENTRY_FILE))
    }

    /// The entry file of the image directory `dir`.
    pub fn read(dir: &Path) -> EntryFile {
        match fs::read(dir.join(ENTRY_FILE)) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(entry) => EntryFile::Parsed(entry),
                Err(_) => EntryFile::Unparsed,
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => EntryFile::Missing,
            Err(_) => EntryFile::Unparsed,
        }
    }

    /// Whether the entry is complete in its directory `dir`, named `id`: it names `id`, its
    /// fields keep their rules, and its image is a regular file of the recorded length and
    /// identity with no write bit.
    pub fn complete(&self, dir: &Path, id: ImageId) -> bool {
        if self.image_id != id || !self.valid() {
            return false;
        }
        fs::symlink_metadata(dir.join(&self.image)).is_ok_and(|meta| {
            meta.file_type().is_file()
                && meta.len() == self.length
                && meta.dev() == self.device
                && meta.ino() == self.inode
                && meta.permissions().mode() & 0o222 == 0
        })
    }

    /// The image file's path in `dir`.
    pub fn image_path(&self, dir: &Path) -> std::path::PathBuf {
        dir.join(&self.image)
    }

    fn valid(&self) -> bool {
        let image_name = !self.image.is_empty()
            && !self.image.starts_with('.')
            && !self.image.contains('/')
            && self.image != ENTRY_FILE;
        image_name
            && !self.generations.is_empty()
            && self.generations.len() <= MAX_GENERATIONS
            && self.generations.iter().all(GenerationNames::valid)
            && runs_valid(&self.read_first, self.length)
    }
}

/// Whether `runs` are runs of a file of `length` bytes: whole pages, not empty, in file order,
/// apart, within the file, and at most [`READ_FIRST_MOST_RUNS`].
fn runs_valid(runs: &[ReadRun], length: u64) -> bool {
    let mut next = 0u64;
    runs.len() <= READ_FIRST_MOST_RUNS
        && runs.iter().all(|run| {
            let end = run.offset.checked_add(run.len);
            let fits = run.len > 0
                && run.offset.is_multiple_of(PAGE_SIZE)
                && run.len.is_multiple_of(PAGE_SIZE)
                && run.offset >= next
                && end.is_some_and(|end| end <= length);
            next = end.unwrap_or(u64::MAX);
            fits
        })
}

/// The most `read_first` holds of a guest of `memory_bytes`: an eighth of it, at least
/// [`READ_FIRST_FLOOR_BYTES`] and at most [`READ_FIRST_CEILING_BYTES`], never more than the
/// memory itself.
pub fn read_first_bound(memory_bytes: u64) -> u64 {
    (memory_bytes / READ_FIRST_SHARE)
        .clamp(READ_FIRST_FLOOR_BYTES, READ_FIRST_CEILING_BYTES)
        .min(memory_bytes)
}

/// `read_first` of a chain whose read record is `record` (the runs of pages a restore read, in
/// the order it read them) over a memory of `memory_bytes`: the earliest reads within
/// [`read_first_bound`], in file order, joined across gaps of at most
/// [`READ_FIRST_JOIN_PAGES`] pages. Where they make more than [`READ_FIRST_MOST_RUNS`] runs, the
/// earliest half of them is taken, and half again, until the runs fit.
pub fn read_first_of(record: &[PageRun], memory_bytes: u64) -> Vec<ReadRun> {
    let memory_pages = memory_bytes / PAGE_SIZE;
    let recorded = record
        .iter()
        .map(|run| run.pages)
        .fold(0u64, u64::saturating_add);
    let mut budget = (read_first_bound(memory_bytes) / PAGE_SIZE).min(recorded);
    loop {
        let runs = earliest_runs(record, budget, memory_pages);
        if runs.len() <= READ_FIRST_MOST_RUNS || budget <= 1 {
            return runs
                .into_iter()
                .take(READ_FIRST_MOST_RUNS)
                .map(|(first, pages)| ReadRun {
                    offset: first * PAGE_SIZE,
                    len: pages * PAGE_SIZE,
                })
                .collect();
        }
        budget /= 2;
    }
}

/// The first `budget` pages `record` read, within `memory_pages`, as joined runs of pages in
/// file order: `(first page, pages)`.
fn earliest_runs(record: &[PageRun], budget: u64, memory_pages: u64) -> Vec<(u64, u64)> {
    let mut taken: Vec<(u64, u64)> = Vec::new();
    let mut left = budget;
    for run in record {
        if left == 0 {
            break;
        }
        let first = run.first_page.min(memory_pages);
        let end = run
            .first_page
            .saturating_add(run.pages)
            .min(memory_pages)
            .min(first.saturating_add(left));
        if end > first {
            taken.push((first, end));
            left -= end - first;
        }
    }
    taken.sort_unstable();
    let mut joined: Vec<(u64, u64)> = Vec::new();
    for (first, end) in taken {
        match joined.last_mut() {
            Some(last) if first <= last.1.saturating_add(READ_FIRST_JOIN_PAGES) => {
                last.1 = last.1.max(end);
            }
            _ => joined.push((first, end)),
        }
    }
    joined
        .into_iter()
        .map(|(first, end)| (first, end - first))
        .collect()
}

#[cfg(test)]
#[path = "entry.test.rs"]
mod tests;
