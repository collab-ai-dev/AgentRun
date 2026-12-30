//! A create's data disk and its disk versions, as the start of its node carries them.
//!
//! The disk is a mount of the node under a name of its own, so that no template, fork or
//! tenant's mount carries it by accident. Every rule that the request and the tenant's policy
//! decide is checked here, before anything is placed or charged; the node checks again.

use agentrun_api::models as public;
use agentrun_domain::{VERSIONED_DISK_MAX_GIB, VersionRules, check_versioned_disk_bytes};
use agentrun_error::PublicCode;
use agentrun_identity::{DiskVersionId, TenantId};
use agentrun_internal_api::models as internal;

use crate::answer::same_shape;
use crate::error::{ApiError, Result};

/// The name of the mount that a create's data disk is on its node.
pub(crate) const DATA_DISK_MOUNT: &str = "data-disk";

/// The most GiB of a data disk and the space of its versions together, where the tenant's
/// policy names none.
pub const DATA_DISK_GIB_MAX: u64 = 64;

/// The newest versions that stay where neither the rules nor the tenant's policy say.
pub const KEEP_LAST_COUNT: u64 = 100;

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message)
}

fn unsupported(message: impl Into<String>) -> ApiError {
    ApiError::refused(PublicCode::UnsupportedCombination, message)
}

/// A disk version that is not there for its caller.
pub(crate) fn no_such_version(text: &str) -> ApiError {
    ApiError::refused(PublicCode::NotFound, format!("no such disk version {text}"))
}

/// A disk version that no node has and that the control store does not know.
pub(crate) fn version_gone() -> ApiError {
    ApiError::refused(
        PublicCode::NotFound,
        "the disk version this create starts a disk from is not there: its rules dropped it, it \
         was deleted, or its sandbox ended",
    )
}

/// What a call that takes the sandbox without its data disk leaves behind.
const ITS_DATA_DISK: &str = "the data disk that keeps the sandbox's disk versions";

/// Refuses a fork of the sandbox of `record` where its data disk keeps versions: such a disk
/// holds the tenant's work, no checkpoint has it, and the children would start without it. The
/// node would refuse the capture too, but only after the fork was accepted.
pub(crate) fn may_fork(record: &internal::NodeSandboxRecord) -> Result<()> {
    match &record.kept_versions {
        Some(kept) if kept.data_disk => Err(leaves_behind("a fork", ITS_DATA_DISK)),
        _ => Ok(()),
    }
}

/// Refuses a move of the sandbox of `record` where it keeps versions of any disk: they are the
/// node's, and nothing takes the sandbox from it.
pub(crate) fn may_move(record: &internal::NodeSandboxRecord) -> Result<()> {
    match &record.kept_versions {
        Some(kept) if kept.data_disk => Err(leaves_behind("a move", ITS_DATA_DISK)),
        Some(_) => Err(leaves_behind("a move", "the sandbox's disk versions")),
        None => Ok(()),
    }
}

/// The refusal of a call that would leave `lost` behind. Only a pause to memory on the node
/// keeps the disk and its versions, and its message says so.
fn leaves_behind(what: &str, lost: &str) -> ApiError {
    ApiError::refused(
        PublicCode::LifecycleConflict,
        format!(
            "{what} would leave {lost} behind: only a pause to memory with retention node_local \
             keeps them"
        ),
    )
}

/// The disk version a text names, of `tenant`: another tenant's is not there, before any node
/// or store is asked.
pub(crate) fn version_of(tenant: TenantId, text: &str) -> Result<DiskVersionId> {
    DiskVersionId::parse(text)
        .ok()
        .filter(|version| version.sandbox().tenant() == tenant)
        .ok_or_else(|| no_such_version(text))
}

/// The rules of a body, each checked: at least 1, the count within what a node counts.
pub(crate) fn rules_of(rules: &public::DiskVersionRules) -> Result<VersionRules> {
    let keep_last_count = rules
        .keep_last_count
        .map(u32::try_from)
        .transpose()
        .map_err(|_| invalid("keep_last_count is at most 4,294,967,295"))?;
    let rules = VersionRules {
        keep_last_count,
        keep_last_secs: rules.keep_last_secs,
        max_bytes: rules.max_bytes,
    };
    rules.check().map_err(|error| invalid(error.to_string()))?;
    Ok(rules)
}

/// The most bytes that a data disk and the space of its versions take together under `policy`;
/// 0 where the tenant has neither.
pub(crate) fn most_bytes(policy: &internal::TenantPolicy) -> u64 {
    policy
        .data_disk_gib_max
        .unwrap_or(DATA_DISK_GIB_MAX)
        .saturating_mul(1 << 30)
}

/// The newest versions that stay under `policy` where rules name neither a count nor a time;
/// none where the policy fills in none.
pub(crate) fn kept_count(policy: &internal::TenantPolicy) -> Option<u32> {
    let count = policy
        .disk_version_keep_last_count
        .unwrap_or(KEEP_LAST_COUNT);
    u32::try_from(count).ok().filter(|count| *count > 0)
}

/// What a create asks of disk versions: its data disk, its root, or both.
#[derive(Clone, Debug)]
pub(crate) struct DataDisk {
    /// The data disk as a mount of the node; none where versions have the root alone.
    pub mount: Option<internal::NodeMountDeclaration>,
    /// What keeps versions, and by which rules: the space is written down.
    pub versions: internal::NodeDiskVersions,
    /// The size of the data disk; 0 without one.
    pub size_bytes: u64,
    /// The space of its versions.
    pub space_bytes: u64,
    /// The version its data disk begins as.
    pub from_version: Option<DiskVersionId>,
    /// The version its root begins as.
    pub root_from_version: Option<DiskVersionId>,
}

impl DataDisk {
    /// The version whose node the create goes to: that of its root, which is nowhere else, before
    /// that of its data disk.
    pub fn origin(&self) -> Option<DiskVersionId> {
        self.root_from_version.or(self.from_version)
    }

    /// The version of the data disk, where another node than its own may start it: a version
    /// that the root begins as too is on its own node and nowhere else.
    pub fn may_be_elsewhere(&self) -> Option<DiskVersionId> {
        (self.from_version).filter(|version| self.root_from_version != Some(*version))
    }
}

/// The data disk of `request`, for a tenant of `policy`; none where it names none.
pub(crate) fn of_request(
    tenant: TenantId,
    policy: &internal::TenantPolicy,
    request: &public::CreateSandboxRequest,
) -> Result<Option<DataDisk>> {
    let asked = request.disk_versions.as_ref();
    let roots = asked.is_some_and(|versions| {
        versions.root == Some(true) || versions.root_from_version.is_some()
    });
    let Some(disk) = &request.data_disk else {
        return match (asked, roots) {
            // Versions of the root alone: no data disk, and the rules are of the root.
            (Some(_), true) => of_root(tenant, policy, request),
            (Some(_), false) => Err(invalid(
                "disk_versions names neither data_disk nor the root: name what keeps versions",
            )),
            (None, _) => Ok(None),
        };
    };
    if !matches!(request.source, public::CreateSource::BootSource(_)) {
        return Err(invalid(
            "only a boot takes data_disk: a restored sandbox has the disks of its snapshot",
        ));
    }
    let most = most_bytes(policy);
    if most == 0 {
        return Err(invalid(
            "data_disk: the tenant's policy allows no data disk and no disk versions",
        ));
    }
    let named = |mount: &public::MountDeclaration| mount.name == DATA_DISK_MOUNT;
    if let Some(at) = request.mounts.iter().flatten().position(named) {
        return Err(invalid(format!(
            "mounts[{at}].name: {DATA_DISK_MOUNT} is the name of the data disk"
        )));
    }
    let size_bytes = u64::from(disk.size_gib) << 30;
    check_versioned_disk_bytes(size_bytes).map_err(|_| {
        invalid(format!(
            "data_disk.size_gib is 1 to {VERSIONED_DISK_MAX_GIB}"
        ))
    })?;
    let from_version = disk
        .from_version
        .as_deref()
        .map(|text| version_of(tenant, text))
        .transpose()?;
    if from_version.is_some() && (disk.owner.is_some() || disk.mode.is_some()) {
        return Err(invalid(
            "data_disk.owner and data_disk.mode are of a fresh disk alone: one that begins as a \
             disk version has the owner and the mode of that version",
        ));
    }
    if policy.replica_period_secs.is_some() {
        return Err(unsupported(
            "data_disk under a policy that replicates the tenant's sandboxes: a replica does \
             not carry a disk that keeps versions",
        ));
    }
    let mut rules = match asked.and_then(|versions| versions.rules.as_ref()) {
        Some(rules) => rules_of(rules)?,
        None => VersionRules::default(),
    };
    if rules.keep_last_count.is_none() && rules.keep_last_secs.is_none() {
        rules.keep_last_count = kept_count(policy);
    }
    let space_bytes = rules.space_bytes(size_bytes);
    rules.max_bytes = Some(space_bytes);
    if size_bytes.saturating_add(space_bytes) > most {
        return Err(invalid(format!(
            "data_disk: the disk and the space of its versions are {} MiB together, above the \
             tenant's {} GiB",
            size_bytes.saturating_add(space_bytes).div_ceil(1 << 20),
            most >> 30
        )));
    }
    let mut source = serde_json::json!({
        "kind": "ephemeral",
        "size_bytes": size_bytes,
        "fs": "ext4",
        "keeps_versions": true,
    });
    if let Some(source) = source.as_object_mut() {
        if let Some(owner) = &disk.owner {
            source.insert("owner".to_owned(), serde_json::json!(owner));
        }
        if let Some(mode) = disk.mode {
            source.insert("mode".to_owned(), serde_json::json!(mode));
        }
        if let Some(version) = &from_version {
            source.insert("from_version".to_owned(), serde_json::json!(version));
        }
    }
    let mount = same_shape(
        "data_disk",
        &serde_json::json!({
            "name": DATA_DISK_MOUNT,
            "guest_path": disk.path,
            "source": source,
            "snapshot_policy": "excluded",
        }),
    )?;
    let root = root_of(tenant, asked)?;
    Ok(Some(DataDisk {
        mount: Some(mount),
        versions: internal::NodeDiskVersions {
            root: root.0.then_some(true),
            root_from_version: root.1.map(|version| version.to_string()),
            rules: Some(wire_rules(&rules)),
            durable: None,
        },
        size_bytes,
        space_bytes,
        from_version,
        root_from_version: root.1,
    }))
}

/// The rules as the node reads them.
fn wire_rules(rules: &VersionRules) -> internal::DiskVersionRules {
    internal::DiskVersionRules {
        keep_last_count: rules.keep_last_count.map(u64::from),
        keep_last_secs: rules.keep_last_secs,
        max_bytes: rules.max_bytes,
    }
}

/// What a create asks of the root: whether it keeps versions, and the version it begins as.
fn root_of(
    tenant: TenantId,
    asked: Option<&public::DiskVersionsRequest>,
) -> Result<(bool, Option<DiskVersionId>)> {
    let Some(asked) = asked else {
        return Ok((false, None));
    };
    let origin = (asked.root_from_version.as_deref())
        .map(|text| version_of(tenant, text))
        .transpose()?;
    Ok((asked.root == Some(true), origin))
}

/// A create whose versions have the root alone: no data disk, and the rules are of the root.
/// The root's size is the template's, which the node knows, so the space of the versions is
/// left to the node and nothing is taken off the create's volume here.
fn of_root(
    tenant: TenantId,
    policy: &internal::TenantPolicy,
    request: &public::CreateSandboxRequest,
) -> Result<Option<DataDisk>> {
    if !matches!(request.source, public::CreateSource::BootSource(_)) {
        return Err(invalid(
            "only a boot keeps versions of its root: a restored sandbox has the disks of its \
             snapshot",
        ));
    }
    if most_bytes(policy) == 0 {
        return Err(invalid(
            "disk_versions: the tenant's policy allows no data disk and no disk versions",
        ));
    }
    if policy.replica_period_secs.is_some() {
        return Err(unsupported(
            "disk versions under a policy that replicates the tenant's sandboxes: a replica \
             does not carry a disk that keeps versions",
        ));
    }
    let asked = request.disk_versions.as_ref();
    let mut rules = match asked.and_then(|versions| versions.rules.as_ref()) {
        Some(rules) => rules_of(rules)?,
        None => VersionRules::default(),
    };
    if rules.keep_last_count.is_none() && rules.keep_last_secs.is_none() {
        rules.keep_last_count = kept_count(policy);
    }
    let (root, origin) = root_of(tenant, asked)?;
    Ok(Some(DataDisk {
        mount: None,
        versions: internal::NodeDiskVersions {
            root: root.then_some(true),
            root_from_version: origin.map(|version| version.to_string()),
            rules: Some(wire_rules(&rules)),
            durable: None,
        },
        size_bytes: 0,
        space_bytes: 0,
        from_version: None,
        root_from_version: origin,
    }))
}

#[cfg(test)]
#[path = "data_disk.test.rs"]
mod tests;
