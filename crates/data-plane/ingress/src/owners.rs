//! Owner resolution: which node to send a request for a sandbox to.
//!
//! | Source | Content | Kept |
//! |---|---|---|
//! | Route cache | Owners an API server named | Bounded; an entry goes when its node is passed |
//! | Node table | Tag to data-plane origin of each admitted node | Refreshed every period, and for an unknown tag at most every `unknown_tag_refresh` |
//! | API owner resolution | `GET /internal/v1/data-plane/sandboxes/{id}/owner` | Into the route cache |
//!
//! The order: the cached owner (if not tried); a remembered tombstone; the node the ID's tag
//! names; any other remembered refusal; an API server, naming the nodes that answered
//! `not_here`, one question per sandbox and candidate set at a time. **The tag is a hint and never
//! decides the owner**: only an owner's answer or an API server's does. Refusals are remembered
//! (`gone` for 60 s; absent, cancelled and archived for 2 s; restoring and unavailable for the
//! given `Retry-After`), except one given while an unreachable node was among the candidates. The
//! caches are split by sandbox into 64 shards, each with its own lock on a cache line of its own.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};
use agentrun_internal_api::models::{DataPlaneNodeTable, DataPlaneOwner};
use agentrun_singleflight::FlightGroup;
use arc_swap::ArcSwapOption;
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use crate::error::{ApiError, GoneSnafu, NotFoundSnafu, OwnerUnresolvedSnafu, RequestError};
use crate::metrics::{LookupSource, METRICS};
use crate::node_table::{NodeTable, NodeTableFile, normalize_origin};

/// The shards of each cache.
pub const SHARDS: usize = 64;

/// Owners a request is sent to at most.
pub const MAX_CANDIDATES: usize = 3;

/// How long a `gone` answer is remembered.
pub const GONE_MEMORY: Duration = Duration::from_secs(60);

/// How long an absent, cancelled or archived answer is remembered.
pub const ABSENT_MEMORY: Duration = Duration::from_secs(2);

/// The control plane's two read-only routes.
pub trait ControlPlane: Send + Sync + 'static {
    /// The node table.
    fn node_table(&self) -> impl Future<Output = Result<DataPlaneNodeTable, ApiError>> + Send;

    /// The owner of `sandbox`, given the nodes that answered `not_here`.
    fn owner(
        &self,
        sandbox: &SandboxId,
        not_here: &[NodeTag],
    ) -> impl Future<Output = Result<DataPlaneOwner, ApiError>> + Send;
}

/// An API server's refusal, as the client is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// Absent, or a cancelled attempt.
    NotFound,
    /// Archived.
    OwnerUnresolved,
    /// Deleted.
    Gone,
    /// Restoring, unreachable, or no answer.
    OwnerUnavailable,
}

impl Refusal {
    /// The answer.
    pub fn error(self) -> RequestError {
        match self {
            Refusal::NotFound => NotFoundSnafu.build(),
            Refusal::OwnerUnresolved => OwnerUnresolvedSnafu.build(),
            Refusal::Gone => GoneSnafu.build(),
            Refusal::OwnerUnavailable => {
                RequestError::owner_unavailable("no owner of the sandbox answered")
            }
        }
    }
}

/// Where the next request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Candidate {
    /// To this owner origin.
    Owner {
        /// The owner's data-plane origin.
        origin: String,
        /// How it was found.
        source: LookupSource,
    },
    /// Nowhere: the client is answered.
    Refuse(Refusal),
}

/// The candidates one request has passed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempts {
    passed: Vec<String>,
    not_here: Vec<String>,
    unreachable: bool,
}

impl Attempts {
    /// `origin` answered a marked `not_here`.
    pub fn not_here(&mut self, origin: &str) {
        self.passed.push(origin.to_owned());
        self.not_here.push(origin.to_owned());
    }

    /// No connection to `origin` opened.
    pub fn unreachable(&mut self, origin: &str) {
        self.passed.push(origin.to_owned());
        self.unreachable = true;
    }

    /// Whether `origin` was passed.
    pub fn passed(&self, origin: &str) -> bool {
        self.passed.iter().any(|p| p == origin)
    }

    /// The candidates passed.
    pub fn count(&self) -> usize {
        self.passed.len()
    }

    /// Whether an unreachable node was among the candidates.
    pub fn saw_unreachable(&self) -> bool {
        self.unreachable
    }
}

/// One shard of a cache: its lock on a cache line of its own.
type Shard<V> = CachePadded<Mutex<ahash::AHashMap<SandboxId, V>>>;

/// A cache split by sandbox into [`SHARDS`] shards, each under its own lock and on its own cache
/// line, each bounded.
pub struct Shards<V> {
    shards: Box<[Shard<V>]>,
    per_shard: usize,
    hasher: ahash::RandomState,
}

impl<V> std::fmt::Debug for Shards<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shards")
            .field("per_shard", &self.per_shard)
            .finish_non_exhaustive()
    }
}

impl<V: Clone> Shards<V> {
    /// A cache of about `entries` entries.
    pub fn new(entries: usize) -> Self {
        Shards {
            shards: (0..SHARDS)
                .map(|_| CachePadded::new(Mutex::new(ahash::AHashMap::new())))
                .collect(),
            per_shard: entries.div_ceil(SHARDS).max(1),
            hasher: ahash::RandomState::new(),
        }
    }

    fn shard(&self, key: &SandboxId) -> &Mutex<ahash::AHashMap<SandboxId, V>> {
        let index = usize::try_from(self.hasher.hash_one(key) % SHARDS as u64).unwrap_or(0);
        &self.shards[index]
    }

    /// The entry of `key`.
    pub fn get(&self, key: &SandboxId) -> Option<V> {
        self.shard(key).lock().get(key).cloned()
    }

    /// Sets the entry of `key`; a full shard lets one entry go.
    pub fn insert(&self, key: SandboxId, value: V) {
        let mut shard = self.shard(&key).lock();
        if !shard.contains_key(&key)
            && shard.len() >= self.per_shard
            && let Some(evicted) = shard.keys().next().copied()
        {
            shard.remove(&evicted);
        }
        shard.insert(key, value);
    }

    /// Removes the entry of `key` when `pred` holds of it.
    pub fn remove_if(&self, key: &SandboxId, pred: impl FnOnce(&V) -> bool) {
        let mut shard = self.shard(key).lock();
        if shard.get(key).is_some_and(pred) {
            shard.remove(key);
        }
    }

    /// The entries, every shard locked in turn: for tests and metrics.
    pub fn len(&self) -> usize {
        self.shards.iter().map(|s| s.lock().len()).sum()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// An API resolution, shared by every request that asks the same question at once.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Resolution {
    Owner(String),
    Refused(Refusal, Duration),
    Unavailable,
}

fn classify(error: &ApiError) -> Resolution {
    match error {
        ApiError::Refused {
            code, retry_after, ..
        } => match code.as_str() {
            "not_found" | "attempt_cancelled" => {
                Resolution::Refused(Refusal::NotFound, ABSENT_MEMORY)
            }
            "explicit_resume_required" => {
                Resolution::Refused(Refusal::OwnerUnresolved, ABSENT_MEMORY)
            }
            "gone" => Resolution::Refused(Refusal::Gone, GONE_MEMORY),
            "restoring" | "owner_unavailable" => Resolution::Refused(
                Refusal::OwnerUnavailable,
                retry_after.unwrap_or(Duration::from_secs(1)),
            ),
            _ => Resolution::Unavailable,
        },
        ApiError::Unavailable { .. } => Resolution::Unavailable,
    }
}

/// The bounds of owner resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookupSettings {
    /// Owners the route cache keeps.
    pub route_cache_entries: usize,
    /// The node table's refresh period.
    pub refresh_period: Duration,
    /// The shortest wait between two refreshes for an unknown tag.
    pub unknown_tag_refresh: Duration,
}

/// The owner lookup of one replica.
pub struct OwnerLookup<C> {
    control: Arc<C>,
    settings: LookupSettings,
    table: ArcSwapOption<NodeTable>,
    file: Option<NodeTableFile>,
    routes: Shards<String>,
    refusals: Shards<(Refusal, Instant)>,
    flights: FlightGroup<(SandboxId, Vec<NodeTag>), Resolution>,
    refresh_wanted: Notify,
}

impl<C> std::fmt::Debug for OwnerLookup<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnerLookup")
            .field("settings", &self.settings)
            .field("nodes", &self.table.load().as_ref().map(|t| t.len()))
            .finish_non_exhaustive()
    }
}

impl<C: ControlPlane> OwnerLookup<C> {
    /// A lookup asking `control`, starting from the table kept in `file`, if it reads.
    pub fn new(control: Arc<C>, settings: LookupSettings, file: Option<NodeTableFile>) -> Self {
        let kept = file.as_ref().and_then(NodeTableFile::load);
        if let Some(table) = &kept {
            METRICS
                .node_table_nodes
                .set(i64::try_from(table.len()).unwrap_or(i64::MAX));
        }
        OwnerLookup {
            control,
            settings,
            table: ArcSwapOption::new(kept.map(Arc::new)),
            file,
            routes: Shards::new(settings.route_cache_entries),
            refusals: Shards::new(settings.route_cache_entries),
            flights: FlightGroup::new(),
            refresh_wanted: Notify::new(),
        }
    }

    /// Whether a node table is loaded: the replica is ready.
    pub fn ready(&self) -> bool {
        self.table.load().is_some()
    }

    /// The node table now.
    pub fn table(&self) -> Option<Arc<NodeTable>> {
        self.table.load_full()
    }

    /// The route cache.
    pub fn routes(&self) -> &Shards<String> {
        &self.routes
    }

    /// Installs a table and keeps it in the file.
    pub fn install(&self, table: NodeTable) {
        METRICS
            .node_table_nodes
            .set(i64::try_from(table.len()).unwrap_or(i64::MAX));
        if let Some(file) = &self.file
            && let Err(error) = file.store(&table)
        {
            tracing::warn!(path = %file.path().display(), error = %error, "cannot keep the node table");
        }
        self.table.store(Some(Arc::new(table)));
    }

    /// Reads the node table from an API server and installs it.
    pub async fn refresh(&self) -> Result<usize, ApiError> {
        let answer = self.control.node_table().await?;
        let table = NodeTable::new(&answer);
        if table.skipped() > 0 {
            tracing::warn!(skipped = table.skipped(), "node table entries do not parse");
        }
        let nodes = table.len();
        self.install(table);
        Ok(nodes)
    }

    /// Refreshes the table every period, and soon after an unknown tag, until `stop` is set.
    pub async fn run_refresh(self: Arc<Self>, mut stop: watch::Receiver<bool>) {
        loop {
            if *stop.borrow() {
                return;
            }
            match self.refresh().await {
                Ok(nodes) => tracing::debug!(nodes, "refreshed the node table"),
                Err(error) => {
                    METRICS.node_table_refresh_failures_total.inc();
                    tracing::warn!(error = %error, "cannot refresh the node table");
                }
            }
            let refreshed = Instant::now();
            tokio::select! {
                _ = tokio::time::sleep(self.settings.refresh_period) => {}
                _ = self.refresh_wanted.notified() => {
                    // An unknown tag asks for a refresh, at most every `unknown_tag_refresh`.
                    tokio::select! {
                        _ = tokio::time::sleep_until(refreshed + self.settings.unknown_tag_refresh) => {}
                        _ = stop.changed() => return,
                    }
                }
                _ = stop.changed() => return,
            }
        }
    }

    /// The next candidate for a request of `sandbox` that has passed `attempts`.
    pub async fn next(&self, sandbox: &SandboxId, attempts: &Attempts) -> Candidate {
        if let Some(origin) = self.routes.get(sandbox)
            && !attempts.passed(&origin)
        {
            METRICS.lookups_total.with(LookupSource::Cache).inc();
            return Candidate::Owner {
                origin,
                source: LookupSource::Cache,
            };
        }
        let now = Instant::now();
        let remembered = self
            .refusals
            .get(sandbox)
            .filter(|(_, until)| *until > now)
            .map(|(refusal, _)| refusal);
        if remembered == Some(Refusal::Gone) {
            return Candidate::Refuse(Refusal::Gone);
        }
        match self.table.load().as_ref() {
            Some(table) => match table.origin(sandbox.tag()) {
                Some(origin) if !attempts.passed(origin) => {
                    METRICS.lookups_total.with(LookupSource::Tag).inc();
                    return Candidate::Owner {
                        origin: origin.to_owned(),
                        source: LookupSource::Tag,
                    };
                }
                Some(_) => {}
                None => self.refresh_wanted.notify_one(),
            },
            None => self.refresh_wanted.notify_one(),
        }
        if let Some(refusal) = remembered {
            return Candidate::Refuse(refusal);
        }
        self.resolve(sandbox, attempts).await
    }

    /// Asks an API server for the owner of `sandbox`, naming the nodes that answered
    /// `not_here`, and keeps what it answers.
    pub async fn resolve(&self, sandbox: &SandboxId, attempts: &Attempts) -> Candidate {
        let table = self.table.load_full();
        let mut not_here: Vec<NodeTag> = attempts
            .not_here
            .iter()
            .filter_map(|origin| table.as_ref().and_then(|t| t.tag(origin)))
            .collect();
        not_here.sort();
        not_here.dedup();
        let sandbox = *sandbox;
        let control = Arc::clone(&self.control);
        let tags = not_here.clone();
        let resolution = self
            .flights
            .run((sandbox, not_here), move || async move {
                METRICS.lookups_total.with(LookupSource::Api).inc();
                match control.owner(&sandbox, &tags).await {
                    Ok(owner) => match normalize_origin(&owner.data_plane_address) {
                        Some(origin) if owner.sandbox_id == sandbox.to_string() => {
                            Resolution::Owner(origin)
                        }
                        _ => Resolution::Unavailable,
                    },
                    Err(error) => {
                        tracing::debug!(sandbox = %sandbox, error = %error, "owner resolution refused");
                        classify(&error)
                    }
                }
            })
            .await;
        match resolution {
            Resolution::Owner(origin) => {
                self.routes.insert(sandbox, origin.clone());
                self.refusals.remove_if(&sandbox, |_| true);
                if attempts.passed(&origin) {
                    return Candidate::Refuse(Refusal::OwnerUnavailable);
                }
                Candidate::Owner {
                    origin,
                    source: LookupSource::Api,
                }
            }
            Resolution::Refused(refusal, memory) => {
                if !attempts.saw_unreachable() {
                    self.refusals
                        .insert(sandbox, (refusal, Instant::now() + memory));
                }
                Candidate::Refuse(refusal)
            }
            Resolution::Unavailable => Candidate::Refuse(Refusal::OwnerUnavailable),
        }
    }

    /// `origin` was passed for `sandbox`: its route cache entry goes.
    pub fn passed(&self, sandbox: &SandboxId, origin: &str) {
        self.routes.remove_if(sandbox, |cached| cached == origin);
    }
}

#[cfg(test)]
#[path = "owners.test.rs"]
mod tests;
