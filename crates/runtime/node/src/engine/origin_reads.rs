//! What the node reads from an origin right now, and what it may read there no more.
//!
//! A read is admitted here before its first byte is asked: the objects it names stay on record
//! until it ends, and one that names a copy the node may no longer trust is refused. A
//! condemnation's answer is fixed against both. While the node walks its holders for one, the
//! condemnation is *pending*: every read under way when the walk began and every read admitted
//! since is remembered in it, whether or not the read ended meanwhile. From the answer on, the
//! copies of a candidate the node did not claim are untrusted.
//!
//! An origin is read at a copy and never by a name alone, so a read is compared by its copies: an
//! object that was stored again under a new copy is read while its old copy is condemned, and an
//! object a peer or the node itself holds is no read of an origin.
//!
//! With no condemnation a read's admission is one lock and one insert, and the layout of a
//! checkpoint the node holds names its directory alone: no document is read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{CopyId, TenantId};
use agentrun_node_channel::records::backing::Grant;
use agentrun_node_channel::records::jobs::{
    FlattenJob, FlattenOutcome, ForgetRanges, HotJob, HydrationJob, HydratorOutcome,
};
use agentrun_node_channel::records::peer::{
    CancelPeerImport, PeerDocumentFetch, PeerFetched, PeerImport, PeerImported, PeerObjectsFetch,
};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;

use crate::error::EngineError;
use crate::metrics::METRICS;
use crate::subsystems::{CancelFlag, FetchPurpose, RemoteFile, RemoteStore, ServedClosure};

/// An object a read names, at the copy it asks the origin for: none where it asks for the object
/// alone, which no origin answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ObjectRead {
    pub(crate) name: String,
    pub(crate) copy: Option<CopyId>,
}

impl ObjectRead {
    /// What the key a fetch names reads: `objects/<name>.<copy>`, or a bare name.
    pub(crate) fn of_key(key: &str) -> Self {
        let rest = key.strip_prefix("objects/");
        match rest.and_then(|rest| rest.rsplit_once('.')) {
            Some((name, copy)) => ObjectRead {
                name: name.to_owned(),
                copy: CopyId::parse(&copy.replace('-', "")).ok(),
            },
            None => ObjectRead {
                name: rest.unwrap_or(key).to_owned(),
                copy: None,
            },
        }
    }

    fn of_grant(grant: &Grant) -> Self {
        ObjectRead {
            name: grant.blob.clone(),
            copy: Some(grant.copy),
        }
    }

    /// Every copy the devices of `closure` may be served from.
    pub(crate) fn of_closure(closure: &ServedClosure) -> Vec<Self> {
        let images = closure.images.iter().flat_map(|image| &image.grants);
        closure
            .grants
            .iter()
            .chain(images)
            .map(ObjectRead::of_grant)
            .collect()
    }
}

/// A candidate the node did not claim.
#[derive(Clone, Debug)]
struct Unclaimed {
    /// The copies a delete takes; empty: every one.
    copies: Vec<CopyId>,
    /// Reads of it are refused, and not only counted.
    refused: bool,
}

/// The objects the node may no longer read at the copies a condemnation took.
#[derive(Clone, Debug, Default)]
pub(crate) struct Untrusted {
    names: AHashMap<String, Vec<Unclaimed>>,
    /// Why no read is admitted at all: a condemnation the node holds does not read, so nothing
    /// says which copies it took.
    unreadable: Option<String>,
}

impl Untrusted {
    /// Adds the object `name` at `copies` (every one where empty), refused or only counted.
    pub(crate) fn add(&mut self, name: &str, copies: &[CopyId], refused: bool) {
        self.names
            .entry(name.to_owned())
            .or_default()
            .push(Unclaimed {
                copies: copies.to_vec(),
                refused,
            });
    }

    /// Refuses every read, since `reason`.
    pub(crate) fn refuse_all(&mut self, reason: String) {
        self.unreadable = Some(reason);
    }

    /// Whether a condemnation took what `read` names, and whether the read is refused.
    fn touches(&self, read: &ObjectRead) -> (bool, bool) {
        let Some(taken) = self.names.get(&read.name) else {
            return (false, false);
        };
        taken
            .iter()
            .filter(|unclaimed| {
                read.copy.is_some_and(|copy| {
                    unclaimed.copies.is_empty() || unclaimed.copies.contains(&copy)
                })
            })
            .fold((false, false), |(_, refused), unclaimed| {
                (true, refused || unclaimed.refused)
            })
    }
}

/// What a read that runs holds.
#[derive(Clone, Debug)]
enum Reading {
    Objects(Arc<[ObjectRead]>),
    /// The layout of a checkpoint the node holds, by its directory: its closure is read only
    /// where a condemnation asks.
    Checkpoint(PathBuf),
}

#[derive(Debug, Default)]
struct State {
    next: u64,
    reading: AHashMap<u64, Reading>,
    /// The names read since each pending condemnation's walk began.
    pending: AHashMap<u64, AHashSet<String>>,
    untrusted: Arc<Untrusted>,
}

/// The node's reads from an origin.
#[derive(Debug, Default)]
pub(crate) struct OriginReads {
    state: Mutex<State>,
}

/// A read that runs: its objects stay claimed until it is dropped.
#[derive(Debug)]
pub(crate) struct OriginRead {
    reads: Arc<OriginReads>,
    key: u64,
}

impl Drop for OriginRead {
    fn drop(&mut self) {
        self.reads.state.lock().reading.remove(&self.key);
    }
}

/// A condemnation whose answer is not fixed.
#[derive(Debug)]
pub(crate) struct Pending {
    reads: Arc<OriginReads>,
    key: u64,
    /// The checkpoints that were being laid out when the walk began.
    pub(crate) laying_out: Vec<PathBuf>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.reads.state.lock().pending.remove(&self.key);
    }
}

impl State {
    fn enter(&mut self, reading: Reading) -> u64 {
        self.next += 1;
        self.reading.insert(self.next, reading);
        self.next
    }

    fn remember(&mut self, objects: &[ObjectRead]) {
        for pending in self.pending.values_mut() {
            pending.extend(objects.iter().map(|read| read.name.clone()));
        }
    }
}

impl OriginReads {
    /// Admits a read of `objects`, on record until the answered guard is dropped. Counts each
    /// object a condemnation took, and refuses the read, naming one, where a condemnation the
    /// collector enforces took it.
    pub(crate) fn admit(
        self: &Arc<Self>,
        objects: Vec<ObjectRead>,
    ) -> Result<OriginRead, EngineError> {
        let mut state = self.state.lock();
        let untrusted = Arc::clone(&state.untrusted);
        let refused = |reason: String| {
            Err(EngineError::RemoteRefused {
                what: "a fetch".to_owned(),
                reason,
                retryable: true,
                location: snafu::location!(),
            })
        };
        if let Some(reason) = &untrusted.unreadable {
            return refused(format!(
                "a condemnation the node holds does not read ({reason}): no copy is trusted until it is purged"
            ));
        }
        if !untrusted.names.is_empty() {
            let (mut touched, mut taken) = (0, Vec::new());
            for read in &objects {
                let (touches, refuses) = untrusted.touches(read);
                touched += u64::from(touches);
                if refuses {
                    taken.push(read.name.as_str());
                }
            }
            METRICS.condemned_object_touches_total.add(touched);
            METRICS
                .condemned_reads_refused_total
                .add(u64::try_from(taken.len()).unwrap_or(u64::MAX));
            if let Some(name) = taken.first() {
                return refused(format!(
                    "the copy of {name} the start names is condemned: ask again for the artifact's current copies"
                ));
            }
        }
        state.remember(&objects);
        let key = state.enter(Reading::Objects(objects.into()));
        drop(state);
        Ok(OriginRead {
            reads: Arc::clone(self),
            key,
        })
    }

    /// Notes the layout of the checkpoint the node holds in `directory`, until the answered
    /// guard is dropped: the run stands on the devices of its closure from then on.
    pub(crate) fn lay_out(self: &Arc<Self>, directory: &Path) -> Result<OriginRead, BoxError> {
        let mut state = self.state.lock();
        // Read under the lock, and only while a condemnation is pending: no answer is fixed
        // between the look at the closure and its note.
        if !state.pending.is_empty()
            && let Some(closure) = ServedClosure::read(directory)?
        {
            state.remember(&ObjectRead::of_closure(&closure));
        }
        let key = state.enter(Reading::Checkpoint(directory.to_path_buf()));
        drop(state);
        Ok(OriginRead {
            reads: Arc::clone(self),
            key,
        })
    }

    /// Begins a walk of the node's holders for a condemnation.
    pub(crate) fn pend(self: &Arc<Self>) -> Pending {
        let mut state = self.state.lock();
        state.next += 1;
        let key = state.next;
        let mut names = AHashSet::new();
        let mut laying_out = Vec::new();
        for reading in state.reading.values() {
            match reading {
                Reading::Objects(objects) => {
                    names.extend(objects.iter().map(|read| read.name.clone()));
                }
                Reading::Checkpoint(directory) => laying_out.push(directory.clone()),
            }
        }
        state.pending.insert(key, names);
        drop(state);
        Pending {
            reads: Arc::clone(self),
            key,
            laying_out,
        }
    }

    /// Fixes the answer of `pending`: calls `fix` with what was read since its walk began, and
    /// trusts from then on what `fix` leaves of the untrusted objects. No read is admitted
    /// between the two.
    pub(crate) fn fix<T>(
        &self,
        pending: Pending,
        fix: impl FnOnce(&AHashSet<String>, &mut Untrusted) -> T,
    ) -> T {
        let mut state = self.state.lock();
        let read = state.pending.remove(&pending.key).unwrap_or_default();
        let mut untrusted = Untrusted::clone(&state.untrusted);
        let fixed = fix(&read, &mut untrusted);
        state.untrusted = Arc::new(untrusted);
        drop(state);
        fixed
    }

    /// Replaces what the node may no longer read.
    pub(crate) fn distrust(&self, untrusted: Untrusted) {
        self.state.lock().untrusted = Arc::new(untrusted);
    }

    #[cfg(test)]
    pub(crate) fn reading(&self) -> usize {
        self.state.lock().reading.len()
    }
}

/// The remote process's fetches, each admitted by [`OriginReads`] for as long as it runs: every
/// read the node makes of an origin goes through here, whoever asks it.
pub(crate) struct AdmittedReads {
    pub(crate) inner: Arc<dyn RemoteStore>,
    pub(crate) reads: Arc<OriginReads>,
}

impl AdmittedReads {
    fn admit(&self, objects: Vec<ObjectRead>) -> Result<OriginRead, BoxError> {
        self.reads.admit(objects).map_err(BoxError::new)
    }

    fn files(&self, files: &[RemoteFile]) -> Result<OriginRead, BoxError> {
        let keys = files.iter().map(|file| ObjectRead::of_key(&file.digest));
        self.admit(keys.collect())
    }
}

impl RemoteStore for AdmittedReads {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        let _read = self.files(files)?;
        self.inner
            .fetch(files, into, deadline_unix_ms, reader, purpose)
    }

    fn fetch_unless(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
        cancel: &CancelFlag,
    ) -> Result<u64, BoxError> {
        let _read = self.files(files)?;
        self.inner
            .fetch_unless(files, into, deadline_unix_ms, reader, purpose, cancel)
    }

    fn import_peer(&self, import: &PeerImport) -> Result<PeerImported, BoxError> {
        self.inner.import_peer(import)
    }

    fn cancel_peer_import(&self, cancel: &CancelPeerImport) -> Result<(), BoxError> {
        self.inner.cancel_peer_import(cancel)
    }

    fn fetch_peer_document(&self, fetch: &PeerDocumentFetch) -> Result<Vec<u8>, BoxError> {
        self.inner.fetch_peer_document(fetch)
    }

    fn fetch_peer_objects(&self, fetch: &PeerObjectsFetch) -> Result<PeerFetched, BoxError> {
        self.inner.fetch_peer_objects(fetch)
    }

    fn flatten(&self, job: &FlattenJob) -> Result<FlattenOutcome, BoxError> {
        let _read = self.admit(job.grants.iter().map(ObjectRead::of_grant).collect())?;
        self.inner.flatten(job)
    }

    fn flattens(&self) -> bool {
        self.inner.flattens()
    }

    fn cancel_flatten(&self, key: &str) -> Result<(), BoxError> {
        self.inner.cancel_flatten(key)
    }

    fn fill(&self, job: &HydrationJob) -> Result<HydratorOutcome, BoxError> {
        let mut objects: Vec<ObjectRead> = job
            .objects
            .iter()
            .map(|object| ObjectRead {
                name: object.name.to_string(),
                copy: Some(object.copy),
            })
            .collect();
        match &job.hot {
            Some(HotJob::Disk { grants, .. } | HotJob::Memory { grants, .. }) => {
                objects.extend(grants.iter().map(ObjectRead::of_grant));
            }
            None => {}
        }
        let _read = self.admit(objects)?;
        self.inner.fill(job)
    }

    fn fills(&self) -> bool {
        self.inner.fills()
    }

    fn cancel_fill(&self, key: &str) -> Result<(), BoxError> {
        self.inner.cancel_fill(key)
    }

    fn lacks(
        &self,
        object: &crate::subsystems::StatedObject,
        deadline_unix_ms: u64,
    ) -> Result<bool, BoxError> {
        self.inner.lacks(object, deadline_unix_ms)
    }

    fn forget(&self, ranges: &ForgetRanges) -> Result<u64, BoxError> {
        self.inner.forget(ranges)
    }
}

#[cfg(test)]
#[path = "origin_reads.test.rs"]
mod tests;
