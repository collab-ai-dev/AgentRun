use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// A job that does not come into the hub makes nothing, its caller learns why, and the admission
/// has nothing left that runs.
#[tokio::test]
async fn nothing_is_made_outside_the_hub() {
    let threads = threads();
    let file = tempfile::tempfile().unwrap();
    let hub = Hub::new(file.into(), Arc::clone(&threads));
    let tasks = TaskTracker::new();
    let ran = Arc::new(AtomicBool::new(false));
    let runs = Arc::clone(&ran);
    let made = hub.make(&tasks, move || {
        runs.store(true, Ordering::SeqCst);
        Ok(())
    });
    made.await.unwrap_err();
    tasks.close();
    let ended = tokio::time::timeout(Duration::from_secs(10), tasks.wait()).await;
    ended.unwrap();
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(threads.census().threads, 1);
}
