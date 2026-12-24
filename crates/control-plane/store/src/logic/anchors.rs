//! The anchor rows: running the seven transitions inside a call's transaction with what each
//! transition owes (references, releases, notices, the handoff recovery), and the anchor reads.

use agentrun_internal_api::models::{
    AnchorCommand, AnchorStateQuery, AnchorStates, AnchorWrite, ArchivedAnchorCounts,
    NodeAnchorFence, NodeInstanceKey, SandboxAnchor, SandboxAnchorSnapshot, TenantArchivedCount,
};

use super::{
    admitted, artifacts, bears_tag, from_json, handoffs, instance_text, node_key, notices,
    sandbox_parts, tenancy, tenures, to_json,
};
use crate::anchor::{self, Command, Context, Decision, Refused};

use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// How fresh a probe a lost-node reap carries must be at the transaction's read.
pub const PROBE_FRESH_MS: i64 = 5_000;

/// What one command did.
#[derive(Clone, Debug, PartialEq)]
pub struct Executed {
    /// The anchor after the command (`None`: no anchor).
    pub anchor: Option<SandboxAnchor>,
    /// The anchor the command replaced; `None` where there was none and on a replay.
    pub replaced: Option<SandboxAnchor>,
    /// The command was an exact replay.
    pub replay: bool,
}

/// One anchor, locked as asked.
pub fn load(tx: &mut dyn Tx, sandbox_id: &str, lock: Lock) -> Result<Option<SandboxAnchor>> {
    tx.get(Table::Anchors, &[Value::text(sandbox_id)], lock)?
        .map(|row| row.text("body").and_then(|b| from_json("anchor", b)))
        .transpose()
}

fn row_of(sandbox_id: &str, tenant_id: &str, anchor: &SandboxAnchor, now: i64) -> Result<Row> {
    let (state, owner, pending, replicated, written_at) = match anchor {
        SandboxAnchor::ActiveAnchor(a) => (
            "active",
            Some(&a.owner),
            a.pending.is_some(),
            a.replica.is_some(),
            None,
        ),
        SandboxAnchor::ArchivedAnchor(_) => ("archived", None, false, false, None),
        SandboxAnchor::DeletedAnchor(_) => ("deleted", None, false, false, Some(now)),
    };
    Row::new(
        Table::Anchors,
        vec![
            Value::text(sandbox_id),
            Value::text(tenant_id),
            Value::text(state),
            Value::Int(anchor::tenancy_of(anchor)),
            Value::opt_text(owner.map(|o| o.node_id.clone())),
            Value::opt_text(owner.map(|o| instance_text(&o.instance_uid))),
            Value::from(pending),
            Value::from(replicated),
            Value::opt_int(written_at),
            Value::Int(now),
            Value::text(to_json("anchor", anchor)?),
        ],
    )
}

/// What a command's caller is, for the context the transition reads.
#[derive(Clone, Debug, Default)]
pub struct Caller<'a> {
    /// The node incarnation that sends the command, if it is a node's.
    pub node: Option<&'a NodeInstanceKey>,
}

/// Runs one command on the anchor of `sandbox_id`, which the call locks first.
pub fn execute(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    command: &Command,
    caller: Caller<'_>,
) -> Result<std::result::Result<Executed, Refused>> {
    let current = load(tx, sandbox_id, Lock::Update)?;
    execute_on(tx, sandbox_id, current, command, caller)
}

/// Runs one command on an anchor the call already holds locked.
pub fn execute_on(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    current: Option<SandboxAnchor>,
    command: &Command,
    caller: Caller<'_>,
) -> Result<std::result::Result<Executed, Refused>> {
    let decided = match decide(tx, sandbox_id, current.as_ref(), command, caller)? {
        Ok(d) => d,
        Err(refused) => return Ok(Err(refused)),
    };
    Ok(Ok(commit(tx, sandbox_id, current, decided, command)?))
}

/// A transition's decision with what it was judged on.
#[derive(Clone, Debug)]
pub struct Decided {
    pub decision: Decision,
    pub context: Context,
}

/// Judges one command against the anchor the call holds, reading the fences it needs; writes
/// nothing.
pub fn decide(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    current: Option<&SandboxAnchor>,
    command: &Command,
    caller: Caller<'_>,
) -> Result<std::result::Result<Decided, Refused>> {
    let (tenant_id, tag) = sandbox_parts(sandbox_id)?;
    let handoff = handoffs::exists(tx, sandbox_id)?;
    let (caller_bears_tag, caller_withdrawn) = match caller.node {
        Some(node) => (bears_tag(tx, &node.node_id, &tag)?, !admitted(tx, node)?),
        None => (false, false),
    };
    let owner_withdrawn = match command {
        Command::Resume(r) => match &r.replica_of {
            Some(old) => !admitted(tx, old)?,
            None => false,
        },
        _ => false,
    };
    let now = tx.now_ms()?;
    let context = Context {
        now,
        sandbox_id: sandbox_id.to_owned(),
        tenant_id,
        caller_bears_tag,
        caller_withdrawn,
        owner_withdrawn,
        handoff,
    };
    Ok(anchor::apply(current, command, &context).map(|decision| Decided { decision, context }))
}

/// Writes a decision: a replay writes nothing; a write moves the anchor and what it owes.
pub fn commit(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    current: Option<SandboxAnchor>,
    decided: Decided,
    command: &Command,
) -> Result<Executed> {
    let next = match decided.decision {
        Decision::Replay => {
            return Ok(Executed {
                anchor: current,
                replaced: None,
                replay: true,
            });
        }
        Decision::Write(next) => next,
    };
    write(
        tx,
        sandbox_id,
        &decided.context.tenant_id,
        current.as_ref(),
        next.as_ref(),
    )?;
    if let (Command::Delete(_), true) = (command, decided.context.handoff) {
        handoffs::end_on_delete(tx, sandbox_id)?;
    }
    Ok(Executed {
        anchor: next,
        replaced: current,
        replay: false,
    })
}

/// Writes the next anchor and what the change owes: the references the anchor holds move with
/// it, and every recovery checkpoint it lets go is released, its release owed as a node notice
/// to every node that keeps a copy of it except the new owner.
pub fn write(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    tenant_id: &str,
    current: Option<&SandboxAnchor>,
    next: Option<&SandboxAnchor>,
) -> Result<()> {
    let now = tx.now_ms()?;
    match (current, next) {
        (_, Some(next)) => {
            let row = row_of(sandbox_id, tenant_id, next, now)?;
            if current.is_some() {
                tx.update(&row)?;
            } else {
                tx.insert(&row)?;
            }
        }
        (Some(_), None) => {
            tx.delete(Table::Anchors, &[Value::text(sandbox_id)])?;
        }
        (None, None) => {}
    }
    let before = anchor::held_artifacts(current);
    let after = anchor::held_artifacts(next);
    let holder = artifacts::anchor_holder(sandbox_id);
    for id in &after {
        if !before.contains(id) {
            artifacts::add_ref(tx, id, &holder, artifacts::refs::ANCHOR)?;
        }
    }
    let new_owner = anchor::owner_of(next).map(|o| o.node_id.clone());
    for id in &before {
        if after.contains(id) {
            continue;
        }
        artifacts::drop_ref(tx, id, &holder)?;
        let mut keepers: Vec<String> = Vec::new();
        if let Some(a) = artifacts::load(tx, id, Lock::None, false)? {
            if let Some(origin) = &a.record.origin {
                keepers.push(origin.node_id.clone());
            }
            if let Some(held) = &a.record.held {
                keepers.extend(held.holders.iter().map(|h| h.node_id.clone()));
            }
        }
        match current {
            Some(SandboxAnchor::ArchivedAnchor(a)) => keepers.push(a.source.node_id.clone()),
            Some(SandboxAnchor::ActiveAnchor(a)) => {
                if let Some(p) = &a.pending {
                    keepers.push(p.source.node_id.clone());
                }
                if a.replica.as_ref().is_some_and(|r| &r.artifact_id == id) {
                    keepers.push(a.owner.node_id.clone());
                }
            }
            _ => {}
        }
        keepers.sort();
        keepers.dedup();
        for node in keepers {
            if Some(&node) == new_owner.as_ref() {
                continue;
            }
            notices::owe_release(tx, id, &node, tenant_id)?;
        }
        artifacts::release_if_unreferenced(tx, id)?;
    }
    Ok(())
}

/// Checks the evidence a lost-node reap's Delete carries, in the transaction: the tenure is
/// current, the probe at most 5 s old at the transaction's read, the incarnation still admitted,
/// and `last_contact_at` the value the decision saw.
fn check_reap_fence(tx: &mut dyn Tx, fence: &NodeAnchorFence) -> Result<()> {
    tenures::check_fence(tx, &fence.cell_id, fence.reap_fence, None)?;
    let row = tx.get(Table::Nodes, &node_key(&fence.instance), Lock::Share)?;
    let now = tx.now_ms()?;
    if fence.probe.probed_at < now - PROBE_FRESH_MS || fence.probe.probed_at > now + PROBE_FRESH_MS
    {
        return refuse(
            Refusal::LifecycleConflict,
            "the probe is not fresh at the transaction's time",
        );
    }
    let Some(row) = row else {
        return refuse(
            Refusal::LifecycleConflict,
            "the incarnation is not registered",
        );
    };
    if row.int("admitted")? != 1 {
        return refuse(Refusal::LifecycleConflict, "the incarnation is withdrawn");
    }
    if row.int("last_contact_at")? != fence.last_contact_at {
        return refuse(
            Refusal::LifecycleConflict,
            "the node's contact moved since the decision",
        );
    }
    Ok(())
}

fn refusal_of(refused: Refused) -> (Refusal, &'static str) {
    match refused {
        Refused::Superseded => (
            Refusal::AnchorSuperseded,
            "the anchor is not the one the command expects",
        ),
        Refused::Deleted => (Refusal::Gone, "the sandbox is deleted"),
        Refused::Stale => (Refusal::AnchorSuperseded, "the anchor holds a later round"),
        Refused::Pending => (Refusal::LifecycleConflict, "a resume is pending"),
        Refused::Overflow => (Refusal::LifecycleConflict, "the tenancy would overflow"),
        Refused::LeaseOver => (Refusal::LifecycleConflict, "the lease has already passed"),
    }
}

/// The transition command of a wire anchor command.
pub fn command_of(command: &AnchorCommand) -> Result<Command> {
    Ok(match command {
        AnchorCommand::ResumeAnchorCommand(c) => Command::Resume(anchor::Resume {
            expect_artifact_id: c.expect_artifact_id.clone(),
            expect_tenancy: tenancy(&c.expect_tenancy)?,
            target: c.target.clone(),
            operation_id: c.operation_id,
            lease_until: c.lease_until,
            replica_of: c.replica_of.clone(),
            via_handoff: false,
        }),
        AnchorCommand::RevertAnchorCommand(c) => Command::Revert(anchor::Settle {
            owner: c.owner.clone(),
            tenancy: tenancy(&c.tenancy)?,
            operation_id: c.operation_id,
            via_handoff: false,
        }),
        AnchorCommand::ConfirmAnchorCommand(c) => Command::Confirm(anchor::Settle {
            owner: c.owner.clone(),
            tenancy: tenancy(&c.tenancy)?,
            operation_id: c.operation_id,
            via_handoff: false,
        }),
        AnchorCommand::DeleteAnchorCommand(c) => Command::Delete(anchor::Delete {
            expect: c.expect.clone(),
            reason: c.reason,
            operation_id: c.operation_id,
            source: c.source.clone(),
            restore_spec: c.restore_spec.clone(),
            expires_at: c.expires_at,
        }),
    })
}

/// Applies one anchor command conditional on the anchor it expects.
pub fn put(tx: &mut dyn Tx, sandbox_id: &str, command: &AnchorCommand) -> Result<AnchorWrite> {
    sandbox_parts(sandbox_id)?;
    let current = load(tx, sandbox_id, Lock::Update)?;
    let transition = command_of(command)?;
    if let AnchorCommand::DeleteAnchorCommand(c) = command {
        let replay = matches!(
            (&current, c.operation_id),
            (Some(SandboxAnchor::DeletedAnchor(d)), Some(op)) if d.operation_id == Some(op)
        );
        if let (Some(fence), false) = (&c.node_fence, replay) {
            check_reap_fence(tx, fence)?;
        }
    }
    // A Revert while a handoff recovery exists is the recovery's: it keeps the recovery row.
    match execute_on(tx, sandbox_id, current, &transition, Caller::default())? {
        Ok(executed) => {
            let Some(anchor) = executed.anchor else {
                return crate::error::invariant("anchor", "a command left no anchor");
            };
            Ok(AnchorWrite {
                anchor,
                replaced: executed.replaced,
            })
        }
        Err(refused) => {
            let (refusal, message) = refusal_of(refused);
            refuse(refusal, message)
        }
    }
}

/// Reads one anchor or tombstone.
pub fn get(tx: &mut dyn Tx, sandbox_id: &str) -> Result<SandboxAnchor> {
    match load(tx, sandbox_id, Lock::None)? {
        Some(anchor) => Ok(anchor),
        None => refuse(Refusal::NotFound, format!("no anchor for {sandbox_id}")),
    }
}

/// The page of the anchors `rows` holds, which were read with `limit`.
fn page_of(rows: &[Row], limit: i64) -> Result<SandboxAnchorSnapshot> {
    let full = rows.len() as i64 >= limit;
    let last = rows.last().filter(|_| full);
    Ok(SandboxAnchorSnapshot {
        anchors: rows
            .iter()
            .map(|r| r.text("body").and_then(|b| from_json("anchor", b)))
            .collect::<Result<_>>()?,
        next: last
            .map(|r| r.text("sandbox_id").map(str::to_owned))
            .transpose()?,
    })
}

/// The anchors whose resume is still pending, in sandbox ID order after `after`.
pub fn pending(tx: &mut dyn Tx, after: Option<&str>, limit: i64) -> Result<SandboxAnchorSnapshot> {
    let mut select = Select::from(Table::Anchors)
        .when(Cond::Eq("pending", Value::Int(1)))
        .asc("sandbox_id")
        .limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    page_of(&tx.select(&select)?, limit)
}

/// The anchors that hold a replica of one incarnation's runs.
pub fn replicated(
    tx: &mut dyn Tx,
    node_id: &str,
    instance_uid: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<SandboxAnchorSnapshot> {
    let instance = super::uuid_text("instance", instance_uid)?;
    let mut select = Select::from(Table::Anchors)
        .when(Cond::Eq("replicated", Value::Int(1)))
        .when(Cond::Eq("owner_node", Value::text(node_id)))
        .when(Cond::Eq(
            "owner_instance",
            Value::text(instance_text(&instance)),
        ))
        .asc("sandbox_id")
        .limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    page_of(&tx.select(&select)?, limit)
}

/// One tenant's archived anchors, in sandbox ID order.
pub fn archived(
    tx: &mut dyn Tx,
    tenant_id: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<SandboxAnchorSnapshot> {
    let mut select = Select::from(Table::Anchors)
        .when(Cond::Eq("tenant_id", Value::text(tenant_id)))
        .when(Cond::Eq("state", Value::text("archived")))
        .asc("sandbox_id")
        .limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    page_of(&tx.select(&select)?, limit)
}

/// Each tenant's count of archived anchors.
pub fn archived_counts(tx: &mut dyn Tx) -> Result<ArchivedAnchorCounts> {
    let counts = tx.count_by(
        Table::Anchors,
        "tenant_id",
        &[Cond::Eq("state", Value::text("archived"))],
    )?;
    Ok(ArchivedAnchorCounts {
        tenants: counts
            .into_iter()
            .filter_map(|(tenant, count)| match tenant {
                Value::Text(t) if count > 0 => Some(TenantArchivedCount {
                    tenant_id: t,
                    archived: u64::try_from(count).unwrap_or(0),
                }),
                _ => None,
            })
            .collect(),
    })
}

/// Which of the named sandboxes are archived and which have ended.
pub fn states(tx: &mut dyn Tx, query: &AnchorStateQuery) -> Result<AnchorStates> {
    let ids: Vec<Value> = query.sandbox_ids.iter().map(Value::text).collect();
    let rows = tx.select(
        &Select::from(Table::Anchors)
            .when(Cond::In("sandbox_id", ids))
            .asc("sandbox_id"),
    )?;
    let mut out = AnchorStates {
        archived: Vec::new(),
        ended: Vec::new(),
    };
    for row in rows {
        match row.text("state")? {
            "archived" => out.archived.push(row.text("sandbox_id")?.to_owned()),
            "deleted" => out.ended.push(row.text("sandbox_id")?.to_owned()),
            _ => {}
        }
    }
    Ok(out)
}

/// Drops tombstones written longer ago than the retention, in bounded steps.
pub fn prune(tx: &mut dyn Tx, retention_ms: i64, limit: i64) -> Result<u64> {
    let now = tx.now_ms()?;
    let rows = tx.select(
        &Select::from(Table::Anchors)
            .when(Cond::NotNull("written_at"))
            .when(Cond::Lt(
                "written_at",
                Value::Int(now.saturating_sub(retention_ms)),
            ))
            .asc("written_at")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked),
    )?;
    let mut pruned = 0u64;
    for row in rows {
        if row.text("state")? == "deleted" && tx.delete(Table::Anchors, &row.key())? {
            pruned += 1;
        }
    }
    Ok(pruned)
}
