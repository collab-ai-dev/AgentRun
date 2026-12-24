//! Every route of the store API.
//!
//! The schema's routes carry no query parameters, so the store reads these: a page is
//! `after` (the last key of the previous page) and `limit` (1 to 1,024, 256 by default); a
//! reader's read names `reader`; a version read names `version`; a node watch names `after` (a
//! stamp); a catalog catch-up names `generation`.

use agentrun_internal_api::models;
use agentrun_metrics::TextEncoder;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use serde::Deserialize;

use super::{
    AccessRole as R, Answer, AppState, TEMPLATE_GENERATION_HEADER, TEMPLATE_MARK_HEADER,
    TOOLKIT_REVISION_HEADER, admit, bad_request, decode, encoded, error, json, marked, not_found,
    respond, respond_commit, respond_empty, respond_marked,
};
use crate::backend::{Access, Tx};
use crate::error::{Refusal, StoreError, refusal};
use crate::logic::policy_feed::Poll;
use crate::logic::{
    anchors, archives, artifacts, condemnations, copies, evacuations, handoffs, network, nodes,
    notices, operations, page, retention, templates, tenants, tenures, toolkits,
};

const A: R = R::ApiServer;
const W: R = R::AdminWorker;
const C: R = R::Collector;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/internal/v1/metrics", get(metrics))
        // Tenants and policies.
        .route("/internal/v1/tenants", post(post_tenant))
        .route("/internal/v1/tenants/policies", post(post_policy))
        .route("/internal/v1/tenants/policies/snapshot", get(get_snapshot))
        .route(
            "/internal/v1/tenants/{tenant_id}/warm-profiles/{profile_id}",
            put(put_profile).delete(delete_profile),
        )
        .route(
            "/internal/v1/tenants/{tenant_id}/warm-profiles/{profile_id}/failure",
            put(put_profile_failure),
        )
        // Nodes and tenures.
        .route("/internal/v1/nodes/snapshot", get(get_nodes_snapshot))
        .route("/internal/v1/nodes/watch", get(get_nodes_watch))
        .route("/internal/v1/nodes/contacts", post(post_contacts))
        .route(
            "/internal/v1/nodes/contacts:query",
            post(post_contacts_query),
        )
        .route("/internal/v1/registry/nodes", post(post_registry_node))
        .route(
            "/internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}",
            delete(delete_incarnation),
        )
        .route("/internal/v1/reap-leases/{cell_id}", put(put_tenure))
        // Operations.
        .route("/internal/v1/operations", post(post_operation))
        .route("/internal/v1/operations/pending", get(get_pending_operations))
        .route("/internal/v1/operations/expired", get(get_expired_operations))
        .route(
            "/internal/v1/operations/{operation_id}",
            get(get_operation).patch(patch_operation),
        )
        .route(
            "/internal/v1/operations/{operation_id}/migration-failure",
            post(post_migration_failure),
        )
        .route("/internal/v1/operations/{operation_id}/failure", post(post_operation_failure))
        .route("/internal/v1/operations/{operation_id}/lease", post(post_operation_lease))
        // Anchors.
        .route("/internal/v1/anchors/pending", get(get_pending_anchors))
        .route("/internal/v1/anchors/replicated", get(get_replicated_anchors))
        .route("/internal/v1/anchors/archived", get(get_archived_anchors))
        .route("/internal/v1/anchors/archived-counts", get(get_archived_counts))
        .route("/internal/v1/anchors/states", post(post_anchor_states))
        .route("/internal/v1/anchors/prune", post(post_anchor_prune))
        .route(
            "/internal/v1/anchors/{sandbox_id}",
            get(get_anchor).put(put_anchor),
        )
        // Node-driven commits.
        .route("/internal/v1/archives/commits", post(post_archive_commit))
        .route("/internal/v1/archives/abandonments", post(post_archive_abandon))
        .route("/internal/v1/archives/handoffs", post(post_handoff_commit))
        .route("/internal/v1/replicas/commits", post(post_replica_commit))
        .route("/internal/v1/replicas/releases", post(post_replica_release))
        // Handoff recoveries.
        .route("/internal/v1/handoffs", get(get_handoffs))
        .route(
            "/internal/v1/handoffs/{sandbox_id}",
            get(get_handoff).post(post_handoff_verb),
        )
        // Evacuations and notices.
        .route(
            "/internal/v1/node-evacuations",
            get(get_evacuations).post(post_evacuation),
        )
        .route(
            "/internal/v1/node-evacuations/{node_id}",
            get(get_evacuation).post(post_evacuation_verb),
        )
        .route(
            "/internal/v1/node-notices",
            get(get_notices).post(post_notices),
        )
        .route("/internal/v1/node-notices/{notice_id}", delete(delete_notice))
        // Artifacts.
        .route("/internal/v1/artifacts", post(post_artifact))
        .route("/internal/v1/artifacts/query", post(post_artifact_query))
        .route(
            "/internal/v1/artifacts/{artifact_id}",
            get(get_artifact)
                .delete(delete_artifact)
                .post(post_artifact_verb),
        )
        // Collection.
        .route("/internal/v1/origins/{origin_id}/reached", post(post_reached))
        .route(
            "/internal/v1/origins/{origin_id}/present-copies",
            post(post_present_copies),
        )
        .route(
            "/internal/v1/origins/{origin_id}/condemnations",
            get(get_condemnations).post(post_condemnation),
        )
        .route(
            "/internal/v1/origins/{origin_id}/condemnations/{condemnation_id}/decision",
            put(put_decision),
        )
        .route(
            "/internal/v1/origins/{origin_id}/condemnations/{condemnation_id}/purge",
            put(put_purge),
        )
        .route("/internal/v1/decided-condemnations", get(get_decided))
        // Templates.
        .route("/internal/v1/templates", get(get_templates).post(post_template))
        .route("/internal/v1/templates:startup", post(post_template_startup))
        .route("/internal/v1/templates/distributed", get(get_distributed))
        .route("/internal/v1/template-catalog", get(get_catalog))
        .route("/internal/v1/template-catalog/changes", get(get_catalog_changes))
        .route(
            "/internal/v1/templates/{owner}/{name}",
            get(get_template).delete(delete_template),
        )
        .route("/internal/v1/templates/{owner}/{name}/versions", get(get_template_versions))
        .route(
            "/internal/v1/templates/{owner}/{name}/distribution",
            put(put_template_distribution),
        )
        // Toolkits and tools releases.
        .route("/internal/v1/toolkits", get(get_toolkits))
        .route("/internal/v1/toolkits/hosts", put(put_toolkit_hosts))
        .route("/internal/v1/toolkits/pushed", get(get_pushed_toolkits))
        .route(
            "/internal/v1/toolkits/{artifact_id}",
            delete(delete_toolkit).post(post_toolkit_verb),
        )
        .route(
            "/internal/v1/toolkits/{artifact_id}/distribution",
            put(put_toolkit_distribution),
        )
        .route("/internal/v1/tools-releases", get(get_tools_releases))
        .route(
            "/internal/v1/tools-releases/{name}",
            put(put_tools_release).post(post_tools_release_verb),
        )
        // Network policies.
        .route(
            "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}",
            put(put_policy_version)
                .get(get_policy_version)
                .delete(delete_policy_version),
        )
        .route(
            "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}/revoke",
            post(post_policy_revoke),
        )
        .route("/internal/v1/network-policy-catalog:sync", post(post_policy_sync))
        .route(
            "/internal/v1/tenants/{tenant_id}/network-policy-objects/{digest}",
            get(get_policy_object),
        )
        .fallback(fallback)
}

macro_rules! admit_or_return {
    ($state:expr, $headers:expr, $roles:expr) => {
        match admit(&$state, &$headers, $roles) {
            Ok(role) => role,
            Err(response) => return response,
        }
    };
}

macro_rules! decode_or_return {
    ($ty:ty, $body:expr) => {
        match decode::<$ty>(&$body) {
            Ok(v) => v,
            Err(response) => return response,
        }
    };
}

macro_rules! query_or_return {
    ($query:expr) => {
        match $query {
            Ok(Query(q)) => q,
            Err(rejection) => return bad_request(format!("the query does not read: {rejection}")),
        }
    };
}

/// Splits `{id}:{verb}`.
fn verb(segment: &str) -> Option<(&str, &str)> {
    segment.rsplit_once(':')
}

fn uuid_or_400(text: &str) -> Result<agentrun_identity::Uuid, Response> {
    agentrun_identity::Uuid::parse(text).map_err(|_| bad_request(format!("{text:?} is not a UUID")))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WatchQuery {
    after: Option<i64>,
    limit: Option<i64>,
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

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactQuery {
    reader: Option<String>,
    contents: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateQuery {
    reader: Option<String>,
    version: Option<i64>,
    kind: Option<models::WarmTemplateKind>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TenantQuery {
    tenant_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerPageQuery {
    owner: String,
    after: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionsQuery {
    reader: Option<String>,
    after: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangesQuery {
    generation: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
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

#[derive(Debug, Default, Deserialize)]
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

/// The revisions of the entity tags a conditional read sends.
fn held_revisions(headers: &HeaderMap) -> Vec<i64> {
    let lists = headers.get_all(header::IF_NONE_MATCH);
    let tags = lists.iter().filter_map(|list| list.to_str().ok());
    tags.flat_map(|list| list.split(','))
        .filter_map(|tag| {
            tag.trim()
                .trim_start_matches("W/")
                .trim_matches('"')
                .parse()
                .ok()
        })
        .collect()
}

/// An answer under the entity tag of its revision.
fn tagged(mut answer: Response, revision: i64) -> Response {
    if let Ok(tag) = HeaderValue::from_str(&format!("\"{revision}\"")) {
        answer.headers_mut().insert(header::ETAG, tag);
    }
    answer
}

/// The operation kinds a query names, separated by commas; none where it names none.
fn kinds_of(text: Option<&str>) -> crate::error::Result<Vec<models::OperationKind>> {
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    text.split(',')
        .map(|kind| match operations::kind_named(kind)? {
            Some(kind) => Ok(kind),
            None => crate::error::refuse(
                crate::error::Refusal::InvalidRequest,
                format!("no operation kind {kind:?}"),
            ),
        })
        .collect()
}

pub(crate) async fn healthz() -> Response {
    (StatusCode::OK, "ok").into_response()
}

async fn fallback() -> Response {
    not_found()
}

async fn metrics(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[R::Scraper]);
    let text = TextEncoder::encode_to_string(s.registry);
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4"),
        )],
        text,
    )
        .into_response()
}

// ---- tenants and policies

async fn post_tenant(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::TenantRegistration, body);
    respond(&s, Access::Write, move |tx| {
        let r = tenants::register(tx, &request)?;
        Ok(Answer::created(r.record, r.created))
    })
    .await
}

async fn post_policy(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::TenantPolicy, body);
    respond(&s, Access::Write, move |tx| {
        tenants::put_policy(tx, &request).map(Answer::ok)
    })
    .await
}

async fn get_snapshot(State(s): State<AppState>, headers: HeaderMap) -> Response {
    // The admin worker reconciles quota against the tenants' policies.
    admit_or_return!(s, headers, &[A, W]);
    let (held, store) = (held_revisions(&headers), s.store.clone());
    let polled = s
        .store
        .read(move |tx| store.policy_feed().poll(tx, &held))
        .await;
    let (mut answer, generation) = match polled {
        Ok(Poll::NotModified {
            revision,
            generation,
        }) => {
            let unchanged = StatusCode::NOT_MODIFIED.into_response();
            (tagged(unchanged, revision), generation)
        }
        Ok(Poll::Snapshot {
            revision,
            generation,
            body,
        }) => (tagged(encoded(body), revision), generation),
        Err(e) => return error(&e),
    };
    answer
        .headers_mut()
        .insert(TEMPLATE_GENERATION_HEADER, HeaderValue::from(generation));
    answer
}

async fn put_profile(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, profile_id)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreWarmProfileSet, body);
    respond(&s, Access::Write, move |tx| {
        tenants::put_profile(tx, &tenant_id, &profile_id, &request).map(Answer::ok)
    })
    .await
}

async fn delete_profile(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, profile_id)): Path<(String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    respond(&s, Access::Write, move |tx| {
        tenants::delete_profile(tx, &tenant_id, &profile_id).map(Answer::ok)
    })
    .await
}

async fn put_profile_failure(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, profile_id)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::StoreWarmFailureRecord, body);
    respond(&s, Access::Write, move |tx| {
        tenants::put_failure(tx, &tenant_id, &profile_id, &request).map(Answer::ok)
    })
    .await
}

// ---- nodes and tenures

async fn get_nodes_snapshot(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    respond(&s, Access::Read, |tx| nodes::snapshot(tx).map(Answer::ok)).await
}

async fn get_nodes_watch(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<WatchQuery>, QueryRejection>,
) -> Response {
    // The admin worker reaps lost nodes from it, and the collector reads the admitted
    // incarnations it delivers condemnations to.
    admit_or_return!(s, headers, &[A, W, C]);
    let q = query_or_return!(query);
    let after = q.after.unwrap_or(0);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        nodes::watch(tx, after, limit).map(Answer::ok)
    })
    .await
}

async fn post_contacts(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::NodeContacts, body);
    respond(&s, Access::Write, move |tx| {
        nodes::contacts(tx, &request).map(Answer::ok)
    })
    .await
}

async fn post_contacts_query(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let query = decode_or_return!(models::NodeContactQuery, body);
    respond(&s, Access::Read, move |tx| {
        nodes::last_contacts(tx, &query).map(Answer::ok)
    })
    .await
}

async fn post_registry_node(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::NodeRecord, body);
    respond(&s, Access::Write, move |tx| {
        nodes::register(tx, &request).map(Answer::ok)
    })
    .await
}

async fn delete_incarnation(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((node_id, instance_uid)): Path<(String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    respond(&s, Access::Write, move |tx| {
        nodes::retire(tx, &node_id, &instance_uid).map(Answer::ok)
    })
    .await
}

async fn put_tenure(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(cell_id): Path<String>,
    body: Bytes,
) -> Response {
    let role = admit_or_return!(s, headers, &[W, C]);
    let collector_name = cell_id.starts_with(tenures::COLLECTOR_PREFIX);
    if collector_name != (role == C) {
        return error(&crate::error::refusal(
            crate::error::Refusal::Forbidden,
            "a collector claims only an origin's tenure, the admin worker only the cell's",
        ));
    }
    if cell_id.is_empty() || cell_id.len() > 256 {
        return bad_request("a tenure's name is 1 to 256 bytes");
    }
    let request = decode_or_return!(models::ReapLeaseClaim, body);
    respond(&s, Access::Write, move |tx| {
        tenures::claim(tx, &cell_id, &request).map(Answer::ok)
    })
    .await
}

// ---- operations

async fn post_operation(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::OperationCreateRequest, body);
    let limits = s.store.limits();
    respond(&s, Access::Write, move |tx| {
        let c = operations::create(tx, &request, limits.max_open_operations)?;
        Ok(Answer::created(c.view, c.created))
    })
    .await
}

async fn get_pending_operations(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<PendingQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let q = query_or_return!(query);
    let after = q.after.unwrap_or(0);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        let kinds = kinds_of(q.kind.as_deref())?;
        operations::pending(tx, &kinds, after, limit).map(Answer::ok)
    })
    .await
}

async fn get_expired_operations(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ExpiredQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        let kinds = kinds_of(q.kind.as_deref())?;
        let after = q
            .after
            .as_deref()
            .map(operations::ExpiredAfter::parse)
            .transpose()?;
        operations::expired(tx, &kinds, q.before, after.as_ref(), limit).map(Answer::ok)
    })
    .await
}

async fn get_operation(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(operation_id): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let id = match uuid_or_400(&operation_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    respond(&s, Access::Read, move |tx| {
        operations::get(tx, &id).map(Answer::ok)
    })
    .await
}

async fn patch_operation(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(operation_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let id = match uuid_or_400(&operation_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let request = decode_or_return!(models::OperationUpdateRequest, body);
    respond(&s, Access::Write, move |tx| {
        operations::update(tx, &id, &request).map(Answer::ok)
    })
    .await
}

async fn post_migration_failure(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(operation_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let id = match uuid_or_400(&operation_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let request = decode_or_return!(models::MigrationFailureRequest, body);
    respond(&s, Access::Write, move |tx| {
        operations::fail_migration(tx, &id, &request).map(Answer::ok)
    })
    .await
}

async fn post_operation_failure(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(operation_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let id = match uuid_or_400(&operation_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let request = decode_or_return!(models::OperationFailureRequest, body);
    respond(&s, Access::Write, move |tx| {
        operations::fail(tx, &id, &request).map(Answer::ok)
    })
    .await
}

async fn post_operation_lease(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(operation_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let id = match uuid_or_400(&operation_id) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let request = decode_or_return!(models::OperationLeaseRequest, body);
    respond(&s, Access::Write, move |tx| {
        operations::lease(tx, &id, &request).map(Answer::ok)
    })
    .await
}

// ---- anchors

async fn get_pending_anchors(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        anchors::pending(tx, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn get_replicated_anchors(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ReplicatedQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        anchors::replicated(tx, &q.node_id, &q.instance_uid, q.after.as_deref(), limit)
            .map(Answer::ok)
    })
    .await
}

async fn get_archived_anchors(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ArchivedQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        anchors::archived(tx, &q.tenant_id, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn get_archived_counts(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[W]);
    respond(&s, Access::Read, |tx| {
        anchors::archived_counts(tx).map(Answer::ok)
    })
    .await
}

async fn post_anchor_states(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let request = decode_or_return!(models::AnchorStateQuery, body);
    respond(&s, Access::Read, move |tx| {
        anchors::states(tx, &request).map(Answer::ok)
    })
    .await
}

async fn post_anchor_prune(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::AnchorPruneRequest, body);
    respond(&s, Access::Write, move |tx| {
        retention::prune(tx, &request).map(Answer::ok)
    })
    .await
}

async fn get_anchor(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(sandbox_id): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    respond(&s, Access::Read, move |tx| {
        anchors::get(tx, &sandbox_id).map(Answer::ok)
    })
    .await
}

async fn put_anchor(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(sandbox_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let request = decode_or_return!(models::AnchorCommand, body);
    respond(&s, Access::Write, move |tx| {
        anchors::put(tx, &sandbox_id, &request).map(Answer::ok)
    })
    .await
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

async fn post_archive_commit(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreArchiveCommit, body);
    respond_commit(&s, stale_archive, move |tx| {
        let outcome = archives::commit(tx, &request)?;
        Ok(models::ArchiveCommitAnswer::new(outcome))
    })
    .await
}

async fn post_archive_abandon(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreArchiveAbandon, body);
    respond(&s, Access::Write, move |tx| {
        let outcome = archives::abandon(tx, &request)?;
        Ok(Answer::ok(models::ArchiveAbandonAnswer { outcome }))
    })
    .await
}

async fn post_handoff_commit(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreHandoffCommit, body);
    respond(&s, Access::Write, move |tx| {
        let outcome = archives::handoff(tx, &request)?;
        Ok(Answer::ok(models::ArchiveCommitAnswer::new(outcome)))
    })
    .await
}

async fn post_replica_commit(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreReplicaCommit, body);
    respond_commit(&s, stale_replica, move |tx| {
        let outcome = archives::replica_commit(tx, &request)?;
        Ok(models::ReplicaCommitAnswer::new(outcome))
    })
    .await
}

async fn post_replica_release(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreReplicaRelease, body);
    respond(&s, Access::Write, move |tx| {
        let outcome = archives::replica_release(tx, &request)?;
        Ok(Answer::ok(models::ReplicaReleaseAnswer { outcome }))
    })
    .await
}

// ---- handoff recoveries

async fn get_handoffs(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        handoffs::list(tx, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn get_handoff(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(sandbox_id): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    respond(&s, Access::Read, move |tx| {
        handoffs::get(tx, &sandbox_id).map(Answer::ok)
    })
    .await
}

async fn post_handoff_verb(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let Some((sandbox_id, action)) = verb(&segment) else {
        return not_found();
    };
    let sandbox_id = sandbox_id.to_owned();
    match action {
        "assign" => {
            let request = decode_or_return!(models::HandoffAssignRequest, body);
            respond(&s, Access::Write, move |tx| {
                handoffs::assign(tx, &sandbox_id, &request).map(Answer::ok)
            })
            .await
        }
        "confirm" => {
            let request = decode_or_return!(models::HandoffConfirmRequest, body);
            respond(&s, Access::Write, move |tx| {
                handoffs::confirm(tx, &sandbox_id, &request).map(Answer::ok)
            })
            .await
        }
        "exhaust" => {
            respond(&s, Access::Write, move |tx| {
                handoffs::exhaust(tx, &sandbox_id).map(Answer::ok)
            })
            .await
        }
        _ => not_found(),
    }
}

// ---- evacuations and notices

async fn get_evacuations(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W, A]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        evacuations::list(tx, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn post_evacuation(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::EvacuationStart, body);
    respond(&s, Access::Write, move |tx| {
        evacuations::start(tx, &request).map(Answer::ok)
    })
    .await
}

async fn get_evacuation(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(node_id): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    respond(&s, Access::Read, move |tx| {
        evacuations::get(tx, &node_id).map(Answer::ok)
    })
    .await
}

async fn post_evacuation_verb(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    let role = admit_or_return!(s, headers, &[A, W]);
    let Some((node_id, action)) = verb(&segment) else {
        return not_found();
    };
    let node_id = node_id.to_owned();
    match (action, role) {
        ("cancel", R::ApiServer) => {
            respond(&s, Access::Write, move |tx| {
                evacuations::cancel(tx, &node_id).map(Answer::ok)
            })
            .await
        }
        ("progress", R::AdminWorker) => {
            let request = decode_or_return!(models::EvacuationProgress, body);
            respond(&s, Access::Write, move |tx| {
                evacuations::progress(tx, &node_id, &request).map(Answer::ok)
            })
            .await
        }
        ("cancel" | "progress", _) => error(&crate::error::refusal(
            crate::error::Refusal::Forbidden,
            "the caller's role does not reach this route",
        )),
        _ => not_found(),
    }
}

async fn get_notices(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<NoticesQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let q = query_or_return!(query);
    let after = q.after.unwrap_or(0);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        notices::page(tx, after, limit).map(Answer::ok)
    })
    .await
}

async fn post_notices(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let request = decode_or_return!(models::NodeNoticeBatch, body);
    respond_empty(&s, Access::Write, move |tx| {
        notices::owe_batch(tx, &request)
    })
    .await
}

async fn delete_notice(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(notice_id): Path<String>,
    query: Result<Query<ForgetQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let q = query_or_return!(query);
    let Ok(id) = notice_id.parse::<i64>() else {
        return bad_request("a notice ID is an integer");
    };
    respond_empty(&s, Access::Write, move |tx| {
        notices::forget(tx, id, q.kind, &q.subject, &q.node_id)
    })
    .await
}

// ---- artifacts

async fn post_artifact(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    let request = decode_or_return!(models::ArtifactStageRequest, body);
    respond(&s, Access::Write, move |tx| {
        artifacts::stage(tx, &request).map(|r| Answer::created(r, true))
    })
    .await
}

async fn post_artifact_query(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::ArtifactQueryRequest, body);
    respond(&s, Access::Read, move |tx| {
        artifacts::query(tx, &request).map(Answer::ok)
    })
    .await
}

async fn get_artifact(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(artifact_id): Path<String>,
    query: Result<Query<ArtifactQuery>, QueryRejection>,
) -> Response {
    let role = admit_or_return!(s, headers, &[A, W]);
    let q = query_or_return!(query);
    if role == A && q.reader.is_none() {
        return bad_request("an API server's read names its reader");
    }
    respond(&s, Access::Read, move |tx| {
        let contents = q.contents.unwrap_or(true);
        artifacts::read(tx, &artifact_id, q.reader.as_deref(), contents).map(Answer::ok)
    })
    .await
}

async fn delete_artifact(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(artifact_id): Path<String>,
    query: Result<Query<TenantQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let Some(tenant_id) = q.tenant_id else {
        return bad_request("a snapshot's delete names its tenant");
    };
    respond_marked(
        &s,
        TEMPLATE_MARK_HEADER,
        move |tx| artifacts::delete(tx, &artifact_id, &tenant_id).map(Answer::ok),
        templates::marked,
    )
    .await
}

async fn post_artifact_verb(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W, A]);
    let Some((artifact_id, action)) = verb(&segment) else {
        return not_found();
    };
    let artifact_id = artifact_id.to_owned();
    match action {
        "seal" => {
            let request = decode_or_return!(models::ArtifactSealRequest, body);
            respond(&s, Access::Write, move |tx| {
                artifacts::seal(tx, &artifact_id, &request).map(Answer::ok)
            })
            .await
        }
        "ready" => {
            let request = decode_or_return!(models::ArtifactReadyRequest, body);
            respond_commit(&s, stale_ready, move |tx| {
                let record = artifacts::ready(tx, &artifact_id, &request)?;
                let outcome = models::ArtifactReadyOutcome::Ready;
                Ok(models::ArtifactReadyAnswer::new(outcome, Some(record)))
            })
            .await
        }
        _ => not_found(),
    }
}

// ---- collection

async fn post_reached(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(origin_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[C]);
    let request = decode_or_return!(models::ObjectReachQuery, body);
    respond(&s, Access::Read, move |tx| {
        condemnations::reach(tx, &origin_id, &request).map(Answer::ok)
    })
    .await
}

async fn post_present_copies(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(origin_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::OriginCopiesRequest, body);
    respond(&s, Access::Read, move |tx| {
        copies::present(tx, &origin_id, &request).map(Answer::ok)
    })
    .await
}

async fn get_condemnations(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(origin_id): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[C]);
    respond(&s, Access::Read, move |tx| {
        condemnations::list(tx, &origin_id).map(Answer::ok)
    })
    .await
}

async fn post_condemnation(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(origin_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[C]);
    let request = decode_or_return!(models::CondemnationRecordRequest, body);
    respond(&s, Access::Write, move |tx| {
        condemnations::record(tx, &origin_id, &request).map(Answer::ok)
    })
    .await
}

async fn put_decision(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((origin_id, condemnation_id)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[C]);
    let Ok(id) = condemnation_id.parse::<i64>() else {
        return bad_request("a condemnation ID is an integer");
    };
    let request = decode_or_return!(models::CondemnationDecisionRequest, body);
    respond(&s, Access::Write, move |tx| {
        condemnations::decide(tx, &origin_id, id, &request).map(Answer::ok)
    })
    .await
}

async fn put_purge(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((origin_id, condemnation_id)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[C]);
    let Ok(id) = condemnation_id.parse::<i64>() else {
        return bad_request("a condemnation ID is an integer");
    };
    let request = decode_or_return!(models::CondemnationPurgeRequest, body);
    respond(&s, Access::Write, move |tx| {
        condemnations::purge(tx, &origin_id, id, &request).map(Answer::ok)
    })
    .await
}

async fn get_decided(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[A, C]);
    respond(&s, Access::Read, |tx| {
        condemnations::decided(tx).map(Answer::ok)
    })
    .await
}

// ---- templates

async fn get_templates(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<OwnerPageQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        templates::list(tx, &q.owner, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn post_template(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    // The admin worker registers the version a publication made.
    let role = admit_or_return!(s, headers, &[A, W]);
    let request = decode_or_return!(models::StoreTemplateRegistration, body);
    if role != A && request.verified.is_some() {
        let refused = "the API server alone states what a node verified";
        return error(&refusal(Refusal::Forbidden, refused));
    }
    let register = move |tx: &mut dyn Tx| {
        let r = templates::register(tx, &request)?;
        let mark = templates::mark(tx, &request.owner, &request.name)?;
        Ok((Answer::created(r.record, r.created), mark))
    };
    match s.store.call(Access::Write, register).await {
        Err(StoreError::Unproven { objects, .. }) => json(
            StatusCode::ACCEPTED,
            &models::StoreTemplateProofs { objects },
        ),
        answer => marked(TEMPLATE_MARK_HEADER, answer),
    }
}

async fn post_template_startup(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::StoreTemplateStartupRecord, body);
    respond_marked(
        &s,
        TEMPLATE_MARK_HEADER,
        move |tx| templates::record_startup(tx, &request).map(Answer::ok),
        templates::marked,
    )
    .await
}

async fn get_distributed(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[W]);
    respond(&s, Access::Read, |tx| {
        templates::distributed(tx).map(Answer::ok)
    })
    .await
}

async fn get_catalog(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        templates::catalog(tx, q.after.as_deref(), limit).map(Answer::ok)
    })
    .await
}

async fn get_catalog_changes(
    State(s): State<AppState>,
    headers: HeaderMap,
    query: Result<Query<ChangesQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let since = q.generation.unwrap_or(0);
    respond(&s, Access::Read, move |tx| {
        templates::changes(tx, since).map(Answer::ok)
    })
    .await
}

async fn get_template(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    query: Result<Query<TemplateQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    if q.reader.is_none() {
        return bad_request("an API server's read names its reader");
    }
    let kind = q.kind.unwrap_or(models::WarmTemplateKind::Latest);
    respond(&s, Access::Read, move |tx| {
        let reader = q.reader.as_deref();
        templates::read(tx, reader, &owner, &name, q.version, kind).map(Answer::ok)
    })
    .await
}

async fn delete_template(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    query: Result<Query<VersionQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let of = (owner.clone(), name.clone());
    respond_marked(
        &s,
        TEMPLATE_MARK_HEADER,
        move |tx| templates::delete(tx, &owner, &name, q.version).map(Answer::ok),
        move |tx| templates::mark(tx, &of.0, &of.1),
    )
    .await
}

async fn get_template_versions(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    query: Result<Query<VersionsQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    if q.reader.is_none() {
        return bad_request("an API server's read names its reader");
    }
    let limit = page(q.limit);
    respond(&s, Access::Read, move |tx| {
        templates::versions(tx, q.reader.as_deref(), &owner, &name, q.after, limit).map(Answer::ok)
    })
    .await
}

async fn put_template_distribution(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::StoreTemplateDistribution, body);
    let of = (owner.clone(), name.clone());
    respond_marked(
        &s,
        TEMPLATE_MARK_HEADER,
        move |tx| templates::distribute(tx, &owner, &name, &request).map(Answer::ok),
        move |tx| templates::mark(tx, &of.0, &of.1),
    )
    .await
}

// ---- toolkits and tools releases

/// Runs one write of the toolkits or their hosts; the answer names the list's revision.
async fn respond_toolkits<T, F>(s: &AppState, body: F) -> Response
where
    T: serde::Serialize + Send + 'static,
    F: Fn(&mut dyn Tx) -> crate::error::Result<T> + Send + Sync + 'static,
{
    respond_marked(
        s,
        TOOLKIT_REVISION_HEADER,
        move |tx| body(tx).map(Answer::ok),
        |tx| toolkits::revision(tx).map(Some),
    )
    .await
}

async fn get_toolkits(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[A]);
    let held = held_revisions(&headers);
    let result = s
        .store
        .read(move |tx| {
            if !held.is_empty() {
                let revision = toolkits::revision(tx)?;
                if held.contains(&revision) {
                    return Ok(Err(revision));
                }
            }
            toolkits::catalog(tx).map(Ok)
        })
        .await;
    match result {
        Ok(Err(revision)) => tagged(StatusCode::NOT_MODIFIED.into_response(), revision),
        Ok(Ok(catalog)) => {
            let revision = i64::try_from(catalog.revision).unwrap_or(0);
            tagged(json(StatusCode::OK, &catalog), revision)
        }
        Err(e) => error(&e),
    }
}

async fn put_toolkit_hosts(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::ToolkitHosts, body);
    respond_toolkits(&s, move |tx| toolkits::put_hosts(tx, &request)).await
}

async fn get_pushed_toolkits(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[W]);
    respond(&s, Access::Read, |tx| toolkits::pushed(tx).map(Answer::ok)).await
}

async fn delete_toolkit(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(artifact_id): Path<String>,
    query: Result<Query<TenantQuery>, QueryRejection>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let q = query_or_return!(query);
    let Some(tenant_id) = q.tenant_id else {
        return bad_request("a toolkit's delete names its tenant");
    };
    respond_toolkits(&s, move |tx| toolkits::delete(tx, &artifact_id, &tenant_id)).await
}

async fn post_toolkit_verb(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let Some((artifact_id, action)) = verb(&segment) else {
        return not_found();
    };
    let artifact_id = artifact_id.to_owned();
    match action {
        "ready" => {
            let request = decode_or_return!(models::ToolkitReadyRequest, body);
            respond_toolkits(&s, move |tx| toolkits::ready(tx, &artifact_id, &request)).await
        }
        "fail" => {
            let request = decode_or_return!(models::ToolkitFailRequest, body);
            respond_toolkits(&s, move |tx| toolkits::fail(tx, &artifact_id, &request)).await
        }
        _ => not_found(),
    }
}

async fn put_toolkit_distribution(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(artifact_id): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::ToolkitPushRequest, body);
    respond_toolkits(&s, move |tx| {
        toolkits::distribute(tx, &artifact_id, &request)
    })
    .await
}

async fn get_tools_releases(State(s): State<AppState>, headers: HeaderMap) -> Response {
    admit_or_return!(s, headers, &[A, W]);
    respond(&s, Access::Read, |tx| {
        toolkits::releases(tx).map(Answer::ok)
    })
    .await
}

async fn put_tools_release(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let request = decode_or_return!(models::ToolsReleaseStage, body);
    respond(&s, Access::Write, move |tx| {
        toolkits::stage(tx, &name, &request).map(Answer::ok)
    })
    .await
}

async fn post_tools_release_verb(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(segment): Path<String>,
) -> Response {
    admit_or_return!(s, headers, &[W]);
    let Some((name, action)) = verb(&segment) else {
        return not_found();
    };
    let name = name.to_owned();
    match action {
        "activate" => {
            respond(&s, Access::Write, move |tx| {
                toolkits::activate(tx, &name).map(Answer::ok)
            })
            .await
        }
        "retire" => {
            respond(&s, Access::Write, move |tx| {
                toolkits::retire(tx, &name).map(Answer::ok)
            })
            .await
        }
        _ => not_found(),
    }
}

// ---- network policies

async fn put_policy_version(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, policy_id, version)): Path<(String, String, String)>,
    body: Bytes,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    let document = decode_or_return!(models::NetworkPolicyDocument, body);
    respond(&s, Access::Write, move |tx| {
        network::publish(tx, &tenant_id, &policy_id, &version, &document).map(Answer::ok)
    })
    .await
}

async fn get_policy_version(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, policy_id, version)): Path<(String, String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    respond(&s, Access::Read, move |tx| {
        network::read(tx, &tenant_id, &policy_id, &version).map(Answer::ok)
    })
    .await
}

async fn delete_policy_version(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, policy_id, version)): Path<(String, String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    respond(&s, Access::Write, move |tx| {
        network::retire(tx, &tenant_id, &policy_id, &version).map(Answer::ok)
    })
    .await
}

async fn post_policy_revoke(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, policy_id, version)): Path<(String, String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    respond(&s, Access::Write, move |tx| {
        network::revoke(tx, &tenant_id, &policy_id, &version).map(Answer::ok)
    })
    .await
}

async fn post_policy_sync(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    admit_or_return!(s, headers, &[A]);
    let request = decode_or_return!(models::NetworkPolicySyncRequest, body);
    respond(&s, Access::Read, move |tx| {
        network::sync(tx, &request).map(Answer::ok)
    })
    .await
}

async fn get_policy_object(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((tenant_id, digest)): Path<(String, String)>,
) -> Response {
    admit_or_return!(s, headers, &[A]);
    respond(&s, Access::Read, move |tx| {
        network::object(tx, &tenant_id, &digest).map(Answer::ok)
    })
    .await
}
