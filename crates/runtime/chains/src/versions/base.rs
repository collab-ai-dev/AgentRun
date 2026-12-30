//! What the chains of one disk of a store stand on, known by its content and never by its path.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use snafu::{ResultExt, ensure};

use crate::error::{IoSnafu, RecordSnafu, RefusedSnafu, Result};
use crate::names::check_name;
use crate::root::{link, remove_name};
use crate::versions::dir::VersionsDir;

/// What a hard link across file systems answers.
const XDEV: i32 = rustix::io::Errno::XDEV.raw_os_error();

/// What makes two bases the same base. A path is no identity: a base built again at the same
/// path has other content, and a chain over the old one would read garbage in silence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum BaseIdentity {
    /// A decoded image, which a node names by the digest of its chain.
    Image { digest: String, bytes: u64 },
    /// A scratch base that `mkfs` made on this node: its size and its modification time. An
    /// image whose build sets a fixed time must never be known this way, since two of them can
    /// agree; a scratch base has the time of its own build.
    File {
        bytes: u64,
        modified_s: i64,
        modified_ns: u32,
    },
    /// A read-only device, by the hash of its content. Never the descriptor the serving process
    /// keeps it by: that is a lease, and the device would stay started as long as the versions.
    Device { content: String, bytes: u64 },
    /// The image of holes under an import: it has no content, so its size is all of it.
    Holes { bytes: u64 },
}

/// What one disk of a store stands on: the identity of its base, the name the chains call it by
/// in the store, and the group by which every VMM reads the store's files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskBase {
    /// The base's identity.
    pub base: BaseIdentity,
    /// How the chains name it.
    pub name: String,
    /// The group every VMM reads the files by.
    pub readers: u32,
}

impl DiskBase {
    /// Its bytes as the store holds them.
    pub fn encode(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|error| {
            RecordSnafu {
                what: "a disk's base identity",
                reason: error.to_string(),
            }
            .build()
        })
    }

    /// The identity a store wrote, refusing a field it does not know: a field that comes later
    /// is a new format for every node, and a record that cannot be read fails the open.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes).map_err(|error| {
            RecordSnafu {
                what: "a disk's base identity",
                reason: error.to_string(),
            }
            .build()
        })
    }

    /// Refuses a base that is not the one the store's versions stand on.
    pub fn check(&self, base: &BaseIdentity) -> Result<()> {
        ensure!(
            &self.base == base,
            RefusedSnafu {
                reason: "the disk stands on another base than its versions",
            }
        );
        Ok(())
    }
}

/// The identity of the file base `base`: its size and its modification time to the nanosecond,
/// which is what a scratch base of this node has of its own. A file that has no block of its
/// disk reads as zeros from end to end: it is the image of holes, whichever file of that size it
/// is and whenever it was made.
pub fn base_identity(base: &Path) -> Result<BaseIdentity> {
    let meta = fs::metadata(base).context(IoSnafu {
        op: "stat a base",
        path: base,
    })?;
    if meta.blocks() == 0 && meta.len() > 0 {
        return Ok(BaseIdentity::Holes { bytes: meta.len() });
    }
    let (bytes, modified_s, modified_ns) = file_fingerprint(&meta);
    Ok(BaseIdentity::File {
        bytes,
        modified_s,
        modified_ns,
    })
}

/// The size of `meta` and its modification time, in seconds and the nanoseconds past them: what
/// names a kept base, for a version store and for a pin alike.
pub fn file_fingerprint(meta: &fs::Metadata) -> (u64, i64, u32) {
    let nanos = u32::try_from(meta.mtime_nsec()).unwrap_or(0);
    (meta.len(), meta.mtime(), nanos)
}

/// Keeps the base `base` for the store `dir` under the name `name`, so that every version reads
/// it however the node's caches change: a hard link in the store, or, where the base lies on
/// another file system, a hard link beside it named for the store `holder` and a symbolic link
/// to that in the store. No bytes are copied, and the modification time is kept either way.
pub fn keep_base(dir: &VersionsDir, holder: &str, base: &Path, name: &str) -> Result<()> {
    check_name(name)?;
    check_name(holder)?;
    let to = dir.file(name);
    if fs::symlink_metadata(&to).is_ok() {
        return Ok(());
    }
    // The file itself and never a name that points at it: a link to such a name would read
    // whatever that name points at later.
    let base = &fs::canonicalize(base).context(IoSnafu {
        op: "find a base",
        path: base,
    })?;
    match fs::hard_link(base, &to) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(XDEV) => {
            let beside = held_beside(base, holder)?;
            link(base, &beside)?;
            std::os::unix::fs::symlink(&beside, &to)
                .context(IoSnafu {
                    op: "name a base kept on another file system",
                    path: &to,
                })
                .inspect_err(|_| {
                    let _ = fs::remove_file(&beside);
                })
        }
        Err(error) => Err(error).context(IoSnafu {
            op: "keep a base for a version store",
            path: &to,
        }),
    }
}

/// Drops what the store kept on other file systems: the link beside each base that a name of the
/// store points at. A store, an import or a directory of an older boot is renamed or removed only
/// after this, or those links stay on that disk for ever.
pub fn drop_kept_bases(dir: &VersionsDir) -> Result<()> {
    for name in dir.names()? {
        let path = dir.file(&name);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_symlink() {
            continue;
        }
        let target = fs::read_link(&path).context(IoSnafu {
            op: "read a kept base's name",
            path: &path,
        })?;
        // Only a link that a store made beside a base is the store's to remove: any other
        // name is a file of somebody else.
        let kept_beside = target
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains(HELD_MARK));
        if target.starts_with(dir.path()) || !kept_beside {
            continue;
        }
        remove_name(&target)?;
        remove_name(&path)?;
    }
    Ok(())
}

/// What the name of a link that a store keeps a base by has after the base's own name.
const HELD_MARK: &str = ".held-";

/// The name of the link beside `base` that the store `holder` keeps it by.
fn held_beside(base: &Path, holder: &str) -> Result<PathBuf> {
    let name = base
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    ensure!(
        !name.is_empty(),
        RefusedSnafu {
            reason: "a base has no file name",
        }
    );
    Ok(base.with_file_name(format!("{name}{HELD_MARK}{holder}")))
}

#[cfg(test)]
#[path = "base.test.rs"]
mod tests;
