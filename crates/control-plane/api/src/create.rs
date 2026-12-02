//! `CreateBoundary`: the synchronous create. A create takes no idempotency key: every create mints
//! a fresh operation (a UUIDv7 whose hint is the receipt time), and each attempt on a node derives
//! its sandbox ID from the operation and the target incarnation.
//!
//! The boundary validates the request against the tenant's policy, resolves defaults once (they
//! travel in the start), resolves the template and the network selection, computes the node budget
//! (`timeout` less the time spent less the return margin), and hands the placement step the
//! encoded start. A ready sandbox is published to the directory and answered `201` with its first
//! connect ticket; a failed create names every attempt it dispatched (`sandbox_ids`, from the
//! placement step's attempt ledger), and an attempt whose outcome is unknown makes it
//! `create_outcome_ambiguous`. A tenant with an approximate quota acquires its charge before the
//! create is queued ([`QuotaGate`]).
//!
//! An ordinary create writes nothing to the control store.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::engine::{PlaceRequest, Reason, Unplaceable};
use agentrun_domain::{Budget, ReturnMargin, TemplatePin};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    DISK, FailureClass, MEMORY, NATIVE_NETWORK_SLOTS, NodeKey, PlacementConstraints,
    ResourceMeaning, ResourceVector, SANDBOX, UnixMs, Unplaced, VCPU, VirtRequirement,
    standard_catalog,
};

use crate::answer::same_shape;
use crate::catalog::Catalog;
use crate::clock::Clock;
use crate::config::{ClassLimits, class_rank};
use crate::convert;
use crate::error::{ApiError, Result};
use crate::nodes::NodeTable;
use crate::owner::OwnerResolution;
use crate::placement::Placer;
use crate::policy::TenantCaller;
use crate::quota::QuotaGate;
use crate::tickets::TicketIssue;

#[path = "warm.rs"]
pub mod warm;

/// The most mounts one create declares.
const MOUNTS_MAX: usize = 16;

/// Binds a create's live mounts to its start, and asks placement for a node with room for each
/// provider's mounts. A start that restores a startup checkpoint takes them as a boot does.
fn bind_mounts(start: &mut Start, request: &public::CreateSandboxRequest) -> Result<()> {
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
        internal::NodeStart::NodeRestoreStartupRegistered(_) => {
            return Err(unsupported(
                "live mounts on a start from a registered template's startup checkpoint",
            ));
        }
    }
    Ok(())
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
            warm: None,
        })
    }

    /// The placement step.
    pub fn placer(&self) -> &Arc<dyn Placer> {
        &self.placer
    }

    /// Creates a sandbox for `caller` and answers its record once the guest is ready.
    pub async fn create(
        &self,
        caller: &TenantCaller,
        request: public::CreateSandboxRequest,
    ) -> Result<public::Sandbox> {
        self.create_as(caller, request, warm::CreateMode::default())
            .await
    }

    /// [`Self::create`] as `mode` says: an ordinary create (which takes stock first where it can),
    /// or a build of warm stock under its operation and key.
    async fn create_as(
        &self,
        caller: &TenantCaller,
        mut request: public::CreateSandboxRequest,
        mode: warm::CreateMode,
    ) -> Result<public::Sandbox> {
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
        constraints.virt = match policy.virt {
            internal::TenantVirt::Any => VirtRequirement::Any,
            internal::TenantVirt::Hardware => VirtRequirement::Hardware,
            internal::TenantVirt::Pvm => VirtRequirement::Pvm,
        };
        let constraints = constraints
            .normalize()
            .map_err(|e| invalid(format!("the placement constraints: {e}")))?;
        let (resources, meanings) = self.resources(&start, network.native)?;
        let operation = mode.operation.unwrap_or_else(OperationId::new_create);
        if mode.warm.is_none()
            && let Some(profile) = &covering
            && let Some(taken) = self
                .take_first(
                    caller,
                    &request,
                    &start,
                    profile,
                    &workload,
                    operation,
                    Duration::from_millis(timeout_ms.saturating_sub(spent_ms)),
                )
                .await
        {
            return Ok(taken);
        }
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
            warm_key: mode
                .warm
                .as_ref()
                .and_then(|spec| agentrun_scheduling::WarmKeyText::parse(&spec.key).ok()),
        };
        let charge = self.quota.acquire(caller.tenant, &caller.policy).await?;
        let wait = Duration::from_millis(timeout_ms.saturating_sub(spent_ms));
        let why = match tokio::time::timeout(wait, self.placer.place(place)).await {
            Ok(Ok(placed)) => return self.ready(placed, start.served_from),
            Ok(Err(why)) => why,
            // The step was dropped with its operation: what it dispatched is not known here, and
            // the charge waits for the next reconcile.
            Err(_) => {
                return Err(refusal(&Reason::DeadlineExceeded));
            }
        };
        if leaves_no_sandbox(&why) {
            self.quota.release(charge).await;
        }
        let attempts = self.attempt_ids(caller.tenant, operation, &why.attempts);
        tracing::info!(%operation, reason = ?why.reason, attempts = why.attempts.len(), "a create was not placed");
        Err(refusal(&why.reason).with_sandbox_ids(attempts))
    }

    /// The fields this cell does not serve: toolkit mounts and exports.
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
        if request.toolkits.as_ref().is_some_and(|t| !t.is_empty()) || request.exports.is_some() {
            return Err(unsupported(
                "toolkit mounts and exports are not offered by this cell",
            ));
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
                    (public::RestoreFrom::StartupRestore(_), _) => Err(ApiError::refused(
                        PublicCode::SnapshotNotReady,
                        "no startup checkpoint of the template is ready for this cell",
                    )),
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
            .find(&format!(
                "/internal/v1/artifacts/{snapshot}?reader={}",
                caller.tenant
            ))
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
                        application: None,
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

    async fn boot(&self, caller: &TenantCaller, boot: &public::BootSource) -> Result<Start> {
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
                Some(resize.max_vcpus)
            }
            None => None,
        };
        let mem_resize: Option<internal::MemResize> = match &boot.mem_resize {
            Some(resize) => {
                if resize.max_mib < mem_mib {
                    return Err(invalid("mem_resize.max_mib is below mem_mib"));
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
                        application: None,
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
        let per = u64::from(vcpus);
        let disk_ceiling = (
            ceiling
                .disk_mib_per_sec
                .map(|v| v.saturating_mul(MIB).saturating_mul(per)),
            ceiling.disk_iops.map(|v| v.saturating_mul(per)),
        );
        let egress_ceiling = (
            ceiling
                .egress_mbit_per_sec
                .map(|v| v.saturating_mul(125_000).saturating_mul(per)),
            ceiling
                .egress_packets_per_sec
                .map(|v| v.saturating_mul(per)),
        );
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
            if !fits(asked_bytes, bytes) || !fits(asked_ops, ops) {
                return Err(invalid(format!(
                    "limits.{what} is above the class's ceiling for {vcpus} vCPUs"
                )));
            }
            let bytes = asked_bytes.or(bytes);
            let ops = asked_ops.or(ops);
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

    fn attempt_ids(
        &self,
        tenant: TenantId,
        operation: OperationId,
        nodes: &[NodeKey],
    ) -> Vec<SandboxId> {
        let view = self.nodes.view();
        nodes
            .iter()
            .filter_map(|key| {
                let entry = view.get(&key.node_id)?;
                Some(SandboxId::create_attempt(
                    tenant,
                    operation,
                    key.incarnation,
                    entry.tag,
                ))
            })
            .collect()
    }

    fn ready(
        &self,
        placed: agentrun_cp_placement::engine::Placed,
        served_from: public::ServedFrom,
    ) -> Result<public::Sandbox> {
        let record: internal::NodeSandboxRecord =
            agentrun_internal_api::boundary::from_slice(&placed.record).map_err(|error| {
                ApiError::Unreachable {
                    peer: crate::error::Peer::Node(placed.node.node_id.to_string()),
                    reason: format!("the ready record does not decode: {error}"),
                    location: snafu::location!(),
                }
            })?;
        let view = self.nodes.view();
        let node = view.get(&placed.node.node_id).cloned();
        let address = node.as_ref().map(|n| n.data_plane_address.clone());
        if let Some(node) = &node {
            self.owner.publish(node, &record);
        }
        let mut sandbox = convert::record(&record, address.as_deref())?;
        let ticket = self.tickets.first(placed.sandbox);
        sandbox.served_from = Some(served_from);
        sandbox.connect_ticket = Some(ticket.token);
        sandbox.ticket_expires_at = Some(ticket.expires_at_ms);
        Ok(sandbox)
    }
}

struct ResolvedNetwork {
    native: bool,
    input: internal::NodeNetworkInput,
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

/// Whether a create the placement step did not place left no sandbox: it dispatched nothing, or
/// every attempt it dispatched ended for sure. Only then is its quota charge given back.
pub fn leaves_no_sandbox(why: &Unplaceable) -> bool {
    why.attempts.is_empty()
        || !matches!(
            why.reason,
            Reason::Unplaced(Unplaced::OutcomeAmbiguous)
                | Reason::Failed {
                    class: FailureClass::Ambiguous,
                    ..
                }
                | Reason::Cancelled
        )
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
        Reason::Rejected(code) => invalid(format!("a node refused the create: {code:?}")),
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
