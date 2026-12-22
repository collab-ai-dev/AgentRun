use agentrun_fact_wire::FactPayload;

use super::*;
use crate::testkit;

#[test]
fn the_system_clock_reads_unix_milliseconds() {
    let before = SystemClock.now();
    let after = SystemClock.now();
    assert!(after >= before);
    // Later than 2024-01-01.
    assert!(before.0 > 1_704_067_200_000);
}

#[test]
fn a_worker_config_starts_at_the_defaults() {
    let scheduler = SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let config = WorkerConfig::new(scheduler, DomainId::default_domain());
    assert_eq!(config.settings, PlacementSettings::default());
    assert_eq!(config.supervise_every, Duration::from_secs(1));
}

#[test]
fn a_take_sees_the_stock_of_its_own_tenant_on_nodes_that_can_serve_it() {
    let node = testkit::key("node-0", 1);
    let mut view = testkit::open_view(2, 0, UnixMs(0));
    view.apply(&node, &testkit::stock_report(2, 0, "k1", 20), UnixMs(0))
        .unwrap();
    let held = |view: &NodeView, tenant, at| warm_held(view, testkit::tenant(tenant), UnixMs(at));
    let stock = WarmHeld {
        node: node.clone(),
        key: "k1".to_owned(),
        ready: 20,
        creating: 0,
    };
    assert_eq!(held(&view, 0, 1), std::slice::from_ref(&stock));
    // Another tenant's take sees none of it, under the same key neither.
    assert!(held(&view, 1, 1).is_empty());
    // Three silent beats end a node's liveness, whether or not a round ran.
    assert_eq!(held(&view, 0, 14_999), [stock]);
    assert!(held(&view, 0, 15_001).is_empty());

    let mut draining = view.clone();
    let mut report = testkit::full_report(3, 1, &[], &[]);
    report.host = Some(testkit::host(true));
    report.warm = None;
    draining
        .apply(&node, &FactPayload::state(report), UnixMs(1))
        .unwrap();
    assert!(held(&draining, 0, 1).is_empty());

    let mut left = view.clone();
    left.set_membership([testkit::key("node-1", 1)].into());
    assert!(held(&left, 0, 1).is_empty());

    view.detach(&node);
    assert!(held(&view, 0, 1).is_empty());
}

#[test]
fn a_take_is_counted_once_whichever_of_its_answer_and_its_report_comes_first() {
    let mut view = testkit::open_view(1, 0, UnixMs(0));
    let node = testkit::key("node-0", 1);
    let claims = InFlightClaims::new();
    let key = (testkit::tenant(0), WarmKeyText::parse("k1").unwrap());
    let held = WarmHeld {
        node: node.clone(),
        key: "k1".to_owned(),
        ready: 2,
        creating: 0,
    };
    view.apply(&node, &testkit::stock_report(2, 0, "k1", 2), UnixMs(1))
        .unwrap();
    count_take(&view, &claims, testkit::tenant(0), &held, UnixMs(2));
    assert_eq!(claims.stock_taken(&node, &key, UnixMs(2)), 1);
    // Another tenant's stock of the same key text is not what was taken.
    count_take(&view, &claims, testkit::tenant(1), &held, UnixMs(2));
    assert_eq!(claims.stock_taken(&node, &key, UnixMs(2)), 1);
    claims.settle_takes(&node, 3);
    assert_eq!(claims.stock_taken(&node, &key, UnixMs(2)), 0);

    // The node's report of a take overtook its answer: the stock it states is short already.
    view.apply(&node, &testkit::stock_report(3, 0, "k1", 1), UnixMs(3))
        .unwrap();
    count_take(&view, &claims, testkit::tenant(0), &held, UnixMs(4));
    assert_eq!(claims.stock_taken(&node, &key, UnixMs(4)), 0);
}

#[tokio::test]
async fn a_task_that_dies_tells_the_engine_what_it_started_with_and_one_that_ends_tells_once() {
    let (results, mut heard) = mpsc::unbounded_channel();
    let turned = |operation| {
        Turned::Event(Box::new(NodeEvent::Query {
            node: testkit::key("node-0", 1),
            operation,
            answer: Ok(None),
        }))
    };
    let ending = |operation| Ending {
        results: results.clone(),
        turned: Some(turned(operation)),
    };
    let told = |turned: Turned| match turned {
        Turned::Event(event) => match *event {
            NodeEvent::Query { operation, .. } => operation,
            other => panic!("{other:?}"),
        },
        Turned::Result(result) => panic!("{result:?}"),
    };
    let (first, second) = (OperationId::new_create(), OperationId::new_create());
    let dies = ending(first);
    let died = tokio::spawn(async move {
        let _dies = dies;
        panic!("a defect of the dispatch");
    })
    .await;
    assert!(died.unwrap_err().is_panic());
    assert_eq!(told(heard.recv().await.unwrap()), first);
    let mut ends = ending(first);
    ends.with(turned(second));
    drop(ends);
    assert_eq!(told(heard.recv().await.unwrap()), second);
    assert!(heard.try_recv().is_err());
}

#[test]
fn a_wait_is_closed_by_its_own_dispatch_and_found_by_its_nodes() {
    let (node, other) = (testkit::key("node-0", 1), testkit::key("node-1", 1));
    let operation = OperationId::new_create();
    let mut routes = Routes::default();
    let route = |dispatch, nodes: &[&NodeKey]| {
        let (sender, receiver) = mpsc::channel(1);
        let nodes = nodes.iter().map(|node| (*node).clone()).collect();
        (
            Route {
                dispatch,
                nodes,
                sender,
            },
            receiver,
        )
    };
    let (first, _first) = route(1, &[&node]);
    routes.open(operation, first);
    let (second, mut hears) = route(2, &[&other]);
    routes.open(operation, second);
    // The first wait's end does not close the second.
    routes.close(operation, Some(1));
    routes.channel_ended(&node);
    assert!(hears.try_recv().is_err());
    routes.channel_ended(&other);
    assert!(matches!(
        hears.try_recv(),
        Ok(TicketEvent::Heard(WaitEvent::ChannelEnded { .. }))
    ));
    // A full mailbox answers the event back: its offer is declined, not lost.
    assert!(routes.send(operation, TicketEvent::Abort).is_none());
    assert!(routes.send(operation, TicketEvent::Abort).is_some());
    routes.close(operation, Some(2));
    assert!(routes.waits.is_empty() && routes.at_node.is_empty());
}

/// A dialer that reaches no node.
struct Nowhere;

impl NodeDialer for Nowhere {
    type Service = agentrun_tls::GrpcChannel<tonic::body::Body>;

    async fn dial(
        &self,
        target: &NodeTarget,
    ) -> std::result::Result<Self::Service, agentrun_error::BoxError> {
        let error = ChannelEndedSnafu {
            node: target.key.to_string(),
        };
        Err(agentrun_error::BoxError::new(error.build()))
    }
}

struct Nobody;

impl Membership for Nobody {
    fn admitted(&self) -> Vec<NodeTarget> {
        Vec::new()
    }
}

impl Keyring for Nobody {
    fn control_token(&self, _: &NodeKey) -> Option<String> {
        None
    }
}

fn parts() -> (WorkerConfig, WorkerParts<Nowhere>) {
    let scheduler = SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let parts = WorkerParts {
        dialer: Nowhere,
        keyring: Arc::new(Nobody),
        membership: Arc::new(Nobody),
        clock: Arc::new(SystemClock),
        strays: None,
    };
    (
        WorkerConfig::new(scheduler, DomainId::default_domain()),
        parts,
    )
}

fn create(now: UnixMs) -> PlaceRequest {
    PlaceRequest {
        operation: OperationId::new_create(),
        tenant: testkit::tenant(0),
        arrival: now,
        not_after: now.plus(60_000),
        request: agentrun_scheduling::ResourceVector::of(&[("sandbox", 1), ("memory", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: agentrun_scheduling::PlacementConstraints::default(),
        workload: Vec::new(),
        kind: crate::engine::CreateKind::Create { stock: None },
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn callers_and_handlers_wait_for_nobody_who_holds_the_view() {
    let (config, parts) = parts();
    let worker = Arc::new(PlacementWorker::start(config, parts).unwrap());
    let held = worker.shared.view.lock();
    let (done, finished) = std::sync::mpsc::channel();
    let handler = {
        let worker = Arc::clone(&worker);
        std::thread::spawn(move || {
            let node = testkit::key("node-0", 1);
            worker
                .set_terms(testkit::tenant(0), TenantTerms::default())
                .unwrap();
            assert!(worker.submit(create(SystemClock.now())).is_ok());
            assert!(worker.node_facts().is_empty());
            assert!(worker.range_inventories().is_empty());
            assert!(worker.operator_drain(&node).is_none());
            assert!(!worker.is_ready());
            done.send(()).unwrap();
        })
    };
    let answered = finished.recv_timeout(Duration::from_secs(10));
    drop(held);
    handler.join().unwrap();
    answered.expect("a call waited for the view");
}

#[tokio::test]
async fn a_worker_whose_engine_ended_is_not_ready_and_takes_no_create() {
    let (config, parts) = parts();
    let mut worker = PlacementWorker::start(config, parts).unwrap();
    let (waiter, _guard) = worker.submit(create(SystemClock.now())).unwrap();
    worker.shared.published.live.store(1, Ordering::Release);
    assert!(worker.is_ready());
    let engine = worker.tasks.remove(0);
    engine.abort();
    assert!(engine.await.unwrap_err().is_cancelled());
    assert!(!worker.is_ready());
    assert!(waiter.await.is_err(), "whoever waited is told");
    let refused = worker.place(create(SystemClock.now())).await.unwrap_err();
    assert_eq!(
        refused.reason,
        Reason::Unplaced(agentrun_scheduling::Unplaced::NoCapacity)
    );
}

#[tokio::test]
async fn a_dispatch_that_sends_nothing_holds_no_room() {
    // Its caller left while the node was chosen, or its node has no channel any more.
    for left in [true, false] {
        let (config, parts) = parts();
        let mut engine =
            PlacementEngine::new(config.settings, config.scheduler, config.domain.clone()).unwrap();
        let (shared, mut heard, _) = Shared::new(config, parts);
        let now = UnixMs(10);
        *shared.view.lock() = testkit::open_view(1, 0, now).into_view();
        let request = create(now);
        let operation = request.operation;
        let _waits = shared
            .door
            .submit(Create::new(request, now).unwrap())
            .unwrap();
        for created in shared.door.take().creates {
            engine.enter(created, now);
        }
        shared.view.with(|view| {
            let mut ctx = Context {
                view,
                board: &shared.board,
                claims: &shared.claims,
            };
            engine.round(&mut ctx, now).unwrap();
        });
        let Some(Effect::Dispatch(order)) = engine.take_effects().pop() else {
            panic!("no dispatch");
        };
        if left {
            shared.door.leave(operation, Left::Cancelled);
        }
        dispatch(Arc::clone(&shared), *order).await;
        let Ok(Turned::Result(result)) = heard.try_recv() else {
            panic!("nothing told");
        };
        assert!(
            matches!(
                *result,
                DispatchResult::Unsent {
                    why: Unsent::Requeue(Requeue::ChannelEnded),
                    ..
                }
            ),
            "{result:?}"
        );
        assert!(heard.try_recv().is_err(), "told once");
        assert_eq!(shared.claims.count(&testkit::key("node-0", 1)), 0);
    }
}
