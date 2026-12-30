//! Custody of the closures this node imports from a peer.
//!
//! An import is journaled `importing` before the remote process is asked; once it answers, the
//! row names what the install is about to link into the publication store, and it is journaled
//! `held` once the files are installed. An import that fails is `cancelling` until the remote
//! process takes its cancel, then released `abandoned`. A release journals its settlement
//! (`releasing`) before any file goes, and `released` after; a released row is kept for
//! `lifecycle.terminal_retention_secs`, with the attempt's cancel marker. Each lifecycle sweep
//! reconciles the rows of this incarnation, [`CUSTODY_PAGE`] a page:
//!
//! - an `importing` or `cancelling` row older than [`STALE_IMPORT`] is cancelled, then released:
//!   `adopted` where its checkpoint has a row on the node, `abandoned` otherwise;
//! - a `held` row whose checkpoint has a row on the node is released `adopted` by it, whatever
//!   its age: what the import installed stays the checkpoint's;
//! - a `held` row older than [`UNADOPTED`] is released `deleted`;
//! - a `releasing` row is released again with its settlement.
//!
//! A release that fails is tried at the next sweep. An adopted release clears the attempt's
//! directory alone. An abandoned or deleted one also takes each name the install linked that is
//! still one inode with the attempt's file, unless a publication's copies or a rootfs head name
//! it. Where another import in custody holds the same inode under the name, the name passes to
//! that import's custody instead, which takes it at its own release. The objects that go for
//! good (no other served store holds them) leave the import's kept entry and are forgotten by
//! the held index. A release that would take a name waits while an encoder writes or a
//! maintenance job runs: neither has yet named what it holds.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, OperationId};
use agentrun_node_channel::records::peer::{CancelPeerImport, IMPORT_CANCELLED};
use agentrun_node_store::{BodyCodec, CustodyCheckpointRow, CustodyRow, WriterUse};
use agentrun_publication::store::{OBJECTS_DIR, ROOTS_DIR};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::entry::owners::{Except, Gathered, Owners};
use crate::error::{EngineError, Result, StoreSnafu};

/// The table a custody's record is encoded for.
pub(crate) const TABLE: &str = "custody";

/// The rows one sweep reads at a time.
pub const CUSTODY_PAGE: usize = 256;

/// An import past this age that never installed is cancelled and released.
pub const STALE_IMPORT: Duration = Duration::from_secs(30 * 60 + 120);

/// A held import no checkpoint adopted within this is released `deleted`.
pub const UNADOPTED: Duration = Duration::from_secs(600);

/// Where a custody stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustodyPhase {
    /// The import was asked and has not installed.
    Importing,
    /// The import's files are installed.
    Held,
    /// The import failed; its cancel is owed.
    Cancelling,
    /// A release is journaled and its files may be going.
    Releasing,
    /// The release ended.
    Released,
}

impl CustodyPhase {
    /// Every phase.
    pub const ALL: [CustodyPhase; 5] = [
        CustodyPhase::Importing,
        CustodyPhase::Held,
        CustodyPhase::Cancelling,
        CustodyPhase::Releasing,
        CustodyPhase::Released,
    ];

    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            CustodyPhase::Importing => "importing",
            CustodyPhase::Held => "held",
            CustodyPhase::Cancelling => "cancelling",
            CustodyPhase::Releasing => "releasing",
            CustodyPhase::Released => "released",
        }
    }

    /// The phase `text` names.
    pub fn parse(text: &str) -> Option<Self> {
        CustodyPhase::ALL
            .into_iter()
            .find(|phase| phase.as_str() == text)
    }
}

/// How a release settles a custody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "settlement", rename_all = "snake_case")]
pub enum Settlement {
    /// The import never installed: nothing of it is anyone's.
    Abandoned,
    /// No checkpoint took the import in time: what it alone linked goes.
    Deleted,
    /// The checkpoint `owner` stands on what the import installed, which stays.
    Adopted { owner: ArtifactId },
}

/// A custody's record: the row's body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CustodyRecord {
    pub artifact: ArtifactId,
    pub manifest: ContentDigest,
    pub root: ObjectDigest,
    /// The node incarnation that imported it.
    pub holder: String,
    /// The paths, relative to the publication store, the install links and no other file held
    /// before it: `objects/<name>` and `roots/<digest>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settlement: Option<Settlement>,
}

/// What one sweep did to the custody rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CustodyReport {
    /// Imports cancelled as stale.
    pub cancelled: usize,
    /// Releases ended `abandoned`.
    pub abandoned: usize,
    /// Releases ended `deleted`.
    pub deleted: usize,
    /// Releases ended `adopted`.
    pub adopted: usize,
    /// Cancels and releases tried and owed again.
    pub failed: usize,
    /// Released rows past their retention, dropped.
    pub dropped: usize,
}

/// The directory of an attempt under the imports root `root`.
pub(crate) fn attempt_dir(root: &Path, attempt: OperationId) -> PathBuf {
    root.join("attempts").join(attempt.to_string())
}

/// The attempt's file a path of the publication store stands for: under `objects/`, the
/// attempt's object or, for a content name it does not hold as an object, its chain document;
/// under `roots/`, its root.
fn attempt_file(attempt: &Path, linked: &str) -> Option<PathBuf> {
    if let Some(name) = linked
        .strip_prefix(OBJECTS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        let object = attempt.join("objects").join(name);
        if std::fs::symlink_metadata(&object).is_ok() {
            return Some(object);
        }
        // A chain document is kept under its digest's hex.
        return match ObjectName::parse(name) {
            Ok(ObjectName::Content(digest)) => Some(attempt.join("documents").join(hex(&digest))),
            _ => None,
        };
    }
    linked
        .strip_prefix(ROOTS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .map(|_| attempt.join("root"))
}

fn hex(digest: &ObjectDigest) -> String {
    digest
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The inode of `path`, where it is a file.
fn inode(path: &Path) -> Option<(u64, u64)> {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|meta| (meta.dev(), meta.ino()))
}

/// The paths under `published` an install of the attempt at `attempt` would link and does not
/// find there: its objects and chain documents under `objects/`, its root (`root`) under
/// `roots/`.
pub(crate) fn to_link(attempt: &Path, published: &Path, root: &ObjectDigest) -> Vec<String> {
    let mut names = BTreeSet::new();
    let entries = |dir: &str| {
        std::fs::read_dir(attempt.join(dir))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
    };
    for name in entries("objects") {
        names.insert(format!("{OBJECTS_DIR}/{name}"));
    }
    for hex in entries("documents") {
        if let Ok(digest) = ObjectDigest::parse(&format!("sha256:{hex}")) {
            names.insert(format!("{OBJECTS_DIR}/{}", ObjectName::Content(digest)));
        }
    }
    if attempt.join("root").is_file() {
        names.insert(format!("{ROOTS_DIR}/{root}"));
    }
    names
        .into_iter()
        .filter(|name| std::fs::symlink_metadata(published.join(name)).is_err())
        .collect()
}

/// Another import in custody: its attempt and its directory.
#[derive(Clone, Debug)]
pub(crate) struct OtherImport {
    pub attempt: String,
    pub dir: PathBuf,
}

/// What a release took from the publication store.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The paths removed, relative to the store.
    pub removed: Vec<String>,
    /// The objects among them no other served store holds: gone for good.
    pub gone: Vec<ObjectDigest>,
    /// The paths passed to another import's custody, by its attempt.
    pub passed: Vec<(String, String)>,
}

/// Takes from `published` each of `linked` that is still one inode with the attempt's file at
/// `attempt` and that no owner of `kept` names. A name another import of `others` holds as the same
/// inode passes to it instead. An object another served store (`served`: directories of
/// objects) holds is removed but not gone.
pub(crate) fn take_linked(
    published: &Path,
    attempt: &Path,
    linked: &[String],
    kept: &Owners,
    others: &[OtherImport],
    served: &[PathBuf],
) -> Taken {
    let mut taken = Taken::default();
    for name in linked {
        if kept.names(name) {
            continue;
        }
        let path = published.join(name);
        let Some(ours) = attempt_file(attempt, name).and_then(|file| inode(&file)) else {
            continue;
        };
        if inode(&path) != Some(ours) {
            continue;
        }
        if let Some(other) = others.iter().find(|other| {
            attempt_file(&other.dir, name).and_then(|file| inode(&file)) == Some(ours)
        }) {
            taken.passed.push((other.attempt.clone(), name.clone()));
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "an imported file was not taken");
                continue;
            }
        }
        taken.removed.push(name.clone());
        if let Some(object) = name
            .strip_prefix(OBJECTS_DIR)
            .and_then(|rest| rest.strip_prefix('/'))
            && let Ok(ObjectName::Content(digest)) = ObjectName::parse(object)
            && !served.iter().any(|dir| dir.join(object).is_file())
        {
            taken.gone.push(digest);
        }
    }
    taken
}

/// Clears the attempt directory `dir`: everything in it but the cancel marker, and the directory
/// itself where there is no marker.
pub(crate) fn clear_attempt(dir: &Path) -> std::io::Result<()> {
    if !dir.join(IMPORT_CANCELLED).exists() {
        return match std::fs::remove_dir_all(dir) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() == IMPORT_CANCELLED {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// Encodes `record` at `phase` as attempt `attempt`'s row at `now_ms`.
fn row_of(
    attempt: &str,
    phase: CustodyPhase,
    record: &CustodyRecord,
    now_ms: i64,
) -> Result<CustodyRow> {
    Ok(CustodyRow {
        attempt_id: attempt.to_owned(),
        phase: phase.as_str().to_owned(),
        updated_at_ms: now_ms,
        released_at_ms: (phase == CustodyPhase::Released).then_some(now_ms),
        body: BodyCodec::json(TABLE, record).context(StoreSnafu)?,
    })
}

impl<D: Driver + 'static> Core<D> {
    /// The holder this incarnation names in its imports: the node and its instance.
    pub(crate) fn import_holder(&self) -> String {
        format!(
            "{}/{}",
            self.identity.node_id(),
            self.identity.instance().uuid()
        )
    }

    /// Journals attempt `attempt`'s custody of `record` at `phase`, with its checkpoint.
    pub(crate) fn journal_custody(
        &self,
        attempt: OperationId,
        phase: CustodyPhase,
        record: &CustodyRecord,
    ) -> Result<()> {
        let row = row_of(&attempt.to_string(), phase, record, self.now_ms())?;
        let checkpoint = CustodyCheckpointRow {
            artifact_id: record.artifact,
            attempt_id: attempt.to_string(),
            body: BodyCodec::json(TABLE, &serde_json::json!({})).context(StoreSnafu)?,
        };
        let first = phase == CustodyPhase::Importing;
        self.store
            .node()
            .write(WriterUse::Handoffs, |txn| {
                txn.put_custody(&row)?;
                if first {
                    txn.put_custody_checkpoint(&checkpoint)?;
                }
                Ok(())
            })
            .context(StoreSnafu)
    }

    /// Asks the remote process to fence attempt `attempt` for good; answers whether it took it.
    fn cancel_import(&self, attempt: OperationId, holder: &str) -> bool {
        match self.remote.cancel_peer_import(&CancelPeerImport {
            attempt,
            holder: holder.to_owned(),
        }) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%attempt, %error, "an import was not cancelled: the sweep asks again");
                false
            }
        }
    }

    /// Ends an import that did not install: `cancelling` until the remote process takes its
    /// cancel, then released `abandoned`. A cancel not taken, or a release that fails, is the
    /// sweep's.
    pub(crate) fn abandon_import(&self, attempt: OperationId, record: &CustodyRecord) {
        if let Err(error) = self.journal_custody(attempt, CustodyPhase::Cancelling, record) {
            tracing::warn!(%attempt, %error, "a failed import's custody was not journaled");
            return;
        }
        if self.cancel_import(attempt, &record.holder)
            && let Err(error) = self.release_custody(attempt, record.clone(), Settlement::Abandoned)
        {
            tracing::warn!(%attempt, %error, "a failed import was not released: the sweep releases it");
        }
    }

    /// Releases attempt `attempt`'s custody of `record` with `settlement`: journaled first, then
    /// its files go, then journaled released.
    pub(crate) fn release_custody(
        &self,
        attempt: OperationId,
        mut record: CustodyRecord,
        settlement: Settlement,
    ) -> Result<()> {
        let takes = !matches!(settlement, Settlement::Adopted { .. });
        record.settlement = Some(settlement);
        self.journal_custody(attempt, CustodyPhase::Releasing, &record)?;
        if let Some(root) = &self.settings.peer_imports {
            let dir = attempt_dir(root, attempt);
            if takes && !record.linked.is_empty() {
                self.take_imported(&dir, attempt, &record)?;
            }
            clear_attempt(&dir).map_err(|error| EngineError::Io {
                what: "clear an import's attempt",
                path: dir.clone(),
                error,
                location: snafu::location!(),
            })?;
        }
        self.journal_custody(attempt, CustodyPhase::Released, &record)
    }

    /// Takes from the publication store what the import at `dir` alone linked, passes to
    /// another import in custody what it holds too, drops the objects gone for good from the
    /// import's kept entry and forgets them.
    fn take_imported(
        &self,
        dir: &Path,
        attempt: OperationId,
        record: &CustodyRecord,
    ) -> Result<()> {
        let ours = attempt.to_string();
        let manifest = ObjectDigest::from_bytes(*record.manifest.as_bytes());
        let waits = |why: &str| EngineError::Unsupported {
            what: format!("the release of import {attempt} now: {why}"),
            location: snafu::location!(),
        };
        // An encoder that runs may stand on what the import linked, and names it at its end.
        let store = crate::entry::maintenance::publication_store(&self.settings)?;
        let activity = store.reclaiming().map_err(|error| {
            Self::subsystem(
                "publication store",
                "take the store's activity lock",
                BoxError::new(error),
            )
        })?;
        let Some(_activity) = activity else {
            return Err(waits("an encoder holds the publication store"));
        };
        let kept = match self.gather_owners(Except::Import {
            attempt: &ours,
            manifest,
        })? {
            Gathered::Owners(owners) => owners,
            Gathered::Waits(wait) => return Err(waits(&wait.why)),
        };
        let rows = self.custody_rows()?;
        let others: Vec<OtherImport> = match dir.parent() {
            Some(attempts) => rows
                .iter()
                .filter(|row| {
                    row.attempt_id != ours
                        && matches!(
                            CustodyPhase::parse(&row.phase),
                            Some(CustodyPhase::Importing | CustodyPhase::Held)
                        )
                })
                .map(|row| OtherImport {
                    attempt: row.attempt_id.clone(),
                    dir: attempts.join(&row.attempt_id),
                })
                .collect(),
            None => Vec::new(),
        };
        let published = self.installed_dir();
        let served: Vec<PathBuf> = std::iter::once(self.publication_dir().join(OBJECTS_DIR))
            .chain(self.settings.hydration_dirs.iter().cloned())
            .collect();
        let taken = take_linked(&published, dir, &record.linked, &kept, &others, &served);
        self.pass_linked(&rows, &taken.passed)?;
        if !taken.removed.is_empty() {
            tracing::info!(
                %attempt,
                artifact = %record.artifact,
                removed = taken.removed.len(),
                gone = taken.gone.len(),
                "an import's files left the publication store"
            );
        }
        if !taken.gone.is_empty() {
            crate::entry::held::drop_kept(
                &crate::entry::held::imports_dir(&self.settings.data_dir)
                    .join(format!("{manifest}.entry")),
                &taken.gone,
            );
            self.held.forget_deleted(taken.gone);
        }
        Ok(())
    }

    /// Every custody row not released.
    pub(crate) fn custody_rows(&self) -> Result<Vec<CustodyRow>> {
        let mut rows = Vec::new();
        let mut after = String::new();
        loop {
            let page = self
                .store
                .node()
                .read(|view| view.custody_page(&after, CUSTODY_PAGE))
                .context(StoreSnafu)?;
            let full = page.len() == CUSTODY_PAGE;
            if let Some(last) = page.last() {
                after.clone_from(&last.attempt_id);
            }
            rows.extend(page);
            if !full {
                return Ok(rows);
            }
        }
    }

    /// Adds each of `passed` (an attempt, a path) to that attempt's linked paths, its row
    /// otherwise as it stands.
    fn pass_linked(&self, rows: &[CustodyRow], passed: &[(String, String)]) -> Result<()> {
        if passed.is_empty() {
            return Ok(());
        }
        let mut updated = Vec::new();
        for row in rows {
            let names: Vec<&String> = passed
                .iter()
                .filter(|(attempt, _)| *attempt == row.attempt_id)
                .map(|(_, name)| name)
                .collect();
            if names.is_empty() {
                continue;
            }
            let mut record: CustodyRecord = row.body.decode(TABLE).context(StoreSnafu)?;
            for name in names {
                if !record.linked.contains(name) {
                    record.linked.push(name.clone());
                }
            }
            updated.push(CustodyRow {
                body: BodyCodec::json(TABLE, &record).context(StoreSnafu)?,
                ..row.clone()
            });
        }
        self.store
            .node()
            .write(WriterUse::Handoffs, |txn| {
                for row in &updated {
                    txn.put_custody(row)?;
                }
                Ok(())
            })
            .context(StoreSnafu)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Whether an import of this incarnation holds the closure `manifest` of `artifact` whose
    /// root is `root`, and keeps it for at least half of [`UNADOPTED`] more: a hold of it needs
    /// no import. An older one is imported again, which links what the node holds.
    pub fn holds_import(
        &self,
        artifact: &ArtifactId,
        manifest: &ContentDigest,
        root: &ObjectDigest,
    ) -> Result<bool> {
        let core = &self.core;
        let holder = core.import_holder();
        let now = core.now_ms();
        let young = i64::try_from((UNADOPTED / 2).as_millis()).unwrap_or(i64::MAX);
        for row in core.custody_rows()? {
            if CustodyPhase::parse(&row.phase) != Some(CustodyPhase::Held)
                || now.saturating_sub(row.updated_at_ms) > young
            {
                continue;
            }
            let record: CustodyRecord = row.body.decode(TABLE).context(StoreSnafu)?;
            if record.artifact == *artifact
                && record.manifest == *manifest
                && record.root == *root
                && record.holder == holder
            {
                return Ok(core
                    .installed_dir()
                    .join(ROOTS_DIR)
                    .join(root.to_string())
                    .is_file());
            }
        }
        Ok(false)
    }

    /// One reconciliation of the custody rows this incarnation holds, as the lifecycle sweep
    /// runs it.
    pub fn reconcile_custody(&self) -> CustodyReport {
        let core = &self.core;
        let mut report = CustodyReport::default();
        let holder = core.import_holder();
        let now = core.now_ms();
        let older = |row: &CustodyRow, bound: Duration| {
            now.saturating_sub(row.updated_at_ms)
                > i64::try_from(bound.as_millis()).unwrap_or(i64::MAX)
        };
        let adopted = |artifact: &ArtifactId| {
            core.store
                .node()
                .read(|view| view.artifact(artifact))
                .is_ok_and(|row| row.is_some())
        };
        let rows = match core.custody_rows() {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the custody rows were not read");
                return report;
            }
        };
        for row in rows {
            let Ok(record) = row.body.decode::<CustodyRecord>(TABLE) else {
                tracing::warn!(attempt = %row.attempt_id, "a custody record does not decode");
                continue;
            };
            if record.holder != holder {
                continue;
            }
            let Ok(attempt) = OperationId::parse(&row.attempt_id) else {
                continue;
            };
            let owner = Settlement::Adopted {
                owner: record.artifact,
            };
            let settlement = match CustodyPhase::parse(&row.phase) {
                Some(CustodyPhase::Importing | CustodyPhase::Cancelling)
                    if older(&row, STALE_IMPORT) =>
                {
                    if !core.cancel_import(attempt, &record.holder) {
                        report.failed += 1;
                        continue;
                    }
                    report.cancelled += 1;
                    if adopted(&record.artifact) {
                        owner
                    } else {
                        Settlement::Abandoned
                    }
                }
                Some(CustodyPhase::Held) if adopted(&record.artifact) => owner,
                Some(CustodyPhase::Held) if older(&row, UNADOPTED) => Settlement::Deleted,
                Some(CustodyPhase::Releasing) => record.settlement.unwrap_or(Settlement::Abandoned),
                _ => continue,
            };
            match core.release_custody(attempt, record, settlement) {
                Ok(()) => match settlement {
                    Settlement::Abandoned => report.abandoned += 1,
                    Settlement::Deleted => report.deleted += 1,
                    Settlement::Adopted { .. } => report.adopted += 1,
                },
                Err(error) => {
                    tracing::warn!(%attempt, %error, "a custody release failed: the next sweep tries again");
                    report.failed += 1;
                }
            }
        }
        report.dropped = self.drop_released_custody(now);
        report
    }

    /// Drops the released rows past `lifecycle.terminal_retention_secs` at `now`, with what is
    /// left of their attempts.
    fn drop_released_custody(&self, now: i64) -> usize {
        let core = &self.core;
        let cutoff = now.saturating_sub(
            i64::try_from(core.settings.terminal_retention.as_millis()).unwrap_or(i64::MAX),
        );
        let rows = match core
            .store
            .node()
            .read(|view| view.custody_released_before(cutoff, CUSTODY_PAGE))
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the released custody rows were not read");
                return 0;
            }
        };
        if rows.is_empty() {
            return 0;
        }
        if let Some(root) = &core.settings.peer_imports {
            for row in &rows {
                let dir = root.join("attempts").join(&row.attempt_id);
                if let Err(error) = std::fs::remove_dir_all(&dir)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::warn!(dir = %dir.display(), %error, "a released import's attempt stays");
                }
            }
        }
        match core.store.node().write(WriterUse::Handoffs, |txn| {
            let mut dropped = 0;
            for row in &rows {
                if txn.delete_custody(&row.attempt_id)? {
                    dropped += 1;
                }
            }
            Ok(dropped)
        }) {
            Ok(dropped) => dropped,
            Err(error) => {
                tracing::warn!(%error, "the released custody rows were not dropped");
                0
            }
        }
    }
}

#[cfg(test)]
#[path = "custody.test.rs"]
mod tests;
