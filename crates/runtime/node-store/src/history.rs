//! History retention.
//!
//! A pass first drops what no row stands on. In each shard it then deletes ended rows and
//! finished operations past their retention, and refusals and cancellations past their keep,
//! in holds of at most `history_batch` rows of each table, and passes over ended rows whose
//! mounts are not released. A shard's reader looks first, so a pass with nothing due holds no
//! writer. The node database's ended publication intents and released custody follow.

use agentrun_identity::SandboxId;

use crate::backend::{node_sql, shard_sql};
use crate::error::Result;
use crate::metrics::WriterUse;
use crate::reconcile::ReconcileReport;
use crate::store::NodeStore;

/// What a pass of history retention did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryReport {
    /// What the reconcile before the pass dropped.
    pub reconciled: ReconcileReport,
    /// Ended rows deleted.
    pub rows: usize,
    /// Finished operations deleted.
    pub operations: usize,
    /// Restore refusals and create cancellations past their keep deleted.
    pub refusals: usize,
    /// Node database rows past their retention deleted.
    pub node_rows: usize,
    /// Ended rows passed over because their mounts are not released.
    pub passed_over: usize,
    /// Writer holds the pass took.
    pub holds: usize,
}

impl NodeStore {
    /// One pass of history retention at `now_ms`.
    pub fn history_pass(&self, now_ms: i64) -> Result<HistoryReport> {
        let mut report = HistoryReport {
            reconciled: self.reconcile()?,
            ..HistoryReport::default()
        };
        let retention_ms =
            i64::try_from(self.config().terminal_retention.as_millis()).unwrap_or(i64::MAX);
        let cutoff = now_ms.saturating_sub(retention_ms);
        let batch = self.config().history_batch;
        for shard in self.shards() {
            let mut cursor: Option<(i64, SandboxId)> = None;
            loop {
                let (page, operations_due, refusals_due) =
                    shard.readers().read("look for history", |conn| {
                        Ok((
                            shard_sql::ended_rows_page(conn, cutoff, cursor.as_ref(), batch)?,
                            shard_sql::any_finished_operation_before(conn, cutoff)?,
                            shard_sql::any_expired_refusal(conn, now_ms)?,
                        ))
                    })?;
                let page_full = page.len() >= batch;
                cursor = page.last().cloned();
                let mut due = Vec::with_capacity(page.len());
                for (_, sandbox) in page {
                    if self.node().read(|view| view.holds_mounts(&sandbox))? {
                        report.passed_over += 1;
                    } else {
                        due.push(sandbox);
                    }
                }
                if due.is_empty() && !operations_due && !refusals_due {
                    if page_full {
                        continue;
                    }
                    break;
                }
                let (rows, operations, refusals) = shard.write(WriterUse::History, |txn| {
                    let conn = txn.conn();
                    let writer = txn.writer();
                    let error = |what| move |error| writer.sql_error(what, error);
                    let mut rows = 0;
                    for sandbox in &due {
                        if shard_sql::delete_ended_row(conn, sandbox, cutoff)
                            .map_err(error("delete an ended row"))?
                        {
                            rows += 1;
                        }
                    }
                    let operations = shard_sql::delete_finished_operations(conn, cutoff, batch)
                        .map_err(error("delete finished operations"))?;
                    let refusals = shard_sql::delete_expired_refusals(conn, now_ms, batch)
                        .map_err(error("delete expired refusals"))?;
                    Ok((rows, operations, refusals))
                })?;
                report.holds += 1;
                report.rows += rows;
                report.operations += operations;
                report.refusals += refusals;
                if !page_full && operations < batch && refusals < batch {
                    break;
                }
            }
        }
        loop {
            let due = self.node().readers().read("look for history", |conn| {
                node_sql::any_node_history_before(conn, cutoff)
            })?;
            if !due {
                break;
            }
            let deleted = self.node().write(WriterUse::History, |txn| {
                node_sql::delete_node_history(txn.conn(), cutoff, batch)
                    .map_err(|error| txn.writer().sql_error("delete node history", error))
            })?;
            report.holds += 1;
            report.node_rows += deleted;
            if deleted < batch {
                break;
            }
        }
        Ok(report)
    }
}
