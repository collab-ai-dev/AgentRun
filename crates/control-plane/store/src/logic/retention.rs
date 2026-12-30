//! What the store forgets, and when. The admin worker asks for a pass every prune interval, and
//! again while a pass finds more than it may drop. Every kind of row is dropped by its own age,
//! the oldest first, in one bounded step a pass; a row another transaction holds waits for the
//! next one.
//!
//! | Rows | Dropped |
//! |---|---|
//! | A sandbox's tombstone | past the retention the caller names |
//! | An ended operation | [`operations::RETENTION_MS`] after its end |
//! | A replaced node incarnation | [`nodes::REPLACED_RETENTION_MS`] after its withdrawal, once nothing names it |
//! | A purged artifact record, with its manifest, objects and grants | [`PURGED_RETENTION_MS`] after its purge, once no record names it as its parent |
//! | A purged condemnation | [`PURGED_RETENTION_MS`] after its purge; the latest of an origin stays, for its number |
//! | The row of a disk version that ended, and of the disks of a sandbox that ended with every version that ended with them | [`disk_versions::ENDED_RETENTION_MS`] after its end |
//! | A network policy's content that no anchor and no version names | [`network::CONTENT_RETENTION_MS`] after it was last found in use |
//! | The row of a deleted copy | [`DELETED_COPY_RETENTION_MS`] after its decision |
//!
//! The row of a present copy is never dropped: without it the object at the origin is one that
//! nobody knows.

use std::collections::BTreeSet;

use agentrun_internal_api::models::{AnchorPruneAnswer, AnchorPruneRequest};

use super::{anchors, copies, disk_version_index, disk_versions, network, nodes, operations};
use crate::backend::{Cond, Lock, Select, Tx, Value};
use crate::error::Result;
use crate::schema::Table;

/// How long a purged record or condemnation is kept: one that a mistake released is still there to
/// see, and what an `enforce` condemnation took is there to audit.
pub const PURGED_RETENTION_MS: i64 = 604_800_000;

/// How long the row of a deleted copy is kept. It is the only proof against a registration that
/// binds the copy late, and a registration has no deadline.
pub const DELETED_COPY_RETENTION_MS: i64 = 90 * 86_400_000;

/// The condemnations one pass drops of an origin: each row is large.
const CONDEMNATIONS_MAX: i64 = 100;

/// The pages of purged records one pass looks through: a parent stays while a child of it does,
/// and hides no other record.
const PURGED_PAGES: usize = 4;

/// One pass over every kind of row.
pub fn prune(tx: &mut dyn Tx, request: &AnchorPruneRequest) -> Result<AnchorPruneAnswer> {
    let limit = i64::from(request.limit);
    let retention_ms = i64::try_from(request.retention_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(1000);
    let pruned = anchors::prune(tx, retention_ms, limit)?;
    let bound = u64::try_from(limit).unwrap_or(u64::MAX);
    let more = [
        pruned >= bound,
        operations::prune(tx, operations::RETENTION_MS, limit)? >= bound,
        nodes::prune(tx, limit)? >= bound,
        artifacts(tx, limit)? >= bound,
        taken(tx)?,
        deleted_copies(tx, limit)?,
        network::prune_contents(tx, limit)? >= limit,
        disk_versions::prune(tx, limit)? >= bound,
        disk_version_index::prune(tx, limit)?,
    ];
    Ok(AnchorPruneAnswer {
        pruned,
        more: more.contains(&true),
    })
}

fn texts(values: Vec<Value>) -> impl Iterator<Item = String> {
    values.into_iter().filter_map(|value| match value {
        Value::Text(text) => Some(text),
        _ => None,
    })
}

fn list(values: &BTreeSet<String>) -> Vec<Value> {
    values.iter().map(Value::text).collect()
}

/// Drops the records purged longest ago, with all they hold.
fn artifacts(tx: &mut dyn Tx, limit: i64) -> Result<u64> {
    let before = tx.now_ms()? - PURGED_RETENTION_MS;
    let mut dropped = 0;
    let mut after: Option<Vec<Value>> = None;
    for _ in 0..PURGED_PAGES {
        let mut page = Select::from(Table::Artifacts)
            .when(Cond::Eq("state", Value::text("purged")))
            .when(Cond::Lt("purged_at", Value::Int(before)))
            .asc("purged_at")
            .asc("artifact_id")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked);
        if let Some(after) = after {
            page = page.when(Cond::After(&["purged_at", "artifact_id"], after));
        }
        let rows = tx.select(&page)?;
        let Some(last) = rows.last() else {
            break;
        };
        after = Some(vec![
            Value::Int(last.int("purged_at")?),
            Value::text(last.text("artifact_id")?),
        ]);
        let whole = rows.len() as i64 == limit;
        let mut gone = BTreeSet::new();
        for row in &rows {
            gone.insert(row.text("artifact_id")?.to_owned());
        }
        dropped += drop_records(tx, gone)?;
        if !whole || dropped >= u64::try_from(limit).unwrap_or(u64::MAX) {
            break;
        }
    }
    Ok(dropped)
}

/// Drops these purged records but the ones that a record outside of them names as its parent.
fn drop_records(tx: &mut dyn Tx, mut gone: BTreeSet<String>) -> Result<u64> {
    let named = Cond::In("parent_id", list(&gone));
    let mut children = Vec::new();
    for child in tx.select(&Select::from(Table::Artifacts).when(named))? {
        if let Some(parent) = child.opt_text("parent_id")? {
            children.push((child.text("artifact_id")?.to_owned(), parent.to_owned()));
        }
    }
    let held = [Cond::In("artifact_id", list(&gone))];
    for id in texts(tx.distinct(Table::ArtifactRefs, "artifact_id", &held)?) {
        gone.remove(&id);
    }
    // A record that stays keeps its parent, and that one its own.
    loop {
        let before = gone.len();
        for (child, parent) in &children {
            if !gone.contains(child) {
                gone.remove(parent);
            }
        }
        if gone.len() == before {
            break;
        }
    }
    if gone.is_empty() {
        return Ok(0);
    }
    let gone = [Cond::In("artifact_id", list(&gone))];
    for table in [
        Table::ArtifactContents,
        Table::ArtifactGrants,
        Table::ArtifactBlobs,
    ] {
        tx.delete_where(table, &gone)?;
    }
    tx.delete_where(Table::Artifacts, &gone)
}

/// Drops the condemnations purged longest ago of each origin; whether one has more.
fn taken(tx: &mut dyn Tx) -> Result<bool> {
    let before = tx.now_ms()? - PURGED_RETENTION_MS;
    let old = [
        Cond::Eq("state", Value::text("purged")),
        Cond::Lt("purged_at", Value::Int(before)),
    ];
    let mut more = false;
    for origin in tx.distinct(Table::Condemnations, "origin", &old)? {
        let of = Cond::Eq("origin", origin);
        let highest = [of.clone()];
        // The next condemnation is numbered after it, and a node's watermark is by the number.
        let Some(latest) = tx.max(Table::Condemnations, "condemnation_id", &highest)? else {
            continue;
        };
        let mut select = Select::from(Table::Condemnations)
            .when(of.clone())
            .when(Cond::Lt("condemnation_id", Value::Int(latest)))
            .asc("condemnation_id")
            .limit(CONDEMNATIONS_MAX)
            .lock(Lock::UpdateSkipLocked);
        select.filter.extend(old.clone());
        let ids = tx.pluck(&select, "condemnation_id")?;
        more |= ids.len() as i64 >= CONDEMNATIONS_MAX;
        if !ids.is_empty() {
            tx.delete_where(
                Table::Condemnations,
                &[of, Cond::In("condemnation_id", ids)],
            )?;
        }
    }
    Ok(more)
}

/// Drops the rows of the copies deleted longest ago; whether an origin has more. An origin with an
/// unfinished condemnation keeps its rows: some of them are what it decided.
fn deleted_copies(tx: &mut dyn Tx, limit: i64) -> Result<bool> {
    let before = tx.now_ms()? - DELETED_COPY_RETENTION_MS;
    let old = [
        Cond::Eq("state", Value::text(copies::DELETED)),
        Cond::Lt("decided_at", Value::Int(before)),
    ];
    let mut more = false;
    for origin in tx.distinct(Table::ArtifactCopies, "origin", &old)? {
        let of = Cond::Eq("origin", origin);
        let unfinished = [of.clone(), Cond::Ne("state", Value::text("purged"))];
        if tx.count(Table::Condemnations, &unfinished)? > 0 {
            continue;
        }
        let mut select = Select::from(Table::ArtifactCopies)
            .when(of.clone())
            .asc("copy_key")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked);
        select.filter.extend(old.clone());
        let keys = tx.pluck(&select, "copy_key")?;
        more |= keys.len() as i64 >= limit;
        if !keys.is_empty() {
            tx.delete_where(Table::ArtifactCopies, &[of, Cond::In("copy_key", keys)])?;
        }
    }
    Ok(more)
}
