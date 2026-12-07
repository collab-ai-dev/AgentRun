//! What names the objects and roots of the publication store: one owner list for every reclaim
//! of the store (the retirement of candidates, the eviction of a landed publication, the reclaim
//! of a handoff's export record, the release of an import's custody).
//!
//! The owners, by path under the store (`objects/<name>`, `roots/<digest>`):
//!
//! - every publication record not evicted: the copies its root binds and the root the store
//!   keeps for it (a handoff's included, whose record names what its export holds);
//! - every rootfs head: its own objects and the lower layers its document references;
//! - the served closure of every artifact row: each object its grants name, and each chain
//!   document it serves with the layers, generations and state that document names;
//! - every import in custody: the names its install linked; and every import's kept entry.
//!
//! The names hold in both stores the node serves objects from: the publication store
//! (`<artifact root>/published`, where encodes and publications write) and the store imports
//! install into (`<data>/published`). A gathering waits while a publication owes work or a
//! maintenance job runs (neither names yet what it holds), and stops at a served closure whose
//! record does not read. A path no owner names is taken; an object taken that no other served
//! store (the other of the two, a hydration directory) holds goes for good and is forgotten by
//! the held index.

use std::collections::BTreeSet;
use std::path::PathBuf;

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument, ObjectName};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_publication::store::{OBJECTS_DIR, ROOTS_DIR};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::Core;
use crate::error::{Result, StoreSnafu};

/// What a gathering leaves out: the record whose own names are being taken.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Except<'a> {
    /// Nothing.
    Nothing,
    /// One publication's record.
    Publication(ArtifactId),
    /// One import in custody, by attempt, and the kept entry of its manifest.
    Import {
        attempt: &'a str,
        manifest: ObjectDigest,
    },
}

/// The paths the owners name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Owners {
    names: BTreeSet<String>,
}

impl Owners {
    /// Whether an owner names `path`.
    pub(crate) fn names(&self, path: &str) -> bool {
        self.names.contains(path)
    }

    pub(crate) fn extend(&mut self, paths: impl IntoIterator<Item = String>) {
        self.names.extend(paths);
    }
}

/// A gathering: the owners, or why nothing may be taken now.
#[derive(Clone, Debug)]
pub(crate) enum Gathered {
    Owners(Owners),
    Waits(String),
}

/// The path of the object `name` under the store.
pub(crate) fn object_path(name: &ObjectName) -> String {
    format!("{OBJECTS_DIR}/{name}")
}

/// The path of the root `digest` under the store.
pub(crate) fn root_path(digest: &ObjectDigest) -> String {
    format!("{ROOTS_DIR}/{digest}")
}

/// The object a path under the store names by its content, where it does.
pub(crate) fn content_of(path: &str) -> Option<ObjectDigest> {
    let name = path.strip_prefix(OBJECTS_DIR)?.strip_prefix('/')?;
    match ObjectName::parse(name) {
        Ok(ObjectName::Content(digest)) => Some(digest),
        _ => None,
    }
}

/// The objects a chain document names, with the document itself.
fn chain_paths(manifest: &str, document: &ObjectDigest) -> Vec<String> {
    let mut paths = vec![object_path(&ObjectName::Content(*document))];
    if let Ok(disk) = DiskChainDocument::decode(manifest.as_bytes()) {
        paths.extend(disk.lowers.iter().map(|layer| object_path(&layer.name)));
    } else if let Ok(memory) = MemoryChainDocument::decode(manifest.as_bytes()) {
        paths.push(object_path(&memory.state.name));
        for generation in &memory.generations {
            paths.push(object_path(&generation.owned.name));
            paths.push(object_path(&generation.zero.name));
            match &generation.data {
                agentrun_artifact_format::GenerationData::Empty => {}
                agentrun_artifact_format::GenerationData::Raw { object } => {
                    paths.push(object_path(&object.name));
                }
                agentrun_artifact_format::GenerationData::Zfile { object, index, .. } => {
                    paths.push(object_path(&object.name));
                    paths.push(object_path(&index.name));
                }
            }
        }
    }
    paths
}

/// What a take removed from the store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The paths removed.
    pub removed: Vec<String>,
    /// Their bytes.
    pub bytes: u64,
    /// The objects among them no hydration directory holds: gone for good.
    pub gone: Vec<ObjectDigest>,
}

impl<D: Driver + 'static> Core<D> {
    /// The store imports install into.
    pub(crate) fn installed_dir(&self) -> PathBuf {
        self.settings.data_dir.join("published")
    }

    /// The publication store: where encodes and publications write.
    pub(crate) fn publication_dir(&self) -> PathBuf {
        crate::entry::maintenance::publication_root(&self.settings)
    }

    /// Whether a served store other than `store` holds the object `name` (a file under the
    /// objects of the publication store or the installed store, or in a hydration directory).
    pub(crate) fn held_elsewhere(&self, store: &std::path::Path, name: &str) -> bool {
        [self.publication_dir(), self.installed_dir()]
            .into_iter()
            .filter(|dir| dir != store)
            .map(|dir| dir.join(OBJECTS_DIR))
            .chain(self.settings.hydration_dirs.iter().cloned())
            .any(|dir| dir.join(name).is_file())
    }

    /// Gathers the owners of the publication store's paths, leaving `except` out.
    pub(crate) fn gather_owners(&self, except: Except<'_>) -> Result<Gathered> {
        if !self.ledger.idle() {
            return Ok(Gathered::Waits("a maintenance job runs".to_owned()));
        }
        let mut owners = Owners::default();
        let skip = match except {
            Except::Publication(artifact) => Some(artifact),
            _ => None,
        };
        let (published, owed) = crate::entry::publish::publication_owners(self, skip)?;
        if owed {
            return Ok(Gathered::Waits("a publication owes work".to_owned()));
        }
        owners.extend(published);
        let (heads, artifacts) = self
            .store
            .node()
            .read(|view| Ok((view.rootfs_heads()?, view.artifacts()?)))
            .context(StoreSnafu)?;
        owners.extend(
            crate::entry::maintenance::head_names(&heads)
                .into_iter()
                .map(|name| format!("{OBJECTS_DIR}/{name}")),
        );
        for row in &artifacts {
            let Ok(record) = crate::entry::create::checkpoint_of_row(row) else {
                continue;
            };
            let served = match crate::subsystems::ServedClosure::read(std::path::Path::new(
                &record.directory,
            )) {
                Ok(Some(served)) => served,
                Ok(None) => continue,
                Err(error) => {
                    return Ok(Gathered::Waits(format!(
                        "the served closure of {} does not read: {error}",
                        row.artifact_id
                    )));
                }
            };
            owners.extend(
                served
                    .grants
                    .iter()
                    .map(|grant| format!("{OBJECTS_DIR}/{}", grant.blob)),
            );
            for chain in served
                .memory
                .iter()
                .chain(served.disks.iter().map(|disk| &disk.chain))
            {
                owners.extend(chain_paths(&chain.manifest, &chain.document));
            }
        }
        let (attempt, manifest) = match except {
            Except::Import { attempt, manifest } => (Some(attempt), Some(manifest)),
            _ => (None, None),
        };
        for row in self.custody_rows()? {
            if Some(row.attempt_id.as_str()) == attempt {
                continue;
            }
            if let Ok(record) = row
                .body
                .decode::<crate::entry::custody::CustodyRecord>(crate::entry::custody::TABLE)
            {
                owners.extend(record.linked);
            }
        }
        let imports = crate::entry::held::imports_dir(&self.settings.data_dir);
        for (kept_manifest, objects) in crate::entry::held::imported_entries(&imports) {
            if Some(kept_manifest) == manifest {
                continue;
            }
            owners.extend(
                objects
                    .iter()
                    .map(|object| object_path(&ObjectName::Content(*object))),
            );
        }
        Ok(Gathered::Owners(owners))
    }

    /// Takes from the store at `store` each of `paths` no owner names, and forgets for good the
    /// objects among them no other served store holds. A path that is gone is passed over.
    pub(crate) fn take_unowned(
        &self,
        store: &std::path::Path,
        paths: impl IntoIterator<Item = String>,
        owners: &Owners,
    ) -> Taken {
        let published = store;
        let mut taken = Taken::default();
        for path in paths {
            if owners.names(&path) {
                continue;
            }
            let file = published.join(&path);
            let size = std::fs::symlink_metadata(&file).map_or(0, |meta| meta.len());
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    tracing::warn!(path = %file.display(), %error, "a file of the publication store was not taken");
                    continue;
                }
            }
            taken.bytes = taken.bytes.saturating_add(size);
            if let Some(digest) = content_of(&path)
                && let Some(name) = path
                    .strip_prefix(OBJECTS_DIR)
                    .and_then(|r| r.strip_prefix('/'))
                && !self.held_elsewhere(store, name)
            {
                taken.gone.push(digest);
            }
            taken.removed.push(path);
        }
        if !taken.gone.is_empty() {
            self.held.forget_deleted(taken.gone.iter().copied());
        }
        taken
    }
}

#[cfg(test)]
#[path = "owners.test.rs"]
mod tests;
