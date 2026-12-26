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

/// Two tenants that hold `n` each.
fn two(n: u64) -> BTreeMap<String, u64> {
    [("t1".to_owned(), n), ("t2".to_owned(), n)].into()
}

#[tokio::test]
async fn an_acquire_charges_within_the_limit_and_its_margin() {
    let (backend, quota) = counter();
    assert_eq!(quota.key("t1"), "cp:quota:t1");
    assert_eq!(
        quota.acquire("t1", 2, 1, 1, 0).await.unwrap(),
        Acquire::Granted { used: 1 }
    );
    assert_eq!(
        quota.acquire("t1", 2, 1, 1, 0).await.unwrap(),
        Acquire::Granted { used: 2 }
    );
    assert_eq!(
        quota.acquire("t1", 2, 1, 1, 0).await.unwrap(),
        Acquire::Granted { used: 3 }
    );
    assert_eq!(
        quota.acquire("t1", 2, 1, 1, 0).await.unwrap(),
        Acquire::Full
    );
    assert_eq!(backend.quota("cp:quota:t1").unwrap().used, 3);
    // Another tenant has a counter of its own.
    assert_eq!(
        quota.acquire("t2", 1, 0, 1, 0).await.unwrap(),
        Acquire::Granted { used: 1 }
    );
    // A release gives one charge back, and never goes below zero.
    assert_eq!(quota.give_back("t1", 1).await.unwrap(), 2);
    assert_eq!(
        quota.acquire("t1", 2, 1, 1, 0).await.unwrap(),
        Acquire::Granted { used: 3 }
    );
    assert_eq!(quota.give_back("t3", 1).await.unwrap(), 0);
}

#[tokio::test]
async fn a_zero_limit_refuses_every_create() {
    let (_, quota) = counter();
    assert_eq!(
        quota.acquire("t1", 0, 0, 1, 0).await.unwrap(),
        Acquire::Full
    );
}

#[tokio::test]
async fn a_reconcile_overwrites_under_its_fence() {
    let (backend, quota) = counter();
    for _ in 0..4 {
        quota.acquire("t1", 10, 0, 1, 0).await.unwrap();
    }
    assert!(
        quota
            .reconcile(&counts("t1", 1), 2, NOW + 15_000, 60_000)
            .await
            .unwrap()
    );
    assert_eq!(
        backend.quota("cp:quota:t1"),
        Some(crate::QuotaRecord { used: 1, fence: 2 })
    );
    assert!(
        quota
            .reconcile(&counts("t1", 5), 2, NOW + 15_000, 60_000)
            .await
            .unwrap()
    );
    assert_eq!(backend.quota("cp:quota:t1").unwrap().used, 5);
    // An acquire after a reconcile counts from the reconciled count.
    assert_eq!(
        quota.acquire("t1", 10, 0, 1, 0).await.unwrap(),
        Acquire::Granted { used: 6 }
    );
}

#[tokio::test]
async fn an_older_fence_changes_no_counter_the_newer_one_wrote() {
    let (backend, quota) = counter();
    assert!(
        quota
            .reconcile(&two(3), 5, NOW + 15_000, 60_000)
            .await
            .unwrap()
    );
    let both = two(9);
    assert!(
        !quota
            .reconcile(&both, 4, NOW + 15_000, 60_000)
            .await
            .unwrap()
    );
    for tenant in ["t1", "t2"] {
        assert_eq!(
            backend.quota(&quota.key(tenant)),
            Some(crate::QuotaRecord { used: 3, fence: 5 })
        );
    }
}

#[tokio::test]
async fn a_tenure_within_five_seconds_of_its_end_is_refused() {
    let (backend, quota) = counter();
    assert!(
        !quota
            .reconcile(&counts("t1", 3), 1, NOW + 4_999, 60_000)
            .await
            .unwrap()
    );
    assert_eq!(backend.quota("cp:quota:t1").unwrap_or_default().used, 0);
    assert!(
        quota
            .reconcile(&counts("t1", 3), 1, NOW + 5_000, 60_000)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_failed_call_is_an_error_the_caller_degrades_by() {
    let (backend, quota) = counter();
    backend.fail_next(1);
    assert!(
        quota
            .acquire("t1", 1, 0, 1, 0)
            .await
            .unwrap_err()
            .retryable()
    );
}

#[tokio::test]
async fn charges_are_taken_together_or_not_at_all() {
    let (backend, quota) = counter();
    let used = || backend.quota("cp:quota:t1").unwrap().used;
    assert_eq!(
        quota.acquire("t1", 9, 1, 8, 0).await.unwrap(),
        Acquire::Granted { used: 8 }
    );
    assert_eq!(
        quota.acquire("t1", 9, 1, 3, 0).await.unwrap(),
        Acquire::Full
    );
    assert_eq!(used(), 8);
    // What the caller owes the counter makes room, and is given back though there is none.
    assert_eq!(
        quota.acquire("t1", 9, 1, 3, 1).await.unwrap(),
        Acquire::Granted { used: 10 }
    );
    assert_eq!(
        quota.acquire("t1", 9, 1, 5, 2).await.unwrap(),
        Acquire::Full
    );
    assert_eq!(used(), 8);
    assert_eq!(quota.give_back("t1", 20).await.unwrap(), 0);
}

#[tokio::test]
async fn a_full_counter_that_nobody_corrects_says_so() {
    let (backend, quota) = counter();
    quota.acquire("t1", 1, 0, 1, 0).await.unwrap();
    // A new counter is right for a while: it counted from the first charge.
    backend.advance(60_000);
    assert_eq!(
        quota.acquire("t1", 1, 0, 1, 0).await.unwrap(),
        Acquire::Full
    );
    backend.advance(1);
    assert_eq!(
        quota.acquire("t1", 1, 0, 1, 0).await.unwrap(),
        Acquire::Uncounted
    );
    // Room is room, whoever counted.
    assert_eq!(
        quota.acquire("t1", 2, 0, 1, 0).await.unwrap(),
        Acquire::Granted { used: 2 }
    );
    // A reconcile makes it believed again, for the time it names.
    let now = NOW + 60_001;
    assert!(
        quota
            .reconcile(&counts("t1", 1), 1, now + 15_000, 90_000)
            .await
            .unwrap()
    );
    backend.advance(90_000);
    assert_eq!(
        quota.acquire("t1", 1, 0, 1, 0).await.unwrap(),
        Acquire::Full
    );
}

#[tokio::test]
async fn a_counter_nobody_writes_leaves_after_an_hour() {
    let (backend, quota) = counter();
    quota.acquire("t1", 1, 0, 1, 0).await.unwrap();
    backend.advance(3_600_000);
    assert_eq!(backend.quota("cp:quota:t1"), None);
    // A return finds none and makes none; an acquire starts it again.
    assert_eq!(quota.give_back("t1", 1).await.unwrap(), 0);
    assert_eq!(backend.quota("cp:quota:t1"), None);
    assert_eq!(
        quota.acquire("t1", 1, 0, 1, 0).await.unwrap(),
        Acquire::Granted { used: 1 }
    );
}

#[tokio::test]
async fn a_round_goes_in_batches_and_a_failed_one_is_sent_again() {
    let (backend, quota) = counter();
    let many: BTreeMap<String, u64> = (0..=RECONCILE_BATCH)
        .map(|n| (format!("t{n:04}"), 1))
        .collect();
    let round = || quota.reconcile(&many, 1, NOW + 15_000, 60_000);
    backend.fail_next(1);
    assert!(round().await.unwrap());
    assert_eq!(backend.quota("cp:quota:t0000").unwrap().used, 1);
    assert_eq!(
        backend.quota(&quota.key(&format!("t{RECONCILE_BATCH:04}"))),
        Some(crate::QuotaRecord { used: 1, fence: 1 })
    );
    backend.fail_next(2);
    assert!(round().await.is_err());
}
