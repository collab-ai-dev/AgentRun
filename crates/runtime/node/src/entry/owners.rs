//! What names the objects and roots the node holds or may still read: one list of holders, for
//! every reclaim of the node's own stores (the retirement of candidates, the eviction of a landed
//! publication, the reclaim of a handoff's export record, the release of an import's custody) and
//! for the node's answer to a collector's condemnation.
//!
//! The holders ([`crate::metrics::Holder`]) name paths under a store (`objects/<name>`, `roots/<digest>`):
//!
//! - every publication record not evicted: the copies its root binds and the root the store
//!   keeps for it (a handoff's included, whose record names what its export holds), and, while
//!   it owes work, the chains its encode reads and every object that encode committed;
//! - every root-disk cut not finished: the chain its hold stands on, and its result until the
//!   origin has it;
//! - every rootfs head: its own objects and the lower layers its document references;
//! - the served closure of every checkpoint, and the one the directory of every VM keeps of what
//!   its devices serve: each object the grants name, and each chain document with the layers,
//!   generations and state it names. A run keeps its own, since it may outlive its checkpoint;
//! - every decoded image: the layers of the chain it is the realization of, which a capture over
//!   it references by name;
//! - every memory base that a checkpoint was published over lately: what its chain names, which the
//!   next publication over the base names again;
//! - every owed memory encode: the chain it is a generation of, and the one it selected; and the
//!   chain that a checkpoint's memory is since, for its own file holds the last pages alone;
//! - every import in custody: the names its install linked; and every import's kept entry.
//!
//! The names hold in both stores the node serves objects from: the publication store
//! (`<artifact root>/published`, where encodes and publications write) and the store imports
//! install into (`<data>/published`).
//!
//! The holders are read in an order in which nothing is missed when a name passes from one to the
//! next: a run before the checkpoint a capture of it leaves, a cut before the head it installs. The
//! step the other way, a run laid out over a checkpoint that goes, is the asker's to watch
//! ([`crate::engine::OriginReads`]).
//!
//! Work that is not finished is a holder and no reason to wait: a job that waits for an operator
//! keeps its own files, and those alone. What an encoder writes before it commits its record is
//! covered by the store's activity lock, which a reclaim holds alone. A reclaim waits while a
//! maintenance job runs, whose output no row names yet, and stops at a record that does not
//! read; the answer to a condemnation takes what is named so far, since no object still to be
//! named lies at an origin, and stops at the same records. A path no holder names is taken; an object taken that no other served store (the
//! other of the two, a hydration directory) holds goes for good and is forgotten by the held index.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument, ObjectName};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_publication::store::{OBJECTS_DIR, ROOTS_DIR};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::Core;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::metrics::{Holder, ReclaimWait};
use crate::subsystems::{ServedClosure, chain_documents};

/// What a gathering leaves out: the record whose own names are being taken.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Except<'a> {
    /// Nothing.
    Nothing,
    /// The records of these publications.
    Publications(&'a BTreeSet<ArtifactId>),
    /// One import in custody, by attempt, and the kept entry of its manifest.
    Import {
        attempt: &'a str,
        manifest: ObjectDigest,
    },
}

/// What the holders of a kind name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) holder: Holder,
    pub(crate) paths: BTreeSet<String>,
}

/// The holders the records of the node name, each kind once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Holders {
    pub(crate) named: Vec<Named>,
}

/// The paths the owners name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Owners {
    names: BTreeSet<String>,
    /// How many of the records whose turn is still to come name a path beside the owners.
    coming: BTreeMap<String, usize>,
}

impl Owners {
    /// Whether an owner names `path`.
    pub(crate) fn names(&self, path: &str) -> bool {
        self.names.contains(path) || self.coming.contains_key(path)
    }

    /// Counts a record whose own files are taken later under the same gathering: until
    /// [`its turn`](Self::turn_of), what it names is kept.
    pub(crate) fn await_turn(&mut self, paths: &BTreeSet<String>) {
        for path in paths {
            *self.coming.entry(path.clone()).or_default() += 1;
        }
    }

    /// The turn of a record counted by [`await_turn`](Self::await_turn): it holds nothing more.
    pub(crate) fn turn_of(&mut self, paths: &BTreeSet<String>) {
        for path in paths {
            if let Some(count) = self.coming.get_mut(path) {
                *count -= 1;
                if *count == 0 {
                    self.coming.remove(path);
                }
            }
        }
    }

    pub(crate) fn extend(&mut self, paths: impl IntoIterator<Item = String>) {
        self.names.extend(paths);
    }
}

/// The error of a holder whose record does not read.
pub(crate) fn unreadable(who: String, error: &dyn std::fmt::Display) -> EngineError {
    EngineError::HolderUnreadable {
        who,
        reason: error.to_string(),
        location: snafu::location!(),
    }
}

/// Why nothing may be taken now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wait {
    pub(crate) on: ReclaimWait,
    /// What it waits on, for the log.
    pub(crate) why: String,
}

/// A gathering: the owners, or why nothing may be taken now.
#[derive(Clone, Debug)]
pub(crate) enum Gathered {
    Owners(Owners),
    Waits(Wait),
}

/// The path the holders name a toolkit's image by.
fn toolkit_path(digest: &str) -> String {
    format!("{OBJECTS_DIR}/{digest}")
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

/// The objects a chain document names, with the document itself; none where it does not decode.
pub(crate) fn chain_paths(manifest: &str, document: &ObjectDigest) -> Option<Vec<String>> {
    let mut paths = vec![object_path(&ObjectName::Content(*document))];
    if let Ok(disk) = DiskChainDocument::decode(manifest.as_bytes()) {
        paths.extend(disk.lowers.iter().map(|layer| object_path(&layer.name)));
        return Some(paths);
    }
    let memory = MemoryChainDocument::decode(manifest.as_bytes()).ok()?;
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
    Some(paths)
}

/// Everything the devices of `closure` may be served from. An error names the document that does
/// not decode.
fn closure_paths(closure: &ServedClosure) -> std::result::Result<Vec<String>, ObjectDigest> {
    let images = closure.images.iter().flat_map(|image| &image.grants);
    let mut paths: Vec<String> = closure
        .grants
        .iter()
        .chain(images)
        .map(|grant| format!("{OBJECTS_DIR}/{}", grant.blob))
        .collect();
    if let Some(reads) = &closure.image_reads {
        paths.push(format!("{OBJECTS_DIR}/{}", reads.digest));
    }
    if ObjectDigest::parse(&closure.source).is_ok() {
        paths.push(format!("{ROOTS_DIR}/{}", closure.source));
    }
    let disks = closure.disks.iter().map(|disk| &disk.chain);
    let chains = closure.memory.iter().chain(disks);
    let documents =
        chains
            .map(|chain| (&chain.manifest, chain.document))
            .chain(closure.images.iter().map(|image| {
                let digest = ObjectDigest::of_bytes(image.manifest.as_bytes());
                (&image.manifest, digest)
            }));
    for (manifest, document) in documents {
        paths.extend(chain_paths(manifest, &document).ok_or(document)?);
    }
    Ok(paths)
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
            return Ok(Gathered::Waits(Wait {
                on: ReclaimWait::Maintenance,
                why: "a maintenance job runs".to_owned(),
            }));
        }
        let holders = match self.holders(except) {
            Ok(holders) => holders,
            Err(error @ EngineError::HolderUnreadable { .. }) => {
                return Ok(Gathered::Waits(Wait {
                    on: ReclaimWait::Unreadable,
                    why: error.to_string(),
                }));
            }
            Err(error) => return Err(error),
        };
        let mut owners = Owners::default();
        for named in holders.named {
            owners.extend(named.paths);
        }
        Ok(Gathered::Owners(owners))
    }

    /// Every holder the node's records name, leaving `except` out. A record that does not read is
    /// an error that names it: nothing says what it holds.
    pub(crate) fn holders(&self, except: Except<'_>) -> Result<Holders> {
        let mut holders = Holders::default();
        let mut hold = |holder: Holder, paths: BTreeSet<String>| {
            holders.named.push(Named { holder, paths });
        };
        hold(Holder::Run, self.run_paths()?);
        hold(Holder::Cut, self.cut_paths()?);
        let (heads, artifacts, encodes) = self
            .store
            .node()
            .read(|view| {
                Ok((
                    view.rootfs_heads()?,
                    view.artifacts()?,
                    view.memory_encodes()?,
                ))
            })
            .context(StoreSnafu)?;
        hold(
            Holder::Head,
            crate::entry::maintenance::head_names(&heads)?
                .into_iter()
                .map(|name| format!("{OBJECTS_DIR}/{name}"))
                .collect(),
        );
        let mut toolkits = self.toolkits_in_use()?;
        let mut served = BTreeSet::new();
        let mut encoded = BTreeSet::new();
        let published = self.publication_dir();
        let mut chain = |artifact: ArtifactId, chain: agentrun_identity::ChainIdentity| {
            let document = ObjectDigest::from_bytes(*chain.as_bytes());
            let named = crate::entry::publish::encoded_chain(&published, artifact, &document)?;
            encoded.extend(named);
            Ok::<_, EngineError>(())
        };
        for row in &encodes {
            let record = crate::entry::encode::record_of_row(row).map_err(|error| {
                unreadable(format!("the memory encode of {}", row.artifact_id), &error)
            })?;
            for named in record.chains() {
                chain(row.artifact_id, named)?;
            }
        }
        for row in &artifacts {
            let record = crate::entry::create::checkpoint_of_row(row).map_err(|error| {
                unreadable(format!("the checkpoint {}", row.artifact_id), &error)
            })?;
            let installed =
                (record.memory_chain.as_ref()).and_then(crate::entry::encode::identity_of);
            if let Some(named) = installed {
                chain(row.artifact_id, named)?;
            }
            let images = record.toolkits.iter().flat_map(|start| start.images());
            toolkits.extend(images.map(|image| toolkit_path(&image.digest)));
            let read = ServedClosure::read(Path::new(&record.directory));
            let who = || format!("the served closure of {}", row.artifact_id);
            let read = read.map_err(|error| unreadable(who(), &error))?;
            if let Some(closure) = read {
                served.extend(closure_paths(&closure).map_err(|document| {
                    unreadable(who(), &format!("{document} does not decode"))
                })?);
            }
        }
        hold(Holder::Checkpoint, served);
        hold(Holder::MemoryEncode, encoded);
        hold(Holder::Toolkit, toolkits);
        hold(Holder::Image, self.image_paths()?);
        let skip = match except {
            Except::Publications(artifacts) => Some(artifacts),
            _ => None,
        };
        let published = crate::entry::publish::publication_owners(self, skip)?;
        hold(Holder::Publication, published);
        hold(Holder::MemoryBase, self.memory_base_paths()?);
        let (attempt, manifest) = match except {
            Except::Import { attempt, manifest } => (Some(attempt), Some(manifest)),
            _ => (None, None),
        };
        let mut linked = BTreeSet::new();
        for row in self.custody_rows()? {
            if Some(row.attempt_id.as_str()) == attempt {
                continue;
            }
            let record: crate::entry::custody::CustodyRecord = row
                .body
                .decode(crate::entry::custody::TABLE)
                .map_err(|error| {
                    unreadable(
                        format!("the custody of the import {}", row.attempt_id),
                        &error,
                    )
                })?;
            linked.extend(record.linked);
        }
        hold(Holder::Custody, linked);
        let imports = crate::entry::held::imports_dir(&self.settings.data_dir);
        let mut kept = BTreeSet::new();
        for (kept_manifest, objects) in crate::entry::held::imported_entries(&imports) {
            if Some(kept_manifest) == manifest {
                continue;
            }
            kept.extend(
                objects
                    .iter()
                    .map(|object| object_path(&ObjectName::Content(*object))),
            );
        }
        hold(Holder::Import, kept);
        hold(Holder::DiskVersion, self.version_paths()?);
        Ok(holders)
    }

    /// What the chains of the memory bases that were published over lately name in the publication
    /// store. A document that is gone holds nothing: its base is encoded again.
    fn memory_base_paths(&self) -> Result<BTreeSet<String>> {
        let published = self.publication_dir();
        let mut paths = BTreeSet::new();
        for chain in self.memory_bases.chains_at(std::time::Instant::now()) {
            let document = ObjectDigest::from_bytes(*chain.as_bytes());
            let path = published.join(object_path(&ObjectName::Content(document)));
            let who = || format!("the chain {chain} of a memory base");
            match std::fs::read_to_string(&path) {
                Ok(text) => paths.extend(
                    chain_paths(&text, &document)
                        .ok_or_else(|| unreadable(who(), &"it does not decode"))?,
                ),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(unreadable(who(), &error)),
            }
        }
        Ok(paths)
    }

    /// The toolkit images of the node's sandboxes, and those a start, an export or a move used so
    /// lately that no row may name them yet. The toolkit itself may be deleted: its image stays
    /// readable for whoever mounts it.
    fn toolkits_in_use(&self) -> Result<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        // The files first: a start that ends meanwhile has its row by the time the rows are read.
        let dir = self.settings.toolkits_dir();
        let used = crate::entry::toolkits::lately_used(
            &dir,
            crate::entry::pushed_tools::KEEP_UNNAMED,
            std::time::SystemTime::now(),
        );
        let used = used.map_err(|error| unreadable(dir.display().to_string(), &error))?;
        paths.extend(used.iter().map(|digest| toolkit_path(digest)));
        for entry in self.store.live_rows() {
            let images = crate::entry::toolkits::images_of_row(&entry);
            let images = images.map_err(|error| {
                unreadable(format!("the toolkits of {}", entry.sandbox_id), &error)
            })?;
            paths.extend(images.iter().map(|image| toolkit_path(&image.digest)));
        }
        Ok(paths)
    }

    /// What the devices of the node's VMs are served from.
    fn run_paths(&self) -> Result<BTreeSet<String>> {
        let runs = self.assembly.standing_closures();
        let runs = runs.map_err(|error| unreadable("a VM's served closure".to_owned(), &error))?;
        let mut paths = BTreeSet::new();
        for (run, closure) in runs {
            let named = closure_paths(&closure).map_err(|document| {
                let who = format!("the served closure of the VM {run}");
                unreadable(who, &format!("{document} does not decode"))
            })?;
            paths.extend(named);
        }
        Ok(paths)
    }

    /// The chain each unfinished root-disk cut's hold stands on, and the result of each cut that
    /// the origin does not have.
    fn cut_paths(&self) -> Result<BTreeSet<String>> {
        use crate::entry::rootfs_cut::{HeldBase, RootfsRow, phase};
        let rows = self.store.node().read(|view| {
            let mut rows = Vec::new();
            for owning in phase::OWNING {
                rows.extend(view.rootfs_cuts_in(owning)?);
            }
            Ok(rows)
        });
        let mut paths = BTreeSet::new();
        for stored in rows.context(StoreSnafu)? {
            let read = RootfsRow::read(&stored);
            let read = read.map_err(|error| {
                unreadable(format!("the disk cut {}", stored.operation_id), &error)
            })?;
            // Another kind of cut stands on no chain of its own: its run names what it reads.
            let Some(row) = read else {
                continue;
            };
            let who = || format!("the disk cut {}", row.operation);
            let result = crate::entry::rootfs_result::result_paths(&row);
            paths.extend(result.map_err(|error| unreadable(who(), &error))?);
            // A result names the chain itself, and its cut's hold may be gone.
            if row.capture.result.is_some() {
                continue;
            }
            let (Some(hold), Some(HeldBase::Chain { document, .. })) =
                (&row.capture.hold, &row.capture.base)
            else {
                continue;
            };
            let path = self.hold_root(hold).holds().join(hold).join(document);
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let digest = ObjectDigest::of_bytes(text.as_bytes());
                    let named = chain_paths(&text, &digest);
                    paths.extend(
                        named.ok_or_else(|| {
                            unreadable(who(), &format!("{digest} does not decode"))
                        })?,
                    );
                }
                // The hold of a cut that is planned may not stand yet, and one that is captured
                // loses it only with its end.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(unreadable(who(), &error)),
            }
        }
        Ok(paths)
    }

    /// The layers of each chain whose realization the decoded store holds. A document that does
    /// not read names nothing here, and nothing for a capture either: it encodes what it would
    /// have referenced.
    fn image_paths(&self) -> Result<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        for dir in self.settings.shard_dirs() {
            let entries = match std::fs::read_dir(dir.join("decoded")) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(unreadable("the decoded store".to_owned(), &error)),
            };
            for entry in entries.flatten() {
                let Some(assembly) = chain_documents::decoded_assembly(&entry.path()) else {
                    continue;
                };
                if let Some(document) = chain_documents::told(&self.settings.data_dir, &assembly) {
                    paths.insert(object_path(&ObjectName::Content(ObjectDigest::of_bytes(
                        document.bytes(),
                    ))));
                    paths.extend(document.lowers.iter().map(|layer| object_path(&layer.name)));
                }
            }
        }
        Ok(paths)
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
