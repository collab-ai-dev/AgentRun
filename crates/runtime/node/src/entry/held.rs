//! The manifests this node holds, as the control process learns, keeps and tells them.
//!
//! An entry is a digest a peer reads by, the objects held for it and, where a canonical
//! manifest has the digest, its exact bytes, from which the remote process binds blob names to
//! objects. The control process learns an entry when a checkpoint is published or laid out, a
//! template is registered and a handoff is exported or imported. It learns each published row,
//! each fetched closure and each import again at start: a fetch keeps the entry it learned in
//! the closure's directory ([`HELD_ENTRY`]), so it goes with the closure, and an import keeps
//! its own under the published directory's `held/`, beside the objects it installed there. The
//! remote process's provider inventory names an entry only while it holds one of its objects
//! complete, so an entry whose objects a cache evicted states
//! nothing, and nothing is forgotten for it here.
//!
//! An object deleted for good is forgotten: it leaves every entry that names it, and an entry
//! left with none goes, here as in the remote process, which drops it on the same deletion. The
//! deletion that names the object is the one to ask, and only for an object no other served
//! store still holds complete.
//!
//! The index is stated whole to a remote process not yet told, then one numbered step of the
//! entries learned and the objects deleted since, at a position (epoch, sequence); the epoch is
//! this control process's. The remote process applies a step's learned entries before its
//! deletions, so a learn of an object whose deletion is not yet told states the index whole
//! instead. A telling that fails, or whose answer is not the position sent, states the index
//! whole again: a lost answer cannot then lose a step. A failed telling waits 100 ms, doubling
//! to 30 s; nothing waits on any of it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::ObjectDigest;
use agentrun_node_channel::remote::v1 as wire;
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::engine::Engine;

/// The wait after the first failed telling.
pub const HELD_FIRST_RETRY: Duration = Duration::from_millis(100);

/// The longest wait between tellings that fail.
pub const HELD_MOST_RETRY: Duration = Duration::from_secs(30);

/// The file of a fetched closure that keeps the entry its fetch learned.
pub(crate) const HELD_ENTRY: &str = "held.entry";

/// An entry: the manifest a peer reads by and the objects held for it.
pub(crate) type Entry = (ObjectDigest, Vec<ObjectDigest>);

/// An entry kept on disk, learned again at start.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct KeptEntry {
    manifest: ObjectDigest,
    objects: Vec<ObjectDigest>,
}

/// The directory an import keeps its entries in, under the data directory `data_dir`.
pub(crate) fn imports_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("published").join("held")
}

/// Keeps the entry of `manifest` with `objects` at `path`, with those an earlier one kept
/// there, staged and renamed. A failure is logged: the entry is then learned again only when
/// it is learned anew.
pub(crate) fn keep_entry(path: &Path, manifest: ObjectDigest, objects: &[ObjectDigest]) {
    let mut kept: BTreeSet<ObjectDigest> = kept_entry(path)
        .filter(|(known, _)| *known == manifest)
        .map(|(_, objects)| objects.into_iter().collect())
        .unwrap_or_default();
    kept.extend(objects.iter().copied());
    let entry = KeptEntry {
        manifest,
        objects: kept.into_iter().collect(),
    };
    let staged = path.with_extension("entry.tmp");
    let written = serde_json::to_vec(&entry)
        .map_err(std::io::Error::other)
        .and_then(|bytes| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&staged, bytes)?;
            std::fs::rename(&staged, path)
        });
    if let Err(error) = written {
        tracing::warn!(path = %path.display(), %error, "a held entry was not kept: a restart learns it no more");
    }
}

/// Drops `objects` from the entry kept at `path`, and the entry once it names none. A failure
/// is logged: a restart then learns objects the inventory no longer finds complete, which state
/// nothing.
pub(crate) fn drop_kept(path: &Path, objects: &[ObjectDigest]) {
    let Some((manifest, kept)) = kept_entry(path) else {
        return;
    };
    let left: Vec<ObjectDigest> = kept
        .into_iter()
        .filter(|object| !objects.contains(object))
        .collect();
    let dropped = if left.is_empty() {
        std::fs::remove_file(path)
    } else {
        let staged = path.with_extension("entry.tmp");
        serde_json::to_vec(&KeptEntry {
            manifest,
            objects: left,
        })
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&staged, bytes))
        .and_then(|()| std::fs::rename(&staged, path))
    };
    if let Err(error) = dropped
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(path = %path.display(), %error, "a held entry kept what was deleted");
    }
}

/// The entry kept at `path`, where one is and reads.
fn kept_entry(path: &Path) -> Option<Entry> {
    let bytes = std::fs::read(path).ok()?;
    let entry: KeptEntry = serde_json::from_slice(&bytes).ok()?;
    Some((entry.manifest, entry.objects))
}

/// The entries kept under each of `snapshots` by fetched closures and under `imports` by imports.
pub(crate) fn kept_entries(
    snapshots: &[std::path::PathBuf],
    imports: &Path,
) -> (Vec<Entry>, Vec<Entry>) {
    let fetched = (snapshots.iter())
        .filter_map(|snapshots| std::fs::read_dir(snapshots).ok())
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(crate::entry::remote::FETCHED_CLOSURE)
        })
        .filter_map(|entry| kept_entry(&entry.path().join(HELD_ENTRY)))
        .collect();
    (fetched, imported_entries(imports))
}

/// The entries imports keep under `imports`.
pub(crate) fn imported_entries(imports: &Path) -> Vec<Entry> {
    std::fs::read_dir(imports)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "entry"))
        .filter_map(|entry| kept_entry(&entry.path()))
        .collect()
}

/// The serving remote process an index is told to: its pid and start time.
pub type Serving = (i32, u64);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Learned {
    objects: BTreeSet<ObjectDigest>,
    canonical: Option<Arc<[u8]>>,
}

#[derive(Clone, Debug)]
struct Telling {
    at: (u64, u64),
    serving: Serving,
}

#[derive(Debug, Default)]
struct Ledger {
    entries: BTreeMap<ObjectDigest, Learned>,
    /// The entries learned or grown since the last step told.
    pending: BTreeSet<ObjectDigest>,
    /// The objects deleted since the last step told.
    deleted: BTreeSet<ObjectDigest>,
    /// The entries dropped whole since the last step told.
    forgotten: BTreeSet<ObjectDigest>,
    /// The next telling states the index whole, whatever the last one's answer.
    restating: bool,
    telling: Option<Telling>,
    seq: u64,
    told: Option<Serving>,
    wait: Duration,
    next_at: Option<Instant>,
    relearned: bool,
}

impl Ledger {
    /// Whether a step is owed: an entry learned or dropped, or an object deleted, since the last.
    fn owes_step(&self) -> bool {
        !(self.pending.is_empty() && self.deleted.is_empty() && self.forgotten.is_empty())
    }

    /// States the index whole at the next telling, in place of the step it owes, even where a
    /// telling in flight is answered at its position.
    fn restate(&mut self) {
        self.restating = true;
        self.pending.clear();
        self.deleted.clear();
        self.forgotten.clear();
    }
}

/// The index of held manifests and where telling it stands.
#[derive(Debug)]
pub(crate) struct HeldLedger {
    epoch: u64,
    inner: Mutex<Ledger>,
}

impl HeldLedger {
    /// An empty index, told under `epoch`.
    pub(crate) fn new(epoch: u64) -> Self {
        HeldLedger {
            epoch: epoch.max(1),
            inner: Mutex::new(Ledger::default()),
        }
    }

    /// Learns that the node holds `objects` for `manifest`, and the manifest's canonical bytes
    /// where it has them; answers whether the index changed.
    pub(crate) fn learn(
        &self,
        manifest: ObjectDigest,
        objects: impl IntoIterator<Item = ObjectDigest>,
        canonical: Option<&[u8]>,
    ) -> bool {
        let mut guard = self.inner.lock();
        let ledger = &mut *guard;
        let entry = ledger.entries.entry(manifest).or_default();
        let before = entry.clone();
        entry.objects.extend(objects);
        if let Some(bytes) = canonical
            && entry.canonical.as_deref() != Some(bytes)
        {
            entry.canonical = Some(Arc::from(bytes));
        }
        let changed = *entry != before;
        if changed {
            // A step applies its learned entries before its drops and deletions: one that would
            // learn what it also forgets is stated whole instead.
            let undoes = ledger.forgotten.contains(&manifest)
                || entry
                    .objects
                    .difference(&before.objects)
                    .any(|object| ledger.deleted.contains(object));
            if undoes {
                ledger.restate();
            } else {
                ledger.pending.insert(manifest);
            }
        }
        changed
    }

    /// Forgets `objects`, deleted for good: each leaves every entry that names it, and an entry
    /// left with none goes. Answers whether the index changed.
    pub(crate) fn forget_deleted(&self, objects: impl IntoIterator<Item = ObjectDigest>) -> bool {
        let objects: BTreeSet<ObjectDigest> = objects.into_iter().collect();
        let mut guard = self.inner.lock();
        let ledger = &mut *guard;
        let mut named = BTreeSet::new();
        let mut emptied = Vec::new();
        for (manifest, entry) in &mut ledger.entries {
            let before = entry.objects.len();
            entry.objects.retain(|object| {
                let deleted = objects.contains(object);
                if deleted {
                    named.insert(*object);
                }
                !deleted
            });
            if entry.objects.len() != before && entry.objects.is_empty() {
                emptied.push(*manifest);
            }
        }
        for manifest in &emptied {
            ledger.entries.remove(manifest);
            ledger.pending.remove(manifest);
        }
        let changed = !named.is_empty();
        ledger.deleted.extend(named);
        changed
    }

    /// Drops the entry of `manifest` whole, whatever objects it names: the node no longer holds
    /// the publication. Answers whether the index changed.
    pub(crate) fn drop_entry(&self, manifest: ObjectDigest) -> bool {
        let mut guard = self.inner.lock();
        let ledger = &mut *guard;
        if ledger.entries.remove(&manifest).is_none() {
            return false;
        }
        ledger.pending.remove(&manifest);
        ledger.forgotten.insert(manifest);
        true
    }

    /// The manifests the index holds.
    pub(crate) fn manifests(&self) -> Vec<ObjectDigest> {
        self.inner.lock().entries.keys().copied().collect()
    }

    /// Whether the published rows are yet to be learned again: true once.
    pub(crate) fn take_relearn(&self) -> bool {
        let mut ledger = self.inner.lock();
        !std::mem::replace(&mut ledger.relearned, true)
    }

    /// The update the remote process `serving` is owed at `now`: the whole index where it was
    /// not told, else the step of what was learned since; none while a telling is answered,
    /// before a failed one's wait ends, or where nothing changed.
    pub(crate) fn update(&self, serving: Serving, now: Instant) -> Option<wire::HeldManifests> {
        let mut ledger = self.inner.lock();
        if ledger.telling.is_some() || ledger.next_at.is_some_and(|at| now < at) {
            return None;
        }
        let replace = ledger.told != Some(serving) || ledger.restating;
        if !replace && !ledger.owes_step() {
            return None;
        }
        let (sent, deleted, forgotten): (Vec<ObjectDigest>, _, _) = if replace {
            ledger.restating = false;
            ledger.pending.clear();
            ledger.deleted.clear();
            ledger.forgotten.clear();
            (
                ledger.entries.keys().copied().collect(),
                BTreeSet::new(),
                BTreeSet::new(),
            )
        } else {
            (
                std::mem::take(&mut ledger.pending).into_iter().collect(),
                std::mem::take(&mut ledger.deleted),
                std::mem::take(&mut ledger.forgotten),
            )
        };
        let at = (self.epoch, ledger.seq.saturating_add(1));
        let learned = sent
            .iter()
            .filter_map(|manifest| {
                let entry = ledger.entries.get(manifest)?;
                Some(wire::HeldManifest {
                    manifest: manifest.as_bytes().to_vec(),
                    objects: entry
                        .objects
                        .iter()
                        .map(|object| object.as_bytes().to_vec())
                        .collect(),
                    canonical_manifest: entry.canonical.as_deref().map(<[u8]>::to_vec),
                })
            })
            .collect();
        ledger.telling = Some(Telling { at, serving });
        Some(wire::HeldManifests {
            at: Some(wire::HeldPosition {
                epoch: at.0,
                seq: at.1,
            }),
            replace,
            learned,
            // An entry a deletion empties goes on the remote process's side with the deletion.
            forgotten: forgotten
                .iter()
                .map(|manifest| manifest.as_bytes().to_vec())
                .collect(),
            deleted: deleted
                .iter()
                .map(|object| object.as_bytes().to_vec())
                .collect(),
        })
    }

    /// The answer to the last update at `now`: the position the remote process stands at, or
    /// none where it did not answer.
    pub(crate) fn answered(&self, answer: Option<(u64, u64)>, now: Instant) {
        let mut ledger = self.inner.lock();
        let Some(telling) = ledger.telling.take() else {
            return;
        };
        match answer {
            Some(position) if position == telling.at => {
                ledger.seq = telling.at.1;
                ledger.told = Some(telling.serving);
                ledger.wait = Duration::ZERO;
                ledger.next_at = None;
            }
            Some(_) => {
                // A gap: the whole index again, at once.
                ledger.seq = telling.at.1;
                ledger.told = None;
                ledger.next_at = None;
            }
            None => {
                ledger.seq = telling.at.1;
                ledger.told = None;
                ledger.wait = if ledger.wait.is_zero() {
                    HELD_FIRST_RETRY
                } else {
                    ledger.wait.saturating_mul(2).min(HELD_MOST_RETRY)
                };
                ledger.next_at = Some(now + ledger.wait);
            }
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The update of the held manifests the remote process `serving` is owed now, where one is:
    /// the first asks learn every published row, fetched closure and import again.
    pub fn held_update(&self, serving: Serving) -> Option<wire::HeldManifests> {
        let core = &self.core;
        if core.held.take_relearn() {
            let learned = crate::entry::publish::learn_published(core);
            let (fetched, imported) = kept_entries(
                &core.snapshots_dirs(),
                &imports_dir(&core.settings.data_dir),
            );
            let (fetched_count, imported_count) = (fetched.len(), imported.len());
            for (manifest, objects) in fetched.into_iter().chain(imported) {
                core.held.learn(manifest, objects, None);
            }
            tracing::info!(
                learned,
                fetched = fetched_count,
                imported = imported_count,
                "the published, fetched and imported manifests are learned as held"
            );
        }
        core.held.update(serving, Instant::now())
    }

    /// The remote process's answer to the last update: where its index stands, or none where
    /// it did not answer.
    pub fn held_answered(&self, answer: Option<(u64, u64)>) {
        self.core.held.answered(answer, Instant::now());
    }

    /// The manifests the node holds, as the control process last learned them.
    pub fn held_manifests(&self) -> Vec<ObjectDigest> {
        self.core.held.manifests()
    }
}

#[cfg(test)]
#[path = "held.test.rs"]
mod tests;
