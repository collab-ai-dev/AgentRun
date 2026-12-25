use std::sync::Arc;

use agentrun_cp_derived::{DerivedConfig, MemoryBackend};

use super::*;
use crate::exec::poll_once;

#[test]
fn a_reconcile_is_written_and_recorded() {
    let backend = Arc::new(MemoryBackend::new(0));
    let counter =
        QuotaCounter::new(Arc::clone(&backend), DerivedConfig::admin_worker("sim")).unwrap();
    let log = QuotaLog::default();
    let clock = SimClock::new();
    let sink = SimQuotaSink::new(counter, log.clone(), clock);
    let counts: BTreeMap<String, u64> = [("aaaaaaaa".to_owned(), 3)].into();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let _guard = runtime.enter();
    let applied = poll_once(sink.reconcile(&counts, 2, 60_000, 60_000))
        .unwrap()
        .unwrap();
    assert!(applied);
    assert_eq!(backend.quota("sim:quota:aaaaaaaa").unwrap().used, 3);
    // An older fence is refused, and recorded as not applied.
    let refused = poll_once(sink.reconcile(&counts, 1, 60_000, 60_000))
        .unwrap()
        .unwrap();
    assert!(!refused);
    let entries = log.entries();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].applied && !entries[1].applied);
    assert_eq!(log.last_applied().unwrap().fence, 2);
}
