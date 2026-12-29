//! The disk versions of one sandbox: each call goes to the node that runs it.
//!
//! The ranges of a call are checked here before a node is asked, and the node checks them
//! again. A take waits for its guest, so its node has longer than for any other call.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_domain::{
    IdempotencyKey, check_version_labels, parse_version_cursor, version_expiry_ms,
    version_page_limit,
};
use agentrun_error::PublicCode;
use agentrun_identity::{DigestRoute, DiskVersionId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use http::{Method, StatusCode};

use super::{ApiService, OwnerCall, Reply, mutation};
use crate::answer::same_shape;
use crate::data_disk::{self, no_such_version};
use crate::error::{ApiError, Result};
use crate::nodes;
use crate::policy::TenantCaller;
use crate::store::encode;

/// What the node of a take has: its guest has 60 s of it to settle its files, and a VMM that
/// does not answer is given up to 150 s.
pub const TAKE: Duration = Duration::from_secs(240);

fn invalid(message: impl ToString) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message.to_string())
}

fn path_of(sandbox: SandboxId) -> InternalPath {
    InternalPath::new("/internal/v1/sandboxes")
        .segment(sandbox)
        .fixed("disk-versions")
}

/// A sandbox of another tenant is not there, in the words of every other call on it, before
/// anything else of the call is read.
fn own(caller: &TenantCaller, sandbox: SandboxId) -> Result<()> {
    if sandbox.tenant() == caller.tenant {
        Ok(())
    } else {
        Err(ApiError::refused(PublicCode::NotFound, "no such sandbox"))
    }
}

/// The version a path names, of `sandbox`: any other is not there, before a node is asked.
fn version_of(sandbox: SandboxId, text: &str) -> Result<DiskVersionId> {
    DiskVersionId::parse(text)
        .ok()
        .filter(|version| version.sandbox() == sandbox)
        .ok_or_else(|| no_such_version(text))
}

fn check_labels(labels: Option<&std::collections::HashMap<String, String>>) -> Result<()> {
    let labels: BTreeMap<String, String> = labels
        .map(|labels| {
            labels
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    check_version_labels(&labels).map_err(invalid)
}

fn page_of(page: &internal::DiskVersionPage) -> Result<public::DiskVersionPage> {
    Ok(public::DiskVersionPage {
        versions: same_shape("disk versions", &page.versions)?,
        next_cursor: page.next_cursor.clone(),
        rules: same_shape("the rules of disk versions", &page.rules)?,
        versions_bytes: page.versions_bytes,
        layers: page.layers,
    })
}

impl ApiService {
    /// Takes a disk version of a running sandbox, on its node.
    pub async fn take_disk_version(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::TakeDiskVersionRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersion>> {
        check_labels(request.labels.as_ref())?;
        if let Some(secs) = request.expires_after_secs {
            version_expiry_ms(0, secs).map_err(invalid)?;
        }
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsTake,
            &request,
            key,
        )?;
        let body = encode(
            "disk version take",
            &internal::NodeDiskVersionTakeRequest {
                mutation,
                take: same_shape("disk version take", &request)?,
            },
        )?;
        let path = path_of(sandbox);
        let call = OwnerCall {
            method: Method::POST,
            path: &path,
            deadline: TAKE,
        };
        let (_, answer) = self
            .on_owner::<internal::DiskVersion>(caller, sandbox, call, Some(body))
            .await?;
        Ok(Reply {
            status: StatusCode::CREATED,
            body: same_shape("disk version", &answer.body)?,
            replayed: answer.replayed,
        })
    }

    /// One page of a sandbox's disk versions, oldest first, with its rules.
    pub async fn disk_versions(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        cursor: Option<&str>,
        limit: Option<&str>,
    ) -> Result<public::DiskVersionPage> {
        let limit = limit
            .map(|text| {
                text.parse::<u32>()
                    .map_err(|_| invalid("limit: from 1 to 1000"))
            })
            .transpose()?;
        let limit = version_page_limit(limit).map_err(invalid)?;
        let cursor = cursor
            .map(parse_version_cursor)
            .transpose()
            .map_err(invalid)?;
        let path = path_of(sandbox)
            .query("tenant_id", caller.tenant)
            .query("limit", limit)
            .query_opt("cursor", cursor);
        let call = OwnerCall {
            method: Method::GET,
            path: &path,
            deadline: nodes::FAST,
        };
        let (_, answer) = self
            .on_owner::<internal::DiskVersionPage>(caller, sandbox, call, None)
            .await?;
        page_of(&answer.body)
    }

    /// Replaces the rules of a sandbox's disk versions whole; the tenant's policy bounds what
    /// its disk and the space of its versions take together.
    pub async fn set_disk_version_rules(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        request: public::DiskVersionRules,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersionPage>> {
        data_disk::rules_of(&request)?;
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsRules,
            &request,
            key,
        )?;
        let mut rules: internal::DiskVersionRules =
            same_shape("the rules of disk versions", &request)?;
        if rules.keep_last_count.is_none() && rules.keep_last_secs.is_none() {
            rules.keep_last_count = data_disk::kept_count(&caller.policy).map(u64::from);
        }
        let body = encode(
            "the rules of disk versions",
            &internal::NodeDiskVersionRulesRequest {
                mutation,
                rules,
                bound_bytes: Some(data_disk::most_bytes(&caller.policy)),
            },
        )?;
        let path = path_of(sandbox).fixed("rules");
        let call = OwnerCall {
            method: Method::PUT,
            path: &path,
            deadline: nodes::FAST,
        };
        let (_, answer) = self
            .on_owner::<internal::DiskVersionPage>(caller, sandbox, call, Some(body))
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: page_of(&answer.body)?,
            replayed: answer.replayed,
        })
    }

    /// Changes the labels, the mark or the end time of a disk version.
    pub async fn amend_disk_version(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        version: &str,
        request: public::AmendDiskVersionRequest,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersion>> {
        own(caller, sandbox)?;
        let version = version_of(sandbox, version)?;
        check_labels(request.labels.as_ref())?;
        if let Some(secs) = request.expires_after_secs.filter(|secs| *secs > 0) {
            version_expiry_ms(0, secs).map_err(invalid)?;
        }
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsAmend,
            &serde_json::json!({ "version": version, "request": request }),
            key,
        )?;
        let body = encode(
            "disk version amend",
            &internal::NodeDiskVersionAmendRequest {
                mutation,
                amend: same_shape("disk version amend", &request)?,
            },
        )?;
        self.on_version(caller, sandbox, version, Method::PATCH, body)
            .await
    }

    /// Drops a disk version, whatever holds it; answers it as it was last.
    pub async fn delete_disk_version(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        version: &str,
        key: &IdempotencyKey,
    ) -> Result<Reply<public::DiskVersion>> {
        own(caller, sandbox)?;
        let version = version_of(sandbox, version)?;
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsDelete,
            &serde_json::json!({ "version": version }),
            key,
        )?;
        let body = encode(
            "disk version delete",
            &internal::NodeDiskVersionDeleteRequest { mutation },
        )?;
        self.on_version(caller, sandbox, version, Method::DELETE, body)
            .await
    }

    async fn on_version(
        &self,
        caller: &TenantCaller,
        sandbox: SandboxId,
        version: DiskVersionId,
        method: Method,
        body: Vec<u8>,
    ) -> Result<Reply<public::DiskVersion>> {
        let path = path_of(sandbox).segment(version);
        let call = OwnerCall {
            method,
            path: &path,
            deadline: nodes::FAST,
        };
        let (_, answer) = self
            .on_owner::<internal::DiskVersion>(caller, sandbox, call, Some(body))
            .await?;
        Ok(Reply {
            status: StatusCode::OK,
            body: same_shape("disk version", &answer.body)?,
            replayed: answer.replayed,
        })
    }
}

#[cfg(test)]
#[path = "disk_versions.test.rs"]
mod tests;
