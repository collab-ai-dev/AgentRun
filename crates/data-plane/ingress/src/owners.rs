//! Owner resolution: which node to send a request for a sandbox to.
//!
//! | Source | Content | Kept |
//! |---|---|---|
//! | Route cache | Owners an API server named | Bounded; an entry goes when its node is passed or leaves the node table |
//! | Node table | Tag to data-plane origin of each admitted node | Refreshed every period, and for an unknown tag at most every `unknown_tag_refresh` |
//! | API owner resolution | `GET /internal/v1/data-plane/sandboxes/{id}/owner` | Into the route cache |
//!
//! The order: the cached owner (if not tried); a remembered tombstone; the node the ID's tag
//! names; any other remembered refusal; an API server, naming the nodes that answered
//! `not_here`, one question per sandbox and candidate set at a time. **The tag is a hint and never
//! decides the owner**: only an owner's answer or an API server's does. Refusals are remembered
//! (`gone` for 60 s; absent, cancelled and archived for 2 s; restoring and unavailable for the
//! given `Retry-After`, at most 60 s), except one given while an unreachable node was among the
//! candidates.
//!
//! A known owner that lately opened no connection or gave no answer is asked about before it is
//! used again ([`PeerHealth`]):
//!
//! | An API server | The known owner |
//! |---|---|
//! | Names another node | Is left aside; the other node is used and kept as the route |
//! | Names the same node, or none answers | Is used: the mark never refuses a request |
//! | Refuses the sandbox | Is left aside; the refusal is the answer |

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};
use agentrun_internal_api::models::{DataPlaneNodeTable, DataPlaneOwner};
use agentrun_singleflight::FlightGroup;
use arc_swap::ArcSwapOption;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use crate::cache::Cache;
use crate::error::{ApiError, GoneSnafu, NotFoundSnafu, OwnerUnresolvedSnafu, RequestError};
use crate::metrics::{ForwardOutcome, LookupSource, METRICS};
use crate::node_table::{NodeTable, NodeTableFile, normalize_origin};
use crate::peers::{PeerHealth, PeerMark, SILENT_MEMORY, UNREACHABLE_MEMORY};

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
        origin: Arc<str>,
        /// How it was found.
        source: LookupSource,
    },
    /// Nowhere: the client is answered.
    Refuse(Refusal),
}

/// The candidates one request has passed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempts {
    passed: Vec<Arc<str>>,
    not_here: Vec<Arc<str>>,
    unreachable: Option<Arc<str>>,
}

impl Attempts {
    /// `origin` answered a marked `not_here`.
    pub fn not_here(&mut self, origin: &Arc<str>) {
        self.passed.push(Arc::clone(origin));
        self.not_here.push(Arc::clone(origin));
    }

    /// No connection to `origin` opened.
    pub fn unreachable(&mut self, origin: &Arc<str>) {
        self.passed.push(Arc::clone(origin));
        self.unreachable = Some(Arc::clone(origin));
    }

    /// Whether `origin` was passed.
    pub fn passed(&self, origin: &str) -> bool {
        self.passed.iter().any(|p| **p == *origin)
    }

    /// The candidates passed.
    pub fn count(&self) -> usize {
        self.passed.len()
    }
}

/// A refusal as it is remembered.
#[derive(Clone, Debug)]
struct Remembered {
    refusal: Refusal,
    until: Instant,
    /// The unreachable node behind an `owner_unavailable`: the refusal stands while that node is
    /// marked, no longer.
    because: Option<Arc<str>>,
}

/// An API resolution, shared by every request that asks the same question at once.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Resolution {
    Owner(Arc<str>),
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
    routes: Cache<Arc<str>>,
    refusals: Cache<Remembered>,
    /// When an API server was last asked about a sandbox because its known owner is marked.
    asked: Cache<Instant>,
    peers: PeerHealth,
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
            routes: Cache::new(settings.route_cache_entries),
            refusals: Cache::new(settings.route_cache_entries),
            asked: Cache::new(settings.route_cache_entries),
            peers: PeerHealth::default(),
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
    pub fn routes(&self) -> &Cache<Arc<str>> {
        &self.routes
    }

    /// What is held against the owners.
    pub fn peers(&self) -> &PeerHealth {
        &self.peers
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
        self.peers.sweep(|origin| table.tag(origin).is_some());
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
        let cached = self
            .routes
            .get(sandbox)
            .filter(|origin| !attempts.passed(origin));
        let (origin, source) = if let Some(origin) = cached {
            (origin, LookupSource::Cache)
        } else {
            let remembered = self.remembered(sandbox);
            if remembered == Some(Refusal::Gone) {
                return Candidate::Refuse(Refusal::Gone);
            }
            match self.birth_node(sandbox, attempts) {
                Some(origin) => (origin, LookupSource::Tag),
                None => {
                    return match remembered {
                        Some(refusal) => Candidate::Refuse(refusal),
                        None => self.resolve(sandbox, attempts).await,
                    };
                }
            }
        };
        let mark = self.peers.mark(&origin);
        if mark != PeerMark::Well
            && let Some(other) = self.ask_first(sandbox, attempts, &origin, mark).await
        {
            METRICS.forwards_total.with(ForwardOutcome::Skipped).inc();
            return other;
        }
        METRICS.lookups_total.with(source).inc();
        Candidate::Owner { origin, source }
    }

    /// The node the ID's tag names, unless the request passed it. An unknown tag asks for a new
    /// table.
    fn birth_node(&self, sandbox: &SandboxId, attempts: &Attempts) -> Option<Arc<str>> {
        let table = self.table.load();
        let Some(origin) = table.as_ref().and_then(|table| table.origin(sandbox.tag())) else {
            self.refresh_wanted.notify_one();
            return None;
        };
        (!attempts.passed(origin)).then(|| Arc::clone(origin))
    }

    /// The refusal remembered for `sandbox`; one that ended goes.
    fn remembered(&self, sandbox: &SandboxId) -> Option<Refusal> {
        let held = self.refusals.get(sandbox)?;
        let stands = held.until > Instant::now()
            && held
                .because
                .as_ref()
                .is_none_or(|origin| self.peers.mark(origin) == PeerMark::Unreachable);
        if !stands {
            self.refusals
                .remove_if(sandbox, |other| other.until == held.until);
            return None;
        }
        Some(held.refusal)
    }

    /// What to do instead of using `known`, an owner with a `mark`; `None` to use it.
    async fn ask_first(
        &self,
        sandbox: &SandboxId,
        attempts: &Attempts,
        known: &Arc<str>,
        mark: PeerMark,
    ) -> Option<Candidate> {
        if let Some(refusal) = self.remembered(sandbox) {
            return Some(Candidate::Refuse(refusal));
        }
        // An answer that named another node is in the route cache, and one that refused is
        // remembered: a question asked lately found nothing better than the known owner.
        let stands = match mark {
            PeerMark::Silent => SILENT_MEMORY,
            PeerMark::Unreachable | PeerMark::Well => UNREACHABLE_MEMORY,
        };
        if self
            .asked
            .get(sandbox)
            .is_some_and(|asked| asked + stands > Instant::now())
        {
            return None;
        }
        let answer = self.ask(sandbox, attempts).await;
        self.asked.insert(*sandbox, Instant::now());
        match answer {
            Resolution::Owner(origin) if origin == *known || attempts.passed(&origin) => None,
            Resolution::Owner(origin) => Some(self.moved_to(sandbox, origin)),
            Resolution::Refused(refusal, memory) => {
                let unreachable = (mark == PeerMark::Unreachable).then_some(known);
                self.remember(sandbox, refusal, memory, unreachable);
                Some(Candidate::Refuse(refusal))
            }
            Resolution::Unavailable => None,
        }
    }

    /// Asks an API server for the owner of `sandbox`, naming the nodes that answered
    /// `not_here`, and keeps what it answers.
    pub async fn resolve(&self, sandbox: &SandboxId, attempts: &Attempts) -> Candidate {
        match self.ask(sandbox, attempts).await {
            Resolution::Owner(origin) => {
                if attempts.passed(&origin) {
                    // The sandbox exists, so no refusal stands; its route is one this request
                    // found wrong, so none is kept.
                    self.refusals.remove_if(sandbox, |_| true);
                    return Candidate::Refuse(Refusal::OwnerUnavailable);
                }
                self.moved_to(sandbox, origin)
            }
            Resolution::Refused(refusal, memory) => {
                self.remember(sandbox, refusal, memory, attempts.unreachable.as_ref());
                Candidate::Refuse(refusal)
            }
            Resolution::Unavailable => Candidate::Refuse(Refusal::OwnerUnavailable),
        }
    }

    fn moved_to(&self, sandbox: &SandboxId, origin: Arc<str>) -> Candidate {
        self.routes.insert(*sandbox, Arc::clone(&origin));
        self.refusals.remove_if(sandbox, |_| true);
        Candidate::Owner {
            origin,
            source: LookupSource::Api,
        }
    }

    /// Remembers a refusal. While a node this replica cannot reach is among the candidates, the
    /// cut may be this replica's own: then only "no owner answers" is remembered, for a moment,
    /// so that a dead node does not cost each request of its sandboxes a dial and a question.
    fn remember(
        &self,
        sandbox: &SandboxId,
        refusal: Refusal,
        memory: Duration,
        unreachable: Option<&Arc<str>>,
    ) {
        let memory = match (unreachable, refusal) {
            (None, _) => memory,
            (Some(_), Refusal::OwnerUnavailable) => memory.min(UNREACHABLE_MEMORY),
            (Some(_), Refusal::NotFound | Refusal::OwnerUnresolved | Refusal::Gone) => return,
        };
        self.refusals.insert(
            *sandbox,
            Remembered {
                refusal,
                until: Instant::now() + memory,
                because: unreachable.cloned(),
            },
        );
    }

    /// One question to the API servers, shared by every request that asks the same at once.
    async fn ask(&self, sandbox: &SandboxId, attempts: &Attempts) -> Resolution {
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
        self.flights
            .run((sandbox, not_here), move || async move {
                METRICS.lookups_total.with(LookupSource::Api).inc();
                match control.owner(&sandbox, &tags).await {
                    Ok(owner) => match normalize_origin(&owner.data_plane_address) {
                        Some(origin) if owner.sandbox_id == sandbox.to_string() => {
                            Resolution::Owner(Arc::from(origin))
                        }
                        _ => Resolution::Unavailable,
                    },
                    Err(error) => {
                        tracing::debug!(sandbox = %sandbox, error = %error, "owner resolution refused");
                        classify(&error)
                    }
                }
            })
            .await
    }

    /// `origin` was passed for `sandbox`: its route cache entry goes.
    pub fn passed(&self, sandbox: &SandboxId, origin: &str) {
        self.routes.remove_if(sandbox, |cached| **cached == *origin);
    }
}

#[cfg(test)]
#[path = "owners.test.rs"]
mod tests;
