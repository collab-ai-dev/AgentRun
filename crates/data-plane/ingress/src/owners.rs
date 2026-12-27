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
//! (`gone` for 60 s; absent and cancelled for 2 s, archived for 250 ms; restoring and unavailable for
//! the given `Retry-After`, at most 60 s), except one given while an unreachable node was among the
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
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_error::ErrorExt;
use agentrun_identity::{NodeTag, RequestId, SandboxId};
use agentrun_internal_api::models::{DataPlaneNodeTable, DataPlaneOwner};
use agentrun_singleflight::FlightGroup;
use ahash::AHashMap;
use arc_swap::ArcSwapOption;
use parking_lot::Mutex;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use crate::api::AnswerClass;
use crate::cache::Cache;
use crate::error::{
    ApiError, GoneSnafu, NotFoundSnafu, OwnerUnavailableSnafu, OwnerUnresolvedSnafu, RequestError,
    RestoringSnafu, SHORTEST_WAIT,
};
use crate::metrics::{ForwardOutcome, LookupSource, METRICS};
use crate::node_table::{NodeTable, normalize_origin};
use crate::peers::{PeerHealth, PeerMark, SILENT_MEMORY, UNREACHABLE_MEMORY};
use crate::streams::OwnerStreams;

/// Owners a request is sent to at most.
pub const MAX_CANDIDATES: usize = 3;

/// How long a `gone` answer is remembered.
pub const GONE_MEMORY: Duration = Duration::from_secs(60);

/// How long an absent or cancelled answer is remembered.
pub const ABSENT_MEMORY: Duration = Duration::from_secs(2);

/// How long an archived answer is remembered: the caller resumes the sandbox next, and reaches it at
/// once.
pub const ARCHIVED_MEMORY: Duration = Duration::from_millis(250);

/// The longest a `Retry-After` is remembered: a wrong one must not hide a sandbox.
pub const LONGEST_MEMORY: Duration = Duration::from_secs(60);

/// A node table, and which API server answered it.
#[derive(Clone, Debug, PartialEq)]
pub struct TableAnswer {
    /// The table.
    pub table: DataPlaneNodeTable,
    /// The index of the API server.
    pub endpoint: usize,
}

/// The control plane's two read-only routes.
pub trait ControlPlane: Send + Sync + 'static {
    /// The API servers.
    fn endpoints(&self) -> usize;

    /// The node table of an API server outside `passed`.
    fn node_table(
        &self,
        passed: &[usize],
    ) -> impl Future<Output = Result<TableAnswer, ApiError>> + Send;

    /// The owner of `sandbox`, given the nodes that answered `not_here`, asked for the request
    /// `request_id`.
    fn owner(
        &self,
        sandbox: &SandboxId,
        not_here: &[NodeTag],
        request_id: Option<RequestId>,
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
    /// A restore of it is on its way.
    Restoring,
    /// No owner answers, or no API server did.
    OwnerUnavailable,
}

impl Refusal {
    /// How long the refusal is remembered; `retry_after` is what the API server said.
    fn memory(self, retry_after: Option<Duration>) -> Duration {
        match self {
            Refusal::NotFound => ABSENT_MEMORY,
            Refusal::OwnerUnresolved => ARCHIVED_MEMORY,
            Refusal::Gone => GONE_MEMORY,
            Refusal::Restoring | Refusal::OwnerUnavailable => {
                retry_after.unwrap_or(SHORTEST_WAIT).min(LONGEST_MEMORY)
            }
        }
    }

    /// Whether the same request cannot succeed before somebody changes the sandbox.
    pub fn is_settled(self) -> bool {
        match self {
            Refusal::NotFound | Refusal::OwnerUnresolved | Refusal::Gone => true,
            Refusal::Restoring | Refusal::OwnerUnavailable => false,
        }
    }

    /// The answer, with the wait before the next try where one helps.
    pub fn error(self, retry_after: Duration) -> RequestError {
        match self {
            Refusal::NotFound => NotFoundSnafu.build(),
            Refusal::OwnerUnresolved => OwnerUnresolvedSnafu.build(),
            Refusal::Gone => GoneSnafu.build(),
            Refusal::Restoring => RestoringSnafu { retry_after }.build(),
            Refusal::OwnerUnavailable => OwnerUnavailableSnafu {
                reason: "no owner of the sandbox answered",
                retry_after,
            }
            .build(),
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
    Refuse {
        /// Why.
        refusal: Refusal,
        /// How long the answer stands.
        retry_after: Duration,
    },
}

/// The candidates one request has passed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempts {
    passed: Vec<Arc<str>>,
    not_here: Vec<Arc<str>>,
    unreachable: Option<Arc<str>>,
    request_id: Option<RequestId>,
}

impl Attempts {
    /// Those of the request `request_id`, which passed none yet.
    pub fn of(request_id: RequestId) -> Self {
        Attempts {
            request_id: Some(request_id),
            ..Attempts::default()
        }
    }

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

impl Candidate {
    /// No owner is known now.
    fn no_owner() -> Self {
        Candidate::Refuse {
            refusal: Refusal::OwnerUnavailable,
            retry_after: SHORTEST_WAIT,
        }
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

impl Remembered {
    /// The refusal, for the time that is left of it.
    fn answer(&self) -> Candidate {
        Candidate::Refuse {
            refusal: self.refusal,
            retry_after: self.until.saturating_duration_since(Instant::now()),
        }
    }
}

/// An API resolution, shared by every request that asks the same question at once.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Resolution {
    Owner(Arc<str>),
    Refused(Refusal, Duration),
    Unavailable,
}

fn classify(error: &ApiError) -> Resolution {
    match error.class() {
        AnswerClass::Sandbox(refusal) => {
            Resolution::Refused(refusal, refusal.memory(error.retry_after()))
        }
        AnswerClass::Credential | AnswerClass::Unanswered => Resolution::Unavailable,
    }
}

/// An owner an API server named.
#[derive(Clone, Debug)]
pub(crate) struct CachedRoute {
    pub(crate) origin: Arc<str>,
    /// The refreshes of the node table before it was written.
    pub(crate) seen: u64,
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
    settings: Mutex<LookupSettings>,
    table: ArcSwapOption<NodeTable>,
    /// The newest table, for the task that keeps it.
    newest: watch::Sender<Option<Arc<NodeTable>>>,
    /// The successful refreshes.
    refreshes: AtomicU64,
    /// The answers without a node in a row.
    empty_answers: AtomicU32,
    /// The tunnels, by the owner they lead to.
    streams: Arc<OwnerStreams>,
    /// The owners with a tunnel that are not in the table, and since when.
    absent: Mutex<AHashMap<Arc<str>, Instant>>,
    routes: Cache<CachedRoute>,
    refusals: Cache<Remembered>,
    /// When an API server was last asked about a sandbox because its known owner is marked.
    asked: Cache<Instant>,
    peers: PeerHealth,
    flights: FlightGroup<(SandboxId, Vec<NodeTag>), (Resolution, Option<RequestId>)>,
    refresh_wanted: Notify,
}

impl<C: ControlPlane> std::fmt::Debug for OwnerLookup<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnerLookup")
            .field("settings", &self.settings())
            .field("nodes", &self.table.load().as_ref().map(|t| t.len()))
            .finish_non_exhaustive()
    }
}

impl<C: ControlPlane> OwnerLookup<C> {
    /// A lookup asking `control`, starting from the table `kept` by an earlier process.
    pub fn new(control: Arc<C>, settings: LookupSettings, kept: Option<NodeTable>) -> Self {
        if let Some(table) = &kept {
            METRICS
                .node_table_nodes
                .set(i64::try_from(table.len()).unwrap_or(i64::MAX));
        }
        OwnerLookup {
            control,
            settings: Mutex::new(settings),
            table: ArcSwapOption::new(kept.map(Arc::new)),
            newest: watch::Sender::new(None),
            refreshes: AtomicU64::new(0),
            empty_answers: AtomicU32::new(0),
            streams: Arc::default(),
            absent: Mutex::default(),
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

    /// The owners the route cache holds.
    pub fn cached_routes(&self) -> usize {
        self.routes.len()
    }

    /// What is held against the owners.
    pub fn peers(&self) -> &PeerHealth {
        &self.peers
    }

    /// Each new table, for the task that keeps it.
    pub fn tables(&self) -> watch::Receiver<Option<Arc<NodeTable>>> {
        self.newest.subscribe()
    }

    pub(crate) fn control(&self) -> &C {
        &self.control
    }

    /// The bounds in force.
    pub(crate) fn settings(&self) -> LookupSettings {
        *self.settings.lock()
    }

    /// Takes the periods of `settings`, and reads the node table soon: a reload may have changed
    /// who answers too. The route cache keeps its size.
    pub fn set_periods(&self, settings: &LookupSettings) {
        {
            let mut held = self.settings.lock();
            held.refresh_period = settings.refresh_period;
            held.unknown_tag_refresh = settings.unknown_tag_refresh;
        }
        self.refresh_wanted.notify_one();
    }

    pub(crate) fn refreshes(&self) -> &AtomicU64 {
        &self.refreshes
    }

    pub(crate) fn empty_answers(&self) -> &AtomicU32 {
        &self.empty_answers
    }

    /// The open tunnels, by the owner they lead to.
    pub fn streams(&self) -> &Arc<OwnerStreams> {
        &self.streams
    }

    pub(crate) fn absent(&self) -> &Mutex<AHashMap<Arc<str>, Instant>> {
        &self.absent
    }

    pub(crate) fn refresh_wanted(&self) -> &Notify {
        &self.refresh_wanted
    }

    pub(crate) fn store_table(&self, table: &Arc<NodeTable>) {
        self.table.store(Some(Arc::clone(table)));
        self.newest.send_replace(Some(Arc::clone(table)));
    }

    /// Drops the routes `gone` holds of.
    pub(crate) fn drop_routes(&self, gone: impl Fn(&CachedRoute) -> bool) {
        let dropped = self.routes.retain(|route| !gone(route));
        METRICS
            .routes_dropped_total
            .add(u64::try_from(dropped).unwrap_or(u64::MAX));
    }

    /// The next candidate for a request of `sandbox` that has passed `attempts`.
    pub async fn next(&self, sandbox: &SandboxId, attempts: &Attempts) -> Candidate {
        let cached = self
            .routes
            .get(sandbox)
            .filter(|route| !attempts.passed(&route.origin));
        let (origin, source) = if let Some(route) = cached {
            (route.origin, LookupSource::Cache)
        } else {
            let remembered = self.remembered(sandbox);
            if let Some(refused) = &remembered
                && refused.refusal == Refusal::Gone
            {
                return refused.answer();
            }
            match self.birth_node(sandbox, attempts) {
                Some(origin) => (origin, LookupSource::Tag),
                None => {
                    return match remembered {
                        Some(refused) => refused.answer(),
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
    fn remembered(&self, sandbox: &SandboxId) -> Option<Remembered> {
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
        Some(held)
    }

    /// What to do instead of using `known`, an owner with a `mark`; `None` to use it.
    async fn ask_first(
        &self,
        sandbox: &SandboxId,
        attempts: &Attempts,
        known: &Arc<str>,
        mark: PeerMark,
    ) -> Option<Candidate> {
        if let Some(refused) = self.remembered(sandbox) {
            return Some(refused.answer());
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
                Some(Candidate::Refuse {
                    refusal,
                    retry_after: memory,
                })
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
                    return Candidate::no_owner();
                }
                self.moved_to(sandbox, origin)
            }
            Resolution::Refused(refusal, memory) => {
                self.remember(sandbox, refusal, memory, attempts.unreachable.as_ref());
                Candidate::Refuse {
                    refusal,
                    retry_after: memory,
                }
            }
            Resolution::Unavailable => Candidate::no_owner(),
        }
    }

    fn moved_to(&self, sandbox: &SandboxId, origin: Arc<str>) -> Candidate {
        let route = CachedRoute {
            origin: Arc::clone(&origin),
            seen: self.refreshes.load(Ordering::Relaxed),
        };
        self.routes.insert(*sandbox, route);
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
            (Some(_), _) => return,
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
            .filter_map(|origin| {
                let tag = table.as_ref().and_then(|t| t.tag(origin));
                if tag.is_none() {
                    // The question can name nodes by their tags only, and is a hint.
                    tracing::debug!(sandbox = %sandbox, origin = %origin, "a passed node is not in the node table");
                }
                tag
            })
            .collect();
        not_here.sort();
        not_here.dedup();
        let sandbox = *sandbox;
        let control = Arc::clone(&self.control);
        let tags = not_here.clone();
        let request_id = attempts.request_id;
        let (resolution, asked_by) = self
            .flights
            .run((sandbox, not_here), move || async move {
                METRICS.lookups_total.with(LookupSource::Api).inc();
                let resolution = match control.owner(&sandbox, &tags, request_id).await {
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
                };
                (resolution, request_id)
            })
            .await;
        if asked_by != request_id
            && let (Some(asked_by), Some(request_id)) = (asked_by, request_id)
        {
            tracing::debug!(sandbox = %sandbox, request_id = %request_id, asked_by = %asked_by, "shared another request's owner resolution");
        }
        resolution
    }

    /// `origin` was passed for `sandbox`: its route cache entry goes.
    pub fn passed(&self, sandbox: &SandboxId, origin: &str) {
        self.routes
            .remove_if(sandbox, |route| *route.origin == *origin);
    }
}

#[cfg(test)]
#[path = "owners.test.rs"]
mod tests;
