//! The admin worker against the real control store: the store API's router over SQLite, served
//! in this process on a loopback socket, called with the admin worker role's token. The tenure,
//! the node snapshot, the tenant policy snapshot and every read the master round and the quota
//! reconcile make answer through the admin worker's own client, and so does every other call of
//! that client; another role's routes stay closed to it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::clock::{Clock, SystemClock};
use agentrun_cp_admin::http::{Call, HttpClient, Raw, decode};
use agentrun_cp_admin::reconcile::COORDINATED;
use agentrun_cp_admin::registry::RegistryFeed;
use agentrun_cp_admin::store::{HttpStore, PolicyRead, StoreApi};
use agentrun_cp_admin::tenure::{Claim, Tenure};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Database, SystemClock as StoreClock};
use agentrun_cp_store::http::{AppState, Tokens, router};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorPruneRequest, AnchorStateQuery, ArtifactManifest, NodeContact, NodeContactQuery,
    NodeContacts, NodeInstanceKey, NodeNotice, NodeNoticeBatch, NodeNoticeRequest,
    OperationLeaseRequest, QuotaMode, ReapLeaseClaim, StoreWarmFailureRecord, TenantRecord,
    ToolkitReadyRequest,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_metrics::Registry;
use http::Method;
use serde_json::{Value, json};

const API: &str = "api-server-token-0123456789";
const ADMIN: &str = "admin-worker-token-0123456789";
const COLLECTOR: &str = "collector-token-0123456789";
const SCRAPER: &str = "scraper-token-0123456789";

const TIMEOUT: Duration = Duration::from_secs(5);

static REGISTRY: Registry = Registry::new();

/// The store API over a SQLite file in `dir`, served on a loopback socket; answers its base URL.
async fn serve_store(dir: &std::path::Path) -> String {
    let db = SqliteDatabase::open(&dir.join("store.db"), Arc::new(StoreClock)).unwrap();
    let store = Store::new(Database::Sqlite(db), CallBounds::default());
    let tokens = Tokens::new(
        API.to_owned(),
        ADMIN.to_owned(),
        COLLECTOR.to_owned(),
        SCRAPER.to_owned(),
    )
    .unwrap();
    let app = router(AppState {
        store,
        tokens: Arc::new(tokens),
        registry: &REGISTRY,
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{address}")
}

/// One call with `token`; answers what arrived, or the refusal.
async fn send(
    client: &HttpClient,
    base: &str,
    token: &str,
    method: Method,
    path: &'static str,
    body: Option<Value>,
) -> CallResult<Raw> {
    client
        .call(Call {
            what: "a setup call",
            method,
            url: InternalPath::new(path).at(base),
            token: token.into(),
            body: body.map(|b| serde_json::to_vec(&b).unwrap().into()),
            headers: Vec::new(),
            timeout: TIMEOUT,
        })
        .await
}

fn node() -> NodeInstanceKey {
    NodeInstanceKey::new(
        "node-a".to_owned(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0001,
        )),
    )
}

fn node_record(node: &NodeInstanceKey) -> Value {
    json!({
        "instance": {"node_id": node.node_id, "instance_uid": node.instance_uid.to_string()},
        "node_tag": "nodeaaaa",
        "control_address": "https://node-a.cell:7001",
        "data_plane_address": "https://node-a.cell:7002",
        "fact_address": "https://node-a.cell:7003",
        "admitted": true,
        "beat_interval_secs": 5,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": ["cpu_millis"]},
        "capabilities": [],
        "allocatable": {"cpu_millis": 8000},
        "network": {
            "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
            "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
            "probe_generation": 1, "observed_at": 0, "valid_until": 0
        },
        "cpu": {
            "vendor": "test", "family": "6", "model": "1",
            "current_template": "t1", "qualified_templates": ["t1"]
        },
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    })
}

fn approximate_policy(tenant: &str) -> Value {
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
        "artifact_sharing": "grants",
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

/// A store with one registered node and one tenant whose quota is approximate, as the API
/// server leaves it; answers the base URL and the tenant's ID.
async fn cell(dir: &std::path::Path, client: &HttpClient) -> (String, String) {
    let base = serve_store(dir).await;
    let registered = send(
        client,
        &base,
        API,
        Method::POST,
        "/internal/v1/registry/nodes",
        Some(node_record(&node())),
    )
    .await
    .unwrap();
    assert_eq!(registered.status, 200, "{:?}", registered.body);
    let tenant = send(
        client,
        &base,
        API,
        Method::POST,
        "/internal/v1/tenants",
        Some(json!({"name": "acme"})),
    )
    .await
    .unwrap();
    let tenant: TenantRecord = decode("a tenant", &tenant).unwrap();
    let policy = send(
        client,
        &base,
        API,
        Method::POST,
        "/internal/v1/tenants/policies",
        Some(approximate_policy(&tenant.tenant_id)),
    )
    .await
    .unwrap();
    assert_eq!(policy.status, 200, "{:?}", policy.body);
    let images = json!({"images": [{
        "system": "linux", "architecture": "x86_64", "flavor": "plain", "digest": digest(0x70),
        "size_bytes": 1024, "format": "tools-erofs", "agent_wire": "1.0"
    }]});
    for (method, path, body) in [
        (
            Method::PUT,
            "/internal/v1/tools-releases/tools-1",
            Some(images),
        ),
        (
            Method::POST,
            "/internal/v1/tools-releases/tools-1:activate",
            None,
        ),
    ] {
        let answer = send(client, &base, ADMIN, method, path, body).await;
        let answer = answer.unwrap();
        assert!(matches!(answer.status, 200 | 201), "{:?}", answer.body);
    }
    (base, tenant.tenant_id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_admin_worker_reads_and_writes_the_store_under_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let client = HttpClient::new(None);
    let (base, tenant) = cell(dir.path(), &client).await;
    let store = HttpStore::new(
        client.clone(),
        &base,
        agentrun_secret_file::Token::parse(ADMIN).unwrap(),
        TIMEOUT,
    );
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());

    // The cell tenure: the first replica takes it, a second finds it held.
    let tenure = Tenure::new(
        "cell-a".to_owned(),
        "admin-a".to_owned(),
        Duration::from_secs(15),
        Arc::clone(&clock),
    );
    assert_eq!(tenure.claim(&store).await, Claim::Acquired { fence: 1 });
    assert_eq!(tenure.claim(&store).await, Claim::Renewed);
    let other = Tenure::new(
        "cell-a".to_owned(),
        "admin-b".to_owned(),
        Duration::from_secs(15),
        Arc::clone(&clock),
    );
    assert_eq!(other.claim(&store).await, Claim::Elsewhere);
    let held = tenure.current().unwrap();

    // The node feed: what the master round reaps from and watches.
    let feed = RegistryFeed::default();
    let registry = feed.refresh(&store).await.unwrap();
    assert_eq!(registry.records().count(), 1);
    assert!(registry.admitted(&node()));
    // Contact evidence is written under the tenure's fence.
    let observed_at = clock.now_ms();
    let contacts = |fence, instance| NodeContacts {
        cell_id: "cell-a".to_owned(),
        fence,
        contacts: vec![NodeContact {
            instance,
            observed_at,
        }],
    };
    let answer = store.record_contacts(&contacts(held.fence, node())).await;
    assert!(answer.unwrap().not_admitted.is_empty());
    let mut gone = node();
    gone.instance_uid = uuid(0x77);
    let of_gone = contacts(held.fence, gone.clone());
    let answer = store.record_contacts(&of_gone).await.unwrap();
    assert_eq!(answer.not_admitted, [gone.clone()]);
    let query = NodeContactQuery {
        instances: vec![node(), gone],
    };
    let known = store.last_contacts(&query).await.unwrap().contacts;
    assert_eq!(known.len(), 1);
    assert!(known[0].admitted);
    assert_eq!(known[0].last_contact_at, observed_at);
    // The feed tells nobody of a contact.
    let after = feed.refresh(&store).await.unwrap();
    assert!(Arc::ptr_eq(&registry, &after));

    // The tenant policy snapshot: what the quota reconcile filters approximate tenants by.
    let PolicyRead::Changed(policies) = store.policy_snapshot(None).await.unwrap() else {
        panic!("the first read answers a snapshot");
    };
    let policy = policies
        .policies
        .iter()
        .find(|p| p.tenant_id == tenant)
        .unwrap();
    assert_eq!(policy.quota_mode, QuotaMode::Approx);
    let mark = FeedMark::new(&policies.epoch, policies.revision);
    assert!(matches!(
        store.policy_snapshot(Some(&mark)).await.unwrap(),
        PolicyRead::Unchanged { .. }
    ));

    // What the quota reconcile reads beside the rosters.
    let sandbox = format!("ar1-{tenant}-0000000000000000000000001-nodeaaaa");
    let states = store
        .anchor_states(&AnchorStateQuery {
            sandbox_ids: vec![sandbox],
        })
        .await
        .unwrap();
    assert!(states.archived.is_empty() && states.ended.is_empty());
    assert!(store.archived_counts().await.unwrap().tenants.is_empty());

    // The other reads of a round and of reconciliation.
    store.pending_operations(&COORDINATED, 0, 32).await.unwrap();
    store.expired_operations(1, None, 32).await.unwrap();
    store.pending_anchors(None, 32).await.unwrap();
    store.notices(0, 32).await.unwrap();
    store.evacuations(None, 32).await.unwrap();
    store.handoffs(None, 32).await.unwrap();
    store.distributed_templates().await.unwrap();
    store.pushed_toolkits().await.unwrap();
    store.tools_releases().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_admin_worker_role_reaches_no_other_role_s_route() {
    let dir = tempfile::tempdir().unwrap();
    let client = HttpClient::new(None);
    let (base, _) = cell(dir.path(), &client).await;
    // A tenant's registration and a node's are the API server's.
    for (path, body) in [
        ("/internal/v1/tenants", json!({"name": "globex"})),
        ("/internal/v1/registry/nodes", node_record(&node())),
    ] {
        let refused = send(&client, &base, ADMIN, Method::POST, path, Some(body))
            .await
            .unwrap_err();
        assert_eq!(refused.status(), Some(403), "{path}");
    }
    // A condemnation is the collector's.
    let refused = send(
        &client,
        &base,
        ADMIN,
        Method::GET,
        "/internal/v1/origins/o1/condemnations",
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.status(), Some(403));
}

/// A model from its JSON.
fn model<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

/// A digest of the content `seed` stands for.
fn digest(seed: u8) -> String {
    format!("sha256:{}", format!("{seed:02x}").repeat(32))
}

fn uuid(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
        0x0190_0000_0000_7000_8000_0000_0000_0000 + n,
    ))
}

fn artifact_id(tenant: &str, n: u128) -> String {
    format!("art1-{tenant}-{}", uuid(n))
}

/// The version a publication of `tenant`'s registers, with `startup` as its startup checkpoint.
/// The ID of every copy these requests name.
const COPY: &str = "0190f000aaaa7bbb8ccc000000000001";

fn registration(tenant: &str, startup: Option<&str>) -> Value {
    let mut registration = json!({
        "runtime": {"platform": {"os": "linux", "architecture": "x86_64"}, "boot": {"kind": "linux_kernel"}},
        "artifact_id": artifact_id(tenant, 0x10),
        "owner": tenant,
        "name": "layered",
        "created_by": tenant,
        "backend": "simulated",
        "manifest_digest": digest(1),
        "origin": "o1",
        "durable_location": format!("origin://o1/objects/{}.{COPY}", digest(3)),
        "copies": [{"name": digest(3), "copy": COPY, "new": true}],
        "object_digests": [digest(3)],
        "virtual_size": 1024
    });
    if let Some(startup) = startup {
        registration["startup"] = json!({
            "artifact_id": startup,
            "vcpus": 1,
            "mem_mib": 512,
            "network": {"egress_mode": "native", "adapter_profile_version": 1},
            "class": {
                "restore_format": {"family": "firecracker", "revision": 1},
                "cpu_template": "t1"
            },
            "built_at": 1,
            "producer": "source",
            "tools_drive_digest": digest(0x70)
        });
    }
    registration
}

fn seal(operation: agentrun_identity::Uuid) -> Value {
    json!({
        "operation_id": operation.to_string(),
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest(4),
        "origin": {"node_id": "node-a", "instance_uid": node().instance_uid.to_string()}
    })
}

fn ready(tenant: &str, artifact: &str, operation: agentrun_identity::Uuid) -> Value {
    let manifest = json!({
        "version": 1,
        "artifact_id": artifact,
        "kind": "snapshot",
        "tenant_id": tenant,
        "parent": null,
        "blobs": [{
            "name": "state",
            "digest": "05".repeat(32),
            "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let manifest_digest =
        agentrun_cp_store::logic::artifacts::manifest_digest(&model::<ArtifactManifest>(
            manifest.clone(),
        ))
        .unwrap();
    json!({
        "operation_id": operation.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "durable_locations": [format!("origin://o1/roots/{}.{COPY}", digest(6))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": [{"name": digest(5), "copy": COPY, "new": true}],
        "object_digests": [digest(5)],
        "object_count": 1,
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_admin_worker_registers_a_template_version_under_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let client = HttpClient::new(None);
    let (base, tenant) = cell(dir.path(), &client).await;
    let store = HttpStore::new(
        client.clone(),
        &base,
        agentrun_secret_file::Token::parse(ADMIN).unwrap(),
        TIMEOUT,
    );

    // What a publication's pass does: its startup checkpoint staged, sealed and readied, then
    // the version registered with it.
    let operation = uuid(0x20);
    let startup = artifact_id(&tenant, 0x21);
    let staged = send(
        &client,
        &base,
        ADMIN,
        Method::POST,
        "/internal/v1/artifacts",
        Some(json!({
            "artifact_id": startup,
            "tenant_id": tenant,
            "created_by": "api",
            "kind": "snapshot",
            "parent_id": null,
            "operation_id": operation.to_string()
        })),
    )
    .await
    .unwrap();
    assert_eq!(staged.status, 201, "{:?}", staged.body);
    store
        .seal_artifact(&startup, &model(seal(operation)))
        .await
        .unwrap();
    store
        .ready_artifact(&startup, &model(ready(&tenant, &startup, operation)))
        .await
        .unwrap();
    let version = store
        .register_template(&model(registration(&tenant, Some(&startup))))
        .await
        .unwrap();
    assert_eq!(version.version, 1);
    assert!(version.created);
    assert_eq!(version.startups.len(), 1);
    // A pass that lost the answer registers again and is answered the same version.
    let again = store
        .register_template(&model(registration(&tenant, Some(&startup))))
        .await
        .unwrap();
    assert_eq!(again.version, 1);
    assert!(!again.created);
}

/// Whether a call reached its route: answered, or refused for what it asked and not for the
/// caller's role or for a route the store lacks.
fn reached<T>(what: &str, result: CallResult<T>) {
    let Err(e) = result else { return };
    let status = e.status();
    assert!(status.is_some(), "{what}: no answer: {e:?}");
    assert!(!matches!(status, Some(401 | 403 | 405)), "{what}: {e:?}");
    let message = e.body().map(|b| b.message.as_str()).unwrap_or_default();
    assert_ne!(message, "no such route", "{what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_call_of_the_admin_worker_reaches_a_route_of_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let client = HttpClient::new(None);
    let (base, tenant) = cell(dir.path(), &client).await;
    let store = HttpStore::new(
        client.clone(),
        &base,
        agentrun_secret_file::Token::parse(ADMIN).unwrap(),
        TIMEOUT,
    );
    let operation = uuid(0x30);
    let artifact = artifact_id(&tenant, 0x31);
    let sandbox = format!("ar1-{tenant}-0000000000000000000000001-nodeaaaa");
    let uid = node().instance_uid;

    let claim = ReapLeaseClaim::new("admin-a".to_owned(), 15);
    reached("claim_tenure", store.claim_tenure("cell-a", &claim).await);
    reached(
        "node_changes",
        store.node_changes(&FeedMark::default(), 8).await,
    );
    let contacts = NodeContacts::new("cell-a".to_owned(), 1, Vec::new());
    reached("record_contacts", store.record_contacts(&contacts).await);
    let query = NodeContactQuery::default();
    reached("last_contacts", store.last_contacts(&query).await);
    reached(
        "pending_operations",
        store.pending_operations(&COORDINATED, 0, 8).await,
    );
    reached(
        "expired_operations",
        store.expired_operations(1, None, 8).await,
    );
    reached("operation", store.operation(operation).await);
    let update = model(json!({
        "expected_revision": 1, "holder": "admin-a", "lease_fence": 1,
        "status": "running", "phase": "validating", "artifact_progress": null,
        "sandbox_progress": null, "children": [], "result": null, "error": null
    }));
    reached(
        "update_operation",
        store.update_operation(operation, &update).await,
    );
    let failure = model(json!({"error": {
        "code": "internal", "message": "a test", "retryable": false,
        "request_id": operation.to_string()
    }}));
    reached(
        "fail_operation",
        store.fail_operation(operation, &failure).await,
    );
    let lease = OperationLeaseRequest::new("admin-a".to_owned(), 30);
    reached(
        "lease_operation",
        store.lease_operation(operation, &lease).await,
    );
    reached("pending_anchors", store.pending_anchors(None, 8).await);
    reached(
        "replicated_anchors",
        store.replicated_anchors("node-a", uid, None, 8).await,
    );
    reached("retired_incarnations", store.retired_incarnations().await);
    let retired = node();
    let settled = store.settle_retired(&retired, "default", 1, Some(&sandbox));
    reached("settle_retired", settled.await);
    reached("anchor", store.anchor(&sandbox).await);
    let delete = model(json!({
        "command": "delete", "expect": {"kind": "absent"}, "reason": "killed",
        "operation_id": null, "source": null, "restore_spec": null, "expires_at": 0
    }));
    reached("put_anchor", store.put_anchor(&sandbox, &delete).await);
    reached("archived_counts", store.archived_counts().await);
    let query = AnchorStateQuery {
        sandbox_ids: vec![sandbox.clone()],
    };
    reached("anchor_states", store.anchor_states(&query).await);
    reached(
        "prune",
        store.prune(&AnchorPruneRequest::new(86_400, 8)).await,
    );
    reached("handoffs", store.handoffs(None, 8).await);
    reached("evacuations", store.evacuations(None, 8).await);
    let progress = model(json!({
        "instance_uid": uid.to_string(), "state": "running", "started": 0, "remaining": null,
        "observed_at": null, "failures": [], "failures_dropped": 0, "admission_open_since": null
    }));
    reached(
        "evacuation_progress",
        store.evacuation_progress("node-a", &progress).await,
    );
    reached("notices", store.notices(0, 8).await);
    let notice: NodeNoticeRequest = model(json!({
        "kind": "release_kept_copy", "subject": artifact, "node_id": "node-a",
        "instance_uid": uid.to_string(), "tenant_id": tenant
    }));
    reached(
        "owe_notices",
        store
            .owe_notices(&NodeNoticeBatch::new(vec![notice.clone()]))
            .await,
    );
    let owed = NodeNotice::new(1, notice, 1);
    reached("forget_notice", store.forget_notice(&owed).await);
    reached("artifact", store.artifact(&artifact).await);
    reached(
        "seal_artifact",
        store
            .seal_artifact(&artifact, &model(seal(operation)))
            .await,
    );
    let ready_request = model(ready(&tenant, &artifact, operation));
    reached(
        "ready_artifact",
        store.ready_artifact(&artifact, &ready_request).await,
    );
    reached("distributed_templates", store.distributed_templates().await);
    let startup = model(json!({
        "owner": tenant,
        "template": artifact_id(&tenant, 0x10),
        "startup": registration(&tenant, Some(&artifact))["startup"].clone()
    }));
    reached("record_startup", store.record_startup(&startup).await);
    reached(
        "register_template",
        store
            .register_template(&model(registration(&tenant, None)))
            .await,
    );
    reached("pushed_toolkits", store.pushed_toolkits().await);
    let key = format!("objects/{}.{COPY}", digest(8));
    let holder = "w1".to_owned();
    let settled =
        ToolkitReadyRequest::new(operation, holder, 1, digest(8), 1, "o1".to_owned(), key);
    reached(
        "toolkit_ready",
        store.toolkit_ready(&artifact, &settled).await,
    );
    reached("tools_releases", store.tools_releases().await);
    reached("policy_snapshot", store.policy_snapshot(None).await);
    reached(
        "put_warm_failure",
        store
            .put_warm_failure(&tenant, "p1", &StoreWarmFailureRecord::new(None))
            .await,
    );
}
