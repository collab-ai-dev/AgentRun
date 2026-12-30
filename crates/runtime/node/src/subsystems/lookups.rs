//! What a start and a teardown find by name, so that neither lists a directory whose size is the
//! node's: the store's file that a checkpoint's image is a link of, and the names of a VMM
//! process's runs.

use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_chains::DeltaRoot;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::entry::image_uses::uses;

/// How long the stores are not listed again: a burst of restores of an image that no store holds
/// lists them once.
const LIST_AGAIN: Duration = Duration::from_secs(1);

/// A file of a file system: its device and its inode.
pub(super) type FileId = (u64, u64);

/// The files at the top of the node's image stores, by what they are.
#[derive(Debug, Default)]
pub(super) struct StoreImages {
    listed: Mutex<Listed>,
}

#[derive(Debug, Default)]
struct Listed {
    at: Option<Instant>,
    files: AHashMap<FileId, PathBuf>,
}

impl StoreImages {
    /// The file of `stores` that is `file`: a use of it, told before it is looked at. The stores
    /// are listed where it is not known, or is not there any more, at most once in
    /// [`LIST_AGAIN`]; those who miss together wait for one list.
    pub(super) fn find(
        &self,
        file: FileId,
        stores: impl FnOnce() -> Vec<PathBuf>,
    ) -> Option<PathBuf> {
        let mut listed = self.listed.lock();
        if let Some(path) = listed.files.get(&file)
            && stands(path, file)
        {
            return Some(path.clone());
        }
        if listed.at.is_some_and(|at| at.elapsed() < LIST_AGAIN) {
            return None;
        }
        listed.files.clear();
        for store in stores() {
            let entries = std::fs::read_dir(store).into_iter().flatten().flatten();
            for entry in entries {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                if let Some(id) = regular(&path) {
                    listed.files.entry(id).or_insert(path);
                }
            }
        }
        listed.at = Some(Instant::now());
        let path = listed.files.get(&file)?;
        stands(path, file).then(|| path.clone())
    }
}

/// Whether the store's `path` is still `file`; an eviction that comes after this keeps it.
fn stands(path: &Path, file: FileId) -> bool {
    uses(path);
    regular(path) == Some(file)
}

/// What the regular file `path` is; none for anything else.
fn regular(path: &Path) -> Option<FileId> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    meta.is_file().then(|| (meta.dev(), meta.ino()))
}

/// The names `vms/<run>` that lead to each VMM process's chain directory, by the process.
#[derive(Debug, Default)]
pub(super) struct RunNames {
    known: Mutex<Known>,
}

#[derive(Debug, Default)]
struct Known {
    /// Whether the names of the process before this one are among them.
    listed: bool,
    names: AHashMap<String, Vec<PathBuf>>,
}

impl RunNames {
    /// Keeps that `path` was made a name of the directory of the process `own`.
    pub(super) fn named(&self, own: &str, path: PathBuf) {
        let mut known = self.known.lock();
        known.names.entry(own.to_owned()).or_default().push(path);
    }

    /// The names of the directory of the process `own`. The first question lists `roots`, for
    /// the names a control process before this one made; no later one does.
    pub(super) fn of<'r>(
        &self,
        own: &str,
        roots: impl Iterator<Item = &'r DeltaRoot>,
    ) -> io::Result<Vec<PathBuf>> {
        let mut known = self.known.lock();
        if !known.listed {
            for root in roots {
                for entry in std::fs::read_dir(root.vms())? {
                    let path = entry?.path();
                    let Ok(target) = std::fs::read_link(&path) else {
                        continue;
                    };
                    let names = known
                        .names
                        .entry(target.to_string_lossy().into_owned())
                        .or_default();
                    if !names.contains(&path) {
                        names.push(path);
                    }
                }
            }
            known.listed = true;
        }
        Ok(known.names.get(own).cloned().unwrap_or_default())
    }

    /// Lets the names of the process `own` go: its directory is gone.
    pub(super) fn forget(&self, own: &str) {
        self.known.lock().names.remove(own);
    }
}

#[cfg(test)]
#[path = "lookups.test.rs"]
mod tests;
