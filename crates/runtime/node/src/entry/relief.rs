//! The relief of a filesystem the disk guard could not bring down. The kept copies of committed
//! archives go first on each filesystem above `evict_above`. Then, on each filesystem whose own
//! reading is above `high_above`, what paused sandboxes hold there is freed toward `evict_to`,
//! coldest pause first: their delayed archives are brought forward, and then frozen stock and,
//! on a managed node, pauses that archive nowhere are deleted.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_node_store::{NodeState, SandboxEntry};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine, StockClaim};
use crate::entry::archive::{ArchiveStanding, archive_standing, bring_forward};
use crate::entry::delete::{drop_checkpoint, publication_owed};
use crate::entry::end_run;
use crate::entry::warm::is_frozen_stock;
use crate::error::Result;
use crate::flat::{DiskReading, DiskWatermarks, eviction_need};
use crate::metrics::METRICS;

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
    /// Frozen warm stock, which no caller owns: deleted on any node.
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
    /// When its row last changed: the coldest goes first.
    pub updated_at_ms: i64,
    /// The bytes its checkpoint holds on each filesystem, by device.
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
/// brought forward, at most [`ARCHIVES_FORWARD_PER_PASS`]; then, at most [`DELETIONS_PER_PASS`],
/// frozen stock is deleted, and, on a `managed` node only, the deletable pauses.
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
        .filter(|pause| pause.standing == Standing::FrozenStock);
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

/// The bytes the checkpoint in `directory` holds, by device: the allocated bytes of its files
/// with one link, and of its hold's (`deltas/holds/<name>` of its data directory) with one link.
/// A file another name links is freed by neither.
pub(crate) fn checkpoint_bytes(directory: &Path) -> BTreeMap<u64, u64> {
    let mut bytes = BTreeMap::new();
    add_files(directory, &mut bytes);
    if let (Some(name), Some(data_dir)) = (
        directory.file_name(),
        directory.parent().and_then(Path::parent),
    ) {
        add_files(
            &data_dir.join("deltas").join("holds").join(name),
            &mut bytes,
        );
    }
    bytes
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

impl<D: Driver + 'static> Engine<D> {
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
        let pauses = self.pauses(now);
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
            match self.delete_paused(*sandbox) {
                Ok(Some((bytes, stock))) => {
                    report.paused_deleted += 1;
                    report.stock_deleted += usize::from(stock);
                    report.paused_deleted_bytes = report.paused_deleted_bytes.saturating_add(bytes);
                    tracing::warn!(%sandbox, bytes, stock, "a pause was deleted under disk pressure");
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
    /// archive brought forward would otherwise commit into a kept copy holding its bytes.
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
            let bytes = checkpoint_bytes(Path::new(&record.directory));
            let wanted = bytes.iter().any(|(device, bytes)| {
                *bytes > 0 && need.get(device).is_some_and(|need| *need > 0)
            });
            if !wanted || !self.remove_kept_copy(copy.artifact_id) {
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
        }
        if report.kept_evicted_bytes > 0 {
            METRICS
                .disk_evicted_bytes_total
                .add(report.kept_evicted_bytes);
        }
        freed
    }

    /// Every paused sandbox standing on a checkpoint, as the relief judges it at `now`.
    fn pauses(&self, now: i64) -> Vec<Pause> {
        let core = &self.core;
        let rows = core.store.live_rows();
        rows.iter()
            .filter(|entry| matches!(entry.state, NodeState::Paused | NodeState::Archiving))
            .filter_map(|entry| {
                let snapshot = entry.record.snapshot.as_ref()?;
                let standing = self.standing(entry, &rows, now);
                Some(Pause {
                    sandbox: entry.sandbox_id,
                    updated_at_ms: entry.updated_at_ms,
                    bytes: checkpoint_bytes(Path::new(&snapshot.directory)),
                    standing,
                })
            })
            .collect()
    }

    /// How the paused `entry` may give up what it holds, among the live `rows`.
    fn standing(&self, entry: &SandboxEntry, rows: &[Arc<SandboxEntry>], now: i64) -> Standing {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        if is_frozen_stock(entry) {
            return if core.stock.held_for(&sandbox).is_none() {
                Standing::FrozenStock
            } else {
                Standing::Kept
            };
        }
        match archive_standing(core, &sandbox, now) {
            Ok(Some(ArchiveStanding::Delayed)) => return Standing::Delayed,
            Ok(Some(ArchiveStanding::UnderWay)) => return Standing::UnderWay,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a pause's archive does not read");
                return Standing::Kept;
            }
        }
        if self.deletable(entry, rows) {
            Standing::Deletable
        } else {
            Standing::Kept
        }
    }

    /// Whether the paused `entry`, which has no archive row, may be deleted: a pause, not
    /// stock, whose archive target is an explicit `none`, whose checkpoint no other of the live
    /// `rows` names (as the one it stands on or started from) and whose publication owes no
    /// work. A row whose archive target is unset is never deleted.
    fn deletable(&self, entry: &SandboxEntry, rows: &[Arc<SandboxEntry>]) -> bool {
        let Some(artifact) = entry.record.checkpoint() else {
            return false;
        };
        entry.state == NodeState::Paused
            && entry.take_operation_id.is_none()
            && entry.record.warm.is_none()
            && entry.record.archive_target.as_deref() == Some(NO_ARCHIVE)
            && !named_by_another(entry.sandbox_id, artifact, rows)
            && publication_owed(&self.core, artifact).is_ok_and(|owed| !owed)
    }

    /// Deletes the paused `sandbox` the plan chose, judged again under its lock: its run ends
    /// `disk_pressure`, and then its checkpoint's export, record, files and hold go at once.
    /// Answers the bytes freed and whether it was frozen stock; none where it was passed over
    /// (another call holds it, or it no longer qualifies).
    fn delete_paused(&self, sandbox: SandboxId) -> Result<Option<(u64, bool)>> {
        let core = &self.core;
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return Ok(None);
        };
        let Some(entry) = core.row(&sandbox) else {
            return Ok(None);
        };
        let Some(snapshot) = entry.record.snapshot.clone() else {
            return Ok(None);
        };
        let stock = is_frozen_stock(&entry);
        if stock {
            if core.stock.held_for(&sandbox).is_some()
                || core.stock.claim(&sandbox, StockClaim::Kill).is_err()
            {
                return Ok(None);
            }
        } else if !core.settings.managed
            || archive_standing(core, &sandbox, core.now_ms())?.is_some()
            || !self.deletable(&entry, &core.store.live_rows())
        {
            return Ok(None);
        }
        let bytes = checkpoint_bytes(Path::new(&snapshot.directory))
            .values()
            .fold(0u64, |sum, bytes| sum.saturating_add(*bytes));
        let operation = OperationId::new_create();
        if let Err(error) = end_run(core, &entry, &operation, None, Some(DISK_PRESSURE), false) {
            core.stock.unclaim(&sandbox);
            return Err(error);
        }
        drop_checkpoint(core, snapshot.artifact_id)?;
        Ok(Some((bytes, stock)))
    }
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

#[cfg(test)]
#[path = "relief.test.rs"]
mod tests;
