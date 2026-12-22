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
fn an_operator_s_drain_is_read_only_from_a_node_s_live_stream() {
    let mut view = testkit::open_view(1, 0, UnixMs(0));
    let node = testkit::key("node-0", 1);
    assert_eq!(operator_drain(&view, &node), Some(false));

    let mut report = testkit::full_report(2, 1, &[], &[]);
    report.host = Some(testkit::host(true));
    view.apply(&node, &FactPayload::state(report), UnixMs(1))
        .unwrap();
    assert_eq!(operator_drain(&view, &node), Some(true));

    // A fence of the node's own closes its admission, and is no operator's drain.
    let mut fenced = testkit::full_report(3, 1, &[], &[]);
    let mut host = testkit::host(false);
    host.draining = true;
    fenced.host = Some(host);
    view.apply(&node, &FactPayload::state(fenced), UnixMs(2))
        .unwrap();
    assert_eq!(operator_drain(&view, &node), Some(false));

    // Another incarnation, and a node whose stream ended, state nothing.
    assert_eq!(operator_drain(&view, &testkit::key("node-0", 2)), None);
    view.detach(&node);
    assert_eq!(operator_drain(&view, &node), None);
}

#[test]
fn a_take_is_counted_once_whichever_of_its_answer_and_its_report_comes_first() {
    let mut view = testkit::open_view(1, 0, UnixMs(0));
    let node = testkit::key("node-0", 1);
    let claims = InFlightClaims::new();
    let key = WarmKeyText::parse("k1").unwrap();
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

#[test]
fn a_caller_that_stops_waiting_cancels_its_operation() {
    let (commands, mut received) = mpsc::unbounded_channel();
    let operation = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    drop(CancelOnDrop {
        operation,
        commands: commands.clone(),
        armed: true,
    });
    assert!(matches!(
        received.try_recv(),
        Ok(EngineCommand::Cancel(cancelled)) if cancelled == operation
    ));
    // A caller that got its answer cancels nothing.
    drop(CancelOnDrop {
        operation,
        commands,
        armed: false,
    });
    assert!(received.try_recv().is_err());
}
