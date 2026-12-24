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
        queue_until: UnixMs(u64::MAX),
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
    let told = waiter.await.expect("whoever waited is told").unwrap_err();
    assert!(told.leaves_no_sandbox(), "nothing was sent for it");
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
                takes: &shared.takes,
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

#[tokio::test]
async fn a_round_waits_while_too_many_answers_do_also_those_still_in_the_channel() {
    const SHARE: usize = MAX_ANSWERS_PER_TURN;
    let (config, parts) = parts();
    let mut engine =
        PlacementEngine::new(config.settings, config.scheduler, config.domain.clone()).unwrap();
    // No task runs: the test turns the engine itself.
    let (shared, results, _waiting) = Shared::new(config, parts);
    let mut answers = Answers {
        results,
        taken: VecDeque::new(),
    };
    for _ in 0..4 * SHARE + 1 {
        let answer = Turned::Event(Box::new(NodeEvent::Query {
            node: testkit::key("node-0", 1),
            operation: OperationId::new_create(),
            answer: Ok(None),
        }));
        assert!(shared.results.send(answer).is_ok());
    }
    let mut turned = |left: usize| {
        let mut last = UnixMs(0);
        answers.hear();
        assert_eq!(answers.waiting(), left);
        let wake = Wake {
            tick: true,
            arrival: false,
        };
        turn(&shared, &mut engine, &mut answers, &mut last, wake);
        last > UnixMs(0)
    };
    // More than the bound still wait after each of three turns; after the fourth only one does.
    assert!(!turned(4 * SHARE + 1));
    assert!(!turned(3 * SHARE + 1));
    assert!(!turned(2 * SHARE + 1));
    assert!(turned(SHARE + 1));
    assert!(turned(1));
}
