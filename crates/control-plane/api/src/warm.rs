//! Warm stock in a cell's API servers: the key a profile's stock is built under, the warm
//! controller's routes (resolve a source to its key, build one sandbox of stock, list and kill
//! idle stock on the nodes that hold it), the counts a profile read answers, and the take-first
//! create path.
//!
//! A registered template's stock is keyed by the domain's warm key: a boot's by the template's
//! artifact, its start, the size, the guest network shape, the class and the limits' scope; a
//! restore's by the startup checkpoint a startup restore of the template takes under the stock's
//! guest network shape, that shape, the class and the scope. A bare name a cell's nodes configure
//! themselves keeps booted stock only, keyed as a standalone node keys its own stock,
//! `local:{name}:{vcpus}x{mem_mib}:{class}:{scope}`, with frozen stock under `…:frozen`: the
//! node builds and takes it under the key the cell names, and no node of another cell reads it.
//!
//! The take goes before quota and placement: on the live nodes that report ready stock of the
//! create's key (running first, then frozen), at most three asks within a quarter of the caller's
//! wait and 3 s. The placement step reserves one sandbox before each ask, so takes of one instant
//! ask for different ones, and hears what the node answered: one with none left is not asked again
//! before it reports, one that did not answer not for 2 s. A taken sandbox is answered
//! `served_from: warm`. A take
//! that took nothing goes on as an ordinary create under the same operation; one that went
//! unanswered asks no further node, and its create goes on under an operation of its own.
//!
//! The node's budget keeps back a quarter of the take's wait, at most 1 s, for the answer's way
//! back, so a node that spends its budget still answers while its caller listens. A take whose
//! answer never came (no answer, not a refusal) is looked for at its node by its operation's
//! disposition, at 250 ms, 1 s and the later of 3 s and its budget and 1 s, with at most 64
//! searches at once; a sandbox the node says it took is killed as a stray of the operation.
//!
//! What a node hands over passes the [fence](crate::fence): a sandbox that is not the caller's, or
//! not of that node, is left alone, and one that is of no use is killed. Either way the create
//! goes on under an operation of its own, and no other node is asked for the take's.
//!
//! A take seeds its own replacement at once, on a task of its own under an operation derived from
//! the take's, so a burst of creates is not left with what the warm controller builds a round or
//! two later. What the nodes last reported may not show a take or a refill of the last 5 s, so
//! this replica counts its own: a refill starts while the reported stock and the refills are
//! fewer than the profile's count and the takes. A refill that does not start, or fails, is the
//! controller's to build.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::delivered::Delivered;
use agentrun_cp_placement::engine::{Born, Placed, StockTake};
use agentrun_cp_placement::takes::{Reservation, TakeAnswer};
use agentrun_cp_placement::worker::Strays;
use agentrun_domain::{
    GuestNetworkShape, RegisteredPin, SandboxClass, SandboxLimits, Size, StartDigest,
};
use agentrun_domain::{WarmKey, WarmScope};
use agentrun_error::PublicCode;
use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::{AdmissionGeneration, NodeKey, StockKey, VirtRequirement, WarmKeyText};
use ahash::AHashMap;
use futures_util::{StreamExt as _, TryStreamExt as _};
use http::Method;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::wait::{application_of, boots, hook_time, take_wait};
use super::{CreateBoundary, Start, invalid};
use crate::answer::same_shape;
use crate::builds::Builds;
use crate::error::{ApiError, Result};
use crate::fence::{self, Asked};
use crate::metrics::NodeAnswerLabel;
use crate::nodes::NodeClient;
use crate::placement::Placer;
use crate::policy::{PolicyHolder, TenantCaller};
use crate::profiles::{ResolvedProfile, SourceText};
use crate::quota::QuotaGate;
use crate::registry::NodeView;
use crate::times::{CREATE_METRICS, CreateTimes, Refill, WarmTake};
use crate::transport::BoxFuture;

/// The nodes a take asks at most.
const TAKE_ASKS: usize = 3;
/// The asks of one node whose stock a probe holds, the first included.
const HELD_ASKS: usize = 3;

/// What a take keeps back of its wait for its answer's way back, at most.
const ANSWER_KEPT_MAX: Duration = Duration::from_secs(1);

/// A take's budget: what is left of its wait, less a quarter of it (at most 1 s) kept back for
/// the answer's way back, at least 1 ms.
fn budget(left: Duration) -> Duration {
    left.saturating_sub((left / 4).min(ANSWER_KEPT_MAX))
        .max(Duration::from_millis(1))
}

/// A take's budget in milliseconds, as the node reads it.
fn budget_ms(left: Duration) -> u64 {
    u64::try_from(budget(left).as_millis())
        .unwrap_or(u64::MAX)
        .max(1)
}

/// The searches for lost takes at once, at most: a search past them is not made.
const LOST_SEARCHES: usize = 64;
/// The searches for lost takes running now.
static SEARCHING: AtomicUsize = AtomicUsize::new(0);
/// How long one look for a lost take waits for its node.
const LOOK_WAIT: Duration = Duration::from_millis(500);

/// When a take whose answer never came is looked for, from its exchange's end: at 250 ms, 1 s,
/// and the later of 3 s and its budget and 1 s, as a node that took it commits within its budget.
fn lost_looks(budget: Duration) -> [Duration; 3] {
    [
        Duration::from_millis(250),
        Duration::from_secs(1),
        Duration::from_secs(3).max(budget.saturating_add(Duration::from_secs(1))),
    ]
}

/// How a take ended.
#[derive(Debug)]
pub(crate) enum TakeEnd {
    /// A node handed over a sandbox, of running or of frozen stock.
    Taken(Box<public::Sandbox>, WarmTake),
    /// No node took one, and why: nothing runs of the take.
    NotTaken(WarmTake),
    /// A node was sent the take and did not answer, or its answer cannot be used: it may hold a
    /// sandbox of the take's operation, which is looked for and killed.
    Unanswered,
    /// A node forbids the caller what it asks: so would every node, of the create too.
    Forbidden(ApiError),
}

/// What a create asks of a node that holds idle stock its profile keeps for it.
#[derive(Debug, Clone)]
pub(crate) struct TakePlan {
    /// The keys the stock is built under.
    keys: StockKeys,
    /// The take. Each sending says of which operation and key, at which node, and for how long.
    take: internal::NodeTakeRequest,
    /// Whether taking running stock runs the synchronous `after_restore` hook: it was restored
    /// from a startup checkpoint. Taking frozen stock always does, for the take restores it.
    restored: bool,
    /// The nodes it is not sent to: those that say they have no room for its volumes, and those
    /// of another kind than the tenant's policy asks for, whose stock is older than the policy.
    passed: Vec<NodeKey>,
    /// What that hook may add to a take.
    hook: Duration,
    /// Whether the take restarts the application.
    restart: bool,
}

impl TakePlan {
    /// The take that redeems an offer of running stock for the wait tickets of `operation`: the
    /// request that carries it names the node and the time left.
    pub(super) fn for_offers(&self, operation: OperationId) -> Option<StockTake> {
        let take = internal::NodeTakeRequest {
            request_id: agentrun_identity::Uuid::now_v7(),
            operation_id: operation.uuid(),
            key: self.keys.running.clone(),
            ..self.take.clone()
        };
        Some(StockTake {
            key: agentrun_scheduling::WarmKeyText::parse(&self.keys.running).ok()?,
            take: crate::store::encode("warm take", &take).ok()?,
        })
    }
}

/// What a node answered to a take sent to it.
enum Handed {
    /// A sandbox of the caller's and of the node's, which is killed there unless it is accepted,
    /// and its record.
    Taken(Delivered, Box<internal::NodeSandboxRecord>),
    /// It has none to give.
    NoneTaken(
        internal::NodeTakeOutcome,
        Option<Box<internal::InternalError>>,
    ),
    /// It handed over a sandbox that is not the caller's, or not its own.
    Foreign,
    /// It refused, or the take never reached it: it took nothing.
    Refused,
    /// It picked a sandbox of its stock and the take failed: the sandbox is gone with it.
    Lost,
    /// The take's time was over before it was sent: it took nothing.
    Late,
    /// It forbids the caller what the take asks.
    Forbidden(ApiError),
    /// No answer to a take that may have reached it.
    Unanswered,
}

/// What a search for a lost take found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LostTake {
    /// The node took this sandbox: it was killed as a stray of the operation.
    Killed(SandboxId),
    /// The take failed at the node and ended this sandbox of its stock.
    Ended(SandboxId),
    /// The node took nothing.
    NotTaken,
    /// No look found the take settled.
    Unsettled,
    /// Too many searches ran: none was made.
    NotSearched,
}

/// A search counted among those running, while it lives.
struct Searching;

impl Searching {
    fn begin() -> Option<Searching> {
        SEARCHING
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |running| {
                (running < LOST_SEARCHES).then_some(running + 1)
            })
            .ok()
            .map(|_| Searching)
    }
}

impl Drop for Searching {
    fn drop(&mut self) {
        SEARCHING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Looks for the take of `operation` at `node`, whose answer never came, at each of `looks` from
/// now: a sandbox its node says the take took is killed as a stray of the operation. A take not
/// found yet, still in flight, or a node that does not answer is looked for again at the next.
pub(crate) async fn settle_lost_take(
    nodes: &crate::nodes::NodeTable,
    client: &NodeClient,
    node: &crate::nodes::NodeEntry,
    tenant: TenantId,
    operation: OperationId,
    looks: [Duration; 3],
) -> LostTake {
    let Some(_searching) = Searching::begin() else {
        tracing::warn!(%operation, "a lost take is not looked for: too many searches run");
        return LostTake::NotSearched;
    };
    let started = tokio::time::Instant::now();
    let path = InternalPath::new("/internal/v1/operations")
        .segment(operation.uuid())
        .fixed("disposition");
    for at in looks {
        tokio::time::sleep_until(started + at).await;
        let answer = match client
            .verb::<internal::NodeOperationDisposition>(node, Method::GET, &path, None, LOOK_WAIT)
            .await
        {
            Ok(answer) => answer.body,
            Err(error) => {
                tracing::debug!(%operation, %error, "a lost take is not found yet");
                continue;
            }
        };
        if answer.disposition == internal::Disposition::Indeterminate {
            continue;
        }
        let ended = (answer.sandbox.as_ref())
            .is_some_and(|record| record.state == internal::NodeSandboxLifecycle::TerminalLocal);
        let Some(sandbox) = answer
            .sandbox
            .and_then(|record| own_stock(tenant, operation, node, &record.sandbox_id))
        else {
            return LostTake::NotTaken;
        };
        match answer.disposition {
            internal::Disposition::Applied => {}
            // A take that failed names the stock it lost.
            _ if ended => return LostTake::Ended(sandbox),
            _ => return LostTake::NotTaken,
        }
        let key = agentrun_scheduling::NodeKey::new(
            node.node_id.clone(),
            agentrun_identity::InstanceId::from_uuid(node.instance),
        );
        tracing::info!(%operation, %sandbox, "a take's answer never came; the sandbox it took is killed");
        let killed = crate::placement::StrayReaper::kill(
            nodes,
            client,
            &key,
            operation,
            sandbox,
            Duration::from_millis(200),
        )
        .await;
        return if killed.is_over() {
            LostTake::Killed(sandbox)
        } else {
            LostTake::Unsettled
        };
    }
    tracing::warn!(%operation, node = %node.node_id, "a lost take was not found settled; its sandbox is left to its TTL");
    LostTake::Unsettled
}

/// The sandbox `text` of the stock that `node` says the take of `operation` had, where it can be:
/// the tenant's, and the node's own.
fn own_stock(
    tenant: TenantId,
    operation: OperationId,
    node: &crate::nodes::NodeEntry,
    text: &str,
) -> Option<SandboxId> {
    let asked = Asked {
        tenant,
        operation,
        born: Born::Stock,
        node,
    };
    let own = SandboxId::parse(text)
        .map_err(|_| "sandbox_id")
        .and_then(|sandbox| fence::own(&asked, sandbox).map(|()| sandbox));
    own.inspect_err(|field| fence::refused(&asked, NodeAnswerLabel::Foreign, field, text))
        .ok()
}

/// Whether a node answered that a probe holds the stock: asked again at once, it may take it.
fn stock_held(answer: &internal::NodeTakeResponse) -> bool {
    answer.outcome == internal::NodeTakeOutcome::NoWarm
        && answer
            .error
            .as_ref()
            .is_some_and(|error| error.code == internal::InternalErrorCode::StockHeld)
}

/// How long a replica counts a take and the refill it started beside what the nodes reported.
const REFILL_WINDOW: Duration = Duration::from_secs(5);
/// The refills a replica builds at once, at most: a take past them seeds none.
const REFILLS_AT_ONCE: usize = 64;

/// The most nodes one list of stock asks at the same time.
const LISTS_AT_ONCE: usize = 16;

/// How long a list waits for one node.
const LIST_NODE: Duration = Duration::from_secs(2);

/// How long a list waits for all of them: the warm controller, which asks, waits 10 s.
const LIST_ALL: Duration = Duration::from_secs(8);

/// The most sandboxes one list names.
const LISTED_MAX: usize = 1_024;

/// The most kills of one request under way at the same time.
const KILLS_AT_ONCE: usize = 8;
/// The keys whose takes a replica remembers before it forgets those with none in the window.
const REFILL_KEYS: usize = 1_024;

/// This replica's takes of stock and the refills they started, by tenant and key.
#[derive(Debug)]
pub struct Refills {
    recent: Mutex<AHashMap<(TenantId, String), Recent>>,
    building: Arc<Semaphore>,
}

/// When the takes of one key and their refills began, in monotonic nanoseconds, oldest first.
#[derive(Debug, Default)]
struct Recent {
    takes: VecDeque<u64>,
    refills: VecDeque<u64>,
}

impl Recent {
    /// Forgets what began longer than the window before `now_ns`.
    fn forget(&mut self, now_ns: u64) {
        let window = u64::try_from(REFILL_WINDOW.as_nanos()).unwrap_or(u64::MAX);
        for began in [&mut self.takes, &mut self.refills] {
            while began
                .front()
                .is_some_and(|at| now_ns.saturating_sub(*at) >= window)
            {
                began.pop_front();
            }
        }
    }
}

impl Default for Refills {
    fn default() -> Self {
        Refills {
            recent: Mutex::default(),
            building: Arc::new(Semaphore::new(REFILLS_AT_ONCE)),
        }
    }
}

impl Refills {
    /// Counts a take of `key` at `now_ns` and answers the place of its refill, where the
    /// `reported` stock of the key and this replica's refills are fewer than the `wanted` stock
    /// and its takes.
    fn taken(
        &self,
        tenant: TenantId,
        key: &str,
        reported: u64,
        wanted: u64,
        now_ns: u64,
    ) -> std::result::Result<OwnedSemaphorePermit, Refill> {
        let mut recent = self.recent.lock();
        if recent.len() >= REFILL_KEYS {
            recent.retain(|_, of| {
                of.forget(now_ns);
                !of.takes.is_empty()
            });
        }
        let of = recent.entry((tenant, key.to_owned())).or_default();
        of.forget(now_ns);
        of.takes.push_back(now_ns);
        let stock = reported.saturating_add(of.refills.len() as u64);
        if stock >= wanted.saturating_add(of.takes.len() as u64) {
            return Err(Refill::AtCount);
        }
        let place = Arc::clone(&self.building)
            .try_acquire_owned()
            .map_err(|_| Refill::AtBound)?;
        of.refills.push_back(now_ns);
        Ok(place)
    }
}

/// The stock `profile` keeps under its running key, or under its frozen key.
fn wanted_stock(profile: &internal::StoreWarmProfile, frozen: bool) -> u64 {
    let count = u64::from(profile.count);
    let kept_frozen = u64::from(profile.frozen_count.unwrap_or(0)).min(count);
    if frozen {
        kept_frozen
    } else {
        count - kept_frozen
    }
}

/// What a create's warm stock reads: the replica's policy snapshot (the profiles), the node
/// client a take, a listing and a kill go through, and the replica's own takes and refills.
#[derive(Clone)]
pub struct WarmParts {
    /// The policy snapshot.
    pub policies: Arc<PolicyHolder>,
    /// The node client.
    pub client: Arc<NodeClient>,
    /// The takes this replica made and the refills they started.
    pub refills: Arc<Refills>,
    /// The builds the warm controller asked this replica for.
    pub builds: Arc<Builds>,
    /// Who kills a sandbox a take was given and nobody accepted.
    pub strays: Arc<dyn Strays>,
}

impl std::fmt::Debug for WarmParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmParts")
            .field("refills", &self.refills)
            .finish_non_exhaustive()
    }
}

/// How a create runs: an ordinary create, or a build of stock under the warm controller's
/// operation and key.
#[derive(Debug, Clone, Default)]
pub struct CreateMode {
    /// The operation; none mints a fresh one.
    pub operation: Option<OperationId>,
    /// The stock it builds.
    pub warm: Option<internal::NodeWarmSpec>,
    /// The profile the stock is built for: its key was computed from this profile's network, so
    /// the build runs under the same one, whatever the profile says by then.
    pub profile: Option<Arc<ResolvedProfile>>,
}

/// The keys a source's stock is built under: its running key and its frozen key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockKeys {
    /// Running stock.
    pub running: String,
    /// Frozen stock.
    pub frozen: String,
}

/// The counts a profile read answers, as the replica last heard the nodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StockCounts {
    /// Running stock ready to take.
    pub ready: u64,
    /// Running stock being built.
    pub creating: u64,
    /// Frozen stock ready to take.
    pub frozen_ready: u64,
    /// Frozen stock being built.
    pub frozen_creating: u64,
}

/// Sets the warm specification on a boot's start or on a registered template's startup restore;
/// any other start builds no stock.
pub fn set_warm(start: &mut internal::NodeStart, spec: internal::NodeWarmSpec) -> Result<()> {
    match start {
        internal::NodeStart::NodeBootConfigured(boot) => boot.warm = Some(spec),
        internal::NodeStart::NodeBootRegistered(boot) => boot.warm = Some(spec),
        internal::NodeStart::NodeRestoreStartupRegistered(restore) => restore.warm = Some(spec),
        _ => {
            return Err(invalid(
                "warm stock is built by a boot or a startup restore of a registered template",
            ));
        }
    }
    Ok(())
}

/// The scope of stock under `limits`: with the profile's network where it names one.
fn scope_of(
    limits: &internal::SandboxLimits,
    network: Option<&public::NetworkInput>,
) -> Result<WarmScope> {
    let public_limits: public::SandboxLimits = same_shape("limits", limits)?;
    let limits = SandboxLimits::try_from(&public_limits).map_err(|e| invalid(e.to_string()))?;
    match network {
        Some(network) => {
            let value = serde_json::to_value(network).map_err(|error| ApiError::Encode {
                what: "network",
                error,
                location: snafu::location!(),
            })?;
            WarmScope::of_network(&limits, &value).map_err(|e| invalid(e.to_string()))
        }
        None => Ok(WarmScope::of_limits(&limits)),
    }
}

fn class_of(class: &public::SandboxClass) -> Result<SandboxClass> {
    let text = serde_json::to_value(class)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    SandboxClass::parse(&text).map_err(|e| invalid(e.to_string()))
}

/// The guest network shape of stock run under `network`.
fn shape_of(network: &public::NetworkInput) -> Result<GuestNetworkShape> {
    let mode = serde_json::to_value(network.egress_mode)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let egress = agentrun_domain::parse_egress_mode(&mode).map_err(|e| invalid(e.to_string()))?;
    GuestNetworkShape::new(egress, network.adapter_profile_version)
        .map_err(|e| invalid(e.to_string()))
}

/// The keys of stock restored from `checkpoint` under `network`'s shape, at `class`, under
/// `limits` and the profile's network where it names one.
fn restore_keys(
    checkpoint: ArtifactId,
    class: &public::SandboxClass,
    limits: &internal::SandboxLimits,
    profile_network: Option<&public::NetworkInput>,
    network: &public::NetworkInput,
) -> Result<StockKeys> {
    let scope = scope_of(limits, profile_network)?;
    let class = class_of(class)?;
    let running = WarmKey::restore(checkpoint, shape_of(network)?, class, scope);
    let frozen = running.frozen().map_err(|e| invalid(e.to_string()))?;
    Ok(StockKeys {
        running: running.as_str().to_owned(),
        frozen: frozen.as_str().to_owned(),
    })
}

/// The keys of the stock a resolved `start` restores, where it restores a registered template's
/// startup checkpoint: keyed by the checkpoint the start names. None for any other start.
fn restored_keys(
    start: &internal::NodeStart,
    class: &public::SandboxClass,
    limits: &internal::SandboxLimits,
    profile_network: Option<&public::NetworkInput>,
    network: &public::NetworkInput,
) -> Result<Option<StockKeys>> {
    let internal::NodeStart::NodeRestoreStartupRegistered(restore) = start else {
        return Ok(None);
    };
    let Some(ready) = &restore.source.ready else {
        return Ok(None);
    };
    let checkpoint = ArtifactId::parse(&ready.artifact_id).map_err(|e| {
        ApiError::refused(
            PublicCode::Internal,
            format!("a startup checkpoint's artifact: {e}"),
        )
    })?;
    restore_keys(checkpoint, class, limits, profile_network, network).map(Some)
}

/// The keys of the stock a boot of `record` at `size` builds and takes, at `class`, under `limits`
/// and the profile's network where it names one.
fn boot_keys(
    record: &internal::StoreTemplateRecord,
    size: Size,
    class: &public::SandboxClass,
    limits: &internal::SandboxLimits,
    profile_network: Option<&public::NetworkInput>,
    network: &public::NetworkInput,
) -> Result<StockKeys> {
    let template = ArtifactId::parse(&record.artifact_id).map_err(|e| {
        ApiError::refused(PublicCode::Internal, format!("a template's artifact: {e}"))
    })?;
    let start = record
        .start
        .as_ref()
        .map(|start| {
            serde_json::to_value(start)
                .map_err(|error| ApiError::Encode {
                    what: "start",
                    error,
                    location: snafu::location!(),
                })
                .and_then(|value| StartDigest::of_start(&value).map_err(|e| invalid(e.to_string())))
        })
        .transpose()?;
    let running = WarmKey::boot(
        template,
        start,
        size,
        shape_of(network)?,
        class_of(class)?,
        scope_of(limits, profile_network)?,
    );
    let frozen = running.frozen().map_err(|e| invalid(e.to_string()))?;
    Ok(StockKeys {
        running: running.as_str().to_owned(),
        frozen: frozen.as_str().to_owned(),
    })
}

/// The registered template a profile names. A bare name has no stock: no version, no start and no
/// owner stand behind it, so nothing would tell stock of one node's template from another's.
fn profile_pin(source: &internal::WarmSource) -> Result<RegisteredPin> {
    let template = match source {
        internal::WarmSource::BootStart(boot) => &boot.template,
        internal::WarmSource::WarmRestoreStart(restore) => &restore.template,
    };
    RegisteredPin::parse(template).map_err(|e| {
        invalid(format!(
            "source.template: warm stock is of a registered template, owner/name or owner/name@N: {e}"
        ))
    })
}

fn no_profile() -> ApiError {
    ApiError::refused(
        PublicCode::LifecycleConflict,
        "no warm profile of the tenant has this source here",
    )
}

impl CreateBoundary {
    /// The policy of `tenant` that the held snapshot states, for a call no caller of the tenant
    /// makes. A tenant this replica holds no policy of is refused for now: which nodes may run
    /// its sandboxes is not guessed.
    pub(crate) fn tenant_policy(&self, tenant: TenantId) -> Result<Arc<internal::TenantPolicy>> {
        self.warm
            .as_ref()
            .and_then(|parts| parts.policies.get(tenant))
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::CapacityUnavailable,
                    "this replica holds no policy of the tenant yet, so it cannot tell which nodes may run its sandboxes",
                )
            })
    }

    /// The kind of node the policy of `tenant` asks for.
    pub(crate) fn tenant_virt(&self, tenant: TenantId) -> Result<VirtRequirement> {
        let policy = self.tenant_policy(tenant)?;
        Ok(crate::policy::virt_of(&policy))
    }

    /// The boundary reading `parts` for warm stock.
    pub fn with_warm(mut self, parts: WarmParts) -> Self {
        self.warm = Some(parts);
        self
    }

    /// Why warm stock does nothing for a create of `tenant` that no profile covers.
    pub(super) fn uncovered(&self, tenant: TenantId) -> WarmTake {
        let view = self.warm.as_ref().and_then(|warm| warm.policies.view());
        match view.is_some_and(|view| !view.warm().of_tenant(tenant).is_empty()) {
            true => WarmTake::Uncovered,
            false => WarmTake::NoProfile,
        }
    }

    /// The profile of `tenant` whose stock can serve the create: one that resolves to the same
    /// start, the one written as the create is before any other. None where the create refuses
    /// warm delivery, asks a resizable boot, restores a named snapshot, binds a mount no take
    /// carries, names a data disk or disk versions, or sets an environment that stock would
    /// show to less than a create of its own.
    pub(super) fn covering_profile(
        &self,
        tenant: TenantId,
        request: &public::CreateSandboxRequest,
        start: &Start,
    ) -> Option<Arc<ResolvedProfile>> {
        // Each field is named: a new one does not compile until somebody decides whether stock,
        // which was built without it, can serve a create that names it.
        let public::CreateSandboxRequest {
            source,
            delivery,
            mounts,
            // Stock has no disk that keeps versions, and none can be laid under a guest that
            // runs.
            data_disk,
            disk_versions,
            // Read by `environment_fits_stock`.
            env: _,
            restart_application: _,
            // The take carries them to the node, which applies them to the sandbox it hands out.
            lifecycle: _,
            class: _,
            limits: _,
            network: _,
            labels: _,
            timeout_secs: _,
            live_fs: _,
            toolkits: _,
            exports: _,
            diagnostics: _,
            memory_guard: _,
            idle_reclaim: _,
            source_policy: _,
        } = request;
        if delivery
            .as_ref()
            .and_then(|delivery| delivery.warm)
            .is_some_and(|warm| warm == public::delivery::Warm::Never)
            || data_disk.is_some()
            || disk_versions.is_some()
            || !stock_carries(mounts.as_deref())
            || !environment_fits_stock(request, &start.start)
        {
            return None;
        }
        if let public::CreateSource::BootSource(boot) = source
            && (boot.vcpus_resize.is_some() || boot.mem_resize.is_some())
        {
            return None;
        }
        let text = SourceText::of_create(&request.source)?;
        let version = start.template.as_ref()?.artifact_id.as_str();
        let view = self.warm.as_ref()?.policies.view()?;
        let mut covers = view.warm().of_tenant(tenant).iter().filter(|profile| {
            let (template, same_size) = match (&profile.profile.source, &request.source) {
                (internal::WarmSource::BootStart(kept), public::CreateSource::BootSource(boot)) => {
                    let record = profile.record.as_deref().or(start.template.as_deref());
                    let shape = (self.settings).boot_shape(record, kept.vcpus, kept.mem_mib);
                    let fixed = kept.vcpus_resize.is_none() && kept.mem_resize.is_none();
                    (
                        kept.template == boot.template,
                        fixed && shape.is_ok_and(|shape| shape == (start.vcpus, start.mem_mib)),
                    )
                }
                // A restore runs at the size of its checkpoint.
                (
                    internal::WarmSource::WarmRestoreStart(kept),
                    public::CreateSource::RestoreSource(restore),
                ) => (kept.template == restore.template, true),
                _ => (false, false),
            };
            // The same text names the same version, also one the snapshot has not heard of.
            let names = |record: &internal::StoreTemplateRecord| record.artifact_id == version;
            same_size && (template || profile.record.as_deref().is_some_and(names))
        });
        let first = covers.next()?;
        if first.text == text {
            return Some(Arc::clone(first));
        }
        Some(Arc::clone(
            covers.find(|profile| profile.text == text).unwrap_or(first),
        ))
    }

    /// The profile of `tenant` with the source `source`, as this replica holds it.
    fn profile_of(
        &self,
        tenant: TenantId,
        source: &internal::WarmSource,
    ) -> Option<Arc<ResolvedProfile>> {
        let view = self.warm.as_ref()?.policies.view()?;
        view.warm()
            .of_tenant(tenant)
            .iter()
            .find(|profile| profile.profile.source == *source)
            .cloned()
    }

    /// How much stock the profiles of the caller's tenant may keep together: its quota, else as
    /// many sandboxes as it may run at once.
    pub fn stock_budget(&self, caller: &TenantCaller) -> u64 {
        if caller.policy.quota_mode == internal::QuotaMode::Approx {
            caller.policy.quota_limit
        } else {
            u64::from(self.placer.terms(caller.tenant).max_running_sandboxes)
        }
    }

    /// Refuses a warm profile no controller could ever build stock for: everything a build of its
    /// source checks, before the profile is stored. The template is read as the tenant reads it,
    /// and a restore profile may come before its checkpoint is built.
    pub async fn check_profile(
        &self,
        caller: &TenantCaller,
        request: &public::WarmProfileRequest,
    ) -> Result<()> {
        if request.count == 0 {
            return Err(invalid("count is at least 1"));
        }
        if request.frozen_count.unwrap_or(0) > request.count {
            return Err(invalid("frozen_count is at most count"));
        }
        let default = self.default_network();
        if let Some(network) = &request.network {
            super::check_network(network)?;
            if shape_of(network)? != shape_of(default)? {
                return Err(invalid(format!(
                    "network: stock runs under the deployment's guest network, {}",
                    shape_of(default)?
                )));
            }
            self.network(caller.tenant, &caller.policy, network).await?;
        }
        let source: internal::WarmSource = same_shape("warm source", &request.source)?;
        let pin = profile_pin(&source)?;
        let record = self.catalog.template(caller.tenant, &pin).await?;
        crate::guests::admit(
            crate::guests::profile_of(record.runtime.as_ref()),
            agentrun_artifact_format::GuestOperation::WarmStart,
        )?;
        if let internal::WarmSource::BootStart(boot) = &source {
            if boot.vcpus_resize.is_some() || boot.mem_resize.is_some() {
                return Err(invalid(
                    "source: a resizable sandbox is built for its own create, and stock serves none",
                ));
            }
            let (vcpus, mem_mib) =
                (self.settings).boot_shape(Some(&record), boot.vcpus, boot.mem_mib)?;
            let size = Size::new(vcpus, mem_mib).map_err(|e| invalid(format!("source: {e}")))?;
            super::check_plan(&caller.policy, size.vcpus(), size.mem_mib())?;
        }
        Ok(())
    }

    /// The keys of a profile's stock, for `caller` under the tenant's defaults. A restore's are
    /// those of the startup checkpoint a startup restore of its template takes now under the
    /// profile's network, else the default: `snapshot_not_ready` where none is ready,
    /// `snapshot_not_restorable` where no node restores one, and a refusal for a bare name or a
    /// version whose checkpoint carries its source's memory.
    pub async fn profile_keys(
        &self,
        caller: &TenantCaller,
        profile: &ResolvedProfile,
    ) -> Result<StockKeys> {
        let pin = profile_pin(&profile.profile.source)?;
        let class = self.class(&caller.policy, None)?;
        let own = profile.network()?;
        let network = own.unwrap_or(self.default_network());
        match &profile.profile.source {
            internal::WarmSource::BootStart(boot) => {
                let record = self.catalog.template(caller.tenant, &pin).await?;
                let (vcpus, mem_mib) =
                    (self.settings).boot_shape(Some(&record), boot.vcpus, boot.mem_mib)?;
                let size = Size::new(vcpus, mem_mib).map_err(|e| invalid(e.to_string()))?;
                let limits = self.limits(&class, size.vcpus(), None)?;
                boot_keys(&record, size, &class, &limits, own, network)
            }
            internal::WarmSource::WarmRestoreStart(_) => {
                let (checkpoint, vcpus) = self.stock_checkpoint(caller, &pin, network).await?;
                // A startup restore runs at its checkpoint's size, and its limits are of that
                // size.
                let limits = self.limits(&class, vcpus, None)?;
                restore_keys(checkpoint, &class, &limits, own, network)
            }
        }
    }

    /// The startup checkpoint a startup restore of `pin` by `caller` takes now under `network`'s
    /// guest network shape, and its vCPUs: the version and checkpoint a create's startup restore
    /// picks, where a node restores it. A version whose checkpoint carries its source's memory
    /// keeps no stock at all.
    async fn stock_checkpoint(
        &self,
        caller: &TenantCaller,
        pin: &RegisteredPin,
        network: &public::NetworkInput,
    ) -> Result<(ArtifactId, u32)> {
        let record = self.startup_version(caller.tenant, pin).await?;
        if super::carries_source_memory(&record) {
            return Err(super::unsupported(
                "a version whose checkpoint carries its source's memory keeps no warm stock",
            ));
        }
        let shape = super::guest_shape(network)?;
        // No create builds stock of a checkpoint that no node restores.
        let (startup, _) = self
            .live_startup(caller, &record, &shape)
            .map_err(|none| none.refusal(&record))?;
        let checkpoint = ArtifactId::parse(&startup.artifact_id).map_err(|e| {
            ApiError::refused(
                PublicCode::Internal,
                format!("a startup checkpoint's artifact: {e}"),
            )
        })?;
        Ok((checkpoint, startup.vcpus))
    }

    /// How much stock the nodes report of `caller`'s tenant that was restored from `startup`, for
    /// whichever of its profiles.
    pub(super) fn stock_restored_from(
        &self,
        caller: &TenantCaller,
        startup: &internal::TemplateStartup,
    ) -> u64 {
        let view = self.warm.as_ref().and_then(|warm| warm.policies.view());
        let (Some(view), Ok(checkpoint)) = (view, ArtifactId::parse(&startup.artifact_id)) else {
            return 0;
        };
        let keys = |profile: &ResolvedProfile| {
            let class = self.class(&caller.policy, None)?;
            let limits = self.limits(&class, startup.vcpus, None)?;
            let own = profile.network()?;
            let network = own.unwrap_or(self.default_network());
            restore_keys(checkpoint, &class, &limits, own, network)
        };
        let profiles = view.warm().of_tenant(caller.tenant).iter();
        profiles
            .filter(|profile| {
                let source = &profile.profile.source;
                matches!(source, internal::WarmSource::WarmRestoreStart(_))
            })
            .filter_map(|profile| keys(profile).ok())
            .flat_map(|keys| [keys.running, keys.frozen])
            .map(|key| self.reported_stock(caller.tenant, &key))
            .fold(0, u64::saturating_add)
    }

    /// Refuses a build of restored stock whose start restores another checkpoint than its key
    /// names: the checkpoint a startup restore takes moves with the cell's nodes and the
    /// template's versions, so the one the build's start took is checked against its key.
    pub(super) fn check_restored_stock(
        &self,
        start: &internal::NodeStart,
        spec: &internal::NodeWarmSpec,
        class: &public::SandboxClass,
        limits: &internal::SandboxLimits,
        profile: Option<&ResolvedProfile>,
        network: &public::NetworkInput,
    ) -> Result<()> {
        if !matches!(start, internal::NodeStart::NodeRestoreStartupRegistered(_)) {
            return Ok(());
        }
        let own = profile.map(ResolvedProfile::network).transpose()?.flatten();
        match restored_keys(start, class, limits, own, network)? {
            Some(keys) if keys.running != spec.key && keys.frozen != spec.key => {
                Err(ApiError::refused(
                    PublicCode::LifecycleConflict,
                    "the key is not the one the profile's source resolves to now",
                ))
            }
            _ => Ok(()),
        }
    }

    /// The stock of a profile the live nodes last reported.
    pub async fn profile_counts(
        &self,
        caller: &TenantCaller,
        profile: &ResolvedProfile,
    ) -> StockCounts {
        let Ok(keys) = self.profile_keys(caller, profile).await else {
            return StockCounts::default();
        };
        let mut counts = StockCounts::default();
        if let Some(key) = stock_key(caller.tenant, &keys.running) {
            let held = self.placer.stock_count(&key);
            (counts.ready, counts.creating) = (held.ready, held.creating);
        }
        if let Some(key) = stock_key(caller.tenant, &keys.frozen) {
            let held = self.placer.stock_count(&key);
            (counts.frozen_ready, counts.frozen_creating) = (held.ready, held.creating);
        }
        counts
    }

    /// `warm-stock:resolve`: the key a profile's source builds its stock under now. A source no
    /// profile here has is refused: a key computed without the profile's network would name stock
    /// that profile does not keep. A restore whose template has no ready startup checkpoint under the profile's network resolves
    /// `snapshot_not_ready`, one no node restores `snapshot_not_restorable`; any other refusal
    /// leaves the template unavailable.
    pub async fn resolve_stock(
        &self,
        caller: &TenantCaller,
        source: &internal::WarmSource,
    ) -> Result<internal::WarmResolution> {
        let profile = self
            .profile_of(caller.tenant, source)
            .ok_or_else(no_profile)?;
        match self.profile_keys(caller, &profile).await {
            Ok(keys) => Ok(internal::WarmResolution {
                state: internal::WarmResolutionState::Ready,
                key: Some(keys.running),
                message: String::new(),
            }),
            Err(error) => Ok(internal::WarmResolution {
                state: match source {
                    internal::WarmSource::BootStart(_) => {
                        internal::WarmResolutionState::TemplateUnavailable
                    }
                    internal::WarmSource::WarmRestoreStart(_) => {
                        match error.public_code(agentrun_error::OperationKind::Other) {
                            PublicCode::SnapshotNotReady => {
                                internal::WarmResolutionState::SnapshotNotReady
                            }
                            PublicCode::SnapshotNotRestorable => {
                                internal::WarmResolutionState::SnapshotNotRestorable
                            }
                            _ => internal::WarmResolutionState::TemplateUnavailable,
                        }
                    }
                },
                key: None,
                message: error.public_message(agentrun_error::OperationKind::Other),
            }),
        }
    }

    /// `warm-stock:create`: one sandbox of stock under `key` (the running key or its frozen
    /// form), placed as a create of the profile's source under the warm controller's operation: a
    /// boot's, or a restore of its template's startup checkpoint. A repeat under the operation
    /// joins the build, or is given its end.
    pub async fn create_stock(
        self: &Arc<Self>,
        caller: &TenantCaller,
        operation: OperationId,
        source: &internal::WarmSource,
        key: &str,
    ) -> Result<SandboxId> {
        let Some(warm) = &self.warm else {
            return Err(no_profile());
        };
        let (this, caller) = (Arc::clone(self), caller.clone());
        let (source, key) = (source.clone(), key.to_owned());
        warm.builds
            .once(operation, async move {
                this.build_stock(&caller, operation, &source, &key).await
            })
            .await
    }

    async fn build_stock(
        self: &Arc<Self>,
        caller: &TenantCaller,
        operation: OperationId,
        source: &internal::WarmSource,
        key: &str,
    ) -> Result<SandboxId> {
        let profile = self
            .profile_of(caller.tenant, source)
            .ok_or_else(no_profile)?;
        let keys = self.profile_keys(caller, &profile).await?;
        let frozen = keys.frozen == key;
        if !frozen && keys.running != key {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                "the key is not the one the profile's source resolves to now",
            ));
        }
        let created_from = match source {
            internal::WarmSource::BootStart(start) => {
                public::CreateSource::BootSource(same_shape("boot", start)?)
            }
            internal::WarmSource::WarmRestoreStart(start) => {
                public::CreateSource::RestoreSource(public::RestoreSource::new(
                    public::restore_source::Kind::Restore,
                    public::RestoreFrom::StartupRestore(public::StartupRestore::new(
                        public::startup_restore::Kind::Startup,
                    )),
                    start.template.clone(),
                ))
            }
        };
        let request = public::CreateSandboxRequest::new(created_from);
        let network_open = profile.network()?.is_some();
        let created = self
            .create_as(
                caller,
                request,
                CreateMode {
                    operation: Some(operation),
                    warm: Some(internal::NodeWarmSpec {
                        key: key.to_owned(),
                        frozen: Some(frozen),
                        network_open: Some(network_open),
                    }),
                    profile: Some(profile),
                },
                &mut CreateTimes::of_a_build(),
            )
            .await?;
        match created {
            super::Created::Stock(sandbox) => Ok(sandbox),
            super::Created::Sandbox(sandbox) => SandboxId::parse(&sandbox.sandbox_id)
                .map_err(|e| ApiError::refused(PublicCode::Internal, e.to_string())),
        }
    }

    /// `warm-stock:list`: the idle stock of `key` on every live node that reports any, asked side
    /// by side. A list that misses any of it says so: a node answered in part, did not answer or
    /// is not known here, or there is more than one list names.
    pub async fn list_stock(
        &self,
        caller: &TenantCaller,
        key: &str,
    ) -> Result<internal::WarmStockList> {
        let client = self.warm_client()?;
        let view = self.nodes.view();
        let holders = stock_key(caller.tenant, key)
            .map(|key| self.placer.stock_nodes(&key))
            .unwrap_or_default();
        let body = crate::store::encode(
            "warm list",
            &internal::NodeWarmListRequest {
                tenant_id: caller.tenant.to_string(),
                key: key.to_owned(),
            },
        )?;
        let path = InternalPath::new("/internal/v1/warm:list");
        let until = tokio::time::Instant::now() + LIST_ALL;
        let mut answers = futures_util::stream::iter(holders)
            .map(|holder| {
                let (view, path, body) = (&view, &path, body.clone());
                async move {
                    let node = view.get(&holder.node_id)?;
                    let answer = client.verb::<internal::NodeWarmListResponse>(
                        node,
                        Method::POST,
                        path,
                        Some(body),
                        LIST_NODE,
                    );
                    let answer = tokio::time::timeout_at(until, answer).await.ok()?.ok()?;
                    Some((node.node_id.to_string(), answer.body))
                }
            })
            .buffer_unordered(LISTS_AT_ONCE);
        let mut sandboxes = Vec::new();
        let mut truncated = false;
        while let Some(answer) = answers.next().await {
            let Some((node, answer)) = answer else {
                truncated = true;
                continue;
            };
            truncated |= answer.truncated;
            // An ID is the node's word: another tenant's is no stock of this one's.
            let own = answer.sandboxes.into_iter().filter(|listed| {
                SandboxId::parse(&listed.sandbox_id)
                    .is_ok_and(|sandbox| sandbox.tenant() == caller.tenant)
            });
            sandboxes.extend(own.map(|listed| internal::WarmStockListed {
                sandbox_id: listed.sandbox_id,
                node: node.clone(),
                ready_age_secs: listed.ready_age_secs,
                held_for_offer: listed.held_for_offer,
            }));
        }
        truncated |= sandboxes.len() > LISTED_MAX;
        sandboxes.truncate(LISTED_MAX);
        Ok(internal::WarmStockList {
            sandboxes,
            truncated,
        })
    }

    /// `warm-stock:kill`: each named sandbox on the node its ID's tag names, only while it is
    /// unclaimed idle stock.
    pub async fn kill_stock(
        &self,
        caller: &TenantCaller,
        sandboxes: &[String],
    ) -> Result<internal::WarmStockKilled> {
        let client = self.warm_client()?;
        let view = self.nodes.view();
        let results = futures_util::stream::iter(sandboxes.to_vec())
            .map(|text| {
                let view = &view;
                async move {
                    Ok(internal::WarmStockKillResult {
                        outcome: self.kill_one(client, view, caller, &text).await?,
                        sandbox_id: text,
                    })
                }
            })
            // In the order of the request, whatever the order of the answers.
            .buffered(KILLS_AT_ONCE)
            .try_collect()
            .await?;
        Ok(internal::WarmStockKilled { results })
    }

    async fn kill_one(
        &self,
        client: &NodeClient,
        view: &NodeView,
        caller: &TenantCaller,
        text: &str,
    ) -> Result<internal::WarmStockKillOutcome> {
        let Some(sandbox) = SandboxId::parse(text)
            .ok()
            .filter(|sandbox| sandbox.tenant() == caller.tenant)
        else {
            return Ok(internal::WarmStockKillOutcome::NotFound);
        };
        let Some(node) = view.nodes().find(|node| node.tag == sandbox.tag()) else {
            return Ok(internal::WarmStockKillOutcome::Unavailable);
        };
        let body = crate::store::encode(
            "warm kill",
            &internal::NodeWarmKillRequest {
                tenant_id: caller.tenant.to_string(),
                sandbox_id: text.to_owned(),
            },
        )?;
        let answer = client
            .verb::<internal::NodeWarmKillResponse>(
                node,
                Method::POST,
                &InternalPath::new("/internal/v1/warm:kill"),
                Some(body),
                crate::nodes::FAST,
            )
            .await;
        let Ok(answer) = answer else {
            // It may still run, and holds its charge until the tenant's count is made again.
            return Ok(internal::WarmStockKillOutcome::Unavailable);
        };
        // A stock sandbox holds the charge of its build. One that was taken goes on holding it.
        if answer.body.outcome == internal::NodeWarmKillOutcome::Killed {
            self.quota.ended(sandbox, &caller.policy);
        }
        Ok(kill_outcome(answer.body.outcome))
    }

    fn warm_client(&self) -> Result<&Arc<NodeClient>> {
        self.warm
            .as_ref()
            .map(|parts| &parts.client)
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::UnsupportedCombination,
                    "this replica keeps no warm stock",
                )
            })
    }

    /// What the create asks of a holder of stock of `profile`, which covers it; none where no
    /// stock serves it. The keys are those of the start the create resolved, so stock of another
    /// version or another checkpoint is never asked for.
    #[allow(clippy::too_many_arguments)] // Each is one decision of the create.
    pub(super) fn take_plan(
        &self,
        caller: &TenantCaller,
        request: &public::CreateSandboxRequest,
        start: &Start,
        profile: &ResolvedProfile,
        network: &public::NetworkInput,
        workload: &internal::NodeWorkload,
        operation: OperationId,
    ) -> Option<TakePlan> {
        self.warm.as_ref()?;
        let class: public::SandboxClass = same_shape("class", &workload.class).ok()?;
        let own = profile.network().ok()?;
        let restored = !boots(&start.start);
        let keys = if restored {
            restored_keys(&start.start, &class, &workload.limits, own, network)
                .ok()
                .flatten()?
        } else {
            boot_keys(
                start.template.as_ref()?,
                Size::new(start.vcpus, start.mem_mib).ok()?,
                &class,
                &workload.limits,
                own,
                network,
            )
            .ok()?
        };
        let (toolkit_mounts, export_path) = super::toolkits_of(&start.start);
        let (mounts, live_fs) = super::live_mounts_of(&start.start);
        let take = internal::NodeTakeRequest {
            restart_application: request.restart_application,
            env: request.env.clone(),
            budget_ms: None,
            request_id: agentrun_telemetry::request_id_or_new().uuid(),
            expected_instance: None,
            operation_id: operation.uuid(),
            tenant_id: caller.tenant.to_string(),
            key: keys.running.clone(),
            resources: internal::ResourceRequest {
                vcpus: start.vcpus,
                mem_mib: start.mem_mib,
                disk_mib: start.disk_mib.max(1),
                scratch_mib: None,
            },
            effective_lifecycle: workload.effective_lifecycle.clone(),
            network: workload.network.clone(),
            labels: workload.labels.clone(),
            replica_period_secs: workload.replica_period_secs,
            diagnostics: workload.diagnostics.clone(),
            memory_guard: workload.memory_guard.clone(),
            idle_reclaim: workload.idle_reclaim.clone(),
            mounts,
            live_fs,
            toolkit_mounts,
            export_path,
        };
        let volumes = agentrun_scheduling::PlacementConstraints {
            mounts: start.needs.mounts.clone(),
            ..Default::default()
        };
        let virt = crate::policy::virt_of(&caller.policy);
        // The stock was built for the shape of the network alone. What the create's own network
        // asks of a node, as a DNS server over IPv6 does, its key does not say.
        let reached = crate::targets::named(&workload.network.required_capabilities);
        let any_node =
            volumes.mounts.is_empty() && virt == VirtRequirement::Any && reached.is_empty();
        let passed = match any_node {
            true => Vec::new(),
            false => (self.placer.node_facts().iter())
                .filter(|node| {
                    let of_kind = virt == VirtRequirement::Any
                        || node.traits.kind.is_some_and(|kind| virt.admits(kind));
                    let reaches = |need| node.traits.capabilities.contains(need);
                    !of_kind
                        || !reached.iter().all(reaches)
                        || node.mount_copies(&volumes, &[]) == 0
                })
                .map(|node| node.key.clone())
                .collect(),
        };
        Some(TakePlan {
            keys,
            take,
            passed,
            restored,
            hook: hook_time(application_of(&start.start)),
            restart: request.restart_application == Some(true),
        })
    }

    /// Asks the holders of the plan's stock for a sandbox, before the create is placed.
    pub(super) async fn take_first(
        self: &Arc<Self>,
        caller: &TenantCaller,
        profile: &ResolvedProfile,
        plan: &TakePlan,
        wait: Duration,
    ) -> TakeEnd {
        let Some(warm) = &self.warm else {
            return TakeEnd::NotTaken(WarmTake::NoProfile);
        };
        let client = Arc::clone(&warm.client);
        let keys = &plan.keys;
        let operation = OperationId::from_uuid(plan.take.operation_id);
        // Running stock first, then frozen stock, which has what is left of its own share of the
        // wait: the take restores it, and so runs the hook of a restore.
        let began = tokio::time::Instant::now();
        let share = |hook| began + take_wait(wait, hook, plan.restart);
        let hook = if plan.restored {
            plan.hook
        } else {
            Duration::ZERO
        };
        let mut tiers: Vec<Tier<'_>> = [
            (&keys.running, share(hook)),
            (&keys.frozen, share(plan.hook)),
        ]
        .into_iter()
        .filter_map(|(text, deadline)| Tier::of(caller.tenant, text, deadline, plan.passed.clone()))
        .collect();
        let view = self.nodes.view();
        let mut asks = 0;
        while asks < TAKE_ASKS {
            let reserved = tiers.iter_mut().find_map(|tier| {
                let reserved = self
                    .placer
                    .reserve_stock(&tier.key, operation, &tier.asked)?;
                Some((tier, reserved))
            });
            let Some((tier, reserved)) = reserved else {
                if asks > 0 {
                    break;
                }
                tracing::debug!(running = %keys.running, frozen = %keys.frozen,
                    "a take finds no ready stock of its keys");
                return TakeEnd::NotTaken(WarmTake::NoStock);
            };
            let holder = reserved.node().clone();
            tier.asked.push(holder.clone());
            // The stock of the key before the take, what is being built included.
            let reported = *tier
                .reported
                .get_or_insert_with(|| self.reported_stock(caller.tenant, tier.text));
            // A holder that left the node table is passed.
            let Some(node) = view
                .get(&holder.node_id)
                .filter(|node| node.instance == holder.incarnation.uuid())
                .cloned()
            else {
                self.placer.take_answered(reserved, TakeAnswer::NotSent);
                continue;
            };
            asks += 1;
            let ask = Ask {
                nodes: Arc::clone(&self.nodes),
                client: Arc::clone(&client),
                placer: Arc::clone(&self.placer),
                strays: Arc::clone(&warm.strays),
                quota: Arc::clone(&self.quota),
                policy: Arc::clone(&caller.policy),
                node: Arc::clone(&node),
                tenant: caller.tenant,
                operation,
                reserved,
                take: internal::NodeTakeRequest {
                    expected_instance: Some(internal::NodeInstanceKey {
                        node_id: node.node_id.to_string(),
                        instance_uid: node.instance,
                    }),
                    key: tier.text.to_owned(),
                    ..plan.take.clone()
                },
                deadline: tier.deadline,
            };
            let (taken, record) = match handed_over(ask).await {
                Handed::Taken(taken, record) => (taken, record),
                Handed::NoneTaken(outcome, error) => {
                    tracing::debug!(node = %node.node_id, ?outcome, ?error,
                        "a take's node took no stock");
                    // Any other answer to a restart may come after it ran: another node would
                    // spend the rest of the caller's time on the same failure.
                    if plan.restart && outcome != internal::NodeTakeOutcome::NoWarm {
                        return TakeEnd::NotTaken(WarmTake::RestartFailed);
                    }
                    continue;
                }
                Handed::Refused => {
                    tracing::debug!(node = %node.node_id, "a take's node refused it");
                    if plan.restart {
                        return TakeEnd::NotTaken(WarmTake::RestartFailed);
                    }
                    continue;
                }
                // The cause is often the request, which would cost the next node its stock too:
                // the create starts a sandbox of its own.
                Handed::Lost => {
                    return TakeEnd::NotTaken(match plan.restart {
                        true => WarmTake::RestartFailed,
                        false => WarmTake::Lost,
                    });
                }
                Handed::Late => return TakeEnd::NotTaken(WarmTake::Late),
                Handed::Forbidden(error) => return TakeEnd::Forbidden(error),
                // Asked of another node, or of this one's other stock, the take could end with
                // two sandboxes of one operation.
                Handed::Unanswered | Handed::Foreign => {
                    tracing::debug!(node = %node.node_id, "a take's node gave no answer to use");
                    return TakeEnd::Unanswered;
                }
            };
            let sandbox = taken.sandbox;
            let asked = Asked {
                tenant: caller.tenant,
                operation,
                born: Born::Stock,
                node: &node,
            };
            // Dropped before it is accepted, the sandbox is killed at its node.
            return match self.answered(caller, &asked, sandbox, &record, public::ServedFrom::Warm) {
                Ok(answer) => {
                    taken.accept();
                    self.seed_refill(caller, profile, keys, tier.text, reported, operation);
                    let took = match tier.text == keys.frozen {
                        true => WarmTake::Frozen,
                        false => WarmTake::Running,
                    };
                    TakeEnd::Taken(Box::new(answer), took)
                }
                Err(error)
                    if error.public_code(agentrun_error::OperationKind::Create)
                        == PublicCode::Forbidden =>
                {
                    TakeEnd::Forbidden(error.with_sandbox_ids(vec![sandbox]))
                }
                Err(_) => TakeEnd::Unanswered,
            };
        }
        TakeEnd::NotTaken(WarmTake::Refused)
    }

    /// The stock of `key` the nodes report, what is being built included.
    fn reported_stock(&self, tenant: TenantId, key: &str) -> u64 {
        stock_key(tenant, key).map_or(0, |key| {
            let held = self.placer.stock_count(&key);
            held.ready.saturating_add(held.creating)
        })
    }

    /// An offer of running stock served the create `operation`: its replacement is built where
    /// the profile is left short.
    pub(super) fn offer_taken(
        self: &Arc<Self>,
        caller: &TenantCaller,
        profile: &ResolvedProfile,
        plan: &TakePlan,
        operation: OperationId,
    ) {
        // No node reports a sandbox an offer holds.
        let reported = self
            .reported_stock(caller.tenant, &plan.keys.running)
            .saturating_add(1);
        self.seed_refill(
            caller,
            profile,
            &plan.keys,
            &plan.keys.running,
            reported,
            operation,
        );
    }

    /// Builds the replacement of the sandbox `operation` took of `key` on a task of its own,
    /// where the `reported` stock of the key and this replica's refills leave the profile short.
    fn seed_refill(
        self: &Arc<Self>,
        caller: &TenantCaller,
        profile: &ResolvedProfile,
        keys: &StockKeys,
        key: &str,
        reported: u64,
        operation: OperationId,
    ) {
        let Some(warm) = &self.warm else { return };
        let wanted = wanted_stock(&profile.profile, key == keys.frozen);
        let now_ns = self.clock.monotonic_ns();
        let place = match warm
            .refills
            .taken(caller.tenant, key, reported, wanted, now_ns)
        {
            Ok(place) => place,
            Err(why) => {
                CREATE_METRICS.warm_refills_total.with(why).inc();
                tracing::debug!(%operation, %key, reported, wanted, ?why, "a take seeds no refill");
                return;
            }
        };
        let refill = OperationId::warm_refill(operation, self.clock.unix_ms());
        tokio::spawn(Arc::clone(self).refill(
            caller.clone(),
            refill,
            profile.profile.source.clone(),
            key.to_owned(),
            place,
        ));
    }

    /// One refill, which keeps its `place` among those building until it ends. Boxed: a create
    /// that takes stock starts another create.
    fn refill(
        self: Arc<Self>,
        caller: TenantCaller,
        operation: OperationId,
        source: internal::WarmSource,
        key: String,
        place: OwnedSemaphorePermit,
    ) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let _place = place;
            match self.build_stock(&caller, operation, &source, &key).await {
                Ok(sandbox) => {
                    CREATE_METRICS.warm_refills_total.with(Refill::Built).inc();
                    tracing::debug!(%operation, %sandbox, "a take's stock is replaced");
                }
                Err(error) => {
                    CREATE_METRICS.warm_refills_total.with(Refill::Failed).inc();
                    tracing::info!(%operation, %key, %error,
                        "a take's stock is not replaced here: the warm controller builds it");
                }
            }
        })
    }
}

/// Whether a take serves the create's environment as a create without stock does. What runs in stock already
/// never sees it: that is the same after a restore, whose application runs on from its checkpoint, and it
/// matters to no template without a command. One that a boot would launch under the environment has to be
/// started again.
fn environment_fits_stock(
    request: &public::CreateSandboxRequest,
    start: &internal::NodeStart,
) -> bool {
    request.env.as_ref().is_none_or(|env| env.is_empty())
        || request.restart_application == Some(true)
        || !boots(start)
        || application_of(start).is_none_or(|application| application.argv.is_empty())
}

/// Whether a take of stock carries `mounts`: stock is built with no mount, and a device mount
/// joins a boot or a restore alone, so only providers' volumes, which the take carries for the
/// node to admit and mount.
pub fn stock_carries(mounts: Option<&[public::MountDeclaration]>) -> bool {
    mounts.is_none_or(|mounts| {
        mounts
            .iter()
            .all(|mount| mount.source.kind == public::MountSourceKind::Provider)
    })
}

/// The stock of one key a take may be served from.
struct Tier<'a> {
    text: &'a str,
    key: StockKey,
    /// The nodes asked for it, and those not worth asking.
    asked: Vec<NodeKey>,
    /// What the nodes reported of it when it was first reserved.
    reported: Option<u64>,
    /// When a take of it is over.
    deadline: tokio::time::Instant,
}

impl<'a> Tier<'a> {
    fn of(
        tenant: TenantId,
        text: &'a str,
        deadline: tokio::time::Instant,
        passed: Vec<NodeKey>,
    ) -> Option<Self> {
        Some(Tier {
            text,
            key: stock_key(tenant, text)?,
            asked: passed,
            reported: None,
            deadline,
        })
    }
}

/// The stock of `tenant` under the warm key `text`; none where it is no warm key.
fn stock_key(tenant: TenantId, text: &str) -> Option<StockKey> {
    Some((tenant, WarmKeyText::parse(text).ok()?))
}

/// One node asked for the sandbox a take reserved there.
struct Ask {
    nodes: Arc<crate::nodes::NodeTable>,
    client: Arc<NodeClient>,
    placer: Arc<dyn Placer>,
    strays: Arc<dyn Strays>,
    /// What the stock's build was charged to, under the tenant's policy.
    quota: Arc<QuotaGate>,
    policy: Arc<internal::TenantPolicy>,
    node: Arc<crate::nodes::NodeEntry>,
    tenant: TenantId,
    operation: OperationId,
    reserved: Reservation,
    /// The take; each sending says for how long.
    take: internal::NodeTakeRequest,
    deadline: tokio::time::Instant,
}

/// What a node's answer to a take says of its stock and of itself.
fn said(answer: &Result<crate::nodes::NodeAnswer<internal::NodeTakeResponse>>) -> TakeAnswer {
    match answer {
        Ok(answer) => match answer.body.outcome {
            internal::NodeTakeOutcome::Taken => TakeAnswer::Taken,
            // A probe holds what it has.
            internal::NodeTakeOutcome::NoWarm if stock_held(&answer.body) => TakeAnswer::Refused,
            internal::NodeTakeOutcome::NoWarm => TakeAnswer::NoneLeft,
            internal::NodeTakeOutcome::Rejected => TakeAnswer::Refused,
            internal::NodeTakeOutcome::Failed => {
                refused_for(answer.body.error.as_ref().map(|error| error.code))
            }
        },
        Err(error) if error.never_began() => TakeAnswer::NotSent,
        Err(error) if error.is_unreachable() => TakeAnswer::Unanswered,
        Err(error) => refused_for(error.peer_code()),
    }
}

/// What a take that a node refused or failed for `code` says of the node.
fn refused_for(code: Option<internal::InternalErrorCode>) -> TakeAnswer {
    match code {
        Some(internal::InternalErrorCode::NoWarm) => TakeAnswer::NoneLeft,
        Some(internal::InternalErrorCode::CapacityUnavailable) => TakeAnswer::Busy,
        Some(internal::InternalErrorCode::Internal) => TakeAnswer::Fault,
        _ => TakeAnswer::Refused,
    }
}

/// Sends a take to its node on a task of its own, so the take outlives its caller: a take is never
/// cancelled at its node, since from its exchange the sandbox is the caller's. Where the caller
/// left, before the answer came or before it read it, the sandbox the take took is killed.
/// Where no answer came (a transport error or a timeout, not a refusal), the take is looked for
/// at its node, and a sandbox it took is killed. The charge of stock that ended with the take goes
/// back before the caller hears of it, so what the create starts next finds the room.
async fn handed_over(ask: Ask) -> Handed {
    let (answer, received) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let Ask {
            nodes,
            client,
            placer,
            strays,
            quota,
            policy,
            node,
            tenant,
            operation,
            reserved,
            mut take,
            deadline,
        } = ask;
        let mut asks = 0;
        let (taken, budget) = loop {
            asks += 1;
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                placer.take_answered(reserved, TakeAnswer::NotSent);
                let _ = answer.send(Handed::Late);
                return;
            }
            take.budget_ms = Some(budget_ms(left));
            take.request_id = agentrun_identity::Uuid::now_v7();
            let body = match crate::store::encode("warm take", &take) {
                Ok(body) => body,
                Err(error) => {
                    tracing::warn!(?error, "a take cannot be sent");
                    placer.take_answered(reserved, TakeAnswer::NotSent);
                    let _ = answer.send(Handed::Refused);
                    return;
                }
            };
            let taken = client
                .verb::<internal::NodeTakeResponse>(
                    &node,
                    Method::POST,
                    &InternalPath::new("/internal/v1/warm:take"),
                    Some(body),
                    left,
                )
                .await;
            // A node whose stock a probe holds is asked again at once, within the take's wait.
            let again = asks < HELD_ASKS
                && !answer.is_closed()
                && tokio::time::Instant::now() < deadline
                && taken.as_ref().is_ok_and(|answer| stock_held(&answer.body));
            if !again {
                break (taken, budget(left));
            }
        };
        placer.take_answered(reserved, said(&taken));
        let taken = match taken {
            Ok(taken) => taken,
            Err(error) if error.is_unreachable() && !error.never_began() => {
                // The caller hears of no answer at once; the take is settled meanwhile.
                drop(answer);
                let found = settle_lost_take(
                    &nodes,
                    &client,
                    &node,
                    tenant,
                    operation,
                    lost_looks(budget),
                )
                .await;
                if let LostTake::Killed(sandbox) | LostTake::Ended(sandbox) = found {
                    quota.lost(sandbox, &policy);
                }
                return;
            }
            // A refusal, or a take that never left: the node took nothing.
            Err(error) => {
                let _ = answer.send(match error.peer_code() {
                    Some(internal::InternalErrorCode::Forbidden) => forbidden(),
                    _ => Handed::Refused,
                });
                return;
            }
        };
        if taken.body.outcome == internal::NodeTakeOutcome::Failed {
            let _ = answer.send(lost(&quota, &policy, &node, tenant, operation, &taken.body));
            return;
        }
        // What nobody receives is dropped, and killed as it is.
        drop(answer.send(handed(&strays, &node, tenant, operation, taken.body)));
    });
    received.await.unwrap_or(Handed::Unanswered)
}

fn forbidden() -> Handed {
    Handed::Forbidden(ApiError::refused(
        PublicCode::Forbidden,
        crate::error::generic_message(PublicCode::Forbidden),
    ))
}

/// What `node` lost with the take of `operation`, which failed there after it had picked its
/// stock: one that ended gives back the charge of its build. One whose end is not proven holds
/// the node's memory still, and keeps its charge.
fn lost(
    quota: &QuotaGate,
    policy: &internal::TenantPolicy,
    node: &crate::nodes::NodeEntry,
    tenant: TenantId,
    operation: OperationId,
    answer: &internal::NodeTakeResponse,
) -> Handed {
    let error = answer.error.as_ref();
    let code = error.map(|error| error.code);
    if let Some(stock) = &answer.stock
        && let Some(sandbox) = own_stock(tenant, operation, node, &stock.sandbox_id)
    {
        tracing::warn!(%operation, %sandbox, node = %node.node_id, ended = stock.ended, ?code,
            error = error.map(|error| error.message.as_str()), "a take failed and lost its stock");
        if stock.ended {
            quota.lost(sandbox, policy);
        }
    }
    match code {
        Some(internal::InternalErrorCode::Forbidden) => forbidden(),
        _ => Handed::Lost,
    }
}

/// What `node` handed over with its answer to the take of `operation`.
fn handed(
    strays: &Arc<dyn Strays>,
    node: &crate::nodes::NodeEntry,
    tenant: TenantId,
    operation: OperationId,
    answer: internal::NodeTakeResponse,
) -> Handed {
    let record = answer
        .sandbox
        .filter(|_| answer.outcome == internal::NodeTakeOutcome::Taken);
    let Some(record) = record else {
        return Handed::NoneTaken(answer.outcome, answer.error.map(Box::new));
    };
    let asked = Asked {
        tenant,
        operation,
        born: Born::Stock,
        node,
    };
    let sandbox = SandboxId::parse(&record.sandbox_id)
        .map_err(|_| "sandbox_id")
        .and_then(|sandbox| fence::own(&asked, sandbox).map(|()| sandbox));
    let sandbox = match sandbox {
        Ok(sandbox) => sandbox,
        Err(field) => {
            fence::refused(&asked, NodeAnswerLabel::Foreign, field, &record.sandbox_id);
            return Handed::Foreign;
        }
    };
    let placed = Placed {
        operation,
        node: NodeKey::new(
            node.node_id.clone(),
            agentrun_identity::InstanceId::from_uuid(node.instance),
        ),
        sandbox,
        record: Vec::new(),
        generation: AdmissionGeneration::FIRST,
        born: Born::Stock,
    };
    Handed::Taken(
        Delivered::new(placed, Some(Arc::clone(strays))),
        Box::new(record),
    )
}

fn kill_outcome(outcome: internal::NodeWarmKillOutcome) -> internal::WarmStockKillOutcome {
    let text = serde_json::to_value(outcome).unwrap_or_default();
    serde_json::from_value(text).unwrap_or(internal::WarmStockKillOutcome::Unavailable)
}

#[cfg(test)]
#[path = "warm.test.rs"]
mod tests;
