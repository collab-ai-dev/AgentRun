use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_derived::{DerivedConfig, MemoryBackend, QuotaRecord};

use super::*;
use crate::testkit::T0;

fn counts(n: u64) -> BTreeMap<String, u64> {
    [("t1".to_owned(), n)].into_iter().collect()
}

fn sink() -> (Arc<MemoryBackend>, QuotaCounter<MemoryBackend>) {
    let backend = Arc::new(MemoryBackend::new(T0));
    let counter =
        QuotaCounter::new(Arc::clone(&backend), DerivedConfig::admin_worker("cp")).unwrap();
    (backend, counter)
}

async fn reconcile(sink: &impl QuotaSink, n: u64, fence: u64, until: i64) -> bool {
    sink.reconcile(&counts(n), fence, until, 60_000)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_derived_counter_is_the_sink_and_keeps_its_fence() {
    let (backend, q) = sink();
    assert!(reconcile(&q, 3, 2, T0 + 15_000).await);
    assert_eq!(
        backend.quota("cp:quota:t1"),
        Some(QuotaRecord { used: 3, fence: 2 })
    );
    assert!(!reconcile(&q, 9, 1, T0 + 15_000).await);
    assert!(!reconcile(&q, 9, 3, T0 + 4_999).await);
    assert_eq!(backend.quota("cp:quota:t1").unwrap().used, 3);
}
