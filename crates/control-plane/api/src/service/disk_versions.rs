//! The disk versions of one sandbox: each call goes to the node that runs it.
//!
//! A version that is durable, or on its way to it, is known in two places: at its node, and as a
//! record at the control store, which alone says when it ends. A change or a delete of it goes to
//! the node first and to the store after it. The version outlives its sandbox and its node; then
//! the record is changed alone.
//!
//! The ranges of a call are checked here before a node is asked, and the node checks them
//! again. A take waits for its guest, so its node has longer than for any other call.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_domain::{
    IdempotencyKey, check_version_labels, parse_version_cursor, version_expiry_ms,
    version_page_limit,
};
use agentrun_error::PublicCode;
use agentrun_identity::{DigestRoute, DiskVersionId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use http::{Method, StatusCode};
use serde::Serialize;

use super::{ApiService, OwnerCall, Reply, mutation};
use crate::answer::same_shape;
use crate::data_disk::{self, no_such_version};
use crate::error::{ApiError, Result};
use crate::metrics::Doubt;
use crate::nodes::{self, NodeAnswer, NodeEntry};
use crate::owner::{Unresolved, unresolved};
use crate::policy::TenantCaller;
use crate::registry::TagNode;
use crate::store::encode;

/// What the node of a take has: its guest has 60 s of it to settle its files, and a VMM that
/// does not answer is given up to 150 s.
pub const TAKE: Duration = Duration::from_secs(240);

pub(super) fn invalid(message: impl ToString) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message.to_string())
}

fn path_of(sandbox: SandboxId) -> InternalPath {
    InternalPath::new("/internal/v1/sandboxes")
        .segment(sandbox)
        .fixed("disk-versions")
}

/// A sandbox of another tenant is not there, in the words of every other call on it, before
/// anything else of the call is read.
pub(super) fn own(caller: &TenantCaller, sandbox: SandboxId) -> Result<()> {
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
        versions: page
            .versions
            .iter()
            .map(public_version)
            .collect::<Result<_>>()?,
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
        if request.durable == Some(true) && request.root == Some(true) {
            return Err(invalid(agentrun_domain::ROOT_NEVER_DURABLE));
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
            body: public_version(&answer.body)?,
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

    /// Changes the labels, the mark or the end time of a disk version, which outlives its
    /// sandbox: first on the node that it was taken on, then in its record at the control store,
    /// and it is answered when both have it.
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
        if request.durable == Some(false) {
            return Err(invalid(
                "durable: false: a durable version ends by a delete or by a time",
            ));
        }
        let (_, mutation) = mutation(
            caller.tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsAmend,
            &serde_json::json!({ "version": version, "request": request }),
            key,
        )?;
        let call = RecordCall::new(version, &mutation);
        let home = self.home_of(sandbox).await;
        let silent = match &home {
            Home::Left => return self.amend_record(&call, &request, false).await,
            Home::Unsure(doubt) => unsure(*doubt),
            Home::Node(node) => {
                let body = encode(
                    "disk version amend",
                    &internal::NodeDiskVersionAmendRequest {
                        mutation,
                        amend: same_shape("disk version amend", &request)?,
                    },
                )?;
                match self.ask_version(node, version, Method::PATCH, body).await {
                    Ok(answer) => return self.amended(node, caller, &call, key, answer).await,
                    // A rule dropped the node's own copy, or its sandbox ended with all others.
                    Err(error) if is_not_there(&error) => {
                        return self.amend_record(&call, &request, false).await;
                    }
                    Err(error) if error.is_unreachable() => error,
                    Err(error) => return Err(error),
                }
            }
        };
        // The node may hold the version and say so later. It drops its copy no later than it was
        // told, and labels and the mark are told by it, so only a later end is safe to promise.
        let only_the_end = request.expires_after_secs.is_some()
            && request.labels.is_none()
            && request.keep.is_none()
            && request.durable.is_none();
        if !only_the_end {
            return Err(silent);
        }
        let answer = self.change_record(&call, &request, true).await?;
        match (answer.outcome, answer.version) {
            (internal::DiskVersionRecordOutcome::Done, Some(version)) => {
                reply_of(&version, answer.replayed == Some(true))
            }
            (internal::DiskVersionRecordOutcome::Ended, _) => {
                Err(no_such_version(&version.to_string()))
            }
            // Without a record the version may be on its way there from the silent node.
            _ => Err(silent),
        }
    }

    /// Drops a disk version, whatever holds it, on its node and then in the control store;
    /// answers it as it was last. A record is never released alone where the node may still have
    /// the version: it would go on being the start of creates, and be recorded again.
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
        let call = RecordCall::new(version, &mutation);
        let node = match self.home_of(sandbox).await {
            Home::Node(node) => node,
            Home::Left => return self.release_record(&call, None).await,
            Home::Unsure(doubt) => return Err(unsure(doubt)),
        };
        let body = encode(
            "disk version delete",
            &internal::NodeDiskVersionDeleteRequest { mutation },
        )?;
        match self.ask_version(&node, version, Method::DELETE, body).await {
            Ok(dropped) if dropped.body.durability == internal::DiskVersionDurability::Local => {
                reply_of(&dropped.body, dropped.replayed)
            }
            Ok(dropped) => self.release_record(&call, Some(dropped)).await,
            Err(error) if is_not_there(&error) => self.release_record(&call, None).await,
            Err(error) => Err(error),
        }
    }

    /// Where the versions of `sandbox` are: on the node that it was born on, for as long as the
    /// node is of the cell, whatever became of the sandbox.
    async fn home_of(&self, sandbox: SandboxId) -> Home {
        match self.owner().registry().tag_node(&sandbox).await {
            TagNode::Node(node) => Home::Node(node),
            TagNode::Unknown => Home::Left,
            TagNode::NotCallable(_) => Home::Unsure(Doubt::NotAdmitted),
            TagNode::Behind => Home::Unsure(Doubt::TableBehind),
        }
    }

    async fn ask_version(
        &self,
        node: &NodeEntry,
        version: DiskVersionId,
        method: Method,
        body: Vec<u8>,
    ) -> Result<NodeAnswer<internal::DiskVersion>> {
        let path = path_of(version.sandbox()).segment(version);
        self.client()
            .verb(node, method, &path, Some(body), nodes::FAST)
            .await
    }

    /// What follows a change that the node has made.
    async fn amended(
        &self,
        node: &NodeEntry,
        caller: &TenantCaller,
        call: &RecordCall,
        key: &IdempotencyKey,
        answer: NodeAnswer<internal::DiskVersion>,
    ) -> Result<Reply<public::DiskVersion>> {
        use internal::DiskVersionDurability as Durability;
        use internal::DiskVersionRecordOutcome as Outcome;
        let held = &answer.body;
        if held.durability == Durability::Local {
            return reply_of(held, answer.replayed);
        }
        // Also of one that is on its way: its commit may have been applied, and the answer lost.
        let recorded: internal::DiskVersionRecordAnswer = self
            .record_call(
                call,
                "amend",
                &internal::DiskVersionRecordAmend {
                    version: Some(held.clone()),
                    ..call.amend()
                },
            )
            .await?;
        match (recorded.outcome, &recorded.version) {
            (Outcome::Done, Some(version)) => reply_of(version, answer.replayed),
            // Its commit carries the change.
            (Outcome::NotFound, _) if held.durability == Durability::Uploading => {
                reply_of(held, answer.replayed)
            }
            _ => {
                self.drop_copy(node, caller, call.version, key).await;
                Err(no_such_version(&call.version.to_string()))
            }
        }
    }

    /// Tells a node that a version it holds as durable has ended: creates would go on starting
    /// from its copy. One that does not hear it now hears it at the next call on the version.
    async fn drop_copy(
        &self,
        node: &NodeEntry,
        caller: &TenantCaller,
        version: DiskVersionId,
        key: &IdempotencyKey,
    ) {
        let dropped = async {
            // The key belongs to the tenant's own call on the sandbox.
            let operation =
                OperationId::mutation(caller.tenant, &version.to_string(), key.as_str());
            let mutation = internal::NodeMutationRequest {
                request_id: super::request_uuid(),
                operation_id: operation.uuid(),
                operation_digest: super::digest_of(
                    DigestRoute::SandboxesDiskVersionsDelete,
                    &serde_json::json!({ "version": version }),
                )?,
                tenant_id: caller.tenant.to_string(),
            };
            let body = encode(
                "disk version delete",
                &internal::NodeDiskVersionDeleteRequest { mutation },
            )?;
            self.ask_version(node, version, Method::DELETE, body).await
        };
        if let Err(error) = dropped.await {
            tracing::warn!(%version, %error, "a node keeps its copy of a version that has ended");
        }
    }

    async fn record_call<B: Serialize + Sync>(
        &self,
        call: &RecordCall,
        verb: &'static str,
        body: &B,
    ) -> Result<internal::DiskVersionRecordAnswer> {
        let path = InternalPath::new("/internal/v1/disk-versions")
            .segment(call.version)
            .verb(verb);
        let body = encode("the record of a disk version", body)?;
        let (_, answer) = self.store().call(Method::POST, &path, Some(body)).await?;
        Ok(answer)
    }

    async fn change_record(
        &self,
        call: &RecordCall,
        request: &public::AmendDiskVersionRequest,
        only_later: bool,
    ) -> Result<internal::DiskVersionRecordAnswer> {
        let alone = internal::DiskVersionRecordAlone {
            expires_after_secs: request.expires_after_secs,
            labels: request.labels.clone(),
            keep: request.keep,
            only_later,
        };
        let amend = internal::DiskVersionRecordAmend {
            alone: Some(alone),
            ..call.amend()
        };
        self.record_call(call, "amend", &amend).await
    }

    /// Changes the record alone: no node has the version.
    async fn amend_record(
        &self,
        call: &RecordCall,
        request: &public::AmendDiskVersionRequest,
        only_later: bool,
    ) -> Result<Reply<public::DiskVersion>> {
        let answer = self.change_record(call, request, only_later).await?;
        match &answer.version {
            Some(version) => reply_of(version, answer.replayed == Some(true)),
            None => Err(no_such_version(&call.version.to_string())),
        }
    }

    /// Releases the record, of a version that its node dropped as `dropped`, or that no node has.
    async fn release_record(
        &self,
        call: &RecordCall,
        dropped: Option<NodeAnswer<internal::DiskVersion>>,
    ) -> Result<Reply<public::DiskVersion>> {
        let replayed = dropped.as_ref().map(|dropped| dropped.replayed);
        let release = internal::DiskVersionRecordRelease {
            tenant_id: call.tenant_id.clone(),
            operation_id: call.operation_id,
            request_digest: call.request_digest.clone(),
            version: dropped.map(|dropped| dropped.body),
        };
        let answer = self.record_call(call, "release", &release).await?;
        match &answer.version {
            Some(version) => {
                let replayed = replayed.unwrap_or(answer.replayed == Some(true));
                reply_of(version, replayed)
            }
            None => Err(no_such_version(&call.version.to_string())),
        }
    }
}

/// Where the versions of a sandbox are.
enum Home {
    /// On this node.
    Node(Arc<NodeEntry>),
    /// Their node has left the cell. What is recorded at the control store is all there is.
    Left,
    /// This replica cannot ask it, or may be too old to know it.
    Unsure(Doubt),
}

fn unsure(doubt: Doubt) -> ApiError {
    unresolved(Unresolved::OwnerUnavailable(doubt))
}

/// Whether a node said that it has not the version. That its sandbox is not there says so too.
fn is_not_there(error: &ApiError) -> bool {
    use internal::InternalErrorCode as Code;
    matches!(error.peer_code(), Some(Code::NotFound | Code::Gone))
}

/// One call on the record of a version: the tenant's key and request, for the store to know it
/// again.
struct RecordCall {
    version: DiskVersionId,
    tenant_id: String,
    operation_id: Uuid,
    request_digest: String,
}

impl RecordCall {
    fn new(version: DiskVersionId, mutation: &internal::NodeMutationRequest) -> Self {
        RecordCall {
            version,
            tenant_id: mutation.tenant_id.clone(),
            operation_id: mutation.operation_id,
            request_digest: mutation.operation_digest.clone(),
        }
    }

    fn amend(&self) -> internal::DiskVersionRecordAmend {
        internal::DiskVersionRecordAmend {
            tenant_id: self.tenant_id.clone(),
            operation_id: self.operation_id,
            request_digest: self.request_digest.clone(),
            version: None,
            alone: None,
        }
    }
}

/// A version as its tenant is told it: how often its node changed it is the cell's own.
pub(super) fn public_version(version: &internal::DiskVersion) -> Result<public::DiskVersion> {
    let version = internal::DiskVersion {
        amendments: None,
        ..version.clone()
    };
    same_shape("disk version", &version)
}

fn reply_of(version: &internal::DiskVersion, replayed: bool) -> Result<Reply<public::DiskVersion>> {
    Ok(Reply {
        status: StatusCode::OK,
        body: public_version(version)?,
        replayed,
    })
}

#[cfg(test)]
#[path = "disk_versions.test.rs"]
mod tests;
