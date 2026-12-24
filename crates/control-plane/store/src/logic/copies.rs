//! The physical copies of an origin: which copy of each object name is `present`, so a publication
//! reuses it instead of uploading the object again, and the binding of the copies a record names.
//!
//! A copy's row is keyed by the copy's own key (`objects/<name>.<copy>`,
//! `roots/sha256:<hex>.<copy>`), and says what is certain of it:
//!
//! - no row: no record ever named the copy;
//! - `present`: a committed record named it, and nothing took it since;
//! - `condemned`: an unfinished enforce condemnation took it, and may put it back;
//! - `deleted`: the decision to delete it is committed. Its bytes may be gone at any time from then
//!   on, so the state is never left.
//!
//! A name answers the newest of its `present` copies (a copy ID is a UUIDv7, so the newest is the
//! greatest), or none.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::CopyId;
use agentrun_internal_api::models::{
    ObjectCopyRef, OriginCopiesAnswer, OriginCopiesAnswerCopiesItem, OriginCopiesRequest,
};

use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, StaleCopiesSnafu, refuse};
use crate::schema::Table;

/// The most names one lookup answers, and the most copies one transition binds.
pub const MAX_NAMES: usize = 4096;

/// A copy a committed record named, which nothing took since.
pub const PRESENT: &str = "present";
/// A copy an unfinished enforce condemnation took.
pub const CONDEMNED: &str = "condemned";
/// A copy whose deletion is decided.
pub const DELETED: &str = "deleted";

/// The key of a physical copy of the object `name`: `objects/<name>.<copy>`.
pub fn copy_key(name: &str, copy: &CopyId) -> String {
    format!("objects/{name}.{copy}")
}

/// The name an object is reached by: `blobs/<name>` is `<name>`, a root its whole key.
pub fn reach_name(object: &str) -> &str {
    object.strip_prefix("blobs/").unwrap_or(object)
}

/// The key of the copy `copy` of an object as the collector names it (`blobs/<name>`, or a root).
pub fn taken_key(object: &str, copy: &str) -> String {
    match object.strip_prefix("blobs/") {
        Some(name) => format!("objects/{name}.{copy}"),
        None => format!("{object}.{copy}"),
    }
}

/// The copy a copy key of `name` names, in its one spelling; none for any other key.
fn copy_of(key: &str, name: &str) -> Option<CopyId> {
    let suffix = key
        .strip_prefix("objects/")?
        .strip_prefix(name)?
        .strip_prefix('.')?;
    CopyId::parse(suffix).ok()
}

/// The row of one copy, in `state`.
pub(super) fn row(
    origin: &str,
    key: &str,
    object: &str,
    artifact_id: Option<&str>,
    state: &str,
) -> Result<Row> {
    Row::new(
        Table::ArtifactCopies,
        vec![
            Value::text(origin),
            Value::text(key),
            Value::text(object),
            Value::opt_text(artifact_id),
            Value::text(state),
            Value::Null,
        ],
    )
}

/// The present copy of each name `request` names on `origin`, in the request's order.
pub fn present(
    tx: &mut dyn Tx,
    origin: &str,
    request: &OriginCopiesRequest,
) -> Result<OriginCopiesAnswer> {
    if request.names.is_empty() || request.names.len() > MAX_NAMES {
        return refuse(
            Refusal::InvalidRequest,
            format!("a lookup names 1 to {MAX_NAMES} objects"),
        );
    }
    for name in &request.names {
        if ObjectName::parse(name).is_err() {
            return refuse(
                Refusal::InvalidRequest,
                format!("{name:?} is not an object name"),
            );
        }
    }
    let wanted: BTreeSet<&str> = request.names.iter().map(String::as_str).collect();
    let rows = tx.select(
        &Select::from(Table::ArtifactCopies)
            .when(Cond::Eq("origin", Value::text(origin)))
            .when(Cond::In(
                "object",
                wanted.into_iter().map(Value::text).collect(),
            ))
            .when(Cond::Eq("state", Value::text(PRESENT))),
    )?;
    let mut newest: BTreeMap<String, CopyId> = BTreeMap::new();
    for row in rows {
        let object = row.text("object")?;
        let Some(copy) = copy_of(row.text("copy_key")?, object) else {
            continue;
        };
        let entry = newest.entry(object.to_owned()).or_insert(copy);
        if copy > *entry {
            *entry = copy;
        }
    }
    let copies = request
        .names
        .iter()
        .map(|name| OriginCopiesAnswerCopiesItem {
            name: name.clone(),
            copy: newest.get(name).map(ToString::to_string),
        })
        .collect();
    Ok(OriginCopiesAnswer { copies })
}

/// The names of `copies` whose copy no record of `origin` has bound yet.
pub fn unbound<'a>(
    tx: &mut dyn Tx,
    origin: &str,
    copies: impl Iterator<Item = &'a ObjectCopyRef>,
) -> Result<BTreeSet<&'a str>> {
    let mut named: BTreeMap<String, &str> = copies
        .filter_map(|c| Some((copy_key(&c.name, &CopyId::parse(&c.copy).ok()?), &*c.name)))
        .collect();
    let bound = Select::from(Table::ArtifactCopies)
        .when(Cond::Eq("origin", Value::text(origin)))
        .when(Cond::In(
            "copy_key",
            named.keys().map(Value::text).collect(),
        ));
    for key in tx.pluck(&bound, "copy_key")? {
        if let Value::Text(key) = key {
            named.remove(&key);
        }
    }
    Ok(named.into_values().collect())
}

/// Binds the copies a transition names on `origin` to `artifact_id`, with `root`, the copy of the
/// root the publication wrote (its key and its copy), where the transition has one.
///
/// Each copy named new gets its row first; then every named copy is locked, and one that is not
/// `present` refuses the whole transition with [`StoreError::StaleCopies`]. A condemnation writes
/// and locks the same rows in the same order, so for each copy one of the two is first: either
/// the condemnation sees what this transition reaches, or this one sees that the copy is taken.
///
/// [`StoreError::StaleCopies`]: crate::error::StoreError::StaleCopies
pub fn bind(
    tx: &mut dyn Tx,
    origin: &str,
    copies: &[ObjectCopyRef],
    root: Option<(&str, &str)>,
    artifact_id: &str,
) -> Result<()> {
    if copies.len() > MAX_NAMES {
        return refuse(
            Refusal::InvalidRequest,
            format!("a transition binds at most {MAX_NAMES} copies"),
        );
    }
    // By the copy's key, which both sides lock by: the object, and whether the copy is new.
    let mut named: BTreeMap<String, (&str, bool)> = BTreeMap::new();
    for entry in copies {
        let name = entry.name.as_str();
        if ObjectName::parse(name).is_err() {
            return refuse(
                Refusal::InvalidRequest,
                format!("{name:?} is not an object name"),
            );
        }
        let Ok(copy) = CopyId::parse(&entry.copy) else {
            return refuse(
                Refusal::InvalidRequest,
                format!("{:?} is not a copy", entry.copy),
            );
        };
        named.insert(copy_key(name, &copy), (name, entry.new.unwrap_or(false)));
    }
    let names: BTreeSet<&str> = named.values().map(|(name, _)| *name).collect();
    if names.len() != copies.len() {
        return refuse(
            Refusal::InvalidRequest,
            "a transition binds an object twice",
        );
    }
    if let Some((key, copy)) = root {
        named.insert(taken_key(key, copy), (key, true));
    }
    let new: Vec<Row> = named
        .iter()
        .filter(|(_, (_, new))| *new)
        .map(|(key, (object, _))| row(origin, key, object, Some(artifact_id), PRESENT))
        .collect::<Result<_>>()?;
    tx.insert_all(Table::ArtifactCopies, &new)?;
    let rows = tx.select(
        &Select::from(Table::ArtifactCopies)
            .when(Cond::Eq("origin", Value::text(origin)))
            .when(Cond::In(
                "copy_key",
                named.keys().map(Value::text).collect(),
            ))
            .asc("copy_key")
            .lock(Lock::Share),
    )?;
    let mut present = BTreeSet::new();
    for row in &rows {
        if row.text("state")? == PRESENT {
            present.insert(row.text("copy_key")?);
        }
    }
    let stale: Vec<String> = named
        .iter()
        .filter(|(key, _)| !present.contains(key.as_str()))
        .map(|(_, (object, _))| (*object).to_owned())
        .collect();
    if stale.is_empty() {
        return Ok(());
    }
    StaleCopiesSnafu { objects: stale }.fail()
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
