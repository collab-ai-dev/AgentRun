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

/// A disk version whose node has left the cell: nothing holds it any more.
pub(crate) fn version_gone() -> ApiError {
    ApiError::refused(
        PublicCode::NotFound,
        "the disk version this create starts a disk from is not there: its rules dropped it, it \
         was deleted, or its sandbox ended",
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

/// What a create asks of the disk that keeps its versions.
#[derive(Clone, Debug)]
pub(crate) struct DataDisk {
    /// The disk as a mount of the node.
    pub mount: internal::NodeMountDeclaration,
    /// What keeps versions, and by which rules: the space is written down.
    pub versions: internal::NodeDiskVersions,
    /// The space of its versions.
    pub space_bytes: u64,
    /// The version it begins as.
    pub from_version: Option<DiskVersionId>,
}

/// The data disk of `request`, for a tenant of `policy`; none where it names none.
pub(crate) fn of_request(
    tenant: TenantId,
    policy: &internal::TenantPolicy,
    request: &public::CreateSandboxRequest,
) -> Result<Option<DataDisk>> {
    let Some(disk) = &request.data_disk else {
        return match request.disk_versions {
            Some(_) => Err(invalid(
                "disk_versions is named only with data_disk: the data disk is what keeps versions",
            )),
            None => Ok(None),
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
    let asked = request.disk_versions.as_ref();
    if asked.and_then(|versions| versions.root) == Some(true) {
        return Err(unsupported("disk versions of the root disk"));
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
    Ok(Some(DataDisk {
        mount,
        versions: internal::NodeDiskVersions {
            root: None,
            rules: Some(internal::DiskVersionRules {
                keep_last_count: rules.keep_last_count.map(u64::from),
                keep_last_secs: rules.keep_last_secs,
                max_bytes: rules.max_bytes,
            }),
        },
        space_bytes,
        from_version,
    }))
}

#[cfg(test)]
#[path = "data_disk.test.rs"]
mod tests;
