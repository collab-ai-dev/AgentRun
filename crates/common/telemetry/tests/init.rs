#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_telemetry::{Error, LOG_EVENTS_DROPPED, LogStyle, LogWriter, init, start_log_writer};

#[test]
fn a_process_installs_one_subscriber() {
    let style = LogStyle::from_lookup(|_| None, false).unwrap();
    let guard = init("telemetry-test", "0.1.0", &style, LogWriter::Lossy).unwrap();
    tracing::info!("after init");
    let second = init("telemetry-test", "0.1.0", &style, LogWriter::Stderr);
    assert!(matches!(second, Err(Error::AlreadyInitialized { .. })));
    // Nothing is queued, and nothing lost, before the writer's thread starts.
    assert!(format!("{guard:?}").contains("lossy: true"));
    guard.flush();
    tracing::info!("straight to standard error");
    assert_eq!(LOG_EVENTS_DROPPED.value(), 0);
    start_log_writer().unwrap();
    start_log_writer().unwrap();
    tracing::info!("through the queue");
    assert_eq!(LOG_EVENTS_DROPPED.value(), 0);
    guard.flush();
    // Events after the writer stopped are dropped and counted, never waited for.
    tracing::warn!("after the writer stopped");
    assert!(LOG_EVENTS_DROPPED.value() >= 1);
}
