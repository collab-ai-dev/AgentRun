use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Lock, ManualClock, Row, Value};
use crate::error::{ContendedSnafu, Refusal, StoreError, UnavailableSnafu, refuse};
use crate::schema::Table;

fn store(bounds: CallBounds) -> Store {
    let db = SqliteDatabase::open_in_memory(Arc::new(ManualClock::new(1))).unwrap();
    Store::new(Database::Sqlite(db), bounds)
}

fn tenant(id: &str) -> Row {
    Row::new(
        Table::Tenants,
        vec![
            Value::text(id),
            Value::text(id),
            Value::Int(0),
            Value::Int(0),
        ],
    )
    .unwrap()
}

#[test]
fn a_contended_transaction_runs_again_inside_the_call() {
    let store = store(CallBounds::default());
    let attempts = AtomicUsize::new(0);
    let result = store.call_blocking(Access::Write, &|tx| {
        tx.insert(&tenant("aaaaaaaa"))?;
        if attempts.fetch_add(1, Ordering::SeqCst) < 2 {
            return ContendedSnafu { reason: "planted" }.fail();
        }
        Ok(7)
    });
    assert_eq!(result.unwrap(), 7);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    // Each failed attempt rolled back: the row is there once.
    let n = store
        .call_blocking(Access::Read, &|tx| tx.count(Table::Tenants, &[]))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn a_call_gives_up_after_four_reruns() {
    let store = store(CallBounds::default());
    let attempts = AtomicUsize::new(0);
    let error = store
        .call_blocking(Access::Write, &|_tx| -> Result<()> {
            attempts.fetch_add(1, Ordering::SeqCst);
            UnavailableSnafu { reason: "planted" }.fail()
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::Unavailable { .. }));
    assert_eq!(attempts.load(Ordering::SeqCst), 1 + RERUNS as usize);
}

#[test]
fn a_refusal_and_a_timeout_are_not_run_again() {
    let store = store(CallBounds::default());
    let attempts = AtomicUsize::new(0);
    let error = store
        .call_blocking(Access::Write, &|_tx| -> Result<()> {
            attempts.fetch_add(1, Ordering::SeqCst);
            refuse(Refusal::Gone, "gone")
        })
        .unwrap_err();
    assert_eq!(error.refusal(), Some(Refusal::Gone));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    let attempts = AtomicUsize::new(0);
    let error = store
        .call_blocking(Access::Write, &|_tx| -> Result<()> {
            attempts.fetch_add(1, Ordering::SeqCst);
            crate::error::TimedOutSnafu { reason: "planted" }.fail()
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::TimedOut { .. }));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

/// Starts a call that holds its thread until `released`, and waits until it runs.
async fn hold_a_thread(
    store: &Store,
    released: &Arc<std::sync::atomic::AtomicBool>,
) -> tokio::task::JoinHandle<Result<u32>> {
    let entered = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let task = {
        let store = store.clone();
        let released = released.clone();
        let entered = entered.clone();
        tokio::spawn(async move {
            store
                .read(move |_tx| {
                    entered.store(true, Ordering::SeqCst);
                    while !released.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Ok(1)
                })
                .await
        })
    };
    while !entered.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    task
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_past_both_bounds_is_refused() {
    let store = store(CallBounds {
        call_threads: 1,
        call_queue: 0,
    });
    let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first = hold_a_thread(&store, &released).await;
    let refused = store.read(|_tx| Ok(3)).await.unwrap_err();
    assert!(
        matches!(refused, StoreError::Overloaded { .. }),
        "{refused:?}"
    );
    assert_eq!(refused.http_status(), 503);
    assert!(refused.retryable());
    released.store(true, Ordering::SeqCst);
    assert_eq!(first.await.unwrap().unwrap(), 1);
    // The bounds are free again.
    assert_eq!(store.read(|_tx| Ok(4)).await.unwrap(), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_call_waits_for_a_thread_and_runs() {
    let store = store(CallBounds {
        call_threads: 1,
        call_queue: 1,
    });
    let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first = hold_a_thread(&store, &released).await;
    let queued = {
        let store = store.clone();
        tokio::spawn(async move { store.read(|_tx| Ok(2)).await })
    };
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !queued.is_finished(),
        "the queued call holds no thread and waits"
    );
    released.store(true, Ordering::SeqCst);
    assert_eq!(first.await.unwrap().unwrap(), 1);
    assert_eq!(queued.await.unwrap().unwrap(), 2);
}

#[tokio::test]
async fn a_call_whose_thread_panicked_answers_retryable() {
    let store = store(CallBounds::default());
    let error = store
        .write(|tx| -> Result<()> {
            tx.insert(&tenant("aaaaaaaa"))?;
            panic!("planted");
        })
        .await
        .unwrap_err();
    assert!(matches!(error, StoreError::Panicked { .. }));
    assert!(error.retryable());
    // The store still serves, and the panicked write left nothing.
    let n = store
        .read(|tx| tx.count(Table::Tenants, &[]))
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn reads_and_writes_run_as_one_transaction_each() {
    let store = store(CallBounds::default());
    store
        .write(|tx| {
            tx.insert(&tenant("aaaaaaaa"))?;
            tx.insert(&tenant("bbbbbbbb"))
        })
        .await
        .unwrap();
    let rows = store
        .read(|tx| {
            assert_eq!(tx.access(), Access::Read);
            tx.get(Table::Tenants, &[Value::text("bbbbbbbb")], Lock::None)
        })
        .await
        .unwrap();
    assert!(rows.is_some());
    assert_eq!(store.bounds().call_threads, 16);
    assert_eq!(store.database().backend(), "sqlite");
}

#[test]
fn a_call_past_its_deadline_sends_nothing_and_runs_nothing_again() {
    let store = store(CallBounds::default());
    let running = |deadline| Running {
        store: &store,
        name: CallName::INTERNAL,
        deadline: Some(deadline),
    };
    let late = running(Instant::now());
    let error = late
        .transaction(Access::Write, &|tx| tx.insert(&tenant("aaaaaaaa")))
        .unwrap_err();
    assert!(matches!(error, StoreError::TimedOut { .. }), "{error:?}");
    // The time for a rerun is not there either.
    let soon = running(Instant::now() + FIRST_RERUN * 3);
    let attempts = AtomicUsize::new(0);
    let error = soon
        .transaction(Access::Write, &|_tx| -> Result<()> {
            attempts.fetch_add(1, Ordering::SeqCst);
            ContendedSnafu { reason: "planted" }.fail()
        })
        .unwrap_err();
    assert!(matches!(error, StoreError::Contended { .. }), "{error:?}");
    assert!(attempts.load(Ordering::SeqCst) <= 2);
    // The connection is free of the late transaction.
    let n = store
        .call_blocking(Access::Read, &|tx| tx.count(Table::Tenants, &[]))
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_caller_that_goes_away_leaves_its_place_when_its_call_ends() {
    let store = store(CallBounds {
        call_threads: 1,
        call_queue: 0,
    });
    let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first = hold_a_thread(&store, &released).await;
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    // Its transaction still runs, so its place is still taken.
    let refused = store.read(|_tx| Ok(3)).await.unwrap_err();
    assert!(matches!(refused, StoreError::Overloaded { .. }));
    released.store(true, Ordering::SeqCst);
    while store.read(|_tx| Ok(())).await.is_err() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_caller_that_goes_away_while_it_waits_gives_its_place_back() {
    let store = store(CallBounds {
        call_threads: 1,
        call_queue: 1,
    });
    let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first = hold_a_thread(&store, &released).await;
    let admitted = |n: usize| {
        let store = store.clone();
        async move {
            while store.inner.admitted.load(Ordering::SeqCst) != n {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    };
    let call = |answer: u32| {
        let store = store.clone();
        tokio::spawn(async move { store.read(move |_tx| Ok(answer)).await })
    };
    // One place that is not given back would refuse the next caller, and so would many.
    for _ in 0..3 {
        let given_up = call(2);
        admitted(2).await;
        given_up.abort();
        assert!(given_up.await.unwrap_err().is_cancelled());
        admitted(1).await;
    }
    let third = call(3);
    admitted(2).await;
    assert!(!third.is_finished());
    released.store(true, Ordering::SeqCst);
    assert_eq!(first.await.unwrap().unwrap(), 1);
    assert_eq!(third.await.unwrap().unwrap(), 3);
}

/// A call of the index that holds its thread until `released`; `running` counts those that hold one.
fn index_call(
    store: &Store,
    running: &Arc<AtomicUsize>,
    released: &Arc<std::sync::atomic::AtomicBool>,
) -> tokio::task::JoinHandle<Result<()>> {
    let (store, running, released) = (store.clone(), running.clone(), released.clone());
    tokio::spawn(async move {
        let name = CallName::INTERNAL;
        let job = move |_: &Running<'_>| {
            running.fetch_add(1, Ordering::SeqCst);
            while !released.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(())
        };
        store.work_in(CallClass::Index, name, job).await
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calls_of_the_index_hold_two_turns_whatever_comes() {
    let store = store(CallBounds {
        call_threads: 8,
        call_queue: 4,
    });
    let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let running = Arc::new(AtomicUsize::new(0));
    // As many as may run and wait, and more: those past the queue are refused at once.
    let calls: Vec<_> = (0..INDEX_THREADS + INDEX_QUEUE + 3)
        .map(|_| index_call(&store, &running, &released))
        .collect();
    let refused = |calls: &[tokio::task::JoinHandle<Result<()>>]| {
        calls.iter().filter(|call| call.is_finished()).count()
    };
    while running.load(Ordering::SeqCst) < INDEX_THREADS || refused(&calls) < 3 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // The store's other turns and its whole queue are there for the rest.
    let others: Vec<_> = (0..8 - INDEX_THREADS + 4)
        .map(|n| {
            let store = store.clone();
            tokio::spawn(async move { store.read(move |_tx| Ok(n)).await })
        })
        .collect();
    for (n, other) in others.into_iter().enumerate() {
        assert_eq!(other.await.unwrap().unwrap(), n);
    }
    assert_eq!(running.load(Ordering::SeqCst), INDEX_THREADS);
    assert_eq!(refused(&calls), 3);
    released.store(true, Ordering::SeqCst);
    let mut ended = (0, 0);
    for call in calls {
        match call.await.unwrap() {
            Ok(()) => ended.0 += 1,
            Err(StoreError::Overloaded { .. }) => ended.1 += 1,
            Err(error) => panic!("{error:?}"),
        }
    }
    assert_eq!(ended, (INDEX_THREADS + INDEX_QUEUE, 3));
    // Every place is free again.
    assert_eq!(store.inner.index_admitted.load(Ordering::SeqCst), 0);
    assert_eq!(store.inner.index_permits.available_permits(), INDEX_THREADS);
}

#[test]
fn a_small_store_leaves_its_index_one_turn() {
    for (threads, turns) in [(1, 1), (4, 1), (8, 2), (64, 2)] {
        let store = store(CallBounds {
            call_threads: threads,
            call_queue: 1,
        });
        assert_eq!(store.inner.index_permits.available_permits(), turns);
    }
}
