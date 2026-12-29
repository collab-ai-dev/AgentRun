//! The disk versions of one sandbox: take, list, rules, amend and delete, as a tenant asks a
//! node of its own and as the API server of a cell asks one of its nodes.
//!
//! A take runs in the lane of its own, since it waits for its guest; every other call is short.
//! Each keyed call derives its operation from the tenant, the sandbox and the key, and its
//! digest from the route, the version it names and the body.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_domain::{VersionRules, parse_version_cursor, version_page_limit};
use agentrun_error::OperationKind;
use agentrun_identity::{CopyId, DigestRoute, DiskVersionId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_mounts::Declaration;
use agentrun_node::{
    AmendVersion, DurableObject, DurableVersion, LaneKind, TakeVersion, VersionPage, VersionView,
};
use agentrun_vmm_driver::Driver;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::response::Response;
use http::{HeaderMap, StatusCode};
use snafu::ResultExt;

use crate::answer::{public_response, replayable};
use crate::boundary::{internal as cell_decode, public as decode};
use crate::control::{self, param, query_params};
use crate::error::{DomainSnafu, NodeApiError, Result};
use crate::public::{mutation_of, sandbox_of};
use crate::record::same_shape;
use crate::server::{Shared, journaled};

/// The name of the mount that a create's data disk is on the node.
pub(crate) const DATA_DISK_MOUNT: &str = "data-disk";

fn answer(result: Result<Response>) -> Response {
    result.unwrap_or_else(|error| public_response(&error, OperationKind::Other))
}

/// The version a path names, of `sandbox` and so of its tenant: any other is not there.
fn version_of(sandbox: SandboxId, text: &str) -> Result<DiskVersionId> {
    DiskVersionId::parse(text)
        .ok()
        .filter(|version| version.sandbox() == sandbox)
        .ok_or_else(|| NodeApiError::not_found(format!("disk version {text}")))
}

/// What a tenant is told of it: how often it was changed is the cell's own.
fn public_version(view: &VersionView) -> Result<public::DiskVersion> {
    let view = VersionView {
        amendments: 0,
        ..view.clone()
    };
    same_shape("a disk version", &view)
}

fn public_rules(rules: &VersionRules) -> public::DiskVersionRules {
    public::DiskVersionRules {
        keep_last_count: rules.keep_last_count.map(u64::from),
        keep_last_secs: rules.keep_last_secs,
        max_bytes: rules.max_bytes,
    }
}

/// The rules a body names: each at least 1, the count within what a node counts.
pub(crate) fn rules_of(rules: &public::DiskVersionRules) -> Result<VersionRules> {
    let keep_last_count = rules
        .keep_last_count
        .map(u32::try_from)
        .transpose()
        .map_err(|_| NodeApiError::invalid("keep_last_count is at most 4,294,967,295"))?;
    let rules = VersionRules {
        keep_last_count,
        keep_last_secs: rules.keep_last_secs,
        max_bytes: rules.max_bytes,
    };
    rules.check().context(DomainSnafu)?;
    Ok(rules)
}

fn public_page(page: &VersionPage) -> Result<public::DiskVersionPage> {
    Ok(public::DiskVersionPage {
        versions: page
            .versions
            .iter()
            .map(public_version)
            .collect::<Result<_>>()?,
        next_cursor: page.next_cursor.map(|sequence| sequence.to_string()),
        rules: public_rules(&page.rules),
        versions_bytes: page.versions_bytes,
        layers: u64::from(page.layers),
    })
}

fn labels_of(
    labels: Option<&std::collections::HashMap<String, String>>,
) -> BTreeMap<String, String> {
    labels
        .map(|labels| {
            labels
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// What a boot that the API server of a cell sends keeps versions of, and by which rules.
pub(crate) fn spec_of(
    tenant: &TenantId,
    versions: Option<&internal::NodeDiskVersions>,
) -> Result<Option<agentrun_domain::DiskVersionsSpec>> {
    let Some(versions) = versions else {
        return Ok(None);
    };
    let rules = match &versions.rules {
        Some(rules) => rules_of(&same_shape("the rules of disk versions", rules)?)?,
        None => VersionRules::default(),
    };
    Ok(Some(agentrun_domain::DiskVersionsSpec {
        root: versions.root == Some(true),
        root_from_version: (versions.root_from_version.as_deref())
            .map(|text| version_named(tenant, text))
            .transpose()?,
        rules,
    }))
}

/// The version a boot's data disk begins as, as the origin has it, where the API server of the
/// cell sent it along.
pub(crate) fn durable_of(
    tenant: &TenantId,
    versions: Option<&internal::NodeDiskVersions>,
) -> Result<Option<DurableVersion>> {
    let Some(durable) = versions.and_then(|versions| versions.durable.as_ref()) else {
        return Ok(None);
    };
    let objects = durable
        .objects
        .iter()
        .map(|object| {
            let copy = object.copy.as_deref().map(CopyId::parse).transpose();
            let copy = copy.map_err(|error| {
                NodeApiError::invalid(format!("disk_versions.durable: {}: {error}", object.name))
            })?;
            Ok(DurableObject {
                name: object.name.clone(),
                bytes: object.bytes,
                copy,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(DurableVersion {
        version: version_named(tenant, &durable.version_id)?,
        size_bytes: durable.size_bytes,
        origin: durable.origin_id.clone(),
        document: durable.document.clone(),
        objects,
    }))
}

/// The mount and the versions section a create's `data_disk` and `disk_versions` name.
pub(crate) fn data_disk_of(
    tenant: &TenantId,
    disk: Option<&public::DataDisk>,
    versions: Option<&public::DiskVersionsRequest>,
) -> Result<(
    Option<Declaration>,
    Option<agentrun_domain::DiskVersionsSpec>,
)> {
    let Some(disk) = disk else {
        let roots = versions.is_some_and(|versions| {
            versions.root == Some(true) || versions.root_from_version.is_some()
        });
        return match (versions, roots) {
            // Versions of the root alone: the rules are of the root, and there is no mount.
            (Some(versions), true) => Ok((None, Some(spec_of_request(tenant, versions)?))),
            (Some(_), false) => Err(NodeApiError::invalid(
                "disk_versions names neither data_disk nor the root: name what keeps versions",
            )),
            (None, _) => Ok((None, None)),
        };
    };
    let from_version = disk
        .from_version
        .as_deref()
        .map(|text| version_named(tenant, text))
        .transpose()?;
    if from_version.is_some() && (disk.owner.is_some() || disk.mode.is_some()) {
        return Err(NodeApiError::invalid(
            "data_disk.owner and data_disk.mode are of a fresh disk alone: one that begins as a \
             disk version has the owner and the mode of that version",
        ));
    }
    let mut source = serde_json::json!({
        "kind": "ephemeral",
        "size_bytes": u64::from(disk.size_gib) << 30,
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
        if let Some(version) = from_version {
            source.insert("from_version".to_owned(), serde_json::json!(version));
        }
    }
    let declaration = same_shape::<_, Declaration>(
        "data_disk",
        &serde_json::json!({
            "name": DATA_DISK_MOUNT,
            "guest_path": disk.path,
            "source": source,
            "snapshot_policy": "excluded",
        }),
    )?;
    let spec = match versions {
        Some(versions) => spec_of_request(tenant, versions)?,
        None => agentrun_domain::DiskVersionsSpec::default(),
    };
    Ok((Some(declaration), Some(spec)))
}

/// What a create of the node's own API asks of disk versions.
fn spec_of_request(
    tenant: &TenantId,
    versions: &public::DiskVersionsRequest,
) -> Result<agentrun_domain::DiskVersionsSpec> {
    Ok(agentrun_domain::DiskVersionsSpec {
        root: versions.root == Some(true),
        root_from_version: (versions.root_from_version.as_deref())
            .map(|text| version_named(tenant, text))
            .transpose()?,
        rules: match &versions.rules {
            Some(rules) => rules_of(rules)?,
            None => VersionRules::default(),
        },
    })
}

/// The version `text` names, of `tenant`: another tenant's version is not there, before any
/// store is asked.
fn version_named(tenant: &TenantId, text: &str) -> Result<DiskVersionId> {
    DiskVersionId::parse(text)
        .ok()
        .filter(|version| version.sandbox().tenant() == *tenant)
        .ok_or_else(|| NodeApiError::not_found(format!("disk version {text}")))
}

/// The cursor and the limit of a list's query.
fn page_of(params: &[(String, String)]) -> Result<(Option<u64>, u32)> {
    let limit = match param(params, "limit") {
        Some(text) => Some(
            text.parse::<u32>()
                .map_err(|_| NodeApiError::invalid("limit is 1 to 1,000"))?,
        ),
        None => None,
    };
    let limit = version_page_limit(limit).context(DomainSnafu)?;
    let cursor = param(params, "cursor")
        .map(parse_version_cursor)
        .transpose()
        .context(DomainSnafu)?;
    Ok((cursor, limit))
}

pub(crate) async fn take<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::TakeDiskVersionRequest = decode(&body, true)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsTake,
            &request,
        )?;
        let take = TakeVersion {
            mutation,
            labels: labels_of(request.labels.as_ref()),
            keep: request.keep == Some(true),
            durable: request.durable == Some(true),
            expires_after_secs: request.expires_after_secs,
            root: request.root == Some(true),
        };
        let (view, replayed) = shared
            .run(LaneKind::Versions, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.take_disk_version(sandbox, take)?, replayed))
            })
            .await?;
        Ok(replayable(
            StatusCode::CREATED,
            &public_version(&view)?,
            replayed,
        ))
    };
    answer(result.await)
}

pub(crate) async fn list<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let (_, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let params = query_params(raw.as_deref());
        let (cursor, limit) = page_of(&params)?;
        let page = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.disk_versions(sandbox, cursor, limit)?)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &public_page(&page)?, false))
    };
    answer(result.await)
}

pub(crate) async fn rules<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let request: public::DiskVersionRules = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsRules,
            &request,
        )?;
        let rules = rules_of(&request)?;
        let (page, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                // A node of its own holds no tenant's policy: the room of the node bounds the
                // space.
                let page = engine.set_disk_version_rules(sandbox, mutation, rules, None)?;
                Ok((page, replayed))
            })
            .await?;
        Ok(replayable(StatusCode::OK, &public_page(&page)?, replayed))
    };
    answer(result.await)
}

pub(crate) async fn amend<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path((target, version)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let version = version_of(sandbox, &version)?;
        let request: public::AmendDiskVersionRequest = decode(&body, false)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsAmend,
            &serde_json::json!({ "version": version, "request": request }),
        )?;
        let amend = AmendVersion {
            mutation,
            labels: labels_of(request.labels.as_ref()),
            keep: request.keep,
            durable: request.durable,
            expires_after_secs: request.expires_after_secs,
        };
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((
                    engine.amend_disk_version(sandbox, version, amend)?,
                    replayed,
                ))
            })
            .await?;
        Ok(replayable(
            StatusCode::OK,
            &public_version(&view)?,
            replayed,
        ))
    };
    answer(result.await)
}

pub(crate) async fn delete<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    headers: HeaderMap,
    Path((target, version)): Path<(String, String)>,
) -> Response {
    let result = async {
        let (tenant, sandbox) = sandbox_of(&shared, &headers, &target)?;
        let version = version_of(sandbox, &version)?;
        let mutation = mutation_of(
            &headers,
            tenant,
            &sandbox,
            DigestRoute::SandboxesDiskVersionsDelete,
            &serde_json::json!({ "version": version }),
        )?;
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((
                    engine.delete_disk_version(sandbox, version, mutation)?,
                    replayed,
                ))
            })
            .await?;
        Ok(replayable(
            StatusCode::OK,
            &public_version(&view)?,
            replayed,
        ))
    };
    answer(result.await)
}

// ---- the same calls, asked by the API server of a cell

fn cell_version(view: &VersionView) -> Result<internal::DiskVersion> {
    same_shape("a disk version", view)
}

fn cell_page(page: &VersionPage) -> Result<internal::DiskVersionPage> {
    Ok(internal::DiskVersionPage {
        versions: page
            .versions
            .iter()
            .map(cell_version)
            .collect::<Result<_>>()?,
        next_cursor: page.next_cursor.map(|sequence| sequence.to_string()),
        rules: same_shape("the rules of disk versions", &public_rules(&page.rules))?,
        versions_bytes: page.versions_bytes,
        layers: u64::from(page.layers),
    })
}

fn cell_answer(result: Result<Response>) -> Response {
    control::answer(result, OperationKind::Other)
}

pub(crate) async fn cell_take<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = control::sandbox_id(&target)?;
        let request: internal::NodeDiskVersionTakeRequest = cell_decode(&body)?;
        let mutation = control::mutation_of(&request.mutation, &sandbox, None)?;
        let take = TakeVersion {
            mutation,
            labels: labels_of(request.take.labels.as_ref()),
            keep: request.take.keep == Some(true),
            durable: request.take.durable == Some(true),
            expires_after_secs: request.take.expires_after_secs,
            root: request.take.root == Some(true),
        };
        let (view, replayed) = shared
            .run(LaneKind::Versions, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((engine.take_disk_version(sandbox, take)?, replayed))
            })
            .await?;
        Ok(replayable(
            StatusCode::CREATED,
            &cell_version(&view)?,
            replayed,
        ))
    };
    cell_answer(result.await)
}

pub(crate) async fn cell_list<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    RawQuery(raw): RawQuery,
) -> Response {
    let result = async {
        let sandbox = control::sandbox_id(&target)?;
        let params = query_params(raw.as_deref());
        control::check_tenant(&sandbox, control::tenant_of(&params)?.as_str())?;
        let (cursor, limit) = page_of(&params)?;
        let page = shared
            .run(LaneKind::Reads, move |engine| {
                Ok(engine.disk_versions(sandbox, cursor, limit)?)
            })
            .await?;
        Ok(replayable(StatusCode::OK, &cell_page(&page)?, false))
    };
    cell_answer(result.await)
}

pub(crate) async fn cell_rules<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path(target): Path<String>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = control::sandbox_id(&target)?;
        let request: internal::NodeDiskVersionRulesRequest = cell_decode(&body)?;
        let mutation = control::mutation_of(&request.mutation, &sandbox, None)?;
        let rules = rules_of(&same_shape("the rules of disk versions", &request.rules)?)?;
        let bound = request.bound_bytes;
        let (page, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                let page = engine.set_disk_version_rules(sandbox, mutation, rules, bound)?;
                Ok((page, replayed))
            })
            .await?;
        Ok(replayable(StatusCode::OK, &cell_page(&page)?, replayed))
    };
    cell_answer(result.await)
}

pub(crate) async fn cell_amend<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path((target, version)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = control::sandbox_id(&target)?;
        let version = version_of(sandbox, &version)?;
        let request: internal::NodeDiskVersionAmendRequest = cell_decode(&body)?;
        let mutation = control::mutation_of(&request.mutation, &sandbox, None)?;
        let amend = AmendVersion {
            mutation,
            labels: labels_of(request.amend.labels.as_ref()),
            keep: request.amend.keep,
            durable: request.amend.durable,
            expires_after_secs: request.amend.expires_after_secs,
        };
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((
                    engine.amend_disk_version(sandbox, version, amend)?,
                    replayed,
                ))
            })
            .await?;
        Ok(replayable(StatusCode::OK, &cell_version(&view)?, replayed))
    };
    cell_answer(result.await)
}

pub(crate) async fn cell_delete<D: Driver + 'static>(
    State(shared): State<Arc<Shared<D>>>,
    Path((target, version)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let result = async {
        let sandbox = control::sandbox_id(&target)?;
        let version = version_of(sandbox, &version)?;
        let request: internal::NodeDiskVersionDeleteRequest = cell_decode(&body)?;
        let mutation = control::mutation_of(&request.mutation, &sandbox, None)?;
        let (view, replayed) = shared
            .run(LaneKind::Mutations, move |engine| {
                let replayed =
                    journaled(engine, &sandbox, &mutation.operation_id, &mutation.digest)?;
                Ok((
                    engine.delete_disk_version(sandbox, version, mutation)?,
                    replayed,
                ))
            })
            .await?;
        Ok(replayable(StatusCode::OK, &cell_version(&view)?, replayed))
    };
    cell_answer(result.await)
}

#[cfg(test)]
#[path = "disk_versions.test.rs"]
mod tests;
