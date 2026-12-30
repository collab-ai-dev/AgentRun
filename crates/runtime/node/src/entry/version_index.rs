//! The lists of disk versions that the cell is told of: which stores this node has, and each
//! list as it is.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use agentrun_chains::versions::VERSIONS_DIR;
use agentrun_error::BoxError;
use agentrun_identity::SandboxId;
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::entry::disk_versions::{VersionView, store_error};
use crate::entry::version_uploads::{entries, lower_priority};
use crate::entry::versioned::section_of;
use crate::metrics::{METRICS, VersionReportEnd};
use crate::versions::{ListNow, Listed, Lists, Reporter, learn_present, sum_of};

/// How long the thread waits after a turn that panicked.
const AFTER_A_FAULT: Duration = Duration::from_secs(60);

impl<D: Driver + 'static> Core<D> {
    fn list_now(&self, sandbox: SandboxId) -> crate::error::Result<Option<ListNow>> {
        let Some(store) = self.store_of(sandbox)? else {
            return Ok(None);
        };
        let kept = match self.row_any(&sandbox)? {
            Some(entry) => section_of(&entry.record)?.map(|kept| {
                kept.disks_bytes(crate::engine::disk_mib_of(&entry.record).saturating_mul(1 << 20))
            }),
            None => None,
        };
        learn_present(&store).map_err(|error| store_error("read its present content", error))?;
        let (held_bytes, versions) = {
            let mut store = store.lock();
            // A file has its last blocks some moments after the take that linked it.
            store.refresh_sizes();
            (store.space().of_versions(), store.versions().to_vec())
        };
        // What a sandbox that ended left has no row any more.
        let size_bytes = kept.unwrap_or_else(|| {
            let newest = versions.last();
            newest.map_or(0, |v| v.cuts.values().map(|cut| cut.size_bytes).sum())
        });
        let versions = versions.into_iter().map(|record| {
            let json = serde_json::to_vec(&VersionView::of(&record)).map_err(|error| {
                crate::error::EngineError::invalid(format!("a version: {error}"))
            })?;
            Ok(Listed {
                sum: sum_of(&json),
                record,
            })
        });
        Ok(Some(ListNow {
            size_bytes,
            held_bytes,
            versions: versions.collect::<crate::error::Result<_>>()?,
        }))
    }
}

impl<D: Driver + 'static> Lists for Core<D> {
    fn sandboxes(&self) -> Vec<SandboxId> {
        let stores = |root: &agentrun_chains::DeltaRoot| {
            entries(&root.path().join(VERSIONS_DIR)).unwrap_or_else(|error| {
                tracing::warn!(root = %root.path().display(), %error, "a directory of disk versions cannot be listed");
                Vec::new()
            })
        };
        (self.shards.roots())
            .flat_map(stores)
            .filter_map(|store| store.file_name()?.to_str()?.parse().ok())
            .collect()
    }

    fn list(&self, sandbox: SandboxId) -> Result<Option<ListNow>, BoxError> {
        self.list_now(sandbox).map_err(BoxError::new)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The thread that tells the cell of the disk versions here, until the reports are closed.
    pub(crate) fn serve_version_index(&self) {
        lower_priority();
        let core = &self.core;
        let mut reporter = Reporter::default();
        let mut due = Instant::now();
        while core.reports.wait(due) {
            let now = Instant::now();
            let turn = catch_unwind(AssertUnwindSafe(|| self.tell_versions(&mut reporter, now)));
            due = turn.unwrap_or_else(|_| {
                tracing::error!(
                    "a report of the disk versions panicked; the cell is asked again what it has"
                );
                reporter = Reporter::default();
                now + AFTER_A_FAULT
            });
        }
    }

    /// Tells what is due at `now`; answers when the next turn is.
    pub(crate) fn tell_versions(&self, reporter: &mut Reporter, now: Instant) -> Instant {
        let core = &self.core;
        let (told, due) = reporter.turn(
            &core.reports,
            core.version_index.as_ref(),
            core.as_ref(),
            now,
        );
        let ended = &METRICS.disk_version_reports_total;
        ended.with(VersionReportEnd::Answered).add(told.reports);
        ended
            .with(VersionReportEnd::Unanswered)
            .add(told.unanswered);
        METRICS.disk_version_lists_asked_whole_total.add(told.whole);
        let waiting = i64::try_from(core.reports.waiting()).unwrap_or(i64::MAX);
        METRICS.disk_version_lists_waiting.set(waiting);
        let behind = core.reports.behind().map_or(0, |behind| behind.as_secs());
        (METRICS.disk_version_list_oldest_seconds).set(i64::try_from(behind).unwrap_or(i64::MAX));
        due
    }
}

#[cfg(test)]
#[path = "version_index.test.rs"]
mod tests;
