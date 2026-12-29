//! The imports of a node: the versions that came from elsewhere, from the origin or from another
//! data directory of this node, each as one sealed file that every start of the version shares.
//!
//! An import is no sandbox's and no store: it holds no version, sends nothing, and nobody lists
//! it. A disk that begins with it has links of its own, so nothing waits for an import to go: it
//! goes some minutes after its last start, and sooner where the disk is short. That one is there, that a start holds it, and that it
//! goes are decided under one lock, or a start would read files that are being removed.

use std::path::PathBuf;
use std::time::Duration;

use agentrun_chains::DeltaRoot;
use agentrun_identity::{DiskVersionId, Uuid};
use agentrun_launch::PressureLevel;
use ahash::AHashMap;
use parking_lot::Mutex;

use super::error::Result;
use super::record::Disk;
use super::store::{CheckedOut, hold_chain};

/// How long an import stays after the last start that began with it, and after it was made where
/// none has yet.
pub const IMPORT_KEPT: Duration = Duration::from_secs(600);

/// The same where the disk is short: a copy that the origin has too is the first to go. It is long
/// enough for a start that found the import to take its links of it.
pub const IMPORT_KEPT_SHORT: Duration = Duration::from_secs(60);

/// How long an import stays unused on a disk of this pressure.
pub fn import_kept(disk: PressureLevel) -> Duration {
    if disk >= PressureLevel::High {
        IMPORT_KEPT_SHORT
    } else {
        IMPORT_KEPT
    }
}

/// What an import has the content of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImportedFrom {
    /// The chain document of this name at the origin.
    Origin(String),
    /// A version of this node that lies in another data directory.
    Node(DiskVersionId),
}

/// The name of one import: its content, and the delta root it lies in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImportKey {
    /// Its content.
    pub from: ImportedFrom,
    /// The path of the delta root.
    pub root: PathBuf,
}

/// One import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    /// Its directory.
    pub dir: PathBuf,
    /// The name of its file.
    pub head: String,
    /// The size of the disk.
    pub size_bytes: u64,
}

#[derive(Debug)]
struct Kept {
    import: Import,
    used_at_ms: u64,
}

/// The imports of a node.
#[derive(Debug, Default)]
pub struct Imports {
    kept: Mutex<AHashMap<ImportKey, Kept>>,
}

impl Imports {
    /// The import `key`, used now: it stays for a start that asks next.
    pub fn find(&self, key: &ImportKey, now_ms: u64) -> Option<Import> {
        let mut kept = self.kept.lock();
        let found = kept.get_mut(key)?;
        found.used_at_ms = found.used_at_ms.max(now_ms);
        Some(found.import.clone())
    }

    /// Takes `import` in under `key`. Where one is there already it stays, and the directory of
    /// the other is answered: the caller removes it.
    pub fn add(&self, key: ImportKey, import: Import, now_ms: u64) -> Option<PathBuf> {
        let mut kept = self.kept.lock();
        if kept.contains_key(&key) {
            return Some(import.dir);
        }
        kept.insert(
            key,
            Kept {
                import,
                used_at_ms: now_ms,
            },
        );
        None
    }

    /// Holds the import `key` as the data disk of one start, which the operation `operation`
    /// owns: `None` where it is not there.
    pub fn hold(
        &self,
        key: &ImportKey,
        root: &DeltaRoot,
        operation: &str,
        now_ms: u64,
    ) -> Result<Option<CheckedOut>> {
        // Under the lock until the links are made: the removal of an import waits.
        let mut kept = self.kept.lock();
        let Some(found) = kept.get_mut(key) else {
            return Ok(None);
        };
        found.used_at_ms = found.used_at_ms.max(now_ms);
        let import = &found.import;
        let held = hold_chain(
            root,
            &import.dir,
            &format!("import-{}", Uuid::now_v7()),
            Disk::Data,
            &import.head,
            import.size_bytes,
            operation,
        )?;
        Ok(Some(held))
    }

    /// Lets go of each import that no start used since `before_ms`. Answers their directories,
    /// which nothing names any more: the caller removes them with no lock held.
    pub fn let_go(&self, before_ms: u64) -> Vec<PathBuf> {
        let mut gone = Vec::new();
        self.kept.lock().retain(|_, kept| {
            let stays = kept.used_at_ms > before_ms;
            if !stays {
                gone.push(std::mem::take(&mut kept.import.dir));
            }
            stays
        });
        gone
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.kept.lock().len()
    }
}

/// The name of an import's directory: what it has, and an ID of this attempt alone, so that one
/// that goes never has the directory of one that is made.
pub fn import_dir_name(from: &ImportedFrom) -> String {
    let content = match from {
        ImportedFrom::Origin(document) => short(document),
        ImportedFrom::Node(version) => version.uuid().to_string(),
    };
    format!("{content}-{}", Uuid::now_v7())
}

/// The name of the file of the import of the chain document `document`. The same document is the
/// same content, so the name is made of it and of nothing else: starts whose disk is at another
/// place of their VM share the file.
pub fn origin_head(document: &str) -> String {
    format!("{}.d1.cow", short(document))
}

/// The first 32 digits of the digest `document` names.
fn short(document: &str) -> String {
    let digits = document
        .rsplit_once(':')
        .map_or(document, |(_, digits)| digits);
    digits.chars().take(32).collect()
}

#[cfg(test)]
#[path = "imports.test.rs"]
mod tests;
