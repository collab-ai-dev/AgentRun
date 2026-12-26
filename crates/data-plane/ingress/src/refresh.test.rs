use std::sync::atomic::AtomicUsize;

use agentrun_identity::{NodeTag, RequestId, SandboxId, TenantId};
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneOwner};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::owners::{Attempts, Candidate, LookupSettings, TableAnswer};

const A: &str = "http://10.0.0.1:8443";
const B: &str = "http://10.0.0.2:8443";
const C: &str = "http://10.0.0.3:8443";

/// Tags and origins.
type Nodes = Vec<(&'static str, &'static str)>;

/// API servers that each answer a table of their own, or nothing, and name one owner.
#[derive(Default)]
struct Servers {
    tables: Mutex<Vec<Option<Nodes>>>,
    asked: Mutex<Vec<usize>>,
    owner: Mutex<Option<&'static str>>,
    questions: AtomicUsize,
    /// Whether a read of the table never ends.
    hangs: bool,
}

impl Servers {
    fn new(tables: Vec<Option<Nodes>>) -> Arc<Self> {
        Arc::new(Servers {
            tables: Mutex::new(tables),
            ..Servers::default()
        })
    }

    fn serve(&self, server: usize, table: Option<Nodes>) {
        self.tables.lock()[server] = table;
    }
}

impl ControlPlane for Servers {
    fn endpoints(&self) -> usize {
        self.tables.lock().len()
    }

    async fn node_table(&self, passed: &[usize]) -> Result<TableAnswer, ApiError> {
        if self.hangs {
            std::future::pending::<()>().await;
        }
        let tables = self.tables.lock();
        for (endpoint, table) in tables.iter().enumerate() {
            if passed.contains(&endpoint) {
                continue;
            }
            self.asked.lock().push(endpoint);
            if let Some(nodes) = table {
                let nodes = nodes
                    .iter()
                    .map(|(tag, origin)| {
                        DataPlaneNode::new((*tag).to_owned(), (*origin).to_owned())
                    })
                    .collect();
                return Ok(TableAnswer {
                    table: DataPlaneNodeTable::new(nodes),
                    endpoint,
                });
            }
        }
        Err(ApiError::unavailable("down"))
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        _not_here: &[NodeTag],
        _request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        self.questions.fetch_add(1, Ordering::SeqCst);
        match *self.owner.lock() {
            Some(origin) => Ok(DataPlaneOwner::new(sandbox.to_string(), origin.to_owned())),
            None => Err(ApiError::unavailable("down")),
        }
    }
}

fn lookup(servers: &Arc<Servers>) -> Arc<OwnerLookup<Servers>> {
    Arc::new(OwnerLookup::new(
        Arc::clone(servers),
        LookupSettings {
            route_cache_entries: 1_024,
            refresh_period: Duration::from_secs(30),
            unknown_tag_refresh: Duration::from_secs(1),
        },
        None,
    ))
}

fn sandbox(tag: &str) -> SandboxId {
    SandboxId::new(
        TenantId::parse("t0a1b2c3").unwrap(),
        7,
        NodeTag::parse(tag).unwrap(),
    )
}

/// A route to `origin` for a sandbox born on node A.
async fn moved(lookup: &OwnerLookup<Servers>, servers: &Servers, origin: &'static str) {
    *servers.owner.lock() = Some(origin);
    let mut attempts = Attempts::default();
    attempts.not_here(&Arc::from(A));
    lookup.next(&sandbox("nodeaaaa"), &attempts).await;
    assert_eq!(lookup.cached_routes(), 1);
}

#[tokio::test]
async fn a_node_that_leaves_the_table_takes_its_routes_with_it() {
    let both = vec![("nodeaaaa", A), ("nodebbbb", B)];
    let servers = Servers::new(vec![Some(both.clone())]);
    let lookup = lookup(&servers);
    lookup.refresh().await.unwrap();
    moved(&lookup, &servers, B).await;
    lookup.refresh().await.unwrap();
    assert_eq!(lookup.cached_routes(), 1, "an equal table changes nothing");

    servers.serve(0, Some(vec![("nodeaaaa", A)]));
    lookup.refresh().await.unwrap();
    assert_eq!(lookup.cached_routes(), 0);
    let asked = servers.questions.load(Ordering::SeqCst);
    let mut attempts = Attempts::default();
    attempts.not_here(&Arc::from(A));
    lookup.next(&sandbox("nodeaaaa"), &attempts).await;
    assert_eq!(servers.questions.load(Ordering::SeqCst), asked + 1);

    // That question had an old view and named the withdrawn node again: its route goes with the
    // second refresh that does not list the node.
    assert_eq!(lookup.cached_routes(), 1);
    lookup.refresh().await.unwrap();
    assert_eq!(lookup.cached_routes(), 1);
    lookup.refresh().await.unwrap();
    assert_eq!(lookup.cached_routes(), 0);
}

#[tokio::test]
async fn a_route_to_a_node_that_just_joined_stays() {
    let servers = Servers::new(vec![Some(vec![("nodeaaaa", A), ("nodebbbb", B)])]);
    let lookup = lookup(&servers);
    lookup.refresh().await.unwrap();
    moved(&lookup, &servers, C).await;
    lookup.refresh().await.unwrap();
    assert_eq!(lookup.cached_routes(), 1, "the table does not list it yet");
    servers.serve(
        0,
        Some(vec![("nodeaaaa", A), ("nodebbbb", B), ("nodecccc", C)]),
    );
    for _ in 0..3 {
        lookup.refresh().await.unwrap();
        assert_eq!(lookup.cached_routes(), 1);
    }
}

#[tokio::test]
async fn an_empty_answer_needs_a_second_api_server() {
    let nodes = vec![("nodeaaaa", A), ("nodebbbb", B), ("nodecccc", C)];
    let servers = Servers::new(vec![Some(nodes.clone()), None]);
    let lookup = lookup(&servers);
    assert_eq!(lookup.refresh().await.unwrap(), 3);
    servers.serve(0, Some(Vec::new()));
    for _ in 0..4 {
        lookup.refresh().await.unwrap_err();
        assert_eq!(lookup.table().unwrap().len(), 3, "nobody else confirms it");
    }
    servers.serve(1, Some(nodes));
    assert_eq!(lookup.refresh().await.unwrap(), 3);
    servers.serve(1, Some(Vec::new()));
    assert_eq!(lookup.refresh().await.unwrap(), 0);
    assert!(lookup.table().unwrap().is_empty());
}

#[tokio::test]
async fn one_api_server_repeats_an_empty_answer_before_it_is_believed() {
    let servers = Servers::new(vec![Some(vec![("nodeaaaa", A)])]);
    let lookup = lookup(&servers);
    lookup.refresh().await.unwrap();
    servers.serve(0, Some(Vec::new()));
    assert_eq!(lookup.refresh().await.unwrap(), 1);
    assert_eq!(lookup.refresh().await.unwrap(), 1);
    assert_eq!(lookup.refresh().await.unwrap(), 0);
}

async fn until(what: &str, mut holds: impl FnMut() -> bool) {
    for _ in 0..500 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen");
}

#[tokio::test]
async fn the_table_is_kept_when_it_changes_only() {
    use std::os::unix::fs::MetadataExt;

    let dir = tempfile::tempdir().unwrap();
    let file = NodeTableFile::new(dir.path().join("state").join("nodes.json"));
    let servers = Servers::new(vec![Some(vec![("nodeaaaa", A), ("nodebbbb", B)])]);
    let lookup = lookup(&servers);
    let (stop, stopped) = watch::channel(false);
    let task = tokio::spawn(file.clone().keep(lookup.tables(), stopped));
    lookup.refresh().await.unwrap();
    until("the first write", || file.load().is_some()).await;
    let inode = || std::fs::metadata(file.path()).unwrap().ino();
    let first = inode();
    // The same nodes in another order are no news.
    servers.serve(0, Some(vec![("nodebbbb", B), ("nodeaaaa", A)]));
    lookup.refresh().await.unwrap();
    servers.serve(0, Some(vec![("nodeaaaa", A)]));
    let held = lookup.table().unwrap();
    assert_eq!((inode(), held.len()), (first, 2));
    lookup.refresh().await.unwrap();
    until("the second write", || file.load().unwrap().len() == 1).await;
    // A process that starts while no API server answers routes by it.
    let restarted = OwnerLookup::new(Servers::new(vec![None]), lookup.settings(), file.load());
    assert!(restarted.ready());
    assert_eq!(
        restarted
            .next(&sandbox("nodeaaaa"), &Attempts::default())
            .await,
        Candidate::Owner {
            origin: Arc::from(A),
            source: crate::metrics::LookupSource::Tag
        }
    );
    stop.send(true).unwrap();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_hundred_unknown_tags_in_one_interval_read_the_table_once() {
    let servers = Servers::new(vec![Some(vec![("nodeaaaa", A)])]);
    let lookup = lookup(&servers);
    *servers.owner.lock() = Some(B);
    let (stop, stopped) = watch::channel(false);
    let task = tokio::spawn(Arc::clone(&lookup).run_refresh(stopped));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(servers.asked.lock().len(), 1);
    for n in 0..100 {
        let sandbox = SandboxId::new(
            TenantId::parse("t0a1b2c3").unwrap(),
            n,
            NodeTag::parse("nodebbbb").unwrap(),
        );
        lookup.next(&sandbox, &Attempts::default()).await;
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(1_400)).await;
    let asked = servers.asked.lock().len();
    // The first at once, and one for all that came until its second was over.
    assert!(
        (2..=3).contains(&asked),
        "{asked} reads for 100 unknown tags"
    );
    stop.send(true).unwrap();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_replica_without_a_table_asks_again_within_a_second() {
    let servers = Servers::new(vec![None]);
    let lookup = lookup(&servers);
    let (stop, stopped) = watch::channel(false);
    let task = tokio::spawn(Arc::clone(&lookup).run_refresh(stopped));
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!lookup.ready());
    let asked = servers.asked.lock().len();
    assert!((4..=20).contains(&asked), "{asked} questions in 3 s");
    servers.serve(0, Some(vec![("nodeaaaa", A)]));
    tokio::time::sleep(Duration::from_millis(1_501)).await;
    assert!(lookup.ready());

    // With a table, a failure waits for the period like a success. The table came within the last
    // 1.5 s, and the period is 30 to 33 s.
    servers.serve(0, None);
    let asked = servers.asked.lock().len();
    tokio::time::sleep(Duration::from_secs(28)).await;
    assert_eq!(servers.asked.lock().len(), asked);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(servers.asked.lock().len(), asked + 1);
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(servers.asked.lock().len(), asked + 1);
    // An unknown tag does not.
    lookup.refresh_wanted().notify_one();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(servers.asked.lock().len(), asked + 2);
    stop.send(true).unwrap();
    task.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_stop_does_not_wait_for_a_refresh() {
    let servers = Arc::new(Servers {
        hangs: true,
        ..Servers::default()
    });
    let (stop, stopped) = watch::channel(false);
    let task = tokio::spawn(lookup(&servers).run_refresh(stopped));
    tokio::time::sleep(Duration::from_secs(1)).await;
    stop.send(true).unwrap();
    tokio::time::timeout(Duration::from_millis(50), task)
        .await
        .unwrap()
        .unwrap();
}

/// A tunnel to a node that somebody controls ends with the node's place in the cell, once a second
/// API server has no such node either.
#[tokio::test(start_paused = true)]
async fn the_tunnels_to_a_withdrawn_node_end() {
    let both = || Some(vec![("nodeaaaa", A), ("nodebbbb", B)]);
    let one = || Some(vec![("nodeaaaa", A)]);
    let servers = Servers::new(vec![both(), both()]);
    let lookup = lookup(&servers);
    lookup.refresh().await.unwrap();
    let (to_a, to_b) = (CancellationToken::new(), CancellationToken::new());
    let _a = lookup.streams().open(&Arc::from(A), to_a.clone());
    let _b = lookup.streams().open(&Arc::from(B), to_b.clone());

    // Away for one refresh and back again.
    servers.serve(0, one());
    lookup.refresh().await.unwrap();
    servers.serve(0, both());
    tokio::time::advance(Duration::from_secs(30)).await;
    lookup.refresh().await.unwrap();
    // One API server with an older view.
    servers.serve(0, one());
    for _ in 0..4 {
        lookup.refresh().await.unwrap();
        tokio::time::advance(Duration::from_secs(30)).await;
    }
    assert!(!to_b.is_cancelled());

    servers.serve(1, one());
    lookup.refresh().await.unwrap();
    assert!(to_b.is_cancelled());
    assert!(!to_a.is_cancelled());
}
