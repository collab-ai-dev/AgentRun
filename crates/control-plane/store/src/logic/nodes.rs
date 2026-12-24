//! Admitted node incarnations and their tags, node contact under the reap tenure, and the node
//! feeds: the snapshot and the watch.

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    NodeContactQuery, NodeContactState, NodeContactStates, NodeContacts, NodeContactsRecorded,
    NodeInstanceKey, NodeRecord, NodeRegistrySnapshot, NodeRetirement, NodeWatchBatch,
    NodeWatchEvent, RetiredIncarnations, RetiredRunsRequest, RetiredRunsSettled,
};
use agentrun_tls::HopOrigin;
use ahash::AHashSet;

use super::{anchors, from_json, instance_text, tenures, to_json};
use crate::backend::{Cond, Horizon, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// Why an incarnation is no longer admitted.
const REPLACED: &str = "replaced";
const RETIRED: &str = "retired";

fn record_of(row: &Row) -> Result<NodeRecord> {
    let mut record: NodeRecord = from_json("node", row.text("body")?)?;
    record.admitted = row.int("admitted")? == 1;
    record.updated_at = row.int("updated_at")?;
    Ok(record)
}

fn row_of(
    record: &NodeRecord,
    withdrawal: Option<&str>,
    unsettled: bool,
    last_contact_at: i64,
    stamp: i64,
) -> Result<Row> {
    Row::new(
        Table::Nodes,
        vec![
            Value::text(&record.instance.node_id),
            Value::text(instance_text(&record.instance.instance_uid)),
            Value::text(&record.node_tag),
            Value::from(record.admitted),
            Value::opt_text(withdrawal),
            Value::from(unsettled),
            Value::Int(last_contact_at),
            Value::Int(record.updated_at),
            Value::Int(stamp),
            Value::text(to_json("node", record)?),
        ],
    )
}

/// Refuses a node that sells what its catalog does not list, or lists a resource twice: placement
/// knows a resource by its place in the catalog, and would give its number to another one.
fn check_resources(record: &NodeRecord) -> Result<()> {
    let mut listed = AHashSet::with_capacity(record.catalog.descriptors.len());
    for name in &record.catalog.descriptors {
        if !listed.insert(name) {
            return refuse(
                Refusal::InvalidRequest,
                format!("the catalog lists {name} twice"),
            );
        }
    }
    match record
        .allocatable
        .keys()
        .find(|name| !listed.contains(name))
    {
        Some(name) => refuse(
            Refusal::InvalidRequest,
            format!("allocatable names {name}, which the catalog does not list"),
        ),
        None => Ok(()),
    }
}

/// Persists an incarnation the API server verified: binds the node's tag at its first accepted
/// registration, admits the incarnation, and withdraws every other incarnation of the node ID.
pub fn register(tx: &mut dyn Tx, record: &NodeRecord) -> Result<NodeRecord> {
    let node_id = &record.instance.node_id;
    // Who reads the row joins a path to this address and sends a token there.
    if let Err(e) = HopOrigin::parse(&record.control_address) {
        return refuse(Refusal::InvalidRequest, format!("control_address: {e}"));
    }
    check_resources(record)?;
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
    let instance = instance_text(&record.instance.instance_uid);
    let mut stored = record.clone();
    stored.admitted = true;
    let mut held = None;
    let mut replaced = Vec::new();
    for row in &rows {
        if row.text("instance_uid")? == instance {
            if let Some(reason) = row.opt_text("withdrawal")? {
                return refuse(
                    Refusal::LifecycleConflict,
                    format!("incarnation {instance} of {node_id} is withdrawn ({reason})"),
                );
            }
            held = Some(row);
        } else if row.int("admitted")? == 1 {
            replaced.push(row);
        }
    }
    if let (Some(row), true) = (held, replaced.is_empty()) {
        // The node says again what the registry holds: it was heard of, and no reader of the feed
        // is told of a change that is none.
        let before = record_of(row)?;
        stored.updated_at = before.updated_at;
        if stored == before {
            heard(tx, &[(Value::text(&instance), now)])?;
            return Ok(before);
        }
    }
    let stamp = tx.stamp()?;
    for row in replaced {
        let mut other = record_of(row)?;
        other.admitted = false;
        other.updated_at = now;
        let last_contact_at = row.int("last_contact_at")?;
        tx.update(&row_of(
            &other,
            Some(REPLACED),
            false,
            last_contact_at,
            stamp,
        )?)?;
    }
    stored.updated_at = now;
    let last_contact_at = held
        .map(|row| row.int("last_contact_at"))
        .transpose()?
        .map_or(now, |last| last.max(now));
    let row = row_of(&stored, None, false, last_contact_at, stamp)?;
    if held.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    Ok(stored)
}

/// Raises the contact times of incarnations, by their instance. It moves no stamp: a contact
/// is no change of the registry, and the feed of an idle cell stays quiet.
fn heard(tx: &mut dyn Tx, contacts: &[(Value, i64)]) -> Result<()> {
    tx.raise(Table::Nodes, "instance_uid", "last_contact_at", contacts)
        .map(drop)
}

/// Whether an incarnation of `node_id` is admitted.
pub fn admitted(tx: &mut dyn Tx, node_id: &str) -> Result<bool> {
    let of_node = [
        Cond::Eq("node_id", Value::text(node_id)),
        Cond::Eq("admitted", Value::Int(1)),
    ];
    Ok(tx.count(Table::Nodes, &of_node)? > 0)
}

/// Retires one exact incarnation for good. Nobody will answer the notices owed to it, and those
/// owed to its node go too once the node has no admitted incarnation left.
pub fn retire(tx: &mut dyn Tx, node_id: &str, instance_uid: &str) -> Result<NodeRecord> {
    let instance = super::uuid_text("instance", instance_uid)?;
    let key = [Value::text(node_id), Value::text(instance_text(&instance))];
    // The tag binding first, as a registration: one of the node's sees this retirement or is seen.
    tx.select(
        &Select::from(Table::NodeTags)
            .when(Cond::Eq("node_id", Value::text(node_id)))
            .lock(Lock::Update),
    )?;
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
    let last_contact_at = row.int("last_contact_at")?;
    tx.update(&row_of(
        &record,
        Some(RETIRED),
        true,
        last_contact_at,
        stamp,
    )?)?;
    forget_notices(tx, &record.instance)?;
    Ok(record)
}

/// Forgets the notices owed to a retired incarnation, and those owed to its node once the node has
/// no admitted incarnation left.
fn forget_notices(tx: &mut dyn Tx, retired: &NodeInstanceKey) -> Result<()> {
    let mut owed = vec![Cond::Eq("node_id", Value::text(&retired.node_id))];
    if admitted(tx, &retired.node_id)? {
        let instance = instance_text(&retired.instance_uid);
        owed.push(Cond::Eq("instance_uid", Value::text(instance)));
    }
    tx.delete_where(Table::NodeNotices, &owed).map(drop)
}

/// Retires an incarnation as [`retire`] does, for an operator who cannot take it back: where
/// sandboxes end with it, only one who `confirms` that is obeyed. Answers what it does to them.
pub fn retire_for_good(
    tx: &mut dyn Tx,
    node_id: &str,
    instance_uid: &str,
    confirms: bool,
) -> Result<NodeRetirement> {
    let instance = super::uuid_text("instance", instance_uid)?;
    let key = [Value::text(node_id), Value::text(instance_text(&instance))];
    let is_retired = match tx.get(Table::Nodes, &key, Lock::None)? {
        Some(row) => row.opt_text("withdrawal")? == Some(RETIRED),
        None => false,
    };
    let node = retire(tx, node_id, instance_uid)?;
    // Counted behind the write: no replica and no archive of it commits any more.
    let at = anchors::at_incarnation(tx, &node.instance)?;
    if at.ends > 0 && !confirms && !is_retired {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "{} sandboxes end with {instance_uid} of {node_id}, {} are restored from a replica \
                 and {} go back to their archive: ask again with confirm=true",
                at.ends, at.restores, at.pending
            ),
        );
    }
    Ok(NodeRetirement {
        node,
        ends: at.ends,
        restores: at.restores,
        pending: at.pending,
    })
}

/// How many retired incarnations one read names.
const UNSETTLED_PAGE: i64 = 256;

/// The retired incarnations that may still have an active anchor.
pub fn unsettled(tx: &mut dyn Tx) -> Result<RetiredIncarnations> {
    let rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Eq("unsettled", Value::Int(1)))
            .asc("node_id")
            .limit(UNSETTLED_PAGE),
    )?;
    let incarnations = rows.iter().map(|row| Ok(record_of(row)?.instance));
    Ok(RetiredIncarnations {
        incarnations: incarnations.collect::<Result<_>>()?,
    })
}

/// Ends the sandboxes of a page of the anchors at a retired incarnation, of which nothing is left,
/// under the cell's tenure. The incarnation is settled once no anchor is active at it.
///
/// Only a retirement is an operator's word that the host is gone. An incarnation that another one
/// replaced lost its guests too, and its node says so of each itself.
pub fn settle_retired(
    tx: &mut dyn Tx,
    node_id: &str,
    instance_uid: &str,
    request: &RetiredRunsRequest,
) -> Result<RetiredRunsSettled> {
    tenures::check_fence(tx, &request.cell_id, request.fence, None)?;
    let instance = super::uuid_text("instance", instance_uid)?;
    let key = [Value::text(node_id), Value::text(instance_text(&instance))];
    let Some(row) = tx.get(Table::Nodes, &key, Lock::Update)? else {
        return refuse(
            Refusal::NotFound,
            format!("no incarnation {instance_uid} of {node_id}"),
        );
    };
    if row.opt_text("withdrawal")? != Some(RETIRED) {
        return refuse(
            Refusal::LifecycleConflict,
            format!("incarnation {instance_uid} of {node_id} is not retired"),
        );
    }
    let record = record_of(&row)?;
    let page = anchors::end_lost(tx, &record.instance, request.after.as_deref())?;
    // A page passes over what another call holds: only an empty index settles.
    let settled = page.next.is_none() && !anchors::is_at(tx, &record.instance)?;
    if settled && row.int("unsettled")? == 1 {
        forget_notices(tx, &record.instance)?;
        let (last_contact_at, stamp) = (row.int("last_contact_at")?, row.int("stamp")?);
        tx.update(&row_of(
            &record,
            Some(RETIRED),
            false,
            last_contact_at,
            stamp,
        )?)?;
    }
    Ok(RetiredRunsSettled {
        ended: page.ended,
        waiting: page.waiting,
        next: page.next,
        settled,
    })
}

/// Records that evidence was taken from nodes, under the reap tenure's fence, and answers the
/// incarnations the registry does not admit. One batch is a fixed number of statements.
pub fn contacts(tx: &mut dyn Tx, request: &NodeContacts) -> Result<NodeContactsRecorded> {
    tenures::check_fence(tx, &request.cell_id, request.fence, None)?;
    let now = tx.now_ms()?;
    // Locked in the order of the key, so that two writers never wait in a circle.
    let instances = request.contacts.iter();
    let admitted = tx.pluck(
        &Select::from(Table::Nodes)
            .when(Cond::In(
                "instance_uid",
                instances
                    .map(|c| Value::text(instance_text(&c.instance.instance_uid)))
                    .collect(),
            ))
            .when(Cond::Eq("admitted", Value::Int(1)))
            .asc("node_id")
            .asc("instance_uid")
            .lock(Lock::Update),
        "instance_uid",
    )?;
    let mut observed = Vec::with_capacity(admitted.len());
    let mut not_admitted = Vec::new();
    for contact in &request.contacts {
        let instance = Value::text(instance_text(&contact.instance.instance_uid));
        if admitted.contains(&instance) {
            observed.push((instance, contact.observed_at.min(now)));
        } else {
            not_admitted.push(contact.instance.clone());
        }
    }
    heard(tx, &observed)?;
    Ok(NodeContactsRecorded { not_admitted })
}

/// When each of these incarnations was last heard of: what a decision about a silent node is
/// made from, since the feed does not carry it.
pub fn last_contacts(tx: &mut dyn Tx, query: &NodeContactQuery) -> Result<NodeContactStates> {
    let instances = query.instances.iter();
    let rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::In(
                "instance_uid",
                instances
                    .map(|i| Value::text(instance_text(&i.instance_uid)))
                    .collect(),
            ))
            .asc("node_id")
            .asc("instance_uid"),
    )?;
    let contacts = rows
        .iter()
        .map(|row| {
            Ok(NodeContactState {
                instance: record_of(row)?.instance,
                admitted: row.int("admitted")? == 1,
                last_contact_at: row.int("last_contact_at")?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(NodeContactStates { contacts })
}

/// How long a replaced incarnation stays in the registry.
pub const REPLACED_RETENTION_MS: i64 = 7 * 86_400_000;

/// Drops at most `limit` incarnations that another of their node replaced longer ago than the
/// retention and that nothing names any more; answers how many. An incarnation an operator
/// retired stays: its row is what keeps it from being admitted again.
pub fn prune(tx: &mut dyn Tx, limit: i64) -> Result<u64> {
    let before = tx.now_ms()?.saturating_sub(REPLACED_RETENTION_MS);
    let rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Eq("withdrawal", Value::text(REPLACED)))
            .when(Cond::Lt("updated_at", Value::Int(before)))
            .asc("updated_at")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked),
    )?;
    let mut dropped = 0;
    for row in rows {
        let [node, instance] = [row.text("node_id")?, row.text("instance_uid")?].map(Value::text);
        let owned = Select::from(Table::Anchors)
            .when(Cond::Eq("owner_node", node.clone()))
            .when(Cond::Eq("owner_instance", instance.clone()))
            .limit(1);
        let evacuated = Select::from(Table::Evacuations)
            .when(Cond::Eq("node_id", node))
            .when(Cond::Eq("instance_uid", instance))
            .limit(1);
        if tx.pluck(&owned, "sandbox_id")?.is_empty()
            && tx.pluck(&evacuated, "node_id")?.is_empty()
            && tx.delete(Table::Nodes, &row.key())?
        {
            dropped += 1;
        }
    }
    Ok(dropped)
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
        epoch: horizon.epoch,
        revision: u64::try_from(horizon.stamp).unwrap_or(0),
        nodes: rows.iter().map(record_of).collect::<Result<_>>()?,
    })
}

/// Node rows with a stamp after the cursor and at or below the horizon, in stamp order. A page
/// never ends inside a stamp; a page cut at its limit answers its last stamp as the next cursor;
/// a shorter page answers the horizon. A cursor of another history is answered with a reset and
/// no row.
pub fn watch(tx: &mut dyn Tx, after: &FeedMark, limit: i64) -> Result<NodeWatchBatch> {
    let Horizon {
        epoch,
        stamp: horizon,
    } = tx.horizon()?;
    let Some(after) = super::followed(after, &epoch, horizon) else {
        return Ok(NodeWatchBatch {
            epoch,
            reset: true,
            requested_after: after.revision,
            current_revision: 0,
            more: true,
            events: Vec::new(),
        });
    };
    let mut rows = tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Gt("stamp", Value::Int(after)))
            .when(Cond::Le("stamp", Value::Int(horizon)))
            .asc("stamp")
            .asc("node_id")
            .asc("instance_uid")
            .limit(limit),
    )?;
    let more = rows.len() as i64 >= limit;
    let cursor = if !more {
        horizon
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
        epoch,
        reset: false,
        requested_after: u64::try_from(after).unwrap_or(0),
        current_revision: u64::try_from(cursor).unwrap_or(0),
        more,
        events,
    })
}
