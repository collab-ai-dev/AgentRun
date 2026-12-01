use super::*;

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
