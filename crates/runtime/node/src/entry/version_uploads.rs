//! The uploads of disk versions: which stores wait for a turn, the turns, and what is left of a
//! sandbox that ended while versions of it are on their way.

use std::collections::BTreeSet;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_chains::versions::{UPLOAD_DIR, VERSIONS_DIR};
use agentrun_identity::{DiskVersionId, SandboxId};
use agentrun_launch::Charge;
use agentrun_node_store::NodeState;
use agentrun_publication::Compression;
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::entry::disk_versions::store_error;
use crate::entry::owners::{object_path, unreadable};
use crate::error::Result;
use crate::metrics::{METRICS, VersionDropLabel, VersionUploadEnd, VersionUploadRetry};
use crate::versions::record::DOCUMENT_SUFFIX;
use crate::versions::turn::STAGED_STORE;
use crate::versions::{Ended, Failure, Turned, UploadState, Uploader, Work, unlink};

/// How long a store waits whose turn could not begin, or ended by a panic.
const AFTER_A_FAULT_MS: u64 = 60_000;

impl<D: Driver + 'static> Core<D> {
    pub(crate) fn wall_ms(&self) -> u64 {
        u64::try_from(self.now_ms()).unwrap_or(0)
    }

    /// Whether the sandbox has no living row any more. A row that cannot be read never counts
    /// as ended.
    fn has_ended(&self, sandbox: SandboxId) -> bool {
        self.row_any(&sandbox).is_ok_and(|row| {
            row.as_ref()
                .is_none_or(|entry| entry.state == NodeState::Ended)
        })
    }
}

/// The sandbox whose store of versions is at `store`; none where the name is no sandbox's.
fn sandbox_of(store: &Path) -> Option<SandboxId> {
    store.file_name()?.to_str()?.parse().ok()
}

/// The entries of `dir`; none where it is not there, or no more.
pub(crate) fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let listed = match std::fs::read_dir(dir) {
        Ok(listed) => listed,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    listed
        .map(|entry| entry.map(|entry| entry.path()))
        .collect()
}

impl<D: Driver + 'static> Core<D> {
    /// The objects at the origin that the disk versions of this node need: those of each upload
    /// on its way, and every document that a store keeps with all the layers it names, also
    /// where its version was deleted meanwhile, since the next upload stands on them.
    ///
    /// The directories are read and not the open stores: after a start most are not open. What
    /// is staged is read first, since an upload that ends links its document into the store and
    /// then takes the staged one away: in the other order both looks could miss it. A file that
    /// is there and cannot be read fails the answer, for nobody can say what it names.
    pub(crate) fn version_paths(&self) -> Result<BTreeSet<String>> {
        let mut paths = BTreeSet::new();
        let mut failed: Vec<(PathBuf, String)> = Vec::new();
        let listed = |dir: &Path, failed: &mut Vec<(PathBuf, String)>| {
            entries(dir).unwrap_or_else(|error| {
                failed.push((dir.to_path_buf(), error.to_string()));
                Vec::new()
            })
        };
        let mut stores = Vec::new();
        for root in self.shards.roots() {
            let mut named = listed(&root.path().join(VERSIONS_DIR), &mut failed);
            // Beside the stores is the file that names the boot of the host: it is no store.
            named.retain(|store| sandbox_of(store).is_some());
            stores.append(&mut named);
        }
        for store in &stores {
            for upload in listed(&store.join(UPLOAD_DIR), &mut failed) {
                let objects = upload.join(STAGED_STORE).join("objects");
                for object in listed(&objects, &mut failed) {
                    let name = object.file_name().map(|name| name.to_string_lossy());
                    // A name that is none is a file that is being written yet.
                    let Some(Ok(name)) = name.map(|name| ObjectName::parse(&name)) else {
                        continue;
                    };
                    paths.insert(object_path(&name));
                    if matches!(name, ObjectName::Content(_)) {
                        read_document(&object, &mut paths, &mut failed);
                    }
                }
            }
        }
        for store in &stores {
            for file in listed(store, &mut failed) {
                if file.to_string_lossy().ends_with(DOCUMENT_SUFFIX) {
                    read_document(&file, &mut paths, &mut failed);
                }
            }
        }
        METRICS
            .disk_version_documents_unreadable
            .set(i64::try_from(failed.len()).unwrap_or(i64::MAX));
        match failed.into_iter().next() {
            None => Ok(paths),
            Some((file, reason)) => Err(unreadable(
                format!("the disk version file {}", file.display()),
                &reason,
            )),
        }
    }
}

/// Adds what the chain document `file` names, and the document itself. One that has gone since
/// it was listed holds nothing.
fn read_document(file: &Path, paths: &mut BTreeSet<String>, failed: &mut Vec<(PathBuf, String)>) {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            failed.push((file.to_path_buf(), error.to_string()));
            return;
        }
    };
    match DiskChainDocument::decode(&bytes) {
        Ok(document) => {
            let own = agentrun_identity::ObjectDigest::from_bytes(*document.identity().as_bytes());
            paths.insert(object_path(&ObjectName::Content(own)));
            paths.extend(document.lowers.iter().map(|layer| object_path(&layer.name)));
        }
        Err(error) => failed.push((file.to_path_buf(), error.to_string())),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// An event of the store of `sandbox`: a version of it waits for the origin.
    pub(crate) fn queue_upload(&self, sandbox: SandboxId) {
        let core = &self.core;
        if core.version_cell.available() {
            core.uploads.push(sandbox, core.wall_ms());
        }
    }

    /// `version` waits for the origin no more: its turn ends where it has one, and what was
    /// staged for it goes at the next turn of its store.
    pub(crate) fn stop_upload(&self, version: DiskVersionId) {
        let core = &self.core;
        core.uploads
            .stop_version(version, core.version_origin.as_ref());
        self.queue_upload(version.sandbox());
    }

    /// Queues every store of which a version waits, as the process before this one left them.
    /// The directories say so: no store has to be opened for it.
    pub(crate) fn queue_left_uploads(&self) -> usize {
        if !self.core.version_cell.available() {
            return 0;
        }
        let mut queued = 0;
        for root in self.core.shards.roots() {
            let Ok(entries) = std::fs::read_dir(root.path().join(VERSIONS_DIR)) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if let Ok(sandbox) = name.to_string_lossy().parse::<SandboxId>()
                    && entry.path().join(UPLOAD_DIR).is_dir()
                {
                    self.queue_upload(sandbox);
                    queued += 1;
                }
            }
        }
        queued
    }

    /// One thread of the uploads, until the lanes are closed.
    pub(crate) fn serve_version_uploads(&self) {
        lower_priority();
        let core = &self.core;
        while let Some(work) = core.uploads.next(|| core.wall_ms()) {
            self.upload_turn(work);
        }
    }

    /// Turns every store that is due now, one after the other; answers how many had a turn.
    #[cfg(test)]
    pub(crate) fn upload_due(&self) -> usize {
        let core = &self.core;
        let mut turned = 0;
        // Each store once: one that is due again at once has its turn at the next call.
        let mut seen = ahash::AHashSet::new();
        while let Some(work) = core.uploads.next_due(core.wall_ms()) {
            let first = seen.insert(work.sandbox);
            if !first {
                let now = core.wall_ms();
                core.uploads.done(work, Some(now), now);
                break;
            }
            self.upload_turn(work);
            turned += 1;
        }
        turned
    }

    fn upload_turn(&self, mut work: Work) {
        let core = &self.core;
        let sandbox = work.sandbox;
        let next = catch_unwind(AssertUnwindSafe(|| self.turn_store(&mut work)));
        let next = next.unwrap_or_else(|_| {
            tracing::error!(%sandbox, "a turn of an upload of a disk version panicked; its store has another one");
            // What it left half done in memory is no ground for the next one.
            *work.state = UploadState::default();
            Some(core.wall_ms().saturating_add(AFTER_A_FAULT_MS))
        });
        core.uploads.done(work, next, core.wall_ms());
    }

    /// The turn of one store; answers when it has the next one.
    fn turn_store(&self, work: &mut Work) -> Option<u64> {
        let core = &self.core;
        let sandbox = work.sandbox;
        let (stop, began) = (work.stop(), work.began());
        let origin = work.origin(core.version_origin.as_ref());
        let now_ms = || core.wall_ms();
        let producer = format!("agentrun-node {}", env!("CARGO_PKG_VERSION"));
        let up = Uploader {
            cell: core.version_cell.as_ref(),
            origin: &origin,
            room: &core.ledger,
            now_ms: &now_ms,
            producer: &producer,
            compression: Compression::Lz4,
            stop: &stop,
            began: &began,
        };
        let store = match core.store_of(sandbox) {
            Ok(Some(store)) => store,
            Ok(None) => {
                work.state.let_go(&up);
                return None;
            }
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a store of disk versions cannot be opened: its uploads wait");
                return Some(now_ms().saturating_add(AFTER_A_FAULT_MS));
            }
        };
        if !work.state.is_staged() {
            self.go_over_what_it_began_as(sandbox, &store);
        }
        let turned = work.state.turn(&store, &up);
        drop(store);
        self.note_turn(sandbox, &turned);
        if turned.version.is_some_and(|(_, ended)| ended.is_some()) {
            if core.has_ended(sandbox) {
                self.end_store(sandbox);
            } else {
                // A version that waited was held by nothing else, perhaps.
                self.queue_compaction(sandbox);
            }
        }
        turned.next_ms
    }

    fn note_turn(&self, sandbox: SandboxId, turned: &Turned) {
        let Some((version, ended)) = turned.version else {
            return;
        };
        if let Some(ended) = ended {
            METRICS
                .disk_version_uploads_ended_total
                .with(match ended {
                    Ended::Durable => VersionUploadEnd::Durable,
                    Ended::OverQuota => VersionUploadEnd::OverQuota,
                    Ended::Failed => VersionUploadEnd::Failed,
                    Ended::Deleted => VersionUploadEnd::Deleted,
                })
                .inc();
            tracing::info!(%sandbox, %version, ?ended, "the upload of a disk version ended");
        }
        if let Some((failure, reason)) = &turned.failed {
            METRICS
                .disk_version_upload_retries_total
                .with(match failure {
                    Failure::Encode => VersionUploadRetry::Encode,
                    Failure::Send => VersionUploadRetry::Send,
                    Failure::Wait => VersionUploadRetry::Wait,
                    Failure::Operator => VersionUploadRetry::Operator,
                })
                .inc();
            tracing::warn!(%sandbox, %version, ?failure, %reason, "a disk version did not get to the origin; it is tried again");
        }
    }

    /// Counts the versions that wait, and the age of the oldest.
    pub(crate) fn note_uploads(&self, now_ms: u64) {
        let core = &self.core;
        let mut waiting = 0i64;
        let mut oldest = now_ms;
        for sandbox in core.uploads.sandboxes() {
            let Some(store) = core.stores.opened(sandbox) else {
                continue;
            };
            let store = store.lock();
            for version in store.versions().iter().filter(|v| v.uploading()) {
                waiting += 1;
                oldest = oldest.min(version.taken_at_ms);
            }
        }
        METRICS.disk_version_uploads_waiting.set(waiting);
        let age = now_ms.saturating_sub(oldest) / 1_000;
        METRICS
            .disk_version_upload_oldest_seconds
            .set(i64::try_from(age).unwrap_or(i64::MAX));
    }

    /// Whether the end of `sandbox` leaves its store here: a version of it waits, and this node
    /// has an origin to send it to. Without one nobody would ever send it.
    pub(crate) fn outlives_its_sandbox(&self, sandbox: SandboxId) -> bool {
        self.core.version_cell.available()
            && self
                .store_dir(sandbox)
                .is_some_and(|dir| dir.join(UPLOAD_DIR).is_dir())
    }

    /// Leaves of the store of the ended `sandbox` what waits for the origin, and charges the
    /// node for it: the files stay for as long as the origin is away. The caller holds the
    /// sandbox's lock. Answers what is to be unlinked, or `None` where nothing waits.
    pub(crate) fn keep_waiting_versions(&self, sandbox: SandboxId) -> Option<Vec<PathBuf>> {
        if !self.outlives_its_sandbox(sandbox) {
            return None;
        }
        let core = &self.core;
        let store = match core.store_of(sandbox) {
            Ok(store) => store?,
            Err(error) => {
                // What cannot be read may hold a version that somebody was promised.
                tracing::warn!(%sandbox, %error, "the store of an ended sandbox cannot be read, and versions of it wait for the origin: it stays");
                return Some(Vec::new());
            }
        };
        self.drop_expired(sandbox, &store, core.wall_ms());
        let (kept, bytes, gone) = {
            let mut store = store.lock();
            match store.drop_all_but_waiting(core.wall_ms()) {
                Ok(dropped) => METRICS
                    .disk_versions_dropped_total
                    .with(VersionDropLabel::Ended)
                    .add(u64::try_from(dropped).unwrap_or(0)),
                Err(error) => {
                    let error = store_error("drop what does not wait", error);
                    tracing::warn!(%sandbox, %error, "a disk version of an ended sandbox stays; the next sweep asks again");
                }
            }
            (
                store.uploading(),
                store.space().all_bytes,
                store.drain_gone(),
            )
        };
        if !kept {
            unlink(gone);
            return None;
        }
        self.charge_left_store(sandbox, bytes);
        core.uploads.push(sandbox, core.wall_ms());
        Some(gone)
    }

    /// Charges the node `bytes` of disk for the files of a sandbox that has no row any more.
    pub(crate) fn charge_left_store(&self, sandbox: SandboxId, bytes: u64) {
        let mib = bytes.div_ceil(1 << 20);
        self.core.with_book(|book| {
            book.charge_left(sandbox, Charge::new(0, 0, 0, mib, 0));
        });
    }
}

/// The encode of a disk takes no turn from a thread that serves a guest: this thread runs at a
/// nice value ten above the process's own. Each thread sets its own, from the number and not
/// from what it inherited.
pub(crate) fn lower_priority() {
    #[cfg(target_os = "linux")]
    {
        // On Linux the nice value is the thread's.
        let _ = rustix::process::setpriority_process(None, 10);
    }
}

#[cfg(test)]
#[path = "version_uploads.test.rs"]
mod tests;
