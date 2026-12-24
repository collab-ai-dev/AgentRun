//! The anchor and its seven transitions: Archive, Resume, Revert, Confirm, Delete, Replicate and
//! Release, and no others.
//!
//! Each transition is a pure function of the anchor the store holds and the command, so every
//! backend runs the same function. No command is stored: the store computes the result from the
//! anchor it holds, and a result equal to that anchor is a replay that writes nothing. Fences are
//! checked after the replay test.

use agentrun_identity::Uuid;
use agentrun_internal_api::models::{
    self, ActiveAnchor, AnchorExpectation, AnchorReplica, ArchivedAnchor, DeletedAnchor,
    DeletedReason, NodeInstanceKey, PendingRestore, ResumeMode, SandboxAnchor, SandboxRestoreSpec,
};

/// What the store knows beside the anchor when it judges a command, read in the same transaction.
#[derive(Clone, Debug)]
pub struct Context {
    /// The transaction's time.
    pub now: i64,
    /// The sandbox.
    pub sandbox_id: String,
    /// The tenant in the sandbox ID.
    pub tenant_id: String,
    /// The caller is the node bound to the tag in the sandbox ID (the birth node).
    pub caller_bears_tag: bool,
    /// The caller's incarnation is withdrawn.
    pub caller_withdrawn: bool,
    /// The anchor's owner incarnation is withdrawn (the evidence a replica restore needs).
    pub owner_withdrawn: bool,
    /// A handoff recovery exists for the sandbox.
    pub handoff: bool,
}

/// The archive commit's command.
#[derive(Clone, Debug)]
pub struct Archive {
    pub caller: NodeInstanceKey,
    pub tenancy: i64,
    pub artifact_id: String,
    pub manifest_digest: String,
    pub resume_mode: ResumeMode,
    pub restore_spec: SandboxRestoreSpec,
    pub expires_at: i64,
}

/// A resume: an archived resume, a handoff's assignment, or a replica restore.
#[derive(Clone, Debug)]
pub struct Resume {
    pub expect_artifact_id: String,
    pub expect_tenancy: i64,
    pub target: NodeInstanceKey,
    pub operation_id: Uuid,
    pub lease_until: i64,
    /// A replica restore names the old owner.
    pub replica_of: Option<NodeInstanceKey>,
    /// The handoff recovery's own assignment.
    pub via_handoff: bool,
}

/// The exact pending assignment a Revert or a Confirm settles.
#[derive(Clone, Debug)]
pub struct Settle {
    pub owner: NodeInstanceKey,
    pub tenancy: i64,
    pub operation_id: Uuid,
    /// The handoff recovery's own settlement.
    pub via_handoff: bool,
}

/// A Delete: the tombstone.
#[derive(Clone, Debug)]
pub struct Delete {
    pub expect: AnchorExpectation,
    pub reason: DeletedReason,
    pub operation_id: Option<Uuid>,
    pub source: Option<NodeInstanceKey>,
    pub restore_spec: Option<SandboxRestoreSpec>,
    pub expires_at: i64,
}

/// The owner's replica commit.
#[derive(Clone, Debug)]
pub struct Replicate {
    pub caller: NodeInstanceKey,
    pub tenancy: i64,
    pub round: i64,
    pub artifact_id: String,
    pub manifest_digest: String,
    pub resume_mode: ResumeMode,
    pub restore_spec: SandboxRestoreSpec,
    pub expires_at: i64,
}

/// The owner's release of its replica.
#[derive(Clone, Debug)]
pub struct Release {
    pub caller: NodeInstanceKey,
    pub tenancy: i64,
}

/// One of the seven commands.
#[derive(Clone, Debug)]
pub enum Command {
    Archive(Archive),
    Resume(Resume),
    Revert(Settle),
    Confirm(Settle),
    Delete(Delete),
    Replicate(Replicate),
    Release(Release),
}

/// What a command does to the anchor. A decision lives for one transition and is moved once, so
/// it carries its anchor inline.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    /// Writes the next anchor; `None` removes it (a release at tenancy 0).
    Write(Option<SandboxAnchor>),
    /// The anchor already is the command's result: nothing is written.
    Replay,
}

/// Why a command was not applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The anchor is not the one the command expects.
    Superseded,
    /// The anchor is a tombstone.
    Deleted,
    /// A replica of an earlier round than the anchor holds.
    Stale,
    /// A replica while a resume is pending.
    Pending,
    /// The tenancy would overflow.
    Overflow,
    /// The resume's lease has already passed.
    LeaseOver,
}

/// The tenancy of an anchor; a stored anchor always holds a valid one.
pub fn tenancy_of(anchor: &SandboxAnchor) -> i64 {
    let text = match anchor {
        SandboxAnchor::ActiveAnchor(a) => &a.tenancy,
        SandboxAnchor::ArchivedAnchor(a) => &a.tenancy,
        SandboxAnchor::DeletedAnchor(a) => &a.tenancy,
    };
    text.parse().unwrap_or(-1)
}

/// The artifacts an anchor holds: an archive, a pending restore's checkpoint, a replica.
pub fn held_artifacts(anchor: Option<&SandboxAnchor>) -> Vec<String> {
    match anchor {
        Some(SandboxAnchor::ArchivedAnchor(a)) => vec![a.artifact_id.clone()],
        Some(SandboxAnchor::ActiveAnchor(a)) => {
            let mut out = Vec::new();
            if let Some(p) = &a.pending {
                out.push(p.artifact_id.clone());
            }
            if let Some(r) = &a.replica
                && !out.contains(&r.artifact_id)
            {
                out.push(r.artifact_id.clone());
            }
            out
        }
        Some(SandboxAnchor::DeletedAnchor(_)) | None => Vec::new(),
    }
}

/// The digest of the inline network policy a resume of the anchor binds, if it names one.
pub fn inline_policy(anchor: &SandboxAnchor) -> Option<&str> {
    let spec = match anchor {
        SandboxAnchor::ActiveAnchor(a) => &a.restore_spec,
        SandboxAnchor::ArchivedAnchor(a) => &a.restore_spec,
        SandboxAnchor::DeletedAnchor(_) => return None,
    };
    spec.effective_network.policy.inline_digest.as_deref()
}

/// The owner a resulting anchor names, if it is active.
pub fn owner_of(anchor: Option<&SandboxAnchor>) -> Option<&NodeInstanceKey> {
    match anchor {
        Some(SandboxAnchor::ActiveAnchor(a)) => Some(&a.owner),
        _ => None,
    }
}

fn tenancy_text(tenancy: i64) -> String {
    tenancy.to_string()
}

fn next_tenancy(tenancy: i64) -> Result<i64, Refused> {
    u64::try_from(tenancy)
        .ok()
        .and_then(|t| t.checked_add(1))
        .and_then(|t| i64::try_from(t).ok())
        .ok_or(Refused::Overflow)
}

/// Applies one command to the anchor the store holds.
pub fn apply(
    current: Option<&SandboxAnchor>,
    command: &Command,
    ctx: &Context,
) -> Result<Decision, Refused> {
    match command {
        Command::Archive(c) => archive(current, c, ctx),
        Command::Resume(c) => resume(current, c, ctx),
        Command::Revert(c) => revert(current, c, ctx),
        Command::Confirm(c) => confirm(current, c, ctx),
        Command::Delete(c) => delete(current, c, ctx),
        Command::Replicate(c) => replicate(current, c, ctx),
        Command::Release(c) => release(current, c, ctx),
    }
}

fn archive(
    current: Option<&SandboxAnchor>,
    c: &Archive,
    ctx: &Context,
) -> Result<Decision, Refused> {
    if let Some(SandboxAnchor::ArchivedAnchor(a)) = current
        && a.artifact_id == c.artifact_id
        && tenancy_of_text(&a.tenancy) == c.tenancy
    {
        return Ok(Decision::Replay);
    }
    if matches!(current, Some(SandboxAnchor::DeletedAnchor(_))) {
        return Err(Refused::Deleted);
    }
    if ctx.caller_withdrawn || ctx.handoff {
        return Err(Refused::Superseded);
    }
    let allowed = match current {
        None => c.tenancy == 0 && ctx.caller_bears_tag,
        Some(SandboxAnchor::ActiveAnchor(a)) => {
            a.owner == c.caller && tenancy_of_text(&a.tenancy) == c.tenancy
        }
        Some(_) => false,
    };
    if !allowed {
        return Err(Refused::Superseded);
    }
    Ok(Decision::Write(Some(SandboxAnchor::ArchivedAnchor(
        ArchivedAnchor {
            state: models::archived_anchor::State::Archived,
            sandbox_id: ctx.sandbox_id.clone(),
            tenant_id: ctx.tenant_id.clone(),
            tenancy: tenancy_text(c.tenancy),
            artifact_id: c.artifact_id.clone(),
            manifest_digest: c.manifest_digest.clone(),
            source: c.caller.clone(),
            reverted_owner: None,
            resume_mode: c.resume_mode,
            restore_spec: c.restore_spec.clone(),
            expires_at: c.expires_at,
            updated_at: ctx.now,
            resume_wanted: None,
        },
    ))))
}

fn tenancy_of_text(text: &str) -> i64 {
    text.parse().unwrap_or(-1)
}

fn resume(current: Option<&SandboxAnchor>, c: &Resume, ctx: &Context) -> Result<Decision, Refused> {
    let target_tenancy = next_tenancy(c.expect_tenancy)?;
    if let Some(SandboxAnchor::ActiveAnchor(a)) = current
        && a.owner == c.target
        && tenancy_of_text(&a.tenancy) == target_tenancy
        && a.pending.as_ref().is_some_and(|p| {
            p.operation_id == c.operation_id && p.artifact_id == c.expect_artifact_id
        })
    {
        return Ok(Decision::Replay);
    }
    if matches!(current, Some(SandboxAnchor::DeletedAnchor(_))) {
        return Err(Refused::Deleted);
    }
    if ctx.handoff && !c.via_handoff {
        return Err(Refused::Superseded);
    }
    if c.lease_until <= ctx.now {
        return Err(Refused::LeaseOver);
    }
    let pending_from = |artifact_id: &str,
                        manifest_digest: &str,
                        source: &NodeInstanceKey,
                        resume_mode: ResumeMode,
                        resume_wanted: Option<bool>| PendingRestore {
        artifact_id: artifact_id.to_owned(),
        manifest_digest: manifest_digest.to_owned(),
        source: source.clone(),
        resume_mode,
        operation_id: c.operation_id,
        lease_until: c.lease_until,
        assigned_at: ctx.now,
        resume_wanted,
    };
    let next = match (current, &c.replica_of) {
        (Some(SandboxAnchor::ArchivedAnchor(a)), None) => {
            if a.artifact_id != c.expect_artifact_id
                || tenancy_of_text(&a.tenancy) != c.expect_tenancy
            {
                return Err(Refused::Superseded);
            }
            ActiveAnchor {
                state: models::active_anchor::State::Active,
                sandbox_id: a.sandbox_id.clone(),
                tenant_id: a.tenant_id.clone(),
                tenancy: tenancy_text(target_tenancy),
                owner: c.target.clone(),
                restore_spec: a.restore_spec.clone(),
                pending: Some(pending_from(
                    &a.artifact_id,
                    &a.manifest_digest,
                    &a.source,
                    a.resume_mode,
                    a.resume_wanted,
                )),
                replica: None,
                expires_at: a.expires_at,
                updated_at: ctx.now,
            }
        }
        (Some(SandboxAnchor::ActiveAnchor(a)), Some(old_owner)) => {
            let Some(replica) = &a.replica else {
                return Err(Refused::Superseded);
            };
            if a.owner != *old_owner
                || tenancy_of_text(&a.tenancy) != c.expect_tenancy
                || a.pending.is_some()
                || replica.artifact_id != c.expect_artifact_id
                || !ctx.owner_withdrawn
            {
                return Err(Refused::Superseded);
            }
            ActiveAnchor {
                state: models::active_anchor::State::Active,
                sandbox_id: a.sandbox_id.clone(),
                tenant_id: a.tenant_id.clone(),
                tenancy: tenancy_text(target_tenancy),
                owner: c.target.clone(),
                restore_spec: a.restore_spec.clone(),
                pending: Some(pending_from(
                    &replica.artifact_id,
                    &replica.manifest_digest,
                    old_owner,
                    replica.resume_mode,
                    // It ran: nobody has to ask for it again should this target not take it.
                    Some(true),
                )),
                replica: None,
                expires_at: a.expires_at,
                updated_at: ctx.now,
            }
        }
        _ => return Err(Refused::Superseded),
    };
    Ok(Decision::Write(Some(SandboxAnchor::ActiveAnchor(next))))
}

fn revert(current: Option<&SandboxAnchor>, c: &Settle, ctx: &Context) -> Result<Decision, Refused> {
    match current {
        Some(SandboxAnchor::ArchivedAnchor(a))
            if tenancy_of_text(&a.tenancy) == c.tenancy
                && a.reverted_owner.as_ref() == Some(&c.owner) =>
        {
            Ok(Decision::Replay)
        }
        Some(SandboxAnchor::DeletedAnchor(_)) => Err(Refused::Deleted),
        Some(SandboxAnchor::ActiveAnchor(a))
            if a.owner == c.owner
                && tenancy_of_text(&a.tenancy) == c.tenancy
                && a.pending
                    .as_ref()
                    .is_some_and(|p| p.operation_id == c.operation_id) =>
        {
            let Some(p) = &a.pending else {
                return Err(Refused::Superseded);
            };
            Ok(Decision::Write(Some(SandboxAnchor::ArchivedAnchor(
                ArchivedAnchor {
                    state: models::archived_anchor::State::Archived,
                    sandbox_id: a.sandbox_id.clone(),
                    tenant_id: a.tenant_id.clone(),
                    tenancy: a.tenancy.clone(),
                    artifact_id: p.artifact_id.clone(),
                    manifest_digest: p.manifest_digest.clone(),
                    source: p.source.clone(),
                    reverted_owner: Some(c.owner.clone()),
                    resume_mode: p.resume_mode,
                    restore_spec: a.restore_spec.clone(),
                    expires_at: a.expires_at,
                    updated_at: ctx.now,
                    resume_wanted: p.resume_wanted,
                },
            ))))
        }
        _ => Err(Refused::Superseded),
    }
}

fn confirm(
    current: Option<&SandboxAnchor>,
    c: &Settle,
    ctx: &Context,
) -> Result<Decision, Refused> {
    if ctx.handoff && !c.via_handoff {
        return Err(Refused::Superseded);
    }
    match current {
        Some(SandboxAnchor::ActiveAnchor(a))
            if a.owner == c.owner && tenancy_of_text(&a.tenancy) == c.tenancy =>
        {
            match &a.pending {
                None => Ok(Decision::Replay),
                Some(p) if p.operation_id == c.operation_id => {
                    let mut next = a.clone();
                    next.pending = None;
                    next.updated_at = ctx.now;
                    Ok(Decision::Write(Some(SandboxAnchor::ActiveAnchor(next))))
                }
                Some(_) => Err(Refused::Superseded),
            }
        }
        Some(SandboxAnchor::DeletedAnchor(_)) => Err(Refused::Deleted),
        _ => Err(Refused::Superseded),
    }
}

fn expectation_holds(current: Option<&SandboxAnchor>, expect: &AnchorExpectation) -> bool {
    match (expect, current) {
        (AnchorExpectation::AbsentAnchorExpectation(_), None) => true,
        (
            AnchorExpectation::ArchivedAnchorExpectation(e),
            Some(SandboxAnchor::ArchivedAnchor(a)),
        ) => a.artifact_id == e.artifact_id && a.tenancy == e.tenancy,
        // Whether the resume that gave the tenancy was confirmed meanwhile is not known to who
        // ends the sandbox, and changes nothing: the confirm of a deleted one answers so.
        (AnchorExpectation::ActiveAnchorExpectation(e), Some(SandboxAnchor::ActiveAnchor(a))) => {
            a.owner == e.owner && a.tenancy == e.tenancy
        }
        (AnchorExpectation::PendingAnchorExpectation(e), Some(SandboxAnchor::ActiveAnchor(a))) => {
            a.owner == e.owner
                && a.tenancy == e.tenancy
                && a.pending
                    .as_ref()
                    .is_some_and(|p| p.operation_id == e.operation_id)
        }
        _ => false,
    }
}

fn delete(current: Option<&SandboxAnchor>, c: &Delete, ctx: &Context) -> Result<Decision, Refused> {
    if let Some(SandboxAnchor::DeletedAnchor(d)) = current {
        return match (c.operation_id, d.operation_id) {
            (Some(op), Some(existing)) if op == existing => Ok(Decision::Replay),
            _ => Err(Refused::Deleted),
        };
    }
    if !expectation_holds(current, &c.expect) {
        return Err(Refused::Superseded);
    }
    let tenancy = current.map_or(0, tenancy_of);
    // What the writer does not know the anchor does: the tombstone answers a repeat of the kill.
    let (source, restore_spec, expires_at) = match current {
        Some(SandboxAnchor::ActiveAnchor(a)) => (
            Some(a.pending.as_ref().map_or(&a.owner, |p| &p.source)),
            Some(&a.restore_spec),
            Some(a.expires_at),
        ),
        Some(SandboxAnchor::ArchivedAnchor(a)) => {
            (Some(&a.source), Some(&a.restore_spec), Some(a.expires_at))
        }
        Some(SandboxAnchor::DeletedAnchor(_)) | None => (None, None, None),
    };
    Ok(Decision::Write(Some(SandboxAnchor::DeletedAnchor(
        DeletedAnchor {
            state: models::deleted_anchor::State::Deleted,
            sandbox_id: ctx.sandbox_id.clone(),
            tenant_id: ctx.tenant_id.clone(),
            tenancy: tenancy_text(tenancy),
            reason: c.reason,
            operation_id: c.operation_id,
            source: c.source.clone().or_else(|| source.cloned()),
            restore_spec: c.restore_spec.clone().or_else(|| restore_spec.cloned()),
            expires_at: match (&c.restore_spec, expires_at) {
                (None, Some(held)) => held,
                _ => c.expires_at,
            },
            updated_at: ctx.now,
        },
    ))))
}

fn replicate(
    current: Option<&SandboxAnchor>,
    c: &Replicate,
    ctx: &Context,
) -> Result<Decision, Refused> {
    let replica = AnchorReplica {
        artifact_id: c.artifact_id.clone(),
        manifest_digest: c.manifest_digest.clone(),
        resume_mode: c.resume_mode,
        round: u64::try_from(c.round).unwrap_or(0),
        committed_at: ctx.now,
    };
    match current {
        Some(SandboxAnchor::DeletedAnchor(_)) => Err(Refused::Deleted),
        Some(SandboxAnchor::ArchivedAnchor(_)) => Err(Refused::Superseded),
        None => {
            if ctx.caller_withdrawn || c.tenancy != 0 || !ctx.caller_bears_tag {
                return Err(Refused::Superseded);
            }
            Ok(Decision::Write(Some(SandboxAnchor::ActiveAnchor(
                ActiveAnchor {
                    state: models::active_anchor::State::Active,
                    sandbox_id: ctx.sandbox_id.clone(),
                    tenant_id: ctx.tenant_id.clone(),
                    tenancy: tenancy_text(0),
                    owner: c.caller.clone(),
                    restore_spec: c.restore_spec.clone(),
                    pending: None,
                    replica: Some(replica),
                    expires_at: c.expires_at,
                    updated_at: ctx.now,
                },
            ))))
        }
        Some(SandboxAnchor::ActiveAnchor(a)) => {
            if let Some(r) = &a.replica
                && r.artifact_id == c.artifact_id
                && a.owner == c.caller
                && tenancy_of_text(&a.tenancy) == c.tenancy
            {
                return Ok(Decision::Replay);
            }
            if ctx.caller_withdrawn
                || a.owner != c.caller
                || tenancy_of_text(&a.tenancy) != c.tenancy
            {
                return Err(Refused::Superseded);
            }
            if a.pending.is_some() {
                return Err(Refused::Pending);
            }
            if let Some(r) = &a.replica {
                let held = i64::try_from(r.round).unwrap_or(i64::MAX);
                if held >= c.round {
                    return Err(Refused::Stale);
                }
            }
            let mut next = a.clone();
            next.replica = Some(replica);
            next.restore_spec = c.restore_spec.clone();
            next.expires_at = c.expires_at;
            next.updated_at = ctx.now;
            Ok(Decision::Write(Some(SandboxAnchor::ActiveAnchor(next))))
        }
    }
}

fn release(
    current: Option<&SandboxAnchor>,
    c: &Release,
    ctx: &Context,
) -> Result<Decision, Refused> {
    match current {
        None if c.tenancy == 0 && ctx.caller_bears_tag => Ok(Decision::Replay),
        Some(SandboxAnchor::ActiveAnchor(a))
            if a.owner == c.caller && tenancy_of_text(&a.tenancy) == c.tenancy =>
        {
            if c.tenancy == 0 && a.pending.is_none() {
                return Ok(Decision::Write(None));
            }
            if a.replica.is_none() {
                return Ok(Decision::Replay);
            }
            let mut next = a.clone();
            next.replica = None;
            next.updated_at = ctx.now;
            Ok(Decision::Write(Some(SandboxAnchor::ActiveAnchor(next))))
        }
        _ => Err(Refused::Superseded),
    }
}

#[cfg(test)]
#[path = "anchor.test.rs"]
mod tests;
