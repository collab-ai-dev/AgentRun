//! The physical copies of an origin as a publishing node reads them: which copy of each object
//! name is `present`, so a publication reuses it instead of uploading the object again. Read-only.
//!
//! A copy's row is keyed by the copy's own key, `objects/<name>.<copy>`. A name answers the newest
//! of its `present` copies (a copy ID is a UUIDv7, so the newest is the greatest), or none. A
//! `condemned` or `deleted` copy is never answered. A row a condemnation keyed by the object
//! (`blobs/<name>`) that is not `present` answers none for every copy of the name: its delete
//! takes each copy its listing found, and the row does not say which they were.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::CopyId;
use agentrun_internal_api::models::{
    OriginCopiesAnswer, OriginCopiesAnswerCopiesItem, OriginCopiesRequest,
};

use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The most names one lookup answers.
pub const MAX_NAMES: usize = 4096;

/// Names one select reads the rows of.
const NAMES_PER_SELECT: usize = 512;

/// The key of a physical copy of the object `name`: `objects/<name>.<copy>`.
pub fn copy_key(name: &str, copy: &CopyId) -> String {
    format!("objects/{name}.{copy}")
}

/// The copy a copy key of `name` names, in its one spelling; none for any other key.
fn copy_of(key: &str, name: &str) -> Option<CopyId> {
    let suffix = key
        .strip_prefix("objects/")?
        .strip_prefix(name)?
        .strip_prefix('.')?;
    CopyId::parse(suffix).ok()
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
    let mut newest: BTreeMap<String, CopyId> = BTreeMap::new();
    let mut vetoed: BTreeSet<String> = BTreeSet::new();
    let names: Vec<&str> = wanted.iter().copied().collect();
    for chunk in names.chunks(NAMES_PER_SELECT) {
        let rows = tx.select(
            &Select::from(Table::ArtifactCopies)
                .when(Cond::Eq("origin", Value::text(origin)))
                .when(Cond::In(
                    "object",
                    chunk.iter().map(|name| Value::text(*name)).collect(),
                )),
        )?;
        for row in rows {
            let object = row.text("object")?;
            let key = row.text("copy_key")?;
            let state = row.text("state")?;
            if key.strip_prefix("blobs/") == Some(object) {
                if state != "present" {
                    vetoed.insert(object.to_owned());
                }
                continue;
            }
            if state != "present" {
                continue;
            }
            let Some(copy) = copy_of(key, object) else {
                continue;
            };
            let entry = newest.entry(object.to_owned()).or_insert(copy);
            if copy > *entry {
                *entry = copy;
            }
        }
    }
    let copies = request
        .names
        .iter()
        .map(|name| OriginCopiesAnswerCopiesItem {
            name: name.clone(),
            copy: newest
                .get(name)
                .filter(|_| !vetoed.contains(name))
                .map(ToString::to_string),
        })
        .collect();
    Ok(OriginCopiesAnswer { copies })
}

/// Records `copy` of `name` on `origin` as `present` for `artifact_id`: the ready transition's
/// binding of a copy its request names as new. A row of the copy that is already `present`
/// stays; one in another state refuses, since a condemned or deleted copy never comes back.
pub fn record_present(
    tx: &mut dyn Tx,
    origin: &str,
    name: &str,
    copy: &CopyId,
    artifact_id: &str,
) -> Result<()> {
    if ObjectName::parse(name).is_err() {
        return refuse(
            Refusal::InvalidRequest,
            format!("{name:?} is not an object name"),
        );
    }
    let key = [Value::text(origin), Value::text(copy_key(name, copy))];
    match tx.get(Table::ArtifactCopies, &key, Lock::Update)? {
        Some(row) if row.text("state")? == "present" => Ok(()),
        Some(row) => refuse(
            Refusal::LifecycleConflict,
            format!(
                "copy {} is {}, not present",
                copy_key(name, copy),
                row.text("state")?
            ),
        ),
        None => tx.insert(&Row::new(
            Table::ArtifactCopies,
            vec![
                key[0].clone(),
                key[1].clone(),
                Value::text(name),
                Value::text(artifact_id),
                Value::text("present"),
            ],
        )?),
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
