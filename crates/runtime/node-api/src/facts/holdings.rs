//! The node's template holdings as the fact streams state them: each template record the node
//! holds whose identity resolves, by its reference, with its identity digest and readiness: the
//! templates it holds whole, and those it holds at their head, stated from their head records
//! (a template held whole states its own record). The holdings revision starts at 0 and rises by
//! one each time a read finds another set.
//!
//! Each flag is computed on its own:
//!
//! - `encoded`, `realized` and `head` from the template's root as the engine holds it: the remote
//!   plane's stores hold every layer of every image; the decoded store holds every image; each
//!   image is encoded or realized, carries its bootstrap inline, or its head job is held. A
//!   template the node assembled from a local root has no remote root, so every flag is false.
//! - `hot` where the root's head is held and the push names the template at `hot` or `full` with
//!   startup checkpoints of the node's class, each laid out here and warmed: at `hot` its wanted
//!   hot entries in the ledger, at `full` its chains whole. A template with no checkpoint of the
//!   node's class has no hot data, so its head alone is not hot; at `full` it is hot once its
//!   root is whole (encoded or realized), since the level then asks nothing the node lacks. A
//!   template pushed at `head` or `disk` is not hot.
//! - `flat_disk` and `flat_memory` where the push names the template with startup checkpoints of
//!   the node's class, each laid out here with that form settled.
//!
//! The records are the start assembly's, one file per template under its directory and under
//! the directory of the templates held at their head beside it; a read lists them again only
//! when the modification time of either moved or [`REREAD_AFTER`] passed, and computes the flags
//! again at most every [`REFLAG_AFTER`]. What never changes of a root (its images and their
//! chains) is kept once the node was told every image's chain.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agentrun_fact_wire::limits::TEMPLATES;
use agentrun_identity::ArtifactId;
use agentrun_node::subsystems::TemplateRecord;
use agentrun_node::{DistributionLevel, Engine, RootHolding, RootShape, StartupHolding};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::start::digest_of;
use crate::startups::TemplateStartups;

/// The longest a read keeps the records it listed while the directory's time stands.
pub const REREAD_AFTER: Duration = Duration::from_secs(30);

/// The longest a read keeps the flags it computed.
pub const REFLAG_AFTER: Duration = Duration::from_secs(5);

/// The readiness bits.
const HEAD: u8 = 1;
const ENCODED: u8 = 2;
const REALIZED: u8 = 4;
const HOT: u8 = 8;
const FLAT_DISK: u8 = 16;
const FLAT_MEMORY: u8 = 32;

/// One holding: its identity digest and its readiness byte (head 1, encoded 2, realized 4, hot
/// 8, flat disk 16, flat memory 32).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Holding {
    /// `sha256:` and 64 hex digits of the template's identity.
    pub identity_digest: String,
    /// The readiness byte.
    pub readiness: u8,
}

/// The holdings at one revision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holdings {
    /// The holdings revision.
    pub revision: u64,
    /// Each template held, by reference.
    pub templates: BTreeMap<String, Holding>,
    /// The node holds more: these are the ones it may state.
    pub cut: bool,
}

/// What the holdings read of the node: its templates' roots and its laid-out startup checkpoints.
pub trait HoldingSource {
    /// The shape of the root `record`'s VM stands on; none where it stands outside the decoded
    /// store.
    fn root_shape(&self, record: &TemplateRecord) -> Option<RootShape>;
    /// What the node holds now of the root `shape` names.
    fn root_holding(&self, shape: &RootShape) -> RootHolding;
    /// What the node holds of each startup checkpoint laid out here.
    fn startup_holdings(&self) -> Vec<(ArtifactId, StartupHolding)>;
}

impl<D: Driver + 'static> HoldingSource for Engine<D> {
    fn root_shape(&self, record: &TemplateRecord) -> Option<RootShape> {
        Engine::root_shape(self, &record.spec)
    }

    fn root_holding(&self, shape: &RootShape) -> RootHolding {
        Engine::root_holding(self, shape)
    }

    fn startup_holdings(&self) -> Vec<(ArtifactId, StartupHolding)> {
        Engine::startup_holdings(self)
    }
}

/// What a read knows of a root's shape.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shape {
    /// Not read yet, or read before the node was told every image's chain.
    Unread,
    /// The root stands outside the decoded store.
    Local,
    /// Every image's chain is known.
    Complete(RootShape),
}

/// One template record as a read keeps it.
#[derive(Clone, Debug)]
struct Known {
    identity_digest: String,
    record: TemplateRecord,
    shape: Shape,
}

#[derive(Debug, Default)]
struct Cached {
    /// The modification times of the template directory and of the head directory.
    modified: (Option<SystemTime>, Option<SystemTime>),
    read_at: Option<Instant>,
    flagged_at: Option<Instant>,
    known: BTreeMap<String, Known>,
    holdings: Arc<Holdings>,
}

/// The holdings of the template records under one directory, and of the head records beside it.
#[derive(Debug)]
pub struct TemplateHoldings {
    dir: PathBuf,
    heads: PathBuf,
    cached: Mutex<Cached>,
}

impl TemplateHoldings {
    /// The holdings of the records under `dir`, and of the head records beside it.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        TemplateHoldings {
            heads: agentrun_node::subsystems::template_heads_dir(&dir),
            dir,
            cached: Mutex::new(Cached::default()),
        }
    }

    /// The holdings now: the records read again where the directory changed, the flags computed
    /// again where [`REFLAG_AFTER`] passed, from `source` and the pushed templates' startup
    /// checkpoints `pushed` answers. A record that does not read, or whose identity does not
    /// resolve, is left out with a warning.
    pub fn read(
        &self,
        source: &dyn HoldingSource,
        pushed: &dyn Fn() -> BTreeMap<String, TemplateStartups>,
    ) -> Arc<Holdings> {
        let modified_of = |dir: &Path| std::fs::metadata(dir).and_then(|meta| meta.modified()).ok();
        let modified = (modified_of(&self.dir), modified_of(&self.heads));
        let mut cached = self.cached.lock();
        let listed = cached
            .read_at
            .is_some_and(|read_at| read_at.elapsed() < REREAD_AFTER)
            && modified.0.is_some()
            && cached.modified == modified;
        let flagged = cached
            .flagged_at
            .is_some_and(|flagged_at| flagged_at.elapsed() < REFLAG_AFTER);
        if listed && flagged {
            return Arc::clone(&cached.holdings);
        }
        let first = cached.read_at.is_none();
        if !listed {
            let before = std::mem::take(&mut cached.known);
            cached.known = read_records(&self.dir, &self.heads, before);
            cached.modified = modified;
            cached.read_at = Some(Instant::now());
        }
        let pushed = pushed();
        // Read only where a pushed template has a checkpoint laid out here.
        let startups: ahash::AHashMap<ArtifactId, StartupHolding> =
            if pushed.values().all(|template| template.held.is_empty()) {
                ahash::AHashMap::new()
            } else {
                source.startup_holdings().into_iter().collect()
            };
        let mut templates = BTreeMap::new();
        for (reference, known) in &mut cached.known {
            let readiness = readiness(source, known, pushed.get(reference), &startups);
            templates.insert(
                reference.clone(),
                Holding {
                    identity_digest: known.identity_digest.clone(),
                    readiness,
                },
            );
        }
        let cut = keep_within(&mut templates, TEMPLATES);
        if cut != cached.holdings.cut || templates != cached.holdings.templates {
            let revision = cached.holdings.revision + u64::from(!first);
            cached.holdings = Arc::new(Holdings {
                revision,
                templates,
                cut,
            });
        }
        cached.flagged_at = Some(Instant::now());
        Arc::clone(&cached.holdings)
    }
}

/// Leaves out what is past `limit`, which readers refuse: first the templates the node holds no
/// bytes of. Whether there were such.
fn keep_within(templates: &mut BTreeMap<String, Holding>, limit: usize) -> bool {
    let Some(past) = templates.len().checked_sub(limit).filter(|past| *past > 0) else {
        return false;
    };
    tracing::warn!(
        held = templates.len(),
        limit,
        "more templates than a node may state: some are left out"
    );
    let mut order: Vec<(bool, &String)> = templates
        .iter()
        .map(|(reference, held)| (held.readiness != 0, reference))
        .collect();
    order.sort_unstable();
    let left_out: Vec<String> = order
        .into_iter()
        .take(past)
        .map(|(_, reference)| reference.clone())
        .collect();
    for reference in left_out {
        templates.remove(&reference);
    }
    true
}

/// The readiness byte of the template `known` keeps, its root read through `source`, `pushed`
/// its startup checkpoints of the node's class where the push names it, `startups` what the
/// node holds of each laid out here.
fn readiness(
    source: &dyn HoldingSource,
    known: &mut Known,
    pushed: Option<&TemplateStartups>,
    startups: &ahash::AHashMap<ArtifactId, StartupHolding>,
) -> u8 {
    if known.shape == Shape::Unread {
        known.shape = match source.root_shape(&known.record) {
            None => Shape::Local,
            Some(shape) if shape.complete() => Shape::Complete(shape),
            Some(shape) => {
                // Read again at the next computation: the node may be told its chains meanwhile.
                return flags(source.root_holding(&shape), pushed, startups);
            }
        };
    }
    match &known.shape {
        Shape::Local | Shape::Unread => 0,
        Shape::Complete(shape) => flags(source.root_holding(shape), pushed, startups),
    }
}

fn flags(
    root: RootHolding,
    pushed: Option<&TemplateStartups>,
    startups: &ahash::AHashMap<ArtifactId, StartupHolding>,
) -> u8 {
    // Every startup checkpoint of the node's class laid out here and holding what `held` asks.
    let all = |held: fn(&StartupHolding) -> bool| {
        pushed.is_some_and(|pushed| {
            pushed.unheld == 0
                && !pushed.held.is_empty()
                && pushed
                    .held
                    .iter()
                    .all(|artifact| startups.get(artifact).is_some_and(held))
        })
    };
    // What the level fills of the checkpoints ahead of a start is held. A class with none has
    // no hot entry to hold; at `full` it has no chain left to fill once the root is whole.
    let warmed = pushed.is_some_and(|pushed| match pushed.level {
        DistributionLevel::Head | DistributionLevel::Disk => false,
        DistributionLevel::Full if pushed.held.is_empty() && pushed.unheld == 0 => {
            root.encoded || root.realized
        }
        DistributionLevel::Hot | DistributionLevel::Full => all(|held| held.warmed),
    });
    let mut readiness = 0;
    for (on, bit) in [
        (root.head, HEAD),
        (root.encoded, ENCODED),
        (root.realized, REALIZED),
        (root.head && warmed, HOT),
        (all(|held| held.flat_disk), FLAT_DISK),
        (all(|held| held.flat_memory), FLAT_MEMORY),
    ] {
        if on {
            readiness |= bit;
        }
    }
    readiness
}

/// The records under `dir`, then those of the templates held at their head under `heads` that
/// `dir` holds no record of, each keeping what `before` knew of its root where its identity is
/// the same.
fn read_records(
    dir: &Path,
    heads: &Path,
    mut before: BTreeMap<String, Known>,
) -> BTreeMap<String, Known> {
    let mut templates = BTreeMap::new();
    let listed = |dir: &Path| -> Vec<(String, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .filter(|(name, _)| !name.starts_with('.') && name.ends_with(".json"))
            .collect()
    };
    let read = |path: &Path, head: bool| -> Option<TemplateRecord> {
        let bytes = std::fs::read(path).ok()?;
        if head {
            serde_json::from_slice::<agentrun_node::subsystems::TemplateHeadRecord>(&bytes)
                .ok()
                .map(|head| head.template)
        } else {
            serde_json::from_slice::<TemplateRecord>(&bytes).ok()
        }
    };
    let records = listed(dir)
        .into_iter()
        .map(|(name, path)| (name, path, false))
        .chain(
            listed(heads)
                .into_iter()
                .map(|(name, path)| (name, path, true)),
        );
    for (name, path, head) in records {
        let Some(record) = read(&path, head) else {
            tracing::warn!(record = %name, "a template record that does not read is not stated");
            continue;
        };
        let Some(identity) = &record.identity else {
            tracing::warn!(
                template = %record.reference,
                "a template whose identity does not resolve is not stated"
            );
            continue;
        };
        // A template held whole states its own record.
        if head && templates.contains_key(&record.reference) {
            continue;
        }
        match digest_of("a template identity", identity) {
            Ok(digest) => {
                let identity_digest = digest.to_string();
                let shape = before
                    .remove(&record.reference)
                    .filter(|known| known.identity_digest == identity_digest)
                    .map_or(Shape::Unread, |known| known.shape);
                templates.insert(
                    record.reference.clone(),
                    Known {
                        identity_digest,
                        record,
                        shape,
                    },
                );
            }
            Err(error) => tracing::warn!(template = %record.reference, %error, "an identity"),
        }
    }
    templates
}

#[cfg(test)]
#[path = "holdings.test.rs"]
mod tests;
