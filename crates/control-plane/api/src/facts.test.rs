use std::collections::BTreeMap;

use agentrun_cp_derived::{DerivedConfig, Hint, MemoryBackend};
use agentrun_fact_wire::STOCK_STATE;
use agentrun_fact_wire::node::v1::node_fact::Payload;
use agentrun_fact_wire::test_support::{self, Roster as NodeRoster, Row, ScriptedNode};
use agentrun_identity::NodeTag;
use agentrun_internal_api::models::NodeRegistrySnapshot;
use serde_json::json;

use super::*;
use crate::clock::SystemClock;
use crate::derived::AnyBackend;
use crate::nodes::NodeAdmissions;
use crate::testkit::{Scripted, node_record, read_at, record};

const STORE: &str = "http://store";
const RUNNING: u8 = 3;

/// The nodes of a test by their fact addresses.
#[derive(Default)]
struct Dials(BTreeMap<String, ScriptedNode>);

impl FactDialer for Dials {
    fn channel(&self, address: &str) -> Result<FactChannel, String> {
        let node = self.0.get(address).ok_or("no such node")?;
        let never = |error: std::convert::Infallible| -> tonic::Status { match error {} };
        Ok(FactChannel::new(ServiceExt::<
            http::Request<tonic::body::Body>,
        >::map_err(node.channel(), never)))
    }
}

struct Fixture {
    plane: Arc<FactPlane>,
    table: Arc<NodeTable>,
    scripted: Arc<Scripted>,
    derived: Arc<Derived>,
    backend: MemoryBackend,
    nodes: Vec<ScriptedNode>,
    rosters: Vec<NodeRoster>,
    streams: AHashMap<NodeId, AbortHandle>,
    tasks: JoinSet<()>,
}

fn tag(n: u8) -> NodeTag {
    NodeTag::parse(&format!("node000{n}")).unwrap()
}

fn tenant(n: usize) -> TenantId {
    test_support::tenant(n)
}

/// Sandbox `n` of the first tenant, born on node `node`.
fn sandbox(node: u8, n: u128) -> SandboxId {
    SandboxId::new(tenant(0), n, tag(node))
}

fn row(sandbox: SandboxId, tenancy: u64, seq: u64) -> Row {
    Row {
        sandbox,
        state: RUNNING,
        tenancy,
        seq,
    }
}

/// The registry's row of node `n` at `incarnation`.
fn registered(n: u8, incarnation: u8) -> agentrun_internal_api::models::NodeRecord {
    let mut node = node_record(
        &format!("node{n}"),
        test_support::incarnation(incarnation).uuid(),
        tag(n).as_str(),
        &format!("http://node{n}"),
    );
    node.fact_address = Some(format!("node{n}:2674"));
    node.peer = Some(agentrun_internal_api::models::NodePeerEndpoint {
        endpoint_id: format!("{n:064x}"),
        direct_addresses: vec![format!("10.0.0.{n}:7000")],
    });
    node
}

/// A replica that follows two nodes, each at incarnation 1.
fn fixture() -> Fixture {
    let scripted = Arc::new(Scripted::default());
    let nodes = vec![ScriptedNode::default(), ScriptedNode::default()];
    let dials = Dials(
        [1, 2]
            .into_iter()
            .map(|n| (format!("node{n}:2674"), nodes[n - 1].clone()))
            .collect(),
    );
    let table = Arc::new(NodeTable::new());
    let client = Arc::new(NodeClient::new(scripted.clone(), Arc::default()));
    let store = Arc::new(StoreClient::new(
        scripted.clone(),
        STORE,
        Arc::from("store-token-0123456789"),
    ));
    let backend = MemoryBackend::new(0);
    let derived = Arc::new(
        Derived::new(
            Arc::new(AnyBackend::Memory(backend.clone())),
            DerivedConfig::api_server("test"),
        )
        .unwrap(),
    );
    let plane = Arc::new(FactPlane::new(
        Some(Arc::new(dials)),
        "Replica/0",
        Arc::clone(&table),
        client,
        store,
        Arc::clone(&derived),
        Arc::new(SystemClock::new()),
    ));
    let mut fixture = Fixture {
        plane,
        table,
        scripted,
        derived,
        backend,
        nodes,
        rosters: vec![NodeRoster::new(tag(1)), NodeRoster::new(tag(2))],
        streams: AHashMap::new(),
        tasks: JoinSet::new(),
    };
    fixture.register(&[(1, 1), (2, 1)]);
    fixture
}

/// Lets every task that can run do so.
async fn settle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

impl Fixture {
    /// The registry and the configuration name each `(node, incarnation)`, and the supervisor
    /// has looked.
    fn register(&mut self, nodes: &[(u8, u8)]) {
        let mut admissions = NodeAdmissions::new();
        for (n, incarnation) in nodes {
            admissions.admit(
                NodeId::parse(&format!("node{n}")).unwrap(),
                test_support::incarnation(*incarnation).uuid(),
                Arc::from("control-0123456789abcdef"),
            );
        }
        let admissions = Arc::new(admissions);
        self.plane.client.set_admissions(Arc::clone(&admissions));
        self.table.set_admissions(admissions);
        let snapshot = NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 1,
            nodes: nodes.iter().map(|(n, i)| registered(*n, *i)).collect(),
        };
        self.table.install(snapshot, read_at(1));
        self.supervise();
    }

    fn supervise(&mut self) {
        self.plane.reconcile(&mut self.streams, &mut self.tasks);
    }

    fn roster(&mut self, node: u8) -> &mut NodeRoster {
        &mut self.rosters[usize::from(node) - 1]
    }

    async fn put(&self, node: u8, payload: Payload) {
        assert!(self.nodes[usize::from(node) - 1].put(payload).await);
        settle().await;
    }

    /// The node takes the stream that is dialled now and states `incarnation` and its roster.
    async fn open(&mut self, node: u8, incarnation: u8) {
        settle().await;
        let mut inventory = test_support::inventory(&format!("node{node}"), incarnation);
        inventory.node_tag = tag(node).to_string();
        self.put(node, Payload::Inventory(inventory)).await;
        let report = test_support::full_report(1, 1, &[], &[]);
        self.put(node, Payload::State(report)).await;
        let reset = self.roster(node).reset();
        self.put(node, reset).await;
    }

    async fn change(&mut self, node: u8, rows: &[Row], removed: &[SandboxId]) {
        let change = self.roster(node).change(rows, removed);
        self.put(node, change).await;
    }

    /// The next stream of `node` is dialled `after` the last one ended.
    async fn come_back(&mut self, node: u8, after: Duration) {
        self.nodes[usize::from(node) - 1].cut();
        settle().await;
        self.table.set_admissions(Arc::default());
        tokio::time::sleep(after).await;
        self.register(&[(1, 1), (2, 1)]);
        // Meanwhile it was dialled in vain, as a node is whose streams say nothing.
        let before = self.nodes[usize::from(node) - 1].streams();
        // A stream that says nothing for some beats is ended: the node speaks once it is dialled.
        let streams = &self.nodes[usize::from(node) - 1];
        for _ in 0..600 {
            if streams.streams() > before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(streams.streams() > before, "dialled again");
        self.open(node, 1).await;
        settle().await;
    }

    /// Has each node answer that it ended the run it was named.
    fn ends_runs(&mut self, sandboxes: &[SandboxId]) {
        for (node, sandbox) in [1, 2]
            .iter()
            .flat_map(|n| sandboxes.iter().map(move |s| (n, s)))
        {
            let answer = json!({"outcome": "discarded"});
            let path = discard_path(sandbox);
            self.scripted
                .answer(&format!("http://node{node}"), "POST", &path, 200, answer);
        }
        let plane = Arc::clone(&self.plane);
        self.tasks.spawn(Arc::clone(&plane).check_claims());
        self.tasks.spawn(plane.end_obsolete_runs());
    }

    /// The runs of `sandbox` that `node` was told to end.
    fn told_to_end(&self, node: u8, sandbox: &SandboxId) -> Vec<serde_json::Value> {
        let origin = format!("http://node{node}");
        self.scripted
            .bodies(&origin, "POST", &discard_path(sandbox))
    }

    fn anchor_reads(&self, sandbox: &SandboxId) -> usize {
        let path = format!("/internal/v1/anchors/{sandbox}");
        self.scripted.count(STORE, "GET", &path)
    }

    /// The node ID the directory names for a sandbox.
    fn owner(&self, sandbox: &SandboxId) -> Option<String> {
        let entry = self.derived.view().get(sandbox)?;
        Some(entry.version.owner.node_id)
    }

    async fn shared(&self) -> usize {
        while self.derived.writer().pending() > 0 {
            self.derived.writer().flush_once().await.unwrap();
        }
        self.backend.keys().len()
    }

    fn may_hold(&self, node: u8, tenant: &TenantId) -> bool {
        let view = self.table.view();
        let id = NodeId::parse(&format!("node{node}")).unwrap();
        self.plane.may_hold(view.get(&id).unwrap(), tenant)
    }

    /// The same for who must miss nothing.
    fn may_hold_now(&self, node: u8, tenant: &TenantId) -> bool {
        let view = self.table.view();
        let id = NodeId::parse(&format!("node{node}")).unwrap();
        self.plane.may_hold_now(view.get(&id).unwrap(), tenant)
    }

    /// The sandbox was deleted at `tenancy`.
    fn deleted(&self, sandbox: &SandboxId, tenancy: u64) {
        let path = format!("/internal/v1/anchors/{sandbox}");
        let body = json!({
            "state": "deleted",
            "sandbox_id": sandbox.to_string(),
            "tenant_id": sandbox.tenant().to_string(),
            "tenancy": tenancy.to_string(),
            "reason": "killed",
            "operation_id": null,
            "source": null,
            "restore_spec": null,
            "expires_at": 9,
            "updated_at": 1,
        });
        self.scripted.answer(STORE, "GET", &path, 200, body);
    }

    fn anchor(&self, sandbox: &SandboxId, node: u8, tenancy: u64) {
        let instance = test_support::incarnation(1).uuid();
        let r = record(&sandbox.to_string(), "node1", instance);
        let body = json!({
            "state": "active",
            "sandbox_id": sandbox.to_string(),
            "tenant_id": sandbox.tenant().to_string(),
            "tenancy": tenancy.to_string(),
            "owner": {"node_id": format!("node{node}"), "instance_uid": instance},
            "restore_spec": {
                "template_ref": r.template_ref,
                "backend": r.backend,
                "cpu_template": r.cpu_template,
                "resources": r.resources,
                "class": r.class,
                "limits": r.limits,
                "labels": r.labels,
                "effective_lifecycle": r.effective_lifecycle,
                "effective_network": r.effective_network,
                "created_at": 1,
            },
            "pending": null,
            "expires_at": 9,
            "updated_at": 1,
        });
        let path = format!("/internal/v1/anchors/{sandbox}");
        self.scripted.answer(STORE, "GET", &path, 200, body);
    }
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_that_ends_on_its_node_leaves_the_directory() {
    let mut f = fixture();
    f.open(1, 1).await;
    let (a, b) = (sandbox(1, 1), sandbox(1, 2));
    f.change(1, &[row(a, 0, 1), row(b, 0, 2)], &[]).await;
    assert_eq!(f.owner(&a).as_deref(), Some("node1"));
    let Hint::Local(entry) = f.derived.lookup(&a, |_| true).await else {
        panic!("a hint");
    };
    assert_eq!(entry.state, HintState::Running);
    assert_eq!(f.shared().await, 2);
    f.change(1, &[], &[a]).await;
    assert_eq!((f.owner(&a), f.derived.view().snapshot().len()), (None, 1));
    assert_eq!(f.shared().await, 1, "the shared copy goes with it");
}

/// A guest that still boots answers nobody, and one that pauses or saves is where it was. A word of
/// the roster that is older than a caller's answer takes nothing back.
#[tokio::test(start_paused = true)]
async fn a_sandbox_serves_from_the_time_it_runs_and_through_what_passes() {
    let mut f = fixture();
    f.open(1, 1).await;
    let a = sandbox(1, 1);
    let at = |state, seq| Row {
        state,
        ..row(a, 0, seq)
    };
    let state = |f: &Fixture, id: &SandboxId| f.derived.view().get(id).unwrap().state;
    let runs = |f: &Fixture| state(f, &a) == HintState::Running;
    let [creating, snapshotting, pausing, forking] = [1, 4, 5, 8];
    f.change(1, &[at(creating, 1)], &[]).await;
    assert!(!runs(&f));
    f.change(1, &[at(RUNNING, 5)], &[]).await;
    assert!(runs(&f));
    for (seq, passing) in [(6, snapshotting), (7, pausing), (8, forking)] {
        f.change(1, &[at(passing, seq)], &[]).await;
        assert!(runs(&f), "{passing}");
    }
    for (seq, away) in [(9, 6), (11, 7), (13, 2), (15, 11)] {
        f.change(1, &[at(away, seq)], &[]).await;
        assert!(!runs(&f), "{away}");
        f.change(1, &[at(RUNNING, seq + 1)], &[]).await;
        assert!(runs(&f));
    }
    // The answer of its create wrote the entry; the roster's row of before arrives after it.
    let b = sandbox(1, 2);
    let mut answered = f.derived.view().get(&a).unwrap();
    answered.sandbox_id = b.to_string();
    answered.version.seq = 21;
    f.derived.publish(answered).unwrap();
    let late = Row {
        state: creating,
        ..row(b, 0, 20)
    };
    f.change(1, &[late], &[]).await;
    assert_eq!(state(&f, &b), HintState::Running);
}

#[tokio::test(start_paused = true)]
async fn a_verb_s_newer_copy_does_not_outlive_the_run() {
    let mut f = fixture();
    f.open(1, 1).await;
    let a = sandbox(1, 1);
    f.change(1, &[row(a, 0, 1)], &[]).await;
    let mut newer = f.derived.view().get(&a).unwrap();
    newer.version.seq = 40;
    f.derived.publish(newer).unwrap();
    f.change(1, &[], &[a]).await;
    assert_eq!((f.owner(&a), f.shared().await), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn what_ended_while_the_stream_was_down_leaves_with_the_next_roster() {
    let mut f = fixture();
    let (a, b) = (sandbox(1, 1), sandbox(1, 2));
    f.roster(1).change(&[row(a, 0, 1), row(b, 0, 2)], &[]);
    f.open(1, 1).await;
    assert_eq!(f.derived.view().snapshot().len(), 2);
    assert_eq!(f.shared().await, 0, "the first roster is not sent at once");
    assert!(!f.may_hold_now(1, &tenant(1)));
    f.nodes[0].cut();
    f.roster(1).change(&[], &[b]);
    settle().await;
    assert_eq!(f.derived.view().snapshot().len(), 2, "nothing is known yet");
    assert!(f.may_hold(1, &tenant(0)), "the last roster stands");
    assert!(!f.may_hold(1, &tenant(1)));
    assert!(
        f.may_hold_now(1, &tenant(1)),
        "a sandbox of any tenant may have come since"
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(f.nodes[0].streams(), 2, "dialled again");
    f.open(1, 1).await;
    assert!(!f.may_hold_now(1, &tenant(1)));
    assert!(f.owner(&a).is_some());
    assert_eq!(f.owner(&b), None);

    // The whole roster comes with every stream: one that says nothing new writes nothing.
    let held = f.derived.view().snapshot();
    f.nodes[0].cut();
    settle().await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    f.open(1, 1).await;
    assert_eq!(f.nodes[0].streams(), 3);
    assert!(Arc::ptr_eq(&held, &f.derived.view().snapshot()));
}

/// The first kill or pause of a node that is up waits for no handshake.
#[tokio::test(start_paused = true)]
async fn a_node_that_is_up_has_its_control_routes_dialled() {
    let mut f = fixture();
    let dialled = |f: &Fixture| f.scripted.count("http://node1", "GET", "/livez");
    assert_eq!(dialled(&f), 0);
    f.open(1, 1).await;
    assert_eq!(dialled(&f), 1);
    // Nothing answered there: the stream is not touched.
    assert_eq!(f.nodes[0].streams(), 1);
    assert!(!f.may_hold(1, &tenant(0)), "its roster is read");
    f.nodes[0].cut();
    settle().await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    f.open(1, 1).await;
    assert_eq!(dialled(&f), 2, "a node that comes back is dialled again");
}

#[tokio::test(start_paused = true)]
async fn what_a_node_serves_its_peers_is_known_while_its_stream_is_open() {
    let mut f = fixture();
    f.open(1, 1).await;
    f.open(2, 1).await;
    let hinted = |f: &Fixture| {
        let interest = agentrun_internal_api::models::RangeDiscoveryInterest {
            publication_root: false,
            blob_document: false,
            artifact_id: None,
            manifest_digest: "07".repeat(32),
            tenant_id: None,
            blob: "blob".to_owned(),
            operation_id: None,
        };
        let now = i64::try_from(SystemClock::new().unix_ms()).unwrap();
        let caller = NodeId::parse("node2").unwrap();
        let answer = f.plane.providers().hints(&[interest], &caller, now, 0);
        answer[0].providers.len()
    };
    let mut report = test_support::full_report(1, 2, &[], &[]);
    report.range_provider = Some(agentrun_fact_wire::node::v1::RangeProviderSection {
        inventory: Some(agentrun_fact_wire::node::v1::RangeProviderInventory {
            endpoint_id: "e".repeat(64),
            generation: 1,
            sequence: 1,
            manifest_digests: vec![vec![7; 32]],
            available_read_permits: 1,
            available_buffer_bytes: 1,
            sampled_at_ms: i64::try_from(SystemClock::new().unix_ms()).unwrap(),
            valid_for_secs: 60,
            ..Default::default()
        }),
    });
    f.put(1, Payload::State(report)).await;
    assert_eq!(hinted(&f), 1);
    f.nodes[0].cut();
    settle().await;
    assert_eq!(hinted(&f), 0, "nobody vouches for a lost stream");
}

#[tokio::test(start_paused = true)]
async fn a_node_cannot_claim_what_another_created() {
    let mut f = fixture();
    f.open(1, 1).await;
    f.open(2, 1).await;
    let a = sandbox(1, 1);
    let before = REPLICA_METRICS.directory_foreign_tag_total.value();
    f.change(2, &[row(a, 0, 9)], &[]).await;
    assert_eq!(f.owner(&a), None);
    assert_eq!(
        REPLICA_METRICS.directory_foreign_tag_total.value(),
        before + 1
    );
    f.change(1, &[row(a, 0, 1)], &[]).await;
    f.change(2, &[], &[a]).await;
    assert_eq!(f.owner(&a).as_deref(), Some("node1"), "nor take it away");
}

#[tokio::test(start_paused = true)]
async fn a_restored_sandbox_waits_for_its_anchor() {
    let mut f = fixture();
    f.tasks.spawn(Arc::clone(&f.plane).check_claims());
    f.open(2, 1).await;
    let (moved, stale) = (sandbox(1, 1), sandbox(1, 2));
    f.anchor(&moved, 2, 1);
    // The run of another node superseded this one.
    f.anchor(&stale, 1, 2);
    f.change(2, &[row(moved, 1, 1), row(stale, 1, 2)], &[])
        .await;
    settle().await;
    assert_eq!(f.owner(&moved).as_deref(), Some("node2"));
    assert_eq!(f.owner(&stale), None);
    // The run is vouched for: its next change reads no anchor.
    let paused = Row {
        state: 6,
        ..row(moved, 1, 3)
    };
    f.change(2, &[paused], &[]).await;
    let entry = f.derived.view().get(&moved).unwrap();
    assert_eq!(entry.state, HintState::Paused);
    let path = format!("/internal/v1/anchors/{moved}");
    assert_eq!(f.scripted.count(STORE, "GET", &path), 1);
}

fn discard_path(sandbox: &SandboxId) -> String {
    format!("/internal/v1/sandboxes/{sandbox}:discard-superseded-run")
}

/// The run of `row` as a node of incarnation 1 is told to end it.
fn exactly(row: Row) -> serde_json::Value {
    json!({
        "instance_uid": test_support::incarnation(1).uuid(),
        "tenancy": row.tenancy.to_string(),
        "execution_id": Uuid::from_bytes(row.execution()),
    })
}

#[tokio::test(start_paused = true)]
async fn a_run_that_its_sandbox_has_left_is_ended() {
    let mut f = fixture();
    let [stale, gone, unsaid] = [1, 2, 3].map(|n| sandbox(1, n));
    f.ends_runs(&[stale, gone, unsaid]);
    f.open(2, 1).await;
    f.anchor(&stale, 1, 2);
    f.deleted(&gone, 1);
    let nothing = format!("/internal/v1/anchors/{unsaid}");
    f.scripted
        .refuse(STORE, "GET", &nothing, 404, "anchor_not_found", false);
    let rows = [row(stale, 1, 1), row(gone, 1, 2), row(unsaid, 1, 3)];
    f.change(2, &rows, &[]).await;
    settle().await;
    assert_eq!(f.told_to_end(2, &stale), [exactly(rows[0])]);
    assert_eq!(f.told_to_end(2, &gone), [exactly(rows[1])]);
    assert!(f.told_to_end(2, &unsaid).is_empty(), "nothing proves it");
    for sandbox in [stale, gone, unsaid] {
        assert_eq!(f.owner(&sandbox), None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_restore_under_way_is_left_until_it_ends() {
    let mut f = fixture();
    let a = sandbox(1, 1);
    f.ends_runs(&[a]);
    f.open(2, 1).await;
    f.anchor(&a, 1, 2);
    let restoring = Row {
        state: 2,
        ..row(a, 1, 1)
    };
    f.change(2, &[restoring], &[]).await;
    settle().await;
    assert_eq!(f.anchor_reads(&a), 1);
    assert!(f.told_to_end(2, &a).is_empty());
    f.change(2, &[row(a, 1, 2)], &[]).await;
    settle().await;
    assert_eq!(f.told_to_end(2, &a).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_a_newer_one_displaces_is_ended() {
    let mut f = fixture();
    let a = sandbox(1, 1);
    f.ends_runs(&[a]);
    f.open(1, 1).await;
    f.open(2, 1).await;
    f.anchor(&a, 2, 1);
    f.change(2, &[row(a, 1, 1)], &[]).await;
    settle().await;
    assert_eq!(f.owner(&a).as_deref(), Some("node2"));
    // It was restored on the other node, and nobody told this one.
    f.anchor(&a, 1, 2);
    f.change(1, &[row(a, 2, 2)], &[]).await;
    settle().await;
    assert_eq!(f.owner(&a).as_deref(), Some("node1"));
    assert_eq!(f.told_to_end(2, &a), [exactly(row(a, 1, 1))]);
    assert!(f.told_to_end(1, &a).is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_no_restore_ever_moved_is_checked_only_after_its_node_was_given_up() {
    let mut f = fixture();
    let [lives, gone] = [1, 2].map(|n| sandbox(1, n));
    f.ends_runs(&[lives, gone]);
    let rows = [row(lives, 0, 1), row(gone, 0, 2)];
    f.roster(1).change(&rows, &[]);
    f.open(1, 1).await;
    // A sandbox that never left its node has no anchor.
    let nothing = format!("/internal/v1/anchors/{lives}");
    f.scripted
        .refuse(STORE, "GET", &nothing, 404, "anchor_not_found", false);
    f.deleted(&gone, 0);
    f.come_back(1, Duration::from_secs(60)).await;
    assert_eq!((f.anchor_reads(&lives), f.anchor_reads(&gone)), (0, 0));
    f.come_back(1, Duration::from_secs(660)).await;
    assert_eq!(f.told_to_end(1, &gone), [exactly(rows[1])]);
    assert!(f.told_to_end(1, &lives).is_empty());
    assert_eq!(f.owner(&lives).as_deref(), Some("node1"));
    // Once is enough for the one that lives.
    f.change(1, &[row(lives, 0, 3)], &[gone]).await;
    settle().await;
    assert_eq!((f.anchor_reads(&lives), f.anchor_reads(&gone)), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn creates_read_no_anchor() {
    let mut f = fixture();
    f.ends_runs(&[]);
    f.open(1, 1).await;
    let rows: Vec<Row> = (1..=500).map(|n| row(sandbox(1, n.into()), 0, n)).collect();
    f.change(1, &rows, &[]).await;
    settle().await;
    assert_eq!(f.derived.view().snapshot().len(), 500);
    assert_eq!(f.scripted.calls_to(STORE), 0);
}

#[tokio::test(start_paused = true)]
async fn a_claim_waits_for_a_store_that_is_away() {
    let mut f = fixture();
    f.tasks.spawn(Arc::clone(&f.plane).check_claims());
    f.open(2, 1).await;
    let moved = sandbox(1, 1);
    let path = format!("/internal/v1/anchors/{moved}");
    f.scripted.answer(
        STORE,
        "GET",
        &path,
        503,
        crate::testkit::error_body("unavailable"),
    );
    f.change(2, &[row(moved, 1, 1)], &[]).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(f.owner(&moved), None);
    f.anchor(&moved, 2, 1);
    tokio::time::sleep(Duration::from_secs(10)).await;
    settle().await;
    assert_eq!(f.owner(&moved).as_deref(), Some("node2"));
}

#[tokio::test(start_paused = true)]
async fn an_incarnation_that_is_replaced_takes_its_rows() {
    let mut f = fixture();
    let (a, b) = (sandbox(1, 1), sandbox(2, 2));
    f.roster(1).change(&[row(a, 0, 1)], &[]);
    f.roster(2).change(&[row(b, 0, 1)], &[]);
    f.open(1, 1).await;
    f.open(2, 1).await;
    f.register(&[(1, 2), (2, 1)]);
    assert_eq!(f.owner(&a), None);
    assert_eq!(f.owner(&b).as_deref(), Some("node2"));
    assert!(f.may_hold(1, &tenant(1)), "its roster is not read yet");
    f.rosters[0] = NodeRoster::new(tag(1));
    f.open(1, 2).await;
    assert!(!f.may_hold(1, &tenant(0)));
    f.register(&[(2, 1)]);
    assert_eq!((f.streams.len(), f.plane.nodes.lock().len()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn idle_stock_is_no_sandbox_of_its_tenant() {
    let mut f = fixture();
    assert!(f.may_hold(1, &tenant(0)), "no roster yet");
    f.open(1, 1).await;
    assert!(!f.may_hold(1, &tenant(0)));
    let stock = Row {
        state: STOCK_STATE,
        ..row(sandbox(1, 1), 0, 1)
    };
    f.change(1, &[stock], &[]).await;
    assert!(!f.may_hold(1, &tenant(0)));
    assert_eq!(f.owner(&stock.sandbox), None);
    f.change(1, &[row(stock.sandbox, 0, 2)], &[]).await;
    assert!(f.may_hold(1, &tenant(0)));
    let entry = f.derived.view().get(&stock.sandbox).unwrap();
    assert_eq!(entry.warm, Some(Warm::Taken));
    let never = sandbox(1, 2);
    f.change(1, &[row(never, 0, 3)], &[]).await;
    assert_eq!(f.derived.view().get(&never).unwrap().warm, None);
}

#[tokio::test(start_paused = true)]
async fn the_keeper_renews_what_the_rosters_hold_and_drops_what_they_do_not() {
    let mut f = fixture();
    let live: Vec<SandboxId> = (1..=300).map(|n| sandbox(1, n * 305)).collect();
    let rows: Vec<Row> = live.iter().map(|id| row(*id, 0, 1)).collect();
    f.roster(1).change(&rows, &[]);
    f.open(1, 1).await;
    // Another replica's create answered after its sandbox had ended: no frame removes this row.
    let publish = |id: SandboxId, node: &str, incarnation: u8, seq: u64| {
        let mut entry = f.derived.view().get(&live[0]).unwrap();
        entry.sandbox_id = id.to_string();
        entry.version.owner.node_id = node.to_owned();
        entry.version.owner.instance = test_support::incarnation(incarnation).to_string();
        entry.version.seq = seq;
        f.derived.publish(entry).unwrap();
    };
    let (ended, young) = (sandbox(1, 5_001), sandbox(1, 5_002));
    let (unread, gone) = (sandbox(2, 5_003), sandbox(2, 5_004));
    publish(ended, "node1", 1, 1);
    publish(young, "node1", 1, 1_000);
    publish(unread, "node2", 1, 1);
    publish(gone, "node2", 9, 1);
    assert_eq!(f.shared().await, 4);

    let interval = Duration::from_secs(1200);
    f.tasks.spawn(Arc::clone(&f.plane).keep_directory(interval));
    let mut sent = Vec::new();
    for _ in 0..5 {
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            // The node still speaks: a silent stream judges nothing.
            f.change(1, &[], &[]).await;
        }
        sent.push(f.shared().await);
    }
    let steps: Vec<usize> = sent.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(
        steps[..2].iter().all(|n| *n > 30),
        "spread in time: {sent:?}"
    );
    assert_eq!(f.owner(&ended), None, "the roster does not hold it");
    assert!(f.owner(&young).is_some(), "newer than the roster");
    assert!(f.owner(&unread).is_some(), "no roster to judge it");
    assert_eq!(f.owner(&gone), None, "its incarnation is no node here");
    // Every live run is in the shared directory with no request of a client; what another
    // replica may still use stays there.
    assert_eq!(f.shared().await, 300 + 3);
}

/// Until then the replica still has the facts it held: a node that lost its stream for a moment is
/// not passed over for it.
#[test]
fn a_broken_stream_is_dialled_again_before_its_node_counts_as_silent() {
    let beat = Duration::from_secs(5);
    let beats = agentrun_scheduling::PlacementSettings::default().node_silent_beats;
    let mut redial = Redial::new(REDIAL.0, REDIAL.1);
    // However long it had been refused before it was open.
    for _ in 0..10 {
        redial.pause(false);
    }
    for _ in 0..100 {
        assert!(redial.pause(true) < beat * beats);
    }
}
