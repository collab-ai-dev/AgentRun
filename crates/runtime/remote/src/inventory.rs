//! The discovery records this process states for the control process: its provider inventory
//! and its interests, as node-local files under the run directory.
//!
//! - **The inventory** names each held manifest any of whose objects is complete in one of the
//!   node's object directories, in digest order, at most 1,024 (the rest stated as truncated),
//!   with the provider's room to serve and whether it drains. It names the publication roots and
//!   the chain documents the provider serves too, each list at most 1,024 in digest order, and
//!   the manifest each root binds its artifact to. The roots are looked for with the manifests;
//!   the documents every 10 s, since their directories hold every object as well. A file named
//!   by its content is read once, to tell a document or a root from the rest. It is stated 200 ms after a change,
//!   at most every 2 s, and every 30 s with no change; each statement is valid for 120 s. A node
//!   that serves no peer states none.
//! - **The interests** are the digests the broker read without a hint, oldest first, at most 64,
//!   written whenever they change. A digest that is hinted leaves them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::{
    DiskChainDocument, MemoryChainDocument, ObjectName, PublicationRoot, root_name,
};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_node_channel::records::discovery::{
    INTERESTS_RECORD, INVENTORY_RECORD, Interest, InterestsRecord, MAX_INTERESTS,
    MAX_INVENTORY_MANIFESTS, MAX_INVENTORY_VALID_SECS, ProviderInventoryRecord,
};
use agentrun_remote_reads::{Engine, InterestKind, InventoryClock};
use sha2::{Digest as _, Sha256};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::peer::admission::ProviderAdmission;
use crate::service::RemoteService;

/// How often the records are looked at.
pub const TICK: Duration = Duration::from_millis(200);

/// How often the held manifests' objects are looked for.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(1);

/// How often the held chain documents are looked for.
pub const DOCUMENTS_EVERY: Duration = Duration::from_secs(10);

/// The roots and chain documents a look found, in digest order, with each root's binding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    pub roots: Vec<ObjectDigest>,
    pub documents: Vec<ObjectDigest>,
    pub bindings: BTreeMap<ArtifactId, ObjectDigest>,
    /// More are held than the lists name.
    pub truncated: bool,
}

/// What the looks at the directories of roots and documents read, kept between looks: a file
/// named by its content never changes, so each is read once while it stays.
#[derive(Debug, Default)]
pub struct NamedHeld {
    /// Each file of a document directory read: whether it is a chain document.
    documents: BTreeMap<ObjectDigest, bool>,
    /// Each file of a root directory read: the artifact and the manifest it binds, none where it
    /// is no root.
    roots: BTreeMap<ObjectDigest, Option<(ArtifactId, ObjectDigest)>>,
}

impl NamedHeld {
    /// Looks in `documents`, where given (else the last look's stand), for chain documents and
    /// in `roots` for publication roots, each a file named by its digest that hashes to its
    /// name: at most 1,024 of each, in digest order, and the manifest each root binds its
    /// artifact to (the first root in digest order where two of one artifact differ). What a
    /// look no longer finds is forgotten.
    pub fn look(&mut self, documents: Option<&[PathBuf]>, roots: &[PathBuf]) -> Named {
        if let Some(documents) = documents {
            let mut seen = std::collections::BTreeSet::new();
            for (digest, path) in named_files(documents) {
                seen.insert(digest);
                self.documents.entry(digest).or_insert_with(|| {
                    read_named(&path, &digest).is_some_and(|bytes| is_document(&bytes))
                });
            }
            self.documents.retain(|digest, _| seen.contains(digest));
        }
        let mut seen = std::collections::BTreeSet::new();
        for (digest, path) in named_files(roots) {
            seen.insert(digest);
            self.roots.entry(digest).or_insert_with(|| {
                let bytes = std::fs::read(&path).ok()?;
                if root_name(&bytes) != digest {
                    return None;
                }
                let decoded = PublicationRoot::decode(&bytes).ok()?;
                let root = decoded.root();
                Some((
                    root.artifact_id,
                    ObjectDigest::of_bytes(root.manifest.bytes()),
                ))
            });
        }
        self.roots.retain(|digest, _| seen.contains(digest));
        let mut named = Named::default();
        for (digest, document) in &self.documents {
            if *document {
                named.documents.push(*digest);
            }
        }
        for (digest, root) in &self.roots {
            if let Some((artifact, manifest)) = root {
                named.roots.push(*digest);
                if named.bindings.len() < MAX_INVENTORY_MANIFESTS {
                    named.bindings.entry(*artifact).or_insert(*manifest);
                }
            }
        }
        named.truncated = named.documents.len() > MAX_INVENTORY_MANIFESTS
            || named.roots.len() > MAX_INVENTORY_MANIFESTS;
        named.documents.truncate(MAX_INVENTORY_MANIFESTS);
        named.roots.truncate(MAX_INVENTORY_MANIFESTS);
        named
    }
}

/// Every file of `dirs` named by a digest, with its path; the first directory's where two name
/// the same digest.
fn named_files(dirs: &[PathBuf]) -> BTreeMap<ObjectDigest, PathBuf> {
    let mut found = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(digest) = name
                .to_str()
                .and_then(|name| ObjectDigest::parse(name).ok())
            else {
                continue;
            };
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                found.entry(digest).or_insert_with(|| entry.path());
            }
        }
    }
    found
}

/// The bytes of the file at `path`, where it is at most a document's size and hashes to `digest`.
fn read_named(path: &Path, digest: &ObjectDigest) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > crate::peer::provider::MAX_DOCUMENT_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let hashed: [u8; 32] = Sha256::digest(&bytes).into();
    (hashed == *digest.as_bytes()).then_some(bytes)
}

/// Whether `bytes` are a chain document, of a disk or of a memory.
fn is_document(bytes: &[u8]) -> bool {
    DiskChainDocument::decode(bytes).is_ok() || MemoryChainDocument::decode(bytes).is_ok()
}

/// The manifests of `entries` any of whose objects is complete in one of `dirs`, in digest
/// order, at most 1,024; and whether more are held.
pub fn held_complete(
    entries: &[(ObjectDigest, Vec<ObjectDigest>)],
    dirs: &[PathBuf],
) -> (Vec<ObjectDigest>, bool) {
    let complete = |object: &ObjectDigest| {
        let name = ObjectName::Content(*object).to_string();
        dirs.iter()
            .any(|dir| std::fs::symlink_metadata(dir.join(&name)).is_ok_and(|meta| meta.is_file()))
    };
    let mut held: Vec<ObjectDigest> = entries
        .iter()
        .filter(|(_, objects)| objects.iter().any(complete))
        .map(|(manifest, _)| *manifest)
        .collect();
    held.sort();
    let truncated = held.len() > MAX_INVENTORY_MANIFESTS;
    held.truncate(MAX_INVENTORY_MANIFESTS);
    (held, truncated)
}

/// What the inventory last stated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stated {
    manifests: Vec<ObjectDigest>,
    truncated: bool,
    named: Named,
    draining: bool,
}

/// The parts the records are read from.
#[derive(Clone, Debug)]
pub struct InventoryParts {
    pub service: Arc<RemoteService>,
    pub engine: Option<Arc<Engine>>,
    /// The provider's admission; none where the node serves no peer.
    pub admission: Option<ProviderAdmission>,
    /// The directories whose objects are complete.
    pub dirs: Vec<PathBuf>,
    /// The directories the provider serves chain documents from.
    pub documents: Vec<PathBuf>,
    /// The directories the provider serves publication roots from.
    pub roots: Vec<PathBuf>,
    pub run_dir: PathBuf,
    /// This incarnation: its start, in Unix milliseconds.
    pub generation: u64,
}

/// States the records until `stop`.
pub async fn state(parts: InventoryParts, stop: CancellationToken) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut interests: Option<Vec<Interest>> = None;
    let mut clock = InventoryClock::new();
    let mut stated: Option<Stated> = None;
    let mut sampled: Option<(Instant, Stated)> = None;
    let mut documents_at: Option<Instant> = None;
    let mut named = Named::default();
    let mut named_held = Some(NamedHeld::default());
    let mut sequence = 0u64;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let now = Instant::now();
        if let Some(engine) = &parts.engine {
            let noted: Vec<Interest> = engine
                .discovery()
                .lock()
                .interests()
                .into_iter()
                .take(MAX_INTERESTS)
                .map(|interest| Interest {
                    digest: interest.digest,
                    publication_root: interest.kind == InterestKind::Root,
                    blob_document: interest.kind == InterestKind::Document,
                    blob: interest.blob,
                    tenant: interest.tenant,
                    artifact_id: interest.artifact,
                })
                .collect();
            if interests.as_ref() != Some(&noted) {
                let record = InterestsRecord {
                    interests: noted.clone(),
                };
                match write(&parts.run_dir.join(INTERESTS_RECORD), &record).await {
                    Ok(()) => interests = Some(noted),
                    Err(error) => tracing::debug!(%error, "the interests were not written"),
                }
            }
        }
        let Some(admission) = &parts.admission else {
            continue;
        };
        if sampled
            .as_ref()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= SAMPLE_EVERY)
        {
            let entries = parts.service.held_entries();
            let dirs = parts.dirs.clone();
            let Ok((manifests, truncated)) =
                tokio::task::spawn_blocking(move || held_complete(&entries, &dirs)).await
            else {
                continue;
            };
            if let Some(mut held) = named_held.take() {
                let documents = documents_at
                    .is_none_or(|at| now.saturating_duration_since(at) >= DOCUMENTS_EVERY)
                    .then(|| parts.documents.clone());
                let looks_documents = documents.is_some();
                let roots = parts.roots.clone();
                match tokio::task::spawn_blocking(move || {
                    let found = held.look(documents.as_deref(), &roots);
                    (held, found)
                })
                .await
                {
                    Ok((held, found)) => {
                        named_held = Some(held);
                        named = found;
                        if looks_documents {
                            documents_at = Some(now);
                        }
                    }
                    // A look that panicked starts again from nothing at the next one.
                    Err(_) => named_held = Some(NamedHeld::default()),
                }
            }
            let (_, _, draining) = admission.room();
            let sample = Stated {
                manifests,
                truncated,
                named: named.clone(),
                draining,
            };
            if stated.as_ref() != Some(&sample) {
                clock.changed(now);
            }
            sampled = Some((now, sample));
        }
        if clock.due(now) > now {
            continue;
        }
        let Some((_, sample)) = &sampled else {
            continue;
        };
        let (read_permits, buffer_bytes, _) = admission.room();
        sequence += 1;
        let record = ProviderInventoryRecord {
            generation: parts.generation,
            sequence,
            manifests: sample.manifests.clone(),
            truncated: sample.truncated || sample.named.truncated,
            roots: sample.named.roots.clone(),
            documents: sample.named.documents.clone(),
            bindings: sample.named.bindings.clone(),
            read_permits,
            buffer_bytes,
            draining: sample.draining,
            sampled_at_ms: unix_ms(),
            valid_for_secs: MAX_INVENTORY_VALID_SECS,
        };
        match write(&parts.run_dir.join(INVENTORY_RECORD), &record).await {
            Ok(()) => {
                clock.stated(now);
                stated = Some(sample.clone());
            }
            Err(error) => tracing::debug!(%error, "the provider inventory was not written"),
        }
    }
}

async fn write<T: serde::Serialize>(path: &Path, record: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(record).map_err(|error| error.to_string())?;
    let path = path.to_owned();
    match tokio::task::spawn_blocking(move || crate::records::store_bytes(&path, &bytes)).await {
        Ok(stored) => stored.map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;
