//! Evacuations: one row per node, for the incarnation it moves sandboxes off; the admin worker's
//! sweep records its progress and ends it. No sandbox path reads it.

use agentrun_internal_api::models::{
    Evacuation, EvacuationPage, EvacuationProgress, EvacuationStart, EvacuationState,
    NodeInstanceKey,
};

use super::{admitted, from_json, instance_text, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// Failures one evacuation keeps; past it, failures are counted as dropped.
pub const FAILURES_MAX: usize = 1024;

fn state_text(state: EvacuationState) -> &'static str {
    match state {
        EvacuationState::Running => "running",
        EvacuationState::Completed => "completed",
        EvacuationState::Incomplete => "incomplete",
        EvacuationState::Cancelled => "cancelled",
    }
}

fn row_of(e: &Evacuation) -> Result<Row> {
    Row::new(
        Table::Evacuations,
        vec![
            Value::text(&e.node_id),
            Value::text(instance_text(&e.instance_uid)),
            Value::text(state_text(e.state)),
            Value::Int(e.deadline_at),
            Value::text(to_json("evacuation", e)?),
        ],
    )
}

fn load(tx: &mut dyn Tx, node_id: &str, lock: Lock) -> Result<Option<Evacuation>> {
    tx.get(Table::Evacuations, &[Value::text(node_id)], lock)?
        .map(|row| row.text("body").and_then(|b| from_json("evacuation", b)))
        .transpose()
}

/// Starts an evacuation of one incarnation, or takes over the running one of the same
/// incarnation. A row of an earlier incarnation, or one that ended, is replaced.
pub fn start(tx: &mut dyn Tx, request: &EvacuationStart) -> Result<Evacuation> {
    let existing = load(tx, &request.node_id, Lock::Update)?;
    let node = NodeInstanceKey {
        node_id: request.node_id.clone(),
        instance_uid: request.instance_uid,
    };
    if !admitted(tx, &node)? {
        return refuse(
            Refusal::NotFound,
            format!(
                "incarnation {} of {} is not admitted",
                request.instance_uid, request.node_id
            ),
        );
    }
    let now = tx.now_ms()?;
    if let Some(mut e) = existing.clone()
        && e.state == EvacuationState::Running
        && e.instance_uid == request.instance_uid
    {
        if request.deadline_at > e.deadline_at {
            e.deadline_at = request.deadline_at;
            e.updated_at = now;
            tx.update(&row_of(&e)?)?;
        }
        return Ok(e);
    }
    let e = Evacuation {
        node_id: request.node_id.clone(),
        instance_uid: request.instance_uid,
        state: EvacuationState::Running,
        started_at: now,
        deadline_at: request.deadline_at,
        updated_at: now,
        started: 0,
        remaining: None,
        observed_at: None,
        failures: Vec::new(),
        failures_dropped: 0,
        admission_open_since: None,
        on_timeout: request.on_timeout,
    };
    if existing.is_some() {
        tx.update(&row_of(&e)?)?;
    } else {
        tx.insert(&row_of(&e)?)?;
    }
    Ok(e)
}

/// The evacuations still running, in node ID order.
pub fn list(tx: &mut dyn Tx, after: Option<&str>, limit: i64) -> Result<EvacuationPage> {
    let mut select = Select::from(Table::Evacuations)
        .when(Cond::Eq("state", Value::text("running")))
        .asc("node_id")
        .limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("node_id", Value::text(after)));
    }
    let rows = tx.select(&select)?;
    let evacuations = rows
        .iter()
        .map(|r| r.text("body").and_then(|b| from_json("evacuation", b)))
        .collect::<Result<Vec<Evacuation>>>()?;
    let next = if rows.len() as i64 >= limit {
        evacuations.last().map(|e| e.node_id.clone())
    } else {
        None
    };
    Ok(EvacuationPage { evacuations, next })
}

/// One node's evacuation.
pub fn get(tx: &mut dyn Tx, node_id: &str) -> Result<Evacuation> {
    match load(tx, node_id, Lock::None)? {
        Some(e) => Ok(e),
        None => refuse(Refusal::NotFound, format!("no evacuation of {node_id}")),
    }
}

/// Ends a running evacuation as cancelled; one that ended stays as it is.
pub fn cancel(tx: &mut dyn Tx, node_id: &str) -> Result<Evacuation> {
    let Some(mut e) = load(tx, node_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no evacuation of {node_id}"));
    };
    if e.state != EvacuationState::Running {
        return Ok(e);
    }
    e.state = EvacuationState::Cancelled;
    e.updated_at = tx.now_ms()?;
    tx.update(&row_of(&e)?)?;
    Ok(e)
}

/// Records what a sweep did, and ends the evacuation when the sweep says so.
pub fn progress(tx: &mut dyn Tx, node_id: &str, p: &EvacuationProgress) -> Result<Evacuation> {
    let Some(mut e) = load(tx, node_id, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no evacuation of {node_id}"));
    };
    if e.instance_uid != p.instance_uid {
        return refuse(
            Refusal::LifecycleConflict,
            "the evacuation is of another incarnation",
        );
    }
    let mut failures = p.failures.clone();
    let mut dropped = p.failures_dropped;
    failures.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
    if failures.len() > FAILURES_MAX {
        dropped = dropped.saturating_add((failures.len() - FAILURES_MAX) as u64);
        failures.truncate(FAILURES_MAX);
    }
    if e.state != EvacuationState::Running {
        let repeat = e.state == p.state && e.observed_at == p.observed_at && e.failures == failures;
        return if repeat {
            Ok(e)
        } else {
            refuse(Refusal::LifecycleConflict, "the evacuation has ended")
        };
    }
    // A sweep that lost its tenure looked before the one that has it.
    if p.observed_at < e.observed_at {
        return Ok(e);
    }
    e.state = p.state;
    e.started = e.started.max(p.started);
    e.remaining = p.remaining;
    e.observed_at = p.observed_at;
    e.failures = failures;
    e.failures_dropped = dropped;
    e.admission_open_since = p.admission_open_since;
    e.updated_at = tx.now_ms()?;
    tx.update(&row_of(&e)?)?;
    Ok(e)
}
