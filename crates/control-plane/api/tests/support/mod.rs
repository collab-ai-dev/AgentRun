//! A cell in one process: the real control store on an in-memory SQLite database, two fake nodes
//! (in-memory records and an operation journal behind the node control routes), a scripted
//! placement step, and an API server booted over them. Every call goes through routers in the
//! process.

#![allow(dead_code)]

pub mod acts;
pub mod contract;
pub mod life;
pub mod restores;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::placement::Placer;
use agentrun_cp_api::server::{ApiServer, MapSecrets, Parts};
use agentrun_cp_api::transport::{BoxFuture, RouterTransport};
use agentrun_cp_derived::MemoryBackend;
use agentrun_cp_placement::board::FaultBoard;
use agentrun_cp_placement::claims::InFlightClaims;
use agentrun_cp_placement::delivered::{Delivered, Delivery};
use agentrun_cp_placement::engine::{Born, PlaceRequest, Placed, Reason, Unplaceable};
use agentrun_cp_placement::planner::{Children, Planner, PlannerSettings, Start, StartAnswer};
use agentrun_cp_placement::worker::Strays;
use agentrun_cp_store::backend::Database;
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::http::{AppState, Tokens};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_identity::{InstanceId, NodeId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_metrics::Registry;
use agentrun_scheduling::{
    AdmissionGeneration, DISK, DomainId, MEMORY, NATIVE_NETWORK_SLOTS, NodeKey, NodeSnapshot,
    NodeTraits, ResourceVector, RestoreFormat, SANDBOX, TenantTerms, UnixMs, VCPU,
};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const STORE: &str = "http://store";
pub const STORE_TOKEN: &str = "store-api-token-0123456789";
pub const TENANT_TOKEN: &str = "acme-token-0123456789";
pub const OTHER_TOKEN: &str = "globex-token-0123456789";
pub const DP_TOKEN: &str = "data-plane-token-0123456789";
pub const SCRAPER_TOKEN: &str = "scraper-token-0123456789";
pub const OPERATOR_TOKEN: &str = "operator-token-0123456789";
pub const MIGRATOR_TOKEN: &str = "migrator-token-0123456789";
pub const E2B_KEY: &str = "e2b_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub const SEED: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
/// A toolkit seal key: 32 bytes, unpadded base64url.
pub const SEAL_KEY: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";
/// The configuration section that seals each toolkit build's source under [`SEAL_KEY`].
pub const TOOLKIT_SEAL: &str = "[toolkits]\nseal_key_file = \"/s/toolkit-seal\"\n";
pub const TOOLS_DIGEST: &str =
    "sha256:7777777777777777777777777777777777777777777777777777777777777777";

pub static REGISTRY: Registry = Registry::new();

/// One fake node: its records, its operation journal, and its control routes.
pub struct FakeNode {
    pub node_id: String,
    pub instance: agentrun_identity::Uuid,
    pub tag: String,
    pub origin: String,
    pub control_token: String,
    pub identity_token: String,
    pub records: Mutex<HashMap<String, internal::NodeSandboxRecord>>,
    journal: Mutex<HashMap<agentrun_identity::Uuid, (String, Value)>>,
    /// Every live policy update the node was sent.
    pub policy_updates: Mutex<Vec<internal::NodeUpdateNetworkPolicyRequest>>,
    /// Every toolkit build the node was sent.
    pub toolkit_builds: Mutex<Vec<internal::NodeToolkitBuildRequest>>,
    /// The refusal a toolkit build is answered (its status, code and retryability), if any.
    pub toolkit_build_refusal: Mutex<Option<(StatusCode, &'static str, bool)>>,
    /// What the origin the node reads holds, by `<name>.<copy>`; none is an origin that does not
    /// answer.
    pub origin_objects: Mutex<Option<HashMap<String, Vec<u8>>>>,
    /// Every name of a stored object the node was asked to read.
    pub objects_read: Mutex<Vec<String>>,
    /// Every export the node was sent.
    pub exports: Mutex<Vec<internal::NodeExportRequest>>,
    /// The migrations the node holds room for.
    pub inbound: Mutex<BTreeSet<agentrun_identity::Uuid>>,
    /// How many rooms of a move the node was asked to hold.
    pub inbound_asked: AtomicUsize,
    /// Whether the node recovers: it refuses every verb of a sandbox, retryably.
    pub recovering: AtomicBool,
    /// Every verb of a sandbox the node was sent, with its body.
    pub verbs: Mutex<Vec<(String, Value)>>,
    /// The restores the node has taken on, refused and fenced.
    pub restores: restores::Restores,
}

impl FakeNode {
    pub fn new(index: u128, name: &str, tag: &str) -> Arc<Self> {
        Arc::new(FakeNode {
            node_id: name.to_owned(),
            instance: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(index)),
            tag: tag.to_owned(),
            origin: format!("http://{name}"),
            control_token: format!("{name}-control-0123456789"),
            identity_token: format!("{name}-identity-0123456789"),
            records: Mutex::new(HashMap::new()),
            journal: Mutex::new(HashMap::new()),
            policy_updates: Mutex::new(Vec::new()),
            toolkit_builds: Mutex::new(Vec::new()),
            toolkit_build_refusal: Mutex::new(None),
            origin_objects: Mutex::default(),
            objects_read: Mutex::default(),
            exports: Mutex::new(Vec::new()),
            inbound: Mutex::new(BTreeSet::new()),
            inbound_asked: AtomicUsize::new(0),
            recovering: AtomicBool::new(false),
            verbs: Mutex::default(),
            restores: restores::Restores::default(),
        })
    }

    pub fn key(&self) -> NodeKey {
        NodeKey::new(
            NodeId::parse(&self.node_id).unwrap(),
            InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
                *self.instance.as_bytes(),
            )),
        )
    }

    /// The node's tag.
    pub fn key_tag(&self) -> NodeTag {
        NodeTag::parse(&self.tag).unwrap()
    }

    /// The attempt sandbox ID of `operation` on this node.
    pub fn attempt(
        &self,
        tenant: TenantId,
        operation: agentrun_identity::OperationId,
    ) -> SandboxId {
        SandboxId::create_attempt(
            tenant,
            operation,
            InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
                *self.instance.as_bytes(),
            )),
            NodeTag::parse(&self.tag).unwrap(),
        )
    }

    pub fn registration(&self) -> Value {
        json!({
            "instance": {"node_id": self.node_id, "instance_uid": self.instance},
            "node_tag": self.tag,
            "control_address": self.origin,
            "data_plane_address": format!("https://{}.data.test:443", self.node_id),
            "fact_address": format!("https://{}.facts.test:7443", self.node_id),
            "beat_interval_secs": 5,
            "sent_at": 0,
            "catalog": {"revision": 1, "descriptors": []},
            "capabilities": ["backend.simulated", "build.toolkit", "capture.disk", "guest.linux", "guest.linux.x86_64"],
            "allocatable": {},
            "network": {
                "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
                "native_guest_families": [], "dns": true, "mtu": 1500, "probe_generation": 1,
                "observed_at": 0, "valid_until": 0
            },
            "cpu": {"vendor": "v", "family": "f", "model": "m", "current_template": "t2", "qualified_templates": []},
            "restore_format": {"family": "simulated", "revision": 1},
            "remote_memory": [],
            "rootfs": [],
            "peer": {
                "endpoint_id": "ab".repeat(32),
                "direct_addresses": ["192.0.2.1:7443"]
            }
        })
    }

    /// A running record of `sandbox` owned by this node.
    pub fn record(&self, sandbox: &SandboxId) -> internal::NodeSandboxRecord {
        let mut record: internal::NodeSandboxRecord = serde_json::from_value(json!({
            "sandbox_id": sandbox.to_string(),
            "execution_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(77)),
            "tenant_id": sandbox.tenant().to_string(),
            "template_ref": "base",
            "tools_image": TOOLS_DIGEST,
            "backend": "simulated",
            "cpu_template": "t2",
            "state": "running",
            "tenancy": "0",
            "owner": {"node_id": self.node_id, "instance_uid": self.instance},
            "seq": "1",
            "resources": {"vcpus": 2, "mem_mib": 2048, "disk_mib": 4096},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "labels": {},
            "effective_lifecycle": {"ttl_secs": 3600, "on_expiry": "kill", "auto_resume": true},
            "effective_network": {
                "egress_mode": "native",
                "policy_digest": format!("sha256:{}", "0".repeat(64)),
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "http_tls_sni",
                "policy": {"mandatory_epoch": 0, "restrictions": []},
                "binding_revision": 1
            },
            "pause_kind": null,
            "resume_mode": null,
            "checkpoint_artifact_id": null,
            "created_at": 1,
            "updated_at": 2,
            "expires_at": 3
        }))
        .unwrap();
        record.labels.insert("node".into(), self.node_id.clone());
        record
    }

    /// The ready answer of a resume that left `record`.
    pub fn ready(&self, record: &internal::NodeSandboxRecord) -> internal::NodeResumeReady {
        let mut sandbox = record.clone();
        sandbox.application_start = Some(internal::ApplicationStart::Restored);
        internal::NodeResumeReady {
            sandbox,
            resume_mode: internal::ResumeMode::MemoryRestore,
            data_plane: internal::DataPlaneEndpoint {
                mode: internal::data_plane_endpoint::Mode::Redirect,
                endpoint: format!("https://{}.data.test:443", self.node_id),
                protocol: internal::data_plane_endpoint::Protocol::SandboxVsockHttpUpgradeV1,
            },
        }
    }

    pub fn hold(&self, record: internal::NodeSandboxRecord) {
        self.records
            .lock()
            .insert(record.sandbox_id.clone(), record);
    }

    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/internal/v1/sandboxes/query", post(node_query))
            .route(
                "/internal/v1/sandboxes/{segment}",
                get(node_get).post(node_verb).patch(node_patch),
            )
            .route(
                "/internal/v1/sandboxes/{segment}/network-policy",
                axum::routing::put(node_policy_update),
            )
            .route(
                "/internal/v1/sandboxes/{segment}/exports",
                post(node_export),
            )
            .route(
                "/internal/v1/sandboxes/{segment}/diagnostics",
                get(node_diagnostics),
            )
            .route("/internal/v1/toolkits:build", post(node_toolkit_build))
            .route("/internal/v1/objects:verify", post(node_objects_verify))
            .route(
                "/internal/v1/artifacts/{segment}",
                post(restores::closure_verb),
            )
            .with_state(Arc::clone(self))
    }

    fn authorized(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            == Some(format!("Bearer {}", self.control_token).as_str())
    }

    /// Journals a mutation: a repeat with the same digest replays the answer, another digest is a
    /// conflict.
    fn journaled(
        &self,
        mutation: &internal::NodeMutationRequest,
        apply: impl FnOnce() -> Response,
    ) -> Response {
        if let Some((digest, answer)) = self.journal.lock().get(&mutation.operation_id).cloned() {
            if digest != mutation.operation_digest {
                return refusal(StatusCode::CONFLICT, "idempotency_conflict");
            }
            let mut response = (StatusCode::OK, axum::Json(answer)).into_response();
            response
                .headers_mut()
                .insert("idempotency-replayed", "true".parse().unwrap());
            return response;
        }
        apply()
    }

    /// What a resume of a sandbox that runs is answered: its run, as a replay where that resume had
    /// it restored here from its archive.
    fn runs_already(&self, id: &str, resume: &internal::NodeResumeRequest) -> Option<Response> {
        let record = self.records.lock().get(id).cloned()?;
        if record.state != internal::NodeSandboxLifecycle::Running
            || self.journal.lock().contains_key(&resume.operation_id)
        {
            return None;
        }
        let request = OperationId::from_uuid(resume.operation_id);
        let attempt = OperationId::resume_attempt(request, record.tenancy.parse().unwrap());
        let sent = self.restores.sent.lock();
        let restore = sent.iter().find(|r| r.operation_id == attempt.uuid());
        Some(match restore {
            None if resume.restart_application == Some(true) => {
                refusal(StatusCode::CONFLICT, "lifecycle_conflict")
            }
            None => axum::Json(self.ready(&record)).into_response(),
            Some(restore) if restore.operation_digest != resume.operation_digest => {
                refusal(StatusCode::CONFLICT, "idempotency_conflict")
            }
            Some(_) => {
                let replayed = [("idempotency-replayed", "true")];
                (replayed, axum::Json(self.ready(&record))).into_response()
            }
        })
    }

    fn remember(&self, mutation: &internal::NodeMutationRequest, answer: &impl Serialize) {
        self.journal.lock().insert(
            mutation.operation_id,
            (
                mutation.operation_digest.clone(),
                serde_json::to_value(answer).unwrap(),
            ),
        );
    }
}

async fn node_objects_verify(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let asked: internal::NodeObjectVerification = valid("NodeObjectVerification", &body);
    let held = node.origin_objects.lock();
    let Some(held) = held.as_ref() else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "artifact_unavailable");
    };
    let mut verified = Vec::new();
    for object in asked.objects {
        node.objects_read.lock().push(object.name.clone());
        let bytes = held.get(&format!("{}.{}", object.name, object.copy));
        let same = bytes.is_some_and(|bytes| {
            bytes.len() as u64 == object.size_bytes
                && agentrun_identity::ContentDigest::of_bytes(bytes).to_string() == object.name
        });
        if same {
            verified.push(object.name);
        }
    }
    axum::Json(internal::NodeObjectsVerified { verified }).into_response()
}

pub fn refusal(status: StatusCode, code: &str) -> Response {
    (
        status,
        axum::Json(json!({
            "code": code,
            "message": format!("the node refuses: {code}"),
            "retryable": false,
            "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        })),
    )
        .into_response()
}

async fn node_get(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    match node.records.lock().get(&id) {
        Some(record) if q.get("tenant_id") == Some(&record.tenant_id) => {
            axum::Json(record.clone()).into_response()
        }
        _ => refusal(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// The samples the node stored of a sandbox: it keeps them after the run ended, so a record in
/// any state answers; a sandbox it never held is not found, nor is stock nobody took.
async fn node_diagnostics(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let row = node.records.lock().get(&id).cloned();
    let holder = match row {
        Some(row) => row.warm_key.is_none().then_some(row.tenant_id),
        None => node.restores.samples.lock().get(&id).cloned(),
    };
    match holder {
        Some(tenant) if q.get("tenant_id") == Some(&tenant) => {
            axum::Json(json!({"sandbox_id": id, "samples": [], "truncated": false})).into_response()
        }
        _ => refusal(StatusCode::NOT_FOUND, "not_found"),
    }
}

async fn node_query(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let request: internal::NodeSandboxQueryRequest = serde_json::from_slice(&body).unwrap();
    let mut records: Vec<_> = node
        .records
        .lock()
        .values()
        .filter(|r| r.tenant_id == request.tenant_id)
        .filter(|r| request.cursor.as_ref().is_none_or(|c| r.sandbox_id > *c))
        .filter(|r| request.states.as_ref().is_none_or(|s| s.contains(&r.state)))
        .filter(|r| {
            request
                .labels
                .as_ref()
                .is_none_or(|l| l.iter().all(|(k, v)| r.labels.get(k) == Some(v)))
        })
        .cloned()
        .collect();
    records.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
    let more = records.len() > request.limit as usize;
    records.truncate(request.limit as usize);
    axum::Json(internal::NodeSandboxQueryResponse {
        next_cursor: records
            .last()
            .filter(|_| more)
            .map(|r| r.sandbox_id.clone()),
        sandboxes: records,
    })
    .into_response()
}

/// A live policy update: the binding moves to the next revision, applied.
fn valid<T: serde::de::DeserializeOwned>(schema: &str, body: &Bytes) -> T {
    let value: Value = serde_json::from_slice(body).unwrap();
    assert!(
        matches!(
            agentrun_internal_api::validate::validate(schema, &value),
            Some(Ok(()))
        ),
        "{value:#}"
    );
    serde_json::from_value(value).unwrap()
}

async fn node_toolkit_build(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let request: internal::NodeToolkitBuildRequest = valid("NodeToolkitBuildRequest", &body);
    if let Some((status, code, retryable)) = *node.toolkit_build_refusal.lock() {
        return (
            status,
            axum::Json(json!({
                "code": code,
                "message": format!("the node refuses: {code}"),
                "retryable": retryable,
                "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
            })),
        )
            .into_response();
    }
    let status = internal::NodeToolkitBuild::new(
        request.operation_id,
        internal::NodeToolkitBuildState::Building,
    );
    node.toolkit_builds.lock().push(request);
    (StatusCode::ACCEPTED, axum::Json(status)).into_response()
}

async fn node_export(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let request: internal::NodeExportRequest = valid("NodeExportRequest", &body);
    if !node.records.lock().contains_key(&id) {
        return refusal(StatusCode::NOT_FOUND, "not_found");
    }
    let mut exports = node.exports.lock();
    exports.push(request);
    let answer = internal::NodeSandboxExports {
        export_path: Some("/opt/exports".to_owned()),
        exports: exports
            .iter()
            .enumerate()
            .map(|(index, e)| internal::NodeExport {
                toolkit: e.toolkit.clone(),
                name: e.name.clone(),
                digest: e.digest.clone(),
                size_bytes: e.size_bytes,
                index: u32::try_from(index).unwrap(),
                copy: None,
            })
            .collect(),
    };
    (StatusCode::OK, axum::Json(answer)).into_response()
}

/// A store call with the admin worker's token; answers the body.
pub async fn store_admin(store: &Router, method: Method, path: &str, body: Value) -> Value {
    store_as("admin-worker-token-0123456789", store, method, path, body).await
}

/// A checkpoint that a test puts into the store.
#[derive(Clone, Copy, Debug)]
pub struct Checkpoint {
    /// Its number among those of the test.
    pub n: u8,
    /// The size its guest was captured with.
    pub vcpus: u32,
    pub mem_mib: u64,
    /// The revision of its restore format; the nodes of the cell read revision 1.
    pub revision: u64,
}

/// Puts a ready checkpoint of `owner`, kept at the origin `o1`, into the store; its artifact ID.
pub async fn ready_checkpoint(store: &Router, owner: TenantId, of: Checkpoint) -> String {
    let id = format!("art1-{owner}-0190f000aaaa7bbb8ccc2222222222{:02x}", of.n);
    let operation = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
        0x0190_f000_aaaa_7bbb_8ccc_0000_0000_0000 + u128::from(of.n),
    ));
    let staged = json!({
        "artifact_id": id, "tenant_id": owner, "created_by": owner, "kind": "snapshot",
        "parent_id": null, "operation_id": operation,
    });
    store_admin(store, Method::POST, "/internal/v1/artifacts", staged).await;
    finish_checkpoint(store, owner, &id, operation, of).await;
    id
}

/// Seals the checkpoint `id` that `operation` staged and makes it ready.
async fn finish_checkpoint(
    store: &Router,
    owner: TenantId,
    id: &str,
    operation: agentrun_identity::Uuid,
    of: Checkpoint,
) {
    let digest = |text: String| agentrun_identity::ContentDigest::of_bytes(text.as_bytes());
    let sealed = json!({
        "operation_id": operation,
        "compatibility_fingerprint": "fp",
        "cpu_template": "t2",
        "restore_format": {"family": "simulated", "revision": of.revision},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest(format!("boot-{}", of.n)),
        "origin": {"node_id": "nodea", "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))},
    });
    let path = format!("/internal/v1/artifacts/{id}");
    store_admin(store, Method::POST, &format!("{path}:seal"), sealed).await;
    let state = digest(format!("state-{}", of.n));
    let manifest = json!({
        "version": 1, "artifact_id": id, "kind": "snapshot", "tenant_id": owner, "parent": null,
        "blobs": [{
            "name": "state", "digest": state.to_string().trim_start_matches("sha256:"),
            "size": 4096, "media_type": "application/octet-stream"
        }],
    });
    let model: internal::ArtifactManifest = serde_json::from_value(manifest.clone()).unwrap();
    let copy = |at: u8| format!("0190f000aaaa7bbb8ccc3333333333{at:02x}");
    let root = digest(format!("root-{}", of.n));
    let ready = json!({
        "operation_id": operation,
        "manifest": manifest,
        "manifest_digest": agentrun_cp_store::logic::artifacts::manifest_digest(&model).unwrap(),
        "durable_locations": [format!("origin://o1/roots/{root}.{}", copy(2 * of.n))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": [
            {"name": root, "copy": copy(2 * of.n), "new": true},
            {"name": state, "copy": copy(2 * of.n + 1), "new": true},
        ],
        "object_digests": [root, state],
        "object_count": 2,
        "vcpus": of.vcpus,
        "mem_mib": of.mem_mib,
        "disk_mib": 1024,
    });
    store_admin(store, Method::POST, &format!("{path}:ready"), ready).await;
}

/// Records the checkpoint `of` as the startup checkpoint of `owner`'s version `template`.
pub async fn prepare(store: &Router, owner: TenantId, template: &str, of: Checkpoint) -> String {
    let id = ready_checkpoint(store, owner, of).await;
    start_from(store, owner, template, &id, of).await;
    id
}

/// Ends the startup build `operation` of `owner`'s version `template` with the checkpoint `of`, as
/// the worker that lost the answer of its last step does; the checkpoint's artifact ID.
pub async fn finish_build(
    store: &Router,
    owner: TenantId,
    template: &str,
    operation: &str,
    of: Checkpoint,
) -> String {
    let path = format!("/internal/v1/operations/{operation}");
    let build = store_admin(store, Method::GET, &path, Value::Null).await;
    let id = build["artifact_stage"]["artifact_id"].as_str().unwrap();
    let operation = agentrun_identity::Uuid::parse(operation).unwrap();
    finish_checkpoint(store, owner, id, operation, of).await;
    start_from(store, owner, template, id, of).await;
    let failure = json!({"error": {
        "code": "artifact_unavailable", "message": "its worker left", "retryable": true,
        "request_id": operation
    }});
    let ended = store_admin(store, Method::POST, &format!("{path}/failure"), failure).await;
    assert_eq!(ended["status"], "completed", "{ended}");
    id.to_owned()
}

async fn start_from(store: &Router, owner: TenantId, template: &str, id: &str, of: Checkpoint) {
    let class = json!({
        "restore_format": {"family": "simulated", "revision": of.revision}, "cpu_template": "t2"
    });
    let body = json!({"owner": owner, "template": template, "startup": {
        "artifact_id": id, "vcpus": of.vcpus, "mem_mib": of.mem_mib,
        "network": {"egress_mode": "native", "adapter_profile_version": 1},
        "class": class, "built_at": 1, "producer": "start",
    }});
    let path = "/internal/v1/templates:startup";
    store_admin(store, Method::POST, path, body).await;
}

/// The header of the idempotency key `k`.
pub fn key(k: &str) -> [(&str, &str); 1] {
    [("idempotency-key", k)]
}

/// Registers the version of `owner`'s template `name` that `n` names, kept at the origin `o1`; its
/// artifact ID.
pub async fn register_template(store: &Router, owner: TenantId, name: &str, n: u8) -> String {
    register_template_of(store, owner, name, n, json!({})).await
}

/// [`register_template`] of a version whose registration also states `more`.
pub async fn register_template_of(
    store: &Router,
    owner: TenantId,
    name: &str,
    n: u8,
    more: Value,
) -> String {
    let id = format!("art1-{owner}-0190f000aaaa7bbb8ccc1111111111{n:02x}");
    let digest = |of: &str| agentrun_identity::ContentDigest::of_bytes(of.as_bytes()).to_string();
    let copy = |at: u8| format!("0190f000aaaa7bbb8ccc0000000000{at:02x}");
    let objects = [digest(&format!("root-{n}")), digest(&format!("layer-{n}"))];
    let copies: Vec<Value> = (0..)
        .zip(&objects)
        .map(|(at, name)| json!({"name": name, "copy": copy(2 * n + at), "new": true}))
        .collect();
    let mut body = json!({
        "runtime": {"platform": {"os": "linux", "architecture": "x86_64"}, "boot": {"kind": "linux_kernel"}},
        "artifact_id": id,
        "owner": owner,
        "name": name,
        "created_by": owner,
        "backend": "simulated",
        "manifest_digest": digest(&format!("manifest-{n}")),
        "origin": "o1",
        "durable_location": format!("origin://o1/objects/{}.{}", objects[0], copy(2 * n)),
        "copies": copies,
        "object_digests": objects,
        "virtual_size": 1 << 30,
        "tools_release": "r1",
    });
    for (field, value) in more.as_object().unwrap() {
        body[field] = value.clone();
    }
    let path = "/internal/v1/templates";
    store_as(STORE_TOKEN, store, Method::POST, path, body).await;
    id
}

async fn store_as(token: &str, store: &Router, method: Method, path: &str, body: Value) -> Value {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap();
    let response = store.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert!(
        status.is_success(),
        "{status}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

async fn node_policy_update(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        matches!(
            agentrun_internal_api::validate::validate("NodeUpdateNetworkPolicyRequest", &value),
            Some(Ok(()))
        ),
        "{value:#}"
    );
    let request: internal::NodeUpdateNetworkPolicyRequest = serde_json::from_value(value).unwrap();
    node.journaled(&request.mutation, || {
        let records = node.records.lock();
        let Some(record) = records.get(&id) else {
            return refusal(StatusCode::NOT_FOUND, "not_found");
        };
        let Some(run) = record.execution_id else {
            return refusal(StatusCode::CONFLICT, "conflict");
        };
        if request.expected_revision != record.effective_network.binding_revision {
            return refusal(StatusCode::CONFLICT, "conflict");
        }
        let revision = request.expected_revision + 1;
        let answer = json!({
            "run_id": run,
            "operation_id": request.mutation.operation_id,
            "desired_revision": revision,
            "active_revision": revision,
            "last_applied_revision": revision,
            "recorded_revision": revision,
            "phase": "applied",
            "observed_at_ms": 0,
        });
        drop(records);
        node.policy_updates.lock().push(request.clone());
        node.remember(&request.mutation, &answer);
        axum::Json(answer).into_response()
    })
}

async fn node_patch(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let request: internal::NodeSandboxPatchRequest = serde_json::from_slice(&body).unwrap();
    node.journaled(&request.mutation, || {
        let mut records = node.records.lock();
        // A row whose run went elsewhere is not the sandbox.
        let here = |record: &&mut internal::NodeSandboxRecord| {
            record.state != internal::NodeSandboxLifecycle::TerminalLocal
        };
        let Some(record) = records.get_mut(&id).filter(here) else {
            return refusal(StatusCode::NOT_FOUND, "not_found");
        };
        if let Some(labels) = &request.labels {
            record.labels = labels.clone();
        }
        if let Some(asked) = &request.lifecycle {
            let kept = &mut record.effective_lifecycle;
            kept.ttl_secs = asked.ttl_secs.or(kept.ttl_secs);
            kept.on_expiry = asked.on_expiry.or(kept.on_expiry);
            kept.auto_resume = asked.auto_resume.or(kept.auto_resume);
            kept.expiry_pause_kind = asked.expiry_pause_kind.or(kept.expiry_pause_kind);
            kept.idle_timeout_secs = asked.idle_timeout_secs.or(kept.idle_timeout_secs);
        }
        let answer = record.clone();
        drop(records);
        node.remember(&request.mutation, &answer);
        axum::Json(answer).into_response()
    })
}

async fn node_verb(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    if node.recovering.load(Ordering::SeqCst) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            axum::Json(json!({
                "code": "owner_unavailable",
                "message": "the node is recovering its sandboxes",
                "retryable": true,
                "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
            })),
        )
            .into_response();
    }
    let Some((id, verb)) = segment.rsplit_once(':') else {
        return refusal(StatusCode::NOT_FOUND, "not_found");
    };
    node.verbs
        .lock()
        .push((verb.to_owned(), serde_json::from_slice(&body).unwrap()));
    let (mutation, change): (internal::NodeMutationRequest, Change) = match verb {
        "hold-inbound" => {
            let request: internal::NodeInboundHoldRequest = serde_json::from_slice(&body).unwrap();
            node.inbound_asked.fetch_add(1, Ordering::SeqCst);
            let held_before = !node.inbound.lock().insert(request.migration_id);
            return axum::Json(internal::NodeInboundHoldResult {
                migration_id: request.migration_id,
                held_before,
            })
            .into_response();
        }
        "release-inbound" => {
            let request: internal::NodeInboundReleaseRequest =
                serde_json::from_slice(&body).unwrap();
            let released = node.inbound.lock().remove(&request.migration_id);
            return axum::Json(internal::NodeInboundReleaseResult { released }).into_response();
        }
        "touch" => (
            serde_json::from_slice(&body).unwrap(),
            Box::new(|r| r.expires_at += 1_000),
        ),
        "kill" => {
            if node.restores.end_accepted(id) {
                return refusal(StatusCode::NOT_FOUND, "not_found");
            }
            let request: internal::NodeKillRequest = serde_json::from_slice(&body).unwrap();
            (
                request.mutation,
                Box::new(|r| {
                    r.state = internal::NodeSandboxLifecycle::TerminalLocal;
                    r.ended_here = Some(true);
                }),
            )
        }
        "pause" => {
            let request: internal::NodePauseRequest = serde_json::from_slice(&body).unwrap();
            let kind = request.kind;
            (
                request.mutation,
                Box::new(move |r| {
                    r.state = internal::NodeSandboxLifecycle::PausedLocalReady;
                    r.pause_kind = Some(kind);
                    r.execution_id = None;
                }),
            )
        }
        "resume" => {
            let request: internal::NodeResumeRequest = serde_json::from_slice(&body).unwrap();
            if let Some(answer) = node.runs_already(id, &request) {
                return answer;
            }
            let row = node.records.lock().get(id).map(|record| record.state);
            if row == Some(internal::NodeSandboxLifecycle::CreatingFromArtifact) {
                return refusal(StatusCode::CONFLICT, "lifecycle_conflict");
            }
            (
                internal::NodeMutationRequest {
                    request_id: request.request_id,
                    operation_id: request.operation_id,
                    operation_digest: request.operation_digest,
                    tenant_id: request.tenant_id,
                },
                Box::new(move |r| {
                    r.state = internal::NodeSandboxLifecycle::Running;
                    r.pause_kind = None;
                    r.resources.vcpus = request.vcpus.unwrap_or(r.resources.vcpus);
                    r.resources.mem_mib = request.mem_mib.unwrap_or(r.resources.mem_mib);
                    if let Some(limits) = request.limits {
                        r.limits = limits;
                    }
                    r.execution_id =
                        Some(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(78)));
                }),
            )
        }
        "rollback" => {
            let request: internal::NodeRollbackRequest = serde_json::from_slice(&body).unwrap();
            (request.mutation, Box::new(|_| ()))
        }
        "resize" => {
            let request: internal::NodeResizeRequest = serde_json::from_slice(&body).unwrap();
            (
                request.mutation,
                Box::new(move |r| {
                    r.resources.vcpus = request.vcpus.unwrap_or(r.resources.vcpus);
                    r.resources.mem_mib = request.mem_mib.unwrap_or(r.resources.mem_mib);
                    r.limits = request.limits;
                }),
            )
        }
        other => return restores::verb(&node, id, other, &body).await,
    };
    node.journaled(&mutation, || {
        let mut records = node.records.lock();
        let Some(record) = records.get_mut(id) else {
            return refusal(StatusCode::NOT_FOUND, "not_found");
        };
        if record.state == internal::NodeSandboxLifecycle::TerminalLocal {
            // A run that moved away did not end here.
            return if record.ended_here == Some(false) {
                refusal(StatusCode::NOT_FOUND, "not_found")
            } else {
                refusal(StatusCode::GONE, "gone")
            };
        }
        change(record);
        let answer = record.clone();
        drop(records);
        if verb == "resume" || verb == "rollback" {
            let ready = node.ready(&answer);
            node.remember(&mutation, &ready);
            return axum::Json(ready).into_response();
        }
        node.remember(&mutation, &answer);
        axum::Json(answer).into_response()
    })
}

/// What a verb does to a record.
type Change = Box<dyn FnOnce(&mut internal::NodeSandboxRecord) + Send>;

/// What the placement step does with the next create.
pub enum Script {
    /// Ready on node `on` (an index of the cell's nodes).
    Ready { on: usize },
    /// Served by idle stock of node `on`.
    Stock { on: usize },
    /// Not placed after attempts on `attempts` (indexes of the cell's nodes).
    Fail { attempts: Vec<usize>, why: Reason },
    /// What the test makes of the request.
    Answer(Box<Answering>),
    /// It waits for a node, for as long as its caller does.
    Wait,
}

/// How a test answers a request.
pub type Answering = dyn FnOnce(&PlaceRequest) -> Result<Placed, Unplaceable> + Send;

/// The placed sandboxes no create accepted, each to be killed at its node.
#[derive(Default)]
pub struct Killed(pub Mutex<Vec<(NodeKey, SandboxId)>>);

impl Strays for Killed {
    fn stray(&self, node: &NodeKey, _operation: OperationId, sandbox: SandboxId) {
        self.0.lock().push((node.clone(), sandbox));
    }
}

/// A scripted placement step.
pub struct FakePlacer {
    pub ready: AtomicBool,
    pub turns: AtomicBool,
    pub nodes: Vec<Arc<FakeNode>>,
    script: Mutex<VecDeque<Script>>,
    pub requests: Mutex<Vec<PlaceRequest>>,
    /// Whether an attempt of the creates that wait ([`Script::Wait`]) left for a node.
    pub sent: AtomicBool,
    pub terms: Mutex<Vec<(TenantId, TenantTerms)>>,
    pub refuse_terms: AtomicBool,
    /// What each node's live stream states of its operator's drain.
    pub drains: Mutex<BTreeMap<NodeKey, bool>>,
    /// How long ago each node was last heard on its placement channel.
    pub silent: Mutex<BTreeMap<NodeKey, std::time::Duration>>,
    /// What the placement step states of each node; every node, with room, unless a test says
    /// otherwise.
    pub facts: Mutex<Vec<Arc<NodeSnapshot>>>,
    board: FaultBoard,
    claims: InFlightClaims,
    /// Each start that was sent, and what its node's answer said.
    pub starts: Mutex<Vec<(NodeKey, Option<StartAnswer>)>>,
    /// The sandboxes it placed and no create accepted.
    pub killed: Arc<Killed>,
}

impl std::fmt::Debug for FakePlacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakePlacer")
    }
}

impl FakePlacer {
    pub fn push(&self, script: Script) {
        self.script.lock().push_back(script);
    }

    /// Changes what is stated of `node`.
    pub fn restate(&self, node: &FakeNode, change: impl FnOnce(&mut NodeSnapshot)) {
        let mut facts = self.facts.lock();
        let fact = facts.iter_mut().find(|fact| fact.key == node.key());
        change(Arc::make_mut(fact.unwrap()));
    }

    fn planner<T>(&self, ask: impl FnOnce(&Planner<'_>) -> T) -> T {
        ask(&Planner {
            nodes: &self.node_facts(),
            board: &self.board,
            claims: &self.claims,
            settings: &PlannerSettings::default(),
            domain: &DomainId::default_domain(),
            now: UnixMs(1_000_000),
        })
    }
}

/// Room of `vcpus` and `mem_mib` and plenty of the rest.
pub fn room_of(vcpus: u64, mem_mib: u64) -> ResourceVector {
    ResourceVector::of(&[
        (SANDBOX, 100),
        (NATIVE_NETWORK_SLOTS, 100),
        (VCPU, vcpus * 1_000),
        (MEMORY, mem_mib << 20),
        (DISK, 1 << 40),
    ])
    .unwrap()
}

/// `node` with plenty of room, `disk_mib` of it on its disk, that reads memory and roots remotely.
pub fn stated(node: &FakeNode, disk_mib: u64) -> Arc<NodeSnapshot> {
    let vector = |disk_mib: u64| {
        ResourceVector::of(&[
            (SANDBOX, 100),
            (NATIVE_NETWORK_SLOTS, 100),
            (VCPU, 16_000),
            (MEMORY, 64 << 30),
            (DISK, disk_mib << 20),
        ])
        .unwrap()
    };
    Arc::new(NodeSnapshot {
        free: vector(disk_mib),
        free_disk_mib: Some(1 << 20),
        ..NodeSnapshot::open(
            node.key(),
            NodeTag::parse(&node.tag).unwrap(),
            Arc::new(NodeTraits {
                capabilities: ["backend.simulated", "guest.linux", "guest.linux.x86_64"]
                    .map(str::to_owned)
                    .to_vec(),
                cpu_templates: vec!["t2".to_owned()],
                restore_formats: ["firecracker", "simulated"]
                    .map(|family| RestoreFormat {
                        family: family.to_owned(),
                        revision: 1,
                    })
                    .to_vec(),
                origins: vec!["o1".to_owned()],
                agent_wire_majors: vec![1],
                memory_backends: vec!["device".to_owned()],
                root_realizations: vec!["assembled".to_owned(), "served".to_owned()],
                ..NodeTraits::default()
            }),
            vector(1 << 20),
        )
    })
}

impl Placer for FakePlacer {
    fn place(&self, request: PlaceRequest, _wait: std::time::Duration) -> BoxFuture<'_, Delivery> {
        Box::pin(async move {
            self.requests.lock().push(request.clone());
            let script = self
                .script
                .lock()
                .pop_front()
                .unwrap_or(Script::Ready { on: 0 });
            let placed = match script {
                Script::Ready { on } | Script::Stock { on } => {
                    let born = match script {
                        Script::Stock { .. } => Born::Stock,
                        _ => Born::Attempt,
                    };
                    let node = &self.nodes[on];
                    let sandbox = node.attempt(request.tenant, request.operation);
                    let record = node.record(&sandbox);
                    node.hold(record.clone());
                    Ok(Placed {
                        operation: request.operation,
                        node: node.key(),
                        sandbox,
                        record: serde_json::to_vec(&record).unwrap(),
                        generation: AdmissionGeneration::FIRST,
                        born,
                    })
                }
                Script::Fail { attempts, why } => Err(Unplaceable {
                    reason: why,
                    attempts: attempts.iter().map(|i| self.nodes[*i].key()).collect(),
                    sandboxes: attempts
                        .iter()
                        .map(|i| self.nodes[*i].attempt(request.tenant, request.operation))
                        .collect(),
                    unnamed: Vec::new(),
                }),
                Script::Answer(answer) => answer(&request),
                Script::Wait => std::future::pending().await,
            };
            let strays = Arc::clone(&self.killed) as Arc<dyn Strays>;
            placed.map(|placed| Delivered::new(placed, Some(strays)))
        })
    }

    fn is_sent(&self, _operation: OperationId) -> bool {
        self.sent.load(Ordering::SeqCst)
    }

    fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst) && self.turns()
    }

    fn turns(&self) -> bool {
        self.turns.load(Ordering::SeqCst)
    }

    fn set_terms(&self, terms: &[(TenantId, TenantTerms)]) -> agentrun_cp_api::Result<()> {
        if self.refuse_terms.load(Ordering::SeqCst) {
            return Err(agentrun_cp_api::ApiError::config("the terms are refused"));
        }
        self.terms.lock().extend_from_slice(terms);
        Ok(())
    }

    fn plan_start(&self, start: &Start, among: &dyn Fn(&NodeKey) -> bool) -> Vec<NodeKey> {
        self.planner(|planner| planner.targets(start, among))
    }

    fn plan_children(
        &self,
        start: &Start,
        children: Children,
        among: &dyn Fn(&NodeKey) -> bool,
    ) -> Vec<Vec<NodeKey>> {
        self.planner(|planner| planner.children(start, children, among))
    }

    fn start_sent(&self, start: &Start, node: &NodeKey) {
        self.starts.lock().push((node.clone(), None));
        self.planner(|planner| planner.claim(start, node, 1));
    }

    fn start_answered(&self, start: &Start, node: &NodeKey, answer: StartAnswer) {
        let mut starts = self.starts.lock();
        let sent = starts.iter_mut().rev().find(|(sent, _)| sent == node);
        sent.expect("an answer to a start that was sent").1 = Some(answer);
        self.planner(|planner| planner.answered(start, node, answer));
    }

    fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        self.drains.lock().get(node).copied()
    }

    fn silent_for(&self, node: &NodeKey) -> Option<std::time::Duration> {
        self.silent.lock().get(node).copied()
    }

    fn node_facts(&self) -> agentrun_cp_placement::nodes::NodeList {
        self.facts.lock().iter().cloned().collect()
    }
}

/// The cell.
pub struct Cell {
    pub server: Arc<ApiServer>,
    pub router: Router,
    pub transport: RouterTransport,
    pub store: Router,
    pub nodes: Vec<Arc<FakeNode>>,
    pub placer: Arc<FakePlacer>,
    /// The derived state the server runs over.
    pub derived: MemoryBackend,
    pub secrets: MapSecrets,
    pub dir: tempfile::TempDir,
}

pub fn config_text(dir: &std::path::Path, extra_tenant: &str) -> String {
    format!(
        r#"
[api]
listen = "127.0.0.1:8443"
transport = "loopback-cleartext"

[api_server]
replica_id = "api-0"
public_endpoint = "https://api.example.test"
ingress_endpoint = "https://ingress.example.test"
boot_snapshot_file = "{boot}"
boot_store_deadline_ms = 2000
restore_fence_after_ms = 500
silent_target_after_ms = 1000

[placement]
domain = "cell-a"
create_wait_timeout_secs = 30

[store]
url = "{STORE}"
transport = "trusted-proxy"
token_file = "/s/store"

[ticket]
port_tickets = true
signing_key_id = "k1"
signing_seed_file = "/s/seed"

[e2b]
path_prefix = "/e2b"
sdk_domain = "sdk.example.test"

[data_plane]
token_file = "/s/dp"

[metrics_scraper]
token_file = "/s/scraper"

[operator]
token_file = "/s/operator"

[[tenants]]
name = "acme"
token_file = "/s/acme"
auth_epoch = 1
e2b_key_file = "/s/acme-e2b"

[tenants.rate_limits]
ticket = {{ rate = 1, burst = 2, period_secs = 60 }}

[[tenants]]
name = "globex"
token_file = "/s/globex"
auth_epoch = 1
{extra_tenant}

[[nodes]]
node_id = "nodea"
instance_uid = "00000000000000000000000000000001"
identity_token_file = "/s/nodea-id"
control_token_file = "/s/nodea-control"

[[nodes]]
node_id = "nodeb"
instance_uid = "00000000000000000000000000000002"
identity_token_file = "/s/nodeb-id"
control_token_file = "/s/nodeb-control"
"#,
        boot = dir.join("boot.json").display(),
    )
}

/// Stages the tools release `r1`, as the admin worker does: an image that runs SDK daemon 0.4.0,
/// a plain one, and the agent's disk of a macOS guest.
pub async fn stage_tools(store: &Router) {
    let body = json!({"images": [{
        "system": "linux", "architecture": "x86_64", "flavor": "envd", "digest": TOOLS_DIGEST,
        "size_bytes": 1, "format": "tools-erofs", "agent_wire": "1.2", "envd_version": "0.4.0",
        "envd_commit": "4".repeat(40)
    }, {
        "system": "linux", "architecture": "x86_64", "flavor": "plain",
        "digest": format!("sha256:{}", "e".repeat(64)),
        "size_bytes": 1, "format": "tools-erofs", "agent_wire": "1.2"
    }, {
        "system": "macos", "architecture": "x86_64", "flavor": "agent",
        "digest": format!("sha256:{}", "f".repeat(64)),
        "size_bytes": 1, "format": "agent-disk-fat32", "agent_wire": "1.2"
    }]});
    let request = Request::builder()
        .method(Method::PUT)
        .uri("/internal/v1/tools-releases/r1")
        .header(
            header::AUTHORIZATION,
            "Bearer admin-worker-token-0123456789",
        )
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap();
    let response = store.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    assert!(
        status.is_success(),
        "{status}: {}",
        String::from_utf8_lossy(&bytes)
    );
}

pub fn store_router() -> Router {
    store_router_and_store().0
}

/// The store's router, and the store under it for a test to write rows no route writes.
pub fn store_router_and_store() -> (Router, Store) {
    let db =
        SqliteDatabase::open_in_memory(Arc::new(agentrun_cp_store::backend::SystemClock)).unwrap();
    let store = Store::new(Database::Sqlite(db), CallBounds::default());
    let tokens = Tokens::new(
        STORE_TOKEN.to_owned(),
        "admin-worker-token-0123456789".to_owned(),
        "collector-token-0123456789".to_owned(),
        "store-scraper-token-0123456789".to_owned(),
    )
    .unwrap();
    let router = agentrun_cp_store::http::router(AppState {
        store: store.clone(),
        tokens: Arc::new(tokens),
        registry: &REGISTRY,
    });
    (router, store)
}

impl Cell {
    pub async fn new() -> Cell {
        Self::with(store_router(), "").await
    }

    pub async fn with(store: Router, extra_tenant: &str) -> Cell {
        Self::with_secrets(store, extra_tenant, |_| {}).await
    }

    /// A cell with more tenants, whose secrets `more` puts.
    pub async fn with_secrets(
        store: Router,
        extra_tenant: &str,
        more: impl FnOnce(&MapSecrets),
    ) -> Cell {
        let dir = tempfile::tempdir().unwrap();
        stage_tools(&store).await;
        let nodes = vec![
            FakeNode::new(1, "nodea", "node0001"),
            FakeNode::new(2, "nodeb", "node0002"),
        ];
        let transport = RouterTransport::new();
        transport.serve(STORE, store.clone());
        for node in &nodes {
            transport.serve(node.origin.clone(), node.router());
        }
        let secrets = MapSecrets::new();
        for (path, value) in [
            ("/s/store", STORE_TOKEN),
            ("/s/seed", SEED),
            ("/s/dp", DP_TOKEN),
            ("/s/scraper", SCRAPER_TOKEN),
            ("/s/operator", OPERATOR_TOKEN),
            ("/s/migrator", MIGRATOR_TOKEN),
            ("/s/acme", TENANT_TOKEN),
            ("/s/acme-e2b", E2B_KEY),
            ("/s/globex", OTHER_TOKEN),
            ("/s/toolkit-seal", SEAL_KEY),
        ] {
            secrets.put(path, value);
        }
        for node in &nodes {
            secrets.put(
                format!("/s/{}-id", node.node_id),
                node.identity_token.clone(),
            );
            secrets.put(
                format!("/s/{}-control", node.node_id),
                node.control_token.clone(),
            );
        }
        more(&secrets);
        let placer = Arc::new(FakePlacer {
            ready: AtomicBool::new(true),
            turns: AtomicBool::new(true),
            nodes: nodes.clone(),
            script: Mutex::new(VecDeque::new()),
            requests: Mutex::new(Vec::new()),
            terms: Mutex::new(Vec::new()),
            sent: AtomicBool::new(false),
            refuse_terms: AtomicBool::new(false),
            drains: Mutex::new(BTreeMap::new()),
            silent: Mutex::new(BTreeMap::new()),
            facts: Mutex::new(nodes.iter().map(|node| stated(node, 1 << 20)).collect()),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            starts: Mutex::new(Vec::new()),
            killed: Arc::default(),
        });
        let config = ServerConfig::parse(&config_text(dir.path(), extra_tenant)).unwrap();
        let derived = MemoryBackend::new(0);
        let server = Self::boot_over(config, &transport, &secrets, &placer, &derived)
            .await
            .unwrap();
        let mut cell = Cell {
            router: server.router(),
            server,
            transport,
            store,
            nodes,
            placer,
            derived,
            secrets,
            dir,
        };
        for index in 0..cell.nodes.len() {
            let node = Arc::clone(&cell.nodes[index]);
            let reply = cell
                .call(
                    Method::POST,
                    "/internal/v1/nodes/register",
                    Some(&node.identity_token),
                    Some(node.registration()),
                )
                .await;
            assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        }
        cell.router = cell.server.router();
        cell
    }

    pub async fn boot(
        config: ServerConfig,
        transport: &RouterTransport,
        secrets: &MapSecrets,
        placer: &Arc<FakePlacer>,
    ) -> agentrun_cp_api::Result<Arc<ApiServer>> {
        let derived = MemoryBackend::new(0);
        Self::boot_over(config, transport, secrets, placer, &derived).await
    }

    /// Boots a replica over `derived`, which another may share.
    pub async fn boot_over(
        config: ServerConfig,
        transport: &RouterTransport,
        secrets: &MapSecrets,
        placer: &Arc<FakePlacer>,
        derived: &MemoryBackend,
    ) -> agentrun_cp_api::Result<Arc<ApiServer>> {
        let placer = Arc::clone(placer);
        ApiServer::boot(
            config,
            Parts {
                transport: Arc::new(transport.clone()),
                clock: Arc::new(SystemClock::new()),
                registry: &REGISTRY,
                secrets: Arc::new(secrets.clone()),
                derived: AnyBackend::Memory(derived.clone()),
                facts: None,
                nodes: Arc::default(),
                placer: Box::new(move |_, _, _| Ok(placer as Arc<dyn Placer>)),
            },
        )
        .await
    }

    pub fn tenant(&self) -> TenantId {
        self.server.tenants()["acme"]
    }

    pub async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        self.call_with(method, path, token, body, &[]).await
    }

    pub async fn call_with(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        call_at(&self.router, method, path, token, body, headers).await
    }

    /// Creates a sandbox and answers its ID.
    pub async fn create(&self) -> SandboxId {
        let reply = self
            .call(
                Method::POST,
                "/v1/sandboxes",
                Some(TENANT_TOKEN),
                Some(json!({"source": {"kind": "boot", "template": "base"}})),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        SandboxId::parse(reply.body["sandbox_id"].as_str().unwrap()).unwrap()
    }
}

/// One call to `router`, a replica's.
pub async fn call_at(
    router: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> Reply {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    for (k, v) in headers {
        request = request.header(*k, *v);
    }
    let request = match body {
        Some(body) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap(),
        None => request.body(Body::empty()).unwrap(),
    };
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 64 << 20).await.unwrap();
    let body = serde_json::from_slice(&bytes)
        .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    Reply {
        status,
        headers,
        body,
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}
