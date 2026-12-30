//! The logic layer: every route's transaction body, written once over [`Tx`](crate::backend::Tx).
//!
//! A write locks each row its decision depends on before it reads it, in the lock order, reads the
//! time once after its locks are held, and inserts an absent row rather than upserting from a read.

use agentrun_identity::SandboxId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::NodeInstanceKey;
use agentrun_internal_api::validate::Validated;
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use crate::backend::{Lock, Tx, Value};
use crate::error::{CorruptSnafu, Refusal, Result, StoreError, refuse};
use crate::metrics::METRICS;
use crate::schema::Table;

pub mod anchors;
pub mod archives;
pub mod artifacts;
pub mod condemnations;
pub mod copies;
pub mod disk_version_index;
pub mod disk_versions;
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
    /// The toolkits every node of the cell holds.
    pub pushed: Pushed,
}

/// How many toolkits every node of the cell holds, asked for or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pushed {
    /// Of one tenant.
    pub per_tenant: u32,
    /// Of the cell.
    pub total: u32,
    /// The bytes of the cell's.
    pub total_bytes: u64,
}

impl Default for Pushed {
    fn default() -> Self {
        Pushed {
            per_tenant: 8,
            total: 64,
            total_bytes: 16 << 30,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_open_operations: 256,
            pushed: Pushed::default(),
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

/// The stamp a reader of a feed goes on after; none where its mark is of another history than
/// `epoch`, or lies ahead of the horizon, so that this database never told it.
fn followed(after: &FeedMark, epoch: &str, horizon: i64) -> Option<i64> {
    if after.revision == 0 {
        return Some(0);
    }
    let stamp = i64::try_from(after.revision).ok()?;
    (after.epoch == epoch && stamp <= horizon).then_some(stamp)
}

/// What the rules say of a request, as this store refuses it.
pub(crate) fn ruled(rule: agentrun_cp_rules::Result<()>) -> Result<()> {
    match rule {
        Ok(()) => Ok(()),
        Err(refused) if refused.code() == agentrun_error::PublicCode::InvalidRequest => {
            refuse(Refusal::InvalidRequest, refused.to_string())
        }
        Err(refused) => refuse(Refusal::LifecycleConflict, refused.to_string()),
    }
}

/// JSON text of a model.
pub(crate) fn to_json<T: Serialize>(what: &'static str, value: &T) -> Result<String> {
    serde_json::to_string(value).context(CorruptSnafu { what })
}

/// Refuses a record that the wire does not take. Nothing before this checks a name in a path, and
/// a row with a malformed one would keep every reader from the whole list it is in.
pub(crate) fn conforms<T: Serialize + Validated>(what: &'static str, record: &T) -> Result<()> {
    let value = serde_json::to_value(record).context(CorruptSnafu { what })?;
    match T::validate(&value) {
        Ok(()) => Ok(()),
        Err(violation) => refuse(
            Refusal::InvalidRequest,
            format!("the {what} is malformed: {violation}"),
        ),
    }
}

/// A model from stored JSON text.
pub(crate) fn from_json<T: DeserializeOwned>(what: &'static str, text: &str) -> Result<T> {
    serde_json::from_str(text).context(CorruptSnafu { what })
}

/// A row of a list that a worker reads whole: one that does not read, or that nothing writes, is
/// left out, counted and named in the log, so that it costs its own sandbox and no other.
pub(crate) fn readable<T>(what: &'static str, key: &str, read: Result<T>) -> Result<Option<T>> {
    match read {
        Err(error @ (StoreError::Corrupt { .. } | StoreError::Invariant { .. })) => {
            METRICS.unreadable_rows_total.inc();
            tracing::error!(row = what, key, error = %error, "a stored row is left out of a list");
            Ok(None)
        }
        read => read.map(Some),
    }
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
