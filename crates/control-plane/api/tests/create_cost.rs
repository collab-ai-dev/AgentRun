//! What a create costs an API server beside its placement: everything from the request's bytes to
//! the answer's, less the time the placement step held it. A measurement, not a check.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::derived::AnyBackend;
use agentrun_cp_api::placement::Placer;
use agentrun_cp_api::server::{ApiServer, Parts};
use agentrun_cp_api::transport::BoxFuture;
use agentrun_cp_placement::delivered::Delivery;
use agentrun_cp_placement::engine::PlaceRequest;
use agentrun_cp_placement::nodes::NodeList;
use agentrun_identity::TenantId;
use agentrun_scheduling::{NodeKey, TenantTerms};
use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

/// The creates of one figure, after as many tenths to warm up.
const CREATES: usize = 2_000;

/// The fake placement step over a view of many nodes, which it hands out as the real one does:
/// without copying it.
#[derive(Debug)]
struct AtOnce {
    step: Arc<FakePlacer>,
    nodes: NodeList,
    held_ns: Arc<AtomicU64>,
}

impl Placer for AtOnce {
    fn place(&self, request: PlaceRequest, wait: Duration) -> BoxFuture<'_, Delivery> {
        Box::pin(async move {
            let began = Instant::now();
            let delivery = self.step.place(request, wait).await;
            self.step.requests.lock().clear();
            let held = u64::try_from(began.elapsed().as_nanos()).unwrap();
            self.held_ns.fetch_add(held, Ordering::Relaxed);
            delivery
        })
    }

    fn is_ready(&self) -> bool {
        true
    }

    fn turns(&self) -> bool {
        true
    }

    fn set_terms(&self, terms: &[(TenantId, TenantTerms)]) -> agentrun_cp_api::Result<()> {
        self.step.set_terms(terms)
    }

    fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        self.step.operator_drain(node)
    }

    fn node_facts(&self) -> NodeList {
        self.nodes.clone()
    }
}

/// An API server of `cell` whose placement step sees `nodes` nodes.
async fn replica(cell: &Cell, nodes: usize, held_ns: &Arc<AtomicU64>) -> Router {
    let more = (0..nodes - cell.nodes.len()).map(|n| {
        let node = FakeNode::new(
            u128::try_from(n).unwrap() + 100,
            &format!("node-{n}"),
            &format!("n{n:07}"),
        );
        stated(&node, 1 << 20)
    });
    let real = cell.nodes.iter().map(|node| stated(node, 1 << 20));
    let placer = AtOnce {
        step: Arc::clone(&cell.placer),
        nodes: real.chain(more).collect(),
        held_ns: Arc::clone(held_ns),
    };
    let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let parts = Parts {
        transport: Arc::new(cell.transport.clone()),
        clock: Arc::new(agentrun_cp_api::clock::SystemClock::new()),
        registry: &REGISTRY,
        secrets: Arc::new(cell.secrets.clone()),
        derived: AnyBackend::Memory(cell.derived.clone()),
        facts: None,
        nodes: Arc::default(),
        placer: Box::new(move |_, _, _| Ok(Arc::new(placer) as Arc<dyn Placer>)),
    };
    let server = ApiServer::boot(config, parts).await.unwrap();
    for node in &cell.nodes {
        let (path, token) = ("/internal/v1/nodes/register", &node.identity_token);
        let body = Some(node.registration());
        let reply = call_at(&server.router(), Method::POST, path, Some(token), body, &[]).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    }
    server.router()
}

/// The time of one create of `body` in microseconds, less what the placement step held: the
/// median and the 99th percentile.
async fn cost(router: &Router, held_ns: &AtomicU64, body: &Value) -> (f64, f64) {
    let mut own = Vec::with_capacity(CREATES);
    for n in 0..CREATES + CREATES / 10 {
        let before = held_ns.load(Ordering::Relaxed);
        let began = Instant::now();
        let (path, token) = ("/v1/sandboxes", Some(TENANT_TOKEN));
        let reply = call_at(router, Method::POST, path, token, Some(body.clone()), &[]).await;
        let whole = began.elapsed();
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        let held = Duration::from_nanos(held_ns.load(Ordering::Relaxed) - before);
        if n >= CREATES / 10 {
            own.push((whole - held).as_secs_f64() * 1e6);
        }
    }
    own.sort_by(f64::total_cmp);
    (own[CREATES / 2], own[CREATES * 99 / 100])
}

#[tokio::test]
#[ignore = "a measurement: run it alone, with --release --ignored --nocapture"]
async fn the_cost_of_a_create_beside_its_placement() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    let checkpoint = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    prepare(&cell.store, owner, &version, checkpoint).await;
    let named = format!("{owner}/python");
    let boot = json!({"source": {"kind": "boot", "template": "base"}});
    let registered = json!({"source": {"kind": "boot", "template": named}});
    let restore = json!({
        "source": {"kind": "restore", "from": {"kind": "startup"}, "template": named}
    });
    println!("{CREATES} creates one after another; the median and the 99th percentile, in us");
    println!(
        "| Nodes | A boot of the node file's template | A boot of a version | A startup restore |"
    );
    println!("|---|---|---|---|");
    for nodes in [10, 1_000, 5_000] {
        let held_ns = Arc::new(AtomicU64::new(0));
        let router = replica(&cell, nodes, &held_ns).await;
        let mut row = format!("| {nodes} |");
        for body in [&boot, &registered, &restore] {
            let (median, high) = cost(&router, &held_ns, body).await;
            row.push_str(&format!(" {median:.0} (p99 {high:.0}) |"));
        }
        println!("{row}");
    }
}
