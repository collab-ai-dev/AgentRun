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
    routes.close(operation, Some(2));
    assert!(routes.waits.is_empty() && routes.at_node.is_empty());
}

#[tokio::test]
async fn a_wait_whose_queue_is_full_hears_what_is_queued_and_its_end() {
    let node = testkit::key("node-0", 1);
    let operation = OperationId::new_create();
    let mut routes = Routes::default();
    let (sender, mut hears) = mpsc::channel(1);
    let route = Route {
        dispatch: 1,
        nodes: vec![node.clone()],
        sender,
    };
    routes.open(operation, route);
    let lost = PLACEMENT_METRICS.wait_events_lost_total.get(());
    assert!(routes.send(operation, TicketEvent::Abort).is_none());
    // The event is answered back: its offer is declined, not lost.
    assert!(routes.send(operation, TicketEvent::Abort).is_some());
    assert!(PLACEMENT_METRICS.wait_events_lost_total.get(()) > lost);
    assert!(routes.waits.is_empty() && routes.at_node.is_empty());
    // The wait cannot know what it missed, which may be its end: it waits no longer.
    assert!(matches!(hears.recv().await, Some(TicketEvent::Abort)));
    assert!(hears.recv().await.is_none());
    // The dispatch that closes its own wait then finds none.
    routes.close(operation, Some(1));
}

#[test]
fn a_node_has_so_many_tickets_of_one_replica_and_the_end_of_one_makes_a_place() {
    let (node, other) = (testkit::key("node-0", 1), testkit::key("node-1", 1));
    let mut routes = Routes::default();
    let route = |nodes: &[&NodeKey]| Route {
        dispatch: 1,
        nodes: nodes.iter().map(|node| (*node).clone()).collect(),
        sender: mpsc::channel(1).0,
    };
    let waiting: Vec<OperationId> = (0..TICKETS_AT_A_NODE)
        .map(|_| {
            let operation = OperationId::new_create();
            assert!(routes.open(operation, route(&[&node])).is_empty());
            operation
        })
        .collect();
    let late = OperationId::new_create();
    let full = routes.open(late, route(&[&node, &other]));
    assert_eq!(full, std::slice::from_ref(&node));
    assert_eq!(routes.at_node[&other].len(), 1);

    // The node ended the ticket of the first while its wait goes on, and the second's wait closed.
    routes.keep_at(waiting[0], 1, &[]);
    routes.close(waiting[1], Some(1));
    for _ in 0..2 {
        let next = OperationId::new_create();
        assert!(routes.open(next, route(&[&node])).is_empty());
    }
    let more = OperationId::new_create();
    assert_eq!(
        routes.open(more, route(&[&node])),
        std::slice::from_ref(&node)
    );
    // What an earlier dispatch says of its nodes takes no place from a later one.
    routes.keep_at(waiting[2], 0, &[]);
    assert!(routes.at_node[&node].contains(&waiting[2]));
}

/// What an operation's ticket at `node` says.
fn ticket(node: &NodeKey) -> Box<WaitTicket> {
    let request = create(UnixMs(10));
    Box::new(
        WaitTicket::new(agentrun_scheduling::WaitTicketParts {
            ticket_id: agentrun_identity::WaitTicketId::new_v7(),
            operation: request.operation,
            node: node.clone(),
            scheduler: scheduler(),
            tenant: request.tenant,
            domain: DomainId::default_domain(),
            generation: agentrun_scheduling::AdmissionGeneration::FIRST,
            not_after: request.not_after,
            arrival: request.arrival,
            request: request.request,
            meanings: Vec::new(),
            constraints: request.constraints,
            warm_key: None,
        })
        .unwrap(),
    )
}

#[tokio::test]
async fn a_node_that_reads_nothing_ends_no_channel_and_a_release_goes_before_the_tickets() {
    use agentrun_placement_wire::placement::v1::scheduler_frame::Payload;
    let node = testkit::key("node-0", 1);
    let mut session = ChannelSession::new(node.clone(), scheduler(), 1).unwrap();
    let hello = session.hello().sequence;
    let (tickets, tickets_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    let (releases, releases_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    let mailbox = Mailbox { tickets, releases };
    let mut outgoing = Outgoing {
        tickets: tickets_rx,
        releases: releases_rx,
        resync: false,
        release: None,
        ticket: None,
    };
    let (outbound, mut frames) = mpsc::channel(2);
    // More tickets than its queues hold: those past them are not sent, and nothing else happens.
    let burst = 2 * NODE_MAILBOX_CAPACITY;
    let mut queued = 0;
    for _ in 0..burst {
        queued += usize::from(mailbox.tickets.try_send(ticket(&node)).is_ok());
        let turn = outgoing.turn(&outbound, &mut session);
        if let Ok(turned) = tokio::time::timeout(Duration::from_micros(1), turn).await {
            assert!(turned.unwrap());
        }
    }
    assert!((NODE_MAILBOX_CAPACITY..burst).contains(&queued), "{queued}");

    // What gives room back and what asks for a report wait behind no ticket.
    let release = Release::Decline(
        OperationId::new_create(),
        agentrun_identity::OfferId::new_v7(),
    );
    mailbox.releases.try_send(release).unwrap();
    outgoing.resync = true;
    outgoing.hear().await;
    let sending = async {
        while !outgoing.is_empty() || !outgoing.tickets.is_empty() {
            assert!(outgoing.turn(&outbound, &mut session).await.unwrap());
        }
        drop(outbound);
    };
    let reading = async {
        let mut read = Vec::new();
        while let Some(frame) = frames.recv().await {
            read.push(frame);
        }
        read
    };
    let ((), read) = tokio::join!(sending, reading);
    assert_eq!(read.len(), queued + 2);
    // The node sees no gap for the tickets that were never sent.
    assert!(
        (hello + 1..)
            .zip(&read)
            .all(|(n, frame)| frame.sequence == n)
    );
    let place = |is: fn(&Payload) -> bool| {
        read.iter()
            .position(|frame| frame.payload.as_ref().is_some_and(is))
            .unwrap()
    };
    // Two frames were out already.
    assert_eq!(place(|payload| matches!(payload, Payload::Resync(_))), 2);
    assert_eq!(
        place(|payload| matches!(payload, Payload::DeclineOffer(_))),
        3
    );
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

fn scheduler() -> SchedulerInstanceId {
    SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap()
}

fn parts() -> (WorkerConfig, WorkerParts<Nowhere>) {
    let parts = WorkerParts {
        dialer: Nowhere,
        keyring: Arc::new(Nobody),
        membership: Arc::new(Nobody),
        clock: Arc::new(SystemClock),
        strays: None,
        stock_ends: None,
    };
    (
        WorkerConfig::new(scheduler(), DomainId::default_domain()),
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
async fn a_worker_one_of_whose_tasks_ended_is_not_ready_and_says_which() {
    let tasks = ["placement engine", "placement supervisor", "fact applier"];
    for (index, name) in tasks.into_iter().enumerate() {
        let (config, parts) = parts();
        let mut worker = PlacementWorker::start(config, parts).unwrap();
        let mut ended = Box::pin(worker.task_ended());
        worker.shared.published.live.store(1, Ordering::Release);
        assert!(worker.is_ready());
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut ended)
                .await
                .is_err()
        );
        worker.tasks.remove(index).abort();
        assert_eq!(ended.await, name);
        worker.shared.published.live.store(1, Ordering::Release);
        assert!(!worker.is_ready(), "{name}");
        // Whoever asks later is told too, and of the first one.
        assert_eq!(worker.task_ended().await, name);
    }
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
async fn a_channel_that_ends_takes_what_is_held_at_its_node_and_the_engine_hears_after() {
    let (config, parts) = parts();
    let (shared, mut heard, _) = Shared::new(config, parts);
    let node = testkit::key("node-0", 1);
    let now = UnixMs(10);
    *shared.view.lock() = testkit::open_view(1, 0, now).into_view();
    let held = Arc::new(agentrun_scheduling::ResourceVector::of(&[("memory", 1)]).unwrap());
    shared
        .claims
        .claim(&node, OperationId::new_create(), held, None, now);
    shared
        .board
        .weigh(&node, agentrun_scheduling::Answer::NoAnswer, &[], 0, now);
    close(&shared, &node);
    assert!(shared.claims.is_empty() && shared.board.is_empty());
    let Ok(Turned::Event(event)) = heard.try_recv() else {
        panic!("nothing told");
    };
    assert!(matches!(*event, NodeEvent::Detached { node: ended } if ended == node));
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
    // Only the first turn is woken by an arrival, and no tick comes: what wakes the engine then is
    // what the turn before left behind.
    let began = SystemClock.now().plus(3_600_000);
    let mut last;
    shared.door.arrival.notify_one();
    // More than the bound still wait after each of three turns; after the fourth only one does.
    for (left, admits) in [
        (4 * SHARE + 1, false),
        (3 * SHARE + 1, false),
        (2 * SHARE + 1, false),
        (SHARE + 1, true),
        (1, true),
    ] {
        answers.hear();
        assert_eq!(answers.waiting(), left);
        let arrival = shared.door.arrival.notified();
        let woken = tokio::time::timeout(Duration::from_secs(5), arrival).await;
        assert!(woken.is_ok(), "the engine sleeps on {left} answers");
        let wake = Wake {
            tick: false,
            arrival: true,
        };
        last = began;
        turn(&shared, &mut engine, &mut answers, &mut last, wake);
        assert_eq!(last != began, admits, "{left} answers wait");
    }
}
