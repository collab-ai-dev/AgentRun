//! The directory of one sandbox's disk versions and the files in it.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use snafu::{ResultExt, ensure};

use crate::error::{IoSnafu, RefusedSnafu, Result};
use crate::names::{check_name, is_temporary, temporary_name};
use crate::root::{DeltaRoot, create_dir, link_once, make_read_only, remove_name, rename};

/// The directory of every store of a delta root, inside it.
pub const VERSIONS_DIR: &str = "versions";

/// What the name of a version's record ends with; the rest is its sequence number, written with
/// [`SEQUENCE_DIGITS`] digits so that the text order is the numeric one.
pub const RECORD_SUFFIX: &str = ".version";

/// The digits of a sequence number in a record's name.
pub const SEQUENCE_DIGITS: usize = 20;

/// The file that holds the first sequence number no version ever had.
pub const GIVEN_FILE: &str = "given";

/// The chain that the next upload goes over.
pub const UPLOADED_FILE: &str = "uploaded.json";

/// What the newest chains of the store hold of distinct blocks, and which files those were: a
/// number that costs a read of every map of them.
pub const PRESENT_FILE: &str = "present.json";

/// The directory that exists exactly while a version waits for its upload.
pub const UPLOAD_DIR: &str = "upload";

/// What a record being written is called until it is whole.
const NEXT_SUFFIX: &str = ".next";

/// The name of the record of the version with sequence number `sequence`.
pub fn record_name(sequence: u64) -> String {
    format!("{sequence:0SEQUENCE_DIGITS$}{RECORD_SUFFIX}")
}

/// The sequence number a record's name holds, if it is one.
pub fn sequence_of(name: &str) -> Option<u64> {
    let digits = name.strip_suffix(RECORD_SUFFIX)?;
    (digits.len() == SEQUENCE_DIGITS && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// The store of one sandbox: `versions/<sandbox>/`, mode 0700, with the sealed files its
/// versions stand on, their indexes, the record of each version, the identity of each disk's
/// base, the sequence number given out, and what an upload left.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VersionsDir {
    path: PathBuf,
}

impl VersionsDir {
    /// The store of `sandbox` under `root`, its directory created if absent.
    pub fn open(root: &DeltaRoot, sandbox: &str) -> Result<Self> {
        check_name(sandbox)?;
        let versions = root.versions()?;
        let path = versions.join(sandbox);
        create_dir(&path, 0o700)?;
        Ok(VersionsDir { path })
    }

    /// The store at `path`, which exists.
    pub fn at(path: &Path) -> Self {
        VersionsDir {
            path: path.to_path_buf(),
        }
    }

    /// Its directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path of the file `name` in it.
    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// Whether the store holds the file `name`.
    pub fn holds(&self, name: &str) -> bool {
        fs::symlink_metadata(self.file(name)).is_ok()
    }

    /// Every name the directory holds, temporary names left out.
    pub fn names(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.path).context(IoSnafu {
            op: "read a version store",
            path: &self.path,
        })? {
            let entry = entry.context(IoSnafu {
                op: "read a version store",
                path: &self.path,
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_temporary(&name) {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    /// The records of its versions, by sequence number, oldest first; a record that was being
    /// written is removed first, so no reader ever sees half of one.
    pub fn records(&self) -> Result<Vec<(u64, Vec<u8>)>> {
        let mut records = Vec::new();
        for name in self.names()? {
            if name.ends_with(NEXT_SUFFIX) {
                remove_name(&self.file(&name))?;
                continue;
            }
            let Some(sequence) = sequence_of(&name) else {
                continue;
            };
            let path = self.file(&name);
            let bytes = fs::read(&path).context(IoSnafu {
                op: "read a version's record",
                path: &path,
            })?;
            records.push((sequence, bytes));
        }
        records.sort_by_key(|(sequence, _)| *sequence);
        Ok(records)
    }

    /// Writes the record of the version `sequence`: under a staging name, then renamed. From the
    /// rename the version exists.
    pub fn write_record(&self, sequence: u64, bytes: &[u8]) -> Result<()> {
        let name = record_name(sequence);
        let staged = self.file(&format!("{name}{NEXT_SUFFIX}"));
        fs::write(&staged, bytes).context(IoSnafu {
            op: "write a version's record",
            path: &staged,
        })?;
        rename(&staged, &self.file(&name)).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// Removes the record of the version `sequence`, before its files go.
    pub fn remove_record(&self, sequence: u64) -> Result<()> {
        remove_name(&self.file(&record_name(sequence)))
    }

    /// The first sequence number that no version ever had: the larger of what `given` says and
    /// one above the largest record.
    pub fn given(&self, records: &[(u64, Vec<u8>)]) -> Result<u64> {
        let path = self.file(GIVEN_FILE);
        let given = match fs::read_to_string(&path) {
            Ok(text) => text.trim().parse::<u64>().ok().unwrap_or(0),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "read the sequence given",
                    path: &path,
                });
            }
        };
        let after = records.last().map_or(0, |(sequence, _)| sequence + 1);
        Ok(given.max(after))
    }

    /// Writes the first sequence number that no version ever had, by a rename. A drop of the
    /// newest version writes it before it removes the record; no other drop lowers it.
    pub fn give(&self, next: u64) -> Result<()> {
        let staged = self.file(&temporary_name(GIVEN_FILE, "given"));
        fs::write(&staged, format!("{next}\n")).context(IoSnafu {
            op: "write the sequence given",
            path: &staged,
        })?;
        rename(&staged, &self.file(GIVEN_FILE)).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// Links the sealed delta `name` of the chain directory `from` into the store, and gives it
    /// the mode a VMM reads. A file the store has already is left as it is.
    pub fn link_delta(&self, from: &Path, name: &str) -> Result<()> {
        check_name(name)?;
        let to = self.file(name);
        link_once(&from.join(name), &to)?;
        make_read_only(&to)
    }

    /// Takes the name `name` off the store and leaves the unlink of its blocks to the caller:
    /// the file is renamed into `merging/` under a name of its own, so that the last name of a
    /// large file goes with no lock held. Answers the path to unlink, or `None` where the store
    /// did not hold the name.
    pub fn stage_removal(&self, root: &DeltaRoot, name: &str) -> Result<Option<PathBuf>> {
        let from = self.file(name);
        let Ok(meta) = fs::symlink_metadata(&from) else {
            return Ok(None);
        };
        let aside = root.merging().join(temporary_name(
            &format!("dropped-{}", meta.ino()),
            "version",
        ));
        rename(&from, &aside)?;
        Ok(Some(aside))
    }

    /// Takes the whole store away: renamed into `merging/` under a name of its own. Answers the
    /// path to remove with no lock held. What the store kept on other file systems must be
    /// dropped before.
    pub fn stage_end(&self, root: &DeltaRoot) -> Result<PathBuf> {
        let name = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let aside = root.merging().join(temporary_name(&name, "ended"));
        rename(&self.path, &aside)?;
        Ok(aside)
    }

    /// The identity of the disk `disk`'s base as the store wrote it, or `None` where the store
    /// has no version of that disk yet.
    pub fn disk_id(&self, disk: &str) -> Result<Option<Vec<u8>>> {
        let path = self.file(&disk_id_name(disk)?);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context(IoSnafu {
                op: "read a disk's base identity",
                path: &path,
            }),
        }
    }

    /// Writes the identity of the disk `disk`'s base, by a rename: the first take of that disk
    /// writes it, after the base is kept and before the links and the record.
    pub fn put_disk_id(&self, disk: &str, bytes: &[u8]) -> Result<()> {
        let name = disk_id_name(disk)?;
        let staged = self.file(&temporary_name(&name, "id"));
        fs::write(&staged, bytes).context(IoSnafu {
            op: "write a disk's base identity",
            path: &staged,
        })?;
        rename(&staged, &self.file(&name)).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// The inodes of the files the disk `disk` of a clone began with: no fold for garbage takes
    /// one of them in, since it is the source's file and a copy would free nothing.
    pub fn inherited(&self, disk: &str) -> Result<Vec<u64>> {
        let path = self.file(&inherited_name(disk)?);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "read the inherited files",
                    path: &path,
                });
            }
        };
        Ok(text
            .lines()
            .filter_map(|line| line.trim().parse::<u64>().ok())
            .collect())
    }

    /// Writes the inodes the disk `disk` of a clone began with, by a rename.
    pub fn put_inherited(&self, disk: &str, inodes: &[u64]) -> Result<()> {
        let name = inherited_name(disk)?;
        let mut text = String::new();
        for inode in inodes {
            text.push_str(&format!("{inode}\n"));
        }
        let staged = self.file(&temporary_name(&name, "inherited"));
        fs::write(&staged, text).context(IoSnafu {
            op: "write the inherited files",
            path: &staged,
        })?;
        rename(&staged, &self.file(&name)).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// The bytes of the small file `name`, or `None` where the store has none.
    pub fn read_file(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let path = self.file(name);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context(IoSnafu {
                op: "read a file of a version store",
                path: &path,
            }),
        }
    }

    /// Writes the small file `name`, by a rename.
    pub fn put_file(&self, name: &str, bytes: &[u8]) -> Result<()> {
        check_name(name)?;
        let staged = self.file(&temporary_name(name, "put"));
        fs::write(&staged, bytes).context(IoSnafu {
            op: "write a file of a version store",
            path: &staged,
        })?;
        rename(&staged, &self.file(name)).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })
    }

    /// Makes `upload/`, before the record of a version that is to be durable.
    pub fn open_upload(&self) -> Result<PathBuf> {
        let path = self.file(UPLOAD_DIR);
        create_dir(&path, 0o700)?;
        Ok(path)
    }

    /// Whether a version waits for its upload.
    pub fn uploading(&self) -> bool {
        self.file(UPLOAD_DIR).is_dir()
    }
}

/// `<disk>.id`.
fn disk_id_name(disk: &str) -> Result<String> {
    check_disk(disk)?;
    Ok(format!("{disk}.id"))
}

/// `<disk>.inherited`.
fn inherited_name(disk: &str) -> Result<String> {
    check_disk(disk)?;
    Ok(format!("{disk}.inherited"))
}

/// Refuses a disk name that is not one word of lower-case letters: it is part of a file name.
fn check_disk(disk: &str) -> Result<()> {
    ensure!(
        !disk.is_empty()
            && disk.len() <= 16
            && disk.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
        RefusedSnafu {
            reason: "a disk of a version store is named by lower-case letters",
        }
    );
    Ok(())
}

#[cfg(test)]
#[path = "dir.test.rs"]
mod tests;
