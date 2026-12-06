//! The node's template holdings as the fact streams state them: each template record the node
//! holds whose identity resolves, by its reference, with its identity digest and readiness. The
//! holdings revision starts at 0 and rises by one each time a read finds another set.
//!
//! Each flag is computed on its own:
//!
//! - `encoded`, `realized` and `head` from the template's root as the engine holds it: the remote
//!   plane's stores hold every layer of every image; the decoded store holds every image; every
//!   image is encoded, every image is realized, or every image carries its bootstrap inline. A
//!   template the node assembled from a local root has no remote root, so every flag is false.
//! - `hot` where the root's head is held and the push names the template at `hot` or `full` with
//!   startup checkpoints of the node's class, each laid out here and warmed: at `hot` its wanted
//!   hot entries in the ledger, at `full` its chains whole. A template pushed at `head` or `disk`,
//!   or with no checkpoint of the node's class, is not hot.
//! - `flat_disk` and `flat_memory` where the push names the template with startup checkpoints of
//!   the node's class, each laid out here with that form settled.
//!
//! The records are the start assembly's, one file per template under its directory; a read
//! lists the directory again only when its modification time moved or [`REREAD_AFTER`] passed,
//! and computes the flags again at most every [`REFLAG_AFTER`]. What never changes of a root (its
//! images and their chains) is kept once the node was told every image's chain.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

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
    modified: Option<SystemTime>,
    read_at: Option<Instant>,
    flagged_at: Option<Instant>,
    known: BTreeMap<String, Known>,
    holdings: Arc<Holdings>,
}

/// The holdings of the template records under one directory.
#[derive(Debug)]
pub struct TemplateHoldings {
    dir: PathBuf,
    cached: Mutex<Cached>,
}

impl TemplateHoldings {
    /// The holdings of the records under `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        TemplateHoldings {
            dir: dir.into(),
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
        let modified = std::fs::metadata(&self.dir)
            .and_then(|meta| meta.modified())
            .ok();
        let mut cached = self.cached.lock();
        let listed = cached
            .read_at
            .is_some_and(|read_at| read_at.elapsed() < REREAD_AFTER)
            && modified.is_some()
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
            cached.known = read_records(&self.dir, before);
            cached.modified = modified;
            cached.read_at = Some(Instant::now());
        }
        let pushed = pushed();
        let startups: ahash::AHashMap<ArtifactId, StartupHolding> = if pushed.is_empty() {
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
        if templates != cached.holdings.templates {
            let revision = cached.holdings.revision + u64::from(!first);
            cached.holdings = Arc::new(Holdings {
                revision,
                templates,
            });
        }
        cached.flagged_at = Some(Instant::now());
        Arc::clone(&cached.holdings)
    }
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
    let warms = pushed.is_some_and(|pushed| {
        matches!(
            pushed.level,
            DistributionLevel::Hot | DistributionLevel::Full
        )
    });
    let mut readiness = 0;
    for (on, bit) in [
        (root.head, HEAD),
        (root.encoded, ENCODED),
        (root.realized, REALIZED),
        (root.head && warms && all(|held| held.warmed), HOT),
        (all(|held| held.flat_disk), FLAT_DISK),
        (all(|held| held.flat_memory), FLAT_MEMORY),
    ] {
        if on {
            readiness |= bit;
        }
    }
    readiness
}

/// The records under `dir`, each keeping what `before` knew of its root where its identity is
/// the same.
fn read_records(dir: &Path, mut before: BTreeMap<String, Known>) -> BTreeMap<String, Known> {
    let mut templates = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return templates;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        let record = std::fs::read(entry.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<TemplateRecord>(&bytes).ok());
        let Some(record) = record else {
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
