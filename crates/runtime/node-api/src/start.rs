//! The engine's create of a start the wire names: the node control API's workload (a node-local
//! create, a placed create) and the public create of a standalone node.
//!
//! A start binds its live mounts and, on a node with native networking, its network beside the
//! create; a registered template or a published snapshot is resolved into what the engine
//! fetches first. A boot that names warm stock is a build of stock under its key. A start's
//! toolkit mounts and export path go to the engine, which checks them again and holds each image
//! before the admission.
//!
//! A standalone public create binds its live mounts, its network (on a node with native
//! networking; a standalone node holds no network policy, so a selection names an inline document
//! or nothing) and its rate limits, each rate's burst the node's default; a boot that does not
//! refuse warm delivery tries a take of the tenant's stock first.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_domain::{
    FlowLimits, IdleReclaimAsk, MemResize, SandboxClass, SandboxLimits, Size, TokenRate,
    VcpusResize,
};
use agentrun_error::{ErrorExt as _, InternalCode};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, TenantId, canon};
use agentrun_internal_api::models as internal;
use agentrun_mounts::{Declaration, LiveFsCapture};
use agentrun_node::policies::{BoundPolicy, PolicyCatalog, PolicyError, Revocation};
use agentrun_node::subsystems::LiveMounts;
use agentrun_node::{
    CreateRequest, LifecyclePolicy, NetworkBinding, PolicyReadSource, StartOptions, StartSource,
    StatedNetwork, StockBuild,
};
use agentrun_node_store::ExpiryAction;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{DomainSnafu, EncodeSnafu, IdentitySnafu, NodeApiError, Result};
use crate::record::same_shape;
use crate::server::Shared;

/// The semantic digest of a request body: its canonical JSON.
pub(crate) fn digest_of<T: serde::Serialize>(
    what: &'static str,
    body: &T,
) -> Result<SemanticDigest> {
    let value = serde_json::to_value(body).context(EncodeSnafu { what })?;
    let bytes = canon(&value).map_err(|error| NodeApiError::invalid(error.to_string()))?;
    Ok(SemanticDigest::of_bytes(&bytes))
}

/// The artifact an authorized descriptor names.
pub(crate) fn descriptor_artifact(
    descriptor: &internal::AuthorizedArtifactDescriptor,
) -> Result<ArtifactId> {
    let text = descriptor
        .held
        .as_ref()
        .map(|held| held.artifact_id.as_str())
        .or_else(|| {
            descriptor
                .ready
                .as_ref()
                .map(|ready| ready.artifact_id.as_str())
        })
        .or_else(|| {
            descriptor
                .committed
                .as_ref()
                .map(|committed| committed.artifact_id.as_str())
        })
        .or_else(|| {
            descriptor
                .sealed
                .as_ref()
                .map(|sealed| sealed.artifact_id.as_str())
        })
        .ok_or_else(|| NodeApiError::invalid("the artifact descriptor names no artifact"))?;
    ArtifactId::parse(text).context(IdentitySnafu { what: "artifact" })
}

fn refuse_some<T>(value: &Option<T>, what: &str) -> Result<()> {
    match value {
        Some(_) => Err(NodeApiError::unsupported(format!(
            "{what} is not offered by this node"
        ))),
        None => Ok(()),
    }
}

/// The recording of the guest's diagnostics a create turns on; a request that turns it off,
/// or names none, asks for nothing.
fn diagnostics_ask(
    enabled: bool,
    period_secs: Option<u32>,
    top_n: Option<u32>,
    watermark_percent: Option<u32>,
    include_cmdline: Option<bool>,
) -> Result<Option<agentrun_node::DiagnosticsAsk>> {
    if !enabled {
        return Ok(None);
    }
    if period_secs.is_some_and(|secs| !(1..=60).contains(&secs))
        || top_n.is_some_and(|n| !(1..=32).contains(&n))
        || watermark_percent.is_some_and(|percent| percent > 100)
    {
        return Err(NodeApiError::invalid(
            "diagnostics: a period of 1 to 60 s, a list of 1 to 32 and a watermark of at most 100",
        ));
    }
    Ok(Some(agentrun_node::DiagnosticsAsk {
        period_secs,
        top_n,
        watermark_percent,
        include_cmdline: include_cmdline == Some(true),
    }))
}

/// The recording a request's diagnostics turn on, checked; none asks for nothing.
pub(crate) fn diagnostics_of(
    asked: Option<&internal::SandboxDiagnosticsRequest>,
) -> Result<Option<agentrun_node::DiagnosticsAsk>> {
    match asked {
        Some(d) => diagnostics_ask(
            d.enabled,
            d.period_secs,
            d.top_n,
            d.watermark_percent,
            d.include_cmdline,
        ),
        None => Ok(None),
    }
}

/// When the guest gives back its idle caches, as a request asks it, checked; none is never.
pub(crate) fn idle_reclaim_of(
    asked: Option<&internal::SandboxIdleReclaimRequest>,
) -> Result<Option<IdleReclaimAsk>> {
    match asked {
        Some(ask) => {
            IdleReclaimAsk::checked(ask.after_secs, ask.min_growth_mib, ask.max_cpu_millicores)
                .context(DomainSnafu)
        }
        None => Ok(None),
    }
}

/// [`idle_reclaim_of`] of a public request.
fn public_idle_reclaim(
    asked: Option<&public::SandboxIdleReclaimRequest>,
) -> Result<Option<IdleReclaimAsk>> {
    match asked {
        Some(ask) => {
            IdleReclaimAsk::checked(ask.after_secs, ask.min_growth_mib, ask.max_cpu_millicores)
                .context(DomainSnafu)
        }
        None => Ok(None),
    }
}

/// Refuses labels past their bounds.
pub(crate) fn check_labels(labels: &std::collections::HashMap<String, String>) -> Result<()> {
    agentrun_domain::check_labels(labels.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .context(DomainSnafu)
}

/// A start's environment, checked against the environment's bounds.
fn environment_of(
    env: Option<&std::collections::HashMap<String, String>>,
) -> Result<BTreeMap<String, String>> {
    let environment: BTreeMap<String, String> = env
        .map(|env| env.clone().into_iter().collect())
        .unwrap_or_default();
    agentrun_node::check_environment(&environment)
        .map_err(|error| NodeApiError::invalid(error.to_string()))?;
    Ok(environment)
}

fn refuse_items<T>(value: &Option<Vec<T>>, what: &str) -> Result<()> {
    match value {
        Some(items) if !items.is_empty() => Err(NodeApiError::unsupported(format!(
            "{what} is not offered by this node"
        ))),
        _ => Ok(()),
    }
}

/// The toolkit mounts and export path a start names, as the engine takes them; the node checks
/// them again before anything is admitted.
pub(crate) fn toolkit_start(
    mounts: Option<&Vec<internal::NodeToolkitMount>>,
    export_path: Option<&String>,
) -> agentrun_node::ToolkitStart {
    agentrun_node::ToolkitStart {
        mounts: mounts
            .map(|mounts| {
                mounts
                    .iter()
                    .map(|mount| agentrun_node::ToolkitMount {
                        toolkit: mount.toolkit.clone(),
                        digest: mount.digest.clone(),
                        size_bytes: mount.size_bytes,
                        copy: mount.copy.clone(),
                        path: mount.path.clone(),
                        mode: match mount.mode {
                            internal::NodeToolkitMountMode::Rw => agentrun_node::ToolkitMode::Rw,
                            internal::NodeToolkitMountMode::Ro => agentrun_node::ToolkitMode::Ro,
                        },
                        index: mount.index,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        export_path: export_path.cloned(),
        exports: Vec::new(),
    }
}

/// [`toolkit_start`] with the exports a restored guest already holds: a restore elsewhere
/// serves the checkpoint's toolkit mounts and exports at their indexes.
pub(crate) fn restored_toolkits(
    mounts: Option<&Vec<internal::NodeToolkitMount>>,
    export_path: Option<&String>,
    exports: Option<&Vec<internal::NodeExport>>,
) -> agentrun_node::ToolkitStart {
    let mut start = toolkit_start(mounts, export_path);
    start.exports = exports
        .map(|exports| {
            exports
                .iter()
                .map(|export| agentrun_node::ExportEntry {
                    toolkit: export.toolkit.clone(),
                    name: export.name.clone(),
                    digest: export.digest.clone(),
                    size_bytes: export.size_bytes,
                    copy: export.copy.clone(),
                    index: export.index,
                })
                .collect()
        })
        .unwrap_or_default();
    start
}

/// The toolkit mounts, export path and exports of a row as its record states them:
/// [`restored_toolkits`] reads them back.
pub(crate) fn kept_toolkits(start: &agentrun_node::ToolkitStart) -> KeptToolkits {
    let mounts = start.mounts.iter().map(|mount| internal::NodeToolkitMount {
        toolkit: mount.toolkit.clone(),
        digest: mount.digest.clone(),
        size_bytes: mount.size_bytes,
        path: mount.path.clone(),
        mode: match mount.mode {
            agentrun_node::ToolkitMode::Rw => internal::NodeToolkitMountMode::Rw,
            agentrun_node::ToolkitMode::Ro => internal::NodeToolkitMountMode::Ro,
        },
        index: mount.index,
        copy: mount.copy.clone(),
    });
    KeptToolkits {
        mounts: some_of(mounts.collect()),
        export_path: start.export_path.clone(),
        exports: some_of(start.exports.iter().map(node_export).collect()),
    }
}

/// What a record states of its sandbox's toolkits.
#[derive(Debug, Default)]
pub(crate) struct KeptToolkits {
    /// The toolkit mounts.
    pub(crate) mounts: Option<Vec<internal::NodeToolkitMount>>,
    /// The guest path exports land under.
    pub(crate) export_path: Option<String>,
    /// The exports.
    pub(crate) exports: Option<Vec<internal::NodeExport>>,
}

fn some_of<T>(items: Vec<T>) -> Option<Vec<T>> {
    (!items.is_empty()).then_some(items)
}

/// An export as the wire names it.
fn node_export(export: &agentrun_node::ExportEntry) -> internal::NodeExport {
    internal::NodeExport {
        toolkit: export.toolkit.clone(),
        name: export.name.clone(),
        digest: export.digest.clone(),
        size_bytes: export.size_bytes,
        index: export.index,
        copy: export.copy.clone(),
    }
}

/// What a patch of the cell changes of a lifecycle.
pub(crate) fn lifecycle_patch(asked: &internal::LifecyclePolicy) -> agentrun_node::LifecyclePatch {
    let policy = lifecycle_policy(asked);
    agentrun_node::LifecyclePatch {
        ttl_secs: asked.ttl_secs,
        on_expiry: asked.on_expiry.map(|_| policy.on_expiry),
        expiry_pause_kind: policy.expiry_pause_kind,
        auto_resume: asked.auto_resume,
        idle_timeout_secs: asked.idle_timeout_secs,
    }
}

/// The lifecycle policy of the wire's effective lifecycle.
pub(crate) fn lifecycle_policy(policy: &internal::LifecyclePolicy) -> LifecyclePolicy {
    LifecyclePolicy {
        ttl_secs: policy.ttl_secs,
        on_expiry: match policy.on_expiry {
            Some(internal::ExpiryAction::Pause) => ExpiryAction::Pause,
            _ => ExpiryAction::Kill,
        },
        expiry_pause_kind: policy.expiry_pause_kind.map(|kind| {
            match kind {
                internal::PauseKind::Memory => "memory",
                internal::PauseKind::FilesystemOnly => "filesystem_only",
            }
            .to_owned()
        }),
        auto_resume: policy.auto_resume.unwrap_or(true),
        idle_timeout_secs: policy.idle_timeout_secs,
    }
}

/// The sandbox limits of the wire's limits.
pub(crate) fn limits(limits: &internal::SandboxLimits) -> Result<SandboxLimits> {
    let public: public::SandboxLimits = same_shape("limits", limits)?;
    SandboxLimits::try_from(&public).context(DomainSnafu)
}

pub(crate) fn class(class: internal::SandboxClass) -> SandboxClass {
    match class {
        internal::SandboxClass::LatencySensitive => SandboxClass::LatencySensitive,
        internal::SandboxClass::BestEffort => SandboxClass::BestEffort,
    }
}

fn mem_resize(resize: &internal::MemResize) -> Result<MemResize> {
    let public: public::MemResize = same_shape("a memory resize", resize)?;
    MemResize::try_from(&public).context(DomainSnafu)
}

/// What a create runs under besides its start.
#[derive(Clone, Debug)]
pub(crate) struct Attempt {
    /// The sandbox the attempt creates.
    pub(crate) sandbox: SandboxId,
    /// The create's placement operation, for a placed create.
    pub(crate) placement_operation_id: Option<OperationId>,
    /// The incarnation the request targets.
    pub(crate) target_instance: Option<agentrun_identity::InstanceId>,
    /// The last admission instant, Unix milliseconds.
    pub(crate) not_after_ms: Option<i64>,
    /// The create's semantic digest.
    pub(crate) digest: SemanticDigest,
}

/// A registered artifact a start names, which a resolver turns into what the engine fetches.
#[derive(Clone, Debug)]
pub(crate) enum Registered {
    /// A boot of a registered template the node may not hold.
    Template(Box<internal::RegisteredTemplateRef>),
    /// A restore of a published snapshot the node may not hold, and the registered template it
    /// was captured from where the start names one: a node that lacks the snapshot pulls the
    /// template's files first.
    Snapshot(
        Box<internal::AuthorizedArtifactDescriptor>,
        Option<Box<internal::RegisteredTemplateRef>>,
    ),
}

/// What a node workload starts: the engine's create, what it binds beside its request, the
/// registered artifact it names, and the stock it builds where it builds warm stock.
#[derive(Clone, Debug)]
pub(crate) struct WorkloadStart {
    pub(crate) create: CreateRequest,
    pub(crate) options: StartOptions,
    pub(crate) registered: Option<Registered>,
    pub(crate) warm: Option<StockBuild>,
    /// The closure of the published checkpoint it restores, where it was resolved already.
    pub(crate) closure: Option<crate::control::Closure>,
    /// The network to bind before it runs, where that needs policies the node must read first.
    pub(crate) unbound: Option<Box<internal::NodeNetworkInput>>,
}

/// When a start's network is bound.
#[derive(Clone, Debug)]
pub(crate) enum Bind {
    /// As the start is decoded: the node holds the policies it names.
    Now(Native),
    /// Before the start runs, from [`WorkloadStart::unbound`].
    Later,
}

impl<T: Into<Native>> From<T> for Bind {
    fn from(native: T) -> Self {
        Bind::Now(native.into())
    }
}

/// The stock a boot's warm specification builds: its key, egress open where it runs under its
/// network, frozen where it says so. Stock is built with no request mount and never resizable.
fn stock_build(
    spec: Option<&internal::NodeWarmSpec>,
    mounts: &LiveMounts,
    resizable: bool,
) -> Result<Option<StockBuild>> {
    let Some(spec) = spec else {
        return Ok(None);
    };
    if spec.key.is_empty() || spec.key.len() > WARM_KEY_MAX_BYTES {
        return Err(NodeApiError::invalid("a warm key is 1 to 240 bytes"));
    }
    if !mounts.is_empty() {
        return Err(NodeApiError::invalid(
            "stock is built with no request mount",
        ));
    }
    if resizable {
        return Err(NodeApiError::invalid("stock is never resizable"));
    }
    Ok(Some(StockBuild {
        key: spec.key.clone(),
        network_open: spec.network_open.unwrap_or(false),
        frozen: spec.frozen.unwrap_or(false),
    }))
}

/// The most bytes of a warm key.
const WARM_KEY_MAX_BYTES: usize = 240;

/// The longest hold before a pause a live filesystem may ask, in milliseconds.
const HOLD_BUDGET_MAX_MS: u32 = 600_000;

/// A live filesystem's hold budget, checked: 1 ms to 600 s, and only where a pause keeps the
/// mounts, since no other pause holds the workload.
fn hold_budget(budget: Option<u32>, capture: Option<LiveFsCapture>) -> Result<Option<u32>> {
    match budget {
        Some(ms) if !(1..=HOLD_BUDGET_MAX_MS).contains(&ms) => Err(NodeApiError::invalid(
            "live_fs.hold_budget_ms is 1 to 600000",
        )),
        Some(_) if capture != Some(LiveFsCapture::RemountOnResume) => Err(NodeApiError::invalid(
            "live_fs.hold_budget_ms needs capture: remount_on_resume",
        )),
        budget => Ok(budget),
    }
}

/// The live mounts a start declares: its mounts bound by the engine's mount plane and the
/// capture policy of its live filesystem.
pub(crate) fn live_mounts(
    mounts: Option<&Vec<internal::NodeMountDeclaration>>,
    live_fs: Option<&internal::NodeLiveFs>,
) -> Result<LiveMounts> {
    let mounts = mounts
        .map(|mounts| {
            mounts
                .iter()
                .map(|mount| same_shape::<_, Declaration>("a mount declaration", mount))
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?
        .unwrap_or_default();
    if mounts.len() > MAX_MOUNTS {
        return Err(NodeApiError::invalid(format!(
            "at most {MAX_MOUNTS} mounts"
        )));
    }
    let hold_budget_ms = live_fs.and_then(|live_fs| live_fs.hold_budget_ms);
    let live_fs = live_fs
        .map(|live_fs| {
            same_shape::<_, LiveFsCapture>("a live filesystem capture", &live_fs.capture)
        })
        .transpose()?;
    Ok(LiveMounts {
        mounts,
        live_fs,
        hold_budget_ms: hold_budget(hold_budget_ms, live_fs)?,
    })
}

/// The live mounts of a row as its record states them, with their capture policy: [`live_mounts`]
/// reads them back.
pub(crate) fn kept_mounts(
    kept: &LiveMounts,
) -> Result<(Vec<internal::NodeMountDeclaration>, internal::NodeLiveFs)> {
    let mounts = kept
        .mounts
        .iter()
        .map(|mount| same_shape("a mount declaration", mount))
        .collect::<Result<Vec<_>>>()?;
    let live_fs = internal::NodeLiveFs {
        delivery: internal::NodeLiveFsDelivery::Nfs,
        capture: same_shape("a live filesystem capture", &kept.capture())?,
        hold_budget_ms: kept.hold_budget_ms,
    };
    Ok((mounts, live_fs))
}

/// What a start's network is bound with: whether the node runs a native network, and the
/// policy catalog that names each binding by its effective digest.
#[derive(Clone, Debug, Default)]
pub(crate) struct Native {
    /// The node runs a native network.
    pub enabled: bool,
    /// The catalog bindings are kept in.
    pub catalog: Option<PolicyCatalog>,
    /// The network a standalone create that names none runs under; none on a node with no
    /// native network.
    pub default: Option<Arc<public::NetworkInput>>,
}

impl From<bool> for Native {
    fn from(enabled: bool) -> Self {
        Native {
            enabled,
            catalog: None,
            default: None,
        }
    }
}

impl Native {
    /// The binding of the node's default network, where the node has one.
    pub(crate) fn default_binding(&self) -> Result<Option<NetworkBinding>> {
        self.default
            .as_deref()
            .map(|network| public_network_binding(network, self))
            .transpose()
    }
}

/// The node's default network: native, the first adapter profile, HTTP and TLS names inspected,
/// under the node's default policy document inline (`policy`, as written in the node file), or
/// an empty selection where it names none.
pub(crate) fn default_network(policy: Option<&serde_json::Value>) -> Result<public::NetworkInput> {
    let mut selection = public::NetworkPolicySelection::new(Vec::new());
    if let Some(policy) = policy {
        let refused = |error: String| {
            NodeApiError::invalid(format!(
                "network.default_policy is not a network policy document: {error}"
            ))
        };
        let document: public::NetworkPolicyDocument =
            serde_json::from_value(policy.clone()).map_err(|error| refused(error.to_string()))?;
        let checked: internal::NetworkPolicyDocument =
            same_shape("the default network policy", &document)
                .map_err(|error| refused(error.to_string()))?;
        agentrun_node::policies::canonical(&checked).map_err(|error| refused(error.to_string()))?;
        selection.inline = Some(document);
    }
    Ok(public::NetworkInput::new(
        public::EgressMode::Native,
        1,
        public::NetworkInspectionProfile::HttpTlsSni,
        selection,
    ))
}

/// Why a policy the node lacks was not read of the cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyMiss {
    /// The cell did not answer, or answered with something else.
    Unanswered(String),
    /// The cell keeps no such policy.
    Absent(String),
}

impl From<String> for PolicyMiss {
    fn from(why: String) -> Self {
        PolicyMiss::Unanswered(why)
    }
}

impl PolicyMiss {
    /// The refusal of what needed `what`.
    fn refusal(self, what: std::fmt::Arguments<'_>) -> NodeApiError {
        let (code, why) = match self {
            PolicyMiss::Unanswered(why) => (InternalCode::NetworkUnavailable, why),
            PolicyMiss::Absent(why) => (InternalCode::NodeInfeasible, why),
        };
        NodeApiError::refused(code, format!("{what}: {why}"))
    }
}

/// A read of policies on its way.
pub type PolicyRead<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = std::result::Result<(), PolicyMiss>> + Send + 'a>,
>;

/// What synchronizes one tenant's policy catalog from the cell, holding the sync gate's place
/// for the tenant, asking for `required` (the versions a start's binding misses), before
/// `deadline`.
pub trait PolicySync: Send + Sync + std::fmt::Debug {
    /// Synchronizes `tenant` under `place`.
    fn sync<'a>(
        &'a self,
        place: &'a agentrun_node::policies::SyncPlace,
        tenant: TenantId,
        required: Vec<internal::NetworkPolicyReference>,
        deadline: tokio::time::Instant,
    ) -> PolicyRead<'a>;

    /// Reads the content `digest` the cell keeps for `tenant` into the catalog, before
    /// `deadline`; [`PolicyMiss::Absent`] where the cell keeps none.
    fn content<'a>(
        &'a self,
        tenant: TenantId,
        digest: &'a str,
        deadline: tokio::time::Instant,
    ) -> PolicyRead<'a>;
}

/// The digest of the inline policy `network` names without its document and `catalog` does not
/// hold: a restore's, whose checkpoint another node captured.
fn missing_inline<'a>(
    catalog: &PolicyCatalog,
    network: &'a internal::NodeNetworkInput,
) -> Option<&'a str> {
    if network.inline.is_some() {
        return None;
    }
    network
        .policy
        .inline_digest
        .as_deref()
        .filter(|digest| catalog.content_of(digest).is_none())
}

/// Whether a native start names a policy the node does not hold and `sync` can read.
pub(crate) fn lacks_policies(
    native: &Native,
    sync: Option<&Arc<dyn PolicySync>>,
    tenant: &TenantId,
    network: &internal::NodeNetworkInput,
) -> bool {
    let (true, Some(catalog), Some(_)) = (native.enabled, &native.catalog, sync) else {
        return false;
    };
    missing_inline(catalog, network).is_some()
        || !catalog.missing_pins(tenant, &network.policy).is_empty()
}

/// A create miss: a native start whose binding names a version the tenant's scope does not hold
/// synchronizes the tenant within the start's own `budget`, waiting in the sync gate's queue
/// while the tenant synchronizes already (whose answer may fill the miss). A start that misses
/// nothing calls nothing; one whose sync fails or runs out its budget is refused
/// `network_unavailable`, and the binding then names what is still missing. A restore's inline
/// policy the node does not hold is read from the cell first, under the same budget.
pub(crate) async fn ensure_policies(
    native: &Native,
    sync: Option<&Arc<dyn PolicySync>>,
    tenant: &TenantId,
    network: &internal::NodeNetworkInput,
    budget: Duration,
) -> Result<()> {
    let (true, Some(catalog), Some(sync)) = (native.enabled, &native.catalog, sync) else {
        return Ok(());
    };
    // A revoked version is asked for no more: nothing gives it back.
    if let Some(Revocation::Version(_)) = catalog.revocation(tenant, &network.policy) {
        return Ok(());
    }
    let deadline = tokio::time::Instant::now() + budget;
    if let Some(digest) = missing_inline(catalog, network) {
        sync.content(*tenant, digest, deadline)
            .await
            .map_err(|miss| {
                miss.refusal(format_args!(
                    "the inline policy {digest} of tenant {tenant} was not read"
                ))
            })?;
    }
    if catalog.missing_pins(tenant, &network.policy).is_empty() {
        return Ok(());
    }
    let place = catalog
        .wait_sync(*tenant, deadline)
        .await
        .map_err(policy_refusal)?;
    // The sync this start waited behind may have filled the miss.
    let missing = catalog.missing_pins(tenant, &network.policy);
    if missing.is_empty() {
        return Ok(());
    }
    sync.sync(&place, *tenant, missing, deadline)
        .await
        .map_err(|miss| {
            miss.refusal(format_args!(
                "the policies of tenant {tenant} were not synchronized"
            ))
        })
}

/// [`ensure_policies`] of a restore of the checkpoint `source` names, for `sandbox`: an inline
/// policy the node does not hold is read from the checkpoint's own closure first. So the restore
/// starts while the control plane is away, where it needs nothing else of it. What the closure
/// does not give is asked of the cell, within what is left of `budget`.
pub(crate) async fn ensure_restored<D: Driver + 'static>(
    shared: &Shared<D>,
    source: &internal::AuthorizedArtifactDescriptor,
    sandbox: SandboxId,
    network: &internal::NodeNetworkInput,
    budget: Duration,
) -> Result<()> {
    let native = shared.settings.native();
    let until = tokio::time::Instant::now() + budget;
    if let (true, Some(catalog)) = (native.enabled, &native.catalog)
        && let Some(digest) = missing_inline(catalog, network)
    {
        // A cell that answers still has its half of the budget where an origin does not.
        let half = budget / 2;
        let read = crate::placement::fetch::carried_policy(shared, source, sandbox, half);
        let carried = match tokio::time::timeout(half, read).await {
            Ok(carried) => carried,
            Err(_) => Err("its root was not read in time".to_owned()),
        };
        let taken = carried.and_then(|bytes| {
            bytes
                .map(|bytes| catalog.insert_canonical(digest, &bytes))
                .transpose()
                .map_err(|error| error.to_string())
        });
        match taken {
            Ok(Some(_)) => agentrun_node::METRICS
                .network_policy_content_reads_total
                .with(PolicyReadSource::Closure)
                .inc(),
            Ok(None) => {}
            Err(error) => tracing::warn!(
                %sandbox,
                digest,
                error,
                "a checkpoint did not give the inline policy of its run: the cell is asked"
            ),
        }
    }
    let left = until.saturating_duration_since(tokio::time::Instant::now());
    let sync = shared.settings.policy_sync.as_ref();
    ensure_policies(&native, sync, &sandbox.tenant(), network, left).await
}

/// The node's answer to a network its catalog does not bind.
fn policy_refusal(error: PolicyError) -> NodeApiError {
    match error.status_code() {
        agentrun_error::StatusCode::Internal(InternalCode::InvalidRequest) => {
            NodeApiError::invalid(error.to_string())
        }
        agentrun_error::StatusCode::Internal(code) => {
            NodeApiError::refused(code, error.to_string())
        }
        agentrun_error::StatusCode::Public(_) => {
            NodeApiError::refused(InternalCode::NetworkUnavailable, error.to_string())
        }
    }
}

/// The network a restore's egress is admitted under: what its checkpoint's run was bound to,
/// under the authority the cell holds for the tenant now. An inline policy is named by its
/// digest alone.
pub(crate) fn restored_network(
    kept: &internal::NodeEffectiveNetwork,
    authority: &internal::NodeNetworkAuthority,
) -> internal::NodeNetworkInput {
    internal::NodeNetworkInput {
        egress_mode: kept.egress_mode,
        required_capabilities: kept.required_capabilities.clone(),
        adapter_profile_version: kept.adapter_profile_version,
        inspection: kept.inspection,
        policy: internal::NetworkPolicyBinding {
            mandatory_epoch: authority.mandatory_epoch,
            ceiling: authority.ceiling.clone(),
            ..kept.policy.clone()
        },
        inline: None,
        dns: kept.dns.clone(),
    }
}

/// The binding a restore's egress is admitted under. One whose policy was revoked keeps the
/// digest its checkpoint names: the node brings the sandbox back with its network closed.
pub(crate) fn restored_binding(
    kept: &internal::NodeEffectiveNetwork,
    network: &internal::NodeNetworkInput,
    tenant: &TenantId,
    native: &Native,
) -> Result<Option<NetworkBinding>> {
    let revoked = native.catalog.as_ref().filter(|_| native.enabled);
    let revoked = revoked.and_then(|catalog| catalog.revocation(tenant, &network.policy));
    match revoked {
        Some(why) => {
            tracing::info!(%tenant, %why, "a restore goes on with its network closed");
            Ok(Some(stated_binding(network, kept.policy_digest.clone())?))
        }
        None => network_binding(network, tenant, native),
    }
}

/// The document of the inline policy `network` names, as `catalog` holds it: what a commit
/// carries so another node can bind the checkpoint's network. A policy the node does not hold is
/// named in the log: a restore elsewhere then finds it only where the cell already keeps it.
pub(crate) fn inline_content(
    catalog: Option<&PolicyCatalog>,
    network: &internal::NodeEffectiveNetwork,
) -> Result<Option<internal::NetworkPolicyDocument>> {
    let Some(digest) = network.policy.inline_digest.as_deref() else {
        return Ok(None);
    };
    let Some(policy) = catalog.and_then(|catalog| catalog.content_of(digest)) else {
        tracing::warn!(
            digest,
            "the inline policy of a checkpoint's run is not held here"
        );
        return Ok(None);
    };
    same_shape("an inline network policy", policy.document()).map(Some)
}

/// The network a start's egress is admitted under: on a node with native networking, the
/// network's composition bound in the node's catalog and named by its effective digest (by its
/// selection's canonical digest on a node that keeps no catalog); elsewhere none, and a start
/// that requires a capability of the native network is refused.
pub(crate) fn network_binding(
    network: &internal::NodeNetworkInput,
    tenant: &TenantId,
    native: &Native,
) -> Result<Option<NetworkBinding>> {
    if !native.enabled {
        if !network.required_capabilities.is_empty() {
            return Err(NodeApiError::unsupported(
                "a network the node's native network would serve",
            ));
        }
        return Ok(None);
    }
    let Some(catalog) = &native.catalog else {
        let digest = digest_of("a network policy", &network.policy)?.to_string();
        return Ok(Some(stated_binding(network, digest)?));
    };
    let bound = catalog
        .bind(
            tenant,
            &network.policy,
            network.inline.as_ref(),
            network.inspection,
            network.dns.as_ref(),
        )
        .map_err(policy_refusal)?;
    Ok(Some(stated_binding(network, bound.effective.to_string())?))
}

/// The binding of `digest` with the network as the cell stated it: the input without its inline
/// document, in the shape the node's record answers. The digest and the revision of a record
/// are its row's.
fn stated_binding(network: &internal::NodeNetworkInput, digest: String) -> Result<NetworkBinding> {
    let mut stated = serde_json::to_value(network).context(EncodeSnafu {
        what: "a network's statement",
    })?;
    if let Some(members) = stated.as_object_mut() {
        members.remove("inline");
        members.insert("policy_digest".to_owned(), digest.as_str().into());
        members.insert("binding_revision".to_owned(), 1.into());
    }
    Ok(NetworkBinding {
        policy_digest: digest,
        stated: Some(StatedNetwork(stated)),
    })
}

/// The binding of `digest` with the network a standalone node's caller stated: no reference,
/// the inline document by its content's digest.
fn public_stated_binding(
    egress_mode: &public::EgressMode,
    adapter_profile_version: u32,
    inspection: internal::NetworkInspectionProfile,
    inline: Option<&internal::NetworkPolicyDocument>,
    dns: Option<internal::NetworkDns>,
    digest: String,
) -> Result<NetworkBinding> {
    let inline_digest = inline
        .map(agentrun_node::policies::canonical)
        .transpose()
        .map_err(policy_refusal)?
        .map(|content| content.digest().to_string());
    let network = internal::NodeEffectiveNetwork {
        egress_mode: same_shape("an egress mode", egress_mode)?,
        policy_digest: digest.clone(),
        required_capabilities: Vec::new(),
        adapter_profile_version,
        inspection,
        policy: internal::NetworkPolicyBinding {
            mandatory_epoch: 0,
            ceiling: None,
            restrictions: Vec::new(),
            grants: None,
            inline_digest,
        },
        binding_revision: 1,
        dns,
    };
    let stated = serde_json::to_value(&network).context(EncodeSnafu {
        what: "a network's statement",
    })?;
    Ok(NetworkBinding {
        policy_digest: digest,
        stated: Some(StatedNetwork(stated)),
    })
}

/// The statement of a standalone node's live update: the one in force with the inline document
/// the update selects. None where the row keeps no statement.
pub(crate) fn restated(
    current: Option<StatedNetwork>,
    selection: &public::NetworkPolicySelection,
    digest: &str,
) -> Result<Option<StatedNetwork>> {
    let Some(mut network) = current
        .and_then(|stated| serde_json::from_value::<internal::NodeEffectiveNetwork>(stated.0).ok())
    else {
        return Ok(None);
    };
    let inline: Option<internal::NetworkPolicyDocument> = selection
        .inline
        .as_ref()
        .map(|document| same_shape("an inline network policy", document))
        .transpose()?;
    network.policy.inline_digest = inline
        .as_ref()
        .map(agentrun_node::policies::canonical)
        .transpose()
        .map_err(policy_refusal)?
        .map(|content| content.digest().to_string());
    network.policy_digest = digest.to_owned();
    let stated = serde_json::to_value(&network).context(EncodeSnafu {
        what: "a network's statement",
    })?;
    Ok(Some(StatedNetwork(stated)))
}

/// The binding a live update moves a run to, named as a start's is, and the composition the
/// node's catalog bound (none on a node that keeps no catalog). A node with no native network
/// carries no live update.
pub(crate) fn update_binding(
    network: &internal::NodeNetworkInput,
    tenant: &TenantId,
    native: &Native,
) -> Result<(NetworkBinding, Option<BoundPolicy>)> {
    if !native.enabled {
        return Err(NodeApiError::unsupported(
            "a live policy update: this node runs no native network",
        ));
    }
    let Some(catalog) = &native.catalog else {
        let digest = digest_of("a network policy", &network.policy)?.to_string();
        return Ok((stated_binding(network, digest)?, None));
    };
    let bound = catalog
        .bind(
            tenant,
            &network.policy,
            network.inline.as_ref(),
            network.inspection,
            network.dns.as_ref(),
        )
        .map_err(policy_refusal)?;
    Ok((
        stated_binding(network, bound.effective.to_string())?,
        Some(bound),
    ))
}

/// The binding a standalone node's live update moves a run to: the selection's inline document
/// alone, under the inspection profile and the DNS servers of the binding `current` the run is
/// admitted under (a live update keeps both).
pub(crate) fn public_update_binding(
    selection: &public::NetworkPolicySelection,
    current: Option<&str>,
    native: &Native,
) -> Result<(NetworkBinding, Option<BoundPolicy>)> {
    if !native.enabled {
        return Err(NodeApiError::unsupported(
            "a live policy update: this node runs no native network",
        ));
    }
    if !selection.restrictions.is_empty()
        || selection.grants.as_ref().is_some_and(|g| !g.is_empty())
    {
        return Err(NodeApiError::unsupported(
            "a network policy reference: a standalone node holds no network policy",
        ));
    }
    let Some(catalog) = &native.catalog else {
        return Ok((
            NetworkBinding::of(digest_of("a network policy", selection)?.to_string()),
            None,
        ));
    };
    let kept = current
        .and_then(|digest| catalog.binding(digest))
        .ok_or_else(|| {
            NodeApiError::refused(
                InternalCode::NetworkUnavailable,
                "the binding the run is admitted under is not held here",
            )
        })?;
    let profile = if kept.inspected {
        internal::NetworkInspectionProfile::HttpTlsSni
    } else {
        internal::NetworkInspectionProfile::Packet
    };
    let dns = (!kept.dns.is_empty()).then(|| internal::NetworkDns {
        servers: kept
            .dns
            .iter()
            .map(|server| internal::NetworkDnsServer {
                address: server.ip().to_string(),
                port: Some(u32::from(server.port())),
            })
            .collect(),
    });
    let inline: Option<internal::NetworkPolicyDocument> = selection
        .inline
        .as_ref()
        .map(|document| same_shape("an inline network policy", document))
        .transpose()?;
    let bound = catalog
        .bind_inline(inline.as_ref(), profile, dns.as_ref())
        .map_err(policy_refusal)?;
    // The statement is the one in force with this selection: its caller restates it.
    Ok((NetworkBinding::of(bound.effective.to_string()), Some(bound)))
}

/// Refuses a live update from the binding `current` to `next` that changes its DNS servers.
pub(crate) fn check_update(
    native: &Native,
    current: Option<&str>,
    next: Option<&BoundPolicy>,
) -> Result<()> {
    match (&native.catalog, current, next) {
        (Some(catalog), Some(current), Some(next)) => {
            catalog.check_update(current, next).map_err(policy_refusal)
        }
        _ => Ok(()),
    }
}

/// The most mounts a start declares.
const MAX_MOUNTS: usize = 16;

/// The engine's start of a node workload, sized by `resources` where the start boots: its
/// live mounts and its network beside the create, and the registered artifact a resolver
/// resolves first.
pub(crate) fn workload_start(
    workload: &internal::NodeWorkload,
    resources: Option<&internal::ResourceRequest>,
    attempt: Attempt,
    max_budget: Duration,
    bind: impl Into<Bind>,
) -> Result<WorkloadStart> {
    let diagnostics = diagnostics_of(workload.diagnostics.as_ref())?;
    if workload
        .replica_period_secs
        .is_some_and(|period| period < crate::mobility::MIN_REPLICA_PERIOD_SECS)
    {
        return Err(NodeApiError::invalid(
            "a replica period is at least 30 seconds",
        ));
    }
    let environment = environment_of(workload.env.as_ref())?;
    let tenant = attempt.sandbox.tenant();
    let network = match bind.into() {
        Bind::Now(native) => network_binding(&workload.network, &tenant, &native)?,
        Bind::Later => None,
    };
    let roots = root_set(&workload.rootfs);
    if workload.tenant_id != tenant.as_str() {
        return Err(NodeApiError::invalid(
            "the workload's tenant is not the sandbox's",
        ));
    }
    let mut toolkits = agentrun_node::ToolkitStart::default();
    // The start a registered version carries, in the template start's shape.
    let mut application = None;
    // Only a boot keeps disk versions: a restore has the disks of its checkpoint.
    let mut disk_versions = None;
    let mut durable_version = None;
    let (source, vcpus_max, resize, mounts, registered, warm) = match &workload.start {
        internal::NodeStart::NodeBootConfigured(boot) => {
            toolkits = toolkit_start(boot.toolkit_mounts.as_ref(), boot.export_path.as_ref());
            disk_versions = crate::disk_versions::spec_of(&tenant, boot.disk_versions.as_ref())?;
            durable_version =
                crate::disk_versions::durable_of(&tenant, boot.disk_versions.as_ref())?;
            let mounts = live_mounts(boot.mounts.as_ref(), boot.live_fs.as_ref())?;
            let resizable = boot.vcpus_max.is_some() || boot.mem_resize.is_some();
            let warm = stock_build(boot.warm.as_ref(), &mounts, resizable)?;
            (
                StartSource::Template {
                    reference: boot.template_ref.clone(),
                },
                boot.vcpus_max,
                boot.mem_resize.as_ref(),
                mounts,
                None,
                warm,
            )
        }
        // The node that holds the snapshot restores it as it lies; any other fetches its
        // publication, as a restore of a registered template's snapshot does.
        internal::NodeStart::NodeRestoreSnapshotConfigured(restore) => (
            StartSource::Checkpoint {
                artifact_id: descriptor_artifact(&restore.source)?,
            },
            None,
            None,
            live_mounts(restore.mounts.as_ref(), restore.live_fs.as_ref())?,
            Some(Registered::Snapshot(Box::new(restore.source.clone()), None)),
            None,
        ),
        internal::NodeStart::NodeBootRegistered(boot) => {
            toolkits = toolkit_start(boot.toolkit_mounts.as_ref(), boot.export_path.as_ref());
            disk_versions = crate::disk_versions::spec_of(&tenant, boot.disk_versions.as_ref())?;
            durable_version =
                crate::disk_versions::durable_of(&tenant, boot.disk_versions.as_ref())?;
            application = start_of(boot.application.as_ref())?;
            let mounts = live_mounts(boot.mounts.as_ref(), boot.live_fs.as_ref())?;
            let resizable = boot.vcpus_max.is_some() || boot.mem_resize.is_some();
            let warm = stock_build(boot.warm.as_ref(), &mounts, resizable)?;
            (
                StartSource::Template {
                    reference: boot.registered.artifact_id.clone(),
                },
                boot.vcpus_max,
                boot.mem_resize.as_ref(),
                mounts,
                Some(Registered::Template(Box::new(boot.registered.clone()))),
                warm,
            )
        }
        internal::NodeStart::NodeRestoreSnapshotRegistered(restore) => {
            application = start_of(restore.application.as_ref())?;
            (
                StartSource::Checkpoint {
                    artifact_id: descriptor_artifact(&restore.source)?,
                },
                None,
                None,
                live_mounts(restore.mounts.as_ref(), restore.live_fs.as_ref())?,
                Some(Registered::Snapshot(
                    Box::new(restore.source.clone()),
                    Some(Box::new(restore.registered.clone())),
                )),
                None,
            )
        }
        internal::NodeStart::NodeRestoreStartupLocal(restore) => {
            toolkits = toolkit_start(
                restore.toolkit_mounts.as_ref(),
                restore.export_path.as_ref(),
            );
            // A restore is never resizable; stock restored from it owes its hook to the take.
            let mounts = live_mounts(restore.mounts.as_ref(), restore.live_fs.as_ref())?;
            let warm = stock_build(restore.warm.as_ref(), &mounts, false)?;
            (
                StartSource::Startup {
                    template: restore.template_ref.clone(),
                },
                None,
                None,
                mounts,
                None,
                warm,
            )
        }
        // A registered template's startup checkpoint is a published checkpoint of its owner:
        // the node that holds it restores it as it lies, any other fetches its publication.
        internal::NodeStart::NodeRestoreStartupRegistered(restore) => {
            toolkits = toolkit_start(
                restore.toolkit_mounts.as_ref(),
                restore.export_path.as_ref(),
            );
            application = start_of(restore.application.as_ref())?;
            let mounts = live_mounts(restore.mounts.as_ref(), restore.live_fs.as_ref())?;
            let warm = stock_build(restore.warm.as_ref(), &mounts, false)?;
            (
                StartSource::Checkpoint {
                    artifact_id: descriptor_artifact(&restore.source)?,
                },
                None,
                None,
                mounts,
                Some(Registered::Snapshot(
                    Box::new(restore.source.clone()),
                    Some(Box::new(restore.registered.clone())),
                )),
                warm,
            )
        }
    };
    let slots = match &registered {
        Some(Registered::Template(template)) => version_slots(template)?,
        _ => agentrun_domain::MountSlots::default(),
    };
    let boot = matches!(source, StartSource::Template { .. });
    let size = match resources.filter(|_| boot) {
        Some(resources) => {
            Some(Size::new(resources.vcpus, resources.mem_mib).context(DomainSnafu)?)
        }
        None => None,
    };
    let budget = Duration::from_millis(workload.budget_ms);
    if budget.is_zero() || budget > max_budget {
        return Err(NodeApiError::invalid(
            "budget_ms is above 0 and at most the node's lifecycle.max_create_budget_secs",
        ));
    }
    let create = CreateRequest {
        sandbox_id: attempt.sandbox,
        placement_operation_id: attempt.placement_operation_id,
        target_instance: attempt.target_instance,
        not_after_ms: attempt.not_after_ms,
        budget,
        digest: attempt.digest,
        source,
        size,
        vcpus_resize: vcpus_max
            .map(VcpusResize::new)
            .transpose()
            .context(DomainSnafu)?,
        mem_resize: resize.map(mem_resize).transpose()?,
        class: class(workload.class),
        limits: limits(&workload.limits)?,
        lifecycle: lifecycle_policy(&workload.effective_lifecycle),
        labels: workload
            .labels
            .clone()
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
        metadata: BTreeMap::new(),
        disk_mib: resources
            .filter(|_| boot)
            .map(|resources| resources.disk_mib)
            .filter(|disk| *disk > 0),
    };
    if workload
        .archive_after_secs
        .is_some_and(|_| workload.archive_target == internal::ArchiveTarget::None)
    {
        return Err(NodeApiError::invalid(
            "an archive delay needs an archive target",
        ));
    }
    Ok(WorkloadStart {
        create,
        options: StartOptions {
            mounts,
            network,
            environment,
            archive_target: Some(workload.archive_target.to_string()),
            archive_after_secs: workload.archive_after_secs,
            early_kill: workload.memory_guard.as_ref().map(|guard| guard.early_kill),
            idle_reclaim: idle_reclaim_of(workload.idle_reclaim.as_ref())?,
            restart_application: workload.restart_application == Some(true),
            diagnostics,
            replica_period_secs: workload.replica_period_secs,
            toolkits,
            start: application,
            slots,
            roots,
            disk_versions,
            durable_version,
            ..StartOptions::default()
        },
        registered,
        warm,
        closure: None,
        unbound: None,
    })
}

/// The mount slots of a registered template's version.
fn version_slots(
    template: &internal::RegisteredTemplateRef,
) -> Result<agentrun_domain::MountSlots, NodeApiError> {
    match &template.mount_slots {
        Some(slots) => same_shape("the version's mount slots", slots),
        None => Ok(agentrun_domain::MountSlots::default()),
    }
}

/// The root realizations a start's list allows: both where it names none.
pub(crate) fn root_set(rootfs: &[internal::RootfsRealization]) -> agentrun_node::RootSet {
    if rootfs.is_empty() {
        return agentrun_node::RootSet::default();
    }
    agentrun_node::RootSet {
        served: rootfs.contains(&internal::RootfsRealization::Served),
        assembled: rootfs.contains(&internal::RootfsRealization::Assembled),
    }
}

/// A registered version's start as the engine takes it: the template start's shape.
pub(crate) fn start_of(
    start: Option<&internal::TemplateStart>,
) -> Result<Option<serde_json::Value>> {
    start
        .map(|start| {
            serde_json::to_value(start).map_err(|error| {
                NodeApiError::invalid(format!("a registered version's start: {error}"))
            })
        })
        .transpose()
}

/// The size a public boot names: each dimension it leaves out is the template's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SizeAsk {
    pub(crate) vcpus: Option<u32>,
    pub(crate) mem_mib: Option<u64>,
}

impl SizeAsk {
    pub(crate) fn new(vcpus: Option<u32>, mem_mib: Option<u64>) -> SizeAsk {
        SizeAsk { vcpus, mem_mib }
    }

    /// The size it names by itself: both dimensions, or neither (none, the template's whole).
    /// An ask of one dimension is answered by [`SizeAsk::over`] once the template is known.
    pub(crate) fn alone(self) -> Result<Option<Size>> {
        match (self.vcpus, self.mem_mib) {
            (Some(vcpus), Some(mem_mib)) => {
                Size::new(vcpus, mem_mib).context(DomainSnafu).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// Whether it names one dimension and leaves the other to the template.
    fn half(self) -> bool {
        self.vcpus.is_some() != self.mem_mib.is_some()
    }

    /// The size over the template's: each dimension as named, else the template's. None where
    /// it names neither, and where it names one of a template the node does not hold (the
    /// start then refuses the template by name).
    pub(crate) fn over(self, template: Option<Size>) -> Result<Option<Size>> {
        match (self.alone()?, template) {
            (Some(size), _) => Ok(Some(size)),
            (None, Some(template)) if self.half() => Size::new(
                self.vcpus.unwrap_or(template.vcpus()),
                self.mem_mib.unwrap_or(template.mem_mib()),
            )
            .context(DomainSnafu)
            .map(Some),
            (None, _) => Ok(None),
        }
    }
}

/// What a standalone public create starts: the engine's create, what it binds beside it, the
/// network it names, and whether a take of warm stock goes first.
#[derive(Clone, Debug)]
pub(crate) struct PublicStart {
    pub(crate) create: CreateRequest,
    /// The size the boot names, until [`PublicStart::sized`] puts it over the template's: the
    /// create holds a size it names whole and none otherwise.
    pub(crate) size: SizeAsk,
    pub(crate) options: StartOptions,
    /// The network the create names; none takes the covering warm profile's.
    pub(crate) network: Option<public::NetworkInput>,
    /// The binding of the node's default network, for a create that names none and that no
    /// covering profile gives one.
    pub(crate) default_network: Option<NetworkBinding>,
    /// A boot that does not refuse warm delivery and asks no resize: a take goes first.
    pub(crate) take_first: bool,
}

impl PublicStart {
    /// Sizes the create over its template's size (none where the node holds no such template):
    /// a boot that names one dimension takes the other from its template.
    pub(crate) fn sized(&mut self, template: impl FnOnce(&str) -> Option<Size>) -> Result<()> {
        if let StartSource::Template { reference } = &self.create.source
            && self.size.half()
        {
            self.create.size = self.size.over(template(reference))?;
        }
        Ok(())
    }

    /// Binds the node's default network where the create is still bound to none: after the
    /// covering profile, never before.
    pub(crate) fn default_unbound(&mut self) {
        if self.options.network.is_none() {
            self.options.network = self.default_network.take();
        }
    }
}

/// The burst of a standalone create's rate, in seconds: the node's default class burst.
pub(crate) const RATE_BURST_SECS: u32 = 30;

/// The limits of a public create: each rate as asked, with the node's burst; a rate that limits
/// nothing is no rate.
pub(crate) fn public_limits(asked: Option<&public::LimitsRequest>) -> Result<SandboxLimits> {
    let Some(asked) = asked else {
        return Ok(SandboxLimits::UNLIMITED);
    };
    let rate = |rate: Option<&public::RateRequest>| -> Result<Option<TokenRate>> {
        match rate {
            Some(rate) if rate.bytes_per_sec.is_some() || rate.operations_per_sec.is_some() => {
                TokenRate::new(rate.bytes_per_sec, rate.operations_per_sec, RATE_BURST_SECS)
                    .map(Some)
                    .context(DomainSnafu)
            }
            _ => Ok(None),
        }
    };
    let flows = |flows: &public::FlowLimits| {
        FlowLimits::new(flows.new_per_sec, flows.open).context(DomainSnafu)
    };
    let rates = SandboxLimits::new(rate(asked.disk.as_ref())?, rate(asked.egress.as_ref())?);
    Ok(rates.with_flows(asked.flows.as_ref().map(flows).transpose()?))
}

/// The network a public create's egress is admitted under: only a node with native networking
/// gives one, and a standalone node holds no network policy, so the selection names an inline
/// document or nothing; the binding names the selection by its canonical digest.
pub(crate) fn public_network_binding(
    network: &public::NetworkInput,
    native: &Native,
) -> Result<NetworkBinding> {
    if !native.enabled {
        return Err(NodeApiError::unsupported(
            "a network: this node runs no native network",
        ));
    }
    let policy = &network.policy;
    if !policy.restrictions.is_empty() || policy.grants.as_ref().is_some_and(|g| !g.is_empty()) {
        return Err(NodeApiError::unsupported(
            "a network policy reference: a standalone node holds no network policy",
        ));
    }
    let inline: Option<internal::NetworkPolicyDocument> = policy
        .inline
        .as_ref()
        .map(|document| same_shape("an inline network policy", document))
        .transpose()?;
    let profile: internal::NetworkInspectionProfile =
        same_shape("an inspection profile", &network.inspection)?;
    let dns: Option<internal::NetworkDns> = network
        .dns
        .as_ref()
        .map(|dns| same_shape("a network's DNS servers", dns))
        .transpose()?;
    let digest = match &native.catalog {
        Some(catalog) => catalog
            .bind_inline(inline.as_ref(), profile, dns.as_ref())
            .map_err(policy_refusal)?
            .effective
            .to_string(),
        None => digest_of("a network policy", policy)?.to_string(),
    };
    public_stated_binding(
        &network.egress_mode,
        network.adapter_profile_version,
        profile,
        inline.as_ref(),
        dns,
        digest,
    )
}

/// The live mounts of a public create: a create with a provider's mount names `live_fs`, one
/// with none names none.
pub(crate) fn public_live_mounts(
    mounts: Option<&Vec<public::MountDeclaration>>,
    live_fs: Option<&public::LiveFs>,
) -> Result<LiveMounts> {
    let mounts = mounts.map(Vec::as_slice).unwrap_or_default();
    // A capture policy means something for a provider's mount alone: a scratch disk or a
    // filesystem device names none.
    let provider = mounts
        .iter()
        .any(|mount| mount.source.kind == public::MountSourceKind::Provider);
    if provider != live_fs.is_some() {
        return Err(NodeApiError::invalid(
            "a create with a provider's mount names live_fs, and one with none names none",
        ));
    }
    if mounts.len() > MAX_MOUNTS {
        return Err(NodeApiError::invalid(format!(
            "at most {MAX_MOUNTS} mounts"
        )));
    }
    let mounts = mounts
        .iter()
        .map(|mount| same_shape::<_, Declaration>("a mount declaration", mount))
        .collect::<Result<Vec<_>>>()?;
    let hold_budget_ms = live_fs.and_then(|live_fs| live_fs.hold_budget_ms);
    let live_fs = live_fs
        .map(|live_fs| {
            same_shape::<_, LiveFsCapture>("a live filesystem capture", &live_fs.capture)
        })
        .transpose()?;
    Ok(LiveMounts {
        mounts,
        live_fs,
        hold_budget_ms: hold_budget(hold_budget_ms, live_fs)?,
    })
}

/// The engine's start of a standalone public create, on a node with native networking where
/// `native` says so.
pub(crate) fn public_start(
    request: &public::CreateSandboxRequest,
    sandbox: SandboxId,
    digest: SemanticDigest,
    budget: Duration,
    native: impl Into<Native>,
) -> Result<PublicStart> {
    let native = native.into();
    refuse_some(&request.exports, "an export")?;
    let diagnostics = match &request.diagnostics {
        Some(d) => diagnostics_ask(
            d.enabled,
            d.period_secs,
            d.top_n,
            d.watermark_percent,
            d.include_cmdline,
        )?,
        None => None,
    };
    refuse_some(&request.source_policy, "a source policy")?;
    refuse_items(&request.toolkits, "a toolkit")?;
    let environment = environment_of(request.env.as_ref())?;
    if let Some(labels) = &request.labels {
        check_labels(labels)?;
    }
    let mut mounts = public_live_mounts(request.mounts.as_ref(), request.live_fs.as_ref())?;
    // The data disk is a mount of the node with a name of its own; a tenant's mount of that
    // name is refused with the other mounts.
    let (data_disk, disk_versions) = crate::disk_versions::data_disk_of(
        &sandbox.tenant(),
        request.data_disk.as_ref(),
        request.disk_versions.as_ref(),
    )?;
    if data_disk.is_some() && !matches!(request.source, public::CreateSource::BootSource(_)) {
        return Err(NodeApiError::invalid(
            "only a boot takes data_disk: a restored sandbox has the disks of its snapshot",
        ));
    }
    if let Some(data_disk) = data_disk {
        mounts.mounts.push(data_disk);
        // The disk beside the tenant's mounts: one name and one path each, checked here so that
        // the refusal is of the request on any node.
        agentrun_mounts::MountSet::new(mounts.mounts.clone())
            .map_err(|error| NodeApiError::invalid(error.to_string()))?;
    }
    let network = request
        .network
        .as_ref()
        .map(|network| public_network_binding(network, &native))
        .transpose()?;
    let default_network = match request.network {
        Some(_) => None,
        None => native.default_binding()?,
    };
    let mut asked = SizeAsk::default();
    let (source, size, vcpus_resize, mem_resize) = match &request.source {
        public::CreateSource::BootSource(boot) => {
            asked = SizeAsk::new(boot.vcpus, boot.mem_mib);
            let size = asked.alone()?;
            (
                StartSource::Template {
                    reference: boot.template.clone(),
                },
                size,
                boot.vcpus_resize
                    .as_ref()
                    .map(VcpusResize::try_from)
                    .transpose()
                    .context(DomainSnafu)?,
                boot.mem_resize
                    .as_ref()
                    .map(MemResize::try_from)
                    .transpose()
                    .context(DomainSnafu)?,
            )
        }
        public::CreateSource::RestoreSource(restore) => match &restore.from {
            public::RestoreFrom::SnapshotRestore(snapshot) => (
                StartSource::Checkpoint {
                    artifact_id: ArtifactId::parse(&snapshot.snapshot)
                        .context(IdentitySnafu { what: "snapshot" })?,
                },
                None,
                None,
                None,
            ),
            public::RestoreFrom::StartupRestore(_) => (
                StartSource::Startup {
                    template: restore.template.clone(),
                },
                None,
                None,
                None,
            ),
        },
    };
    let lifecycle = request
        .lifecycle
        .as_ref()
        .map_or_else(LifecyclePolicy::default, public_lifecycle);
    let take_first = matches!(source, StartSource::Template { .. })
        && vcpus_resize.is_none()
        && mem_resize.is_none()
        && request
            .delivery
            .as_ref()
            .and_then(|delivery| delivery.warm)
            .unwrap_or_default()
            != public::delivery::Warm::Never;
    let create = CreateRequest {
        sandbox_id: sandbox,
        placement_operation_id: None,
        target_instance: None,
        not_after_ms: None,
        budget,
        digest,
        source,
        size,
        vcpus_resize,
        mem_resize,
        class: request
            .class
            .map_or(SandboxClass::LatencySensitive, SandboxClass::from),
        limits: public_limits(request.limits.as_ref())?,
        lifecycle,
        labels: request
            .labels
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect(),
        metadata: BTreeMap::new(),
        disk_mib: None,
    };
    let restart_application = request.restart_application == Some(true);
    Ok(PublicStart {
        // Warm stock takes a tenant's environment only with a restart of its application.
        take_first: take_first
            && disk_versions.is_none()
            && (environment.is_empty() || restart_application),
        create,
        size: asked,
        options: StartOptions {
            mounts,
            network,
            environment,
            early_kill: request.memory_guard.as_ref().map(|guard| guard.early_kill),
            idle_reclaim: public_idle_reclaim(request.idle_reclaim.as_ref())?,
            restart_application,
            diagnostics,
            disk_versions,
            ..StartOptions::default()
        },
        network: request.network.clone(),
        default_network,
    })
}

/// What a public patch changes of a lifecycle.
pub(crate) fn public_lifecycle_patch(
    asked: &public::LifecycleRequest,
) -> agentrun_node::LifecyclePatch {
    let policy = public_lifecycle(asked);
    agentrun_node::LifecyclePatch {
        ttl_secs: asked.ttl_secs,
        on_expiry: asked.on_expiry.map(|_| policy.on_expiry),
        expiry_pause_kind: policy.expiry_pause_kind,
        auto_resume: asked.auto_resume,
        idle_timeout_secs: asked.idle_timeout_secs,
    }
}

/// The lifecycle policy a public request names.
pub(crate) fn public_lifecycle(asked: &public::LifecycleRequest) -> LifecyclePolicy {
    LifecyclePolicy {
        ttl_secs: asked.ttl_secs,
        on_expiry: match asked.on_expiry {
            Some(public::ExpiryAction::Pause) => ExpiryAction::Pause,
            _ => ExpiryAction::Kill,
        },
        expiry_pause_kind: asked.expiry_pause_kind.map(|kind| {
            match kind {
                public::PauseKind::Memory => "memory",
                public::PauseKind::FilesystemOnly => "filesystem_only",
            }
            .to_owned()
        }),
        auto_resume: asked.auto_resume.unwrap_or(true),
        idle_timeout_secs: asked.idle_timeout_secs,
    }
}

#[cfg(test)]
#[path = "start.test.rs"]
mod tests;
