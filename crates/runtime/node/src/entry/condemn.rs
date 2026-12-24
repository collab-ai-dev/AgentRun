//! A collector's condemnation as the node holds it: the node records it before it answers, with
//! the candidates it may still read or name (its claims), and from the record on reads no
//! condemned copy it did not claim from the origin. The record is forgotten once the collector
//! tells the node the condemnation is purged.
//!
//! A candidate is the key of an object (`blobs/<name>`) or of a root (`roots/<digest>`) with the
//! copies of it the delete takes. The node claims a candidate by its key, whatever its copy, where
//! any holder of the node names it: the list of [`crate::entry::owners`], every read of an origin
//! that ran while the answer was gathered, and the files of its own stores. A holder whose record
//! does not read ends the answer with an error that names it: it is never taken for no claim, and
//! the collector waits.
//!
//! The claims are gathered holding no sandbox lock and no gate, so a large node does not stall its
//! restores while it answers: what a start reads meanwhile is remembered, and is claimed too.
//!
//! A `dry_run` or `observe` condemnation is recorded and answered and refuses nothing; an
//! `enforce` one makes the copies of every unclaimed candidate untrusted: a read that names one is
//! refused, retryably, so the start asks again and is handed the artifact's current copies. Under
//! `observe` and `enforce` alike each such read is counted, so a rollout that observes shows what
//! an enforced one would refuse. A condemnation that was decided before the node had it
//! ([`Engine::hold_decision`]) is held with no claims: a claim would only make the node trust a
//! copy that is being deleted.

use std::path::Path;
use std::sync::atomic::Ordering;

use agentrun_identity::CopyId;
use agentrun_node_store::{BodyCodec, CondemnationRow, WriterUse};
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::ObjectRead;
use crate::engine::{Core, Engine, Untrusted};
use crate::entry::owners::{Except, Named};
use crate::entry::remote::decoded_image;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::metrics::{Holder, METRICS};
use crate::subsystems::ServedClosure;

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

/// An object or a root a condemnation takes, at the copies its delete takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondemnedObject {
    /// `blobs/<name>` or `roots/<digest>`.
    pub key: String,
    /// The copies; none named: every one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<CopyId>,
}

impl From<String> for CondemnedObject {
    fn from(key: String) -> Self {
        CondemnedObject {
            key,
            copies: Vec::new(),
        }
    }
}

/// A condemnation's record: what the node answered, kept until the condemnation is purged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    mode: CondemnationMode,
    candidates: Vec<CondemnedObject>,
    claimed: Vec<String>,
}

impl Record {
    /// Adds to `untrusted` what the node reads no more under this condemnation.
    fn distrust(&self, untrusted: &mut Untrusted) {
        if self.mode == CondemnationMode::DryRun {
            return;
        }
        let refused = self.mode == CondemnationMode::Enforce;
        let claimed: ahash::AHashSet<&str> = self.claimed.iter().map(String::as_str).collect();
        for candidate in &self.candidates {
            if !claimed.contains(candidate.key.as_str())
                && let Some(name) = blob_of(&candidate.key)
            {
                untrusted.add(name, &candidate.copies, refused);
            }
        }
    }
}

/// What the condemnations `rows` leave untrusted. One that does not read trusts nothing: its
/// purge ends that, since a row is let go by its number.
pub(crate) fn untrusted_of(rows: &[CondemnationRow]) -> Untrusted {
    let mut untrusted = Untrusted::default();
    for row in rows {
        match row.body.decode::<Record>(TABLE) {
            Ok(record) => record.distrust(&mut untrusted),
            Err(error) => {
                tracing::error!(origin = row.origin_id, condemnation = row.condemnation_id, %error, "a held condemnation does not read: the node reads no origin until it is purged");
                untrusted.refuse_all(format!("{} of {}", row.condemnation_id, row.origin_id));
            }
        }
    }
    untrusted
}

/// The name of the object a candidate key names: `blobs/<name>` names `<name>`.
fn blob_of(candidate: &str) -> Option<&str> {
    candidate.strip_prefix("blobs/")
}

/// The path the holders name a candidate by.
fn path_of(candidate: &str) -> Option<String> {
    match blob_of(candidate) {
        Some(name) => Some(format!("objects/{name}")),
        None => candidate
            .starts_with("roots/")
            .then(|| candidate.to_owned()),
    }
}

/// Whether a store of the node's own holds the file `candidate` names: an object or a root under
/// one of `stores`, or an image decoded under one of `data_dirs`.
fn held_file(stores: &[&Path], data_dirs: &[std::path::PathBuf], candidate: &str) -> bool {
    let held = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
    let Some((kind, name)) = candidate.split_once('/') else {
        return false;
    };
    if name.contains('/') || name.starts_with('.') {
        return false;
    }
    let dir = match kind {
        "blobs" => "objects",
        "roots" => "roots",
        _ => return false,
    };
    stores.iter().any(|store| held(&store.join(dir).join(name)))
        || (kind == "blobs"
            && data_dirs
                .iter()
                .any(|data_dir| held(&decoded_image(data_dir, name))))
}

impl<D: Driver + 'static> Core<D> {
    /// Everything the node may still read or name, by the paths the holders name, while a pending
    /// condemnation remembers what is read meanwhile.
    fn held_paths(&self, laying_out: &[std::path::PathBuf]) -> Result<Vec<Named>> {
        // The runs being laid out when the walk began: one that is done by now has its record in
        // its VM's directory, which the holders read after this.
        let mut paths = std::collections::BTreeSet::new();
        for directory in laying_out {
            let closure = ServedClosure::read(directory).map_err(|error| {
                let who = format!("the closure in {}", directory.display());
                crate::entry::owners::unreadable(who, &error)
            })?;
            for read in closure.iter().flat_map(ObjectRead::of_closure) {
                paths.insert(format!("objects/{}", read.name));
            }
        }
        let mut named = self.holders(Except::Nothing)?.named;
        named.push(Named {
            holder: Holder::Read,
            paths,
        });
        Ok(named)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Holds the condemnation `id` of `origin`: records it with the node's claims before it
    /// answers them. A condemnation already held answers the claims it recorded. A holder whose
    /// record does not read is an error, and nothing is held.
    pub fn hold_condemnation(
        &self,
        origin: &str,
        id: u64,
        mode: CondemnationMode,
        candidates: Vec<impl Into<CondemnedObject>>,
    ) -> Result<Vec<String>> {
        let candidates: Vec<CondemnedObject> = candidates.into_iter().map(Into::into).collect();
        let core = &self.core;
        let _one = core.condemning.lock();
        if let Some(claimed) = self.held_claims(origin, id, candidates.len())? {
            return Ok(claimed);
        }
        let pending = core.reads.pend();
        let gathered = core.held_paths(&pending.laying_out);
        METRICS
            .condemnation_holders_unreadable
            .set(i64::from(gathered.is_err()));
        let held = gathered?;
        let stores = [core.publication_dir(), core.installed_dir()];
        let stores: Vec<&Path> = stores.iter().map(std::path::PathBuf::as_path).collect();
        let data_dirs = core.settings.shard_dirs();
        let holder = |key: &str| {
            let path = path_of(key)?;
            let named = held.iter().find(|named| named.paths.contains(&path));
            named
                .map(|named| named.holder)
                .or_else(|| held_file(&stores, &data_dirs, key).then_some(Holder::File))
        };
        let holders: Vec<Option<Holder>> = candidates.iter().map(|c| holder(&c.key)).collect();
        // The answer is fixed with what was read meanwhile, and from here on a start reads no
        // copy it did not claim. The record follows, and the answer the record.
        let record = core.reads.fix(pending, |read, untrusted| {
            let mut claimed = Vec::new();
            for (candidate, holder) in candidates.iter().zip(holders) {
                let read = || blob_of(&candidate.key).is_some_and(|name| read.contains(name));
                if let Some(holder) = holder.or_else(|| read().then_some(Holder::Read)) {
                    METRICS.condemnation_claims_total.with(holder).inc();
                    claimed.push(candidate.key.clone());
                }
            }
            let record = Record {
                mode,
                candidates,
                claimed,
            };
            record.distrust(untrusted);
            record
        });
        self.record_condemnation(origin, id, &record)?;
        Ok(record.claimed)
    }

    /// Holds the condemnation `id` of `origin`, which was decided without this node: the copies
    /// of `doomed` are being deleted, so it claims none and reads none.
    pub fn hold_decision(
        &self,
        origin: &str,
        id: u64,
        mode: CondemnationMode,
        doomed: Vec<impl Into<CondemnedObject>>,
    ) -> Result<()> {
        let doomed: Vec<CondemnedObject> = doomed.into_iter().map(Into::into).collect();
        let core = &self.core;
        let _one = core.condemning.lock();
        if self.held_claims(origin, id, doomed.len())?.is_some() {
            return Ok(());
        }
        let record = Record {
            mode,
            candidates: doomed,
            claimed: Vec::new(),
        };
        core.reads
            .fix(core.reads.pend(), |_, untrusted| record.distrust(untrusted));
        self.record_condemnation(origin, id, &record)
    }

    /// The claims recorded for the condemnation `id` of `origin`, where the node holds it; a
    /// condemnation of `candidates` objects it cannot hold is refused.
    fn held_claims(&self, origin: &str, id: u64, candidates: usize) -> Result<Option<Vec<String>>> {
        self.core.check_alive()?;
        if origin.is_empty() {
            return Err(EngineError::invalid("a condemnation names its origin"));
        }
        if candidates > MAX_CANDIDATES {
            return Err(EngineError::invalid(format!(
                "a condemnation names at most {MAX_CANDIDATES} candidates"
            )));
        }
        let held = self
            .core
            .store
            .node()
            .read(|view| view.condemnation(origin, id))
            .context(StoreSnafu)?;
        held.map(|held| {
            let record: Record = held.body.decode(TABLE).context(StoreSnafu)?;
            Ok(record.claimed)
        })
        .transpose()
    }

    /// Records a condemnation whose untrusted copies are refused already; where the record
    /// fails, they are what the rows say again.
    fn record_condemnation(&self, origin: &str, id: u64, record: &Record) -> Result<()> {
        let core = &self.core;
        let recorded = BodyCodec::json(TABLE, record).and_then(|body| {
            let row = CondemnationRow {
                origin_id: origin.to_owned(),
                condemnation_id: id,
                acknowledged: true,
                body,
            };
            core.store
                .node()
                .write(WriterUse::Metadata, |txn| txn.put_condemnation(&row))
        });
        match recorded {
            Ok(_) => {
                core.condemnations.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
            Err(error) => {
                if let Err(again) = self.distrust_held() {
                    tracing::warn!(error = %again, "the held condemnations do not read: a copy no condemnation took may be refused");
                }
                Err(error).context(StoreSnafu)
            }
        }
    }

    /// Reads what the held condemnations leave untrusted again.
    fn distrust_held(&self) -> Result<()> {
        let rows = self
            .core
            .store
            .node()
            .read(|view| view.condemnations())
            .context(StoreSnafu)?;
        self.core.reads.distrust(untrusted_of(&rows));
        Ok(())
    }

    /// Forgets the condemnation `id` of `origin`, which the collector purged, and every earlier
    /// one of the origin: a condemnation is recorded only once the ones before it are purged, and
    /// the collector tells the latest alone, so one given up in the round that purged a later one,
    /// or purged while this node was away, is let go here or never. Answers whether the node held
    /// any.
    pub fn forget_condemnation(&self, origin: &str, id: u64) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let _one = core.condemning.lock();
        let held = core
            .store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.delete_condemnations_through(origin, id)
            })
            .context(StoreSnafu)?;
        if held > 0 {
            self.distrust_held()?;
        }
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

#[cfg(test)]
#[path = "condemn.test.rs"]
mod tests;
