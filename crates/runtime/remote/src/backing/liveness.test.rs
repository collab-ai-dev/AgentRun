use std::time::Duration;

use super::Liveness;
use crate::records::backing::Progress;
use crate::records::load;

#[tokio::test(start_paused = true)]
async fn a_unit_whose_guest_asks_nothing_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.progress.json");
    let liveness = Liveness::new();
    let writer = tokio::spawn(
        liveness
            .clone()
            .write_loop(path.clone(), Duration::from_secs(1)),
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    liveness.end();
    writer.await.unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn the_count_is_written_at_most_once_an_interval_and_once_at_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.progress.json");
    let liveness = Liveness::new();
    let writer = tokio::spawn(
        liveness
            .clone()
            .write_loop(path.clone(), Duration::from_millis(200)),
    );
    liveness.add(1);
    for _ in 0..50 {
        if path.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let loaded = load::<Progress>(&path);
    let first = match loaded {
        crate::records::Loaded::Record(progress) => progress.count,
        other => panic!("{other:?}"),
    };
    assert_eq!(first, 1);
    liveness.add(5);
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(
        load::<Progress>(&path).record().unwrap().count,
        1,
        "a second write waits for the interval"
    );
    liveness.add(2);
    liveness.end();
    writer.await.unwrap();
    assert_eq!(load::<Progress>(&path).record().unwrap().count, 8);
}

#[tokio::test]
async fn an_end_cuts_the_writer_s_wait_short() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.progress.json");
    let liveness = Liveness::new();
    let writer = tokio::spawn(
        liveness
            .clone()
            .write_loop(path.clone(), Duration::from_secs(60)),
    );
    liveness.add(1);
    for _ in 0..100 {
        if path.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(load::<Progress>(&path).record().unwrap().count, 1);
    // The writer waits out its interval now; a close's end does not wait for it.
    liveness.add(3);
    liveness.end();
    tokio::time::timeout(Duration::from_secs(5), writer)
        .await
        .expect("the writer ends at once")
        .unwrap();
    assert_eq!(load::<Progress>(&path).record().unwrap().count, 4);
}

#[test]
fn a_replacement_counts_on_from_its_predecessor() {
    let liveness = Liveness::starting_at(41);
    liveness.add(1);
    liveness.add(0);
    assert_eq!(liveness.count(), 42);
}

/// A request answered between the writer's look at the count and its wait wakes it all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_request_is_lost_between_the_writer_s_look_and_its_wait() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.progress.json");
    let liveness = Liveness::new();
    let writer = tokio::spawn(
        liveness
            .clone()
            .write_loop(path.clone(), Duration::from_micros(50)),
    );
    for count in 1..=200u64 {
        liveness.add(1);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while load::<Progress>(&path).record().map(|p| p.count) != Some(count) {
            assert!(std::time::Instant::now() < deadline, "request {count}");
            tokio::task::yield_now().await;
        }
    }
    liveness.end();
    writer.await.unwrap();
}
