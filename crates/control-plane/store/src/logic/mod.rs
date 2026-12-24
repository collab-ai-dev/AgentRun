//! The logic layer: every route's transaction body, written once over [`Tx`](crate::backend::Tx).
//!
//! A write locks each row its decision depends on before it reads it, in the lock order, reads the
//! time once after its locks are held, and inserts an absent row rather than upserting from a read.

use agentrun_identity::SandboxId;
use agentrun_internal_api::models::NodeInstanceKey;
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use crate::backend::{Lock, Tx, Value};
use crate::error::{CorruptSnafu, Refusal, Result, refuse};
use crate::schema::Table;

pub mod anchors;
pub mod archives;
pub mod artifacts;
pub mod condemnations;
pub mod copies;
pub mod evacuations;
pub mod handoffs;
pub mod network;
pub mod nodes;
pub mod notices;
pub mod operations;
pub mod policy_feed;
pub mod retention;
pub mod templates;
pub mod tenants;
pub mod tenures;
pub mod toolkits;
pub mod tools;

/// What one tenant may hold open in the store at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Open operations of the kinds a tenant asks for itself.
    pub max_open_operations: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_open_operations: 256,
        }
    }
}

/// The largest page any listing answers.
pub const PAGE_MAX: i64 = 1024;

/// The page a listing answers when the caller names none.
pub const PAGE_DEFAULT: i64 = 256;

/// A page size within bounds.
pub fn page(limit: Option<i64>) -> i64 {
    limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX)
}

/// JSON text of a model.
pub(crate) fn to_json<T: Serialize>(what: &'static str, value: &T) -> Result<String> {
    serde_json::to_string(value).context(CorruptSnafu { what })
}

/// A model from stored JSON text.
pub(crate) fn from_json<T: DeserializeOwned>(what: &'static str, text: &str) -> Result<T> {
    serde_json::from_str(text).context(CorruptSnafu { what })
}

/// A wire tenancy as the store holds it.
pub fn tenancy(text: &str) -> Result<i64> {
    match text.parse::<u64>().ok().and_then(|t| i64::try_from(t).ok()) {
        Some(t) => Ok(t),
        None => refuse(
            Refusal::InvalidRequest,
            format!("tenancy {text:?} is outside the store's range"),
        ),
    }
}

/// The tenant and the birth tag in a sandbox ID.
pub fn sandbox_parts(sandbox_id: &str) -> Result<(String, String)> {
    match SandboxId::parse(sandbox_id) {
        Ok(id) => Ok((id.tenant().to_string(), id.tag().to_string())),
        Err(e) => refuse(
            Refusal::InvalidRequest,
            format!("sandbox ID {sandbox_id:?} does not parse: {e}"),
        ),
    }
}

/// The text of an instance UUID as the store holds it.
pub fn instance_text(instance: &agentrun_identity::Uuid) -> String {
    instance.to_string()
}

/// The key of a node incarnation's row.
pub fn node_key(node: &NodeInstanceKey) -> [Value; 2] {
    [
        Value::text(&node.node_id),
        Value::text(instance_text(&node.instance_uid)),
    ]
}

/// Whether the incarnation is admitted, with its row locked shared as a fence.
pub fn admitted(tx: &mut dyn Tx, node: &NodeInstanceKey) -> Result<bool> {
    let row = tx.get(Table::Nodes, &node_key(node), Lock::Share)?;
    match row {
        Some(row) => Ok(row.int("admitted")? == 1),
        None => Ok(false),
    }
}

/// Whether `node_id` is the node bound to `tag`, with the binding locked shared.
pub fn bears_tag(tx: &mut dyn Tx, node_id: &str, tag: &str) -> Result<bool> {
    let row = tx.get(Table::NodeTags, &[Value::text(tag)], Lock::Share)?;
    match row {
        Some(row) => Ok(row.text("node_id")? == node_id),
        None => Ok(false),
    }
}

/// Parses an operation ID's wire text.
pub fn uuid_text(what: &'static str, text: &str) -> Result<agentrun_identity::Uuid> {
    match agentrun_identity::Uuid::parse(text) {
        Ok(u) => Ok(u),
        Err(_) => refuse(
            Refusal::InvalidRequest,
            format!("{what} {text:?} is not a UUID"),
        ),
    }
}
