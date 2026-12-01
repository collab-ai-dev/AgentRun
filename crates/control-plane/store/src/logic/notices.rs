//! Node notices: what the store holds owed to nodes (the release of a kept copy, the cancel of a
//! fork child), written by the transaction that owes it and forgotten when the node answers.

use agentrun_internal_api::models::{
    NodeNotice, NodeNoticeBatch, NodeNoticeKind, NodeNoticePage, NodeNoticeRequest,
};

use super::instance_text;
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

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
    if notice.kind == NodeNoticeKind::CancelForkChild && notice.instance_uid.is_none() {
        return refuse(
            Refusal::InvalidRequest,
            "a cancel names the exact incarnation it goes to",
        );
    }
    let key = [
        Value::text(kind_text(notice.kind)),
        Value::text(&notice.subject),
        Value::text(&notice.node_id),
    ];
    if let Some(row) = tx.get(Table::NodeNotices, &key, Lock::Update)? {
        // A cancel owed again to a newer incarnation replaces the older one.
        let instance = notice.instance_uid.as_ref().map(instance_text);
        if row.opt_text("instance_uid")?.map(str::to_owned) != instance {
            let mut row = row;
            row.set("instance_uid", Value::opt_text(instance))?;
            tx.update(&row)?;
        }
        return Ok(());
    }
    let next = tx.max(Table::NodeNotices, "notice_id", &[])?.unwrap_or(0) + 1;
    let now = tx.now_ms()?;
    tx.insert(&Row::new(
        Table::NodeNotices,
        vec![
            key[0].clone(),
            key[1].clone(),
            key[2].clone(),
            Value::Int(next),
            Value::opt_text(notice.instance_uid.as_ref().map(instance_text)),
            Value::text(&notice.tenant_id),
            Value::Int(now),
        ],
    )?)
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

/// The notices still owed, oldest first.
pub fn page(tx: &mut dyn Tx, after: i64, limit: i64) -> Result<NodeNoticePage> {
    let rows = tx.select(
        &Select::from(Table::NodeNotices)
            .when(Cond::Gt("notice_id", Value::Int(after)))
            .asc("notice_id")
            .limit(limit),
    )?;
    Ok(NodeNoticePage {
        notices: rows.iter().map(notice_of).collect::<Result<_>>()?,
    })
}

/// Forgets a notice a node answered. A notice already forgotten answers the same.
pub fn forget(tx: &mut dyn Tx, notice_id: i64) -> Result<()> {
    tx.delete_where(
        Table::NodeNotices,
        &[Cond::Eq("notice_id", Value::Int(notice_id))],
    )?;
    Ok(())
}
