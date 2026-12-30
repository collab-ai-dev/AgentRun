//! What serves each route of the table: it reads the path, the query and the body, runs one
//! transaction of the logic layer, and answers.

use agentrun_identity::{NodeId, SandboxId};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use serde::Deserialize;

use super::{
    AccessRole, Call, Reply, TEMPLATE_GENERATION_HEADER, TEMPLATE_MARK_HEADER,
    TOOLKIT_REVISION_HEADER, bad_request, made_status,
};
use crate::backend::{Access, Tx};
use crate::error::{Refusal, Result, StoreError, refuse};
use crate::logic::policy_feed::Poll;
use crate::logic::{
    PAGE_DEFAULT, PAGE_MAX, anchors, archives, artifacts, condemnations, copies,
    disk_version_index, disk_versions, evacuations, handoffs, network, nodes, notices, operations,
    retention, templates, tenants, tenures, toolkits,
};

fn uuid(text: &str) -> Result<agentrun_identity::Uuid> {
    agentrun_identity::Uuid::parse(text).map_err(|_| bad_request(format!("{text:?} is not a UUID")))
}

/// The page a query asks for. One outside the bounds is refused: a reader that got fewer rows than
/// it asked for could take them for the last.
fn page(limit: Option<i64>) -> Result<i64> {
    let limit = limit.unwrap_or(PAGE_DEFAULT);
    if (1..=PAGE_MAX).contains(&limit) {
        return Ok(limit);
    }
    Err(bad_request(format!("limit is 1 to {PAGE_MAX}")))
}

/// One line for a change of what the cell serves or keeps: the role that asked, and of what.
fn note(c: &Call<'_>, change: &'static str, object: impl std::fmt::Display) {
    let id = c.headers.get(agentrun_telemetry::REQUEST_ID_HEADER);
    let request_id = id.and_then(|id| id.to_str().ok());
    tracing::info!(request_id, role = c.role.as_str(), %object, change);
}

/// The sandbox a page starts after. A text that is none would start it in the middle of the order,
/// and what is before it would never be read.
fn after_sandbox(after: Option<String>) -> Result<Option<String>> {
    match &after {
        Some(text) if SandboxId::parse(text).is_err() => {
            Err(bad_request("after is the sandbox ID of a page before"))
        }
        _ => Ok(after),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WatchQuery {
    epoch: Option<String>,
    after: Option<u64>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetirementQuery {
    confirm: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplicatedQuery {
    node_id: String,
    instance_uid: String,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchivedQuery {
    tenant_id: String,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactQuery {
    reader: Option<String>,
    contents: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReaderQuery {
    reader: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateQuery {
    reader: String,
    version: Option<i64>,
    kind: Option<models::WarmTemplateKind>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TenantQuery {
    tenant_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UsageQuery {
    tenant_id: String,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerPageQuery {
    owner: String,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionsQuery {
    reader: String,
    after: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangesQuery {
    epoch: Option<String>,
    generation: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticesQuery {
    after: Option<i64>,
    limit: Option<i64>,
}

/// What the notice a node answered says.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgetQuery {
    kind: models::NodeNoticeKind,
    subject: String,
    node_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionQuery {
    version: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingQuery {
    after: Option<i64>,
    limit: Option<i64>,
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpiredQuery {
    before: i64,
    after: Option<String>,
    limit: Option<i64>,
    kind: Option<String>,
}

/// The place in a feed a query names. A revision is of one history, so one without its epoch says
/// nothing.
fn mark_of(epoch: Option<String>, revision: Option<u64>) -> Result<FeedMark> {
    let revision = revision.unwrap_or(0);
    match epoch {
        Some(epoch) => Ok(FeedMark { epoch, revision }),
        None if revision == 0 => Ok(FeedMark::default()),
        None => Err(bad_request("a revision is asked after with its epoch")),
    }
}

/// The marks of the entity tags a conditional read sends.
fn held_marks(headers: &HeaderMap) -> Vec<FeedMark> {
    let lists = headers.get_all(header::IF_NONE_MATCH);
    let tags = lists.iter().filter_map(|list| list.to_str().ok());
    tags.flat_map(|list| list.split(','))
        .filter_map(|tag| {
            let tag = tag.trim().trim_start_matches("W/");
            FeedMark::parse(tag.trim_matches('"'))
        })
        .collect()
}

/// The operation kinds a query names, separated by commas; none where it names none.
fn kinds_of(text: Option<&str>) -> Result<Vec<models::OperationKind>> {
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    text.split(',')
        .map(|kind| match operations::kind_named(kind)? {
            Some(kind) => Ok(kind),
            None => Err(bad_request(format!("no operation kind {kind:?}"))),
        })
        .collect()
}

// ---- tenants and policies

pub(super) fn post_tenant(c: &Call<'_>) -> Result<Reply> {
    let request: models::TenantRegistration = c.body()?;
    let reply = c.create(|tx| {
        let r = tenants::register(tx, &request)?;
        Ok((r.record, r.created))
    })?;
    // Each start of an API server asks for each of its tenants.
    if reply.status == StatusCode::CREATED {
        note(c, "a tenant is registered", &request.name);
    }
    Ok(reply)
}

pub(super) fn post_policy(c: &Call<'_>) -> Result<Reply> {
    let request: models::TenantPolicy = c.body()?;
    let reply = c.write(|tx| tenants::put_policy(tx, &request))?;
    let (tenant, epoch, revoked) = (&request.tenant_id, request.auth_epoch, request.revoked);
    let object = format_args!("{tenant} auth_epoch={epoch} revoked={revoked}");
    note(c, "a tenant's policy is written", object);
    Ok(reply)
}

pub(super) fn get_snapshot(c: &Call<'_>) -> Result<Reply> {
    let held = held_marks(&c.headers);
    let feed = c.store().policy_feed();
    let (answer, mark, generation) = match c.transaction(Access::Read, |tx| feed.poll(tx, &held))? {
        Poll::NotModified { mark, generation } => {
            (Reply::empty(StatusCode::NOT_MODIFIED), mark, generation)
        }
        Poll::Snapshot {
            mark,
            generation,
            body,
        } => {
            let snapshot = Reply::of(StatusCode::OK, "application/json", body);
            (snapshot, mark, generation)
        }
    };
    let answer = answer.tagged(&mark);
    let generation = format!("{}.{generation}", mark.epoch);
    Ok(match HeaderValue::from_str(&generation) {
        Ok(generation) => answer.with(TEMPLATE_GENERATION_HEADER, generation),
        Err(_) => answer,
    })
}

pub(super) fn put_profile(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let profile_id = c.param("profile_id")?;
    let request: models::StoreWarmProfileSet = c.body()?;
    c.write(|tx| tenants::put_profile(tx, tenant_id, profile_id, &request))
}

pub(super) fn delete_profile(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let profile_id = c.param("profile_id")?;
    c.write(|tx| tenants::delete_profile(tx, tenant_id, profile_id))
}

pub(super) fn put_profile_failure(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let profile_id = c.param("profile_id")?;
    let request: models::StoreWarmFailureRecord = c.body()?;
    c.write(|tx| tenants::put_failure(tx, tenant_id, profile_id, &request))
}

// ---- nodes and tenures

pub(super) fn get_nodes_snapshot(c: &Call<'_>) -> Result<Reply> {
    c.read(nodes::snapshot)
}

pub(super) fn get_nodes_watch(c: &Call<'_>) -> Result<Reply> {
    // The admin worker reaps lost nodes from it, and the collector reads the admitted
    // incarnations it delivers condemnations to.
    let q: WatchQuery = c.query()?;
    let after = mark_of(q.epoch, q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| nodes::watch(tx, &after, limit))
}

pub(super) fn post_contacts(c: &Call<'_>) -> Result<Reply> {
    let request: models::NodeContacts = c.body()?;
    c.write(|tx| nodes::contacts(tx, &request))
}

pub(super) fn post_contacts_query(c: &Call<'_>) -> Result<Reply> {
    let query: models::NodeContactQuery = c.body()?;
    c.read(|tx| nodes::last_contacts(tx, &query))
}

pub(super) fn post_registry_node(c: &Call<'_>) -> Result<Reply> {
    let request: models::NodeRecord = c.body()?;
    c.write(|tx| nodes::register(tx, &request))
}

pub(super) fn delete_incarnation(c: &Call<'_>) -> Result<Reply> {
    let node_id = c.param("node_id")?;
    let instance_uid = c.param("instance_uid")?;
    let q: RetirementQuery = c.query()?;
    let confirms = q.confirm.unwrap_or(false);
    let reply = c.write(|tx| nodes::retire_for_good(tx, node_id, instance_uid, confirms))?;
    let object = format_args!("{node_id}/{instance_uid}");
    note(c, "a node's incarnation is retired", object);
    Ok(reply)
}

pub(super) fn settle_incarnation(c: &Call<'_>) -> Result<Reply> {
    let node_id = c.param("node_id")?;
    let instance_uid = c.param("instance_uid")?;
    let request: models::RetiredRunsRequest = c.body()?;
    c.write(|tx| nodes::settle_retired(tx, node_id, instance_uid, &request))
}

pub(super) fn get_retired_incarnations(c: &Call<'_>) -> Result<Reply> {
    c.read(nodes::unsettled)
}

pub(super) fn put_tenure(c: &Call<'_>) -> Result<Reply> {
    let name = c.param("cell_id")?;
    if name.starts_with(tenures::COLLECTOR_PREFIX) != (c.role == AccessRole::Collector) {
        return refuse(
            Refusal::Forbidden,
            "a collector claims only an origin's tenure, the admin worker only the cell's",
        );
    }
    if name.is_empty() || name.len() > 256 {
        return Err(bad_request("a tenure's name is 1 to 256 bytes"));
    }
    let request: models::ReapLeaseClaim = c.body()?;
    c.write(|tx| tenures::claim(tx, name, &request))
}

// ---- operations

pub(super) fn post_operation(c: &Call<'_>) -> Result<Reply> {
    let request: models::OperationCreateRequest = c.body()?;
    let limits = c.store().limits();
    c.create(|tx| {
        let made = operations::create(tx, &request, &limits)?;
        Ok((made.view, made.created))
    })
}

pub(super) fn post_operations_query(c: &Call<'_>) -> Result<Reply> {
    let query: models::OperationQuery = c.body()?;
    c.read(|tx| operations::changed(tx, &query))
}

pub(super) fn get_pending_operations(c: &Call<'_>) -> Result<Reply> {
    let q: PendingQuery = c.query()?;
    let after = q.after.unwrap_or(0);
    let limit = page(q.limit)?;
    c.read(|tx| {
        let kinds = kinds_of(q.kind.as_deref())?;
        operations::pending(tx, &kinds, after, limit)
    })
}

pub(super) fn get_expired_operations(c: &Call<'_>) -> Result<Reply> {
    let q: ExpiredQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| {
        let kinds = kinds_of(q.kind.as_deref())?;
        let after = q
            .after
            .as_deref()
            .map(operations::ExpiredAfter::parse)
            .transpose()?;
        operations::expired(tx, &kinds, q.before, after.as_ref(), limit)
    })
}

pub(super) fn get_operation(c: &Call<'_>) -> Result<Reply> {
    let operation_id = c.param("operation_id")?;
    let id = uuid(operation_id)?;
    c.read(|tx| operations::get(tx, &id))
}

pub(super) fn patch_operation(c: &Call<'_>) -> Result<Reply> {
    let operation_id = c.param("operation_id")?;
    let id = uuid(operation_id)?;
    let request: models::OperationUpdateRequest = c.body()?;
    c.write(|tx| operations::update(tx, &id, &request))
}

pub(super) fn post_migration_failure(c: &Call<'_>) -> Result<Reply> {
    let operation_id = c.param("operation_id")?;
    let id = uuid(operation_id)?;
    let request: models::MigrationFailureRequest = c.body()?;
    c.write(|tx| operations::fail_migration(tx, &id, &request))
}

pub(super) fn post_operation_failure(c: &Call<'_>) -> Result<Reply> {
    let operation_id = c.param("operation_id")?;
    let id = uuid(operation_id)?;
    let request: models::OperationFailureRequest = c.body()?;
    c.write(|tx| operations::fail(tx, &id, &request))
}

pub(super) fn post_operation_lease(c: &Call<'_>) -> Result<Reply> {
    let operation_id = c.param("operation_id")?;
    let id = uuid(operation_id)?;
    let request: models::OperationLeaseRequest = c.body()?;
    c.write(|tx| operations::lease(tx, &id, &request))
}

// ---- anchors

pub(super) fn get_pending_anchors(c: &Call<'_>) -> Result<Reply> {
    let q: PageQuery = c.query()?;
    let after = after_sandbox(q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| anchors::pending(tx, after.as_deref(), limit))
}

pub(super) fn get_replicated_anchors(c: &Call<'_>) -> Result<Reply> {
    let q: ReplicatedQuery = c.query()?;
    let after = after_sandbox(q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| anchors::replicated(tx, &q.node_id, &q.instance_uid, after.as_deref(), limit))
}

pub(super) fn get_archived_anchors(c: &Call<'_>) -> Result<Reply> {
    let q: ArchivedQuery = c.query()?;
    let after = after_sandbox(q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| anchors::archived(tx, &q.tenant_id, after.as_deref(), limit))
}

pub(super) fn get_archived_counts(c: &Call<'_>) -> Result<Reply> {
    c.read(anchors::archived_counts)
}

pub(super) fn post_anchor_states(c: &Call<'_>) -> Result<Reply> {
    let request: models::AnchorStateQuery = c.body()?;
    c.read(|tx| anchors::states(tx, &request))
}

pub(super) fn post_anchor_prune(c: &Call<'_>) -> Result<Reply> {
    let request: models::AnchorPruneRequest = c.body()?;
    c.write(|tx| retention::prune(tx, &request))
}

pub(super) fn get_anchor(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    c.read(|tx| anchors::get(tx, sandbox_id))
}

pub(super) fn put_anchor(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    let request: models::AnchorCommand = c.body()?;
    c.write(|tx| anchors::put(tx, sandbox_id, &request))
}

// ---- node-driven commits

fn stale_archive(objects: Vec<String>) -> models::ArchiveCommitAnswer {
    models::ArchiveCommitAnswer {
        outcome: models::ArchiveCommitOutcome::StaleCopies,
        stale: Some(objects),
    }
}

fn stale_replica(objects: Vec<String>) -> models::ReplicaCommitAnswer {
    models::ReplicaCommitAnswer {
        outcome: models::ReplicaCommitOutcome::StaleCopies,
        stale: Some(objects),
    }
}

fn stale_ready(objects: Vec<String>) -> models::ArtifactReadyAnswer {
    models::ArtifactReadyAnswer {
        outcome: models::ArtifactReadyOutcome::StaleCopies,
        record: None,
        stale: Some(objects),
    }
}

pub(super) fn post_archive_commit(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreArchiveCommit = c.body()?;
    c.commit(stale_archive, |tx| {
        let outcome = archives::commit(tx, &request)?;
        Ok(models::ArchiveCommitAnswer::new(outcome))
    })
}

pub(super) fn post_archive_abandon(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreArchiveAbandon = c.body()?;
    c.write(|tx| {
        let outcome = archives::abandon(tx, &request)?;
        Ok(models::ArchiveAbandonAnswer { outcome })
    })
}

pub(super) fn post_handoff_commit(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreHandoffCommit = c.body()?;
    c.write(|tx| archives::handoff(tx, &request))
}

pub(super) fn post_replica_commit(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreReplicaCommit = c.body()?;
    c.commit(stale_replica, |tx| {
        let outcome = archives::replica_commit(tx, &request)?;
        Ok(models::ReplicaCommitAnswer::new(outcome))
    })
}

pub(super) fn post_replica_release(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreReplicaRelease = c.body()?;
    c.write(|tx| {
        let outcome = archives::replica_release(tx, &request)?;
        Ok(models::ReplicaReleaseAnswer { outcome })
    })
}

// ---- durable disk versions

fn stale_disk_version(objects: Vec<String>) -> models::DiskVersionCommitAnswer {
    models::DiskVersionCommitAnswer {
        stale: Some(objects),
        ..models::DiskVersionCommitAnswer::new(models::DiskVersionCommitOutcome::StaleCopies)
    }
}

pub(super) fn post_disk_version_commit(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreDiskVersionCommit = c.body()?;
    c.commit(stale_disk_version, |tx| disk_versions::commit(tx, &request))
}

/// Each version is ended in a transaction of its own, or one tenant's count would be held while
/// another tenant's record is waited for. One that cannot be ended is named in the log and passed
/// by: it keeps none after it alive.
pub(super) fn post_disk_version_expirations(c: &Call<'_>) -> Result<Reply> {
    let request: models::DiskVersionExpiryRequest = c.body()?;
    let grace_ms = i64::try_from(request.grace_secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
    let limit = i64::from(request.limit);
    let due = c.transaction(Access::Read, |tx| {
        disk_versions::due(tx, grace_ms, request.after.as_ref(), limit)
    })?;
    let full = due.len() as i64 >= limit;
    let mut answer = models::DiskVersionExpiryAnswer::new(0, 0);
    for place in due {
        let ended = c.transaction(Access::Write, |tx| {
            disk_versions::expire(tx, &place.version, grace_ms)
        });
        let version = place.version.clone();
        answer.next = Some(place);
        match ended {
            Ok(ended) => answer.ended += u64::from(ended),
            // The database itself is away: nothing after this one would be ended either.
            Err(error @ StoreError::Unavailable { .. }) => return Err(error),
            Err(error) => {
                answer.failed += 1;
                tracing::error!(%version, %error, "a disk version past its end time is not ended");
                if matches!(error, StoreError::TimedOut { .. }) {
                    // A row that another holds, or the end of the call's own time: the next page
                    // begins after it.
                    return Reply::json(StatusCode::OK, &answer);
                }
            }
        }
    }
    answer.next = answer.next.filter(|_| full);
    Reply::json(StatusCode::OK, &answer)
}

pub(super) fn get_disk_version(c: &Call<'_>) -> Result<Reply> {
    let q: TenantQuery = c.query()?;
    let version = c.param("version")?;
    c.read(|tx| disk_versions::record(tx, version, &q.tenant_id))
}

pub(super) fn amend_disk_version(c: &Call<'_>) -> Result<Reply> {
    let version = c.param("version")?;
    let request: models::DiskVersionRecordAmend = c.body()?;
    c.write(|tx| disk_versions::amend(tx, version, &request))
}

pub(super) fn release_disk_version(c: &Call<'_>) -> Result<Reply> {
    let version = c.param("version")?;
    let request: models::DiskVersionRecordRelease = c.body()?;
    c.write(|tx| disk_versions::release(tx, version, &request))
}

// ---- the disk versions of a tenant, as the nodes tell of them

pub(super) fn post_disk_version_report(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreDiskVersionReport = c.body()?;
    c.write(|tx| disk_version_index::report(tx, &request))
}

/// The sandboxes that the page does not name end a few at a time: a node that lost its disk names
/// none, and had any number of them.
pub(super) fn post_disk_version_roster(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreDiskVersionRoster = c.body()?;
    loop {
        let (answer, more) =
            c.transaction(Access::Write, |tx| disk_version_index::roster(tx, &request))?;
        if !more {
            return Reply::json(StatusCode::OK, &answer);
        }
    }
}

pub(super) fn post_disk_version_query(c: &Call<'_>) -> Result<Reply> {
    let query: models::DiskVersionIndexQuery = c.body()?;
    c.read(|tx| disk_version_index::query(tx, &query))
}

pub(super) fn get_disk_version_entry(c: &Call<'_>) -> Result<Reply> {
    let q: TenantQuery = c.query()?;
    let version = c.param("version")?;
    c.read(|tx| disk_version_index::get(tx, version, &q.tenant_id))
}

pub(super) fn get_disk_version_usage(c: &Call<'_>) -> Result<Reply> {
    let q: UsageQuery = c.query()?;
    let after = after_sandbox(q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| disk_version_index::usage_page(tx, &q.tenant_id, after.as_deref(), limit))
}

// ---- handoff recoveries

pub(super) fn get_handoffs(c: &Call<'_>) -> Result<Reply> {
    let q: PageQuery = c.query()?;
    let after = after_sandbox(q.after)?;
    let limit = page(q.limit)?;
    c.read(|tx| handoffs::list(tx, after.as_deref(), limit))
}

pub(super) fn get_handoff(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    c.read(|tx| handoffs::get(tx, sandbox_id))
}

pub(super) fn assign_handoff(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    let request: models::HandoffAssignRequest = c.body()?;
    c.write(|tx| handoffs::assign(tx, sandbox_id, &request))
}

pub(super) fn confirm_handoff(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    let request: models::HandoffConfirmRequest = c.body()?;
    c.write(|tx| handoffs::confirm(tx, sandbox_id, &request))
}

pub(super) fn exhaust_handoff(c: &Call<'_>) -> Result<Reply> {
    let sandbox_id = c.param("sandbox_id")?;
    c.write(|tx| handoffs::exhaust(tx, sandbox_id))
}

// ---- evacuations and notices

pub(super) fn get_evacuations(c: &Call<'_>) -> Result<Reply> {
    let q: PageQuery = c.query()?;
    if q.after
        .as_deref()
        .is_some_and(|after| NodeId::parse(after).is_err())
    {
        return Err(bad_request("after is the node ID of a page before"));
    }
    let limit = page(q.limit)?;
    c.read(|tx| evacuations::list(tx, q.after.as_deref(), limit))
}

pub(super) fn post_evacuation(c: &Call<'_>) -> Result<Reply> {
    let request: models::EvacuationStart = c.body()?;
    c.write(|tx| evacuations::start(tx, &request))
}

pub(super) fn get_evacuation(c: &Call<'_>) -> Result<Reply> {
    let node_id = c.param("node_id")?;
    c.read(|tx| evacuations::get(tx, node_id))
}

pub(super) fn cancel_evacuation(c: &Call<'_>) -> Result<Reply> {
    let node_id = c.param("node_id")?;
    c.write(|tx| evacuations::cancel(tx, node_id))
}

pub(super) fn progress_evacuation(c: &Call<'_>) -> Result<Reply> {
    let node_id = c.param("node_id")?;
    let request: models::EvacuationProgress = c.body()?;
    c.write(|tx| evacuations::progress(tx, node_id, &request))
}

pub(super) fn get_notices(c: &Call<'_>) -> Result<Reply> {
    let q: NoticesQuery = c.query()?;
    let after = q.after.unwrap_or(0);
    let limit = page(q.limit)?;
    c.read(|tx| notices::page(tx, after, limit))
}

pub(super) fn post_notices(c: &Call<'_>) -> Result<Reply> {
    let request: models::NodeNoticeBatch = c.body()?;
    c.change(|tx| notices::owe_batch(tx, &request))
}

pub(super) fn delete_notice(c: &Call<'_>) -> Result<Reply> {
    let id = c.number("notice_id", "a notice ID")?;
    let q: ForgetQuery = c.query()?;
    c.change(|tx| notices::forget(tx, id, q.kind, &q.subject, &q.node_id))
}

// ---- artifacts

pub(super) fn post_artifact(c: &Call<'_>) -> Result<Reply> {
    let request: models::ArtifactStageRequest = c.body()?;
    let pushed = c.store().limits().pushed;
    c.create(|tx| Ok((artifacts::stage(tx, &request, pushed)?, true)))
}

pub(super) fn post_artifact_query(c: &Call<'_>) -> Result<Reply> {
    let request: models::ArtifactQueryRequest = c.body()?;
    c.read(|tx| artifacts::query(tx, &request))
}

pub(super) fn get_artifact(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let q: ArtifactQuery = c.query()?;
    if c.role == AccessRole::ApiServer && q.reader.is_none() {
        return Err(bad_request("an API server's read names its reader"));
    }
    let contents = q.contents.unwrap_or(true);
    c.read(|tx| artifacts::read(tx, artifact_id, q.reader.as_deref(), contents))
}

pub(super) fn delete_artifact(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let q: TenantQuery = c.query()?;
    c.marked(
        TEMPLATE_MARK_HEADER,
        |tx| artifacts::delete(tx, artifact_id, &q.tenant_id),
        templates::marked,
    )
}

pub(super) fn seal_artifact(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let request: models::ArtifactSealRequest = c.body()?;
    c.write(|tx| artifacts::seal(tx, artifact_id, &request))
}

pub(super) fn ready_artifact(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let request: models::ArtifactReadyRequest = c.body()?;
    c.commit(stale_ready, |tx| {
        let record = artifacts::ready(tx, artifact_id, &request)?;
        let outcome = models::ArtifactReadyOutcome::Ready;
        Ok(models::ArtifactReadyAnswer::new(outcome, Some(record)))
    })
}

// ---- collection

pub(super) fn post_reached(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let request: models::ObjectReachQuery = c.body()?;
    c.read(|tx| condemnations::reach(tx, origin_id, &request))
}

pub(super) fn post_present_copies(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let request: models::OriginCopiesRequest = c.body()?;
    c.read(|tx| copies::present(tx, origin_id, &request))
}

pub(super) fn post_missing_copies(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let request: models::OriginMissingCopies = c.body()?;
    c.write(|tx| copies::lose(tx, origin_id, &request))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CopiesQuery {
    after: Option<String>,
    before: i64,
    limit: Option<i64>,
}

pub(super) fn get_copies(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let q: CopiesQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| copies::page(tx, origin_id, q.before, q.after.as_deref(), limit))
}

pub(super) fn get_lost_artifacts(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let q: PageQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| copies::lost_artifacts(tx, origin_id, q.after.as_deref(), limit))
}

pub(super) fn get_condemnations(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    c.read(|tx| condemnations::list(tx, origin_id))
}

pub(super) fn get_condemnation(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let id = c.number("condemnation_id", "a condemnation ID")?;
    c.read(|tx| condemnations::read(tx, origin_id, id))
}

pub(super) fn post_condemnation(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let request: models::CondemnationRecordRequest = c.body()?;
    c.write(|tx| condemnations::record(tx, origin_id, &request))
}

pub(super) fn put_decision(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let id = c.number("condemnation_id", "a condemnation ID")?;
    let request: models::CondemnationDecisionRequest = c.body()?;
    let reply = c.write(|tx| condemnations::decide(tx, origin_id, id, &request))?;
    let claimed = request.claimed.len();
    let object = format_args!("{origin_id}/{id} claimed={claimed}");
    note(c, "a condemnation is decided", object);
    Ok(reply)
}

pub(super) fn put_purge(c: &Call<'_>) -> Result<Reply> {
    let origin_id = c.param("origin_id")?;
    let id = c.number("condemnation_id", "a condemnation ID")?;
    let request: models::CondemnationPurgeRequest = c.body()?;
    c.write(|tx| condemnations::purge(tx, origin_id, id, &request))
}

pub(super) fn get_decided(c: &Call<'_>) -> Result<Reply> {
    c.read(condemnations::decided)
}

// ---- templates

pub(super) fn get_templates(c: &Call<'_>) -> Result<Reply> {
    let q: OwnerPageQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| templates::list(tx, &q.owner, q.after.as_deref(), limit))
}

pub(super) fn post_template(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreTemplateRegistration = c.body()?;
    // The admin worker registers the version a publication made.
    if c.role != AccessRole::ApiServer && request.verified.is_some() {
        return refuse(
            Refusal::Forbidden,
            "the API server alone states what a node verified",
        );
    }
    let registered = c.transaction(Access::Write, |tx| {
        let r = templates::register(tx, &request)?;
        let mark = templates::mark(tx, &request.owner, &request.name)?;
        Ok((r, mark))
    });
    match registered {
        Err(StoreError::Unproven { objects, .. }) => Reply::json(
            StatusCode::ACCEPTED,
            &models::StoreTemplateProofs { objects },
        ),
        registered => {
            let (r, mark) = registered?;
            let answer = Reply::json(made_status(r.created), &r.record)?;
            Ok(answer.with_mark(TEMPLATE_MARK_HEADER, mark))
        }
    }
}

pub(super) fn post_template_startup(c: &Call<'_>) -> Result<Reply> {
    let request: models::StoreTemplateStartupRecord = c.body()?;
    c.marked(
        TEMPLATE_MARK_HEADER,
        |tx| templates::record_startup(tx, &request),
        templates::marked,
    )
}

pub(super) fn get_distributed(c: &Call<'_>) -> Result<Reply> {
    c.read(templates::distributed)
}

pub(super) fn get_catalog(c: &Call<'_>) -> Result<Reply> {
    let q: PageQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| templates::catalog(tx, q.after.as_deref(), limit))
}

pub(super) fn get_catalog_changes(c: &Call<'_>) -> Result<Reply> {
    let q: ChangesQuery = c.query()?;
    let since = mark_of(q.epoch, q.generation)?;
    c.read(|tx| templates::changes(tx, &since))
}

pub(super) fn get_template(c: &Call<'_>) -> Result<Reply> {
    let owner = c.param("owner")?;
    let name = c.param("name")?;
    let q: TemplateQuery = c.query()?;
    let kind = q.kind.unwrap_or(models::WarmTemplateKind::Latest);
    c.read(|tx| templates::read(tx, Some(&q.reader), owner, name, q.version, kind))
}

pub(super) fn get_template_version(c: &Call<'_>) -> Result<Reply> {
    let artifact = c.param("artifact_id")?;
    let q: ReaderQuery = c.query()?;
    c.read(|tx| templates::by_artifact(tx, &q.reader, artifact))
}

pub(super) fn delete_template(c: &Call<'_>) -> Result<Reply> {
    let owner = c.param("owner")?;
    let name = c.param("name")?;
    let q: VersionQuery = c.query()?;
    c.marked(
        TEMPLATE_MARK_HEADER,
        |tx| templates::delete(tx, owner, name, q.version),
        |tx| templates::mark(tx, owner, name),
    )
}

pub(super) fn get_template_versions(c: &Call<'_>) -> Result<Reply> {
    let owner = c.param("owner")?;
    let name = c.param("name")?;
    let q: VersionsQuery = c.query()?;
    let limit = page(q.limit)?;
    c.read(|tx| templates::versions(tx, Some(&q.reader), owner, name, q.after, limit))
}

pub(super) fn put_template_distribution(c: &Call<'_>) -> Result<Reply> {
    let owner = c.param("owner")?;
    let name = c.param("name")?;
    let request: models::StoreTemplateDistribution = c.body()?;
    c.marked(
        TEMPLATE_MARK_HEADER,
        |tx| templates::distribute(tx, owner, name, &request),
        |tx| templates::mark(tx, owner, name),
    )
}

// ---- toolkits and tools releases

/// Runs one write of the toolkits or their hosts; the answer names the list's revision.
fn write_toolkits<T: serde::Serialize>(
    c: &Call<'_>,
    body: impl Fn(&mut dyn Tx) -> Result<T>,
) -> Result<Reply> {
    c.marked(TOOLKIT_REVISION_HEADER, body, |tx| {
        toolkits::revision(tx).map(Some)
    })
}

pub(super) fn get_toolkits(c: &Call<'_>) -> Result<Reply> {
    let held = held_marks(&c.headers);
    let catalog = c.transaction(Access::Read, |tx| {
        if !held.is_empty() {
            let mark = toolkits::mark(tx)?;
            if held.contains(&mark) {
                return Ok(Err(mark));
            }
        }
        toolkits::catalog(tx).map(Ok)
    })?;
    match catalog {
        Err(mark) => Ok(Reply::empty(StatusCode::NOT_MODIFIED).tagged(&mark)),
        Ok(catalog) => {
            let answer = Reply::json(StatusCode::OK, &catalog)?;
            Ok(answer.tagged(&FeedMark::new(catalog.epoch, catalog.revision)))
        }
    }
}

pub(super) fn put_toolkit_hosts(c: &Call<'_>) -> Result<Reply> {
    let request: models::ToolkitHosts = c.body()?;
    write_toolkits(c, |tx| toolkits::put_hosts(tx, &request))
}

pub(super) fn get_pushed_toolkits(c: &Call<'_>) -> Result<Reply> {
    c.read(toolkits::pushed)
}

pub(super) fn delete_toolkit(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let q: TenantQuery = c.query()?;
    write_toolkits(c, |tx| toolkits::delete(tx, artifact_id, &q.tenant_id))
}

pub(super) fn ready_toolkit(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let request: models::ToolkitReadyRequest = c.body()?;
    write_toolkits(c, |tx| toolkits::ready(tx, artifact_id, &request))
}

pub(super) fn put_toolkit_distribution(c: &Call<'_>) -> Result<Reply> {
    let artifact_id = c.param("artifact_id")?;
    let request: models::ToolkitPushRequest = c.body()?;
    let pushed = c.store().limits().pushed;
    write_toolkits(c, |tx| {
        toolkits::distribute(tx, artifact_id, &request, pushed)
    })
}

pub(super) fn get_tools_releases(c: &Call<'_>) -> Result<Reply> {
    c.read(toolkits::releases)
}

pub(super) fn put_tools_release(c: &Call<'_>) -> Result<Reply> {
    let name = c.param("name")?;
    let request: models::ToolsReleaseStage = c.body()?;
    c.write(|tx| toolkits::stage(tx, name, &request))
}

pub(super) fn activate_tools_release(c: &Call<'_>) -> Result<Reply> {
    let name = c.param("name")?;
    c.write(|tx| toolkits::activate(tx, name))
}

pub(super) fn retire_tools_release(c: &Call<'_>) -> Result<Reply> {
    let name = c.param("name")?;
    c.write(|tx| toolkits::retire(tx, name))
}

// ---- network policies

pub(super) fn put_policy_version(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let policy_id = c.param("policy_id")?;
    let version = c.param("version")?;
    let document: models::NetworkPolicyDocument = c.body()?;
    c.write(|tx| network::publish(tx, tenant_id, policy_id, version, &document))
}

pub(super) fn get_policy_version(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let policy_id = c.param("policy_id")?;
    let version = c.param("version")?;
    c.read(|tx| network::read(tx, tenant_id, policy_id, version))
}

pub(super) fn delete_policy_version(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let policy_id = c.param("policy_id")?;
    let version = c.param("version")?;
    c.write(|tx| network::retire(tx, tenant_id, policy_id, version))
}

pub(super) fn post_policy_revoke(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let policy_id = c.param("policy_id")?;
    let version = c.param("version")?;
    c.write(|tx| network::revoke(tx, tenant_id, policy_id, version))
}

pub(super) fn post_policy_sync(c: &Call<'_>) -> Result<Reply> {
    let request: models::NetworkPolicySyncRequest = c.body()?;
    c.read(|tx| network::sync(tx, &request))
}

pub(super) fn get_policy_object(c: &Call<'_>) -> Result<Reply> {
    let tenant_id = c.param("tenant_id")?;
    let digest = c.param("digest")?;
    c.read(|tx| network::object(tx, tenant_id, digest))
}
