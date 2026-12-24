use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::Notify;

use super::{DocumentFetches, DocumentKind};
use crate::error::RemoteError;

#[tokio::test]
async fn readers_of_one_document_share_one_fetch() {
    let fetches = DocumentFetches::new(64 << 10);
    let calls = Arc::new(AtomicU32::new(0));
    let gate = Arc::new(Notify::new());
    let read = |fetches: DocumentFetches, calls: Arc<AtomicU32>, gate: Arc<Notify>| async move {
        fetches
            .read("chains/a", DocumentKind::Other, None, move || async move {
                calls.fetch_add(1, Ordering::SeqCst);
                gate.notified().await;
                Ok(Bytes::from_static(b"document"))
            })
            .await
    };
    let first = tokio::spawn(read(fetches.clone(), Arc::clone(&calls), Arc::clone(&gate)));
    let second = tokio::spawn(read(fetches.clone(), Arc::clone(&calls), Arc::clone(&gate)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(fetches.in_flight(), 1);
    gate.notify_waiters();
    let (a, b) = (
        first.await.unwrap().unwrap(),
        second.await.unwrap().unwrap(),
    );
    assert_eq!(a.bytes(), &Bytes::from_static(b"document"));
    assert_eq!(b.bytes(), a.bytes());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(fetches.in_flight(), 0);
    assert_eq!(
        fetches.free_kib(),
        (64 << 10) - 1,
        "the document keeps its own length"
    );
    drop((a, b));
    assert_eq!(
        fetches.free_kib(),
        64 << 10,
        "the last holder gives it back"
    );
}

#[tokio::test]
async fn a_fetch_with_no_room_waits_for_budget_in_order() {
    let fetches = DocumentFetches::new(20 << 10);
    let first = fetches
        .read("a", DocumentKind::Other, None, || async {
            Ok(Bytes::from(vec![1u8; 10 << 20]))
        })
        .await
        .unwrap();
    assert_eq!(fetches.free_kib(), 10 << 10);
    let waiting = {
        let fetches = fetches.clone();
        tokio::spawn(async move {
            fetches
                .read("b", DocumentKind::Other, None, || async {
                    Ok(Bytes::from_static(b"b"))
                })
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !waiting.is_finished(),
        "16 MiB do not fit beside a held 10 MiB"
    );
    drop(first);
    let second = waiting.await.unwrap().unwrap();
    assert_eq!(second.bytes().as_ref(), b"b");
}

#[tokio::test]
async fn a_reader_leaves_at_its_deadline_and_the_last_one_aborts_the_fetch() {
    let fetches = DocumentFetches::new(64 << 10);
    let started = Arc::new(Notify::new());
    let signal = Arc::clone(&started);
    let error = fetches
        .read(
            "roots/slow",
            DocumentKind::Root,
            Some(tokio::time::Instant::now() + Duration::from_millis(50)),
            move || async move {
                signal.notify_one();
                std::future::pending::<()>().await;
                Ok(Bytes::new())
            },
        )
        .await
        .unwrap_err();
    assert!(error.refusal().1, "a deadline's refusal is retryable");
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(fetches.in_flight(), 0);
    assert_eq!(fetches.free_kib(), 64 << 10);
}

#[tokio::test]
async fn a_document_over_its_kind_or_a_failed_fetch_is_refused() {
    let fetches = DocumentFetches::new(64 << 10);
    let error = fetches
        .read("roots/big", DocumentKind::Root, None, || async {
            Ok(Bytes::from(vec![0u8; (4 << 20) + 1]))
        })
        .await
        .unwrap_err();
    assert!(!error.refusal().1);
    let error = fetches
        .read("x", DocumentKind::Other, None, || async {
            Err(RemoteError::refused("the origin is down", true))
        })
        .await
        .unwrap_err();
    assert!(error.refusal().1);
    assert_eq!(fetches.free_kib(), 64 << 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reader_after_a_failed_fetch_starts_its_own() {
    let fetches = DocumentFetches::new(64 << 10);
    for _ in 0..2_000 {
        fetches
            .read("chains/a", DocumentKind::Other, None, || async {
                Err(RemoteError::refused("no holder yet", true))
            })
            .await
            .unwrap_err();
        // The failure was answered: the next reader takes none of it.
        let read = fetches
            .read("chains/a", DocumentKind::Other, None, || async {
                Ok(Bytes::from_static(b"a"))
            })
            .await
            .unwrap();
        assert_eq!(read.bytes().as_ref(), b"a");
    }
    assert_eq!(fetches.in_flight(), 0);
    // A fetch keeps the document that it answered until its task ends, which may be a moment
    // after the reader has gone on.
    let given_back = async {
        while fetches.free_kib() != 64 << 10 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), given_back)
        .await
        .expect("the room of every document is given back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reader_that_comes_as_the_last_one_leaves_gets_its_document() {
    async fn document() -> crate::error::Result<Bytes> {
        tokio::task::yield_now().await;
        Ok(Bytes::from_static(b"a"))
    }
    let fetches = DocumentFetches::new(64 << 10);
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Joins or starts the fetch, is polled once and leaves at its passed deadline, over and over.
    let leaving = tokio::spawn({
        let (fetches, done) = (fetches.clone(), Arc::clone(&done));
        async move {
            while !done.load(Ordering::Acquire) {
                let read = fetches.read("chains/a", DocumentKind::Other, None, document);
                let _ = tokio::time::timeout(Duration::ZERO, read).await;
            }
        }
    });
    for _ in 0..20_000 {
        let read = fetches
            .read("chains/a", DocumentKind::Other, None, document)
            .await
            .unwrap();
        assert_eq!(read.bytes().as_ref(), b"a");
    }
    done.store(true, Ordering::Release);
    leaving.await.unwrap();
}
