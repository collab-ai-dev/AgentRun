//! The collector against the real control store: the store API's router over SQLite, served in
//! this process on a loopback socket, called with the collector role's token. A whole round
//! condemns an unreached copy, delivers the condemnation to the admitted incarnation it reads from
//! the store's node snapshot, decides, deletes and purges; another role's routes stay closed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_cp_collector::{
    AdmittedNode, CallError, CollectionSettings, Collector, ControlStore, HttpCaller, HttpStore,
    Mode, NodeFleet, RoundOutcome, SystemClock,
};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Database, SystemClock as StoreClock};
use agentrun_cp_store::http::{AppState, Tokens, router};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_internal_api::models::{
    CondemnationState, NodeCondemnation, NodeCondemnationAck, NodeInstanceKey, NodeRecord,
    ReapLeaseClaim,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_metrics::Registry;
use agentrun_origin::{CopyKey, DirectoryOrigin, ObjectName, Origin, PhysicalCopy};
use bytes::Bytes;
use http::Method;
use parking_lot::Mutex;
use serde_json::{Value, json};

const API: &str = "api-server-token-0123456789";
const ADMIN: &str = "admin-worker-token-0123456789";
const COLLECTOR: &str = "collector-token-0123456789";
const SCRAPER: &str = "scraper-token-0123456789";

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
        "fact_address": null,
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

/// A node that holds every condemnation and claims nothing.
#[derive(Debug, Default)]
struct HoldingNodes {
    held: Mutex<Vec<(String, AdmittedNode, u64)>>,
    forgotten: Mutex<Vec<(String, u64)>>,
}

impl NodeFleet for HoldingNodes {
    async fn hold(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
        _body: &NodeCondemnation,
    ) -> Result<NodeCondemnationAck, CallError> {
        self.held
            .lock()
            .push((origin.to_owned(), node.clone(), condemnation));
        Ok(NodeCondemnationAck::new(node.instance.clone(), Vec::new()))
    }

    async fn forget(
        &self,
        _node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
    ) -> Result<(), CallError> {
        self.forgotten
            .lock()
            .push((origin.to_owned(), condemnation));
        Ok(())
    }
}

fn settings() -> CollectionSettings {
    CollectionSettings {
        mode: Mode::Enforce,
        interval_secs: 1,
        lease_ttl_secs: 60,
        min_object_age_secs: 3_600,
        max_candidates: 100,
        call_timeout_secs: 5,
        delete_concurrency: 4,
        node_concurrency: 4,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_round_runs_its_protocol_against_the_store_under_the_collector_role() {
    let dir = tempfile::tempdir().unwrap();
    let base = serve_store(dir.path()).await;
    let caller = Arc::new(HttpCaller::new(None, Duration::from_secs(5)));
    let registered: NodeRecord = caller
        .call(
            "a registration",
            Method::POST,
            &InternalPath::new("/internal/v1/registry/nodes").at(&base),
            API,
            Some(&node_record(&node())),
        )
        .await
        .unwrap();
    assert!(registered.admitted);

    // The collector role reads the admitted incarnations from the node snapshot.
    let store = Arc::new(HttpStore::new(
        Arc::clone(&caller),
        &base,
        agentrun_secret_file::Token::parse(COLLECTOR).unwrap(),
    ));
    let admitted = store.admitted_nodes().await.unwrap();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].instance, node());

    // An object no record reaches, two days old.
    let objects = dir.path().join("origin");
    let directory = DirectoryOrigin::new("o1", &objects).unwrap();
    let origin = Origin::Directory(directory.clone());
    let name = ObjectName::parse(&format!("sha256:{:064x}", 0xabc0_0001_u128)).unwrap();
    let orphan = CopyKey::Object(PhysicalCopy::mint(name));
    origin
        .put(&orphan.key(), Bytes::from_static(b"bytes"))
        .await
        .unwrap();
    let path = directory.path_of(&orphan.key()).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(2 * 86_400))
        .unwrap();

    let nodes = Arc::new(HoldingNodes::default());
    let collector = Collector::new(
        "collector-a".to_owned(),
        settings(),
        origin,
        Arc::clone(&store),
        Arc::clone(&nodes),
        Arc::new(SystemClock),
    );
    let report = collector.round().await.unwrap();
    assert_eq!(report.outcome, RoundOutcome::Purged { deleted: 1 });
    assert_eq!(report.fence, Some(1));
    assert!(!path.exists(), "the unreached copy is deleted");
    let id = report.condemnation.unwrap();
    assert_eq!(nodes.held.lock().len(), 1);
    assert_eq!(nodes.held.lock()[0].1.instance, node());
    assert_eq!(*nodes.forgotten.lock(), vec![("o1".to_owned(), id)]);
    let list = store.condemnations("o1").await.unwrap();
    let purged = list
        .condemnations
        .iter()
        .find(|c| c.condemnation_id == id)
        .unwrap();
    assert_eq!(purged.state, CondemnationState::Purged);
    assert!(purged.deleted);

    // The next round finds nothing and holds the same tenure.
    let again = collector.round().await.unwrap();
    assert_eq!(again.outcome, RoundOutcome::Idle);
    assert_eq!(again.fence, Some(1));

    // Another holder of the origin's tenure is turned away while the lease runs.
    let other = store
        .claim_tenure(
            "collector:o1",
            ReapLeaseClaim::new("collector-b".to_owned(), 60),
        )
        .await
        .unwrap();
    assert_eq!(other.holder, "collector-a");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_collector_role_reaches_no_other_role_s_route() {
    let dir = tempfile::tempdir().unwrap();
    let base = serve_store(dir.path()).await;
    let caller = HttpCaller::new(None, Duration::from_secs(5));
    // The tenant policies are the API server's and the admin worker's, not the collector's.
    let refused = caller
        .call_empty(
            "a policy snapshot",
            Method::GET,
            &InternalPath::new("/internal/v1/tenants/policies/snapshot").at(&base),
            COLLECTOR,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.refusal_code(), Some("forbidden"), "{refused}");
    // A registration is the API server's.
    let refused = caller
        .call::<NodeRecord, Value>(
            "a registration",
            Method::POST,
            &InternalPath::new("/internal/v1/registry/nodes").at(&base),
            COLLECTOR,
            Some(&node_record(&node())),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.refusal_code(), Some("forbidden"), "{refused}");
}
