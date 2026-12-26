use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[tokio::test]
async fn a_vital_task_that_panics_is_named_with_its_panic() {
    let mut tasks = Tasks::new();
    tasks.vital("lives on", std::future::pending());
    tasks.vital("dies", async { panic!("no more policies") });
    let ended = tasks.ended().await;
    assert_eq!(ended.task, "dies");
    assert!(ended.why.contains("no more policies"), "{ended}");
    tasks.vital("returns", async {});
    assert_eq!(tasks.ended().await.task, "returns");
}

#[tokio::test(start_paused = true)]
async fn another_task_that_ends_starts_again_and_ends_nothing() {
    let started = Arc::new(AtomicUsize::new(0));
    let mut tasks = Tasks::new();
    let counted = Arc::clone(&started);
    tasks.restarted("keeps dying", move || {
        let counted = Arc::clone(&counted);
        async move {
            counted.fetch_add(1, Ordering::Relaxed);
            panic!("again");
        }
    });
    tokio::select! {
        ended = tasks.ended() => panic!("{ended}"),
        () = tokio::time::sleep(Duration::from_millis(3_500)) => {}
    }
    assert_eq!(started.load(Ordering::Relaxed), 4);
}

#[tokio::test]
async fn dropping_the_set_stops_its_tasks() {
    let held = Arc::new(());
    let mut tasks = Tasks::new();
    let (a, b) = (Arc::clone(&held), Arc::clone(&held));
    tasks.vital("one", async move {
        let _a = a;
        std::future::pending::<()>().await;
    });
    tasks.restarted("two", move || {
        let b = Arc::clone(&b);
        async move {
            let _b = b;
            std::future::pending::<()>().await;
        }
    });
    tokio::task::yield_now().await;
    tasks.stop().await;
    assert_eq!(Arc::strong_count(&held), 1);
}

#[tokio::test(start_paused = true)]
async fn a_task_with_work_left_finishes_it_at_a_stop() {
    let finished = Arc::new(AtomicUsize::new(0));
    let mut tasks = Tasks::new();
    let count = Arc::clone(&finished);
    tasks.finishing("sends what waits", |stopping| async move {
        stopping.cancelled().await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        count.fetch_add(1, Ordering::Relaxed);
    });
    tasks.finishing("hangs", |_| std::future::pending());
    let began = tokio::time::Instant::now();
    tasks.stop().await;
    assert_eq!(finished.load(Ordering::Relaxed), 1);
    assert_eq!(began.elapsed(), FINISH_MAX, "and one that hangs is cut");
}

#[tokio::test]
async fn a_task_that_should_finish_at_a_stop_and_ends_before_is_lost() {
    let mut tasks = Tasks::new();
    tasks.finishing("ends early", |_| async {});
    assert_eq!(tasks.ended().await.task, "ends early");
}
