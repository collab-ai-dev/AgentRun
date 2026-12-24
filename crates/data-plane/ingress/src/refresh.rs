//! How the node table is kept current: a refresh every period and soon after an unknown tag, what
//! a new table changes, and the file the last one is kept in.
//!
//! A new table is all a replica hears about nodes, so it is also where a withdrawn node ends: the
//! routes to it go. A table that equals the held one changes nothing. A table without nodes is
//! believed only when a second API server says the same, because one server that lost its view
//! would otherwise take every sandbox of the cell away.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_internal_api::models::DataPlaneNodeTable;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::error::ApiError;
use crate::metrics::METRICS;
use crate::node_table::{NodeTable, NodeTableFile};
use crate::owners::{ControlPlane, OwnerLookup};

/// The wait after the first failed read of a replica that holds no table; it doubles up to
/// [`LONGEST_RETRY`]. Such a replica is not ready, and the read is an API server's memory.
const FIRST_RETRY: Duration = Duration::from_millis(250);

/// The longest wait between two reads of a replica that holds no table.
const LONGEST_RETRY: Duration = Duration::from_secs(1);

/// Empty answers in a row that end a table with nodes where there is one API server only.
const EMPTY_ANSWERS: u32 = 3;

/// Refreshes after which a route to a node outside the table goes: a node that just joined is in
/// the table by then.
const UNLISTED_REFRESHES: u64 = 2;

/// The shortest time between two warnings about one lasting fault.
pub(crate) const WARN_EVERY: Duration = Duration::from_secs(60);

impl<C: ControlPlane> OwnerLookup<C> {
    /// Installs a table that differs from the held one: it is used at once, handed to the task
    /// that keeps it, and the routes to nodes that left it go.
    pub fn install(&self, table: NodeTable) {
        let held = self.table();
        if held.as_ref().is_some_and(|held| held.same_nodes(&table)) {
            return;
        }
        METRICS
            .node_table_nodes
            .set(i64::try_from(table.len()).unwrap_or(i64::MAX));
        let table = Arc::new(table);
        self.store_table(&table);
        self.peers().sweep(|origin| table.tag(origin).is_some());
        if let Some(held) = held {
            let left = held.origins().any(|origin| table.tag(origin).is_none());
            if left {
                self.drop_routes(|route| {
                    held.tag(&route.origin).is_some() && table.tag(&route.origin).is_none()
                });
            }
        }
    }

    fn parsed(&self, answer: &DataPlaneNodeTable) -> NodeTable {
        let table = NodeTable::new(answer);
        if table.skipped() > 0 {
            tracing::warn!(skipped = table.skipped(), "node table entries do not parse");
        }
        table
    }

    /// Reads the node table from an API server and installs it.
    pub async fn refresh(&self) -> Result<usize, ApiError> {
        let first = self.control().node_table(&[]).await?;
        let mut table = self.parsed(&first.table);
        let held = self.table().map_or(0, |held| held.len());
        if table.is_empty() && held > 0 {
            METRICS.node_table_empty_total.inc();
            if self.control().endpoints() > 1 {
                let second = self.control().node_table(&[first.endpoint]).await?;
                table = self.parsed(&second.table);
            } else if self.empty_answers().fetch_add(1, Ordering::Relaxed) + 1 < EMPTY_ANSWERS {
                return Ok(held);
            }
        }
        self.empty_answers().store(0, Ordering::Relaxed);
        let nodes = table.len();
        self.install(table);
        // A route written after its node left, by a question that was on its way or by an API
        // server with an older view, is in no pair of tables. Its age tells it.
        let refresh = self.refreshes().fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(table) = self.table() {
            self.drop_routes(|route| {
                route.seen + UNLISTED_REFRESHES <= refresh && table.tag(&route.origin).is_none()
            });
        }
        self.end_withdrawn(first.endpoint).await;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| now.as_secs());
        METRICS
            .node_table_refreshed_timestamp_seconds
            .set(i64::try_from(now).unwrap_or(i64::MAX));
        Ok(nodes)
    }

    /// Ends the tunnels to nodes that left the cell: absent for a whole period from what `asked`
    /// answers, and from a second API server's table where there is one. A server that lost sight
    /// of a node for a moment ends nothing.
    async fn end_withdrawn(&self, asked: usize) {
        let Some(table) = self.table() else { return };
        let now = Instant::now();
        let withdrawn: Vec<_> = {
            let open = self.streams().origins();
            let mut absent = self.absent().lock();
            absent.retain(|origin, _| table.tag(origin).is_none() && open.contains(origin));
            for origin in open {
                if table.tag(&origin).is_none() {
                    absent.entry(origin).or_insert(now);
                }
            }
            let period = self.settings().refresh_period;
            absent
                .iter()
                .filter(|(_, since)| now.duration_since(**since) >= period)
                .map(|(origin, _)| Arc::clone(origin))
                .collect()
        };
        if withdrawn.is_empty() {
            return;
        }
        let second = if self.control().endpoints() > 1 {
            match self.control().node_table(&[asked]).await {
                Ok(second) => Some(self.parsed(&second.table)),
                // Nobody confirms it: the next refresh asks again.
                Err(_) => return,
            }
        } else {
            None
        };
        for origin in withdrawn {
            if second
                .as_ref()
                .is_some_and(|table| table.tag(&origin).is_some())
            {
                continue;
            }
            let ended = self.streams().end(&origin);
            METRICS
                .withdrawn_tunnels_total
                .add(u64::try_from(ended).unwrap_or(u64::MAX));
            tracing::warn!(owner = %origin, ended, "a node left the cell; the tunnels to it end");
        }
    }

    /// Refreshes the table every period, and soon after an unknown tag, until `stop` is set. A
    /// replica without a table asks again within a second.
    pub async fn run_refresh(self: Arc<Self>, mut stop: watch::Receiver<bool>) {
        let spread = ahash::RandomState::new();
        let mut retry = FIRST_RETRY;
        let mut failing = false;
        let mut round = 0u64;
        loop {
            if *stop.borrow() {
                return;
            }
            let refreshed = tokio::select! {
                refreshed = self.refresh() => refreshed,
                _ = stop.changed() => return,
            };
            match refreshed {
                Ok(nodes) => {
                    if std::mem::take(&mut failing) {
                        tracing::info!(nodes, "the node table is read again");
                    }
                    retry = FIRST_RETRY;
                }
                Err(error) => {
                    METRICS.node_table_refresh_failures_total.inc();
                    if !std::mem::replace(&mut failing, true) {
                        tracing::warn!(error = %error, ready = self.ready(), "cannot refresh the node table");
                    }
                }
            }
            self.peers().sweep(|_| true);
            // Replicas that started together, or lost their API servers together, do not ask
            // together.
            round = round.wrapping_add(1);
            let part = f64::from(u16::try_from(spread.hash_one(round) >> 48).unwrap_or(0))
                / f64::from(u16::MAX);
            let wait = if self.ready() {
                self.settings().refresh_period.mul_f64(1.0 + 0.1 * part)
            } else {
                let wait = retry.mul_f64(0.5 + part);
                retry = (retry * 2).min(LONGEST_RETRY);
                wait
            };
            let asked = Instant::now();
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.refresh_wanted().notified(), if self.ready() => {
                    // An unknown tag asks for a refresh, at most every `unknown_tag_refresh`.
                    tokio::select! {
                        _ = tokio::time::sleep_until(asked + self.settings().unknown_tag_refresh) => {}
                        _ = stop.changed() => return,
                    }
                }
                _ = stop.changed() => return,
            }
        }
    }
}

impl NodeTableFile {
    /// Keeps each new table of `tables` until `stop` is set: one task owns the file, its writes are
    /// on no thread that serves requests, and a table that is replaced during a write is skipped.
    pub async fn keep(
        self,
        mut tables: watch::Receiver<Option<Arc<NodeTable>>>,
        mut stop: watch::Receiver<bool>,
    ) {
        let mut warned: Option<Instant> = None;
        loop {
            tokio::select! {
                changed = tables.changed() => if changed.is_err() {
                    return;
                },
                _ = stop.wait_for(|stop| *stop) => return,
            }
            let Some(table) = tables.borrow_and_update().clone() else {
                continue;
            };
            let file = self.clone();
            let written = tokio::task::spawn_blocking(move || file.store(&table)).await;
            let error = match written {
                Ok(Ok(())) => continue,
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            if warned.is_none_or(|at| at.elapsed() >= WARN_EVERY) {
                warned = Some(Instant::now());
                tracing::warn!(path = %self.path().display(), error = %error, "cannot keep the node table; it is written again when it changes");
            }
        }
    }
}

#[cfg(test)]
#[path = "refresh.test.rs"]
mod tests;
