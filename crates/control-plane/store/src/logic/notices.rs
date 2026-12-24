//! Node notices: what the store holds owed to nodes (the release of a kept copy, the cancel of a
//! fork child), written by the transaction that owes it and forgotten when the node answers.

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_internal_api::models::{
    NodeNotice, NodeNoticeBatch, NodeNoticeKind, NodeNoticePage, NodeNoticeRequest,
};

use super::instance_text;
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{ContendedSnafu, Refusal, Result, refuse};
use crate::schema::Table;

/// How often one call owes a notice that is forgotten beside it before the whole call runs again.
const OWE_ATTEMPTS: u32 = 3;

fn kind_text(kind: NodeNoticeKind) -> &'static str {
    match kind {
        NodeNoticeKind::ReleaseKeptCopy => "release_kept_copy",
        NodeNoticeKind::CancelForkChild => "cancel_fork_child",
    }
}

fn kind_of(text: &str) -> Result<NodeNoticeKind> {
    match text {
        "release_kept_copy" => Ok(NodeNoticeKind::ReleaseKeptCopy),
        "cancel_fork_child" => Ok(NodeNoticeKind::CancelForkChild),
        other => crate::error::invariant("node notice", format!("kind {other}")),
    }
}

fn notice_of(row: &Row) -> Result<NodeNotice> {
    let instance = match row.opt_text("instance_uid")? {
        Some(text) => Some(super::uuid_text("instance", text)?),
        None => None,
    };
    Ok(NodeNotice {
        notice_id: u64::try_from(row.int("notice_id")?).unwrap_or(0),
        notice: NodeNoticeRequest {
            kind: kind_of(row.text("kind")?)?,
            subject: row.text("subject")?.to_owned(),
            node_id: row.text("node_id")?.to_owned(),
            instance_uid: instance,
            tenant_id: row.text("tenant_id")?.to_owned(),
        },
        created_at: row.int("owed_at")?,
    })
}

/// Owes one notice, unless it is owed already. A cancel names the exact incarnation it goes to.
pub fn owe(tx: &mut dyn Tx, notice: &NodeNoticeRequest) -> Result<()> {
    check(notice)?;
    let row = Row::new(
        Table::NodeNotices,
        vec![
            Value::Null,
            Value::text(kind_text(notice.kind)),
            Value::text(&notice.subject),
            Value::text(&notice.node_id),
            Value::opt_text(notice.instance_uid.as_ref().map(instance_text)),
            Value::text(&notice.tenant_id),
            Value::Int(tx.now_ms()?),
        ],
    )?;
    // A notice owed already may be answered and forgotten beside this call: then it is owed anew.
    for _ in 0..OWE_ATTEMPTS {
        if tx.insert_new(&row)? {
            return Ok(());
        }
        let owed = Select::from(Table::NodeNotices)
            .when(Cond::Eq("kind", Value::text(kind_text(notice.kind))))
            .when(Cond::Eq("subject", Value::text(&notice.subject)))
            .when(Cond::Eq("node_id", Value::text(&notice.node_id)))
            .lock(Lock::Update);
        let Some(owed) = tx.select(&owed)?.pop() else {
            continue;
        };
        if owed.opt_text("instance_uid")? == row.opt_text("instance_uid")? {
            return Ok(());
        }
        // A cancel owed again to another incarnation is another notice, under its own number: the
        // answer of the older incarnation does not forget it.
        tx.delete(Table::NodeNotices, &owed.key())?;
    }
    ContendedSnafu {
        reason: format!(
            "a notice about {} is answered again and again",
            notice.subject
        ),
    }
    .fail()
}

/// Refuses a notice that its node could only refuse, round after round.
fn check(notice: &NodeNoticeRequest) -> Result<()> {
    let wrong = |why| refuse(Refusal::InvalidRequest, why);
    let of = match notice.kind {
        NodeNoticeKind::ReleaseKeptCopy if notice.instance_uid.is_some() => {
            return wrong("a release goes to its node, whatever incarnation runs there");
        }
        NodeNoticeKind::ReleaseKeptCopy => ArtifactId::parse(&notice.subject).map(|id| id.tenant()),
        NodeNoticeKind::CancelForkChild if notice.instance_uid.is_none() => {
            return wrong("a cancel names the exact incarnation it goes to");
        }
        NodeNoticeKind::CancelForkChild => SandboxId::parse(&notice.subject).map(|id| id.tenant()),
    };
    match of {
        Ok(tenant) if tenant.as_str() == notice.tenant_id => Ok(()),
        _ => wrong("a release is of an artifact and a cancel of a sandbox, each of its tenant's"),
    }
}

/// Owes the release of a kept copy of `artifact_id` to `node_id`.
pub fn owe_release(
    tx: &mut dyn Tx,
    artifact_id: &str,
    node_id: &str,
    tenant_id: &str,
) -> Result<()> {
    owe(
        tx,
        &NodeNoticeRequest {
            kind: NodeNoticeKind::ReleaseKeptCopy,
            subject: artifact_id.to_owned(),
            node_id: node_id.to_owned(),
            instance_uid: None,
            tenant_id: tenant_id.to_owned(),
        },
    )
}

/// Owes a batch of notices.
pub fn owe_batch(tx: &mut dyn Tx, batch: &NodeNoticeBatch) -> Result<()> {
    for notice in &batch.notices {
        owe(tx, notice)?;
    }
    Ok(())
}

/// The notices still owed, in the order of their numbers. A notice may commit after a later one,
/// so a page can miss it: the next round starts from the first notice again.
pub fn page(tx: &mut dyn Tx, after: i64, limit: i64) -> Result<NodeNoticePage> {
    let rows = tx.select(
        &Select::from(Table::NodeNotices)
            .when(Cond::Gt("notice_id", Value::Int(after)))
            .asc("notice_id")
            .limit(limit),
    )?;
    let notices: Vec<NodeNotice> = rows.iter().map(notice_of).collect::<Result<_>>()?;
    let full = notices.len() as i64 >= limit;
    let next = notices.last().filter(|_| full).map(|n| n.notice_id);
    Ok(NodeNoticePage { notices, next })
}

/// Forgets a notice a node answered. The caller names what it delivered beside the number, and a
/// notice about anything else is kept. A notice already forgotten answers the same.
pub fn forget(
    tx: &mut dyn Tx,
    notice_id: i64,
    kind: NodeNoticeKind,
    subject: &str,
    node_id: &str,
) -> Result<()> {
    tx.delete_where(
        Table::NodeNotices,
        &[
            Cond::Eq("notice_id", Value::Int(notice_id)),
            Cond::Eq("kind", Value::text(kind_text(kind))),
            Cond::Eq("subject", Value::text(subject)),
            Cond::Eq("node_id", Value::text(node_id)),
        ],
    )?;
    Ok(())
}
