//! `CreateBoundary`: the synchronous create. A create takes no idempotency key: every create mints
//! a fresh operation (a UUIDv7 whose hint is the receipt time), and each attempt on a node derives
//! its sandbox ID from the operation and the target incarnation.
//!
//! The boundary validates the request against the tenant's policy, resolves defaults once (they
//! travel in the start), resolves the template and the network selection, computes the node budget
//! (`timeout` less the time spent less the return margin), and hands the placement step the
//! encoded start. A ready sandbox is published to the directory and answered `201` with its first
//! connect ticket, once the node's answer passed the [fence](crate::fence); a failed create names
//! every attempt it dispatched (`sandbox_ids`, from the placement step's attempt ledger), and an
//! attempt whose outcome is unknown makes it `create_outcome_ambiguous`. A tenant with an approximate quota acquires its charge before the
//! create is queued ([`QuotaGate`]).
//!
//! An ordinary create writes nothing to the control store.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::delivered::Delivered;
use agentrun_cp_placement::engine::{Born, CreateKind, PlaceRequest, Reason, Unplaceable};
use agentrun_cp_placement::nodes::NodeList;
use agentrun_domain::{Budget, ReturnMargin, TemplatePin};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::{
    DISK, FailureClass, MEMORY, NATIVE_NETWORK_SLOTS, PlacementConstraints, ResourceMeaning,
    ResourceVector, RestoreFormat, SANDBOX, TemplateDistance, UnixMs, Unplaced, VCPU,
    standard_catalog,
};

use crate::answer::same_shape;
use crate::auth::Auth;
use crate::catalog::Catalog;
use crate::clock::Clock;
use crate::config::{ClassLimits, ClassRate, class_rank};
use crate::convert;
use crate::error::{ApiError, Result};
use crate::fence::{self, Asked};
use crate::metrics::NodeAnswerLabel;
use crate::nodes::NodeTable;
use crate::owner::OwnerResolution;
use crate::placement::Placer;
use crate::policy::TenantCaller;
use crate::quota::{Charged, QuotaGate};
use crate::tickets::TicketIssue;

#[path = "warm.rs"]
pub mod warm;

/// The most mounts one create declares.
const MOUNTS_MAX: usize = 16;

/// The longest bound of a cached live mount's attributes, in seconds.
const CACHE_SECS_MAX: u32 = 3_600;

/// The longest hold before a pause a live filesystem may ask, in milliseconds.
const HOLD_BUDGET_MAX_MS: u32 = 600_000;

/// A create's cache bounds and hold budget. A bound (`cache_secs`, `cache_lookups`) names a cached
/// provider's mount alone, as the node caches it: a `read_only` one unless it says otherwise, an
/// `exclusive` one that asks, a `shared_write` one never. Each value is within its range.
fn check_cache_bounds(request: &public::CreateSandboxRequest) -> Result<()> {
    for (i, mount) in request.mounts.iter().flatten().enumerate() {
        if mount.cache_secs.is_none() && mount.cache_lookups.is_none() {
            continue;
        }
        let cached = mount.source.kind == public::MountSourceKind::Provider
            && match mount.source.access {
                Some(public::MountAccess::ReadOnly) => mount.cache.unwrap_or(true),
                Some(public::MountAccess::Exclusive) => mount.cache.unwrap_or(false),
                Some(public::MountAccess::SharedWrite) | None => false,
            };
        if !cached {
            return Err(invalid(format!(
                "mounts[{i}]: cache_secs and cache_lookups bound a cached provider's mount, and \
                 this mount is not cached"
            )));
        }
        if let Some(secs) = mount.cache_secs
            && !(1..=CACHE_SECS_MAX).contains(&secs)
        {
            return Err(invalid(format!(
                "mounts[{i}]: cache_secs is 1 to {CACHE_SECS_MAX}"
            )));
        }
    }
    if let Some(budget) = request.live_fs.as_ref().and_then(|l| l.hold_budget_ms)
        && !(1..=HOLD_BUDGET_MAX_MS).contains(&budget)
    {
        return Err(invalid(format!(
            "live_fs.hold_budget_ms is 1 to {HOLD_BUDGET_MAX_MS}"
        )));
    }
    Ok(())
}

/// Binds a create's live mounts to its start, and asks placement for a node with room for each
/// provider's mounts. A start that restores a startup checkpoint takes them as a boot does.
/// `live_fs` is named exactly when a mount is a provider's: a scratch disk or a filesystem
/// device alone names none, and only a provider's mounts constrain placement.
fn bind_mounts(start: &mut Start, request: &public::CreateSandboxRequest) -> Result<()> {
    let provider = request
        .mounts
        .iter()
        .flatten()
        .any(|mount| mount.source.kind == public::MountSourceKind::Provider);
    if provider != request.live_fs.is_some() {
        return Err(invalid(
            "a create with a provider's mount names live_fs, and one with none names none",
        ));
    }
    check_cache_bounds(request)?;
    let mounts: Option<Vec<internal::NodeMountDeclaration>> = request
        .mounts
        .as_ref()
        .filter(|m| !m.is_empty())
        .map(|m| same_shape("mounts", m))
        .transpose()?;
    let live_fs: Option<internal::NodeLiveFs> = request
        .live_fs
        .as_ref()
        .map(|l| same_shape("live filesystem", l))
        .transpose()?;
    if mounts.is_none() && live_fs.is_none() {
        return Ok(());
    }
    let mut demand: BTreeMap<String, u32> = BTreeMap::new();
    for mount in mounts.iter().flatten() {
        if let Some(provider) = &mount.source.provider {
            *demand.entry(provider.clone()).or_insert(0) += 1;
        }
    }
    start.constraints.mounts = demand
        .into_iter()
        .map(|(provider, count)| agentrun_scheduling::MountDemand { provider, count })
        .collect();
    match &mut start.start {
        internal::NodeStart::NodeBootConfigured(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
        internal::NodeStart::NodeBootRegistered(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
        internal::NodeStart::NodeRestoreStartupLocal(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
        internal::NodeStart::NodeRestoreSnapshotConfigured(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
        internal::NodeStart::NodeRestoreSnapshotRegistered(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
        internal::NodeStart::NodeRestoreStartupRegistered(s) => {
            s.mounts = mounts;
            s.live_fs = live_fs;
        }
    }
    Ok(())
}

/// The most toolkit mounts one create names.
pub const TOOLKIT_MOUNTS_MAX: usize = 8;

/// The toolkit mounts of `asked`, resolved in `catalog` among `tenant`'s toolkits: no toolkit
/// twice, mount *i* at index *i*.
pub fn toolkit_mounts(
    tenant: TenantId,
    asked: &[public::ToolkitMountRequest],
    catalog: Option<&internal::StoreToolkitCatalog>,
) -> Result<Vec<internal::NodeToolkitMount>> {
    if asked.len() > TOOLKIT_MOUNTS_MAX {
        return Err(invalid(format!(
            "a create mounts at most {TOOLKIT_MOUNTS_MAX} toolkits"
        )));
    }
    let mut mounts = Vec::with_capacity(asked.len());
    for (index, mount) in asked.iter().enumerate() {
        if asked[..index].iter().any(|m| m.toolkit == mount.toolkit) {
            return Err(invalid(format!(
                "the toolkit {} is mounted twice",
                mount.toolkit
            )));
        }
        let catalog = catalog.ok_or_else(|| {
            ApiError::refused(PublicCode::Internal, "no toolkit catalog was read")
        })?;
        let (stored, digest, size_bytes) =
            crate::resources::usable_toolkit(catalog, tenant, &mount.toolkit)?;
        mounts.push(internal::NodeToolkitMount {
            toolkit: mount.toolkit.clone(),
            digest: digest.to_owned(),
            size_bytes,
            // The copy the build stored: a node that did not build the image fetches it there.
            copy: stored.copy.clone(),
            path: mount.path.clone(),
            mode: match mount.mode {
                Some(mode) => same_shape("toolkit mount mode", &mode)?,
                None => internal::NodeToolkitMountMode::Ro,
            },
            index: u32::try_from(index).unwrap_or(u32::MAX),
        });
    }
    Ok(mounts)
}

/// The path check of a create's guest paths: its toolkit mounts, its export path and its live
/// mounts; none reserved, no two equal or nested.
fn check_start_paths(
    mounts: &[internal::NodeToolkitMount],
    request: &public::CreateSandboxRequest,
) -> Result<()> {
    let live: Vec<internal::NodeMountDeclaration> = request
        .mounts
        .as_ref()
        .map(|m| same_shape("mounts", m))
        .transpose()?
        .unwrap_or_default();
    let texts = mounts
        .iter()
        .map(|m| m.path.as_str())
        .chain(request.exports.as_deref())
        .chain(live.iter().map(|m| m.guest_path.as_str()));
    let mut paths = Vec::new();
    for text in texts {
        paths.push(
            agentrun_domain::GuestPath::parse(text)
                .map_err(|e| invalid(format!("the guest path {text:?}: {e}")))?,
        );
    }
    agentrun_domain::check_guest_paths(&paths).map_err(|e| invalid(e.to_string()))
}

/// The toolkit mounts and export path a start carries.
pub fn toolkits_of(
    start: &internal::NodeStart,
) -> (Option<Vec<internal::NodeToolkitMount>>, Option<String>) {
    match start {
        internal::NodeStart::NodeBootConfigured(s) => {
            (s.toolkit_mounts.clone(), s.export_path.clone())
        }
        internal::NodeStart::NodeBootRegistered(s) => {
            (s.toolkit_mounts.clone(), s.export_path.clone())
        }
        internal::NodeStart::NodeRestoreStartupLocal(s) => {
            (s.toolkit_mounts.clone(), s.export_path.clone())
        }
        internal::NodeStart::NodeRestoreStartupRegistered(s) => {
            (s.toolkit_mounts.clone(), s.export_path.clone())
        }
        internal::NodeStart::NodeRestoreSnapshotConfigured(_)
        | internal::NodeStart::NodeRestoreSnapshotRegistered(_) => (None, None),
    }
}

/// The mounts and their capture policy a boot or startup restore `start` carries, which a take of
/// stock carries for the node to admit and mount; a snapshot restore's start carries none.
pub fn live_mounts_of(
    start: &internal::NodeStart,
) -> (
    Option<Vec<internal::NodeMountDeclaration>>,
    Option<internal::NodeLiveFs>,
) {
    match start {
        internal::NodeStart::NodeBootConfigured(s) => (s.mounts.clone(), s.live_fs.clone()),
        internal::NodeStart::NodeBootRegistered(s) => (s.mounts.clone(), s.live_fs.clone()),
        internal::NodeStart::NodeRestoreStartupLocal(s) => (s.mounts.clone(), s.live_fs.clone()),
        internal::NodeStart::NodeRestoreStartupRegistered(s) => {
            (s.mounts.clone(), s.live_fs.clone())
        }
        internal::NodeStart::NodeRestoreSnapshotConfigured(_)
        | internal::NodeStart::NodeRestoreSnapshotRegistered(_) => (None, None),
    }
}

/// The largest encoded start a node takes.
pub const WORKLOAD_MAX_BYTES: usize = 64 << 10;

const MIB: u64 = 1 << 20;

/// What a create resolves its defaults from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSettings {
    /// The default and ceiling of a caller's wait.
    pub wait_ceiling_secs: u64,
    /// The time kept back from the node to answer in.
    pub margin: ReturnMargin,
    /// A boot's vCPUs when it names none.
    pub default_vcpus: u32,
    /// A boot's memory when it names none.
    pub default_mem_mib: u64,
    /// The disk of a node-configured template.
    pub default_disk_mib: u64,
    /// A create's TTL when it names none.
    pub default_ttl_secs: u64,
    /// The largest resizable vCPU count.
    pub resizable_vcpus_max: u32,
    /// Each class's limits per vCPU.
    pub classes: BTreeMap<String, ClassLimits>,
    /// How far a node's clock may be from this replica's: how long past its budget a create may
    /// still start at a node.
    pub clock_skew_allowance: Duration,
}

/// The rate of a resized sandbox, part by part, from what it has `now` and what its class gives
/// before and after.
fn resized_rate(
    now: Option<&internal::TokenRate>,
    was: Option<&internal::TokenRate>,
    will: Option<&internal::TokenRate>,
) -> Option<internal::TokenRate> {
    let part = |of: fn(&internal::TokenRate) -> Option<u64>| {
        let (now, will) = (now.and_then(of), will.and_then(of));
        match now {
            Some(own) if now != was.and_then(of) => Some(will.map_or(own, |will| own.min(will))),
            _ => will,
        }
    };
    let bytes = part(|rate| rate.bytes_per_sec);
    let operations = part(|rate| rate.operations_per_sec);
    (bytes.is_some() || operations.is_some()).then(|| internal::TokenRate {
        bytes_per_sec: bytes,
        operations_per_sec: operations,
        burst_secs: now.or(will).map_or(1, |rate| rate.burst_secs),
    })
}

/// The deployment's default network: native egress, adapter profile 1, `http_tls_sni`
/// inspection, an empty selection.
pub fn default_network() -> public::NetworkInput {
    public::NetworkInput {
        egress_mode: public::EgressMode::Native,
        adapter_profile_version: 1,
        inspection: public::NetworkInspectionProfile::HttpTlsSni,
        policy: public::NetworkPolicySelection {
            restrictions: Vec::new(),
            grants: None,
            inline: None,
        },
        dns: None,
    }
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message)
}

fn unsupported(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::UnsupportedCombination, message)
}

/// A start the boundary resolved: what the node runs, and what placement must know of it.
#[derive(Clone, Debug)]
struct Start {
    start: internal::NodeStart,
    vcpus: u32,
    mem_mib: u64,
    disk_mib: u64,
    served_from: public::ServedFrom,
    constraints: PlacementConstraints,
}

/// The synchronous create.
#[derive(Debug)]
pub struct CreateBoundary {
    settings: CreateSettings,
    placer: Arc<dyn Placer>,
    quota: Arc<QuotaGate>,
    catalog: Arc<Catalog>,
    nodes: Arc<NodeTable>,
    owner: Arc<OwnerResolution>,
    tickets: Arc<TicketIssue>,
    clock: Arc<dyn Clock>,
    meanings: BTreeMap<String, ResourceMeaning>,
    /// What a caller's credential is looked at against once more before its answer; none looks
    /// no more.
    auth: Option<Arc<Auth>>,
    /// The warm profiles and the node client a take reads and sends; none takes nothing.
    warm: Option<warm::WarmParts>,
}

impl CreateBoundary {
    /// A boundary over its parts.
    #[allow(clippy::too_many_arguments)] // One part each; the server composes them once.
    pub fn new(
        settings: CreateSettings,
        placer: Arc<dyn Placer>,
        quota: Arc<QuotaGate>,
        catalog: Arc<Catalog>,
        nodes: Arc<NodeTable>,
        owner: Arc<OwnerResolution>,
        tickets: Arc<TicketIssue>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self> {
        let meanings = standard_catalog()
            .and_then(|catalog| {
                catalog
                    .iter()
                    .map(|d| Ok((d.name.as_str().to_owned(), d.meaning()?)))
                    .collect::<agentrun_scheduling::Result<BTreeMap<_, _>>>()
            })
            .map_err(|error| ApiError::config(format!("the resource catalog: {error}")))?;
        Ok(CreateBoundary {
            settings,
            placer,
            quota,
            catalog,
            nodes,
            owner,
            tickets,
            clock,
            meanings,
            auth: None,
            warm: None,
        })
    }

    /// The boundary that looks at a caller's credential once more, in `auth`, before it answers a
    /// ticket: a revocation that came while the create ran holds.
    pub fn with_auth(mut self, auth: Arc<Auth>) -> Self {
        self.auth = Some(auth);
        self
    }

    /// The placement step.
    pub fn placer(&self) -> &Arc<dyn Placer> {
        &self.placer
    }

    /// Creates a sandbox for `caller` and answers its record once the guest is ready.
    pub async fn create(
        self: &Arc<Self>,
        caller: &TenantCaller,
        request: public::CreateSandboxRequest,
    ) -> Result<public::Sandbox> {
        match self
            .create_as(caller, request, warm::CreateMode::default())
            .await?
        {
            Created::Sandbox(sandbox) => Ok(*sandbox),
            Created::Stock(_) => Err(ApiError::refused(
                PublicCode::Internal,
                "a create that builds no stock answered stock",
            )),
        }
    }

    /// [`Self::create`] as `mode` says: an ordinary create (which takes stock first where it can),
    /// or a build of warm stock under its operation and key.
    async fn create_as(
        self: &Arc<Self>,
        caller: &TenantCaller,
        mut request: public::CreateSandboxRequest,
        mode: warm::CreateMode,
    ) -> Result<Created> {
        let received_ns = self.clock.monotonic_ns();
        let arrival_ms = self.clock.unix_ms();
        let timeout_secs = request
            .timeout_secs
            .unwrap_or(self.settings.wait_ceiling_secs);
        if timeout_secs == 0 || timeout_secs > self.settings.wait_ceiling_secs {
            return Err(invalid(format!(
                "timeout_secs is not 1 to {}",
                self.settings.wait_ceiling_secs
            )));
        }
        let timeout_ms = timeout_secs.saturating_mul(1_000);
        let policy = &caller.policy;
        self.refuse_unserved(&request)?;
        let covering = self.covering_profile(caller.tenant, &request);
        if request.network.is_none()
            && let Some(network) = covering.as_ref().and_then(|p| p.network.clone())
        {
            request.network = Some(same_shape("network", &network)?);
        }
        let mut start = self.start(caller, &request).await?;
        bind_mounts(&mut start, &request)?;
        self.bind_toolkits(caller.tenant, &mut start, &request)
            .await?;
        if let Some(spec) = &mode.warm {
            warm::set_warm(&mut start.start, spec.clone())?;
        }
        if start.vcpus > policy.sandbox_vcpus_max || start.mem_mib > policy.sandbox_mem_mib_max {
            return Err(invalid(format!(
                "a sandbox of the tenant has at most {} vCPUs and {} MiB",
                policy.sandbox_vcpus_max, policy.sandbox_mem_mib_max
            )));
        }
        let class = self.class(policy, request.class)?;
        let limits = self.limits(&class, start.vcpus, request.limits.as_ref())?;
        if let Some(spec) = &mode.warm {
            self.check_restored_stock(
                &start.start,
                spec,
                &class,
                &limits,
                covering.as_ref(),
                &request,
            )?;
        }
        let lifecycle = self.lifecycle(request.lifecycle.as_ref())?;
        let network = self
            .network(caller.tenant, policy, request.network.as_ref())
            .await?;
        let labels = request.labels.clone().unwrap_or_default();
        agentrun_domain::check_labels(labels.len()).map_err(|e| invalid(e.to_string()))?;
        if let Some(env) = &request.env {
            agentrun_domain::check_env(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                .map_err(|e| invalid(e.to_string()))?;
        }
        let mut remote_memory = policy.remote_memory.clone();
        if matches!(
            request.source_policy,
            Some(public::SourcePolicy::LocalOnlySourcePolicy(_))
        ) {
            remote_memory.clear();
        }
        let spent_ms = self.clock.monotonic_ns().saturating_sub(received_ns) / 1_000_000;
        let budget =
            Budget::for_create(timeout_ms, spent_ms, self.settings.margin).map_err(|_| {
                ApiError::refused(
                    PublicCode::CapacityUnavailable,
                    "no time is left to place the create",
                )
            })?;
        let workload = internal::NodeWorkload {
            restart_application: request.restart_application,
            tenant_id: caller.tenant.to_string(),
            start: start.start.clone(),
            budget_ms: budget.as_ms(),
            effective_lifecycle: lifecycle,
            network: network.input,
            labels,
            class: same_shape("class", &class)?,
            limits,
            diagnostics: request
                .diagnostics
                .as_ref()
                .map(|d| same_shape("diagnostics", d))
                .transpose()?,
            memory_guard: request
                .memory_guard
                .as_ref()
                .map(|m| same_shape("memory guard", m))
                .transpose()?,
            remote_memory,
            rootfs: policy.rootfs.clone(),
            archive_target: policy.archive_target,
            archive_after_secs: (policy.archive_after_secs > 0)
                .then_some(policy.archive_after_secs),
            replica_period_secs: policy.replica_period_secs,
            env: request.env.clone(),
        };
        let encoded = serde_json::to_value(&workload)
            .map_err(|error| ApiError::Encode {
                what: "start",
                error,
                location: snafu::location!(),
            })
            .and_then(|value| {
                agentrun_identity::canon(&value)
                    .map_err(|error| invalid(format!("the start does not encode: {error}")))
            })?;
        if encoded.len() > WORKLOAD_MAX_BYTES {
            return Err(invalid("the start is larger than 64 KiB"));
        }
        let mut constraints = start.constraints.clone();
        constraints.virt = crate::policy::virt_of(policy);
        let constraints = constraints
            .normalize()
            .map_err(|e| invalid(format!("the placement constraints: {e}")))?;
        let (resources, meanings) = self.resources(&start, network.native)?;
        let mut operation = mode.operation.unwrap_or_else(OperationId::new_create);
        let plan = match &covering {
            Some(profile) if mode.warm.is_none() => self
                .take_plan(caller, &request, &start, profile, &workload, operation)
                .await
                .map(|plan| (profile, plan)),
            _ => None,
        };
        if let Some((profile, plan)) = &plan {
            let left = Duration::from_millis(timeout_ms.saturating_sub(spent_ms));
            match self.take_first(caller, profile, plan, left).await {
                warm::TakeEnd::Taken(sandbox) => return Ok(Created::Sandbox(sandbox)),
                warm::TakeEnd::NotTaken => {}
                // Its node may hold a sandbox of the take, which is looked for by the take's
                // operation and killed: the create goes on under one of its own, so what it
                // starts on the same node is never taken for the take's.
                warm::TakeEnd::Unanswered => {
                    let take = std::mem::replace(&mut operation, OperationId::new_create());
                    tracing::info!(%take, %operation, "a take went unanswered; the create goes on under an operation of its own");
                }
                warm::TakeEnd::Forbidden(error) => return Err(error),
            }
        }
        let kind = match &mode.warm {
            Some(spec) => CreateKind::Build {
                key: agentrun_scheduling::WarmKeyText::parse(&spec.key)
                    .map_err(|error| invalid(format!("the warm key: {error}")))?,
            },
            // A create that waits by ticket is served by stock that becomes idle meanwhile.
            None => CreateKind::Create {
                stock: plan
                    .as_ref()
                    .and_then(|(_, plan)| plan.for_offers(operation)),
            },
        };
        let place = PlaceRequest {
            operation,
            tenant: caller.tenant,
            arrival: UnixMs(arrival_ms),
            not_after: UnixMs(
                budget
                    .not_after(arrival_ms.saturating_add(spent_ms))
                    .unix_ms(),
            ),
            request: resources,
            meanings,
            constraints,
            workload: encoded,
            kind,
        };
        let runs_for = place.not_after.0.saturating_sub(self.clock.unix_ms());
        let mut charge = Charged::new(
            Arc::clone(&self.quota),
            Arc::clone(&self.placer),
            operation,
            tokio::time::Instant::now()
                + Duration::from_millis(runs_for)
                + self.settings.clock_skew_allowance,
            self.quota.acquire(caller.tenant, &caller.policy, 1).await?,
        );
        let wait = Duration::from_millis(timeout_ms.saturating_sub(spent_ms));
        let why = match self.placer.place(place, wait).await {
            // Stock is not a public sandbox: its build answers the ID it built.
            Ok(placed) if mode.warm.is_some() => {
                let stock = self.stock_built(caller.tenant, placed)?;
                charge.keep();
                return Ok(Created::Stock(stock));
            }
            Ok(placed) if placed.born == Born::Stock => {
                // The build of the stock holds its quota.
                charge.give_back();
                let sandbox = self.ready(caller, placed, public::ServedFrom::Warm)?;
                if let Some((profile, plan)) = &plan {
                    self.offer_taken(caller, profile, plan, operation);
                }
                return Ok(Created::Sandbox(Box::new(sandbox)));
            }
            Ok(placed) => {
                let sandbox = self.ready(caller, placed, start.served_from)?;
                charge.keep();
                return Ok(Created::Sandbox(Box::new(sandbox)));
            }
            Err(why) => why,
        };
        let attempts = self.attempt_ids(caller.tenant, operation, &why);
        if why.leaves_no_sandbox() {
            charge.give_back();
        } else {
            charge.failed(&attempts);
        }
        tracing::info!(%operation, reason = ?why.reason, attempts = why.attempts.len(), "a create was not placed");
        Err(refusal(&why.reason).with_sandbox_ids(attempts))
    }

    /// The bounds of a create's mounts.
    fn refuse_unserved(&self, request: &public::CreateSandboxRequest) -> Result<()> {
        if request
            .mounts
            .as_ref()
            .is_some_and(|m| m.len() > MOUNTS_MAX)
        {
            return Err(invalid(format!(
                "a create declares at most {MOUNTS_MAX} mounts"
            )));
        }
        if request
            .toolkits
            .as_ref()
            .is_some_and(|t| t.len() > TOOLKIT_MOUNTS_MAX)
        {
            return Err(invalid(format!(
                "a create mounts at most {TOOLKIT_MOUNTS_MAX} toolkits"
            )));
        }
        Ok(())
    }

    /// Binds a create's toolkit mounts and export path to its start: each toolkit the caller's
    /// and ready, mount *i* at index *i*.
    async fn bind_toolkits(
        &self,
        tenant: TenantId,
        start: &mut Start,
        request: &public::CreateSandboxRequest,
    ) -> Result<()> {
        let asked = request.toolkits.as_deref().unwrap_or_default();
        if asked.is_empty() && request.exports.is_none() {
            return Ok(());
        }
        let catalog = if asked.is_empty() {
            None
        } else {
            Some(crate::resources::toolkit_catalog(self.catalog.store()).await?)
        };
        let mounts = toolkit_mounts(tenant, asked, catalog.as_ref())?;
        check_start_paths(&mounts, request)?;
        let mounts = (!mounts.is_empty()).then_some(mounts);
        let export_path = request.exports.clone();
        match &mut start.start {
            internal::NodeStart::NodeBootConfigured(s) => {
                s.toolkit_mounts = mounts;
                s.export_path = export_path;
            }
            internal::NodeStart::NodeBootRegistered(s) => {
                s.toolkit_mounts = mounts;
                s.export_path = export_path;
            }
            internal::NodeStart::NodeRestoreStartupLocal(s) => {
                s.toolkit_mounts = mounts;
                s.export_path = export_path;
            }
            internal::NodeStart::NodeRestoreStartupRegistered(s) => {
                s.toolkit_mounts = mounts;
                s.export_path = export_path;
            }
            internal::NodeStart::NodeRestoreSnapshotConfigured(_)
            | internal::NodeStart::NodeRestoreSnapshotRegistered(_) => {
                return Err(unsupported(
                    "a create from a snapshot takes the snapshot's toolkit mounts and export path",
                ));
            }
        }
        Ok(())
    }

    async fn start(
        &self,
        caller: &TenantCaller,
        request: &public::CreateSandboxRequest,
    ) -> Result<Start> {
        match &request.source {
            public::CreateSource::BootSource(boot) => self.boot(caller, boot).await,
            public::CreateSource::RestoreSource(restore) => {
                let pin = TemplatePin::parse(&restore.template)
                    .map_err(|e| invalid(format!("template: {e}")))?;
                match (&restore.from, pin) {
                    (public::RestoreFrom::StartupRestore(_), TemplatePin::Local(name)) => {
                        Ok(Start {
                            start: internal::NodeStart::NodeRestoreStartupLocal(
                                internal::NodeRestoreStartupLocal {
                                    kind: internal::node_restore_startup_local::Kind::RestoreStartupLocal,
                                    template_ref: name.as_str().to_owned(),
                                    application: None,
                                    warm: None,
                                    mounts: None,
                                    live_fs: None,
                                    toolkit_mounts: None,
                                    export_path: None,
                                },
                            ),
                            vcpus: self.settings.default_vcpus,
                            mem_mib: self.settings.default_mem_mib,
                            disk_mib: self.settings.default_disk_mib,
                            served_from: public::ServedFrom::Snapshot,
                            constraints: PlacementConstraints::default(),
                        })
                    }
                    (public::RestoreFrom::StartupRestore(_), registered) => {
                        let pin = registered
                            .registered()
                            .map_err(|e| invalid(format!("template: {e}")))?;
                        self.startup_start(caller, request, &pin).await
                    }
                    (public::RestoreFrom::SnapshotRestore(from), pin) => {
                        self.snapshot_start(caller, &from.snapshot, pin).await
                    }
                }
            }
        }
    }

    /// A create by restore of a ready snapshot the caller may read: the node that holds it
    /// restores it as it lies, any other fetches its publication. The size is the snapshot's.
    async fn snapshot_start(
        &self,
        caller: &TenantCaller,
        snapshot: &str,
        pin: TemplatePin,
    ) -> Result<Start> {
        let record: internal::InternalArtifactRecord = self
            .catalog
            .store()
            .find(
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(snapshot)
                    .query("reader", caller.tenant),
            )
            .await?
            .ok_or_else(|| {
                ApiError::refused(
                    PublicCode::NotFound,
                    "the snapshot is not the caller's to read",
                )
            })?;
        if record.kind != internal::ArtifactKind::Snapshot || record.recovery.is_some() {
            return Err(ApiError::refused(
                PublicCode::NotFound,
                "the snapshot is not the caller's to read",
            ));
        }
        let ready = convert::ready_descriptor(&record).ok_or_else(|| {
            ApiError::refused(PublicCode::SnapshotNotReady, "the snapshot is not ready")
        })?;
        let source = internal::AuthorizedArtifactDescriptor {
            kind: internal::AuthorizedArtifactKind::Ready,
            sealed: None,
            committed: None,
            ready: Some(ready),
            held: None,
        };
        let start = match pin {
            TemplatePin::Local(name) => internal::NodeStart::NodeRestoreSnapshotConfigured(
                internal::NodeRestoreSnapshotConfigured {
                    kind:
                        internal::node_restore_snapshot_configured::Kind::RestoreSnapshotConfigured,
                    template_ref: name.as_str().to_owned(),
                    application: None,
                    source,
                    mounts: None,
                    live_fs: None,
                },
            ),
            registered => {
                let pin = registered
                    .registered()
                    .map_err(|e| invalid(format!("template: {e}")))?;
                let template = self.catalog.template(caller.tenant, &pin).await?;
                internal::NodeStart::NodeRestoreSnapshotRegistered(
                    internal::NodeRestoreSnapshotRegistered {
                        kind: internal::node_restore_snapshot_registered::Kind::RestoreSnapshotRegistered,
                        registered: registered_ref(&template),
                        source,
                        application: template.start.clone(),
                        mounts: None,
                        live_fs: None,
                    },
                )
            }
        };
        Ok(Start {
            start,
            vcpus: record.vcpus.unwrap_or(self.settings.default_vcpus),
            mem_mib: record.mem_mib.unwrap_or(self.settings.default_mem_mib),
            disk_mib: record.disk_mib.unwrap_or(self.settings.default_disk_mib),
            served_from: public::ServedFrom::Snapshot,
            constraints: PlacementConstraints {
                cpu_template: record.cpu_template.clone(),
                ..PlacementConstraints::default()
            },
        })
    }

    /// A create by restore of a registered template's startup checkpoint: the version the pin
    /// resolves to, and of its ready checkpoints under the create's guest network shape the one
    /// whose node class the most nodes of the table restore, the newest among equals. The size
    /// is the checkpoint's; placement takes a node of its class.
    async fn startup_start(
        &self,
        caller: &TenantCaller,
        request: &public::CreateSandboxRequest,
        pin: &agentrun_domain::RegisteredPin,
    ) -> Result<Start> {
        let wanted = request.network.clone().unwrap_or_else(default_network);
        let shape = internal::GuestNetworkShape {
            egress_mode: same_shape("egress mode", &wanted.egress_mode)?,
            adapter_profile_version: wanted.adapter_profile_version,
        };
        let record = self.startup_version(caller.tenant, pin).await?;
        let view = self.nodes.view();
        let nodes: Vec<&crate::nodes::NodeEntry> = view.nodes().map(|n| &**n).collect();
        let (startup, ready) = pick_startup(&record, &shape, &nodes)?;
        let artifact = ArtifactId::parse(&record.artifact_id).map_err(|e| {
            ApiError::refused(PublicCode::Internal, format!("a template's artifact: {e}"))
        })?;
        let constraints = PlacementConstraints {
            registered_template: Some(artifact),
            origin: Some(record.origin.clone()),
            cpu_template: Some(startup.class.cpu_template.clone()),
            restore_format: Some(RestoreFormat {
                family: startup.class.restore_format.family.clone(),
                revision: startup.class.restore_format.revision,
            }),
            ..PlacementConstraints::default()
        };
        Ok(Start {
            start: internal::NodeStart::NodeRestoreStartupRegistered(
                internal::NodeRestoreStartupRegistered {
                    kind: internal::node_restore_startup_registered::Kind::RestoreStartupRegistered,
                    registered: registered_ref(&record),
                    source: internal::AuthorizedArtifactDescriptor {
                        kind: internal::AuthorizedArtifactKind::Ready,
                        sealed: None,
                        committed: None,
                        ready: Some(ready),
                        held: None,
                    },
                    warm: None,
                    application: record.start.clone(),
                    mounts: None,
                    live_fs: None,
                    toolkit_mounts: None,
                    export_path: None,
                },
            ),
            vcpus: startup.vcpus,
            mem_mib: startup.mem_mib,
            disk_mib: record.virtual_size.div_ceil(MIB).max(1),
            served_from: public::ServedFrom::Snapshot,
            constraints,
        })
    }

    /// The version a startup restore of `pin` takes: the version it names, else the highest
    /// version with a ready startup checkpoint `reader` may read. The latest version is read
    /// first, from the catalog; only where it has no ready checkpoint are the others listed.
    async fn startup_version(
        &self,
        reader: TenantId,
        pin: &agentrun_domain::RegisteredPin,
    ) -> Result<Arc<internal::StoreTemplateRecord>> {
        let not_ready = || {
            ApiError::refused(
                PublicCode::SnapshotNotReady,
                format!("no startup checkpoint of {pin} is ready"),
            )
        };
        let latest = self.catalog.template(reader, pin).await?;
        if has_ready_startup(&latest) {
            return Ok(latest);
        }
        let agentrun_domain::RegisteredPin::Latest(name) = pin else {
            return Err(not_ready());
        };
        let mut best: Option<internal::StoreTemplateRecord> = None;
        let mut after: Option<String> = None;
        for _ in 0..VERSION_PAGES_MAX {
            let mut path = InternalPath::new("/internal/v1/templates")
                .segment(name.tenant())
                .segment(name.name())
                .fixed("versions")
                .query("reader", reader)
                .query("limit", VERSION_PAGE);
            if let Some(after) = &after {
                path = path.query("after", after);
            }
            let page: internal::StoreTemplatePage = self
                .catalog
                .store()
                .find(&path)
                .await?
                .ok_or_else(not_ready)?;
            for version in page.templates {
                if version.version < latest.version
                    && has_ready_startup(&version)
                    && best.as_ref().is_none_or(|b| b.version < version.version)
                {
                    best = Some(version);
                }
            }
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        best.map(Arc::new).ok_or_else(not_ready)
    }

    async fn boot(&self, caller: &TenantCaller, boot: &public::BootSource) -> Result<Start> {
        let policy = &caller.policy;
        let pin =
            TemplatePin::parse(&boot.template).map_err(|e| invalid(format!("template: {e}")))?;
        let vcpus = boot.vcpus.unwrap_or(self.settings.default_vcpus);
        let mem_mib = boot.mem_mib.unwrap_or(self.settings.default_mem_mib);
        if vcpus == 0 || mem_mib == 0 {
            return Err(invalid("a sandbox has at least one vCPU and 1 MiB"));
        }
        let vcpus_max = match &boot.vcpus_resize {
            Some(resize) => {
                if resize.max_vcpus < vcpus || resize.max_vcpus > self.settings.resizable_vcpus_max
                {
                    return Err(invalid(format!(
                        "vcpus_resize.max_vcpus is not {vcpus} to {}",
                        self.settings.resizable_vcpus_max
                    )));
                }
                if resize.max_vcpus > policy.sandbox_vcpus_max {
                    return Err(invalid(format!(
                        "vcpus_resize.max_vcpus is above the tenant's {} vCPUs",
                        policy.sandbox_vcpus_max
                    )));
                }
                Some(resize.max_vcpus)
            }
            None => None,
        };
        let mem_resize: Option<internal::MemResize> = match &boot.mem_resize {
            Some(resize) => {
                if resize.max_mib < mem_mib {
                    return Err(invalid("mem_resize.max_mib is below mem_mib"));
                }
                if resize.max_mib > policy.sandbox_mem_mib_max {
                    return Err(invalid(format!(
                        "mem_resize.max_mib is above the tenant's {} MiB",
                        policy.sandbox_mem_mib_max
                    )));
                }
                Some(same_shape("memory resize", resize)?)
            }
            None => None,
        };
        match pin {
            TemplatePin::Local(name) => Ok(Start {
                start: internal::NodeStart::NodeBootConfigured(internal::NodeBootConfigured {
                    kind: internal::node_boot_configured::Kind::BootConfigured,
                    template_ref: name.as_str().to_owned(),
                    application: None,
                    mounts: None,
                    live_fs: None,
                    toolkit_mounts: None,
                    export_path: None,
                    warm: None,
                    vcpus_max,
                    mem_resize,
                }),
                vcpus,
                mem_mib,
                disk_mib: self.settings.default_disk_mib,
                served_from: public::ServedFrom::Template,
                constraints: PlacementConstraints::default(),
            }),
            registered => {
                let pin = registered
                    .registered()
                    .map_err(|e| invalid(format!("template: {e}")))?;
                let record = self.catalog.template(caller.tenant, &pin).await?;
                if carries_source_memory(&record) {
                    return Err(unsupported(
                        "a version whose checkpoint carries its source's memory does not boot",
                    ));
                }
                let artifact = ArtifactId::parse(&record.artifact_id).map_err(|e| {
                    ApiError::refused(PublicCode::Internal, format!("a template's artifact: {e}"))
                })?;
                let constraints = PlacementConstraints {
                    registered_template: Some(artifact),
                    origin: Some(record.origin.clone()),
                    ..PlacementConstraints::default()
                };
                Ok(Start {
                    start: internal::NodeStart::NodeBootRegistered(internal::NodeBootRegistered {
                        kind: internal::node_boot_registered::Kind::BootRegistered,
                        registered: registered_ref(&record),
                        application: record.start.clone(),
                        mounts: None,
                        live_fs: None,
                        toolkit_mounts: None,
                        export_path: None,
                        mount_placeholders: None,
                        warm: None,
                        vcpus_max,
                        mem_resize,
                    }),
                    vcpus,
                    mem_mib,
                    disk_mib: record.virtual_size.div_ceil(MIB).max(1),
                    served_from: public::ServedFrom::Template,
                    constraints,
                })
            }
        }
    }

    /// The build a startup checkpoint request of `template` asks, under `mutation`, staged as
    /// `artifact`: the version (named, else the latest) booted under its owner at the request's
    /// shape and class on one node that has room, chosen by [`pick_build_node`] from the table
    /// and the placement step's facts. A version holds checkpoints of at most
    /// [`STARTUP_CLASSES_MAX`] node classes: once it does, only a node of one of them builds.
    pub async fn startup_build(
        &self,
        caller: &TenantCaller,
        template: &agentrun_identity::TemplateName,
        request: &public::TemplateStartupRequest,
        mutation: internal::NodeMutationRequest,
        artifact: &ArtifactId,
    ) -> Result<StartupBuild> {
        let policy = &caller.policy;
        let pin = match request.version {
            Some(n) => {
                let n = u32::try_from(n).map_err(|_| invalid("version is above 2^32 - 1"))?;
                agentrun_domain::RegisteredPin::Version(
                    agentrun_identity::TemplateVersion::new(template.clone(), n)
                        .map_err(|e| invalid(format!("version: {e}")))?,
                )
            }
            None => agentrun_domain::RegisteredPin::Latest(template.clone()),
        };
        let record = self.catalog.template(caller.tenant, &pin).await?;
        if carries_source_memory(&record) {
            return Err(unsupported(
                "a version whose checkpoint carries its source's memory takes no other",
            ));
        }
        let vcpus = request.vcpus.unwrap_or(self.settings.default_vcpus);
        let mem_mib = request.mem_mib.unwrap_or(self.settings.default_mem_mib);
        if vcpus == 0 || mem_mib == 0 {
            return Err(invalid("a build has at least one vCPU and 1 MiB"));
        }
        if vcpus > policy.sandbox_vcpus_max || mem_mib > policy.sandbox_mem_mib_max {
            return Err(invalid(format!(
                "a sandbox of the tenant has at most {} vCPUs and {} MiB",
                policy.sandbox_vcpus_max, policy.sandbox_mem_mib_max
            )));
        }
        let class = self.class(policy, request.class)?;
        let limits = self.limits(&class, vcpus, None)?;
        let network = self.network(caller.tenant, policy, None).await?;
        let view = self.nodes.view();
        let nodes: Vec<&crate::nodes::NodeEntry> = view.nodes().map(|n| &**n).collect();
        let facts = self.placer.node_facts();
        let node = pick_build_node(&record, &nodes, &facts, mem_mib.saturating_mul(MIB))?.clone();
        let tenant = caller.tenant;
        let operation = OperationId::from_uuid(mutation.operation_id);
        let sandbox = SandboxId::create_attempt(
            tenant,
            operation,
            agentrun_identity::InstanceId::from_uuid(node.instance),
            node.tag,
        );
        let workload = internal::NodeWorkload {
            restart_application: None,
            tenant_id: tenant.to_string(),
            start: internal::NodeStart::NodeBootRegistered(internal::NodeBootRegistered {
                kind: internal::node_boot_registered::Kind::BootRegistered,
                registered: registered_ref(&record),
                application: record.start.clone(),
                mounts: None,
                live_fs: None,
                toolkit_mounts: None,
                export_path: None,
                mount_placeholders: None,
                warm: None,
                vcpus_max: None,
                mem_resize: None,
            }),
            budget_ms: self.settings.wait_ceiling_secs.saturating_mul(1_000),
            effective_lifecycle: self.lifecycle(None)?,
            network: network.input,
            labels: std::collections::HashMap::new(),
            class: same_shape("class", &class)?,
            limits,
            diagnostics: None,
            memory_guard: None,
            // The build's recorder restores over a memory device, as every start of the
            // checkpoint may: the tenant's backends, as a create carries them.
            remote_memory: policy.remote_memory.clone(),
            rootfs: policy.rootfs.clone(),
            archive_target: internal::ArchiveTarget::None,
            archive_after_secs: None,
            replica_period_secs: None,
            env: None,
        };
        Ok(StartupBuild {
            request: internal::NodeTemplatePrepareRequest {
                mutation,
                sandbox_id: sandbox.to_string(),
                workload,
                resources: internal::ResourceRequest {
                    vcpus,
                    mem_mib,
                    disk_mib: record.virtual_size.div_ceil(MIB).max(1),
                },
                artifact_id: artifact.to_string(),
                class: None,
                memory_compression: request
                    .memory_compression
                    .map(|c| same_shape("memory compression", &c))
                    .transpose()?,
                hydrate: request.hydrate,
            },
            node,
        })
    }

    fn class(
        &self,
        policy: &internal::TenantPolicy,
        requested: Option<public::SandboxClass>,
    ) -> Result<public::SandboxClass> {
        let class: public::SandboxClass = match requested {
            Some(class) => class,
            None => same_shape("class", &policy.default_class)?,
        };
        let rank = class_rank(same_shape("class", &class)?);
        if rank > class_rank(policy.max_class) {
            return Err(invalid("the class is above the tenant's highest class"));
        }
        Ok(class)
    }

    /// The limits of a sandbox of `class` that goes from `from` to `to` vCPUs with the limits
    /// `now`. A rate at the class's ceiling for `from` is the class's: it becomes the ceiling for
    /// `to`. A lower one is the sandbox's own: it stays, and never above the new ceiling.
    pub(crate) fn resized_limits(
        &self,
        class: &internal::SandboxClass,
        now: &internal::SandboxLimits,
        from: u32,
        to: u32,
    ) -> Result<internal::SandboxLimits> {
        let class: public::SandboxClass = same_shape("class", class)?;
        let was = self.limits(&class, from, None)?;
        let will = self.limits(&class, to, None)?;
        Ok(internal::SandboxLimits {
            disk: resized_rate(now.disk.as_ref(), was.disk.as_ref(), will.disk.as_ref()),
            egress: resized_rate(
                now.egress.as_ref(),
                was.egress.as_ref(),
                will.egress.as_ref(),
            ),
        })
    }

    fn limits(
        &self,
        class: &public::SandboxClass,
        vcpus: u32,
        requested: Option<&public::LimitsRequest>,
    ) -> Result<internal::SandboxLimits> {
        let class_name = serde_json::to_value(class)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let ceiling = self
            .settings
            .classes
            .get(&class_name)
            .cloned()
            .unwrap_or_default();
        let of = |part: ClassRate| {
            ceiling.for_vcpus(part, vcpus).ok_or_else(|| {
                ApiError::config(format!(
                    "classes.{class_name}.limits overflow at {vcpus} vCPUs"
                ))
            })
        };
        let disk_ceiling = (of(ClassRate::DiskBytes)?, of(ClassRate::DiskOperations)?);
        let egress_ceiling = (of(ClassRate::EgressBytes)?, of(ClassRate::EgressPackets)?);
        let rate = |what: &str,
                    asked: Option<&public::RateRequest>,
                    (bytes, ops): (Option<u64>, Option<u64>)|
         -> Result<Option<internal::TokenRate>> {
            let fits = |ask: Option<u64>, cap: Option<u64>| match (ask, cap) {
                (Some(a), Some(c)) => a <= c,
                _ => true,
            };
            let asked_bytes = asked.and_then(|a| a.bytes_per_sec);
            let asked_ops = asked.and_then(|a| a.operations_per_sec);
            if asked.is_some() && asked_bytes.is_none() && asked_ops.is_none() {
                return Err(invalid(format!(
                    "limits.{what} names neither bytes_per_sec nor operations_per_sec"
                )));
            }
            if !fits(asked_bytes, bytes) || !fits(asked_ops, ops) {
                return Err(invalid(format!(
                    "limits.{what} is above the class's ceiling for {vcpus} vCPUs"
                )));
            }
            let bytes = asked_bytes.or(bytes);
            let ops = asked_ops.or(ops);
            let held = |rate: Option<u64>| {
                rate.is_none_or(|rate| rate.checked_mul(u64::from(ceiling.burst_secs)).is_some())
            };
            if !held(bytes) || !held(ops) {
                return Err(invalid(format!(
                    "limits.{what} is too large for a burst of {} s",
                    ceiling.burst_secs
                )));
            }
            Ok(
                (bytes.is_some() || ops.is_some()).then_some(internal::TokenRate {
                    bytes_per_sec: bytes,
                    operations_per_sec: ops,
                    burst_secs: ceiling.burst_secs,
                }),
            )
        };
        Ok(internal::SandboxLimits {
            disk: rate(
                "disk",
                requested.and_then(|r| r.disk.as_ref()),
                disk_ceiling,
            )?,
            egress: rate(
                "egress",
                requested.and_then(|r| r.egress.as_ref()),
                egress_ceiling,
            )?,
        })
    }

    fn lifecycle(
        &self,
        requested: Option<&public::LifecycleRequest>,
    ) -> Result<internal::LifecyclePolicy> {
        let ttl = requested
            .and_then(|r| r.ttl_secs)
            .unwrap_or(self.settings.default_ttl_secs);
        agentrun_domain::TtlSecs::new(ttl).map_err(|e| invalid(e.to_string()))?;
        let on_expiry: internal::ExpiryAction = match requested.and_then(|r| r.on_expiry) {
            Some(action) => same_shape("expiry", &action)?,
            None => internal::ExpiryAction::Kill,
        };
        let expiry_pause_kind = requested
            .and_then(|r| r.expiry_pause_kind)
            .map(|k| same_shape("pause kind", &k))
            .transpose()?;
        if expiry_pause_kind.is_some() && on_expiry != internal::ExpiryAction::Pause {
            return Err(unsupported("expiry_pause_kind needs on_expiry pause"));
        }
        Ok(internal::LifecyclePolicy {
            ttl_secs: Some(ttl),
            on_expiry: Some(on_expiry),
            auto_resume: Some(requested.and_then(|r| r.auto_resume).unwrap_or(true)),
            expiry_pause_kind,
            idle_timeout_secs: requested.and_then(|r| r.idle_timeout_secs),
        })
    }

    /// The pin of one active version of `tenant`'s network policy.
    async fn pin(
        &self,
        tenant: TenantId,
        reference: &public::NetworkPolicyReference,
    ) -> Result<internal::NetworkPolicyPin> {
        let metadata = self
            .catalog
            .policy_version(tenant, &reference.policy_id, &reference.version)
            .await?;
        if metadata.state != internal::NetworkPolicyVersionState::Active {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                format!(
                    "the network policy {}@{} is not active",
                    reference.policy_id, reference.version
                ),
            ));
        }
        Ok(internal::NetworkPolicyPin {
            reference: internal::NetworkPolicyReference {
                policy_id: reference.policy_id.clone(),
                version: reference.version.clone(),
            },
            content_digest: metadata.content_digest.clone(),
        })
    }

    /// The tenant's ceiling, pinned; none where its policy names none.
    async fn ceiling(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
    ) -> Result<Option<internal::NetworkPolicyPin>> {
        match &policy.network_ceiling {
            Some(reference) => Ok(Some(
                self.pin(
                    tenant,
                    &public::NetworkPolicyReference {
                        policy_id: reference.policy_id.clone(),
                        version: reference.version.clone(),
                    },
                )
                .await?,
            )),
            None => Ok(None),
        }
    }

    /// The tenant's current network authority a node holds its runs to: the mandatory epoch
    /// (the tenant's credential epoch, which never moves backwards) and its ceiling, pinned.
    pub async fn network_authority(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
    ) -> Result<internal::NodeNetworkAuthority> {
        Ok(internal::NodeNetworkAuthority {
            mandatory_epoch: policy.auth_epoch,
            ceiling: self.ceiling(tenant, policy).await?,
        })
    }

    async fn network(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
        requested: Option<&public::NetworkInput>,
    ) -> Result<ResolvedNetwork> {
        let input = requested.cloned().unwrap_or_else(default_network);
        let (binding, inline) = self.selection(tenant, policy, &input.policy).await?;
        let native = input.egress_mode == public::EgressMode::Native;
        Ok(ResolvedNetwork {
            native,
            input: internal::NodeNetworkInput {
                egress_mode: same_shape("egress mode", &input.egress_mode)?,
                required_capabilities: Vec::new(),
                adapter_profile_version: input.adapter_profile_version,
                inspection: same_shape("inspection", &input.inspection)?,
                policy: binding,
                inline,
                dns: input
                    .dns
                    .as_ref()
                    .map(|dns| same_shape("dns", dns))
                    .transpose()?,
            },
        })
    }

    /// A policy selection resolved for a node: each named version pinned to its content, the
    /// tenant's mandatory epoch and ceiling, and the inline document with its digest.
    pub async fn selection(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
        selection: &public::NetworkPolicySelection,
    ) -> Result<(
        internal::NetworkPolicyBinding,
        Option<internal::NetworkPolicyDocument>,
    )> {
        let named = selection.restrictions.len() + selection.grants.as_ref().map_or(0, Vec::len);
        if named > 16 {
            return Err(invalid("a selection names at most 16 policy versions"));
        }
        let pin =
            async |reference: &public::NetworkPolicyReference| self.pin(tenant, reference).await;
        let mut restrictions = Vec::with_capacity(selection.restrictions.len());
        for reference in &selection.restrictions {
            restrictions.push(pin(reference).await?);
        }
        let grants = match &selection.grants {
            Some(grants) => {
                let mut pins = Vec::with_capacity(grants.len());
                for reference in grants {
                    pins.push(pin(reference).await?);
                }
                Some(pins)
            }
            None => None,
        };
        let ceiling = self.ceiling(tenant, policy).await?;
        let inline: Option<internal::NetworkPolicyDocument> = selection
            .inline
            .as_ref()
            .map(|document| same_shape("inline policy", document))
            .transpose()?;
        let inline_digest = match &selection.inline {
            Some(document) => {
                let bytes = serde_json::to_vec(document).map_err(|error| ApiError::Encode {
                    what: "inline policy",
                    error,
                    location: snafu::location!(),
                })?;
                let parsed = agentrun_network_policy::PolicyDocument::from_json(&bytes)
                    .map_err(|e| invalid(format!("network.policy.inline: {e}")))?;
                Some(parsed.digest().to_string())
            }
            None => None,
        };
        Ok((
            internal::NetworkPolicyBinding {
                mandatory_epoch: policy.auth_epoch,
                ceiling,
                restrictions,
                grants,
                inline_digest,
            },
            inline,
        ))
    }

    fn resources(
        &self,
        start: &Start,
        native: bool,
    ) -> Result<(ResourceVector, Vec<ResourceMeaning>)> {
        let mut entries: Vec<(&str, u64)> = vec![
            (SANDBOX, 1),
            (VCPU, u64::from(start.vcpus).saturating_mul(1_000)),
            (MEMORY, start.mem_mib.saturating_mul(MIB)),
            (DISK, start.disk_mib.saturating_mul(MIB)),
        ];
        if native {
            entries.push((NATIVE_NETWORK_SLOTS, 1));
        }
        let vector = ResourceVector::of(&entries)
            .map_err(|e| invalid(format!("the request's resources: {e}")))?;
        let meanings = entries
            .iter()
            .filter_map(|(name, _)| self.meanings.get(*name).cloned())
            .collect();
        Ok((vector, meanings))
    }

    /// The sandboxes the attempts of a failed create name. The engine knows them, but for a node
    /// it knows no tag of; a tag is its node's for good, so any incarnation in the table tells it.
    fn attempt_ids(
        &self,
        tenant: TenantId,
        operation: OperationId,
        why: &Unplaceable,
    ) -> Vec<SandboxId> {
        let view = self.nodes.view();
        let mut sandboxes = why.sandboxes.clone();
        for key in &why.unnamed {
            match view.get(&key.node_id) {
                Some(entry) => sandboxes.push(SandboxId::create_attempt(
                    tenant,
                    operation,
                    key.incarnation,
                    entry.tag,
                )),
                None => {
                    tracing::warn!(%operation, node = %key, "an attempt's sandbox is not named: nobody knows its node's tag");
                }
            }
        }
        sandboxes
    }

    /// The answer of a placed sandbox. The sandbox is the caller's once its whole answer is built:
    /// until then, whatever ends this ends the sandbox at its node, and the error names it.
    fn ready(
        &self,
        caller: &TenantCaller,
        placed: Delivered,
        served_from: public::ServedFrom,
    ) -> Result<public::Sandbox> {
        let sandbox = placed.sandbox;
        let view = self.nodes.view();
        let Some(node) = view.incarnation(
            placed.node.node_id.as_str(),
            &placed.node.incarnation.uuid(),
        ) else {
            tracing::warn!(node = %placed.node, operation = %placed.operation, %sandbox, "a create's node left the cell as it answered");
            let named = (sandbox.tenant() == caller.tenant).then_some(sandbox);
            return Err(unusable().with_sandbox_ids(named.into_iter().collect()));
        };
        let asked = Asked {
            tenant: caller.tenant,
            operation: placed.operation,
            born: placed.born,
            node,
        };
        if let Err(field) = fence::own(&asked, sandbox) {
            fence::refused(
                &asked,
                NodeAnswerLabel::Foreign,
                field,
                &sandbox.to_string(),
            );
            let named = (placed.born != Born::Stock).then(|| asked.derived());
            // Not this create's to end: a node must not have a sandbox killed by naming it.
            placed.accept();
            return Err(unusable().with_sandbox_ids(named.into_iter().collect()));
        }
        let answer = agentrun_internal_api::boundary::from_slice::<internal::NodeSandboxRecord>(
            &placed.record,
        )
        .map_err(|error| {
            tracing::warn!(%error, "a ready record does not decode");
            fence::refused(
                &asked,
                NodeAnswerLabel::Unfit,
                "record",
                &sandbox.to_string(),
            );
            unusable()
        })
        .and_then(|record| self.answered(caller, &asked, sandbox, &record, served_from));
        match answer {
            Ok(answer) => {
                placed.accept();
                Ok(answer)
            }
            Err(error) => Err(error.with_sandbox_ids(vec![sandbox])),
        }
    }

    /// The public answer of `sandbox`, which is `caller`'s own, from the record its node gave: the
    /// record is fit, the credential still holds, and the answer is complete before the directory
    /// hears of the sandbox.
    fn answered(
        &self,
        caller: &TenantCaller,
        asked: &Asked<'_>,
        sandbox: SandboxId,
        record: &internal::NodeSandboxRecord,
        served_from: public::ServedFrom,
    ) -> Result<public::Sandbox> {
        let unfit = |field| {
            fence::refused(asked, NodeAnswerLabel::Unfit, field, &sandbox.to_string());
            unusable()
        };
        fence::fit(asked, sandbox, record).map_err(unfit)?;
        if let Some(auth) = &self.auth {
            auth.tenant_of(caller.tenant, caller.epoch)?;
        }
        let mut answer =
            convert::record(record, Some(&asked.node.data_plane_address)).map_err(|error| {
                tracing::warn!(%error, "a node's record does not convert");
                unfit("record")
            })?;
        let ticket = self.tickets.first(caller.tenant, sandbox)?;
        answer.served_from = Some(served_from);
        answer.connect_ticket = Some(ticket.token);
        answer.ticket_expires_at = Some(ticket.expires_at_ms);
        self.owner.publish(asked.node, record);
        Ok(answer)
    }

    /// The sandbox of stock a build placed. Its record says nothing more here: a take may have
    /// had it already.
    fn stock_built(&self, tenant: TenantId, placed: Delivered) -> Result<SandboxId> {
        let view = self.nodes.view();
        if let Some(node) = view.incarnation(
            placed.node.node_id.as_str(),
            &placed.node.incarnation.uuid(),
        ) {
            let asked = Asked {
                tenant,
                operation: placed.operation,
                born: Born::Build,
                node,
            };
            if let Err(field) = fence::own(&asked, placed.sandbox) {
                let sandbox = placed.sandbox.to_string();
                fence::refused(&asked, NodeAnswerLabel::Foreign, field, &sandbox);
                return Err(unusable().with_sandbox_ids(vec![asked.derived()]));
            }
        }
        Ok(placed.sandbox)
    }
}

/// The answer to a create whose node answered what cannot be used: the sandbox may exist, and the
/// caller is told its ID.
fn unusable() -> ApiError {
    ApiError::refused(
        PublicCode::CreateOutcomeAmbiguous,
        "the node's answer to the create cannot be used, and its sandbox is being ended; delete the listed sandbox_ids or wait",
    )
}

/// What a create made: a sandbox the caller is answered, or a sandbox of warm stock, which no
/// tenant reads.
#[derive(Debug)]
enum Created {
    Sandbox(Box<public::Sandbox>),
    Stock(SandboxId),
}

struct ResolvedNetwork {
    native: bool,
    input: internal::NodeNetworkInput,
}

/// The most node classes one version holds startup checkpoints of.
pub const STARTUP_CLASSES_MAX: usize = 8;

/// A startup build a request asks: the node that builds, and what the worker sends it.
#[derive(Clone, Debug)]
pub struct StartupBuild {
    /// The node that builds.
    pub node: crate::nodes::NodeEntry,
    /// The build request.
    pub request: internal::NodeTemplatePrepareRequest,
}

/// The node class a node's checkpoints are of: its restore format and its current CPU template.
fn class_of(node: &crate::nodes::NodeEntry) -> Option<(&str, u64, &str)> {
    let (family, revision) = node.restore_format.as_ref()?;
    Some((family, *revision, node.cpu_templates.first()?))
}

/// The node of `nodes` a startup build of `record` runs on: one of a class the version may take
/// (one it holds, where it already holds [`STARTUP_CLASSES_MAX`]). Where the placement step
/// reads facts, one live placeable node that reads the version's origin and has `memory_bytes`
/// free: nearest the template's bytes (its holding of the registered template), then the most
/// free memory. Where it reads none, the node that sells the most memory among those that sell
/// `memory_bytes`.
pub fn pick_build_node<'a>(
    record: &internal::StoreTemplateRecord,
    nodes: &[&'a crate::nodes::NodeEntry],
    facts: &NodeList,
    memory_bytes: u64,
) -> Result<&'a crate::nodes::NodeEntry> {
    let mut distinct: Vec<(&str, u64, &str)> = record
        .startups
        .iter()
        .map(|s| {
            (
                s.class.restore_format.family.as_str(),
                s.class.restore_format.revision,
                s.class.cpu_template.as_str(),
            )
        })
        .collect();
    distinct.sort_unstable();
    distinct.dedup();
    let full = distinct.len() >= STARTUP_CLASSES_MAX;
    let classed: Vec<&'a crate::nodes::NodeEntry> = nodes
        .iter()
        .copied()
        .filter(|node| class_of(node).is_some_and(|c| !full || distinct.contains(&c)))
        .collect();
    if classed.is_empty() {
        return Err(if full {
            invalid(format!(
                "a version holds startup checkpoints of at most {STARTUP_CLASSES_MAX} node classes, and no node of this cell is of one of them"
            ))
        } else {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                "no node of this cell states a node class",
            )
        });
    }
    if !facts.is_empty() {
        return nearest_build_node(record, classed, facts, memory_bytes);
    }
    classed
        .into_iter()
        .filter(|node| node.memory_bytes >= memory_bytes)
        .max_by_key(|node| {
            (
                node.memory_bytes,
                std::cmp::Reverse(node.node_id.to_string()),
            )
        })
        .ok_or_else(|| {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                "no node of this cell has room for the build",
            )
        })
}

/// The node of `classed` nearest the bytes of `record`, then with the most free memory, among
/// those `facts` show live, placeable, reading the version's origin and with `memory_bytes` free.
fn nearest_build_node<'a>(
    record: &internal::StoreTemplateRecord,
    classed: Vec<&'a crate::nodes::NodeEntry>,
    facts: &NodeList,
    memory_bytes: u64,
) -> Result<&'a crate::nodes::NodeEntry> {
    // A node holds a registered template under its artifact ID's text.
    let key = ArtifactId::parse(&record.artifact_id)
        .map(|artifact| artifact.to_string())
        .unwrap_or_else(|_| record.artifact_id.clone());
    classed
        .into_iter()
        .filter_map(|node| {
            let fact = crate::targets::fact_of(facts, node)?;
            let free = fact.free.get(MEMORY);
            let usable = fact.placeable
                && free >= memory_bytes
                && fact.traits.origins.contains(&record.origin);
            let distance = fact
                .holdings
                .as_ref()
                .and_then(|holdings| holdings.get(key.as_str()))
                .map_or(TemplateDistance::NotHeld, |held| held.flags.distance());
            usable.then_some((node, distance, free))
        })
        .min_by_key(|(node, distance, free)| {
            (
                *distance,
                std::cmp::Reverse(*free),
                node.node_id.to_string(),
            )
        })
        .map(|(node, ..)| node)
        .ok_or_else(|| {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                "no live node of this cell that reads the template's origin has room for the build",
            )
        })
}

/// A page of versions a startup restore lists, and the most pages it reads.
const VERSION_PAGE: u32 = 100;
const VERSION_PAGES_MAX: usize = 64;

/// The ready descriptor of a startup checkpoint of `record`, where its artifact is ready.
fn ready_startup(
    record: &internal::StoreTemplateRecord,
    startup: &internal::TemplateStartup,
) -> Option<internal::ReadyArtifactDescriptor> {
    record
        .startup_artifacts
        .iter()
        .find(|a| a.artifact_id == startup.artifact_id)
        .and_then(convert::ready_descriptor)
}

/// Whether a startup checkpoint of `record` carries its source's memory: the version then takes
/// no other checkpoint, no boot and no warm stock.
pub fn carries_source_memory(record: &internal::StoreTemplateRecord) -> bool {
    record
        .startups
        .iter()
        .any(|s| s.producer == internal::TemplateStartupProducer::Source)
}

/// Whether `record` holds a ready startup checkpoint.
pub fn has_ready_startup(record: &internal::StoreTemplateRecord) -> bool {
    record
        .startups
        .iter()
        .any(|s| ready_startup(record, s).is_some())
}

/// Whether `node` restores a checkpoint of `class`: it presents the class's CPU template and
/// reads its restore format's family at the same or a newer revision.
pub fn restores_class(node: &crate::nodes::NodeEntry, class: &internal::NodeClass) -> bool {
    node.restore_format
        .as_ref()
        .is_some_and(|(family, revision)| {
            *family == class.restore_format.family && *revision >= class.restore_format.revision
        })
        && node.cpu_templates.contains(&class.cpu_template)
}

/// Of `record`'s ready startup checkpoints under `shape`, the one whose class the most of
/// `nodes` restore, the newest among equals; `snapshot_not_ready` where none is ready under the
/// shape, `snapshot_not_restorable` where no node restores any.
pub fn pick_startup(
    record: &internal::StoreTemplateRecord,
    shape: &internal::GuestNetworkShape,
    nodes: &[&crate::nodes::NodeEntry],
) -> Result<(internal::TemplateStartup, internal::ReadyArtifactDescriptor)> {
    let mut best: Option<(
        usize,
        i64,
        &internal::TemplateStartup,
        internal::ReadyArtifactDescriptor,
    )> = None;
    for startup in record.startups.iter().filter(|s| s.network == *shape) {
        let Some(ready) = ready_startup(record, startup) else {
            continue;
        };
        let count = nodes
            .iter()
            .filter(|node| restores_class(node, &startup.class))
            .count();
        if best
            .as_ref()
            .is_none_or(|(c, at, ..)| (count, startup.built_at) > (*c, *at))
        {
            best = Some((count, startup.built_at, startup, ready));
        }
    }
    match best {
        None => Err(ApiError::refused(
            PublicCode::SnapshotNotReady,
            format!(
                "no startup checkpoint of {}/{}@{} is ready under the create's network",
                record.owner, record.name, record.version
            ),
        )),
        Some((0, ..)) => Err(ApiError::refused(
            PublicCode::SnapshotNotRestorable,
            "no node of this cell restores a startup checkpoint of the version",
        )),
        Some((_, _, startup, ready)) => Ok((startup.clone(), ready)),
    }
}

/// The registered template reference a node starts from.
pub fn registered_ref(record: &internal::StoreTemplateRecord) -> internal::RegisteredTemplateRef {
    internal::RegisteredTemplateRef {
        runtime: record.runtime.clone(),
        artifact_id: record.artifact_id.clone(),
        manifest_digest: record.manifest_digest.clone(),
        origin: record.origin.clone(),
        backend: record.backend,
        startups: Vec::new(),
        level: record
            .distribution
            .unwrap_or(internal::DistributionLevel::Head),
        flat_disk: record.flat_disk,
        flat_memory: record.flat_memory,
        tools: record.tools.as_ref().map(|t| t.image.clone()),
        kernel: record.tools.as_ref().and_then(|t| t.kernel.clone()),
        durable_location: record.durable_location.clone(),
        copies: record.copies.clone(),
        lower_manifests: record.lower_manifests.clone(),
    }
}

/// The public refusal of a create the placement step did not place.
pub fn refusal(why: &Reason) -> ApiError {
    match why {
        Reason::QueueFull => ApiError::refused_when(
            PublicCode::CapacityUnavailable,
            Condition::TenantQueueFull,
            "the tenant's create queue is full",
        ),
        Reason::QuotaExceeded => ApiError::refused(
            PublicCode::QuotaExceeded,
            "the tenant is at its running limit",
        ),
        Reason::Unplaced(Unplaced::OutcomeAmbiguous)
        | Reason::Failed {
            class: FailureClass::Ambiguous,
            ..
        } => ApiError::refused(
            PublicCode::CreateOutcomeAmbiguous,
            "an attempt of the create is still unknown; delete the listed sandbox_ids or wait",
        ),
        Reason::Failed {
            class: FailureClass::GuestFault,
            ..
        } => ApiError::refused(
            PublicCode::SandboxNotReady,
            "the guest did not become ready",
        ),
        Reason::Unsupported => unsupported("no node of this cell can ever take the create"),
        Reason::Rejected { code, detail } if detail.is_empty() => {
            invalid(format!("the create was refused: {code}"))
        }
        Reason::Rejected { code, detail } => {
            invalid(format!("the create was refused: {code}: {detail}"))
        }
        other => ApiError::answer(other.public_answer(), describe(other)),
    }
}

fn describe(why: &Reason) -> String {
    match why {
        Reason::Unplaced(Unplaced::SnapshotNotReady) => "the checkpoint is not ready".to_owned(),
        Reason::Unplaced(Unplaced::HostFaults) => "the nodes tried failed the create".to_owned(),
        Reason::DeadlineExceeded => "no node took the create before its deadline".to_owned(),
        Reason::Cancelled => "the create was cancelled".to_owned(),
        _ => crate::error::generic_message(why.public_answer().code).to_owned(),
    }
}

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;
