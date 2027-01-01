//! What a create reads of the store, from memory: a registered template version its reader may
//! read, a ready snapshot, and what the [`TemplateCatalog`], the [`PolicyCatalog`] and the
//! [`ToolkitCatalog`] hold.
//!
//! A template is asked of three tiers. The **catalog** holds the latest version of every name and
//! the highest with a ready startup checkpoint. The **kept reads** hold what the store answered
//! this replica beyond that: an older version, or the one a reader sees where a newer one is not
//! for it. The **store** is asked once for all who ask the same question at the same time. Both
//! copies are right under the template generation they were read at, not for a time, so an outage
//! of the store costs the creates nothing. That there is no such template only the store says, and
//! no such answer is kept: a template registered a moment ago is found.

use std::collections::hash_map::Entry;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::RegisteredPin;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{TemplateName, TenantId};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{InternalArtifactRecord, StoreTemplateRecord};
use agentrun_internal_api::path::InternalPath;
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::error::{ApiError, Result};
use crate::metrics::{REPLICA_METRICS, TemplateReadSource};
use crate::policy_catalog::PolicyCatalog;
use crate::store::StoreClient;
use crate::template_catalog::{TemplateCatalog, Wanted};
use crate::toolkits::ToolkitCatalog;

/// How long a kept read of a version its reader pinned answers. An older version can be deleted;
/// a replica the store does not reach hears nothing of it and must not start it for ever. The
/// latest version and the highest prepared one cannot be deleted.
pub const PINNED_MAX: Duration = Duration::from_secs(15 * 60);

/// How long a kept snapshot answers. A release or a revoked grant reaches a create that late.
pub const SNAPSHOT_FOR: Duration = Duration::from_secs(5);

/// How long a kept snapshot answers while the store does not. The node still verifies what it
/// reads.
pub const SNAPSHOT_STALE: Duration = Duration::from_secs(60);

/// The reads kept in one of the two halves.
pub const KEPT_PER_HALF: usize = 2_048;

/// Kept answers in two halves: a full young half becomes the old one, and a hit in the old half
/// moves the answer, so those in use survive.
#[derive(Debug)]
struct Halves<K, V> {
    young: AHashMap<K, (u64, Arc<V>)>,
    old: AHashMap<K, (u64, Arc<V>)>,
}

impl<K, V> Default for Halves<K, V> {
    fn default() -> Self {
        Halves {
            young: AHashMap::new(),
            old: AHashMap::new(),
        }
    }
}

impl<K: Clone + Eq + Hash, V> Halves<K, V> {
    /// The answer kept for `key` and when its read began.
    fn get(&mut self, key: &K) -> Option<(u64, Arc<V>)> {
        if let Some((at, value)) = self.young.get(key) {
            return Some((*at, Arc::clone(value)));
        }
        let (at, value) = self.old.remove(key)?;
        self.put(key.clone(), at, Arc::clone(&value));
        Some((at, value))
    }

    fn put(&mut self, key: K, at: u64, value: Arc<V>) {
        if self.young.len() >= KEPT_PER_HALF {
            self.old = std::mem::take(&mut self.young);
        }
        match self.young.entry(key) {
            // A read that began later is not taken back by a slow one from before it.
            Entry::Occupied(held) if held.get().0 > at => {}
            Entry::Occupied(mut held) => {
                held.insert((at, value));
            }
            Entry::Vacant(free) => {
                free.insert((at, value));
            }
        }
    }

    fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.young.retain(|key, _| keep(key));
        self.old.retain(|key, _| keep(key));
    }
}

/// One question about a template: who asks, and for what.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TemplateRead {
    reader: TenantId,
    name: TemplateName,
    wanted: Wanted,
}

/// Kept template reads. All of them belong to one generation.
#[derive(Debug, Default)]
struct KeptTemplates {
    generation: FeedMark,
    reads: Halves<TemplateRead, StoreTemplateRecord>,
}

impl KeptTemplates {
    /// The reads kept under `generation`; a newer one than the kept reads' ends them all.
    fn at(
        &mut self,
        generation: &FeedMark,
    ) -> Option<&mut Halves<TemplateRead, StoreTemplateRecord>> {
        if !self.generation.passed(generation) {
            *self = KeptTemplates {
                generation: generation.clone(),
                reads: Halves::default(),
            };
        }
        (*generation == self.generation).then_some(&mut self.reads)
    }
}

/// A snapshot and its reader. The right to read it is part of the store's answer.
type SnapshotRead = (TenantId, String);

/// An answer the callers of one question share.
type Shared<V> = std::result::Result<Arc<V>, Arc<ApiError>>;

/// What a replica holds of the store for its creates.
#[derive(Debug)]
pub struct Catalog {
    store: Arc<StoreClient>,
    clock: Arc<dyn Clock>,
    names: Arc<TemplateCatalog>,
    templates: Mutex<KeptTemplates>,
    template_flights: FlightGroup<(TemplateRead, FeedMark), Shared<StoreTemplateRecord>>,
    /// The kept snapshots, and how often one was forgotten.
    snapshots: Mutex<(u64, Halves<SnapshotRead, InternalArtifactRecord>)>,
    snapshot_flights: FlightGroup<(SnapshotRead, u64), Shared<InternalArtifactRecord>>,
    policies: Arc<PolicyCatalog>,
    toolkits: Arc<ToolkitCatalog>,
}

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

impl Catalog {
    /// A catalog reading `store`.
    pub fn new(store: Arc<StoreClient>, clock: Arc<dyn Clock>) -> Self {
        Catalog {
            names: Arc::new(TemplateCatalog::new(store.template_generation())),
            templates: Mutex::default(),
            template_flights: FlightGroup::new(),
            snapshots: Mutex::default(),
            snapshot_flights: FlightGroup::new(),
            policies: Arc::new(PolicyCatalog::new(Arc::clone(&store), Arc::clone(&clock))),
            toolkits: Arc::new(ToolkitCatalog::new(Arc::clone(&store))),
            store,
            clock,
        }
    }

    /// The store the catalog reads.
    pub fn store(&self) -> &Arc<StoreClient> {
        &self.store
    }

    /// The registered names.
    pub fn names(&self) -> &Arc<TemplateCatalog> {
        &self.names
    }

    /// The network policy versions.
    pub fn policies(&self) -> &Arc<PolicyCatalog> {
        &self.policies
    }

    /// The toolkits.
    pub fn toolkits(&self) -> &Arc<ToolkitCatalog> {
        &self.toolkits
    }

    /// The template version `pin` names that `reader` may read: the version it pins, else the
    /// latest. A version the reader may not read is not found.
    pub async fn template(
        &self,
        reader: TenantId,
        pin: &RegisteredPin,
    ) -> Result<Arc<StoreTemplateRecord>> {
        let wanted = pin.version().map_or(Wanted::Latest, Wanted::Version);
        self.version(reader, pin.name(), wanted).await
    }

    /// The highest version of `name` with a ready startup checkpoint that `reader` may read. None
    /// says that there is no such version, or no such name: the store does not tell them apart.
    pub async fn prepared(
        &self,
        reader: TenantId,
        name: &TemplateName,
    ) -> Result<Option<Arc<StoreTemplateRecord>>> {
        match self.version(reader, name, Wanted::Ready).await {
            Err(error) if error.public_code(OperationKind::Create) == PublicCode::NotFound => {
                Ok(None)
            }
            found => found.map(Some),
        }
    }

    /// `held`, a version of `name`, as the store has it now: for a create that would be refused for
    /// good by what this replica holds. A checkpoint that was finished a moment ago is in the store,
    /// and may not be heard of here yet.
    pub async fn stored(
        &self,
        reader: TenantId,
        name: &TemplateName,
        held: &StoreTemplateRecord,
    ) -> Result<Arc<StoreTemplateRecord>> {
        let version = u32::try_from(held.version).map_err(|e| {
            ApiError::refused(PublicCode::Internal, format!("a template's version: {e}"))
        })?;
        let read = TemplateRead {
            reader,
            name: name.clone(),
            wanted: Wanted::Version(version),
        };
        let asked = self.names.known();
        let now = self.clock.monotonic_ns();
        REPLICA_METRICS
            .template_reads_total
            .with(TemplateReadSource::Store)
            .inc();
        let record = Arc::new(self.read_version(&read).await?);
        if self.names.known() == asked
            && let Some(reads) = self.templates.lock().at(&asked)
        {
            reads.put(read, now, Arc::clone(&record));
        }
        Ok(record)
    }

    async fn version(
        &self,
        reader: TenantId,
        name: &TemplateName,
        wanted: Wanted,
    ) -> Result<Arc<StoreTemplateRecord>> {
        let reads = &REPLICA_METRICS.template_reads_total;
        if let Some(record) = self.names.resolve(reader, name, wanted) {
            reads.with(TemplateReadSource::Catalog).inc();
            return Ok(record);
        }
        // The answer is right under the generation known now: the store has reached it.
        let asked = self.names.known();
        let read = TemplateRead {
            reader,
            name: name.clone(),
            wanted,
        };
        let now = self.clock.monotonic_ns();
        let kept = self
            .templates
            .lock()
            .at(&asked)
            .and_then(|reads| reads.get(&read));
        if let Some((at, record)) = kept
            && (!matches!(wanted, Wanted::Version(_)) || now.saturating_sub(at) < nanos(PINNED_MAX))
        {
            reads.with(TemplateReadSource::Kept).inc();
            return Ok(record);
        }
        reads.with(TemplateReadSource::Store).inc();
        self.template_flights
            .run((read.clone(), asked.clone()), async || {
                let record = Arc::new(self.read_version(&read).await.map_err(Arc::new)?);
                // A generation that rose meanwhile ends the answer: it serves who asked.
                if self.names.known() == asked
                    && let Some(reads) = self.templates.lock().at(&asked)
                {
                    // Who asks for a name pins the version it stands for next.
                    if let Ok(version) = u32::try_from(record.version) {
                        let wanted = Wanted::Version(version);
                        let pinned = TemplateRead {
                            wanted,
                            ..read.clone()
                        };
                        reads.put(pinned, now, Arc::clone(&record));
                    }
                    reads.put(read.clone(), now, Arc::clone(&record));
                }
                Ok(record)
            })
            .await
            .map_err(|error| error.for_another())
    }

    async fn read_version(&self, read: &TemplateRead) -> Result<StoreTemplateRecord> {
        let mut path = InternalPath::new("/internal/v1/templates")
            .segment(read.name.tenant())
            .segment(read.name.name())
            .query("reader", read.reader);
        match read.wanted {
            Wanted::Latest => {}
            Wanted::Ready => path = path.query("kind", "ready_snapshot"),
            Wanted::Version(version) => path = path.query("version", version),
        }
        self.store.find(&path).await?.ok_or_else(|| {
            let version = match read.wanted {
                Wanted::Version(version) => format!("@{version}"),
                Wanted::Latest | Wanted::Ready => String::new(),
            };
            ApiError::refused(
                PublicCode::NotFound,
                format!(
                    "the template {}{version} is not the caller's to read",
                    read.name
                ),
            )
        })
    }

    /// The ready snapshot `snapshot`, where `reader` may read it. One that is not ready is the
    /// store's answer too, and is never kept: a create right after its publication finds it.
    pub async fn snapshot(
        &self,
        reader: TenantId,
        snapshot: &str,
    ) -> Result<Arc<InternalArtifactRecord>> {
        let read = (reader, snapshot.to_owned());
        let now = self.clock.monotonic_ns();
        let (forgotten, kept) = {
            let mut snapshots = self.snapshots.lock();
            (snapshots.0, snapshots.1.get(&read))
        };
        let age = |at: u64| now.saturating_sub(at);
        if let Some((at, record)) = &kept
            && age(*at) < nanos(SNAPSHOT_FOR)
        {
            return Ok(Arc::clone(record));
        }
        let answer = self
            .snapshot_flights
            .run((read.clone(), forgotten), async || {
                let record = Arc::new(self.read_snapshot(&read).await.map_err(Arc::new)?);
                let mut snapshots = self.snapshots.lock();
                if crate::convert::ready_descriptor(&record).is_some() && snapshots.0 == forgotten {
                    snapshots.1.put(read.clone(), now, Arc::clone(&record));
                }
                Ok(record)
            })
            .await;
        match (answer, kept) {
            (Err(error), Some((at, record)))
                if error.is_unreachable() && age(at) < nanos(SNAPSHOT_STALE) =>
            {
                Ok(record)
            }
            (answer, _) => answer.map_err(|error| error.for_another()),
        }
    }

    async fn read_snapshot(
        &self,
        (reader, snapshot): &SnapshotRead,
    ) -> Result<InternalArtifactRecord> {
        let path = InternalPath::new("/internal/v1/artifacts")
            .segment(snapshot)
            .query("reader", reader)
            .query("contents", false);
        self.store.find(&path).await?.ok_or_else(|| {
            ApiError::refused(
                PublicCode::NotFound,
                "the snapshot is not the caller's to read",
            )
        })
    }

    /// Forgets what is kept of the artifact `id`, which this replica released: no read from before
    /// is kept either.
    pub fn forget_snapshot(&self, id: &str) {
        let mut snapshots = self.snapshots.lock();
        snapshots.0 += 1;
        snapshots.1.retain(|(_, kept)| kept != id);
    }
}

#[cfg(test)]
#[path = "catalog.test.rs"]
mod tests;
