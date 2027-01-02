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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_artifact_format::GuestOperation;
use agentrun_cp_e2b::{Size, Startup};
use agentrun_cp_placement::delivered::Delivered;
use agentrun_cp_placement::engine::{Born, CreateKind, PlaceRequest, Reason, Unplaceable};
use agentrun_cp_placement::nodes::NodeList;
use agentrun_domain::{BootShape, Budget, MemResize, ReturnMargin, TemplatePin, VcpusResize};
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::start_vm::start_vm;
use agentrun_scheduling::{
    DISK, FailureClass, MEMORY, NATIVE_NETWORK_SLOTS, PlacementConstraints, RejectionCode,
    ResourceMeaning, ResourceVector, SANDBOX, TemplateDistance, UnixMs, Unmet, Unplaced, VCPU,
    VirtRequirement, standard_catalog, unmet_trait,
};
use agentrun_telemetry::current_request_id;

use crate::answer::same_shape;
use crate::auth::Auth;
use crate::catalog::Catalog;
use crate::census::{Census, Class};
use crate::clock::Clock;
use crate::config::{ClassLimits, ClassRate, class_rank};
use crate::convert;
use crate::data_disk::DataDisk;
use crate::error::{ApiError, Result};
use crate::fence::{self, Asked};
use crate::metrics::NodeAnswerLabel;
use crate::nodes::{NodeTable, kind_of};
use crate::owner::OwnerResolution;
use crate::placement::Placer;
use crate::policy::TenantCaller;
use crate::profiles::SourceText;
use crate::quota::{Charged, QuotaGate};
use crate::slots;
use crate::targets::{self, Allowed, Memory, Needs, Room};
use crate::tickets::TicketIssue;
use crate::times::{CreateStep, CreateTimes, VersionElsewhere, WarmTake};
use crate::toolkits::Toolkits;

#[path = "version_start.rs"]
mod version_start;
#[path = "wait.rs"]
pub(crate) mod wait;
#[path = "warm.rs"]
pub mod warm;

use wait::{Waited, millis};

/// The most mounts one create declares.
const MOUNTS_MAX: usize = 16;

/// The longest bound of a cached live mount's attributes, in seconds.
const CACHE_SECS_MAX: u32 = 3_600;

/// The most policy versions a selection names, its restrictions and its grants together.
const POLICY_REFERENCES_MAX: usize = 16;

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
    if let Some(live_fs) = &request.live_fs
        && let Some(budget) = live_fs.hold_budget_ms
    {
        if !(1..=HOLD_BUDGET_MAX_MS).contains(&budget) {
            return Err(invalid(format!(
                "live_fs.hold_budget_ms is 1 to {HOLD_BUDGET_MAX_MS}"
            )));
        }
        if live_fs.capture != public::LiveFsCapture::RemountOnResume {
            return Err(invalid(
                "live_fs.hold_budget_ms needs capture: remount_on_resume".to_owned(),
            ));
        }
    }
    Ok(())
}

/// Whether a cell serves the source of mount `i`, and it names what its kind needs.
fn check_source(i: usize, mount: &public::MountDeclaration) -> Result<()> {
    let source = &mount.source;
    let missing = match source.kind {
        // A path of a host is its operator's to give, and a cell's nodes are no tenant's.
        public::MountSourceKind::HostDirectory | public::MountSourceKind::ExternalSocket => {
            return Err(invalid(format!(
                "mounts[{i}].source.kind: a cell mounts no path of a host"
            )));
        }
        public::MountSourceKind::Provider => {
            if mount.cache == Some(true) && source.access == Some(public::MountAccess::SharedWrite)
            {
                return Err(invalid(format!(
                    "mounts[{i}].cache: a shared_write mount is never cached"
                )));
            }
            if let Some(subpath) = &source.subpath {
                agentrun_domain::check_subpath(subpath)
                    .map_err(|error| invalid(format!("mounts[{i}].source.subpath: {error}")))?;
            }
            [
                ("provider", source.provider.is_none()),
                ("volume", source.volume.is_none()),
                ("access", source.access.is_none()),
            ]
            .into_iter()
            .find(|(_, missing)| *missing)
        }
        public::MountSourceKind::Ephemeral => {
            source.size_bytes.is_none().then_some(("size_bytes", true))
        }
        public::MountSourceKind::InBand => None,
    };
    match missing {
        Some((field, _)) => Err(invalid(format!(
            "mounts[{i}].source.{field}: a mount of this kind names it"
        ))),
        None => Ok(()),
    }
}

/// Refuses a create whose lifecycle asks a capture that its live mounts' policy never allows, as
/// its node would once it was placed: a pause at its expiry or once it is idle, and the replica
/// rounds the tenant's policy names.
fn check_captures(
    request: &public::CreateSandboxRequest,
    replica_period_secs: Option<u64>,
) -> Result<()> {
    let Some(live_fs) = &request.live_fs else {
        return Ok(());
    };
    let lifecycle = request.lifecycle.as_ref();
    let expires = lifecycle.and_then(|l| l.on_expiry) == Some(public::ExpiryAction::Pause);
    let idles = lifecycle
        .and_then(|l| l.idle_timeout_secs)
        .is_some_and(|secs| secs > 0);
    let asked = match live_fs.capture {
        // The guest keeps its mounts through a pause; no replica round has it let them go.
        public::LiveFsCapture::RemountOnResume => None,
        _ if expires => Some("lifecycle.on_expiry: pause"),
        _ if idles => Some("lifecycle.idle_timeout_secs"),
        _ => None,
    };
    let asked = asked.or(replica_period_secs.map(|_| "the replication of the tenant's sandboxes"));
    let Some(asked) = asked else {
        return Ok(());
    };
    let reason = match live_fs.capture {
        public::LiveFsCapture::NoCapture => "live_fs_no_capture",
        _ => "live_fs_unattended",
    };
    Err(ApiError::refused(
        PublicCode::NotCapturable,
        format!(
            "{reason}: live_fs.capture {} forbids {asked}",
            live_fs.capture
        ),
    ))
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
    let mut names = std::collections::BTreeSet::new();
    for (i, mount) in request.mounts.iter().flatten().enumerate() {
        if !names.insert(&mount.name) {
            return Err(invalid(format!(
                "mounts[{i}].name: a mount before it has the name {}",
                mount.name
            )));
        }
        if mount.guest_path.is_none() {
            return Err(invalid(format!("mounts[{i}].guest_path: required")));
        }
        check_source(i, mount)?;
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
    let sizes = request
        .mounts
        .iter()
        .flatten()
        .filter(|mount| mount.source.kind == public::MountSourceKind::Ephemeral)
        .filter_map(|mount| mount.source.size_bytes);
    start.scratch_mib = agentrun_domain::scratch_charge_mib(sizes)
        .ok_or_else(|| invalid("mounts: the scratch disks are larger than any volume"))?;
    if mounts.is_none() && live_fs.is_none() {
        return Ok(());
    }
    start.needs.mounts = targets::mount_demands(mounts.as_deref().unwrap_or_default());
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

/// Binds what a create keeps versions of to its start: its data disk as a mount of the node,
/// the rules of its versions, what both take of a node's disk beside the root, and a node that
/// keeps versions.
fn bind_data_disk(start: &mut Start, disk: &DataDisk) -> Result<()> {
    let (mounts, versions) = match &mut start.start {
        internal::NodeStart::NodeBootConfigured(s) => (&mut s.mounts, &mut s.disk_versions),
        internal::NodeStart::NodeBootRegistered(s) => (&mut s.mounts, &mut s.disk_versions),
        internal::NodeStart::NodeRestoreStartupLocal(_)
        | internal::NodeStart::NodeRestoreStartupRegistered(_)
        | internal::NodeStart::NodeRestoreSnapshotConfigured(_)
        | internal::NodeStart::NodeRestoreSnapshotRegistered(_) => {
            return Err(invalid(
                "only a boot takes data_disk: a restored sandbox has the disks of its snapshot",
            ));
        }
    };
    let mounts = mounts.get_or_insert_with(Vec::new);
    if let Some(mount) = &disk.mount {
        mounts.push(mount.clone());
    }
    *versions = Some(disk.versions.clone());
    let sizes = mounts
        .iter()
        .filter(|mount| mount.source.kind == internal::NodeMountSourceKind::Ephemeral)
        .filter_map(|mount| mount.source.size_bytes);
    start.scratch_mib = agentrun_domain::beside_root_mib(sizes, Some(disk.space_bytes))
        .ok_or_else(|| invalid("data_disk: the disks are larger than any volume"))?;
    start.needs.versions = true;
    Ok(())
}

/// The most toolkit mounts one create names.
pub const TOOLKIT_MOUNTS_MAX: usize = 8;

/// The toolkit mounts of `asked`, resolved among `tenant`'s `toolkits`: no toolkit twice, mount
/// *i* at index *i*.
pub fn toolkit_mounts(
    tenant: TenantId,
    asked: &[public::ToolkitMountRequest],
    toolkits: &Toolkits,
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
        let (stored, digest, size_bytes) = toolkits.usable(tenant, &mount.toolkit)?;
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

/// The path check of a create's guest paths: its toolkit mounts, its export path, its live mounts
/// and the placeholders of the slots it leaves open; none reserved, no two equal or nested.
fn check_start_paths(
    mounts: &[internal::NodeToolkitMount],
    request: &public::CreateSandboxRequest,
    slots: &agentrun_domain::MountSlots,
) -> Result<()> {
    let live = request.mounts.as_deref().unwrap_or_default();
    let open = slots
        .as_slice()
        .iter()
        .filter(|slot| live.iter().all(|mount| mount.name != slot.name().as_str()));
    let texts = mounts
        .iter()
        .map(|m| m.path.as_str())
        .chain(request.exports.as_deref())
        .chain(request.data_disk.as_ref().map(|disk| disk.path.as_str()))
        .chain(live.iter().filter_map(|m| m.guest_path.as_deref()))
        .chain(open.filter_map(|slot| Some(slot.guest_path()?.as_str())));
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
pub const WORKLOAD_MAX_BYTES: usize = agentrun_domain::WORKLOAD_BYTES_MAX;

const MIB: u64 = 1 << 20;

/// What a create resolves its defaults from.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateSettings {
    /// The cell's wait budget: how long a create may wait for a node and a guest. A caller waits
    /// this and what its start is known to need, at most and where it names no wait.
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
    /// The network of a create that names none and that no profile of its tenant gives one.
    pub default_network: public::NetworkInput,
    /// Each class's limits.
    pub classes: BTreeMap<String, ClassLimits>,
    /// How far a node's clock may be from this replica's: how long past its budget a create may
    /// still start at a node.
    pub clock_skew_allowance: Duration,
}

/// The one shape a guest of the version `record` boots at, where its firmware fits no other.
fn only_shape(record: &internal::StoreTemplateRecord) -> Option<&internal::TemplateVmShape> {
    match &record.runtime.as_ref()?.boot {
        internal::TemplateRuntimeBoot::TemplateFirmwareBoot(boot) => boot.vm_shape.as_ref(),
        internal::TemplateRuntimeBoot::TemplateKernelBoot(_) => None,
    }
}

/// Whether the version `record` boots firmware from a whole disk, and no kernel over layers.
pub(crate) fn boots_firmware(record: &internal::StoreTemplateRecord) -> bool {
    record.runtime.as_ref().is_some_and(|runtime| {
        matches!(
            runtime.boot,
            internal::TemplateRuntimeBoot::TemplateFirmwareBoot(_)
        )
    })
}

impl CreateSettings {
    /// The vCPUs and the memory of a boot that names `vcpus` and `mem_mib`: the defaults where it
    /// names none, and for a version that boots at one shape that shape, with a refusal of any
    /// other. The node refuses it too, after the create was charged and placed.
    pub fn boot_shape(
        &self,
        record: Option<&internal::StoreTemplateRecord>,
        vcpus: Option<u32>,
        mem_mib: Option<u64>,
    ) -> Result<(u32, u64)> {
        let shape = match record.and_then(only_shape) {
            None => (
                vcpus.unwrap_or(self.default_vcpus),
                mem_mib.unwrap_or(self.default_mem_mib),
            ),
            Some(only) => {
                if vcpus.is_some_and(|vcpus| vcpus != only.vcpus)
                    || mem_mib.is_some_and(|mem_mib| mem_mib != only.memory_mib)
                {
                    return Err(unsupported(format!(
                        "the template boots at one shape, {} vCPUs and {} MiB",
                        only.vcpus, only.memory_mib
                    )));
                }
                (only.vcpus, only.memory_mib)
            }
        };
        match shape {
            (0, _) | (_, 0) => Err(invalid("a sandbox has at least one vCPU and 1 MiB")),
            shape => Ok(shape),
        }
    }

    /// A number that is the same exactly where a create that names nothing means the same: 48 bits
    /// of a digest over the defaults and the classes, so that a gauge holds it exactly. The
    /// replicas of a cell are compared by it.
    pub fn fingerprint(&self) -> i64 {
        use sha2::Digest;
        let said = serde_json::json!({
            "vcpus": self.default_vcpus,
            "mem_mib": self.default_mem_mib,
            "disk_mib": self.default_disk_mib,
            "ttl_secs": self.default_ttl_secs,
            "resizable_vcpus_max": self.resizable_vcpus_max,
            "network": self.default_network,
            "classes": self.classes,
        });
        let digest = sha2::Sha256::digest(said.to_string().as_bytes());
        digest
            .iter()
            .take(6)
            .fold(0, |number, byte| number << 8 | i64::from(*byte))
    }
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

/// The default network of a deployment that configures none: native egress, adapter profile 1,
/// `http_tls_sni` inspection, an empty selection.
pub fn default_network() -> public::NetworkInput {
    public::NetworkInput {
        egress_mode: public::EgressMode::Native,
        adapter_profile_version: agentrun_domain::ADAPTER_PROFILE_VERSION,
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

/// The least of a caller's wait a create is still placed with, once a take has used the rest.
const PLACE_WAIT_MIN: Duration = Duration::from_secs(1);

fn no_time_left() -> ApiError {
    ApiError::refused(
        PublicCode::CapacityUnavailable,
        "no time is left to place the create",
    )
}

/// What `read` answers within `share` of a create's wait, else the retryable refusal of a
/// dependency that did not answer.
async fn answered_within<T>(share: Duration, read: impl Future<Output = Result<T>>) -> Result<T> {
    match tokio::time::timeout(share, read).await {
        Ok(answer) => answer,
        Err(_) => Err(ApiError::refused(
            PublicCode::CapacityUnavailable,
            "what the create starts from could not be read in time",
        )),
    }
}

/// Refuses a size above the tenant's plan.
fn check_plan(policy: &internal::TenantPolicy, vcpus: u32, mem_mib: u64) -> Result<()> {
    if vcpus > policy.sandbox_vcpus_max || mem_mib > policy.sandbox_mem_mib_max {
        return Err(invalid(format!(
            "a sandbox of the tenant has at most {} vCPUs and {} MiB",
            policy.sandbox_vcpus_max, policy.sandbox_mem_mib_max
        )));
    }
    Ok(())
}

/// Refuses a selection that names more than [`POLICY_REFERENCES_MAX`] policy versions.
fn check_references(selection: &public::NetworkPolicySelection) -> Result<()> {
    let named = selection.restrictions.len() + selection.grants.as_ref().map_or(0, Vec::len);
    if named > POLICY_REFERENCES_MAX {
        return Err(invalid(format!(
            "network.policy: a selection names at most {POLICY_REFERENCES_MAX} policy versions"
        )));
    }
    Ok(())
}

fn checked_dns(dns: &public::NetworkDns) -> Result<Vec<std::net::SocketAddr>> {
    let servers = dns.servers.iter();
    agentrun_domain::check_dns_servers(servers.map(|server| (server.address.as_str(), server.port)))
        .map_err(|e| invalid(e.to_string()))
}

/// What a node must reach for a sandbox that asks `servers` for its names: a server is asked over
/// its own family. A sandbox that names none asks the node's resolver, which every node has.
fn network_needs(servers: &[std::net::SocketAddr]) -> Vec<internal::NodeNetworkRequirement> {
    let mut needs: Vec<_> = servers
        .iter()
        .map(|server| match server.ip().to_canonical() {
            std::net::IpAddr::V4(_) => internal::NodeNetworkRequirement::EgressConnectV4,
            std::net::IpAddr::V6(_) => internal::NodeNetworkRequirement::EgressConnectV6,
        })
        .collect();
    needs.sort_unstable();
    needs.dedup();
    needs
}

/// Refuses a network no node could run, by what it says alone: its shape, its DNS servers, the
/// count of the policies it names and its inline policy.
pub fn check_network(network: &public::NetworkInput) -> Result<()> {
    let egress = agentrun_domain::parse_egress_mode(&network.egress_mode.to_string());
    egress
        .and_then(|mode| {
            agentrun_domain::GuestNetworkShape::requested(mode, network.adapter_profile_version)
        })
        .map_err(|e| invalid(format!("network: {e}")))?;
    network.dns.as_ref().map(checked_dns).transpose()?;
    check_references(&network.policy)?;
    inline_digest(&network.policy).map(|_| ())
}

/// Refuses a default network no create could run under. It is every tenant's, so it names no
/// policy version, which belongs to one.
pub fn check_default_network(network: &public::NetworkInput) -> Result<()> {
    let named =
        network.policy.restrictions.len() + network.policy.grants.as_ref().map_or(0, Vec::len);
    if named > 0 {
        return Err(ApiError::config(
            "api_server.default_network.policy: a policy version belongs to one tenant; the default holds an inline policy",
        ));
    }
    check_network(network)
        .map_err(|error| ApiError::config(format!("api_server.default_network: {error}")))
}

/// The digest of a selection's inline policy, which must be a policy document.
fn inline_digest(selection: &public::NetworkPolicySelection) -> Result<Option<String>> {
    let Some(document) = &selection.inline else {
        return Ok(None);
    };
    let bytes = serde_json::to_vec(document).map_err(|error| ApiError::Encode {
        what: "inline policy",
        error,
        location: snafu::location!(),
    })?;
    let parsed = agentrun_network_policy::PolicyDocument::from_json(&bytes)
        .map_err(|e| invalid(format!("network.policy.inline: {e}")))?;
    Ok(Some(parsed.digest().to_string()))
}

/// Refuses an environment that a guest would not take, or that no start carries.
pub(crate) fn check_env(env: &std::collections::HashMap<String, String>) -> Result<()> {
    agentrun_domain::check_env(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .map_err(|e| invalid(e.to_string()))?;
    let encoded = serde_json::to_vec(env)
        .map_err(|error| ApiError::Encode {
            what: "env",
            error,
            location: snafu::location!(),
        })?
        .len();
    if encoded > agentrun_domain::ENV_ENCODED_BYTES_MAX {
        return Err(invalid(format!(
            "env: {encoded} bytes as JSON, where escapes count, and at most {}",
            agentrun_domain::ENV_ENCODED_BYTES_MAX
        )));
    }
    Ok(())
}

/// When the guest gives back its idle caches, as the node is asked it: checked, its figures
/// filled, and absent where the create asks for nothing.
fn idle_reclaim_of(
    asked: Option<&public::SandboxIdleReclaimRequest>,
) -> Result<Option<internal::SandboxIdleReclaimRequest>> {
    let Some(asked) = asked else {
        return Ok(None);
    };
    let checked = agentrun_domain::IdleReclaimAsk::checked(
        asked.after_secs,
        asked.min_growth_mib,
        asked.max_cpu_millicores,
    )
    .map_err(|error| invalid(error.to_string()))?;
    Ok(checked.map(|ask| internal::SandboxIdleReclaimRequest {
        after_secs: ask.after_secs(),
        min_growth_mib: Some(ask.min_growth_mib()),
        max_cpu_millicores: Some(ask.max_cpu_millicores()),
    }))
}

/// Refuses an ask for a guest's idle caches where the guests of `runtime` give none back: the
/// node's refusal, which comes back through the placement, would name no field.
fn check_guest_rests(runtime: Option<&internal::TemplateRuntime>) -> Result<()> {
    use internal::template_platform::Os;
    let Some(runtime) = runtime else {
        return Ok(());
    };
    match runtime.platform.os {
        Os::Linux | Os::Android => Ok(()),
        Os::Windows | Os::Macos => Err(unsupported(
            "idle_reclaim: a Windows or macOS guest gives back no caches while it rests",
        )),
    }
}

/// Why a cell refuses a data disk and the calls of disk versions.
/// Every rule of a create that its request alone decides, before anything is read or charged. A
/// refusal names the field.
fn check_request(request: &public::CreateSandboxRequest) -> Result<()> {
    // Each field is named: a new one does not compile until somebody decides who honours it.
    let public::CreateSandboxRequest {
        // Resolved by `CreateBoundary::start`, and narrowed by `narrowed_sources`.
        source: _,
        // Read by `CreateBoundary::covering_profile`.
        delivery: _,
        // Read by `CreateBoundary::create_as`, and carried to the node.
        restart_application: _,
        // Resolved by `CreateBoundary::lifecycle`, `class` and `limits`.
        lifecycle,
        class: _,
        limits: _,
        network,
        labels,
        env,
        timeout_secs,
        // Bound to the version's slots, then by `bind_mounts`.
        mounts,
        live_fs: _,
        // Bound by `CreateBoundary::bind_toolkits`.
        toolkits,
        exports: _,
        // Carried to the node, which checks them.
        diagnostics: _,
        memory_guard: _,
        // Read by `idle_reclaim_of`, and carried to the node.
        idle_reclaim: _,
        source_policy,
        // Bound by `data_disk::of_request`, with the tenant's policy.
        data_disk: _,
        disk_versions: _,
    } = request;
    if *timeout_secs == Some(0) {
        return Err(invalid("timeout_secs is at least 1"));
    }
    if source_policy.is_some() {
        return Err(unsupported(
            "source_policy: no node keeps a start off a class of source; a snapshot restore's remote_memory and root narrow what it reads",
        ));
    }
    if mounts.as_ref().is_some_and(|m| m.len() > MOUNTS_MAX) {
        return Err(invalid(format!(
            "a create declares at most {MOUNTS_MAX} mounts"
        )));
    }
    agentrun_domain::check_toolkit_mounts(toolkits.as_ref().map_or(0, Vec::len))
        .map_err(|e| invalid(e.to_string()))?;
    if let Some(labels) = labels {
        agentrun_domain::check_labels(labels.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .map_err(|e| invalid(e.to_string()))?;
    }
    if let Some(env) = env {
        check_env(env)?;
    }
    if let Some(ttl) = lifecycle.as_ref().and_then(|l| l.ttl_secs) {
        agentrun_domain::TtlSecs::new(ttl).map_err(|e| invalid(e.to_string()))?;
    }
    if let Some(network) = network {
        check_network(network)?;
    }
    Ok(())
}

/// The memory backends and root realizations a create's start may use: what a restore of a named
/// snapshot names of the tenant's, else all of the tenant's. Any other start that names a root or
/// a memory backend is refused, and so is a member the tenant's policy does not allow.
fn narrowed_sources(
    policy: &internal::TenantPolicy,
    source: &public::CreateSource,
) -> Result<(
    Vec<internal::RemoteMemoryBackend>,
    Vec<internal::RootfsRealization>,
)> {
    let (memory, root) = match source {
        public::CreateSource::BootSource(_) => (None, None),
        public::CreateSource::RestoreSource(restore) => {
            let (memory, root) = (&restore.remote_memory, &restore.root);
            if matches!(restore.from, public::RestoreFrom::StartupRestore(_))
                && (memory.is_some() || root.is_some())
            {
                return Err(invalid(
                    "source.remote_memory and source.root are of a restore of a named snapshot",
                ));
            }
            (memory.as_deref(), root.as_deref())
        }
    };
    narrowed(policy, memory, root)
}

/// The memory backends and root realizations of `policy`, or the members of them a request names;
/// a member the policy does not allow is refused by name, never left out.
pub(crate) fn narrowed(
    policy: &internal::TenantPolicy,
    memory: Option<&[public::RemoteMemoryBackend]>,
    root: Option<&[public::RootfsRealization]>,
) -> Result<(
    Vec<internal::RemoteMemoryBackend>,
    Vec<internal::RootfsRealization>,
)> {
    let memory: Option<Vec<internal::RemoteMemoryBackend>> = memory
        .map(|asked| same_shape("remote memory", &asked))
        .transpose()?;
    let root: Option<Vec<internal::RootfsRealization>> =
        root.map(|asked| same_shape("root", &asked)).transpose()?;
    let refused = |e: agentrun_domain::DomainError| invalid(e.to_string());
    Ok((
        agentrun_domain::narrowed(&policy.remote_memory, memory.as_deref(), "remote_memory")
            .map_err(refused)?,
        agentrun_domain::narrowed(&policy.rootfs, root.as_deref(), "root").map_err(refused)?,
    ))
}

/// A start the boundary resolved: what the node runs, and what placement must know of it.
#[derive(Clone, Debug)]
struct Start {
    start: internal::NodeStart,
    vcpus: u32,
    mem_mib: u64,
    disk_mib: u64,
    /// What the scratch disks that the request declares take of a node's disk beside the root.
    scratch_mib: u64,
    served_from: public::ServedFrom,
    needs: Needs,
    /// The version it starts from; none for a bare name's, which the node resolves.
    template: Option<Arc<internal::StoreTemplateRecord>>,
}

/// What a create that names a template version alone starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Begin {
    /// A restore, or a boot and why.
    pub startup: Startup,
    /// The size it starts at; none where the checkpoint does not state it.
    pub size: Option<Size>,
    /// Whether the version boots as well.
    pub boots: bool,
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

    /// The templates, policies and toolkits a create reads.
    pub fn catalog(&self) -> &Arc<Catalog> {
        &self.catalog
    }

    /// The placement step.
    pub fn placer(&self) -> &Arc<dyn Placer> {
        &self.placer
    }

    /// The nodes that take creates of a tenant of `policy` now, by what they can run; none where
    /// this replica hears no node.
    pub fn census(&self, policy: &internal::TenantPolicy) -> Option<Census> {
        let virt = crate::policy::virt_of(policy);
        Census::of(
            self.nodes.view().nodes().map(|node| &**node),
            &self.placer.node_facts(),
            virt,
        )
    }

    /// Counts the prepared templates that some node class of the cell restores no checkpoint of:
    /// what new hardware or a new VMM left behind. None where this replica hears no node.
    pub fn uncovered_templates(&self) -> Option<usize> {
        let census = Census::of(
            self.nodes.view().nodes().map(|node| &**node),
            &self.placer.node_facts(),
            VirtRequirement::Any,
        )?;
        Some(census.uncovered(&self.catalog.names().prepared()))
    }

    /// Creates a sandbox for `caller` and answers its record once the guest is ready.
    pub async fn create(
        self: &Arc<Self>,
        caller: &TenantCaller,
        request: public::CreateSandboxRequest,
    ) -> Result<public::Sandbox> {
        let mut times = CreateTimes::arrival();
        let created = self
            .create_as(caller, request, warm::CreateMode::default(), &mut times)
            .await;
        let answer = match created {
            Ok(Created::Sandbox(sandbox)) => Ok(*sandbox),
            Ok(Created::Stock(_)) => Err(ApiError::refused(
                PublicCode::Internal,
                "a create that builds no stock answered stock",
            )),
            Err(error) => Err(error),
        };
        times.answered(
            answer
                .as_ref()
                .map(|sandbox| sandbox.served_from.unwrap_or(public::ServedFrom::Template)),
        );
        answer
    }

    /// [`Self::create`] as `mode` says: an ordinary create (which takes stock first where it can),
    /// or a build of warm stock under its operation and key.
    async fn create_as(
        self: &Arc<Self>,
        caller: &TenantCaller,
        mut request: public::CreateSandboxRequest,
        mode: warm::CreateMode,
        times: &mut CreateTimes,
    ) -> Result<Created> {
        let policy = &caller.policy;
        check_request(&request)?;
        check_captures(&request, policy.replica_period_secs)?;
        let arrival_ms = self.clock.unix_ms();
        let asked = request.timeout_secs.map(Duration::from_secs);
        let ceiling = Duration::from_secs(self.settings.wait_ceiling_secs);
        let waited = Waited::begin(asked.map_or(ceiling, |asked| asked.min(ceiling)));
        // Decided first, and by the tenant and the source alone: the network of a create never
        // depends on whether stock could serve it.
        let input = match (&request.network, &mode.profile) {
            (Some(network), _) => network.clone(),
            (None, Some(profile)) => profile
                .network()?
                .unwrap_or(&self.settings.default_network)
                .clone(),
            (None, None) => self.network_of(caller.tenant, &request.source)?,
        };
        let (remote_memory, rootfs) = narrowed_sources(policy, &request.source)?;
        let mut start =
            answered_within(waited.share(), self.start(caller, &request, &input)).await?;
        let slots = slots::of_version(&start.start, start.template.as_deref())?;
        if mode.warm.is_none() {
            slots::bind(&slots, request.mounts.as_mut())?;
        }
        bind_mounts(&mut start, &request)?;
        let data_disk = crate::data_disk::of_request(caller.tenant, policy, &request)?;
        if let Some(disk) = &data_disk {
            bind_data_disk(&mut start, disk)?;
            self.send_to_version(caller.tenant, &mut start, disk, &waited)
                .await?;
        }
        if mode.warm.is_some() {
            start.needs.mounts = slots::stock_demand(&slots);
        }
        answered_within(
            waited.share(),
            self.bind_toolkits(caller.tenant, &mut start, &request, &slots),
        )
        .await?;
        let restart = request.restart_application == Some(true);
        if restart && start.template.is_some() && wait::application_of(&start.start).is_none() {
            return Err(invalid(
                "restart_application: the template declares no application",
            ));
        }
        times.enter(CreateStep::Prepare);
        // The start is known, and so is what it needs beyond the cell's wait budget.
        let ceiling = ceiling.saturating_add(wait::start_allowance(&start.start, restart));
        let waited = waited.of(asked.map_or(ceiling, |asked| asked.min(ceiling)));
        if let Some(spec) = &mode.warm {
            warm::set_warm(&mut start.start, spec.clone())?;
        }
        check_plan(policy, start.vcpus, start.mem_mib)?;
        let class = self.class(policy, request.class)?;
        let limits = self.limits(&class, start.vcpus, request.limits.as_ref())?;
        if let Some(spec) = &mode.warm {
            self.check_restored_stock(
                &start.start,
                spec,
                &class,
                &limits,
                mode.profile.as_deref(),
                &input,
            )?;
        }
        let lifecycle = self.lifecycle(request.lifecycle.as_ref())?;
        let network =
            answered_within(waited.share(), self.network(caller.tenant, policy, &input)).await?;
        if let Some(disk) = &data_disk {
            self.past_a_full_node(caller.tenant, &mut start, disk, network.native, &waited)
                .await?;
        }
        let labels = request.labels.clone().unwrap_or_default();
        let timeout_ms = millis(waited.total());
        let time_left = || {
            let spent_ms = millis(waited.spent());
            Budget::for_create(timeout_ms, spent_ms, self.settings.margin)
                .map(|budget| (budget, spent_ms))
                .map_err(|_| no_time_left())
        };
        let (mut budget, mut spent_ms) = time_left()?;
        let idle_reclaim = idle_reclaim_of(request.idle_reclaim.as_ref())?;
        let runtime = (start.template.as_deref()).and_then(|record| record.runtime.as_ref());
        if idle_reclaim.is_some() {
            check_guest_rests(runtime)?;
        }
        let guests = crate::guests::profile_of(runtime);
        if mode.warm.is_some() {
            crate::guests::admit(guests, GuestOperation::WarmStart)?;
        }
        crate::guests::check_create(guests, &request, &lifecycle)?;
        let mut workload = internal::NodeWorkload {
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
                // One that is turned off asks nothing of the node.
                .filter(|d| d.enabled)
                .map(|d| same_shape("diagnostics", d))
                .transpose()?,
            memory_guard: request
                .memory_guard
                .as_ref()
                .map(|m| same_shape("memory guard", m))
                .transpose()?,
            idle_reclaim,
            remote_memory,
            rootfs,
            // A disk that keeps versions stays on its node: nothing of the sandbox is archived,
            // now or later, and a pause that would archive it is refused by name.
            archive_target: match data_disk {
                Some(_) => internal::ArchiveTarget::None,
                None => policy.archive_target,
            },
            archive_after_secs: match data_disk {
                Some(_) => None,
                None => crate::pause::own_pause_delay(policy),
            },
            replica_period_secs: policy.replica_period_secs,
            env: request.env.clone(),
        };
        let mut operation = mode.operation.unwrap_or_else(OperationId::new_create);
        let covering = match &mode.warm {
            Some(_) => None,
            None => self.covering_profile(caller.tenant, &request, &start),
        };
        times.runs_as(operation);
        if covering.is_none() {
            times.take(self.uncovered(caller.tenant));
        }
        let plan = covering.as_ref().and_then(|profile| {
            self.take_plan(
                caller, &request, &start, profile, &input, &workload, operation,
            )
            .map(|plan| (profile, plan))
        });
        if let Some((profile, plan)) = &plan {
            times.enter(CreateStep::Take);
            match self.take_first(caller, profile, plan, waited.left()).await {
                warm::TakeEnd::Taken(sandbox, tier) => {
                    times.take(tier);
                    return Ok(Created::Sandbox(sandbox));
                }
                warm::TakeEnd::NotTaken(why) => times.take(why),
                // Its node may hold a sandbox of the take, which is looked for by the take's
                // operation and killed: the create goes on under one of its own, so what it
                // starts on the same node is never taken for the take's.
                warm::TakeEnd::Unanswered => {
                    times.take(WarmTake::Unanswered);
                    let take = std::mem::replace(&mut operation, OperationId::new_create());
                    times.runs_as(operation);
                    tracing::info!(%take, %operation, "a take went unanswered; the create goes on under an operation of its own");
                }
                warm::TakeEnd::Forbidden(error) => return Err(error),
            }
            times.enter(CreateStep::Prepare);
            // A take that restarted an application may have used the caller's time.
            if restart && waited.left() < PLACE_WAIT_MIN {
                return Err(no_time_left());
            }
        }
        // A create that stock serves needs none of what follows. One whose data disk begins as a
        // version is placed a second time where a node says that the version is not there: never
        // more than that, and in the time of the first.
        let mut second = (data_disk.as_ref())
            .and_then(|disk| Some((disk, disk.may_be_elsewhere()?)))
            .filter(|_| !version_start::has_record(&start));
        let mut named = Vec::new();
        let mut was_placed = false;
        loop {
            if std::mem::replace(&mut was_placed, true) {
                (budget, spent_ms) = time_left()?;
                workload.budget_ms = budget.as_ms();
                workload.start = start.start.clone();
                operation = OperationId::new_create();
                times.runs_as(operation);
            }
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
                // Each part of a start is held to its own bound where it enters the system, so this
                // is the last net.
                return Err(invalid(format!(
                    "the start is larger than {} KiB",
                    WORKLOAD_MAX_BYTES >> 10
                )));
            }
            let mut needs = start.needs.clone();
            needs.network = targets::named(&workload.network.required_capabilities);
            let constraints = needs
                .constraints(Allowed {
                    virt: crate::policy::virt_of(policy),
                    remote_memory: &workload.remote_memory,
                    // A boot lays its root out of the template's files, whichever way.
                    rootfs: match start.needs.memory {
                        Some(_) => &workload.rootfs,
                        None => &[],
                    },
                })?
                .normalize()
                .map_err(|e| invalid(format!("the placement constraints: {e}")))?;
            let (resources, meanings) = self.resources(&start, network.native)?;
            targets::check_nodes(&constraints, &self.nodes.view(), &self.placer.node_facts())?;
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
                queue_until: UnixMs(
                    arrival_ms
                        .saturating_add(self.settings.wait_ceiling_secs.saturating_mul(1_000)),
                ),
                request: resources,
                meanings,
                constraints,
                workload: encoded,
                kind,
            };
            // Asked again by the placement, which decides. A charge taken for a create it refuses
            // costs two calls, and counts against the creates beside it until it is given back.
            times.enter(CreateStep::Quota);
            if let Err(why) = self.placer.admits(caller.tenant) {
                times.not_placed(&why);
                return Err(refusal(&why));
            }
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
            times.enter(CreateStep::Place);
            let placed = tokio::select! {
                biased;
                placed = self.placer.place(place, waited.left()) => placed,
                record = self.node_fails(
                    caller.tenant, &start, second, operation, network.native, &waited,
                ) => {
                    // The placement was dropped: nothing more is sent for this operation, and
                    // where nothing was, nothing of it is anywhere.
                    if !self.placer.is_sent(operation) {
                        charge.give_back();
                    }
                    tracing::info!(%operation, "a create leaves the node of its disk version, which can take nothing, for another one");
                    if let Some((disk, _)) = second.take() {
                        let why = VersionElsewhere::NoRoom;
                        version_start::from_record(&mut start, disk, *record, why)
                            .map_err(|error| error.with_sandbox_ids(named.clone()))?;
                    }
                    continue;
                }
            };
            times.enter(CreateStep::Answer);
            let why = match placed {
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
                    times.take(WarmTake::Offered);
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
            times.not_placed(&why.reason);
            let attempts = self.attempt_ids(caller.tenant, operation, &why);
            named.extend(&attempts);
            if why.leaves_no_sandbox() {
                charge.give_back();
            } else {
                charge.failed(&attempts);
            }
            // What a node said of it is told here alone: its text may name a path of the host, a
            // format of the fleet or a provider's address.
            tracing::info!(
                %operation,
                request_id = current_request_id().map(tracing::field::display),
                reason = ?why.reason,
                nodes = ?why.attempts,
                "a create was not placed"
            );
            let Some((disk, version)) = second
                .take()
                .filter(|_| version_start::is_not_here(&why.reason))
            else {
                return Err(refusal(&why.reason).with_sandbox_ids(named));
            };
            self.once_more(caller.tenant, &mut start, disk, version, &waited)
                .await
                .map_err(|error| error.with_sandbox_ids(named.clone()))?;
        }
    }

    /// The network a create of `source` by `tenant` runs under when it names none: that of the
    /// tenant's warm profile whose source is written the same, else the deployment's default.
    /// Nothing else of the create is asked.
    pub fn network_of(
        &self,
        tenant: TenantId,
        source: &public::CreateSource,
    ) -> Result<public::NetworkInput> {
        let written = SourceText::of_create(source).and_then(|text| {
            let view = self.warm.as_ref()?.policies.view()?;
            view.warm().written(tenant, &text).cloned()
        });
        if let Some(profile) = written
            && let Some(network) = profile.network()?
        {
            tracing::debug!(%tenant, profile = %profile.profile.id, "a create's network is its profile's");
            return Ok(network.clone());
        }
        Ok(self.settings.default_network.clone())
    }

    /// What a create of `record` that names no network and no size starts from, where `restore` is
    /// the restore of a startup checkpoint of it by the name its caller wrote.
    pub fn startup_of(
        &self,
        caller: &TenantCaller,
        record: &internal::StoreTemplateRecord,
        restore: &public::CreateSource,
    ) -> Result<Begin> {
        let boots = !carries_source_memory(record);
        let boot = |startup| {
            let size = self.settings.boot_shape(Some(record), None, None)?;
            Ok(Begin {
                startup,
                size: Some(Size {
                    vcpus: size.0,
                    mem_mib: size.1,
                }),
                boots,
            })
        };
        if !has_ready_startup(record) {
            return boot(Startup::Unprepared);
        }
        let shape = guest_shape(&self.network_of(caller.tenant, restore)?)?;
        match self.live_startup(caller, record, &shape) {
            Ok((_, ready)) => Ok(Begin {
                startup: Startup::Restorable,
                size: ready
                    .vcpus
                    .zip(ready.mem_mib)
                    .map(|(vcpus, mem_mib)| Size { vcpus, mem_mib }),
                boots,
            }),
            Err(NoStartup::Shape { .. }) => boot(Startup::OtherNetwork),
            Err(NoStartup::Kind(_) | NoStartup::NoNode) => boot(Startup::NoNode),
            Err(NoStartup::NeverPrepared | NoStartup::NotReady) => boot(Startup::Unprepared),
        }
    }

    /// [`pick_startup`], of a checkpoint that a node of the cell restores now. Where no node takes
    /// creates nothing is known: a restore waits for one as a boot does.
    fn live_startup(
        &self,
        caller: &TenantCaller,
        record: &internal::StoreTemplateRecord,
        shape: &internal::GuestNetworkShape,
    ) -> std::result::Result<
        (internal::TemplateStartup, internal::ReadyArtifactDescriptor),
        NoStartup,
    > {
        let virt = crate::policy::virt_of(&caller.policy);
        let facts = self.placer.node_facts();
        let stock = |startup: &_| self.stock_restored_from(caller, startup);
        let (startup, ready) = pick_startup(record, shape, virt, || facts.clone(), stock)?;
        let asked = Memory::of_ready(&ready).asks(virt);
        if facts.takes_creates() && !facts.any_placeable(&asked) {
            return Err(NoStartup::NoNode);
        }
        Ok((startup, ready))
    }

    /// The network of a create that names none.
    pub fn default_network(&self) -> &public::NetworkInput {
        &self.settings.default_network
    }

    /// Binds a create's toolkit mounts and export path to its start: each toolkit the caller's
    /// and ready, mount *i* at index *i*. The guest paths are checked with those of its other
    /// mounts, or for those alone.
    async fn bind_toolkits(
        &self,
        tenant: TenantId,
        start: &mut Start,
        request: &public::CreateSandboxRequest,
        slots: &agentrun_domain::MountSlots,
    ) -> Result<()> {
        let asked = request.toolkits.as_deref().unwrap_or_default();
        if asked.is_empty() && request.exports.is_none() {
            return check_start_paths(&[], request, slots);
        }
        let ids: Vec<&str> = asked.iter().map(|mount| mount.toolkit.as_str()).collect();
        let toolkits = self.catalog.toolkits().with(tenant, &ids).await?;
        let mounts = toolkit_mounts(tenant, asked, &toolkits)?;
        check_start_paths(&mounts, request, slots)?;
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
        network: &public::NetworkInput,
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
                            scratch_mib: 0,
                            served_from: public::ServedFrom::Snapshot,
                            // The node resolves the checkpoint, so nothing is known of it here.
                            needs: Needs::default(),
                            template: None,
                        })
                    }
                    (public::RestoreFrom::StartupRestore(_), registered) => {
                        let pin = registered
                            .registered()
                            .map_err(|e| invalid(format!("template: {e}")))?;
                        self.startup_start(caller, network, &pin).await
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
        let record = self.catalog.snapshot(caller.tenant, snapshot).await?;
        if record.kind != internal::ArtifactKind::Snapshot || record.recovery.is_some() {
            return Err(ApiError::refused(
                PublicCode::NotFound,
                "the snapshot is not the caller's to read",
            ));
        }
        let ready = convert::ready_descriptor(&record).ok_or_else(|| {
            ApiError::refused(PublicCode::SnapshotNotReady, "the snapshot is not ready")
        })?;
        // A restored guest has the size it was captured with, whatever the replica's defaults are:
        // a record that does not state it charges and places the wrong sandbox.
        let (Some(vcpus), Some(mem_mib), Some(disk_mib)) =
            (record.vcpus, record.mem_mib, record.disk_mib)
        else {
            tracing::error!(%snapshot, "a ready snapshot's record does not state its size");
            return Err(ApiError::refused(
                PublicCode::SnapshotNotRestorable,
                "the snapshot's record does not state its size",
            ));
        };
        let memory = Memory::of_ready(&ready);
        let source = internal::AuthorizedArtifactDescriptor {
            kind: internal::AuthorizedArtifactKind::Ready,
            sealed: None,
            committed: None,
            ready: Some(ready.clone()),
            held: None,
        };
        let mut registered_template = None;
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
                let start = internal::NodeStart::NodeRestoreSnapshotRegistered(
                    internal::NodeRestoreSnapshotRegistered {
                        kind: internal::node_restore_snapshot_registered::Kind::RestoreSnapshotRegistered,
                        registered: registered_ref(&template),
                        source,
                        application: template.start.clone(),
                        mounts: None,
                        live_fs: None,
                    },
                );
                registered_template = Some(template);
                start
            }
        };
        Ok(Start {
            start,
            vcpus,
            mem_mib,
            disk_mib,
            scratch_mib: 0,
            served_from: public::ServedFrom::Snapshot,
            needs: Needs {
                template: registered_template
                    .as_deref()
                    .map(artifact_of)
                    .transpose()?,
                origin: targets::one_origin(Some(&ready), registered_template.as_deref())?,
                memory: Some(memory),
                ..Needs::default()
            },
            template: registered_template,
        })
    }

    /// A create by restore of a registered template's startup checkpoint: the version the pin
    /// resolves to, and of its ready checkpoints under the create's guest network shape the one
    /// whose node class the most nodes of the table restore, the newest among equals. The size
    /// is the checkpoint's; placement takes a node of its class.
    async fn startup_start(
        &self,
        caller: &TenantCaller,
        wanted: &public::NetworkInput,
        pin: &agentrun_domain::RegisteredPin,
    ) -> Result<Start> {
        let shape = guest_shape(wanted)?;
        let mut record = self.startup_version(caller.tenant, pin).await?;
        let virt = crate::policy::virt_of(&caller.policy);
        let stock = |startup: &_| self.stock_restored_from(caller, startup);
        let facts = || self.placer.node_facts();
        let mut picked = pick_startup(&record, &shape, virt, facts, stock);
        if matches!(picked, Err(NoStartup::Shape { .. } | NoStartup::Kind(_))) {
            record = self
                .catalog
                .stored(caller.tenant, pin.name(), &record)
                .await?;
            picked = pick_startup(&record, &shape, virt, facts, stock);
        }
        let (startup, ready) = picked.map_err(|none| none.refusal(&record))?;
        let needs = Needs {
            template: Some(artifact_of(&record)?),
            origin: targets::one_origin(Some(&ready), Some(&record))?,
            memory: Some(Memory::of_ready(&ready)),
            ..Needs::default()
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
            scratch_mib: 0,
            served_from: public::ServedFrom::Snapshot,
            needs,
            template: Some(record),
        })
    }

    /// The version a startup restore of `pin` takes: the version it names, else the highest
    /// version with a ready startup checkpoint `reader` may read. A name with none prepared is
    /// refused with its latest version, the one to prepare. That a version has none is final for the
    /// caller, so the store says it and not what this replica holds.
    async fn startup_version(
        &self,
        reader: TenantId,
        pin: &agentrun_domain::RegisteredPin,
    ) -> Result<Arc<internal::StoreTemplateRecord>> {
        let prepared = match pin {
            agentrun_domain::RegisteredPin::Latest(name) => {
                self.catalog.prepared(reader, name).await?
            }
            agentrun_domain::RegisteredPin::Version(_) => None,
        };
        let is_pinned = matches!(pin, agentrun_domain::RegisteredPin::Version(_));
        let record = match prepared {
            Some(record) => record,
            None => {
                let held = self.catalog.template(reader, pin).await?;
                match is_pinned && !has_ready_startup(&held) {
                    true => self.catalog.stored(reader, pin.name(), &held).await?,
                    false => held,
                }
            }
        };
        match has_ready_startup(&record) {
            true => Ok(record),
            false => Err(unready(&record).refusal(&record)),
        }
    }

    async fn boot(&self, caller: &TenantCaller, boot: &public::BootSource) -> Result<Start> {
        let policy = &caller.policy;
        let pin =
            TemplatePin::parse(&boot.template).map_err(|e| invalid(format!("template: {e}")))?;
        let record = match &pin {
            TemplatePin::Local(_) => None,
            registered => {
                let pin = registered
                    .clone()
                    .registered()
                    .map_err(|e| invalid(format!("template: {e}")))?;
                Some(self.catalog.template(caller.tenant, &pin).await?)
            }
        };
        let (vcpus, mem_mib) =
            (self.settings).boot_shape(record.as_deref(), boot.vcpus, boot.mem_mib)?;
        if record.as_deref().and_then(only_shape).is_some()
            && (boot.vcpus_resize.is_some() || boot.mem_resize.is_some())
        {
            return Err(unsupported(
                "the template boots at one shape: no sandbox of it is resized",
            ));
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
        // The node checks the same shape, after the create was charged and placed.
        agentrun_domain::Size::new(vcpus, mem_mib)
            .and_then(|size| {
                let vcpus = vcpus_max.map(VcpusResize::new).transpose()?;
                let memory = boot.mem_resize.as_ref().map(MemResize::try_from);
                BootShape::at_create(size, vcpus, memory.transpose()?)
            })
            .map_err(|e| invalid(e.to_string()))?;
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
                    disk_versions: None,
                }),
                vcpus,
                mem_mib,
                disk_mib: self.settings.default_disk_mib,
                scratch_mib: 0,
                served_from: public::ServedFrom::Template,
                needs: Needs::default(),
                template: None,
            }),
            registered => {
                let Some(record) = record else {
                    return Err(invalid(format!("template: {registered} is no version")));
                };
                if carries_source_memory(&record) {
                    return Err(unsupported(
                        "a version whose checkpoint carries its source's memory does not boot",
                    ));
                }
                let needs = boot_needs(&record)?;
                Ok(Start {
                    start: internal::NodeStart::NodeBootRegistered(internal::NodeBootRegistered {
                        kind: internal::node_boot_registered::Kind::BootRegistered,
                        registered: registered_ref(&record),
                        application: record.start.clone(),
                        mounts: None,
                        live_fs: None,
                        toolkit_mounts: None,
                        export_path: None,
                        warm: None,
                        vcpus_max,
                        mem_resize,
                        disk_versions: None,
                    }),
                    vcpus,
                    mem_mib,
                    disk_mib: record.virtual_size.div_ceil(MIB).max(1),
                    scratch_mib: 0,
                    served_from: public::ServedFrom::Template,
                    needs,
                    template: Some(record),
                })
            }
        }
    }

    /// The network of a guest that is booted for a startup checkpoint of `caller`: that of a
    /// create that names none, as the starts of the checkpoint have it.
    pub(crate) async fn build_network(
        &self,
        caller: &TenantCaller,
    ) -> Result<internal::NodeNetworkInput> {
        let network = &self.settings.default_network;
        let resolved = self.network(caller.tenant, &caller.policy, network).await?;
        Ok(resolved.input)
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
        let (vcpus, mem_mib) =
            (self.settings).boot_shape(Some(&record), request.vcpus, request.mem_mib)?;
        check_plan(policy, vcpus, mem_mib)?;
        let class = self.class(policy, request.class)?;
        let limits = self.limits(&class, vcpus, None)?;
        let network = self.build_network(caller).await?;
        let budget = wait::build_time(
            Duration::from_secs(self.settings.wait_ceiling_secs),
            record.start.as_ref(),
        );
        let resources = internal::ResourceRequest {
            vcpus,
            mem_mib,
            disk_mib: record.virtual_size.div_ceil(MIB).max(1),
            scratch_mib: None,
        };
        let allowed = Allowed {
            virt: crate::policy::virt_of(policy),
            remote_memory: &[],
            rootfs: &policy.rootfs,
        };
        let mut needs = boot_needs(&record)?;
        needs.network = targets::named(&network.required_capabilities);
        let asked = BuildAsk {
            room: Room::of(&resources)
                .request()
                .map_err(|error| invalid(format!("the build: {error}")))?,
            constraints: needs.constraints(allowed)?,
            class: request.node_class.as_ref().map(Class::asked),
        };
        let view = self.nodes.view();
        let facts = self.placer.node_facts();
        let virt = asked.constraints.virt;
        let nodes = targets::of_kind(view.nodes().map(|node| &**node), &facts, virt)?;
        let (node, node_class) = pick_build_node(&record, &nodes, &facts, &asked)?;
        let node = node.clone();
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
                warm: None,
                vcpus_max: None,
                mem_resize: None,
                disk_versions: None,
            }),
            budget_ms: millis(budget),
            effective_lifecycle: self.lifecycle(None)?,
            network,
            labels: std::collections::HashMap::new(),
            class: same_shape("class", &class)?,
            limits,
            diagnostics: None,
            memory_guard: None,
            idle_reclaim: None,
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
            calls: wait::build_calls(record.start.as_ref()),
            request: internal::NodeTemplatePrepareRequest {
                mutation,
                sandbox_id: sandbox.to_string(),
                workload,
                resources,
                artifact_id: artifact.to_string(),
                // The node builds only where it is still of this class: one that started again
                // under another VMM or CPU template since then refuses.
                class: Some(node_class.internal()),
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
        let asked: internal::SandboxClass = same_shape("class", &class)?;
        if class_rank(asked) > class_rank(policy.max_class) {
            return Err(invalid(format!(
                "the class {asked} is above {}, the tenant's highest class",
                policy.max_class
            )));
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
            // The limits of flows are of no vCPU: they stay the sandbox's own.
            flows: now.flows.clone(),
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
            let asked_bytes = asked.and_then(|a| a.bytes_per_sec);
            let asked_ops = asked.and_then(|a| a.operations_per_sec);
            if asked.is_some() && asked_bytes.is_none() && asked_ops.is_none() {
                return Err(invalid(format!(
                    "limits.{what} names neither bytes_per_sec nor operations_per_sec"
                )));
            }
            for (name, ask, cap) in [
                ("bytes_per_sec", asked_bytes, bytes),
                ("operations_per_sec", asked_ops, ops),
            ] {
                if let (Some(ask), Some(cap)) = (ask, cap)
                    && ask > cap
                {
                    return Err(invalid(format!(
                        "limits.{what}.{name} {ask} is above {cap}, the class's ceiling for {vcpus} vCPUs"
                    )));
                }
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
        let flows = requested.and_then(|r| r.flows.as_ref());
        if flows.is_some_and(|flows| flows.new_per_sec.is_none() && flows.open.is_none()) {
            return Err(invalid("limits.flows names neither new_per_sec nor open"));
        }
        for (name, ask, cap) in [
            (
                "new_per_sec",
                flows.and_then(|flows| flows.new_per_sec),
                ceiling.new_flows_per_sec,
            ),
            (
                "open",
                flows.and_then(|flows| flows.open),
                ceiling.open_flows,
            ),
        ] {
            if let Some(ask) = ask.filter(|ask| *ask > cap) {
                return Err(invalid(format!(
                    "limits.flows.{name} {ask} is above {cap}, the class's ceiling"
                )));
            }
        }
        Ok(internal::SandboxLimits {
            // A value left out is the node's own, which this server need not know.
            flows: flows.map(|flows| internal::FlowLimits {
                new_per_sec: flows.new_per_sec,
                open: flows.open,
            }),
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

    /// The tenant's current network authority a node holds its runs to: the mandatory epoch
    /// (the tenant's credential epoch, which never moves backwards) and its ceiling, pinned.
    pub async fn network_authority(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
    ) -> Result<internal::NodeNetworkAuthority> {
        let named = policy.network_ceiling.as_slice();
        Ok(internal::NodeNetworkAuthority {
            mandatory_epoch: policy.auth_epoch,
            ceiling: self.catalog.policies().pins(tenant, named).await?.pop(),
        })
    }

    async fn network(
        &self,
        tenant: TenantId,
        policy: &internal::TenantPolicy,
        input: &public::NetworkInput,
    ) -> Result<ResolvedNetwork> {
        let (binding, inline) = self.selection(tenant, policy, &input.policy).await?;
        let native = input.egress_mode == public::EgressMode::Native;
        let servers = input.dns.as_ref().map(checked_dns).transpose()?;
        Ok(ResolvedNetwork {
            native,
            input: internal::NodeNetworkInput {
                egress_mode: same_shape("egress mode", &input.egress_mode)?,
                required_capabilities: network_needs(servers.as_deref().unwrap_or_default()),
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
        check_references(selection)?;
        let grants = selection.grants.as_deref();
        let named: Vec<internal::NetworkPolicyReference> = selection
            .restrictions
            .iter()
            .chain(grants.unwrap_or_default())
            .map(|named| internal::NetworkPolicyReference {
                policy_id: named.policy_id.clone(),
                version: named.version.clone(),
            })
            .chain(policy.network_ceiling.clone())
            .collect();
        let mut pins = self
            .catalog
            .policies()
            .pins(tenant, &named)
            .await?
            .into_iter();
        let restrictions: Vec<_> = pins.by_ref().take(selection.restrictions.len()).collect();
        let grants = grants.map(|named| pins.by_ref().take(named.len()).collect::<Vec<_>>());
        let ceiling = pins.next();
        let inline: Option<internal::NetworkPolicyDocument> = selection
            .inline
            .as_ref()
            .map(|document| same_shape("inline policy", document))
            .transpose()?;
        let inline_digest = inline_digest(selection)?;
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
            (
                DISK,
                start
                    .disk_mib
                    .saturating_add(start.scratch_mib)
                    .saturating_mul(MIB),
            ),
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
    /// What the first calls of the version's application add to the build's lifetime.
    pub calls: Duration,
    /// The node that builds.
    pub node: crate::nodes::NodeEntry,
    /// The build request.
    pub request: internal::NodeTemplatePrepareRequest,
}

/// What a boot of `record` asks of its node beside room.
pub(crate) fn boot_needs(record: &internal::StoreTemplateRecord) -> Result<Needs> {
    Ok(Needs {
        template: Some(artifact_of(record)?),
        origin: targets::one_origin(None, Some(record))?,
        agent_wire_major: record
            .tools
            .as_ref()
            .and_then(|tools| targets::wire_major(&tools.image.agent_wire)),
        backend: Some(record.backend),
        guest: targets::guest_capabilities(record.runtime.as_ref()),
        kernels: targets::kernels_of(record),
        ..Needs::default()
    })
}

/// What a startup build asks of its node.
#[derive(Clone, Debug)]
pub struct BuildAsk {
    /// The room its sandbox takes.
    pub room: ResourceVector,
    /// What a create that boots the version asks.
    pub constraints: PlacementConstraints,
    /// The class of node the request names; any where it names none.
    pub class: Option<Class>,
}

/// The node of `nodes` that a startup build of `record` runs on, with its class: the class asked
/// for, else any the version may take (one it holds, where it already holds
/// [`STARTUP_CLASSES_MAX`]). Where the placement step reads facts, one that takes creates, would
/// take a create that boots the version, and has the room now: nearest the template's bytes (its
/// holding of the registered template), then the most free memory. Where it reads none, the node
/// that sells the most memory among those that sell what the build takes.
pub fn pick_build_node<'a>(
    record: &internal::StoreTemplateRecord,
    nodes: &[&'a crate::nodes::NodeEntry],
    facts: &NodeList,
    asked: &BuildAsk,
) -> Result<(&'a crate::nodes::NodeEntry, Class)> {
    let held: Vec<Class> = record
        .startups
        .iter()
        .map(|startup| Class::built_for(&startup.class))
        .collect();
    let distinct: BTreeSet<_> = held
        .iter()
        .map(|class| (&class.family, class.revision, &class.cpu_template))
        .collect();
    let full = distinct.len() >= STARTUP_CLASSES_MAX;
    let is_live = |node: &crate::nodes::NodeEntry| {
        facts.is_empty() || targets::fact_of(facts, node).is_some_and(|fact| fact.placeable)
    };
    let live: Vec<_> = nodes
        .iter()
        .filter(|node| is_live(node))
        .filter_map(|node| Some((*node, Class::of(node)?)))
        .collect();
    if live.is_empty() {
        return Err(no_build_node(
            "no node of this cell that states a node class takes work",
        ));
    }
    let mut classed = live;
    if let Some(class) = &asked.class {
        classed.retain(|(_, of)| class.names(of));
        if classed.is_empty() {
            return Err(ApiError::refused(
                PublicCode::LifecycleConflict,
                format!("no node of this cell that takes work is of the class asked for: {class}"),
            ));
        }
    }
    if full {
        classed.retain(|(_, of)| held.iter().any(|held| held.names(of)));
        if classed.is_empty() {
            return Err(invalid(format!(
                "a version holds startup checkpoints of at most {STARTUP_CLASSES_MAX} node classes, and no node this build may take is of one of them"
            )));
        }
    }
    if facts.is_empty() {
        return largest_build_node(classed, &asked.room);
    }
    nearest_build_node(record, classed, facts, asked)
}

fn no_build_node(why: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::CapacityUnavailable, why)
}

fn largest_build_node<'a>(
    classed: Vec<(&'a crate::nodes::NodeEntry, Class)>,
    room: &ResourceVector,
) -> Result<(&'a crate::nodes::NodeEntry, Class)> {
    classed
        .into_iter()
        .filter(|(node, _)| node.memory_bytes >= room.get(MEMORY))
        .max_by_key(|(node, _)| {
            (
                node.memory_bytes,
                std::cmp::Reverse(node.node_id.to_string()),
            )
        })
        .ok_or_else(|| no_build_node("no node of this cell has room for the build"))
}

/// The node of `classed` nearest the bytes of `record`, then with the most free memory, among
/// those that `facts` show meeting what `asked` names. Where none does, the refusal names what the
/// nodes lack, and only where they lack nothing but room can the same request pass later.
fn nearest_build_node<'a>(
    record: &internal::StoreTemplateRecord,
    classed: Vec<(&'a crate::nodes::NodeEntry, Class)>,
    facts: &NodeList,
    asked: &BuildAsk,
) -> Result<(&'a crate::nodes::NodeEntry, Class)> {
    // A node holds a registered template under its artifact ID's text.
    let key = ArtifactId::parse(&record.artifact_id)
        .map(|artifact| artifact.to_string())
        .unwrap_or_else(|_| record.artifact_id.clone());
    let mut lacks: Option<Unmet<'_>> = None;
    let mut able = Vec::new();
    for (node, class) in classed {
        let Some(fact) = targets::fact_of(facts, node) else {
            continue;
        };
        match unmet_trait(&fact.traits, &asked.constraints) {
            Some(unmet) => lacks = Some(unmet),
            None => able.push((node, class, fact)),
        }
    }
    if let (true, Some(lacks)) = (able.is_empty(), lacks) {
        return Err(ApiError::refused(
            PublicCode::LifecycleConflict,
            format!(
                "no node of this cell that takes work can boot the version: {}",
                targets::lacking(lacks)
            ),
        ));
    }
    able.into_iter()
        .filter(|(_, _, fact)| asked.room.fits_in(&fact.free))
        .min_by_key(|(node, _, fact)| {
            let distance = fact
                .holdings
                .as_ref()
                .and_then(|holdings| holdings.get(key.as_str()))
                .map_or(TemplateDistance::NotHeld, |held| held.flags.distance());
            (
                distance,
                std::cmp::Reverse(fact.free.get(MEMORY)),
                node.node_id.to_string(),
            )
        })
        .map(|(node, class, _)| (node, class))
        .ok_or_else(|| {
            no_build_node(
                "no node of this cell that can boot the version has room for the build now",
            )
        })
}

/// The ready descriptor of a startup checkpoint of `record`, where its artifact is ready.
pub(crate) fn ready_startup(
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

/// Why `record`, which holds no ready startup checkpoint, holds none.
fn unready(record: &internal::StoreTemplateRecord) -> NoStartup {
    match record.startups.is_empty() {
        true => NoStartup::NeverPrepared,
        false => NoStartup::NotReady,
    }
}

/// Why no startup checkpoint of a version serves a create.
#[derive(Clone, Debug, PartialEq)]
pub enum NoStartup {
    /// The version has none.
    NeverPrepared,
    /// None of its checkpoints is ready.
    NotReady,
    /// The ready ones are of other guest network shapes than this.
    Shape {
        /// The one the create asks for.
        asked: internal::GuestNetworkShape,
        /// One the version is prepared for.
        prepared: internal::GuestNetworkShape,
    },
    /// Those of the create's shape are of another kind of node than this, the tenant's.
    Kind(VirtRequirement),
    /// No live node of the cell restores any of them.
    NoNode,
}

impl NoStartup {
    /// The refusal of a startup restore of `record`.
    fn refusal(self, record: &internal::StoreTemplateRecord) -> ApiError {
        let version = format!("{}/{}@{}", record.owner, record.name, record.version);
        match self {
            NoStartup::NeverPrepared => ApiError::refused(
                PublicCode::SnapshotNotReady,
                format!("{version} has no startup checkpoint: prepare one"),
            ),
            NoStartup::NotReady => ApiError::refused(
                PublicCode::SnapshotNotReady,
                format!("no startup checkpoint of {version} is ready"),
            ),
            // A build runs under the cell's default network, so preparing another helps nobody.
            NoStartup::Shape { asked, prepared } => {
                let text = |shape: internal::GuestNetworkShape| {
                    format!("{}/{}", shape.egress_mode, shape.adapter_profile_version)
                };
                unsupported(format!(
                    "a startup checkpoint restores under the guest network it was built with, for {version} {} (egress mode/adapter profile), and the create asks for {}",
                    text(prepared),
                    text(asked),
                ))
            }
            NoStartup::Kind(virt) => ApiError::refused(
                PublicCode::SnapshotNotReady,
                format!(
                    "no startup checkpoint of {version} is of a {} node: prepare one there",
                    virt.as_str()
                ),
            ),
            NoStartup::NoNode => ApiError::refused(
                PublicCode::SnapshotNotRestorable,
                format!("no live node of the cell restores a startup checkpoint of {version}"),
            ),
        }
    }
}

/// The startup checkpoint of `record` that a create under `shape` of a tenant bound to `virt`
/// restores.
///
/// Of the ready ones of the shape and the kind, one alone is taken as it is: whether a node
/// restores it is asked of a create that takes no stock. Of several it is the one that the most
/// nodes restore, of those that take creates now; of equals the one that became ready last, then
/// the one built last, then the lower ID, so every replica takes the same.
///
/// The class that the tenant's idle stock was built of is kept while three quarters as many nodes
/// restore it: `stock` says how much there is of a checkpoint. All of a profile's stock is built
/// again when its class changes, so a node that comes or goes must not change it, nor may two
/// replicas whose tables differ by one. Every replica hears the same nodes report their stock.
pub fn pick_startup(
    record: &internal::StoreTemplateRecord,
    shape: &internal::GuestNetworkShape,
    virt: VirtRequirement,
    facts: impl FnOnce() -> NodeList,
    stock: impl Fn(&internal::TemplateStartup) -> u64,
) -> std::result::Result<(internal::TemplateStartup, internal::ReadyArtifactDescriptor), NoStartup>
{
    let ready: Vec<_> = record
        .startups
        .iter()
        .filter_map(|startup| Some((startup, ready_startup(record, startup)?)))
        .collect();
    let Some((prepared, _)) = ready.first() else {
        return Err(unready(record));
    };
    let prepared = prepared.network.clone();
    let mut left = ready;
    left.retain(|(startup, _)| startup.network == *shape);
    if left.is_empty() {
        return Err(NoStartup::Shape {
            asked: shape.clone(),
            prepared,
        });
    }
    left.retain(|(startup, _)| {
        kind_of(startup.class.restore_format.virt).is_none_or(|kind| virt.admits(kind))
    });
    let mut nodes = match left.len() {
        0 => return Err(NoStartup::Kind(virt)),
        1 => vec![1],
        _ => {
            let restores: Vec<_> = left
                .iter()
                .map(|(_, ready)| Memory::of_ready(ready).asks(virt))
                .collect();
            facts().placeable(&restores)
        }
    }
    .into_iter();
    let mut restored: Vec<_> = left
        .into_iter()
        .filter_map(|(startup, ready)| Some((nodes.next()?, startup, ready)))
        .filter(|(nodes, ..)| *nodes > 0)
        .collect();
    restored.sort_by(|(a_nodes, a, a_ready), (b_nodes, b, b_ready)| {
        (b_nodes, b_ready.ready_revision, b.built_at)
            .cmp(&(a_nodes, a_ready.ready_revision, a.built_at))
            .then_with(|| a.artifact_id.cmp(&b.artifact_id))
    });
    let (most, first, _) = restored.first().ok_or(NoStartup::NoNode)?;
    let mut class = &first.class;
    if restored
        .iter()
        .any(|(_, startup, _)| startup.class != *class)
    {
        let mut kept = 0;
        for (nodes, startup, _) in &restored {
            let held = match nodes.saturating_mul(4) >= most.saturating_mul(3) {
                true => stock(startup),
                false => 0,
            };
            if held > kept {
                (kept, class) = (held, &startup.class);
            }
        }
    }
    let class = class.clone();
    restored
        .into_iter()
        .find(|(_, startup, _)| startup.class == class)
        .map(|(_, startup, ready)| (startup.clone(), ready))
        .ok_or(NoStartup::NoNode)
}

/// The guest network shape of `network`: what a checkpoint built under it restores under.
fn guest_shape(network: &public::NetworkInput) -> Result<internal::GuestNetworkShape> {
    Ok(internal::GuestNetworkShape {
        egress_mode: same_shape("egress mode", &network.egress_mode)?,
        adapter_profile_version: network.adapter_profile_version,
    })
}

/// The artifact of a template version.
fn artifact_of(record: &internal::StoreTemplateRecord) -> Result<ArtifactId> {
    ArtifactId::parse(&record.artifact_id)
        .map_err(|e| ApiError::refused(PublicCode::Internal, format!("a template's artifact: {e}")))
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
        kernels: record.tools.as_ref().and_then(|t| t.kernels.clone()),
        durable_location: record.durable_location.clone(),
        copies: record.copies.clone(),
        lower_manifests: record.lower_manifests.clone(),
        mount_slots: record.mount_slots.clone(),
        scratch_disks: record.scratch_disks.clone(),
        start_vm: start_vm(record.start.as_ref()),
    }
}

/// The public refusal of a create the placement step did not place: one fixed text per reason,
/// never one that a node wrote. What the sandbox's own guest said is added to it.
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
            told,
            ..
        } => {
            let ready = "the guest did not become ready";
            ApiError::refused(
                PublicCode::SandboxNotReady,
                if told.is_empty() {
                    ready.to_owned()
                } else {
                    format!("{ready}: {told}")
                },
            )
        }
        Reason::Unsupported => unsupported("no node of this cell can ever take the create"),
        Reason::Rejected {
            code: RejectionCode::DiskVersionNotFound,
            ..
        } => crate::data_disk::version_gone(),
        // A node's words are for the operator: they may name the node's own files.
        Reason::Rejected {
            code,
            detail,
            by_node: true,
        } => {
            tracing::info!(%code, ?detail, "a node refused a create for good");
            invalid(format!("the create was refused: {code}"))
        }
        Reason::Rejected { detail, .. } => invalid(format!("the create was refused: {detail}")),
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
