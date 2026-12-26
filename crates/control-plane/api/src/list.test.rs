use std::collections::{BTreeMap, BTreeSet, HashMap};

use agentrun_cp_derived::{DerivedConfig, MemoryBackend};
use agentrun_identity::{NodeId, NodeTag, TenantId, Uuid};
use agentrun_internal_api::models::{NodeRegistrySnapshot, NodeSandboxLifecycle};
use parking_lot::Mutex;
use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;
use crate::clock::SystemClock;
use crate::derived::{AnyBackend, Derived};
use crate::nodes::NodeAdmissions;
use crate::policy::TenantCaller;
use crate::testkit::{node_record, policy, read_at, record};
use crate::transport::{BoxFuture, NoAnswer, PeerReply, PeerRequest, PeerTransport};

const STORE: &str = "http://store";

/// A cell of nodes that answer queries as a node does, and the store's archived anchors.
#[derive(Debug, Default)]
struct World {
    nodes: Mutex<BTreeMap<String, BTreeMap<SandboxId, internal::NodeSandboxRecord>>>,
    archived: Mutex<BTreeMap<SandboxId, Value>>,
    hung: Mutex<BTreeSet<String>>,
    latency: Mutex<Duration>,
    /// Each asked origin, with the records it answered.
    asked: Mutex<Vec<(String, usize)>>,
    /// Moves a sandbox to the archive when the anchors are first read.
    archive_late: Mutex<Option<SandboxId>>,
}

impl World {
    fn answer(&self, origin: &str, request: &PeerRequest) -> Value {
        if origin == STORE {
            return self.anchors(request.path().to_string());
        }
        let ask: internal::NodeSandboxQueryRequest =
            serde_json::from_slice(request.body.as_ref().unwrap()).unwrap();
        let after = ask.cursor.map(|text| SandboxId::parse(&text).unwrap());
        let nodes = self.nodes.lock();
        let mut rows: Vec<_> = nodes[origin]
            .iter()
            .filter(|(id, _)| after.is_none_or(|after| **id > after))
            .filter(|(_, r)| r.tenant_id == ask.tenant_id)
            .filter(|(_, r)| ask.states.as_ref().is_none_or(|s| s.contains(&r.state)))
            .filter(|(_, r)| {
                let wanted = ask.labels.iter().flatten();
                wanted.into_iter().all(|(k, v)| r.labels.get(k) == Some(v))
            })
            .map(|(_, r)| r)
            .take(ask.limit as usize + 1)
            .collect();
        let more = rows.len() > ask.limit as usize;
        rows.truncate(ask.limit as usize);
        self.asked.lock().push((origin.to_owned(), rows.len()));
        let next = more.then(|| rows.last().unwrap().sandbox_id.clone());
        json!({"sandboxes": rows, "next_cursor": next})
    }

    fn anchors(&self, path: String) -> Value {
        if let Some(id) = self.archive_late.lock().take() {
            self.archive(id, 0, &[]);
        }
        let uri: http::Uri = path.parse().unwrap();
        let query: HashMap<&str, &str> = uri
            .query()
            .unwrap()
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .collect();
        let after = query.get("after").map(|id| SandboxId::parse(id).unwrap());
        let limit: usize = query["limit"].parse().unwrap();
        let (ids, anchors): (Vec<String>, Vec<Value>) = self
            .archived
            .lock()
            .iter()
            .filter(|(id, _)| id.tenant().as_str() == query["tenant_id"])
            .filter(|(id, _)| after.is_none_or(|after| **id > after))
            .map(|(id, anchor)| (id.to_string(), anchor.clone()))
            .take(limit)
            .unzip();
        self.asked.lock().push((STORE.to_owned(), anchors.len()));
        json!({"anchors": anchors, "next": ids.last().filter(|_| ids.len() == limit)})
    }

    fn run(&self, node: usize, id: SandboxId, tenancy: u64) {
        let mut r = record(&id.to_string(), &name(node), instance(node));
        r.tenant_id = id.tenant().to_string();
        r.tenancy = tenancy.to_string();
        r.labels.insert("node".to_owned(), name(node));
        self.nodes
            .lock()
            .get_mut(&origin(node))
            .unwrap()
            .insert(id, r);
    }

    fn archive(&self, id: SandboxId, tenancy: u64, labels: &[(&str, &str)]) {
        let r = record(&id.to_string(), "node0", instance(0));
        let labels: HashMap<&str, &str> = labels.iter().copied().collect();
        let anchor = json!({
            "state": "archived",
            "sandbox_id": id.to_string(),
            "tenant_id": id.tenant().to_string(),
            "tenancy": tenancy.to_string(),
            "artifact_id": "art1-tenant01-0190f0e87c1a70008000000000000001",
            "manifest_digest": format!("sha256:{}", "0".repeat(64)),
            "source": {"node_id": "node0", "instance_uid": instance(0)},
            "reverted_owner": null,
            "resume_mode": "memory_restore",
            "restore_spec": {
                "template_ref": r.template_ref,
                "backend": r.backend,
                "cpu_template": r.cpu_template,
                "resources": r.resources,
                "class": r.class,
                "limits": r.limits,
                "labels": labels,
                "effective_lifecycle": r.effective_lifecycle,
                "effective_network": r.effective_network,
                "created_at": 1,
            },
            "expires_at": 9,
            "updated_at": 1,
        });
        self.archived.lock().insert(id, anchor);
    }

    /// The calls since the last look: to nodes, and to the store.
    fn calls(&self) -> (usize, usize) {
        let asked = std::mem::take(&mut *self.asked.lock());
        let store = asked.iter().filter(|(origin, _)| origin == STORE).count();
        (asked.len() - store, store)
    }
}

impl PeerTransport for World {
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: PeerRequest,
    ) -> BoxFuture<'a, Result<PeerReply, NoAnswer>> {
        Box::pin(async move {
            if self.hung.lock().contains(origin) {
                tokio::time::sleep(request.deadline).await;
                return Err(NoAnswer::Lost("timed out".to_owned()));
            }
            let answer = self.answer(origin, &request);
            let latency = *self.latency.lock();
            tokio::time::sleep(latency).await;
            Ok(PeerReply {
                status: http::StatusCode::OK,
                headers: http::HeaderMap::new(),
                body: serde_json::to_vec(&answer).unwrap().into(),
            })
        })
    }
}

fn name(node: usize) -> String {
    format!("node{node}")
}

fn origin(node: usize) -> String {
    format!("http://node{node}")
}

fn instance(node: usize) -> Uuid {
    Uuid::from_bytes((node as u128 + 1).to_be_bytes())
}

fn tag(node: usize) -> NodeTag {
    NodeTag::parse(&format!("node{node:04}")).unwrap()
}

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

fn id(n: u128) -> SandboxId {
    SandboxId::new(tenant("tenant01"), n, tag(0))
}

fn caller() -> TenantCaller {
    TenantCaller {
        tenant: tenant("tenant01"),
        epoch: 1,
        policy: Arc::new(policy("tenant01", 1, false)),
    }
}

struct Fixture {
    world: Arc<World>,
    lister: Lister,
    /// How long ago each node was heard; one that is not here never was.
    silent: Mutex<BTreeMap<String, Duration>>,
}

const LOST_AFTER: Duration = Duration::from_secs(600);

/// Registers the first `nodes` nodes of the cell, as the `read`th reading of the registry.
fn register(table: &NodeTable, nodes: usize, read: u64) {
    let nodes = (0..nodes)
        .map(|n| node_record(&name(n), instance(n), tag(n).as_str(), &origin(n)))
        .collect();
    table.install(
        NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: read,
            nodes,
        },
        read_at(read),
    );
}

fn fixture(nodes: usize) -> Fixture {
    let world = Arc::new(World::default());
    let mut admissions = NodeAdmissions::new();
    for node in 0..nodes {
        admissions.admit(
            NodeId::parse(&name(node)).unwrap(),
            instance(node),
            Arc::from("control-0123456789abcdef"),
        );
        world.nodes.lock().insert(origin(node), BTreeMap::new());
    }
    let admissions = Arc::new(admissions);
    let table = Arc::new(NodeTable::new());
    table.set_admissions(Arc::clone(&admissions));
    register(&table, nodes, 1);
    let client = Arc::new(NodeClient::new(world.clone(), admissions));
    let store = Arc::new(StoreClient::new(
        world.clone(),
        STORE,
        Arc::from("store-token-0123456789"),
    ));
    let derived = Derived::new(
        Arc::new(AnyBackend::Memory(MemoryBackend::new(0))),
        DerivedConfig::api_server("test"),
    )
    .unwrap();
    let facts = Arc::new(FactPlane::new(
        None,
        "replica-0",
        Arc::clone(&table),
        Arc::clone(&client),
        Arc::clone(&store),
        Arc::new(derived),
        Arc::new(SystemClock::new()),
    ));
    let settings = ListSettings {
        concurrency: 64,
        deadline: Duration::from_secs(2),
        lost_after: LOST_AFTER,
    };
    Fixture {
        world,
        lister: Lister::new(table, client, store, facts, settings),
        silent: Mutex::default(),
    }
}

fn limit(limit: u32) -> ListQuery {
    ListQuery {
        limit: Some(limit),
        ..ListQuery::default()
    }
}

impl Fixture {
    async fn list(&self, query: ListQuery) -> Result<public::SandboxList> {
        let silent_for = |node: &NodeEntry| {
            let silent = self.silent.lock();
            silent.get(node.node_id.as_str()).copied()
        };
        self.lister.list(&caller(), query, &silent_for).await
    }

    async fn page(&self, query: ListQuery) -> public::SandboxList {
        self.list(query).await.unwrap()
    }

    /// Whether a list that may leave out lost nodes alone is refused.
    async fn is_refused(&self) -> bool {
        let query = ListQuery {
            gaps: Gaps::Lost,
            ..ListQuery::default()
        };
        let error = match self.list(query).await {
            Ok(page) => {
                assert_eq!(ids(&page), [id(1)]);
                return false;
            }
            Err(error) => error,
        };
        assert_eq!(
            error.public_code(agentrun_error::OperationKind::Other),
            PublicCode::OwnerUnavailable
        );
        true
    }

    /// Every page of a walk.
    async fn walk(&self, mut query: ListQuery) -> Vec<public::SandboxList> {
        let mut pages = Vec::new();
        loop {
            let page = self.page(query.clone()).await;
            query.cursor.clone_from(&page.next_cursor);
            pages.push(page);
            if query.cursor.is_none() {
                return pages;
            }
        }
    }
}

fn ids(page: &public::SandboxList) -> Vec<SandboxId> {
    page.sandboxes
        .iter()
        .map(|s| SandboxId::parse(&s.sandbox_id).unwrap())
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever the cell and the page size, a walk gives each sandbox once, in one order.
    #[test]
    fn a_walk_gives_each_sandbox_once_in_the_order_of_the_ids(
        nodes in 1_usize..12,
        limit in 1_u32..20,
        placed in proptest::collection::btree_map(1_u128..500, (0_usize..13, any::<bool>()), 0..80),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let f = fixture(nodes);
            for (n, (node, twice)) in &placed {
                if *node < nodes {
                    f.world.run(*node, id(*n), 0);
                }
                // On a node past the last one it is archived; `twice` leaves it in both places.
                if *node >= nodes || *twice {
                    f.world.archive(id(*n), 0, &[]);
                }
            }
            f.world.run(0, SandboxId::new(tenant("tenant02"), 7, tag(0)), 0);
            let pages = f.walk(super::tests::limit(limit)).await;
            let all: Vec<SandboxId> = pages.iter().flat_map(ids).collect();
            let truth: Vec<SandboxId> = placed.keys().map(|n| id(*n)).collect();
            assert_eq!(all, truth);
            let full = pages.len().saturating_sub(1);
            assert!(pages[..full].iter().all(|p| p.sandboxes.len() == limit as usize));
            assert!(f.world.calls().0 <= nodes * pages.len());
        });
    }
}

#[tokio::test(start_paused = true)]
async fn a_large_cell_costs_one_page_and_a_short_cursor() {
    let f = fixture(1_000);
    for n in 0..5 {
        f.world.run(900, id(n), 0);
    }
    let page = f.page(ListQuery::default()).await;
    assert_eq!((page.sandboxes.len(), page.next_cursor), (5, None));
    assert_eq!(f.world.calls(), (1_000, 1));
    for n in 5..200 {
        f.world.run(n as usize, id(n), 0);
    }
    for page in f.walk(limit(60)).await {
        assert!(page.next_cursor.is_none_or(|cursor| cursor.len() < 128));
    }
}

#[tokio::test(start_paused = true)]
async fn hung_nodes_cost_one_deadline_and_are_asked_again() {
    let f = fixture(300);
    for n in 0..300_usize {
        f.world.run(n, id(n as u128), 0);
        if n < 200 {
            f.world.hung.lock().insert(origin(n));
        }
    }
    let began = Instant::now();
    let page = f.page(limit(1_000)).await;
    assert!(
        began.elapsed() <= Duration::from_millis(2_100),
        "{:?}",
        began.elapsed()
    );
    // The hung nodes held every place, so a node behind them is unreached as well.
    assert!(page.unreached_nodes >= 200);
    assert!(
        !page.anchors_unread,
        "the archived ones are read in what is left"
    );
    let consistent = ListQuery {
        gaps: Gaps::None,
        ..limit(1_000)
    };
    let error = f.list(consistent.clone()).await.unwrap_err();
    assert_eq!(
        error.public_code(agentrun_error::OperationKind::Other),
        PublicCode::OwnerUnavailable
    );
    f.world.hung.lock().clear();
    let page = f.page(consistent).await;
    assert_eq!((page.sandboxes.len(), page.unreached_nodes), (300, 0));
}

#[tokio::test(start_paused = true)]
async fn a_node_that_is_slow_once_is_asked_by_the_next_page() {
    let f = fixture(2);
    for n in [1, 3, 5] {
        f.world.run(0, id(n), 0);
    }
    f.world.run(1, id(4), 0);
    f.world.hung.lock().insert(origin(1));
    let first = f.page(limit(2)).await;
    assert_eq!(
        (ids(&first), first.unreached_nodes),
        (vec![id(1), id(3)], 1)
    );
    f.world.hung.lock().clear();
    let next = ListQuery {
        cursor: first.next_cursor,
        ..limit(2)
    };
    let second = f.page(next).await;
    assert_eq!(
        (ids(&second), second.unreached_nodes),
        (vec![id(4), id(5)], 0)
    );
}

#[tokio::test(start_paused = true)]
async fn a_cell_that_does_not_answer_ends_the_list() {
    let f = fixture(3);
    f.world.hung.lock().extend((0..3).map(origin));
    let page = f.page(ListQuery::default()).await;
    assert!(page.sandboxes.is_empty() && page.next_cursor.is_none());
    assert_eq!(page.unreached_nodes, 3);
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_that_moves_between_two_pages_is_given_once() {
    let f = fixture(2);
    for n in 1..=4 {
        f.world.run(1, id(n), 0);
    }
    let first = f.page(limit(2)).await;
    for n in [1, 4] {
        f.world
            .nodes
            .lock()
            .get_mut(&origin(1))
            .unwrap()
            .remove(&id(n));
        f.world.run(0, id(n), 1);
    }
    let next = ListQuery {
        cursor: first.next_cursor.clone(),
        ..limit(2)
    };
    let second = f.page(next).await;
    assert_eq!(ids(&first), [id(1), id(2)]);
    assert_eq!(ids(&second), [id(3), id(4)]);
}

#[tokio::test(start_paused = true)]
async fn of_two_records_of_one_sandbox_the_newer_run_is_given() {
    let f = fixture(2);
    // Archived, and its old node still holds the run.
    f.world.run(0, id(1), 0);
    f.world.archive(id(1), 0, &[]);
    // Restored while the page was read: the anchor's answer is the older one.
    f.world.run(1, id(2), 1);
    f.world.archive(id(2), 0, &[]);
    // Restored elsewhere: its first node came back with the run the restore superseded.
    f.world.run(0, id(3), 0);
    f.world.run(1, id(3), 1);
    // Archived after its node was asked.
    f.world.run(0, id(4), 0);
    *f.world.archive_late.lock() = Some(id(4));
    let page = f.page(ListQuery::default()).await;
    let seen: Vec<(bool, Option<&str>)> = page
        .sandboxes
        .iter()
        .map(|s| (s.archived, s.labels.get("node").map(String::as_str)))
        .collect();
    let on_second = (false, Some("node1"));
    assert_eq!(seen, [(true, None), on_second, on_second, (true, None)]);
}

#[tokio::test(start_paused = true)]
async fn labels_that_few_archived_sandboxes_bear_leave_no_page_empty() {
    let f = fixture(1);
    for n in 0..2_500 {
        let wanted = if n == 2_400 { "yes" } else { "no" };
        f.world.archive(id(n), 0, &[("wanted", wanted)]);
    }
    let query = ListQuery {
        labels: vec![("wanted".to_owned(), "yes".to_owned())],
        ..limit(100)
    };
    let page = f.page(query.clone()).await;
    assert_eq!((ids(&page), page.next_cursor), (vec![id(2_400)], None));
    assert_eq!(f.world.calls(), (1, 3));
    // A store that takes 900 ms an answer: the page ends in time, where its reading stood.
    *f.world.latency.lock() = Duration::from_millis(900);
    let began = Instant::now();
    let page = f.page(query.clone()).await;
    assert!(began.elapsed() <= Duration::from_secs(2));
    assert!(page.sandboxes.is_empty() && !page.anchors_unread);
    let rest = f
        .walk(ListQuery {
            cursor: page.next_cursor,
            ..query
        })
        .await;
    assert_eq!(rest.iter().flat_map(ids).collect::<Vec<_>>(), [id(2_400)]);
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_away_leaves_the_running_ones() {
    let f = fixture(1);
    f.world.run(0, id(1), 0);
    f.world.hung.lock().insert(STORE.to_owned());
    let page = f.page(ListQuery::default()).await;
    assert_eq!((page.sandboxes.len(), page.anchors_unread), (1, true));
    // A list of running sandboxes needs no anchor.
    let running = ListQuery {
        states: vec![public::SandboxState::Running],
        gaps: Gaps::None,
        ..ListQuery::default()
    };
    let page = f.page(running).await;
    assert_eq!((page.sandboxes.len(), page.anchors_unread), (1, false));
}

#[tokio::test(start_paused = true)]
async fn a_record_that_does_not_read_is_left_out_and_ends_no_walk() {
    let f = fixture(1);
    for n in 1..=3 {
        f.world.run(0, id(n), 0);
    }
    // Idle stock is no sandbox of the tenant's to show.
    {
        let mut nodes = f.world.nodes.lock();
        let rows = nodes.get_mut(&origin(0)).unwrap();
        rows.get_mut(&id(2)).unwrap().state = NodeSandboxLifecycle::Warm;
    }
    let pages = f.walk(limit(1)).await;
    let given: Vec<SandboxId> = pages.iter().flat_map(ids).collect();
    assert_eq!((given, pages.len()), (vec![id(1), id(3)], 3));
}

#[tokio::test(start_paused = true)]
async fn a_cursor_of_no_list_of_the_caller_is_refused_and_asks_no_node() {
    let f = fixture(1);
    let other = SandboxId::new(tenant("tenant02"), 1, tag(0));
    let old = B64.encode(r#"{"nodes":{"node0":null},"anchors_after":null,"anchors_done":true}"#);
    for cursor in [
        String::new(),
        "garbage".to_owned(),
        encode_cursor(&other),
        id(1).to_string(),
        old,
    ] {
        let query = ListQuery {
            cursor: Some(cursor),
            ..ListQuery::default()
        };
        let error = f.list(query).await.unwrap_err();
        assert_eq!(
            error.public_code(agentrun_error::OperationKind::Other),
            PublicCode::InvalidRequest
        );
    }
    assert_eq!(f.world.calls(), (0, 0));
}

/// Who lists to clean up, or to find a sandbox again, reads a page as all there is. Past the time at which
/// the sandboxes of a silent node read as lost, one dead node ends no list any more, and costs none its
/// deadline.
#[tokio::test(start_paused = true)]
async fn a_list_is_whole_but_for_the_nodes_that_are_lost() {
    let f = fixture(2);
    f.world.run(0, id(1), 0);
    f.world.run(1, id(2), 0);
    f.world.hung.lock().insert(origin(1));
    let silent = |secs| f.silent.lock().insert(name(1), Duration::from_secs(secs));
    silent(10);
    assert!(f.is_refused().await);
    let page = f.page(ListQuery::default()).await;
    assert_eq!((ids(&page), page.unreached_nodes), (vec![id(1)], 1));
    silent(601);
    f.world.calls();
    let began = Instant::now();
    assert!(!f.is_refused().await);
    let page = f.page(ListQuery::default()).await;
    assert_eq!((ids(&page), page.unreached_nodes), (vec![id(1)], 1));
    assert_eq!(began.elapsed(), Duration::ZERO);
    // The archived sandboxes are no node's.
    f.world.hung.lock().insert(STORE.to_owned());
    assert!(f.is_refused().await);
}

/// A replica that has just begun, or that holds no channel to any node, does not know that one is lost.
#[tokio::test(start_paused = true)]
async fn a_node_that_was_never_heard_is_asked_whatever_the_time() {
    let f = fixture(2);
    f.world.run(0, id(1), 0);
    f.world.hung.lock().insert(origin(1));
    assert!(f.is_refused().await);
    tokio::time::advance(LOST_AFTER).await;
    f.world.calls();
    assert!(!f.is_refused().await);
    assert_eq!(f.world.calls().0, 1, "the node that answers was asked");
}

/// Its own time counts, and not the replica's: a node that has just come may hold a sandbox already.
#[tokio::test(start_paused = true)]
async fn a_node_that_came_late_is_not_lost_yet() {
    let f = fixture(2);
    f.world.run(0, id(1), 0);
    register(&f.lister.nodes, 1, 2);
    tokio::time::advance(LOST_AFTER * 2).await;
    f.world.hung.lock().insert(origin(1));
    assert!(!f.is_refused().await);
    register(&f.lister.nodes, 2, 3);
    assert!(f.is_refused().await);
    // The registry read again brings no new node.
    tokio::time::advance(LOST_AFTER).await;
    register(&f.lister.nodes, 2, 4);
    assert!(!f.is_refused().await);
}
