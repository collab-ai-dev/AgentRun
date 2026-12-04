#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_telemetry::{Error, LOG_EVENTS_DROPPED, LogStyle, LogWriter, init};

#[test]
fn a_process_installs_one_subscriber() {
    let style = LogStyle::from_lookup(|_| None, false).unwrap();
    let guard = init("telemetry-test", "0.1.0", &style, LogWriter::Lossy).unwrap();
    tracing::info!("after init");
    let second = init("telemetry-test", "0.1.0", &style, LogWriter::Stderr);
    assert!(matches!(second, Err(Error::AlreadyInitialized { .. })));
    guard.flush();
    // Events after the writer stopped are dropped and counted, never waited for.
    tracing::warn!("after the writer stopped");
    assert!(LOG_EVENTS_DROPPED.value() >= 1);
    assert!(format!("{guard:?}").contains("lossy: true"));
}
