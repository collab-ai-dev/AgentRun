//! The admin worker against the real control store: the store API's router over SQLite, served
//! in this process on a loopback socket, called with the admin worker role's token. The tenure,
//! the node snapshot, the tenant policy snapshot and every read the master round and the quota
//! reconcile make answer through the admin worker's own client; another role's routes stay
//! closed to it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::clock::{Clock, SystemClock};
use agentrun_cp_admin::http::{Call, HttpClient, Raw, decode};
use agentrun_cp_admin::store::{HttpStore, PolicyRead, StoreApi};
use agentrun_cp_admin::tenure::{Claim, Tenure};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Database, SystemClock as StoreClock};
use agentrun_cp_store::http::{AppState, Tokens, router};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_internal_api::models::{
    AnchorStateQuery, NodeContactRecord, NodeInstanceKey, QuotaMode, TenantRecord,
};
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
    path: &str,
    body: Option<Value>,
) -> CallResult<Raw> {
    client
        .call(Call {
            what: "a setup call",
            method,
            url: format!("{base}{path}"),
            token,
            body: body.map(|b| serde_json::to_vec(&b).unwrap()),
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
        "last_contact_at": 0,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": []},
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
    (base, tenant.tenant_id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_admin_worker_reads_and_writes_the_store_under_its_role() {
    let dir = tempfile::tempdir().unwrap();
    let client = HttpClient::new(None);
    let (base, tenant) = cell(dir.path(), &client).await;
    let store = HttpStore::new(client.clone(), &base, ADMIN.to_owned(), TIMEOUT);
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

    // The node snapshot: what the master round reaps from and watches.
    let snapshot = store.node_snapshot().await.unwrap();
    assert_eq!(snapshot.nodes.len(), 1);
    assert!(snapshot.nodes[0].admitted);
    assert_eq!(snapshot.nodes[0].instance, node());
    // Contact evidence is written under the tenure's fence.
    let observed_at = clock.now_ms();
    store
        .record_contact(&NodeContactRecord::new(
            node(),
            "cell-a".to_owned(),
            held.fence,
            observed_at,
        ))
        .await
        .unwrap();
    let snapshot = store.node_snapshot().await.unwrap();
    assert_eq!(snapshot.nodes[0].last_contact_at, observed_at);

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
    assert!(matches!(
        store
            .policy_snapshot(Some(policies.revision))
            .await
            .unwrap(),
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
    store.pending_operations(32).await.unwrap();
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
