use std::collections::BTreeMap;

use agentrun_identity::{NodeTag, TenantId};
use serde_json::json;

use super::*;
use crate::clock::{Clock, SystemClock};
use crate::nodes::NodeAdmissions;
use crate::registry::ReadStart;
use crate::testkit::{Scripted, error_body, node_record};

struct Fixture {
    runs: Arc<ObsoleteRuns>,
    table: Arc<NodeTable>,
    scripted: Arc<Scripted>,
    read_again: Arc<Mutex<Vec<NodeId>>>,
    tasks: JoinSet<()>,
}

/// A replica that may call `nodes` nodes, `node1` and so on.
fn fixture(nodes: u8) -> Fixture {
    let scripted = Arc::new(Scripted::default());
    let table = Arc::new(NodeTable::new());
    let client = Arc::new(NodeClient::new(scripted.clone(), Arc::default()));
    let mut admissions = NodeAdmissions::new();
    let records: Vec<_> = (1..=nodes)
        .map(|n| {
            let instance = Uuid::from_bytes(u128::from(n).to_be_bytes());
            let (name, tag) = (format!("node{n}"), format!("node{n:04}"));
            node_record(&name, instance, &tag, &format!("http://node{n}"))
        })
        .collect();
    for record in &records {
        admissions.admit(
            NodeId::parse(&record.instance.node_id).unwrap(),
            record.instance.instance_uid,
            Arc::from("control-0123456789abcdef"),
        );
    }
    let admissions = Arc::new(admissions);
    client.set_admissions(Arc::clone(&admissions));
    table.set_admissions(admissions);
    let snapshot = internal::NodeRegistrySnapshot {
        epoch: "e".to_owned(),
        revision: 1,
        nodes: records,
    };
    table.install(snapshot, ReadStart::now(&SystemClock::new() as &dyn Clock));
    Fixture {
        runs: Arc::new(ObsoleteRuns::new(client, Arc::clone(&table))),
        table,
        scripted,
        read_again: Arc::default(),
        tasks: JoinSet::new(),
    }
}

impl Fixture {
    fn start(&mut self) {
        let (runs, told) = (Arc::clone(&self.runs), Arc::clone(&self.read_again));
        (self.tasks).spawn(async move { runs.end_them(|node| told.lock().push(node)).await });
    }

    fn node(&self, n: u8) -> Arc<NodeEntry> {
        let id = NodeId::parse(&format!("node{n}")).unwrap();
        Arc::clone(self.table.view().get(&id).unwrap())
    }

    fn run(&self, n: u8, sandbox: u128) -> ObsoleteRun {
        let tenant = TenantId::parse("tenant01").unwrap();
        ObsoleteRun {
            node: self.node(n),
            sandbox: SandboxId::new(tenant, sandbox, NodeTag::parse("node0001").unwrap()),
            tenancy: 1,
            execution: Uuid::from_bytes(sandbox.to_be_bytes()),
            why: Superseded::ByTenancy,
        }
    }

    /// What node `n` answers to each discard of `run`.
    fn answers(&self, n: u8, run: &ObsoleteRun, status: u16, body: serde_json::Value) {
        let path = path_of(run);
        let origin = self.node(n).control_origin.clone();
        self.scripted.answer(&origin, "POST", &path, status, body);
    }

    fn asked(&self, n: u8, run: &ObsoleteRun) -> usize {
        let origin = self.node(n).control_origin.clone();
        self.scripted.count(&origin, "POST", &path_of(run))
    }

    fn waiting(&self) -> usize {
        self.runs.held.lock().known.len()
    }
}

fn path_of(run: &ObsoleteRun) -> String {
    format!(
        "/internal/v1/sandboxes/{}:discard-superseded-run",
        run.sandbox
    )
}

#[tokio::test(start_paused = true)]
async fn a_run_is_named_to_its_node_exactly_and_once() {
    let mut f = fixture(1);
    let run = f.run(1, 7);
    f.answers(1, &run, 200, json!({"outcome": "discarded"}));
    f.runs.offer(run.clone());
    f.runs.offer(run.clone());
    f.start();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(f.asked(1, &run), 1);
    assert_eq!(f.waiting(), 0);
    let origin = f.node(1).control_origin.clone();
    let sent = f.scripted.last_body(&origin, "POST", &path_of(&run));
    let expected = json!({
        "instance_uid": f.node(1).instance, "tenancy": "1", "execution_id": run.execution
    });
    assert_eq!(sent, Some(expected));
}

/// The node had the sandbox back before its older run was ended, and has lost it once more. Were
/// the newer run taken for the older one, nobody would end it.
#[tokio::test(start_paused = true)]
async fn a_newer_run_of_a_sandbox_takes_the_place_of_the_older_one() {
    let mut f = fixture(1);
    let at = |tenancy: u64| ObsoleteRun {
        tenancy,
        execution: Uuid::from_bytes(u128::from(tenancy).to_be_bytes()),
        ..f.run(1, 7)
    };
    let [older, newer, newest] = [3, 4, 5].map(at);
    f.answers(1, &older, 200, json!({"outcome": "discarded"}));
    for run in [&older, &newer, &older] {
        f.runs.offer(run.clone());
    }
    assert_eq!(f.runs.held.lock().queue.len(), 1, "one waits");
    let origin = f.node(1).control_origin.clone();
    f.scripted.slow(&origin, Duration::from_secs(1));
    f.start();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let named = |f: &Fixture| {
        let sent = f.scripted.last_body(&origin, "POST", &path_of(&older));
        sent.unwrap()["tenancy"].clone()
    };
    assert_eq!((f.asked(1, &older), named(&f)), (1, json!("4")));
    // The call that ends it is under way as the next one is found.
    f.runs.offer(newest);
    f.runs.offer(newer.clone());
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!((f.asked(1, &older), named(&f)), (2, json!("5")));
    assert_eq!(f.waiting(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_node_that_hangs_holds_up_no_other() {
    let mut f = fixture(10);
    // Node 1 answers nothing at all: each call to it lasts its whole deadline.
    for sandbox in 0..20 {
        f.runs.offer(f.run(1, sandbox));
    }
    let hangs = f.node(1).control_origin.clone();
    f.scripted.slow(&hangs, Duration::from_secs(3_600));
    let mut others = BTreeMap::new();
    for n in 2..=10 {
        let run = f.run(n, 100 + u128::from(n));
        f.answers(n, &run, 200, json!({"outcome": "discarded"}));
        f.runs.offer(run.clone());
        others.insert(n, run);
    }
    f.start();
    tokio::time::sleep(Duration::from_secs(2)).await;
    for (n, run) in &others {
        assert_eq!(f.asked(*n, run), 1, "node {n}");
    }
    // Its runs are not asked for one after the other: the roster will show what it still holds.
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert_eq!(f.waiting(), 0);
    assert_eq!(f.read_again.lock().clone(), [f.node(1).node_id.clone()]);
}

#[tokio::test(start_paused = true)]
async fn a_node_that_fails_again_and_again_waits_longer_each_time() {
    let mut f = fixture(1);
    let run = f.run(1, 7);
    f.answers(1, &run, 503, error_body("owner_unavailable"));
    f.start();
    let began = Instant::now();
    let mut waits = Vec::new();
    for _ in 0..8 {
        f.runs.offer(run.clone());
        let asked = Instant::now();
        let before = f.read_again.lock().len();
        while f.read_again.lock().len() == before {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        waits.push(asked.elapsed().as_secs());
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60], "{:?}", began.elapsed());
    // Once it answers, it starts over.
    f.answers(1, &run, 200, json!({"outcome": "already_ended"}));
    f.runs.offer(run.clone());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(f.runs.held.lock().dirty.is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_finds_no_room_is_found_again() {
    let f = fixture(1);
    for sandbox in 0..5_000 {
        f.runs.offer(f.run(1, sandbox));
    }
    assert_eq!(f.waiting(), WAITING_MAX);
    let held = f.runs.held.lock();
    assert!(held.dirty.contains_key(&f.node(1).node_id));
}

#[tokio::test(start_paused = true)]
async fn a_run_of_an_incarnation_that_is_gone_is_over() {
    let mut f = fixture(1);
    let run = f.run(1, 7);
    let none = internal::NodeRegistrySnapshot {
        epoch: "e".to_owned(),
        revision: 2,
        nodes: Vec::new(),
    };
    f.runs.offer(run.clone());
    f.table
        .install(none, ReadStart::now(&SystemClock::new() as &dyn Clock));
    f.start();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(f.waiting(), 0);
    assert!(f.read_again.lock().is_empty());
}
