//! A collector's condemnation as the node holds it: the node records it before it answers,
//! with the candidates it may still read or name (its claims), and from the record on reads no
//! condemned copy it did not claim from the origin. The record is forgotten once the collector
//! tells the node the condemnation is purged.
//!
//! A candidate is the key of an object (`blobs/<name>`) or of a root (`roots/<digest>`). The
//! node claims what it holds for itself and may read again: an object of its publication store
//! (a publication not yet ready, or one whose objects a record, chain or head still names), an
//! image of its decoded store, and a root its publication store keeps. A `dry_run` or `observe`
//! condemnation is recorded and answered and refuses nothing; an `enforce` one makes every
//! unclaimed candidate untrusted: a fetch that would read one is refused, retryably, so the
//! start asks again and is handed the artifact's current copies. Under `observe` and `enforce`
//! alike each read that names an unclaimed candidate is counted, so a rollout that observes
//! shows what an enforced one would refuse. A publication touches no condemned copy: the cell
//! answers it present copies only, and a name without one goes to a new copy.
//!
//! The claims are gathered from the node's own directories and rows, holding no sandbox lock
//! and no gate, so a large node does not stall its restores while it answers.

use std::path::Path;
use std::sync::atomic::Ordering;

use agentrun_node_store::{BodyCodec, CondemnationRow, WriterUse};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::entry::remote::decoded_image;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::metrics::METRICS;

/// The table a condemnation's record is encoded for.
const TABLE: &str = "condemnations";

/// The most candidates one condemnation names.
pub const MAX_CANDIDATES: usize = 100_000;

/// A condemnation the node holds, as it reads back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldCondemnation {
    /// The origin it condemns copies of.
    pub origin: String,
    /// Its ID on that origin.
    pub id: u64,
    /// How it is enforced.
    pub mode: CondemnationMode,
    /// How many candidates it names.
    pub candidates: usize,
    /// How many of them the node claimed.
    pub claimed: usize,
}

/// How a condemnation is enforced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CondemnationMode {
    /// Answered and counted; nothing is deleted.
    DryRun,
    /// Answered; unclaimed candidates are only counted.
    Observe,
    /// Unclaimed candidates are untrusted: the node reads none of them.
    Enforce,
}

/// A condemnation's record: what the node answered, kept until the condemnation is purged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    mode: CondemnationMode,
    candidates: Vec<String>,
    claimed: Vec<String>,
}

/// The name of the object a candidate key names: `blobs/<name>` names `<name>`.
fn blob_of(candidate: &str) -> Option<&str> {
    candidate.strip_prefix("blobs/")
}

/// Whether the node claims `candidate`: it holds the object or root for itself under
/// `data_dir`.
fn claims(data_dir: &Path, candidate: &str) -> bool {
    let published = data_dir.join("published");
    if let Some(name) = blob_of(candidate) {
        if name.contains('/') || name.starts_with('.') {
            return false;
        }
        let held = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
        return held(&published.join("objects").join(name)) || held(&decoded_image(data_dir, name));
    }
    if let Some(root) = candidate.strip_prefix("roots/") {
        if root.contains('/') || root.starts_with('.') {
            return false;
        }
        return std::fs::symlink_metadata(published.join("roots").join(root))
            .is_ok_and(|meta| meta.is_file());
    }
    false
}

impl<D: Driver + 'static> Engine<D> {
    /// Holds the condemnation `id` of `origin`: records it with the node's claims before it
    /// answers them. A condemnation already held answers the claims it recorded.
    pub fn hold_condemnation(
        &self,
        origin: &str,
        id: u64,
        mode: CondemnationMode,
        candidates: Vec<String>,
    ) -> Result<Vec<String>> {
        let core = &self.core;
        core.check_alive()?;
        if origin.is_empty() {
            return Err(EngineError::invalid("a condemnation names its origin"));
        }
        if candidates.len() > MAX_CANDIDATES {
            return Err(EngineError::invalid(format!(
                "a condemnation names at most {MAX_CANDIDATES} candidates"
            )));
        }
        if let Some(held) = core
            .store
            .node()
            .read(|view| view.condemnation(origin, id))
            .context(StoreSnafu)?
        {
            let record: Record = held.body.decode(TABLE).context(StoreSnafu)?;
            return Ok(record.claimed);
        }
        let data_dir = core.settings.data_dir.clone();
        let claimed: Vec<String> = candidates
            .iter()
            .filter(|candidate| claims(&data_dir, candidate))
            .cloned()
            .collect();
        let record = Record {
            mode,
            candidates,
            claimed,
        };
        let row = CondemnationRow {
            origin_id: origin.to_owned(),
            condemnation_id: id,
            acknowledged: true,
            body: BodyCodec::json(TABLE, &record).context(StoreSnafu)?,
        };
        core.check_alive()?;
        let new = core
            .store
            .node()
            .write(WriterUse::Metadata, |txn| {
                let new = txn.condemnation(origin, id)?.is_none();
                txn.put_condemnation(&row)?;
                Ok(new)
            })
            .context(StoreSnafu)?;
        if new {
            core.condemnations.fetch_add(1, Ordering::AcqRel);
        }
        Ok(record.claimed)
    }

    /// Forgets the condemnation `id` of `origin`, which the collector purged, and every earlier
    /// one of the origin: a condemnation is recorded only once the ones before it are purged, and
    /// the collector tells the latest alone, so one given up in the round that purged a later one,
    /// or purged while this node was away, is let go here or never. Answers whether the node held
    /// any.
    pub fn forget_condemnation(&self, origin: &str, id: u64) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let held = core
            .store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.delete_condemnations_through(origin, id)
            })
            .context(StoreSnafu)?;
        core.condemnations
            .fetch_sub(held.try_into().unwrap_or(0), Ordering::AcqRel);
        Ok(held > 0)
    }

    /// The condemnations the node holds.
    pub fn condemnations(&self) -> Result<Vec<HeldCondemnation>> {
        let rows = self
            .core
            .store
            .node()
            .read(|view| view.condemnations())
            .context(StoreSnafu)?;
        rows.into_iter()
            .map(|row| {
                let record: Record = row.body.decode(TABLE).context(StoreSnafu)?;
                Ok(HeldCondemnation {
                    origin: row.origin_id,
                    id: row.condemnation_id,
                    mode: record.mode,
                    candidates: record.candidates.len(),
                    claimed: record.claimed.len(),
                })
            })
            .collect()
    }
}

/// The object names among `names`, which a start is about to read, that an enforced condemnation
/// the node holds makes untrusted: a candidate it did not claim. Counts each read of an
/// unclaimed candidate, one of an observed condemnation included, and each it refuses. Reads
/// the node database only while a condemnation is held.
pub(crate) fn untrusted<'a, D: Driver + 'static>(
    core: &Core<D>,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<String>> {
    if core.condemnations.load(Ordering::Acquire) == 0 {
        return Ok(Vec::new());
    }
    let rows = core
        .store
        .node()
        .read(|view| view.condemnations())
        .context(StoreSnafu)?;
    // Each unclaimed candidate, and whether an enforced condemnation names it.
    let mut condemned: ahash::AHashMap<String, bool> = ahash::AHashMap::new();
    for row in rows {
        let record: Record = row.body.decode(TABLE).context(StoreSnafu)?;
        if record.mode == CondemnationMode::DryRun {
            continue;
        }
        let enforced = record.mode == CondemnationMode::Enforce;
        let claimed: ahash::AHashSet<&str> = record.claimed.iter().map(String::as_str).collect();
        for candidate in &record.candidates {
            if !claimed.contains(candidate.as_str())
                && let Some(name) = blob_of(candidate)
            {
                *condemned.entry(name.to_owned()).or_default() |= enforced;
            }
        }
    }
    let (mut touched, mut refused) = (0, Vec::new());
    for name in names {
        if let Some(enforced) = condemned.get(name) {
            touched += 1;
            if *enforced {
                refused.push(name.to_owned());
            }
        }
    }
    METRICS.condemned_object_touches_total.add(touched);
    METRICS
        .condemned_reads_refused_total
        .add(u64::try_from(refused.len()).unwrap_or(u64::MAX));
    Ok(refused)
}

/// The object name a fetch's key reads: `objects/<name>.<copy>`, or the name itself.
pub(crate) fn object_name_of(key: &str) -> &str {
    match key.strip_prefix("objects/") {
        // A copy is a hyphenated UUID: the name is everything before its last dot.
        Some(rest) => rest.rsplit_once('.').map_or(rest, |(name, _)| name),
        None => key,
    }
}

#[cfg(test)]
#[path = "condemn.test.rs"]
mod tests;
