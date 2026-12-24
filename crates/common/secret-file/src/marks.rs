//! What tells that a file was written or replaced, without reading it.

use std::path::{Path, PathBuf};

/// The device, inode, size and time of one file; none where there is no file.
type Mark = Option<(u64, u64, u64, i64, i64)>;

/// The marks of some files at one moment. Two that are equal mean that no file was replaced or
/// written between them, as far as the file system tells. Links are followed, for a mounted Secret
/// changes by the link of its directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileMarks(Vec<(PathBuf, Mark)>);

impl FileMarks {
    /// The marks of `paths` now. Take them before the files are read: what changes during the read
    /// then shows the next time.
    pub fn of<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Self {
        FileMarks(
            paths
                .into_iter()
                .map(|path| (path.as_ref().to_path_buf(), mark(path.as_ref())))
                .collect(),
        )
    }

    /// The marks of the same files now.
    pub fn again(&self) -> Self {
        FileMarks::of(self.0.iter().map(|(path, _)| path))
    }
}

fn mark(path: &Path) -> Mark {
    use std::os::unix::fs::MetadataExt;
    let found = std::fs::metadata(path).ok()?;
    Some((
        found.dev(),
        found.ino(),
        found.len(),
        found.mtime(),
        found.mtime_nsec(),
    ))
}

#[cfg(test)]
#[path = "marks.test.rs"]
mod tests;
