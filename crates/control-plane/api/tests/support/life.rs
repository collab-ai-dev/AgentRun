//! What the tests of a sandbox's life share: the calls a replica makes are noted, and one of them
//! can lose its answer or stop the replica that made it.
//!
//! A protocol's crash table is tested by its calls: for each call of a run without a fault, the
//! same run loses that call's answer, and another one stops right after it. Whoever comes next
//! must end the sandbox in a state that the table allows.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_cp_api::clock::{Clock, SystemClock};
use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::placement::Placer;
use agentrun_cp_api::server::{ApiServer, Parts};
use agentrun_cp_api::transport::{BoxFuture, NoAnswer, PeerReply, PeerRequest, PeerTransport};
use agentrun_identity::{ArtifactId, ContentDigest, OperationId, SandboxId};
use agentrun_internal_api::models as internal;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tower::ServiceExt;

use super::{Cell, FakeNode, REGISTRY, STORE_TOKEN, config_text, store_admin};

/// What the call `METHOD path` asks for: a verb, the kind of thing it names, or its last word.
pub fn what(path: &str) -> &str {
    let path = path.split('?').next().unwrap_or(path);
    let last = path.rsplit('/').next().unwrap_or_default();
    match last.rsplit_once(':') {
        Some((_, verb)) => verb,
        None if last.starts_with("ar1-") || last.len() == 32 || last.starts_with("art1-") => {
            path.split('/').nth(3).unwrap()
        }
        None => last,
    }
}

/// The calls of the cell's peers, each as `peer METHOD what`.
#[derive(Clone, Default)]
pub struct Calls(Arc<Mutex<Vec<String>>>);

/// What a peer answers instead of its own answer.
type Instead = Arc<dyn Fn(&str) -> Option<Response> + Send + Sync>;

impl Calls {
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock())
    }

    /// Serves `origin` with `router`, noting its calls; `instead` may answer one.
    pub fn watch(
        &self,
        cell: &Cell,
        origin: &str,
        router: Router,
        instead: impl Fn(&str) -> Option<Response> + Send + Sync + 'static,
    ) {
        let name = origin.trim_start_matches("http://").to_owned();
        let (calls, instead) = (self.clone(), Arc::new(instead) as Instead);
        let layer = axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let (calls, instead, name) = (calls.clone(), Arc::clone(&instead), name.clone());
                async move {
                    let call =
                        format!("{name} {} {}", request.method(), what(request.uri().path()));
                    calls.0.lock().push(call.clone());
                    match instead(&call) {
                        Some(answer) => answer,
                        None => next.run(request).await,
                    }
                }
            },
        );
        cell.transport.serve(origin, router.layer(layer));
    }
}

/// An error body of a node, with its retryability.
pub fn refusing(status: StatusCode, code: &str, retryable: bool) -> Response {
    let body = json!({
        "code": code, "message": format!("the node refuses: {code}"), "retryable": retryable,
        "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    });
    (status, axum::Json(body)).into_response()
}

/// What happens to one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The peer is not reached.
    Unreached,
    /// The peer does what it was asked, and its answer is lost.
    AnswerLost,
    /// The peer does what it was asked, and the replica stops before it hears of it.
    Stopped,
}

/// A replica's way to its peers, which counts the calls about sandboxes and lets one go wrong.
#[derive(Clone)]
pub struct Faulty {
    inner: agentrun_cp_api::transport::RouterTransport,
    fault: Arc<Mutex<Option<(usize, Fault)>>>,
    made: Arc<Mutex<Vec<String>>>,
    /// How long the peer had for each of them.
    pub patience: Arc<Mutex<Vec<(String, Duration)>>>,
    stopped: Arc<tokio::sync::Notify>,
    stops: Arc<AtomicUsize>,
}

impl std::fmt::Debug for Faulty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Faulty")
    }
}

impl Faulty {
    pub fn new(cell: &Cell) -> Self {
        Faulty {
            inner: cell.transport.clone(),
            fault: Arc::default(),
            made: Arc::default(),
            patience: Arc::default(),
            stopped: Arc::default(),
            stops: Arc::default(),
        }
    }

    /// Forgets the calls made, and lets the next one of index `at` go wrong.
    pub fn arm(&self, at: usize, fault: Fault) {
        self.made.lock().clear();
        *self.fault.lock() = Some((at, fault));
    }

    /// The calls made since the last one was armed or taken.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.made.lock())
    }

    /// Runs `driver` until it ends, or until the replica that runs it stops.
    pub async fn drive<T>(&self, driver: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            () = self.stopped.notified() => None,
            done = driver => Some(done),
        }
    }
}

impl PeerTransport for Faulty {
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: PeerRequest,
    ) -> BoxFuture<'a, Result<PeerReply, NoAnswer>> {
        Box::pin(async move {
            // A replica that stopped makes no call.
            if self.stops.load(Ordering::SeqCst) > 0 {
                std::future::pending::<()>().await;
            }
            let path = request.path().to_string();
            // What the replica does for itself is no step of a protocol.
            if path.starts_with("/internal/v1/nodes") || path.starts_with("/internal/v1/tenants") {
                return self.inner.send(origin, request).await;
            }
            let peer = origin.trim_start_matches("http://");
            let call = format!("{peer} {} {}", request.method, what(&path));
            let patience = (call.clone(), request.deadline);
            self.patience.lock().push(patience);
            let index = {
                let mut made = self.made.lock();
                made.push(call);
                made.len() - 1
            };
            let fault = *self.fault.lock();
            if fault == Some((index, Fault::Unreached)) {
                return Err(NoAnswer::NeverSent("the peer is away".to_owned()));
            }
            let reply = self.inner.send(origin, request).await;
            match fault {
                Some((at, Fault::AnswerLost)) if at == index => {
                    Err(NoAnswer::Lost("the answer was lost".to_owned()))
                }
                Some((at, Fault::Stopped)) if at == index => {
                    self.stops.fetch_add(1, Ordering::SeqCst);
                    self.stopped.notify_one();
                    std::future::pending().await
                }
                _ => reply,
            }
        })
    }
}

/// The system's clock, this many milliseconds ahead.
#[derive(Debug)]
pub struct Ahead(pub SystemClock, pub u64);

impl Clock for Ahead {
    fn monotonic_ns(&self) -> u64 {
        self.0.monotonic_ns()
    }

    fn unix_ms(&self) -> u64 {
        self.0.unix_ms() + self.1
    }
}

impl Cell {
    /// Another replica of the cell, which reaches its peers through `transport`.
    pub async fn replica(&self, transport: &Faulty, extra_tenant: &str) -> Arc<ApiServer> {
        let text = config_text(self.dir.path(), extra_tenant);
        self.replica_of(transport, &text).await
    }

    /// Another replica, of the configuration `text`.
    pub async fn replica_of(&self, transport: &Faulty, text: &str) -> Arc<ApiServer> {
        self.replica_at(transport, text, Arc::new(SystemClock::new()))
            .await
    }

    /// Another replica, of the configuration `text`, whose clock is `clock`.
    pub async fn replica_at(
        &self,
        transport: &Faulty,
        text: &str,
        clock: Arc<dyn Clock>,
    ) -> Arc<ApiServer> {
        let config = ServerConfig::parse(text).unwrap();
        let placer = Arc::clone(&self.placer);
        let parts = Parts {
            transport: Arc::new(transport.clone()),
            clock,
            registry: &REGISTRY,
            secrets: Arc::new(self.secrets.clone()),
            derived: AnyBackend::Memory(self.derived.clone()),
            facts: None,
            nodes: Arc::default(),
            placer: Box::new(move |_, _, _| Ok(placer as Arc<dyn Placer>)),
        };
        ApiServer::boot(config, parts).await.unwrap()
    }

    /// A call to the store as the API server makes it.
    pub async fn store_call(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {STORE_TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(serde_json::to_vec(&body).unwrap())
            })
            .unwrap();
        let response = self.store.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// The anchor the store holds; null for none.
    pub async fn anchor(&self, id: &SandboxId) -> Value {
        let path = format!("/internal/v1/anchors/{id}");
        let (status, anchor) = self.store_call(Method::GET, &path, Value::Null).await;
        if status == StatusCode::NOT_FOUND {
            Value::Null
        } else {
            anchor
        }
    }

    /// The operations the store holds of the pauses of `id` under each of `keys`.
    pub async fn pause_operations(&self, id: &SandboxId, keys: &[&str]) -> Vec<Value> {
        let mut held = Vec::new();
        for key in keys {
            let operation = OperationId::mutation(id.tenant(), &id.to_string(), key).uuid();
            let path = format!("/internal/v1/operations/{operation}");
            let (status, view) = self.store_call(Method::GET, &path, Value::Null).await;
            if status.is_success() {
                held.push(view);
            }
        }
        held
    }

    /// Writes `command` over the anchor of `id`, as an API server does.
    pub async fn command(&self, id: &SandboxId, command: Value) -> Value {
        let path = format!("/internal/v1/anchors/{id}");
        let (status, answer) = self.store_call(Method::PUT, &path, command).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        answer["anchor"].clone()
    }

    /// Assigns the restore of the archived `id` to `target` under `operation`: its anchor is
    /// `Active` and pending. Answers the anchor.
    pub async fn assign(&self, id: &SandboxId, target: &FakeNode, operation: OperationId) -> Value {
        let anchor = self.anchor(id).await;
        let command = json!({
            "command": "resume", "expect_artifact_id": anchor["artifact_id"],
            "expect_tenancy": anchor["tenancy"],
            "target": {"node_id": target.node_id, "instance_uid": target.instance},
            "operation_id": operation.uuid(), "lease_until": now_ms() + 900_000
        });
        self.command(id, command).await
    }

    /// The host of node `index` is gone: the store has retired its incarnation, and the replica
    /// has heard of it.
    pub async fn host_gone(&self, index: usize) {
        let node = &self.nodes[index];
        self.transport.remove(&node.origin);
        let (id, instance) = (&node.node_id, node.instance);
        let path = format!("/internal/v1/registry/nodes/{id}/incarnations/{instance}?confirm=true");
        store_admin(&self.store, Method::DELETE, &path, Value::Null).await;
        let registry = self.server.state().service.owner().registry();
        registry.refresh().await.unwrap();
    }

    /// Confirms the pending restore of `id`.
    pub async fn confirm(&self, id: &SandboxId) -> Value {
        let anchor = self.anchor(id).await;
        let command = json!({
            "command": "confirm", "owner": anchor["owner"], "tenancy": anchor["tenancy"],
            "operation_id": anchor["pending"]["operation_id"]
        });
        self.command(id, command).await
    }

    /// Commits the archive of `id`, which `node` holds paused, as its node does: the anchor is
    /// `Archived`, `operation` is completed, and the node's row moved away.
    pub async fn archive(
        &self,
        node: &FakeNode,
        id: &SandboxId,
        operation: Option<OperationId>,
    ) -> Value {
        let record = node.records.lock()[&id.to_string()].clone();
        let commit = archive_commit(node, &record, id, operation);
        let (status, answer) = self
            .store_call(Method::POST, "/internal/v1/archives/commits", commit)
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(answer["outcome"], "committed", "{answer}");
        node.moved_away(id);
        self.anchor(id).await
    }
}

impl FakeNode {
    /// The run that a restore of `anchor`'s attempt left on this node.
    pub fn restored(&self, id: &SandboxId, anchor: &Value) {
        let mut record = self.record(id);
        record.tenancy = anchor["tenancy"].as_str().unwrap().to_owned();
        self.hold(record);
    }

    /// Whether the node runs `id`, or will. A row whose archive's commit awaits its answer does
    /// not: the store's answer ends it, whichever that is.
    pub fn runs(&self, id: &SandboxId) -> bool {
        use internal::NodeSandboxLifecycle::{Archiving, TerminalLocal};
        let row = self.records.lock().get(&id.to_string()).cloned();
        row.is_some_and(|row| !matches!(row.state, TerminalLocal | Archiving))
            || self.restores.restoring(&id.to_string())
    }

    /// The row of a run that left the node: it did not end here.
    pub fn moved_away(&self, id: &SandboxId) {
        if let Some(record) = self.records.lock().get_mut(&id.to_string()) {
            record.state = internal::NodeSandboxLifecycle::TerminalLocal;
            record.ended_here = Some(false);
        }
    }
}

/// What a sandbox needs to be restored, from its node's record.
pub fn restore_spec(record: &internal::NodeSandboxRecord) -> Value {
    let record = serde_json::to_value(record).unwrap();
    let mut spec = json!({"created_at": 1});
    for field in [
        "template_ref",
        "tools_image",
        "backend",
        "cpu_template",
        "resources",
        "class",
        "limits",
        "labels",
        "effective_lifecycle",
        "effective_network",
    ] {
        spec[field] = record[field].clone();
    }
    spec
}

fn digest(seed: &str) -> String {
    ContentDigest::of_bytes(seed.as_bytes()).to_string()
}

/// The time as the wire has it.
pub fn now_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    i64::try_from(since.unwrap().as_millis()).unwrap()
}

/// The commit of an archive of `id` that `node` sends.
pub fn archive_commit(
    node: &FakeNode,
    record: &internal::NodeSandboxRecord,
    id: &SandboxId,
    operation: Option<OperationId>,
) -> Value {
    let tenancy: u64 = record.tenancy.parse().unwrap();
    let pause = operation.unwrap_or_else(OperationId::new_create);
    let artifact = ArtifactId::archive(*id, tenancy, pause).to_string();
    let seed = format!("{id}-{tenancy}");
    let manifest = json!({
        "version": 1, "artifact_id": artifact, "kind": "snapshot",
        "tenant_id": id.tenant().to_string(), "parent": null,
        "blobs": [{
            "name": "state", "digest": &digest(&seed)[7..], "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let model: internal::ArtifactManifest = serde_json::from_value(manifest.clone()).unwrap();
    let manifest_digest = agentrun_cp_store::logic::artifacts::manifest_digest(&model).unwrap();
    let objects = [digest(&seed), digest(&format!("object-{seed}"))];
    let root = digest(&format!("root-{seed}"));
    let now = now_ms();
    json!({
        "caller": {"node_id": node.node_id, "instance_uid": node.instance},
        "commit": {
            "sandbox_id": id, "operation_id": operation.map(|o| o.uuid()),
            "tenancy": record.tenancy, "archive_attempt_id": OperationId::new_create().uuid(),
            "commit_not_after": now + 1_800_000,
            "artifact": {
                "artifact_id": artifact, "pause_operation_id": pause.uuid(),
                "manifest": manifest, "manifest_digest": manifest_digest,
                "compatibility_fingerprint": "fp", "cpu_template": record.cpu_template,
                "restore_format": {"family": "simulated", "revision": 1},
                "agent_wire": "1.0", "memory_base": null, "boot_fingerprint": digest("boot"),
                "vcpus": record.resources.vcpus, "mem_mib": record.resources.mem_mib,
                "disk_mib": record.resources.disk_mib,
                "durable_locations": [format!("origin://o1/roots/{root}.{}", copy_of(&root))],
                "memory_chain": null, "rootfs_chain": null,
                "copies": objects.iter().map(|name| json!({
                    "name": name, "copy": copy_of(name), "new": true
                })).collect::<Vec<_>>(),
                "object_digests": objects, "object_count": 2
            },
            "resume_mode": "memory_restore", "restore_spec": restore_spec(record),
            "expires_at": now + 86_400_000
        }
    })
}

/// The copy the publication of the object `name` wrote.
fn copy_of(name: &str) -> String {
    let hex = &name[7..];
    format!("01900000{}7{}8{}", &hex[..4], &hex[4..7], &hex[7..22])
}
