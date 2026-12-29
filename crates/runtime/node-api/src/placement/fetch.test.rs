#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;

fn code(fetched: &Fetched) -> (RefusalCode, Option<RefusalSubject>) {
    match fetched.as_ref().unwrap_err().engine() {
        Some(EngineError::Refused { refusal, .. }) => (refusal.code(), refusal.subject().cloned()),
        other => panic!("a refusal, not {other:?}"),
    }
}

/// A pull that counts itself and waits to be let go.
fn held(
    ran: &Arc<AtomicUsize>,
) -> (
    impl FnOnce() -> Result<(), NodeApiError> + Send + 'static,
    mpsc::Sender<()>,
) {
    let (go, wait) = mpsc::channel();
    let ran = Arc::clone(ran);
    let pull = move || {
        ran.fetch_add(1, Ordering::SeqCst);
        let _ = wait.recv();
        Ok(())
    };
    (pull, go)
}

#[tokio::test]
async fn the_starts_of_a_template_share_one_pull_which_outlives_the_ones_that_gave_up() {
    let fetches = Arc::new(Fetches::default());
    let ran = Arc::new(AtomicUsize::new(0));
    let (pull, go) = held(&ran);
    let lead = {
        let fetches = Arc::clone(&fetches);
        tokio::spawn(async move { fetches.join("t", Some("o"), 8, pull).await })
    };
    while ran.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    // The start that led it leaves; one that joins gives up at its deadline.
    lead.abort();
    let never = || unreachable!("one pull runs");
    let short = tokio::time::timeout(
        Duration::from_millis(20),
        fetches.join("t", Some("o"), 8, never),
    );
    assert!(short.await.is_err());
    let waits: Vec<_> = (0..32)
        .map(|_| {
            let fetches = Arc::clone(&fetches);
            tokio::spawn(async move { fetches.join("t", Some("o"), 8, never).await })
        })
        .collect();
    tokio::task::yield_now().await;
    go.send(()).unwrap();
    for wait in waits {
        wait.await.unwrap().unwrap();
    }
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    while !fetches.flights.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    assert!(fetches.origins.lock().is_empty());
}

#[tokio::test]
async fn an_origin_s_pulls_are_bounded_and_another_s_are_not_theirs() {
    let fetches = Arc::new(Fetches::default());
    let ran = Arc::new(AtomicUsize::new(0));
    let mut going = Vec::new();
    for n in 0..2 {
        let (pull, go) = held(&ran);
        let fetches = Arc::clone(&fetches);
        let wait =
            tokio::spawn(
                async move { fetches.join(&format!("t{n}"), Some("slow"), 2, pull).await },
            );
        going.push((wait, go));
    }
    while ran.load(Ordering::SeqCst) < 2 {
        tokio::task::yield_now().await;
    }
    let refused = fetches.join("t2", Some("slow"), 2, || Ok(())).await;
    assert_eq!(
        code(&refused),
        (
            RefusalCode::NodeBusy,
            Some(RefusalSubject::Origin("slow".to_owned()))
        )
    );
    fetches
        .join("t2", Some("other"), 2, || Ok(()))
        .await
        .unwrap();
    for (wait, go) in going {
        go.send(()).unwrap();
        wait.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn every_start_that_waited_hears_why_its_pull_failed_and_the_next_pulls_again() {
    let fetches = Arc::new(Fetches::default());
    // A start that comes once the failure is told never hears of it.
    for _ in 0..200 {
        let failed = fetches
            .join("t", Some("o"), 8, || {
                Err(NodeApiError::invalid("no such root"))
            })
            .await;
        assert!(failed.unwrap_err().to_string().contains("no such root"));
        fetches.join("t", Some("o"), 8, || Ok(())).await.unwrap();
    }
    let panicked = fetches.join("t", Some("o"), 8, || panic!("a bug")).await;
    assert_eq!(code(&panicked).0, RefusalCode::NodeFault);
    fetches.join("t", Some("o"), 8, || Ok(())).await.unwrap();
}

#[tokio::test]
async fn a_copy_within_the_node_is_bounded_and_its_refusal_names_no_origin() {
    let fetches = Arc::new(Fetches::default());
    let ran = Arc::new(AtomicUsize::new(0));
    let (copy, go) = held(&ran);
    let first = {
        let fetches = Arc::clone(&fetches);
        tokio::spawn(async move { fetches.join("a", None, 1, copy).await })
    };
    while ran.load(Ordering::SeqCst) == 0 {
        tokio::task::yield_now().await;
    }
    let refused = fetches.join("b", None, 1, || Ok(())).await;
    assert_eq!(code(&refused), (RefusalCode::NodeBusy, None));
    go.send(()).unwrap();
    first.await.unwrap().unwrap();
}
