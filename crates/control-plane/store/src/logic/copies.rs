//! The physical copies of an origin: which copy of each object name is `present`, so a publication
//! reuses it instead of uploading the object again, and the binding of the copies a record names.
//!
//! A copy's row is keyed by the copy's own key (`objects/<name>.<copy>`,
//! `roots/sha256:<hex>.<copy>`), and says what is certain of it:
//!
//! - no row: no record ever named the copy;
//! - `present`: a committed record named it, and nothing took it since;
//! - `condemned`: an unfinished enforce condemnation took it, and may put it back;
//! - `lost`: the origin was found without it, by a node that read it or by the collector's listing.
//!   No lookup answers it and nothing leaves the state, so the next publication uploads its object
//!   again: a wrong report costs one upload;
//! - `deleted`: the decision to delete it is committed. Its bytes may be gone at any time from then
//!   on, so the state is never left.
//!
//! A name answers the newest of its `present` copies (a copy ID is a UUIDv7, so the newest is the
//! greatest), or none.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_internal_api::models::{
    LostArtifact, LostArtifactPage, ObjectCopyRef, OriginCopiesAnswer,
    OriginCopiesAnswerCopiesItem, OriginCopiesRequest, OriginCopyPage, OriginMissingAnswer,
    OriginMissingCopies,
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
/// A copy the origin was found without.
pub const LOST: &str = "lost";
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

/// The most copies one report names.
pub const MAX_MISSING: usize = 256;

/// The most rows one page of artifacts with lost objects reads.
const LOST_ROWS: i64 = 4096;

/// Whether `key` is the key of a physical copy.
fn is_copy_key(key: &str) -> bool {
    let Some((object, copy)) = key.rsplit_once('.') else {
        return false;
    };
    let named = match (
        object.strip_prefix("objects/"),
        object.strip_prefix("roots/"),
    ) {
        (Some(name), _) => ObjectName::parse(name).is_ok(),
        (None, Some(root)) => ObjectDigest::parse(root).is_ok(),
        (None, None) => false,
    };
    named && CopyId::parse(copy).is_ok()
}

/// Marks those of these copies `lost` that are `present`. It removes nothing at the origin and
/// changes no artifact.
pub fn lose(
    tx: &mut dyn Tx,
    origin: &str,
    request: &OriginMissingCopies,
) -> Result<OriginMissingAnswer> {
    let keys: BTreeSet<&str> = request.keys.iter().map(String::as_str).collect();
    if keys.is_empty() || keys.len() > MAX_MISSING {
        return refuse(
            Refusal::InvalidRequest,
            format!("a report names 1 to {MAX_MISSING} copies"),
        );
    }
    if let Some(key) = keys.iter().find(|key| !is_copy_key(key)) {
        return refuse(
            Refusal::InvalidRequest,
            format!("{key:?} is not the key of a copy"),
        );
    }
    let named = [
        Cond::Eq("origin", Value::text(origin)),
        Cond::In("copy_key", keys.into_iter().map(Value::text).collect()),
        Cond::Eq("state", Value::text(PRESENT)),
    ];
    // Every writer of these rows locks them in the order of their keys.
    let mut held = Select::from(Table::ArtifactCopies)
        .asc("copy_key")
        .lock(Lock::Update);
    held.filter = named.to_vec();
    if tx.pluck(&held, "copy_key")?.is_empty() {
        return Ok(OriginMissingAnswer::new(0));
    }
    let now = tx.now_ms()?;
    let lost = tx.update_where(
        Table::ArtifactCopies,
        &named,
        &[
            ("state", Value::text(LOST)),
            ("decided_at", Value::Int(now)),
        ],
    )?;
    Ok(OriginMissingAnswer::new(lost))
}

/// The `present` copies of `origin` that a record named before `before`, in the order of their
/// keys: the origin must hold each of them.
pub fn page(
    tx: &mut dyn Tx,
    origin: &str,
    before: i64,
    after: Option<&str>,
    limit: i64,
) -> Result<OriginCopyPage> {
    let mut select = Select::from(Table::ArtifactCopies)
        .when(Cond::Eq("origin", Value::text(origin)))
        .when(Cond::Eq("state", Value::text(PRESENT)))
        .when(Cond::Lt("created_at", Value::Int(before)))
        .asc("copy_key")
        .limit(limit);
    if let Some(after) = after {
        select = select.when(Cond::Gt("copy_key", Value::text(after)));
    }
    let mut keys = Vec::new();
    for value in tx.pluck(&select, "copy_key")? {
        if let Value::Text(key) = value {
            keys.push(key);
        }
    }
    let full = keys.len() as i64 >= limit;
    let next = keys.last().filter(|_| full).cloned();
    Ok(OriginCopyPage::new(keys, next))
}

/// The ready artifacts that may name a lost copy: each names an object of which a copy is lost, and
/// was ready before the loss was found. Which copy of the object it names, no row says.
pub fn lost_artifacts(
    tx: &mut dyn Tx,
    origin: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<LostArtifactPage> {
    let lost = tx.select(
        &Select::from(Table::ArtifactCopies)
            .when(Cond::Eq("origin", Value::text(origin)))
            .when(Cond::Eq("state", Value::text(LOST))),
    )?;
    let mut found: BTreeMap<&str, i64> = BTreeMap::new();
    for row in &lost {
        let at = row.opt_int("decided_at")?.unwrap_or(i64::MAX);
        let last = found.entry(row.text("object")?).or_insert(at);
        *last = (*last).max(at);
    }
    if found.is_empty() {
        return Ok(LostArtifactPage::new(Vec::new(), None));
    }
    let mut select = Select::from(Table::ArtifactBlobs)
        .when(Cond::In(
            "digest",
            found.keys().map(|d| Value::text(*d)).collect(),
        ))
        .asc("artifact_id")
        .limit(LOST_ROWS);
    if let Some(after) = after {
        select = select.when(Cond::Gt("artifact_id", Value::text(after)));
    }
    let rows = tx.select(&select)?;
    let mut named: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for row in &rows {
        let objects = named.entry(row.text("artifact_id")?).or_default();
        objects.push(row.text("digest")?);
    }
    let mut cut = rows.len() as i64 >= LOST_ROWS;
    if cut && named.len() > 1 {
        // The rows of the last one may go on behind the page.
        named.pop_last();
    }
    let bound = usize::try_from(limit).unwrap_or(usize::MAX);
    cut |= named.len() > bound;
    while named.len() > bound {
        named.pop_last();
    }
    let last = named.keys().next_back().filter(|_| cut);
    let next = last.map(|id| (*id).to_owned());
    let artifacts = tx.select(
        &Select::from(Table::Artifacts)
            .when(Cond::In(
                "artifact_id",
                named.keys().map(|id| Value::text(*id)).collect(),
            ))
            .when(Cond::Eq("state", Value::text("ready")))
            .asc("artifact_id"),
    )?;
    let mut out = Vec::with_capacity(artifacts.len());
    for row in &artifacts {
        let id = row.text("artifact_id")?;
        let ready = row.int("updated_at")?;
        let before = |object: &&&str| found.get(**object).is_some_and(|lost| ready <= *lost);
        let objects = named
            .get(id)
            .map_or(0, |all| all.iter().filter(before).count());
        if objects > 0 {
            out.push(LostArtifact::new(
                id.to_owned(),
                row.text("tenant_id")?.to_owned(),
                objects as u64,
            ));
        }
    }
    Ok(LostArtifactPage::new(out, next))
}

/// The row of one copy, in `state`, written at `now`.
pub(super) fn row(
    origin: &str,
    key: &str,
    object: &str,
    artifact_id: Option<&str>,
    state: &str,
    now: i64,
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
            Value::Int(now),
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
    let names: Vec<&str> = request.names.iter().map(String::as_str).collect();
    let newest = newest(tx, origin, &names)?;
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

/// The newest present copy on `origin` of each of `names` that has one.
pub fn newest(tx: &mut dyn Tx, origin: &str, names: &[&str]) -> Result<BTreeMap<String, CopyId>> {
    let wanted: BTreeSet<&str> = names.iter().copied().collect();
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
    Ok(newest)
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
    let now = tx.now_ms()?;
    let new: Vec<Row> = named
        .iter()
        .filter(|(_, (_, new))| *new)
        .map(|(key, (object, _))| row(origin, key, object, Some(artifact_id), PRESENT, now))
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
