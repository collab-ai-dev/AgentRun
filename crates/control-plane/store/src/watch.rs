//! What a replica watches beside its calls: whether its feeds keep up with the writes, and how
//! much work waits in the tables.
//!
//! Every feed stops at the oldest write transaction that is still open, and on PostgreSQL that is
//! any one of the server, whatever database it is in. A reader then sees no change, which looks
//! like a quiet cell. So a replica takes a stamp of its own at intervals and sees when the horizon
//! reaches it: the age of the oldest one it has not reached is how far the feeds lag.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_metrics::LabelSet;

use crate::Store;
use crate::backend::{Access, Cond, Select, Tx, Value};
use crate::error::Result;
use crate::logic::retention::PURGED_RETENTION_MS;
use crate::metrics::METRICS;
use crate::schema::Table;

/// How often the feeds are looked at.
const FEEDS_EVERY: Duration = Duration::from_secs(5);

/// How often the waiting work is counted.
const BACKLOG_EVERY: Duration = Duration::from_secs(60);

/// How far the feeds lag before the log names the transactions that hold them.
const LAG_NAMED: Duration = Duration::from_secs(10);

/// Work that waits in the store for a worker or for a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "backlog")]
pub enum Backlog {
    /// Operations that have not ended.
    OpenOperations,
    /// Operations past their deadline that nobody has ended.
    OverdueOperations,
    /// Anchors whose sandbox is being brought up on a node.
    PendingAnchors,
    /// Handoffs without a confirmed target.
    Handoffs,
    /// Notices no node has answered.
    Notices,
    /// Tombstones kept.
    Tombstones,
    /// Released artifacts whose objects a collector has still to delete.
    ReleasedArtifacts,
    /// Records of purged artifacts that a prune may drop.
    PurgedArtifacts,
}

impl Backlog {
    /// Every kind.
    pub const ALL: [Backlog; Backlog::CARDINALITY] = [
        Backlog::OpenOperations,
        Backlog::OverdueOperations,
        Backlog::PendingAnchors,
        Backlog::Handoffs,
        Backlog::Notices,
        Backlog::Tombstones,
        Backlog::ReleasedArtifacts,
        Backlog::PurgedArtifacts,
    ];

    /// The rows of this kind at `now`. Each question is answered from an index.
    fn rows(self, now: i64) -> (Table, Vec<Cond>) {
        let text = |column, value: &str| Cond::Eq(column, Value::text(value));
        let is = |column| Cond::Eq(column, Value::Int(1));
        match self {
            Backlog::OpenOperations => (Table::Operations, vec![is("open")]),
            Backlog::OverdueOperations => (
                Table::Operations,
                vec![is("open"), Cond::Lt("deadline_at", Value::Int(now))],
            ),
            Backlog::PendingAnchors => (Table::Anchors, vec![is("pending")]),
            Backlog::Handoffs => (Table::Handoffs, Vec::new()),
            Backlog::Notices => (Table::NodeNotices, Vec::new()),
            Backlog::Tombstones => (Table::Anchors, vec![Cond::NotNull("written_at")]),
            Backlog::ReleasedArtifacts => (Table::Artifacts, vec![text("state", "deleting")]),
            Backlog::PurgedArtifacts => (
                Table::Artifacts,
                vec![
                    text("state", "purged"),
                    Cond::Lt("purged_at", Value::Int(now - PURGED_RETENTION_MS)),
                ],
            ),
        }
    }
}

/// What waits, as one read found it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    /// How much, in the order of [`Backlog::ALL`].
    pub counts: Vec<(Backlog, i64)>,
    /// How long the oldest notice has been owed.
    pub oldest_notice_ms: i64,
}

/// Counts what waits.
pub fn waiting(tx: &mut dyn Tx) -> Result<Waiting> {
    let now = tx.now_ms()?;
    let mut counts = Vec::with_capacity(Backlog::ALL.len());
    for kind in Backlog::ALL {
        let (table, filter) = kind.rows(now);
        counts.push((kind, tx.count(table, &filter)?));
    }
    // Numbers are given in order, so the first notice is the oldest but for a race of a moment.
    let first = Select::from(Table::NodeNotices).asc("notice_id").limit(1);
    let owed_at = match tx.select(&first)?.first() {
        Some(row) => row.int("owed_at")?,
        None => now,
    };
    Ok(Waiting {
        counts,
        oldest_notice_ms: (now - owed_at).max(0),
    })
}

/// The stamps a replica took that the horizon has not reached.
#[derive(Debug, Default)]
pub struct FeedLag {
    taken: VecDeque<(i64, Instant)>,
}

impl FeedLag {
    /// Takes in a stamp and the horizon read after it, both at `now`; answers how far the feeds
    /// lag.
    pub fn seen(&mut self, stamp: i64, horizon: i64, now: Instant) -> Duration {
        self.taken.push_back((stamp, now));
        while self.taken.front().is_some_and(|(s, _)| *s <= horizon) {
            self.taken.pop_front();
        }
        self.taken
            .front()
            .map_or(Duration::ZERO, |(_, at)| now.duration_since(*at))
    }
}

impl Store {
    /// Watches the feeds and the waiting work until the process ends, outside the call bounds.
    pub async fn watch_backlog(self) {
        let mut every = tokio::time::interval(FEEDS_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut lag = FeedLag::default();
        let mut counted: Option<Instant> = None;
        loop {
            every.tick().await;
            let store = self.clone();
            let count = counted.is_none_or(|at| at.elapsed() >= BACKLOG_EVERY);
            if count {
                counted = Some(Instant::now());
            }
            let looked = tokio::task::spawn_blocking(move || {
                store.look(&mut lag, count);
                lag
            });
            lag = match looked.await {
                Ok(lag) => lag,
                Err(error) => {
                    tracing::warn!(%error, "a look at the feeds ended");
                    FeedLag::default()
                }
            };
        }
    }

    fn look(&self, lag: &mut FeedLag, count: bool) {
        match self.feed_lag(lag) {
            Ok(behind) => {
                METRICS.feed_lag_seconds.set_duration(behind);
                if behind >= LAG_NAMED && count {
                    self.name_holders(behind);
                }
            }
            Err(error) => tracing::debug!(%error, "the feeds were not looked at"),
        }
        if !count {
            return;
        }
        let mut found = Waiting::default();
        let read = self.database().transaction(Access::Read, &mut |tx| {
            found = waiting(tx)?;
            Ok(())
        });
        if let Err(error) = read {
            tracing::debug!(%error, "the waiting work was not counted");
            return;
        }
        for (kind, rows) in &found.counts {
            METRICS.backlog.with(*kind).set(*rows);
        }
        let oldest = Duration::from_millis(u64::try_from(found.oldest_notice_ms).unwrap_or(0));
        METRICS.oldest_notice_seconds.set_duration(oldest);
    }

    /// How far the feeds lag now. SQLite has one writer, whose stamps its next reader sees.
    pub fn feed_lag(&self, lag: &mut FeedLag) -> Result<Duration> {
        let db = self.database();
        if db.backend() == "sqlite" {
            return Ok(Duration::ZERO);
        }
        let (mut stamp, mut horizon) = (0, 0);
        db.transaction(Access::Write, &mut |tx| {
            stamp = tx.stamp()?;
            Ok(())
        })?;
        db.transaction(Access::Read, &mut |tx| {
            horizon = tx.horizon()?.stamp;
            Ok(())
        })?;
        Ok(lag.seen(stamp, horizon, Instant::now()))
    }

    fn name_holders(&self, behind: Duration) {
        let secs = behind.as_secs();
        match self.database().oldest_transactions() {
            Ok(open) => tracing::warn!(
                lag_secs = secs,
                transactions = %open.join("; "),
                "an open transaction holds every feed back"
            ),
            Err(error) => tracing::warn!(
                lag_secs = secs,
                %error,
                "an open transaction holds every feed back, and the server does not say which"
            ),
        }
    }
}

#[cfg(test)]
#[path = "watch.test.rs"]
mod tests;
