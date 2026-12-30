//! What the store's integration tests share: a store with a clock the test sets (on a SQLite file,
//! or on PostgreSQL in a schema of its own where `AGENTRUN_TEST_POSTGRES_URL` names a database),
//! the store API with its four roles, and builders of valid request bodies.

#![allow(dead_code)]

pub mod cell;
pub mod programs;

use std::sync::Arc;

use agentrun_cp_store::backend::postgres::{PostgresDatabase, PostgresSettings, Transport};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{
    Access, Cond, Database, Horizon, Lock, ManualClock, Row, Select, Tx, Value as Cell,
};
use agentrun_cp_store::http::{self, AppState, Tokens};
use agentrun_cp_store::logic::{Limits, artifacts, operations, toolkits};
use agentrun_cp_store::schema::Table;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_identity::{ArtifactId, ArtifactPurpose, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    self, NodeBootRegistered, NodeInstanceKey, NodePublishStartup, NodeStart,
    NodeTemplatePrepareRequest, OperationCreateRequest, OperationKind, PublishedStartupPlan,
    RequestedCompletion, TemplatePublishPlan,
};
use agentrun_metrics::Registry;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const TENANT: &str = "tenant01";
pub const START_MS: i64 = 1_800_000_000_000;

pub const API: &str = "api-server-token-0123456789";
pub const ADMIN: &str = "admin-worker-token-0123456789";
pub const COLLECTOR: &str = "collector-token-0123456789";
pub const SCRAPER: &str = "scraper-token-0123456789";

static REGISTRY: Registry = Registry::new();

/// The variable that names a PostgreSQL database (a connection string usable over a loopback or
/// trusted transport); where it is set, every harness runs on it, each in a schema of its own.
pub const POSTGRES_URL_VARIABLE: &str = "AGENTRUN_TEST_POSTGRES_URL";

/// A store on a SQLite file in a temporary directory, or on PostgreSQL in a fresh schema.
pub struct Harness {
    pub store: Store,
    pub clock: Arc<ManualClock>,
    pub app: axum::Router,
    place: Place,
}

/// Runs `f` on a thread of its own, outside any async runtime: the synchronous PostgreSQL client
/// starts a runtime of its own, which a thread of a runtime may not (the store itself opens and
/// calls the database on blocking threads).
fn off_runtime<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    std::thread::scope(|scope| scope.spawn(f).join().unwrap())
}

/// Where the database of a harness is.
enum Place {
    /// `store.db` in a directory.
    File(tempfile::TempDir),
    /// A schema of the PostgreSQL database at a URL.
    Schema { url: String, schema: String },
}

impl Place {
    fn open(&self, clock: Arc<ManualClock>, bounds: &CallBounds) -> Database {
        match self {
            Place::File(dir) => {
                let path = dir.path().join("store.db");
                Database::Sqlite(SqliteDatabase::open(&path, clock).unwrap())
            }
            Place::Schema { url, schema } => {
                let settings = PostgresSettings {
                    url: url.clone(),
                    transport: Transport::TrustedProxy,
                    schema: schema.clone(),
                    call_threads: bounds.call_threads,
                    replicas: 1,
                    reserve_connections: 0,
                };
                let db = off_runtime(|| PostgresDatabase::open(settings).unwrap());
                Database::Postgres(Box::new(db.with_clock(clock)))
            }
        }
    }
}

impl Harness {
    pub fn new() -> Self {
        Self::with_bounds(CallBounds::default())
    }

    pub fn with_bounds(bounds: CallBounds) -> Self {
        Self::on(std::env::var(POSTGRES_URL_VARIABLE).ok(), bounds)
    }

    /// A store in a fresh schema of the PostgreSQL database at `url`, else on a SQLite file.
    pub fn on(url: Option<String>, bounds: CallBounds) -> Self {
        let place = match url {
            Some(url) => Place::Schema {
                url,
                schema: format!("agentrun_t_{}", uuid::Uuid::new_v4().simple()),
            },
            None => Place::File(tempfile::tempdir().unwrap()),
        };
        let clock = Arc::new(ManualClock::new(START_MS));
        let harness = Self::at(place, clock, bounds);
        // What an operator does first: a template version is pinned to an image of a release.
        harness
            .write(|tx| {
                let stage = serde_json::from_value(json!({"images": [
                    tools_image("x86_64", "plain", TOOLS), tools_image("x86_64", "envd", "envd")
                ]}));
                toolkits::stage(tx, TOOLS, &stage.unwrap())?;
                toolkits::activate(tx, TOOLS).map(drop)
            })
            .unwrap();
        harness
    }

    fn at(place: Place, clock: Arc<ManualClock>, bounds: CallBounds) -> Self {
        let store = Store::new(place.open(clock.clone(), &bounds), bounds);
        REGISTRY.register_collection(&agentrun_cp_store::metrics::METRICS);
        let tokens = Tokens::new(
            API.to_owned(),
            ADMIN.to_owned(),
            COLLECTOR.to_owned(),
            SCRAPER.to_owned(),
        )
        .unwrap();
        let app = http::router(AppState {
            store: store.clone(),
            tokens: Arc::new(tokens),
            registry: &REGISTRY,
        });
        Harness {
            store,
            clock,
            app,
            place,
        }
    }

    /// The same store after a restart of its process: closed, and opened where it was.
    pub fn restarted(self) -> Self {
        let Harness {
            store,
            clock,
            app,
            place,
        } = self;
        let bounds = store.bounds();
        off_runtime(move || drop((app, store)));
        Self::at(place, clock, bounds)
    }

    /// The time of the clock the test sets.
    pub fn clock_ms(&self) -> i64 {
        agentrun_cp_store::backend::Clock::now_ms(&*self.clock)
    }

    /// Runs a write transaction on the calling thread (on PostgreSQL, on a thread of its own).
    pub fn write<T: Send>(
        &self,
        body: impl Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T> + Sync,
    ) -> agentrun_cp_store::error::Result<T> {
        self.blocking(Access::Write, &body)
    }

    /// Runs `body` once for each of `0..n` at the same time, each as its own write call, and
    /// answers what each came to.
    pub fn race<T: Send>(
        &self,
        n: usize,
        body: impl Fn(usize, &mut dyn Tx) -> agentrun_cp_store::error::Result<T> + Sync,
    ) -> Vec<agentrun_cp_store::error::Result<T>> {
        let start = std::sync::Barrier::new(n);
        std::thread::scope(|scope| {
            let racers: Vec<_> = (0..n)
                .map(|i| {
                    let (start, body, store) = (&start, &body, &self.store);
                    scope.spawn(move || {
                        start.wait();
                        store.call_blocking(Access::Write, &|tx| body(i, tx))
                    })
                })
                .collect();
            racers.into_iter().map(|r| r.join().unwrap()).collect()
        })
    }

    /// Whether the store runs one write call at a time, so that no two of a race are ever open
    /// together.
    pub fn race_is_serial(&self) -> bool {
        matches!(self.place, Place::File(_))
    }

    fn blocking<T: Send>(
        &self,
        access: Access,
        body: &(dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T> + Sync),
    ) -> agentrun_cp_store::error::Result<T> {
        if matches!(self.place, Place::File(_)) {
            return self.store.call_blocking(access, body);
        }
        off_runtime(|| self.store.call_blocking(access, body))
    }

    /// Runs a read transaction on the calling thread (on PostgreSQL, on a thread of its own).
    pub fn read<T: Send>(
        &self,
        body: impl Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T> + Sync,
    ) -> agentrun_cp_store::error::Result<T> {
        self.blocking(Access::Read, &body)
    }

    /// Sends one request to the store API.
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
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        for (k, v) in headers {
            request = request.header(*k, *v);
        }
        let request = match body {
            Some(body) => request
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap(),
            None => request.body(Body::empty()).unwrap(),
        };
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        Reply {
            status,
            headers,
            body,
        }
    }

    pub async fn get(&self, path: &str, token: &str) -> Reply {
        self.call(Method::GET, path, Some(token), None).await
    }

    pub async fn post(&self, path: &str, token: &str, body: Value) -> Reply {
        self.call(Method::POST, path, Some(token), Some(body)).await
    }

    pub async fn put(&self, path: &str, token: &str, body: Value) -> Reply {
        self.call(Method::PUT, path, Some(token), Some(body)).await
    }

    pub async fn delete(&self, path: &str, token: &str) -> Reply {
        self.call(Method::DELETE, path, Some(token), None).await
    }
}

/// One answer of the store API.
#[derive(Debug)]
pub struct Reply {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub body: Value,
}

impl Reply {
    /// Asserts the status and answers the body.
    #[track_caller]
    pub fn expect(&self, status: u16) -> &Value {
        assert_eq!(self.status.as_u16(), status, "{:#}", self.body);
        &self.body
    }

    /// Asserts an internal error body of `code`.
    #[track_caller]
    pub fn refused(&self, status: u16, code: &str) {
        assert_eq!(self.status.as_u16(), status, "{:#}", self.body);
        assert_eq!(self.body["code"], code, "{:#}", self.body);
        assert!(self.body["message"].is_string());
        assert!(self.body["request_id"].is_string());
    }

    /// Decodes the body as a model through its boundary.
    #[track_caller]
    pub fn model<T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned>(
        &self,
    ) -> T {
        boundary::from_value(self.body.clone()).unwrap_or_else(|e| panic!("{e:?}: {:#}", self.body))
    }
}

/// An instance UUID.
pub fn instance(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
        0x0190_0000_0000_7000_8000_0000_0000_0000 + n,
    ))
}

pub fn node(id: &str, n: u128) -> NodeInstanceKey {
    NodeInstanceKey {
        node_id: id.to_owned(),
        instance_uid: instance(n),
    }
}

pub fn node_json(node: &NodeInstanceKey) -> Value {
    json!({"node_id": node.node_id, "instance_uid": node.instance_uid.to_string()})
}

/// A sandbox of [`TENANT`] born on the node of `tag`.
pub fn sandbox(tag: &str, n: u128) -> String {
    SandboxId::from_uuid(
        TenantId::parse(TENANT).unwrap(),
        agentrun_identity::Uuid::from_bytes(n.to_be_bytes()),
        NodeTag::parse(tag).unwrap(),
    )
    .to_string()
}

pub fn digest(seed: &str) -> String {
    use sha2_like::hash;
    format!("sha256:{}", hash(seed))
}

/// The copy the publication of an object (or of a root) of this name wrote: a UUIDv7 as one
/// spells it in a key.
pub fn copy(name: &str) -> String {
    let hex = sha2_like::hash(name);
    format!("01900000{}7{}8{}", &hex[..4], &hex[4..7], &hex[7..22])
}

/// `names`, each with the one copy its publication wrote.
pub fn copies(names: &[String]) -> Value {
    names
        .iter()
        .map(|name| json!({"name": name, "copy": copy(name), "new": true}))
        .collect()
}

/// The durable location a publication's root of this seed has at `origin`.
pub fn location(origin: &str, seed: &str) -> String {
    let root = digest(seed);
    format!("origin://{origin}/roots/{root}.{}", copy(&root))
}

/// Hex of a stable 32-byte value per seed.
pub mod sha2_like {
    pub fn hash(seed: &str) -> String {
        let mut out = String::with_capacity(64);
        let mut state: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in seed.bytes() {
            state ^= u64::from(byte);
            state = state.wrapping_mul(0x0100_0000_01b3);
        }
        for i in 0..4u64 {
            let mut x = state ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            x ^= x >> 33;
            x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
            x ^= x >> 33;
            out.push_str(&format!("{x:016x}"));
        }
        out
    }
}

pub fn node_record(node: &NodeInstanceKey, tag: &str) -> Value {
    json!({
        "instance": node_json(node),
        "node_tag": tag,
        "control_address": format!("https://{}.cell:7001", node.node_id),
        "data_plane_address": format!("https://{}.cell:7002", node.node_id),
        "fact_address": null,
        "admitted": true,
        "beat_interval_secs": 5,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": ["cpu_millis"]},
        "capabilities": [],
        "allocatable": {"cpu_millis": 8000},
        "network": {
            "egress_connect_v4": true,
            "egress_connect_v6": false,
            "nat64": false,
            "native_guest_families": ["ipv4"],
            "dns": true,
            "mtu": 1500,
            "probe_generation": 1,
            "observed_at": 0,
            "valid_until": 0
        },
        "cpu": {
            "vendor": "test",
            "family": "6",
            "model": "1",
            "current_template": "t1",
            "qualified_templates": ["t1"]
        },
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    })
}

pub fn restore_spec() -> Value {
    json!({
        "template_ref": "tenant01/base",
        "backend": "firecracker",
        "cpu_template": "t1",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "class": "best_effort",
        "limits": {"disk": null, "egress": null},
        "labels": {},
        "effective_lifecycle": {"ttl_secs": null},
        "effective_network": {
            "egress_mode": "native",
            "policy_digest": digest("policy"),
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
            "binding_revision": 1
        },
        "created_at": 1
    })
}

/// A manifest of one blob, with its digest.
pub fn manifest(artifact_id: &str, kind: &str, seed: &str) -> (Value, String) {
    let tenant = artifact_id
        .trim_start_matches("art1-")
        .trim_start_matches("pub-")
        .split('-')
        .next()
        .unwrap()
        .to_owned();
    let manifest = json!({
        "version": 1,
        "artifact_id": artifact_id,
        "kind": kind,
        "tenant_id": tenant,
        "parent": null,
        "blobs": [{
            "name": "state",
            "digest": sha2_like::hash(seed),
            "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let model: models::ArtifactManifest = boundary::from_value(manifest.clone()).unwrap();
    let d = artifacts::manifest_digest(&model).unwrap();
    (manifest, d)
}

/// The recovery checkpoint of a sandbox at a tenancy taken by a pause operation.
pub fn checkpoint_id(sandbox_id: &str, tenancy: u64, pause: agentrun_identity::Uuid) -> String {
    ArtifactId::archive(
        SandboxId::parse(sandbox_id).unwrap(),
        tenancy,
        OperationId::from_uuid(pause),
    )
    .to_string()
}

/// The replica round's operation.
pub fn round_operation(sandbox_id: &str, tenancy: u64, round: u64) -> agentrun_identity::Uuid {
    let op = OperationId::replica_round(SandboxId::parse(sandbox_id).unwrap(), tenancy, round);
    op.uuid()
}

pub fn archive_artifact(artifact_id: &str, pause: agentrun_identity::Uuid, seed: &str) -> Value {
    let (manifest, manifest_digest) = manifest(artifact_id, "snapshot", seed);
    let objects = [digest(seed), digest(&format!("object-{seed}"))];
    json!({
        "artifact_id": artifact_id,
        "pause_operation_id": pause.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024,
        "durable_locations": [location("o1", &format!("root-{seed}"))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": copies(&objects),
        "object_digests": objects,
        "object_count": 2
    })
}

/// An archive commit body.
pub struct Commit {
    pub sandbox_id: String,
    pub tenancy: u64,
    pub pause: agentrun_identity::Uuid,
    pub attempt: agentrun_identity::Uuid,
    pub operation: Option<agentrun_identity::Uuid>,
    pub commit_not_after: i64,
}

impl Commit {
    pub fn new(sandbox_id: &str, tenancy: u64, n: u128) -> Self {
        Commit {
            sandbox_id: sandbox_id.to_owned(),
            tenancy,
            pause: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(0xfeed_0000 + n)),
            attempt: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
                0x0190_0000_0000_7000_8000_0000_0001_0000 + n,
            )),
            operation: None,
            commit_not_after: START_MS + 1_800_000,
        }
    }

    pub fn artifact_id(&self) -> String {
        checkpoint_id(&self.sandbox_id, self.tenancy, self.pause)
    }

    pub fn request(&self) -> Value {
        json!({
            "sandbox_id": self.sandbox_id,
            "operation_id": self.operation.map(|o| o.to_string()),
            "tenancy": self.tenancy.to_string(),
            "archive_attempt_id": self.attempt.to_string(),
            "commit_not_after": self.commit_not_after,
            "artifact": archive_artifact(&self.artifact_id(), self.pause, &format!("{}-{}", self.sandbox_id, self.tenancy)),
            "resume_mode": "memory_restore",
            "restore_spec": restore_spec(),
            "expires_at": START_MS + 86_400_000
        })
    }

    pub fn body(&self, caller: &NodeInstanceKey) -> Value {
        json!({"caller": node_json(caller), "commit": self.request()})
    }

    pub fn abandon(&self, caller: &NodeInstanceKey) -> Value {
        json!({
            "caller": node_json(caller),
            "abandon": {
                "sandbox_id": self.sandbox_id,
                "artifact_id": self.artifact_id(),
                "tenancy": self.tenancy.to_string(),
                "archive_attempt_id": self.attempt.to_string(),
                "commit_not_after": self.commit_not_after
            }
        })
    }
}

pub fn tenant_policy(tenant: &str, sharing: &str) -> Value {
    json!({
        "tenant_id": tenant,
        "auth_epoch": 1,
        "revoked": false,
        "quota_mode": "approx",
        "quota_limit": 100,
        "quota_margin": 10,
        "redis_degrade": "fail_closed",
        "local_bucket_capacity": 10,
        "local_refill_per_second": 1.5,
        "archive_target": "object_storage",
        "archive_after_secs": 600,
        "artifact_sharing": sharing,
        "fork_max": 4,
        "sandbox_vcpus_max": 8,
        "sandbox_mem_mib_max": 16384,
        "default_class": "best_effort",
        "max_class": "latency_sensitive",
        "remote_memory": ["device"],
        "rootfs": ["served"],
        "virt": "any",
        "updated_at": 0
    })
}

/// Registers a tenant by name; answers its ID.
pub async fn tenant(h: &Harness, name: &str) -> String {
    let reply = h
        .post("/internal/v1/tenants", API, json!({"name": name}))
        .await;
    assert!(
        reply.status == StatusCode::CREATED || reply.status == StatusCode::OK,
        "{:#}",
        reply.body
    );
    reply.body["tenant_id"].as_str().unwrap().to_owned()
}

/// Registers a node incarnation with its tag.
pub async fn register(h: &Harness, node: &NodeInstanceKey, tag: &str) {
    h.post("/internal/v1/registry/nodes", API, node_record(node, tag))
        .await
        .expect(200);
}

/// A uuid for an operation.
pub fn op(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
        0x0000_0000_0000_8000_8000_0000_0000_0000 + n,
    ))
}

/// The toolkit of the build `n`, whose operation the coordinator `w1` holds at its first fence.
pub async fn toolkit_build(h: &Harness, n: u128) -> String {
    let path = "/internal/v1/operations";
    let create = operation_of("toolkit_build", op(n), TENANT, &format!("kit-{n}"), "kit");
    h.post(path, API, create).await.expect(201);
    let lease = json!({"holder": "w1", "ttl_secs": 60});
    h.post(&format!("{path}/{}/lease", op(n)), ADMIN, lease)
        .await
        .expect(200);
    staged_id(op(n), TENANT, ArtifactPurpose::Toolkit)
}

/// What the coordinator `w1` settles the build `n` with: the image `digest`, stored as `copy`.
pub fn toolkit_ready(n: u128, digest: &str, copy: &str) -> Value {
    json!({
        "operation_id": op(n).to_string(), "holder": "w1", "lease_fence": 1, "digest": digest,
        "size_bytes": 4096, "origin_id": "o1", "origin": format!("objects/{digest}.{copy}")
    })
}

/// A fork with everything one is carried out by.
pub fn create_operation(
    id: agentrun_identity::Uuid,
    tenant: &str,
    key: &str,
    digest_seed: &str,
) -> Value {
    operation_of("fork", id, tenant, key, digest_seed)
}

/// The artifact the operation `id` stages.
pub fn staged_id(id: agentrun_identity::Uuid, tenant: &str, purpose: ArtifactPurpose) -> String {
    let tenant = TenantId::parse(tenant).unwrap();
    ArtifactId::of_operation(false, tenant, OperationId::from_uuid(id), purpose).to_string()
}

/// An operation of `kind` (a pause, a fork, a migration or a toolkit build) with everything one is
/// carried out by.
pub fn operation_of(
    kind: &str,
    id: agentrun_identity::Uuid,
    tenant: &str,
    key: &str,
    digest_seed: &str,
) -> Value {
    let sandbox = format!("ar1-{tenant}-{:025}-tagaaaaa", id.as_bytes()[15]);
    let node = node_json(&node("node-a", 1));
    let plan = |fork: Value, source: &Value, target: &Value| {
        json!({
            "source_node": source, "target_node": target, "fork_source_request": fork,
            "accepted_at": START_MS
        })
    };
    let stage = |artifact: &str, kind: &str| {
        json!({
            "artifact_id": artifact, "tenant_id": tenant, "created_by": tenant, "kind": kind,
            "parent_id": null, "operation_id": id.to_string()
        })
    };
    let (sandbox_id, completion, plan, stage) = match kind {
        "pause" => (
            json!(sandbox),
            "archive_committed",
            Value::Null,
            Value::Null,
        ),
        "migrate" => (
            json!(sandbox),
            "migration_settled",
            plan(Value::Null, &node, &Value::Null),
            Value::Null,
        ),
        "fork" => {
            let artifact = staged_id(id, tenant, ArtifactPurpose::ForkSource);
            let request = json!({
                "mutation": {
                    "request_id": id.to_string(), "operation_id": id.to_string(),
                    "operation_digest": digest(digest_seed), "tenant_id": tenant
                },
                "artifact_id": artifact, "fan_out": 0, "child_plan_digest": digest("children")
            });
            (
                json!(sandbox),
                "children_terminal",
                plan(request, &node, &Value::Null),
                stage(&artifact, "snapshot"),
            )
        }
        "toolkit_build" => {
            let toolkit = staged_id(id, tenant, ArtifactPurpose::Toolkit);
            let mut plan = plan(Value::Null, &Value::Null, &node);
            plan["toolkit_build"] = json!({
                "request": {
                    "operation_id": id.to_string(), "toolkit": toolkit, "tenant_id": tenant,
                    "source": {"url": "https://tools.example.com/kit.tar"},
                    "format": "tar", "extract": true, "owner": {"uid": 0, "gid": 0},
                    "max_image_bytes": 20 << 20, "deadline_ms": START_MS + 300_000,
                    "allowed_hosts": ["tools.example.com"]
                },
                "sealed_source": {"key_id": "0123456789abcdef", "sealed": "A".repeat(64)}
            });
            let mut stage = stage(&toolkit, "toolkit");
            stage["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
            (Value::Null, "artifact_ready", plan, stage)
        }
        other => panic!("no operation of kind {other} here"),
    };
    json!({
        "operation_id": id.to_string(),
        "tenant_id": tenant,
        "idempotency_key": key,
        "request_digest": digest(digest_seed),
        "sandbox_id": sandbox_id,
        "kind": kind,
        "requested_completion": completion,
        "coordinator_plan": plan,
        "artifact_stage": stage,
        "children": [],
        "deadline": START_MS + 60_000
    })
}

pub fn handoff_body(
    commit: &Commit,
    caller: &NodeInstanceKey,
    target: &NodeInstanceKey,
    migration: agentrun_identity::Uuid,
) -> Value {
    // The peers hold the checkpoint, and no origin does.
    let mut held = commit.request();
    held["artifact"]["durable_locations"] = json!([]);
    held["artifact"]["object_digests"] = json!([]);
    held["artifact"]["copies"] = json!([]);
    json!({
        "caller": node_json(caller),
        "request": {
            "commit": held,
            "handoff": {
                "migration_id": migration.to_string(),
                "target": node_json(target),
                "restore_operation_id": op(50).to_string(),
                "mode": {"kind": "paused"},
                "restore_lease_secs": 120,
                "retry_attempts": 3,
                "retry_window_secs": 600,
                "restore_plan": {
                    "operation_digest": digest("plan"),
                    "remote_memory": ["device"],
                    "rootfs": ["served"],
                    "network_authority": {"mandatory_epoch": 0},
                    "archive_target": "object_storage"
                }
            },
            "peers": {"root": digest("root"), "holders": [node_json(caller), node_json(target)]},
            "source_ms": 40
        }
    })
}

/// A migration of `sandbox_id` that accepted `target`.
pub fn create_migration(
    id: agentrun_identity::Uuid,
    sandbox_id: &str,
    target: &NodeInstanceKey,
) -> Value {
    let mut create = operation_of("migrate", id, TENANT, &format!("migration-{id}"), "m");
    create["sandbox_id"] = json!(sandbox_id);
    create["coordinator_plan"]["target_node"] = node_json(target);
    create
}

pub fn policy_document(cidr: &str) -> Value {
    json!({"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr], "ports": [{"first": 443, "last": 443}]}]}, "deny": []})
}

/// The tools release that is active from the start.
pub const TOOLS: &str = "tools-1";

/// A Linux image of a tools release, its content named after `seed`.
pub fn tools_image(architecture: &str, flavor: &str, seed: &str) -> Value {
    let mut image = json!({
        "system": "linux", "architecture": architecture, "flavor": flavor, "digest": digest(seed),
        "size_bytes": 1024, "format": "tools-erofs", "agent_wire": "1.0"
    });
    if flavor == "envd" {
        image["envd_version"] = json!("0.4.0");
        image["envd_commit"] = json!("4".repeat(40));
    }
    image
}

/// A registration of `owner`/`name` whose one image is a manifest and a layer named after `id`.
pub fn registration(owner: &str, name: &str, id: &str, origin: &str) -> Value {
    let root = digest(&format!("chain-{id}"));
    let objects = [root.clone(), digest(&format!("layer-{id}"))];
    json!({
        "runtime": {"platform": {"os": "linux", "architecture": "x86_64"}, "boot": {"kind": "linux_kernel"}},
        "artifact_id": id,
        "owner": owner,
        "name": name,
        "created_by": "operator",
        "backend": "simulated",
        "manifest_digest": digest(&format!("m-{id}")),
        "origin": origin,
        "durable_location": format!("origin://{origin}/objects/{root}.{}", copy(&root)),
        "copies": copies(&objects),
        "object_digests": objects,
        "virtual_size": 1024
    })
}

/// A template artifact of `owner`.
pub fn template_artifact(owner: &str, n: u128) -> String {
    format!(
        "art1-{owner}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0000 + n
        ))
    )
}

/// A stage request of an artifact of `kind`.
pub fn stage(artifact_id: &str, operation: agentrun_identity::Uuid, kind: &str) -> Value {
    json!({
        "artifact_id": artifact_id,
        "tenant_id": TENANT,
        "created_by": "api",
        "kind": kind,
        "parent_id": null,
        "operation_id": operation.to_string()
    })
}

/// A seal request of a checkpoint `origin` stored.
pub fn seal(operation: agentrun_identity::Uuid, origin: &NodeInstanceKey) -> Value {
    json!({
        "operation_id": operation.to_string(),
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "origin": node_json(origin)
    })
}

/// A ready request that names two objects after `seed`.
pub fn ready(id: &str, operation: agentrun_identity::Uuid, seed: &str) -> Value {
    let (manifest, manifest_digest) = manifest(id, "snapshot", seed);
    let objects = [digest(seed), digest(&format!("obj-{seed}"))];
    json!({
        "operation_id": operation.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "durable_locations": [location("o1", &format!("root-{seed}"))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": copies(&objects),
        "object_digests": objects,
        "object_count": 2,
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024
    })
}

/// A ready startup checkpoint of `owner`, staged under operation `n`.
pub async fn ready_startup(h: &Harness, owner: &str, n: u128) -> String {
    let a = node("node-a", 1);
    let startup = format!(
        "art1-{owner}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0f00 + n
        ))
    );
    let mut staged = stage(&startup, op(n), "snapshot");
    staged["tenant_id"] = json!(owner);
    h.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:seal"),
        ADMIN,
        seal(op(n), &a),
    )
    .await
    .expect(200);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:ready"),
        ADMIN,
        ready(&startup, op(n), &format!("startup-{n}")),
    )
    .await
    .expect(200);
    startup
}

/// A request that records `startup` as the checkpoint of `template`'s version.
pub fn startup_record(owner: &str, template: &str, startup: &str) -> Value {
    json!({
        "owner": owner,
        "template": template,
        "startup": {
            "artifact_id": startup,
            "vcpus": 1,
            "mem_mib": 512,
            "network": {"egress_mode": "native", "adapter_profile_version": 1},
            "class": {"restore_format": {"family": "firecracker", "revision": 1}, "cpu_template": "t1"},
            "built_at": START_MS,
            "producer": "start"
        }
    })
}

/// The checkpoint a publication of `owner` staged, sealed and made ready.
pub async fn made_by_a_publication(h: &Harness, owner: &str, n: u128) -> String {
    let create = operation_of("fork", op(n), owner, &format!("publish-{n}"), "a");
    let mut create: OperationCreateRequest = boundary::from_value(create).unwrap();
    create.kind = OperationKind::TemplatePublish;
    create.requested_completion = RequestedCompletion::TemplateRegistered;
    let plan = create.coordinator_plan.as_mut().unwrap();
    let id = create.artifact_stage.as_ref().unwrap().artifact_id.clone();
    let mut publish = TemplatePublishPlan::default();
    publish.request.mutation = plan.fork_source_request.take().unwrap().mutation;
    publish.request.sandbox_id = create.sandbox_id.clone().unwrap();
    publish.artifact_id = version_of(owner, n);
    publish.request.source.artifact_id = template_artifact(owner, 1);
    publish.startup = Some(PublishedStartupPlan {
        snapshot_artifact_id: id.clone(),
        ..PublishedStartupPlan::default()
    });
    publish.request.startup = Some(NodePublishStartup {
        snapshot_artifact_id: id.clone(),
        version_artifact_id: version_of(owner, n),
        ..NodePublishStartup::default()
    });
    plan.template_publish = Some(publish);
    h.write(|tx| operations::create(tx, &create, &Limits::default()))
        .unwrap();
    finish_checkpoint(h, &id, n).await;
    id
}

/// The version that publication `n` of `owner` is to register.
pub fn version_of(owner: &str, n: u128) -> String {
    template_artifact(owner, 1_000 + n)
}

/// The checkpoint a startup build of the version `template` staged, sealed and made ready.
pub async fn made_by_a_build(h: &Harness, owner: &str, template: &str, n: u128) -> String {
    let create = operation_of("fork", op(n), owner, &format!("build-{n}"), "a");
    let mut create: OperationCreateRequest = boundary::from_value(create).unwrap();
    create.kind = OperationKind::TemplatePrepare;
    create.requested_completion = RequestedCompletion::ArtifactReady;
    create.sandbox_id = None;
    let id = create.artifact_stage.as_ref().unwrap().artifact_id.clone();
    let plan = create.coordinator_plan.as_mut().unwrap();
    plan.target_node = plan.source_node.take();
    let mut request = NodeTemplatePrepareRequest {
        mutation: plan.fork_source_request.take().unwrap().mutation,
        artifact_id: id.clone(),
        ..NodeTemplatePrepareRequest::default()
    };
    let mut boot = NodeBootRegistered::default();
    boot.registered.artifact_id = template.to_owned();
    request.workload.start = NodeStart::NodeBootRegistered(boot);
    plan.template_prepare_request = Some(request);
    h.write(|tx| operations::create(tx, &create, &Limits::default()))
        .unwrap();
    finish_checkpoint(h, &id, n).await;
    id
}

async fn finish_checkpoint(h: &Harness, id: &str, n: u128) {
    for (verb, body) in [
        ("seal", seal(op(n), &node("node-a", 1))),
        ("ready", ready(id, op(n), &format!("publish-{n}"))),
    ] {
        h.post(&format!("/internal/v1/artifacts/{id}:{verb}"), ADMIN, body)
            .await
            .expect(200);
    }
}

/// The rows, by table, and the statements a body read through a transaction.
#[derive(Debug, Default)]
pub struct Reads {
    pub rows: std::collections::HashMap<&'static str, u64>,
    pub statements: u64,
}

/// Runs `body` in a read call and answers what it read with what it came to.
pub fn counted<T: Send>(
    h: &Harness,
    body: impl Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T> + Sync,
) -> (T, Reads) {
    h.read(|tx| {
        let mut counting = Counting {
            tx,
            rows: Default::default(),
        };
        let out = body(&mut counting)?;
        let reads = Reads {
            rows: counting.rows,
            statements: counting.tx.statements(),
        };
        Ok((out, reads))
    })
    .unwrap()
}

/// A transaction that counts the rows its reads answer.
struct Counting<'a> {
    tx: &'a mut dyn Tx,
    rows: std::collections::HashMap<&'static str, u64>,
}

type Answer<T> = agentrun_cp_store::error::Result<T>;

impl Tx for Counting<'_> {
    fn access(&self) -> Access {
        self.tx.access()
    }

    fn statements(&self) -> u64 {
        self.tx.statements()
    }

    fn now_ms(&mut self) -> Answer<i64> {
        self.tx.now_ms()
    }

    fn stamp(&mut self) -> Answer<i64> {
        self.tx.stamp()
    }

    fn horizon(&mut self) -> Answer<Horizon> {
        self.tx.horizon()
    }

    fn new_epoch(&mut self) -> Answer<String> {
        self.tx.new_epoch()
    }

    fn each(&mut self, table: Table, visit: &mut dyn FnMut(&Row) -> Answer<()>) -> Answer<()> {
        self.tx.each(table, visit)
    }

    fn load(&mut self, table: Table, rows: &[Row]) -> Answer<()> {
        self.tx.load(table, rows)
    }

    fn get(&mut self, table: Table, key: &[Cell], lock: Lock) -> Answer<Option<Row>> {
        let row = self.tx.get(table, key, lock)?;
        *self.rows.entry(table.def().name).or_default() += u64::from(row.is_some());
        Ok(row)
    }

    fn select(&mut self, select: &Select) -> Answer<Vec<Row>> {
        let rows = self.tx.select(select)?;
        *self.rows.entry(select.table.def().name).or_default() += rows.len() as u64;
        Ok(rows)
    }

    fn pluck(&mut self, select: &Select, column: &'static str) -> Answer<Vec<Cell>> {
        self.tx.pluck(select, column)
    }

    fn distinct(&mut self, table: Table, column: &'static str, of: &[Cond]) -> Answer<Vec<Cell>> {
        self.tx.distinct(table, column, of)
    }

    fn distinct_by_steps(
        &mut self,
        table: Table,
        column: &'static str,
        of: &[Cond],
    ) -> Answer<Vec<Cell>> {
        self.tx.distinct_by_steps(table, column, of)
    }

    fn held_without(
        &mut self,
        table: Table,
        column: &'static str,
        values: &[Cell],
        but: &[Vec<Cond>],
    ) -> Answer<Vec<Cell>> {
        self.tx.held_without(table, column, values, but)
    }

    fn count(&mut self, table: Table, of: &[Cond]) -> Answer<i64> {
        self.tx.count(table, of)
    }

    fn count_by(
        &mut self,
        table: Table,
        column: &'static str,
        of: &[Cond],
    ) -> Answer<Vec<(Cell, i64)>> {
        self.tx.count_by(table, column, of)
    }

    fn max(&mut self, table: Table, column: &'static str, of: &[Cond]) -> Answer<Option<i64>> {
        self.tx.max(table, column, of)
    }

    fn insert(&mut self, row: &Row) -> Answer<()> {
        self.tx.insert(row)
    }

    fn insert_new(&mut self, row: &Row) -> Answer<bool> {
        self.tx.insert_new(row)
    }

    fn insert_all(&mut self, table: Table, rows: &[Row]) -> Answer<u64> {
        self.tx.insert_all(table, rows)
    }

    fn replace_all(&mut self, table: Table, rows: &[Row]) -> Answer<()> {
        self.tx.replace_all(table, rows)
    }

    fn update(&mut self, row: &Row) -> Answer<bool> {
        self.tx.update(row)
    }

    fn update_where(
        &mut self,
        table: Table,
        of: &[Cond],
        sets: &[(&'static str, Cell)],
    ) -> Answer<u64> {
        self.tx.update_where(table, of, sets)
    }

    fn raise(
        &mut self,
        table: Table,
        key: &'static str,
        column: &'static str,
        to: &[(Cell, i64)],
    ) -> Answer<u64> {
        self.tx.raise(table, key, column, to)
    }

    fn delete(&mut self, table: Table, key: &[Cell]) -> Answer<bool> {
        self.tx.delete(table, key)
    }

    fn delete_where(&mut self, table: Table, of: &[Cond]) -> Answer<u64> {
        self.tx.delete_where(table, of)
    }

    fn add(
        &mut self,
        table: Table,
        key: &[Cell],
        column: &'static str,
        delta: i64,
    ) -> Answer<Option<i64>> {
        self.tx.add(table, key, column, delta)
    }

    fn add_where(
        &mut self,
        table: Table,
        of: &[Cond],
        column: &'static str,
        delta: i64,
    ) -> Answer<u64> {
        self.tx.add_where(table, of, column, delta)
    }
}

/// Registers [`TENANT`] by its ID, with a policy that lets it have this much of durable disk
/// versions.
pub fn allow_versions(h: &Harness, gib: u64, versions: u64) {
    let mut policy = tenant_policy(TENANT, "none");
    policy["durable_disk_version_gib_max"] = json!(gib);
    policy["durable_disk_version_max"] = json!(versions);
    h.write(|tx| {
        let tenant = vec![
            Cell::text(TENANT),
            Cell::text("the-tenant"),
            Cell::Int(0),
            Cell::Int(0),
        ];
        tx.insert_new(&Row::new(Table::Tenants, tenant)?)?;
        let policy = vec![Cell::text(TENANT), Cell::text(policy.to_string())];
        let row = Row::new(Table::TenantPolicies, policy)?;
        if !tx.update(&row)? {
            tx.insert(&row)?;
        }
        Ok(())
    })
    .unwrap();
}
