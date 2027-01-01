//! The relief of a filesystem the disk guard could not bring down. The kept copies of committed
//! archives go first on each filesystem above `evict_above`. Then, on each filesystem whose own
//! reading is above `high_above`, what paused sandboxes hold there is freed toward `evict_to`,
//! coldest pause first: their delayed archives are brought forward, and then, on a managed node
//! only, frozen stock and pauses that archive nowhere are deleted. A standalone node deletes
//! nothing.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;
use ahash::{AHashMap, AHashSet};
use snafu::ResultExt;

use crate::engine::{Core, Engine, StockClaim};
use crate::entry::archive::{ArchiveStanding, archive_standings, bring_forward};
use crate::entry::delete::{drop_checkpoint, publication_owed};
use crate::entry::end_run;
use crate::entry::publish::JobPhase;
use crate::entry::warm::is_frozen_stock;
use crate::error::{Result, StoreSnafu};
use crate::flat::{DiskReading, DiskWatermarks, eviction_need};
use crate::metrics::{EvictedLabel, METRICS};

/// The delayed archives one pass brings forward.
pub(crate) const ARCHIVES_FORWARD_PER_PASS: usize = 16;
/// The pauses one pass deletes.
pub(crate) const DELETIONS_PER_PASS: usize = 4;
/// The end reason of a sandbox the relief deleted.
pub(crate) const DISK_PRESSURE: &str = "disk_pressure";
/// The archive target of a pause that archives nowhere.
const NO_ARCHIVE: &str = "none";
/// The kept copies one pass looks at.
const KEPT_PER_PASS: usize = 64;
/// The millionths of a whole.
const PPM: u64 = 1_000_000;

/// What one pass of the relief did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReliefReport {
    /// Filesystems measured, each once.
    pub measured: usize,
    /// Filesystems above `high_above` once the kept copies went.
    pub short: usize,
    /// Kept copies of committed archives evicted.
    pub kept_evicted: usize,
    /// Their bytes.
    pub kept_evicted_bytes: u64,
    /// Delayed archives brought forward.
    pub archived_early: usize,
    /// Frozen stock deleted.
    pub stock_deleted: usize,
    /// Pauses deleted, frozen stock included.
    pub paused_deleted: usize,
    /// Their bytes.
    pub paused_deleted_bytes: u64,
}

/// How a paused sandbox may give up what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Its archive waits out its tenant's delay: it may be brought forward.
    Delayed,
    /// Its archive is under way: what it holds is covered.
    UnderWay,
    /// Frozen warm stock, which no caller owns and no other row names: deleted on a managed
    /// node, before any tenant's pause.
    FrozenStock,
    /// A pause that archives nowhere, that no other row names and whose publication owes no
    /// work: deleted on a managed node.
    Deletable,
    /// Anything else: kept.
    Kept,
}

/// A paused sandbox as the relief judges it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pause {
    pub sandbox: SandboxId,
    /// The checkpoint it stands on: a deletion takes only this one.
    pub artifact: ArtifactId,
    /// When its row last changed: the coldest goes first.
    pub updated_at_ms: i64,
    /// The bytes its checkpoint holds on each short filesystem, by device.
    pub bytes: BTreeMap<u64, u64>,
    pub standing: Standing,
}

/// What one pass does to the pauses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The pauses whose archives are brought forward.
    pub forward: Vec<SandboxId>,
    /// The pauses deleted, in order.
    pub delete: Vec<SandboxId>,
}

/// Whether `pause` holds bytes on a filesystem `short` still needs bytes of.
fn on_short(pause: &Pause, short: &BTreeMap<u64, u64>) -> bool {
    pause
        .bytes
        .iter()
        .any(|(device, bytes)| *bytes > 0 && short.get(device).is_some_and(|need| *need > 0))
}

/// Counts what `pause` holds against what `short` needs.
fn cover(pause: &Pause, short: &mut BTreeMap<u64, u64>) {
    for (device, bytes) in &pause.bytes {
        if let Some(need) = short.get_mut(device) {
            *need = need.saturating_sub(*bytes);
        }
    }
}

/// Plans one pass over `pauses` toward `short`, the bytes each short filesystem (by device)
/// must give up. Coldest pause first, a pause none of whose files is on a still-short filesystem
/// is left. First every archive under way covers what its pause holds, and each delayed one is
/// brought forward, at most [`ARCHIVES_FORWARD_PER_PASS`]; then, on a `managed` node only and at
/// most [`DELETIONS_PER_PASS`], frozen stock is deleted and then the deletable pauses. A
/// standalone node deletes nothing.
pub(crate) fn plan(mut short: BTreeMap<u64, u64>, pauses: &[Pause], managed: bool) -> Plan {
    let mut order: Vec<&Pause> = pauses.iter().collect();
    order.sort_by_key(|pause| (pause.updated_at_ms, pause.sandbox));
    let mut plan = Plan::default();
    for pause in &order {
        if !on_short(pause, &short) {
            continue;
        }
        match pause.standing {
            Standing::UnderWay => cover(pause, &mut short),
            Standing::Delayed if plan.forward.len() < ARCHIVES_FORWARD_PER_PASS => {
                plan.forward.push(pause.sandbox);
                cover(pause, &mut short);
            }
            _ => {}
        }
    }
    let stock = order
        .iter()
        .filter(|pause| managed && pause.standing == Standing::FrozenStock);
    let tenants = order
        .iter()
        .filter(|pause| managed && pause.standing == Standing::Deletable);
    for pause in stock.chain(tenants) {
        if plan.delete.len() >= DELETIONS_PER_PASS {
            break;
        }
        if !on_short(pause, &short) {
            continue;
        }
        plan.delete.push(pause.sandbox);
        cover(pause, &mut short);
    }
    plan
}

/// The bytes the checkpoint in `directory` and its `hold` (the sealed deltas only it holds)
/// hold, by device: the allocated bytes of their files with one link. A file another name links
/// is freed by neither.
pub(crate) fn checkpoint_bytes(directory: &Path, hold: Option<&Path>) -> BTreeMap<u64, u64> {
    let mut bytes = BTreeMap::new();
    for path in std::iter::once(directory).chain(hold) {
        add_files(path, &mut bytes);
    }
    bytes
}

/// What [`checkpoint_bytes`] counts, on the filesystems `wanted` still needs bytes of (by
/// device) alone: the checkpoint's directory and its hold are each walked only where
/// `device_of` puts it on one of them, so a pause elsewhere costs one look, not a walk.
pub(crate) fn holdings(
    directory: &Path,
    hold: Option<&Path>,
    wanted: &BTreeMap<u64, u64>,
    device_of: impl Fn(&Path) -> Option<u64>,
) -> BTreeMap<u64, u64> {
    let mut bytes = BTreeMap::new();
    for path in std::iter::once(directory).chain(hold) {
        let needed =
            device_of(path).is_some_and(|device| wanted.get(&device).is_some_and(|need| *need > 0));
        if needed {
            add_files(path, &mut bytes);
        }
    }
    bytes
}

/// Adds what the store of disk versions in `store` holds, by device: the allocated bytes of
/// each of its files once. A version links the files that its sandbox's chain and hold link, so
/// a file of two links is the store's and theirs, and both go with the sandbox; a file of more
/// links is also another sandbox's, and is freed by neither.
pub(crate) fn add_store(store: &Path, bytes: &mut BTreeMap<u64, u64>) {
    let mut seen = AHashSet::new();
    add_store_files(store, &mut seen, bytes);
}

fn add_store_files(path: &Path, seen: &mut AHashSet<(u64, u64)>, bytes: &mut BTreeMap<u64, u64>) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            add_store_files(&entry.path(), seen, bytes);
        }
    } else if meta.is_file() && meta.nlink() <= 2 && seen.insert((meta.dev(), meta.ino())) {
        let held = bytes.entry(meta.dev()).or_default();
        *held = held.saturating_add(meta.blocks().saturating_mul(512));
    }
}

/// The device of the filesystem holding `path`.
fn device_of(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.dev())
}

fn add_files(path: &Path, bytes: &mut BTreeMap<u64, u64>) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            add_files(&entry.path(), bytes);
        }
    } else if meta.is_file() && meta.nlink() == 1 {
        let held = bytes.entry(meta.dev()).or_default();
        *held = held.saturating_add(meta.blocks().saturating_mul(512));
    }
}

/// The hold of the sealed deltas of the checkpoint in `directory`, in the delta root that
/// holds it, where one does.
fn hold_of<D: Driver + 'static>(core: &Core<D>, directory: &Path) -> Option<PathBuf> {
    let name = directory.file_name()?.to_str()?;
    core.shards
        .of_hold(name)
        .map(|root| root.holds().join(name))
}

/// How many live rows name each checkpoint, as the one they stand on or started from: a row
/// naming one both ways counts once.
fn names(rows: &[Arc<SandboxEntry>]) -> AHashMap<ArtifactId, usize> {
    let mut names: AHashMap<ArtifactId, usize> = AHashMap::with_capacity(rows.len());
    for row in rows {
        let stands = row.record.checkpoint();
        let started = row
            .record
            .start
            .checkpoint
            .as_ref()
            .filter(|started| Some(*started) != stands);
        for artifact in stands.into_iter().chain(started) {
            *names.entry(*artifact).or_default() += 1;
        }
    }
    names
}

/// Whether a live row other than `sandbox`'s names `artifact`: as the checkpoint it stands on
/// or the one it started from.
fn named_by_another(sandbox: SandboxId, artifact: &ArtifactId, rows: &[Arc<SandboxEntry>]) -> bool {
    rows.iter().any(|other| {
        other.sandbox_id != sandbox
            && (other.record.checkpoint() == Some(artifact)
                || other.record.start.checkpoint.as_ref() == Some(artifact))
    })
}

/// Whether the paused `entry` is a tenant's pause that archives nowhere: not stock, not taken,
/// and its archive target an explicit `none`. A row whose archive target is unset is never
/// deleted.
fn archives_nothing(entry: &SandboxEntry) -> bool {
    entry.state == NodeState::Paused
        && entry.take_operation_id.is_none()
        && entry.record.warm.is_none()
        && entry.record.archive_target.as_deref() == Some(NO_ARCHIVE)
}

/// The checkpoints whose publication still owes work, read at once.
fn owed_publications<D: Driver + 'static>(core: &Core<D>) -> Result<AHashSet<ArtifactId>> {
    core.store
        .node()
        .read(|view| {
            let mut owed = AHashSet::new();
            for phase in JobPhase::OWED {
                for row in view.publication_intents_in(phase.as_str())? {
                    owed.insert(row.artifact_id);
                }
            }
            Ok(owed)
        })
        .context(StoreSnafu)
}

/// The bytes a filesystem read as `reading` is over `to_ppm` of its size.
fn over(reading: DiskReading, to_ppm: u64) -> u64 {
    let target = u128::from(reading.size) * u128::from(to_ppm) / u128::from(PPM);
    u64::try_from(u128::from(reading.used()).saturating_sub(target)).unwrap_or(u64::MAX)
}

/// One filesystem of the checkpoints or of a delta root, measured once.
#[derive(Clone, Copy, Debug)]
struct Filesystem {
    device: u64,
    reading: DiskReading,
}

/// Measures each filesystem of the checkpoints (`snapshots/`) and of a delta root (`deltas/`)
/// of every data directory once, by its device.
fn measure<D: Driver + 'static>(core: &Core<D>) -> Vec<Filesystem> {
    let mut filesystems: Vec<Filesystem> = Vec::new();
    for data_dir in core.settings.shard_dirs() {
        for dir in [data_dir.join("snapshots"), data_dir.join("deltas")] {
            let Ok(meta) = std::fs::metadata(&dir) else {
                continue;
            };
            if filesystems.iter().any(|known| known.device == meta.dev()) {
                continue;
            }
            if let Some(reading) = core.disk.measure(&dir) {
                filesystems.push(Filesystem {
                    device: meta.dev(),
                    reading,
                });
            }
        }
    }
    filesystems
}

/// What the pass reads once to judge every pause.
struct Judged {
    rows: Vec<Arc<SandboxEntry>>,
    archives: AHashMap<SandboxId, ArchiveStanding>,
    names: AHashMap<ArtifactId, usize>,
    owed: AHashSet<ArtifactId>,
}

/// What the node may still write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FreeDisk {
    /// The bytes on the data directory that has the most: a sandbox takes any one of them.
    pub sandbox_bytes: u64,
    /// The bytes where the node lays checkpoints and artifacts out, on its first data directory.
    pub artifact_bytes: u64,
}

impl<D: Driver + 'static> Engine<D> {
    /// The disk the node has free; none where its disks are not measured.
    pub fn free_disk(&self) -> Option<FreeDisk> {
        let core = &self.core;
        let mut free = core
            .settings
            .shard_dirs()
            .into_iter()
            .map(|dir| core.disk.measure(&dir).map(|reading| reading.available));
        let artifact_bytes = free.next()??;
        Some(FreeDisk {
            sandbox_bytes: free.flatten().fold(artifact_bytes, u64::max),
            artifact_bytes,
        })
    }

    /// One pass of the disk's relief, after the disk guard and before the disk's pressure is
    /// read: on each filesystem above `evict_above` the kept copies of committed archives go,
    /// oldest first; then on each filesystem whose own reading, less what they freed, is above
    /// `high_above`, the pauses give up what they hold there by [`plan`].
    pub fn relieve_disk(&self) -> ReliefReport {
        let core = &self.core;
        let mut report = ReliefReport::default();
        if core.check_alive().is_err() || core.gate.in_inventory() {
            return report;
        }
        let marks = core.settings.disk_watermarks;
        let filesystems = measure(core);
        report.measured = filesystems.len();
        let freed = self.evict_kept_copies(&filesystems, marks, &mut report);
        let high = core.settings.disk_pressure_ppm.0;
        let short: BTreeMap<u64, u64> = filesystems
            .iter()
            .filter_map(|filesystem| {
                let freed = freed.get(&filesystem.device).copied().unwrap_or(0);
                let reading = DiskReading {
                    size: filesystem.reading.size,
                    available: filesystem
                        .reading
                        .available
                        .saturating_add(freed)
                        .min(filesystem.reading.size),
                };
                (reading.used_ppm() > high)
                    .then(|| (filesystem.device, over(reading, marks.evict_to_ppm)))
            })
            .collect();
        report.short = short.len();
        if short.is_empty() {
            return report;
        }
        let now = core.now_ms();
        let pauses = self.pauses(now, &short);
        let plan = plan(short, &pauses, core.settings.managed);
        for sandbox in &plan.forward {
            match bring_forward(core, sandbox, now) {
                Ok(true) => report.archived_early += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "an archive was not brought forward");
                }
            }
        }
        for sandbox in &plan.delete {
            let Some(pause) = pauses.iter().find(|pause| pause.sandbox == *sandbox) else {
                continue;
            };
            let frozen = pause.standing == Standing::FrozenStock;
            match self.delete_paused(pause.sandbox, pause.artifact, frozen) {
                Ok(Some(bytes)) => {
                    report.paused_deleted += 1;
                    report.stock_deleted += usize::from(frozen);
                    report.paused_deleted_bytes = report.paused_deleted_bytes.saturating_add(bytes);
                    tracing::warn!(%sandbox, artifact = %pause.artifact, bytes, stock = frozen,
                        "a pause was deleted under disk pressure; the sandbox ended");
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a pause was not deleted under disk pressure");
                }
            }
        }
        let metrics = &METRICS;
        metrics
            .disk_archived_early_total
            .add(u64::try_from(report.archived_early).unwrap_or(u64::MAX));
        metrics
            .disk_paused_deleted_total
            .add(u64::try_from(report.paused_deleted).unwrap_or(u64::MAX));
        metrics
            .disk_paused_deleted_bytes_total
            .add(report.paused_deleted_bytes);
        report
    }

    /// Evicts the kept copies of committed archives, oldest first, on each filesystem above
    /// `evict_above` by what it is over `evict_to`: answers the bytes freed, by device. An
    /// archive brought forward would otherwise commit into a kept copy holding its bytes. A
    /// copy an unarchive may be restoring from is passed over.
    fn evict_kept_copies(
        &self,
        filesystems: &[Filesystem],
        marks: DiskWatermarks,
        report: &mut ReliefReport,
    ) -> BTreeMap<u64, u64> {
        let core = &self.core;
        let mut freed = BTreeMap::new();
        let mut need: BTreeMap<u64, u64> = filesystems
            .iter()
            .filter_map(|filesystem| {
                eviction_need(filesystem.reading, marks).map(|need| (filesystem.device, need))
            })
            .collect();
        if need.values().all(|need| *need == 0) {
            return freed;
        }
        let kept = match core
            .store
            .node()
            .read(|view| view.kept_copies_before(i64::MAX, KEPT_PER_PASS))
        {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%error, "the kept copies do not read");
                return freed;
            }
        };
        for copy in kept {
            if need.values().all(|need| *need == 0) {
                break;
            }
            let Ok(record) = crate::entry::create::load_checkpoint(core, &copy.artifact_id) else {
                continue;
            };
            let directory = PathBuf::from(&record.directory);
            let hold = hold_of(core, &directory);
            let bytes = holdings(&directory, hold.as_deref(), &need, device_of);
            if bytes.values().all(|bytes| *bytes == 0) || !self.remove_kept_copy(&copy) {
                continue;
            }
            report.kept_evicted += 1;
            for (device, bytes) in bytes {
                if let Some(need) = need.get_mut(&device) {
                    *need = need.saturating_sub(bytes);
                }
                let total = freed.entry(device).or_insert(0u64);
                *total = total.saturating_add(bytes);
                report.kept_evicted_bytes = report.kept_evicted_bytes.saturating_add(bytes);
            }
            tracing::info!(artifact = %copy.artifact_id, "a kept copy was evicted under disk pressure");
        }
        if report.kept_evicted_bytes > 0 {
            METRICS
                .disk_evicted_bytes_total
                .with(EvictedLabel::KeptCopies)
                .add(report.kept_evicted_bytes);
        }
        freed
    }

    /// Every paused sandbox standing on a checkpoint, as the relief judges it at `now`, with
    /// the bytes it holds on the filesystems of `short`. The archives, the rows naming each
    /// checkpoint and the owed publications are read once for the pass; a pause that is kept
    /// is not walked.
    fn pauses(&self, now: i64, short: &BTreeMap<u64, u64>) -> Vec<Pause> {
        let core = &self.core;
        let rows = core.store.live_rows();
        let read = archive_standings(core, now)
            .and_then(|archives| owed_publications(core).map(|owed| (archives, owed)));
        let (archives, owed) = match read {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(%error, "the pauses' archives and publications do not read");
                return Vec::new();
            }
        };
        let judged = Judged {
            names: names(&rows),
            rows,
            archives,
            owed,
        };
        judged
            .rows
            .iter()
            .filter(|entry| matches!(entry.state, NodeState::Paused | NodeState::Archiving))
            .filter_map(|entry| {
                let snapshot = entry.record.snapshot.as_ref()?;
                let standing = self.standing(entry, &judged);
                let bytes = if standing == Standing::Kept {
                    BTreeMap::new()
                } else {
                    let directory = Path::new(&snapshot.directory);
                    let hold = hold_of(core, directory);
                    let mut bytes = holdings(directory, hold.as_deref(), short, device_of);
                    // Its disk versions end with it: they weigh what they hold.
                    if let Some(store) = self.store_dir(entry.sandbox_id) {
                        let wanted = device_of(&store)
                            .is_some_and(|device| short.get(&device).is_some_and(|n| *n > 0));
                        if wanted {
                            add_store(&store, &mut bytes);
                        }
                    }
                    bytes
                };
                Some(Pause {
                    sandbox: entry.sandbox_id,
                    artifact: snapshot.artifact_id,
                    updated_at_ms: entry.updated_at_ms,
                    bytes,
                    standing,
                })
            })
            .collect()
    }

    /// How the paused `entry` may give up what it holds, as the pass `judged` it.
    fn standing(&self, entry: &SandboxEntry, judged: &Judged) -> Standing {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let Some(artifact) = entry.record.checkpoint() else {
            return Standing::Kept;
        };
        // The row itself names its checkpoint once.
        let named_elsewhere = judged.names.get(artifact).is_some_and(|names| *names > 1);
        if is_frozen_stock(entry) {
            return if core.stock.held_for(&sandbox).is_none() && !named_elsewhere {
                Standing::FrozenStock
            } else {
                Standing::Kept
            };
        }
        match judged.archives.get(&sandbox) {
            Some(ArchiveStanding::Delayed) => return Standing::Delayed,
            Some(ArchiveStanding::UnderWay) => return Standing::UnderWay,
            None => {}
        }
        if archives_nothing(entry) && !named_elsewhere && !judged.owed.contains(artifact) {
            Standing::Deletable
        } else {
            Standing::Kept
        }
    }

    /// Deletes the paused `sandbox` the plan chose, standing on `artifact`, frozen stock where
    /// `frozen`: its run ends `disk_pressure`, and then its checkpoint's export and record go,
    /// then its files and hold. Answers the bytes freed; none where it was passed over (an
    /// attempt or another call holds it, or it no longer qualifies). Stock is claimed in the
    /// warm index first, as a warm kill claims it, and given back unless it was deleted.
    fn delete_paused(
        &self,
        sandbox: SandboxId,
        artifact: ArtifactId,
        frozen: bool,
    ) -> Result<Option<u64>> {
        let core = &self.core;
        if core.attempts.running(&sandbox) || core.gate.state(&sandbox).is_some() {
            return Ok(None);
        }
        let claimed = if frozen {
            if core.stock.held_for(&sandbox).is_some() {
                return Ok(None);
            }
            match core.stock.claim(&sandbox, StockClaim::Kill) {
                Ok(()) => true,
                Err(None) => false,
                Err(Some(_)) => return Ok(None),
            }
        } else {
            false
        };
        let deleted = self.delete_claimed(sandbox, artifact, frozen);
        if claimed && !matches!(deleted, Ok(Some(_))) {
            core.stock.unclaim(&sandbox);
        }
        deleted
    }

    fn delete_claimed(
        &self,
        sandbox: SandboxId,
        artifact: ArtifactId,
        frozen: bool,
    ) -> Result<Option<u64>> {
        let core = &self.core;
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return Ok(None);
        };
        // Read again under the lock: a resume, a kill, a take or an archive may have moved it
        // since the pass listed it.
        let Some(entry) = core.row(&sandbox) else {
            return Ok(None);
        };
        let Some(snapshot) = entry.record.snapshot.clone() else {
            return Ok(None);
        };
        let qualifies = core.settings.managed
            && if frozen {
                is_frozen_stock(&entry)
            } else {
                archives_nothing(&entry)
            };
        if entry.state != NodeState::Paused || snapshot.artifact_id != artifact || !qualifies {
            return Ok(None);
        }
        let archived = core
            .store
            .node()
            .read(|view| view.archive(&sandbox))
            .context(StoreSnafu)?
            .is_some();
        if archived
            || named_by_another(sandbox, &artifact, &core.store.live_rows())
            || publication_owed(core, &artifact)?
        {
            return Ok(None);
        }
        let directory = PathBuf::from(&snapshot.directory);
        let hold = hold_of(core, &directory);
        let mut held = checkpoint_bytes(&directory, hold.as_deref());
        let store = self.store_dir(sandbox);
        if let Some(store) = &store {
            add_store(store, &mut held);
        }
        let bytes = held
            .values()
            .fold(0u64, |sum, bytes| sum.saturating_add(*bytes));
        if let Err(error) = core.publication.stop(sandbox) {
            tracing::debug!(%sandbox, %error, "a publication of a relieved sandbox did not stop");
        }
        end_run(
            core,
            &entry,
            &OperationId::new_create(),
            None,
            Some(DISK_PRESSURE),
            false,
        )?;
        // A pause's encode ends with the paused state: a later encode writes nothing.
        crate::entry::encode::end_pause_encode(core, sandbox);
        // Its disk versions go now and not at the sweep, as its checkpoint does.
        if store.is_some() {
            let staged = self.stage_store_end(sandbox);
            crate::versions::unlink(staged);
        }
        // The checkpoint goes now, not at a release, so the next reading sees its bytes gone.
        // Its record goes first: files a failure leaves are the sweep's.
        let freed = match drop_checkpoint(core, artifact) {
            Ok(_) if !directory.exists() => bytes,
            Ok(_) => 0,
            Err(error) => {
                tracing::warn!(%sandbox, %artifact, %error,
                    "a relieved checkpoint was not dropped");
                0
            }
        };
        Ok(Some(freed))
    }
}

#[cfg(test)]
#[path = "relief.test.rs"]
mod tests;
