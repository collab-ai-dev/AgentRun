use super::*;
use crate::MemoryBackend;

const NOW: i64 = 1_000_000;

fn counter() -> (Arc<MemoryBackend>, QuotaCounter<MemoryBackend>) {
    let backend = Arc::new(MemoryBackend::new(NOW));
    let counter = QuotaCounter::new(Arc::clone(&backend), DerivedConfig::api_server("cp")).unwrap();
    (backend, counter)
}

fn counts(tenant: &str, n: u64) -> BTreeMap<String, u64> {
    [(tenant.to_owned(), n)].into_iter().collect()
}

#[tokio::test]
async fn an_acquire_charges_within_the_limit_and_its_margin() {
    let (backend, quota) = counter();
    assert_eq!(quota.key("t1"), "cp:quota:t1");
    assert_eq!(
        quota.acquire("t1", 2, 1).await.unwrap(),
        Acquire::Granted { used: 1 }
    );
    assert_eq!(
        quota.acquire("t1", 2, 1).await.unwrap(),
        Acquire::Granted { used: 2 }
    );
    assert_eq!(
        quota.acquire("t1", 2, 1).await.unwrap(),
        Acquire::Granted { used: 3 }
    );
    assert_eq!(quota.acquire("t1", 2, 1).await.unwrap(), Acquire::Full);
    assert_eq!(backend.quota("cp:quota:t1").unwrap().used, 3);
    // Another tenant has a counter of its own.
    assert_eq!(
        quota.acquire("t2", 1, 0).await.unwrap(),
        Acquire::Granted { used: 1 }
    );
    // A release gives one charge back, and never goes below zero.
    assert_eq!(quota.release("t1").await.unwrap(), 2);
    assert_eq!(
        quota.acquire("t1", 2, 1).await.unwrap(),
        Acquire::Granted { used: 3 }
    );
    assert_eq!(quota.release("t3").await.unwrap(), 0);
}

#[tokio::test]
async fn a_zero_limit_refuses_every_create() {
    let (_, quota) = counter();
    assert_eq!(quota.acquire("t1", 0, 0).await.unwrap(), Acquire::Full);
}

#[tokio::test]
async fn a_reconcile_overwrites_under_its_fence() {
    let (backend, quota) = counter();
    for _ in 0..4 {
        quota.acquire("t1", 10, 0).await.unwrap();
    }
    assert!(
        quota
            .reconcile(&counts("t1", 1), 2, NOW + 15_000)
            .await
            .unwrap()
    );
    assert_eq!(
        backend.quota("cp:quota:t1"),
        Some(crate::QuotaRecord { used: 1, fence: 2 })
    );
    assert!(
        quota
            .reconcile(&counts("t1", 5), 2, NOW + 15_000)
            .await
            .unwrap()
    );
    assert_eq!(backend.quota("cp:quota:t1").unwrap().used, 5);
    // An acquire after a reconcile counts from the reconciled count.
    assert_eq!(
        quota.acquire("t1", 10, 0).await.unwrap(),
        Acquire::Granted { used: 6 }
    );
}

#[tokio::test]
async fn an_older_fence_is_refused_and_stops_the_round() {
    let (backend, quota) = counter();
    assert!(
        quota
            .reconcile(&counts("t1", 3), 5, NOW + 15_000)
            .await
            .unwrap()
    );
    let both: BTreeMap<String, u64> = [("t1".to_owned(), 9), ("t2".to_owned(), 9)]
        .into_iter()
        .collect();
    assert!(!quota.reconcile(&both, 4, NOW + 15_000).await.unwrap());
    assert_eq!(
        backend.quota("cp:quota:t1"),
        Some(crate::QuotaRecord { used: 3, fence: 5 })
    );
    assert_eq!(backend.quota("cp:quota:t2"), None);
}

#[tokio::test]
async fn a_tenure_within_five_seconds_of_its_end_is_refused() {
    let (backend, quota) = counter();
    assert!(
        !quota
            .reconcile(&counts("t1", 3), 1, NOW + 4_999)
            .await
            .unwrap()
    );
    assert_eq!(backend.quota("cp:quota:t1").unwrap_or_default().used, 0);
    assert!(
        quota
            .reconcile(&counts("t1", 3), 1, NOW + 5_000)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_failed_call_is_an_error_the_caller_degrades_by() {
    let (backend, quota) = counter();
    backend.fail_next(1);
    assert!(quota.acquire("t1", 1, 0).await.unwrap_err().retryable());
}
