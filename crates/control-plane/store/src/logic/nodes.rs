//! Admitted node incarnations and their tags, node contact under the reap tenure, and the node
//! feeds: the snapshot and the watch.

use agentrun_internal_api::models::{
    NodeContactRecord, NodeRecord, NodeRegistrySnapshot, NodeWatchBatch, NodeWatchEvent,
};

use super::{from_json, instance_text, node_key, tenures, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// Why an incarnation is no longer admitted.
const REPLACED: &str = "replaced";
const RETIRED: &str = "retired";

fn record_of(row: &Row) -> Result<NodeRecord> {
    let mut record: NodeRecord = from_json("node", row.text("body")?)?;
    record.admitted = row.int("admitted")? == 1;
    record.last_contact_at = row.int("last_contact_at")?;
    record.updated_at = row.int("updated_at")?;
    Ok(record)
}

fn row_of(record: &NodeRecord, withdrawal: Option<&str>, stamp: i64) -> Result<Row> {
    Row::new(
        Table::Nodes,
        vec![
            Value::text(&record.instance.node_id),
            Value::text(instance_text(&record.instance.instance_uid)),
            Value::text(&record.node_tag),
            Value::from(record.admitted),
            Value::opt_text(withdrawal),
            Value::Int(record.last_contact_at),
            Value::Int(record.updated_at),
            Value::Int(stamp),
            Value::text(to_json("node", record)?),
        ],
    )
}

/// Persists an incarnation the API server verified: binds the node's tag at its first accepted
/// registration, admits the incarnation, and withdraws every other incarnation of the node ID.
pub fn register(tx: &mut dyn Tx, record: &NodeRecord) -> Result<NodeRecord> {
    let node_id = &record.instance.node_id;
    // The tag binding first, then the node rows.
    let binding = tx.get(
        Table::NodeTags,
        &[Value::text(&record.node_tag)],
        Lock::Update,
    )?;
    match &binding {
        Some(row) if row.text("node_id")? != node_id => {
            return refuse(
                Refusal::NodeTagTaken,
                format!("tag {} names another node", record.node_tag),
            );
        }
        Some(_) => {}
        None => {
            let bound = tx.select(
                &Select::from(Table::NodeTags)
                    .when(Cond::Eq("node_id", Value::text(node_id)))
                    .lock(Lock::Update),
            )?;
            if let Some(other) = bound.first() {
                return refuse(
                    Refusal::NodeTagConflict,
                    format!("node {node_id} bears tag {}", other.text("tag")?),
                );
            }
            let now = tx.now_ms()?;
            tx.insert(&Row::new(
                Table::NodeTags,
                vec![
                    Value::text(&record.node_tag),
                    Value::text(node_id),
                    Value::Int(now),
                ],
            )?)?;
        }
    }
    let rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Eq("node_id", Value::text(node_id)))
            .lock(Lock::Update),
    )?;
    let now = tx.now_ms()?;
    let stamp = tx.stamp()?;
    let instance = instance_text(&record.instance.instance_uid);
    let mut existing: Option<NodeRecord> = None;
    for row in &rows {
        if row.text("instance_uid")? == instance {
            if let Some(reason) = row.opt_text("withdrawal")? {
                return refuse(
                    Refusal::LifecycleConflict,
                    format!("incarnation {instance} of {node_id} is withdrawn ({reason})"),
                );
            }
            existing = Some(record_of(row)?);
            continue;
        }
        if row.int("admitted")? == 1 {
            let mut other = record_of(row)?;
            other.admitted = false;
            other.updated_at = now;
            tx.update(&row_of(&other, Some(REPLACED), stamp)?)?;
        }
    }
    let mut stored = record.clone();
    stored.admitted = true;
    stored.updated_at = now;
    stored.last_contact_at = existing
        .as_ref()
        .map_or(now, |e| e.last_contact_at.max(now));
    let row = row_of(&stored, None, stamp)?;
    if existing.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    Ok(stored)
}

/// Retires one exact incarnation for good.
pub fn retire(tx: &mut dyn Tx, node_id: &str, instance_uid: &str) -> Result<NodeRecord> {
    let instance = super::uuid_text("instance", instance_uid)?;
    let key = [Value::text(node_id), Value::text(instance_text(&instance))];
    let Some(row) = tx.get(Table::Nodes, &key, Lock::Update)? else {
        return refuse(
            Refusal::NotFound,
            format!("no incarnation {instance_uid} of {node_id}"),
        );
    };
    let mut record = record_of(&row)?;
    if row.opt_text("withdrawal")? == Some(RETIRED) {
        return Ok(record);
    }
    record.admitted = false;
    record.updated_at = tx.now_ms()?;
    let stamp = tx.stamp()?;
    tx.update(&row_of(&record, Some(RETIRED), stamp)?)?;
    Ok(record)
}

/// Records that evidence was taken from a node, under the reap tenure's fence.
pub fn contact(tx: &mut dyn Tx, contact: &NodeContactRecord) -> Result<()> {
    tenures::check_fence(tx, &contact.cell_id, contact.fence, None)?;
    let Some(row) = tx.get(Table::Nodes, &node_key(&contact.instance), Lock::Update)? else {
        return refuse(
            Refusal::NotFound,
            format!(
                "no incarnation {} of {}",
                contact.instance.instance_uid, contact.instance.node_id
            ),
        );
    };
    if row.int("admitted")? != 1 {
        return refuse(Refusal::LifecycleConflict, "the incarnation is withdrawn");
    }
    let now = tx.now_ms()?;
    let observed = contact.observed_at.min(now);
    let mut record = record_of(&row)?;
    if observed <= record.last_contact_at {
        return Ok(());
    }
    record.last_contact_at = observed;
    record.updated_at = now;
    let stamp = tx.stamp()?;
    let withdrawal = row.opt_text("withdrawal")?.map(str::to_owned);
    tx.update(&row_of(&record, withdrawal.as_deref(), stamp)?)?;
    Ok(())
}

/// Every node row, and the horizon as the cursor a watch starts from.
pub fn snapshot(tx: &mut dyn Tx) -> Result<NodeRegistrySnapshot> {
    let horizon = tx.horizon()?;
    let rows = tx.select(
        &Select::from(Table::Nodes)
            .asc("node_id")
            .asc("instance_uid"),
    )?;
    Ok(NodeRegistrySnapshot {
        revision: u64::try_from(horizon).unwrap_or(0),
        nodes: rows.iter().map(record_of).collect::<Result<_>>()?,
    })
}

/// Node rows with a stamp after the cursor and at or below the horizon, in stamp order. A page
/// never ends inside a stamp; a page cut at its limit answers its last stamp as the next cursor;
/// a shorter page answers the horizon.
pub fn watch(tx: &mut dyn Tx, after: i64, limit: i64) -> Result<NodeWatchBatch> {
    let horizon = tx.horizon()?;
    let after = after.max(0);
    let mut rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Gt("stamp", Value::Int(after)))
            .when(Cond::Le("stamp", Value::Int(horizon)))
            .asc("stamp")
            .asc("node_id")
            .asc("instance_uid")
            .limit(limit),
    )?;
    let cursor = if (rows.len() as i64) < limit {
        horizon.max(after)
    } else {
        let last = match rows.last() {
            Some(row) => row.int("stamp")?,
            None => horizon,
        };
        // Finish the last stamp so the page never ends inside it.
        let tail = tx.select(
            &Select::from(Table::Nodes)
                .when(Cond::Eq("stamp", Value::Int(last)))
                .asc("node_id")
                .asc("instance_uid"),
        )?;
        rows.retain(|r| r.int("stamp").map_or(true, |s| s != last));
        rows.extend(tail);
        last
    };
    let mut events = Vec::with_capacity(rows.len());
    for row in &rows {
        events.push(NodeWatchEvent {
            revision: u64::try_from(row.int("stamp")?).unwrap_or(0),
            node: record_of(row)?,
        });
    }
    Ok(NodeWatchBatch {
        requested_after: u64::try_from(after).unwrap_or(0),
        current_revision: u64::try_from(cursor).unwrap_or(0),
        events,
    })
}
