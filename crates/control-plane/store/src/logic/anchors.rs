//! The anchor rows: running the seven transitions inside a call's transaction with what each
//! transition owes (references, releases, notices, the handoff recovery), and the anchor reads.

use agentrun_internal_api::models::{
    ActiveAnchorExpectation, AnchorCommand, AnchorExpectation, AnchorStateQuery, AnchorStates,
    AnchorWrite, ArchivedAnchorCounts, DeleteAnchorCommand, DeletedReason, NodeAnchorFence,
    NodeInstanceKey, SandboxAnchor, SandboxAnchorSnapshot, TenantArchivedCount,
};

use super::{
    admitted, artifacts, bears_tag, from_json, handoffs, instance_text, node_key, nodes, notices,
    sandbox_parts, tenancy, tenures, to_json,
};
use crate::anchor::{self, Command, Context, Decision, Refused};

use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, invariant, refuse};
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
        .map(|row| of_row(&row))
        .transpose()
}

/// Whether `node` holds the sandbox: the anchor names its instance as the owner, or there is no
/// anchor and the sandbox's ID bears its tag. An archived sandbox is on no node.
pub fn holds(tx: &mut dyn Tx, sandbox_id: &str, node: &NodeInstanceKey) -> Result<bool> {
    let held = match load(tx, sandbox_id, Lock::Share)? {
        Some(SandboxAnchor::ActiveAnchor(a)) => a.owner == *node,
        Some(_) => false,
        None => {
            let (_, tag) = sandbox_parts(sandbox_id)?;
            bears_tag(tx, &node.node_id, &tag)?
        }
    };
    Ok(held && admitted(tx, node)?)
}

/// The anchor a row holds. One that no transition writes is a defect, and is used for nothing: its
/// owner or its archive could be another sandbox's.
pub fn of_row(row: &Row) -> Result<SandboxAnchor> {
    let anchor: SandboxAnchor = from_json("anchor", row.text("body")?)?;
    let sandbox_id = row.text("sandbox_id")?;
    let written = row_of(sandbox_id, row.text("tenant_id")?, &anchor, 0)?;
    for column in [
        "state",
        "tenancy",
        "owner_node",
        "owner_instance",
        "pending",
        "replicated",
    ] {
        if written.at(column)? != row.at(column)? {
            return invariant(
                "anchor",
                format!("{sandbox_id}: its {column} is not its document's"),
            );
        }
    }
    let (sandbox, tenant) = match &anchor {
        SandboxAnchor::ActiveAnchor(a) => (&a.sandbox_id, &a.tenant_id),
        SandboxAnchor::ArchivedAnchor(a) => (&a.sandbox_id, &a.tenant_id),
        SandboxAnchor::DeletedAnchor(a) => (&a.sandbox_id, &a.tenant_id),
    };
    if sandbox != sandbox_id || tenant != row.text("tenant_id")? {
        return invariant("anchor", format!("{sandbox_id}: it is of another sandbox"));
    }
    if let SandboxAnchor::ActiveAnchor(a) = &anchor
        && a.pending.is_some()
        && a.replica.is_some()
    {
        return invariant(
            "anchor",
            format!("{sandbox_id}: it restores and holds a replica"),
        );
    }
    Ok(anchor)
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
        // An archive whose restore is owed stands with the replicas of its lost owner.
        SandboxAnchor::ArchivedAnchor(a) if a.resume_wanted == Some(true) => {
            ("archived", Some(&a.source), false, true, None)
        }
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
            Value::opt_text(anchor::inline_policy(anchor)),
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

/// Writes the next anchor and what the change owes: an anchor comes to hold only a ready
/// checkpoint of its own sandbox, the references it holds move with it, and every recovery checkpoint it lets go is released, its release owed as a node notice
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
            require_recovery(tx, id, sandbox_id, tenant_id, next)?;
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
        // An artifact that is no recovery checkpoint of this sandbox is somebody's, and stays.
        let mut own = false;
        if let Some(a) = artifacts::load(tx, id, Lock::None, false)? {
            let recovery = a.record.recovery.as_ref();
            own = recovery.is_some_and(|r| r.sandbox_id == sandbox_id);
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
            // A node that was retired keeps nothing and answers nobody.
            if Some(&node) == new_owner.as_ref() || !nodes::admitted(tx, &node)? {
                continue;
            }
            notices::owe_release(tx, id, &node, tenant_id)?;
        }
        if own {
            artifacts::release_if_unreferenced(tx, id)?;
        }
    }
    Ok(())
}

/// Checks that the artifact an anchor comes to hold is what a resume of this sandbox restores: a
/// ready checkpoint of its own, of the anchor's run or one before it.
fn require_recovery(
    tx: &mut dyn Tx,
    artifact_id: &str,
    sandbox_id: &str,
    tenant_id: &str,
    next: Option<&SandboxAnchor>,
) -> Result<()> {
    let wrong = |what: &str| {
        tracing::error!(
            sandbox = sandbox_id,
            artifact = artifact_id,
            what,
            "an anchor would hold an artifact that is not its checkpoint"
        );
        refuse(
            Refusal::LifecycleConflict,
            format!("the anchor's artifact {artifact_id} {what}"),
        )
    };
    let Some(artifact) = artifacts::load(tx, artifact_id, Lock::Update, false)? else {
        return wrong("is not registered");
    };
    let record = &artifact.record;
    if !matches!(artifact.state.as_str(), "ready" | artifacts::HELD) {
        return wrong("is not ready");
    }
    if record.tenant_id != tenant_id {
        return wrong("is another tenant's");
    }
    let Some(recovery) = &record.recovery else {
        return wrong("is no recovery checkpoint");
    };
    if recovery.sandbox_id != sandbox_id {
        return wrong("is another sandbox's");
    }
    if next
        .is_some_and(|next| tenancy(&recovery.tenancy).is_ok_and(|t| t > anchor::tenancy_of(next)))
    {
        return wrong("is of a later run");
    }
    match next {
        Some(SandboxAnchor::ArchivedAnchor(a))
            if a.artifact_id == artifact_id
                && record.manifest_digest.as_ref() != Some(&a.manifest_digest) =>
        {
            wrong("has another manifest")
        }
        _ => Ok(()),
    }
}

/// Whether what a probe found at `probed_at` still says something of its node at `now`.
pub fn is_fresh(probed_at: i64, now: i64) -> bool {
    (now - PROBE_FRESH_MS..=now + PROBE_FRESH_MS).contains(&probed_at)
}

/// Checks the evidence a lost-node reap's Delete carries, in the transaction: the tenure is
/// current, the probe at most 5 s old at the transaction's read, the incarnation still admitted,
/// and `last_contact_at` the value the decision saw. The evidence is about one node and about time,
/// so the sandbox is that node's and its deadline has passed.
fn check_reap(
    tx: &mut dyn Tx,
    sandbox_id: &str,
    current: Option<&SandboxAnchor>,
    command: &DeleteAnchorCommand,
    fence: &NodeAnchorFence,
) -> Result<()> {
    if command.reason != DeletedReason::Expired {
        return refuse(
            Refusal::InvalidRequest,
            "a lost node's evidence deletes an expired sandbox alone",
        );
    }
    tenures::check_fence(tx, &fence.cell_id, fence.reap_fence, None)?;
    let row = tx.get(Table::Nodes, &node_key(&fence.instance), Lock::Share)?;
    let now = tx.now_ms()?;
    let (on_node, expires_at) = match current {
        Some(SandboxAnchor::ActiveAnchor(a)) => (
            a.owner == fence.instance,
            command.expires_at.max(a.expires_at),
        ),
        Some(SandboxAnchor::ArchivedAnchor(_)) => {
            return refuse(
                Refusal::LifecycleConflict,
                "an archived sandbox is on no node",
            );
        }
        // What is deleted already the command itself refuses.
        Some(SandboxAnchor::DeletedAnchor(_)) => return Ok(()),
        // A sandbox that never moved has no anchor: its ID names its node.
        None => {
            let (_, tag) = sandbox_parts(sandbox_id)?;
            let own = bears_tag(tx, &fence.instance.node_id, &tag)?;
            (own, command.expires_at)
        }
    };
    if !on_node {
        return refuse(
            Refusal::LifecycleConflict,
            "the evidence is about another node than the sandbox's",
        );
    }
    if expires_at > now {
        return refuse(
            Refusal::LifecycleConflict,
            "the sandbox's deadline has not passed",
        );
    }
    if !is_fresh(fence.probe.probed_at, now) {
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
            check_reap(tx, sandbox_id, current.as_ref(), c, fence)?;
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
    let mut anchors = Vec::with_capacity(rows.len());
    for row in rows {
        anchors.extend(super::readable(
            "anchor",
            row.text("sandbox_id")?,
            of_row(row),
        )?);
    }
    Ok(SandboxAnchorSnapshot {
        anchors,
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

/// The anchors that hold a replica of one incarnation's runs, and the archives that such a
/// replica became when its restore was taken back.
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

/// The rows of the anchors at `node`: those active there, and the archives whose restore after its
/// loss is owed.
fn of_owner(node: &NodeInstanceKey) -> Select {
    Select::from(Table::Anchors)
        .when(Cond::Eq("owner_node", Value::text(&node.node_id)))
        .when(Cond::Eq(
            "owner_instance",
            Value::text(instance_text(&node.instance_uid)),
        ))
}

/// Whether an anchor is active at `node`.
pub fn is_at(tx: &mut dyn Tx, node: &NodeInstanceKey) -> Result<bool> {
    let one = (of_owner(node).when(Cond::Eq("state", Value::text("active")))).limit(1);
    Ok(!tx.pluck(&one, "sandbox_id")?.is_empty())
}

/// How many sandboxes are active at an incarnation, by what its loss does to them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtIncarnation {
    /// Nothing is left of them.
    pub ends: u64,
    /// Their replica is restored.
    pub restores: u64,
    /// Their restore there was not confirmed: they go back to their archive.
    pub pending: u64,
}

/// Counts the sandboxes active at `node`.
pub fn at_incarnation(tx: &mut dyn Tx, node: &NodeInstanceKey) -> Result<AtIncarnation> {
    let mut count = |pending: i64, replicated: i64| -> Result<u64> {
        let mut filter = of_owner(node).filter;
        filter.push(Cond::Eq("state", Value::text("active")));
        filter.push(Cond::Eq("pending", Value::Int(pending)));
        filter.push(Cond::Eq("replicated", Value::Int(replicated)));
        Ok(u64::try_from(tx.count(Table::Anchors, &filter)?).unwrap_or(0))
    };
    Ok(AtIncarnation {
        ends: count(0, 0)?,
        restores: count(0, 1)?,
        pending: count(1, 0)?,
    })
}

/// What a page of the anchors of a lost incarnation came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LostPage {
    /// The sandboxes that ended.
    pub ended: u64,
    /// Those that wait for a restore, or for the end of one there.
    pub waiting: u64,
    /// Where the page that follows starts; none where this is the last.
    pub next: Option<String>,
}

/// How many anchors of a lost incarnation one transaction settles.
const LOST_PAGE: i64 = 64;

/// Ends the sandboxes of a page of the anchors active at `node`, which was retired: those that no
/// restore brings back. A sandbox with a replica waits for its restore, and one whose restore on
/// `node` was not confirmed goes back to its archive.
pub fn end_lost(tx: &mut dyn Tx, node: &NodeInstanceKey, after: Option<&str>) -> Result<LostPage> {
    let mut select = (of_owner(node).when(Cond::Eq("state", Value::text("active"))))
        .asc("sandbox_id")
        .limit(LOST_PAGE)
        .lock(Lock::UpdateSkipLocked);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    let rows = tx.select(&select)?;
    let mut page = LostPage::default();
    if rows.len() as i64 >= LOST_PAGE {
        let last = rows.last().map(|row| row.text("sandbox_id"));
        page.next = last.transpose()?.map(str::to_owned);
    }
    for row in &rows {
        let sandbox_id = row.text("sandbox_id")?;
        let read = super::readable("anchor", sandbox_id, of_row(row))?;
        let Some(SandboxAnchor::ActiveAnchor(active)) = read else {
            page.waiting += 1;
            continue;
        };
        let waits = match &active.replica {
            Some(replica) => can_be_restored(tx, &replica.artifact_id)?,
            None => active.pending.is_some(),
        };
        if waits {
            page.waiting += 1;
            continue;
        }
        let end = Command::Delete(anchor::Delete {
            expect: AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
                kind: Default::default(),
                owner: active.owner.clone(),
                tenancy: active.tenancy.clone(),
            }),
            reason: DeletedReason::HostLost,
            operation_id: None,
            source: None,
            restore_spec: None,
            expires_at: active.expires_at,
        });
        let current = Some(SandboxAnchor::ActiveAnchor(active));
        match execute_on(tx, sandbox_id, current, &end, Caller::default())? {
            Ok(_) => {
                page.ended += 1;
                tracing::info!(sandbox_id, node = %node.node_id, "a sandbox ended with its host");
            }
            Err(refused) => {
                let (refusal, message) = refusal_of(refused);
                return refuse(refusal, message);
            }
        }
    }
    Ok(page)
}

/// Whether a restore of `artifact_id` may still come: its objects are at an origin, or a node that
/// keeps a copy of them has not left.
fn can_be_restored(tx: &mut dyn Tx, artifact_id: &str) -> Result<bool> {
    let Some(artifact) = artifacts::load(tx, artifact_id, Lock::None, false)? else {
        return Ok(false);
    };
    if artifact.state != artifacts::HELD {
        return Ok(artifact.state == "ready");
    }
    for holder in artifact.record.held.iter().flat_map(|held| &held.holders) {
        if nodes::admitted(tx, &holder.node_id)? {
            return Ok(true);
        }
    }
    Ok(false)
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
