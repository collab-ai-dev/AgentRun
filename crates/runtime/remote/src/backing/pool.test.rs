use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use super::{BlockFilePool, OpenPlace};

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_thread_is_kept_between_jobs_and_ends_once_idle() {
    let pool = BlockFilePool::new("test-block-file", Duration::from_millis(200));
    let (sent, got) = mpsc::channel();
    for _ in 0..2 {
        let sent = sent.clone();
        pool.run(Box::new(move || {
            let name = std::thread::current().name().map(str::to_owned);
            sent.send(name).unwrap();
            OpenPlace::none()
        }))
        .unwrap();
        let name = got.recv().unwrap().unwrap();
        assert!(name.starts_with("test-block-file-"), "{name}");
        until("the thread waits idle", || pool.idle() == 1);
    }
    assert_eq!(pool.threads(), 1, "the second job took the kept thread");
    until("an idle thread ends", || pool.threads() == 0);
    assert_eq!(pool.idle(), 0);
}

#[test]
fn jobs_at_once_get_threads_of_their_own() {
    let pool = BlockFilePool::new("test-block-file", Duration::from_secs(10));
    let gate = Arc::new(std::sync::Barrier::new(4));
    let (sent, got) = mpsc::channel();
    for _ in 0..4 {
        let (gate, sent) = (Arc::clone(&gate), sent.clone());
        pool.run(Box::new(move || {
            gate.wait();
            sent.send(()).unwrap();
            OpenPlace::none()
        }))
        .unwrap();
    }
    for _ in 0..4 {
        got.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert_eq!(pool.threads(), 4);
}

#[test]
fn a_block_file_thread_gives_its_place_back_as_its_work_ends() {
    let pool = BlockFilePool::new("test-block-file", Duration::from_secs(10));
    let places = Arc::new(Semaphore::new(1));
    let foundings = Arc::new(Semaphore::new(1));
    let permit = Arc::clone(&places).try_acquire_owned().unwrap();
    let place = OpenPlace::block_file(permit, foundings);
    let (sent, got) = mpsc::channel();
    // No runtime polls anything here: the place goes back on the pool's thread alone.
    pool.run(Box::new(move || {
        sent.send(()).unwrap();
        place
    }))
    .unwrap();
    got.recv().unwrap();
    until("the place is given back", || {
        places.available_permits() == 1
    });
}

#[test]
fn a_founding_trades_its_place_where_one_is_free_and_keeps_it_where_none_is() {
    let places = Arc::new(Semaphore::new(2));
    let foundings = Arc::new(Semaphore::new(1));
    let first = OpenPlace::block_file(
        Arc::clone(&places).try_acquire_owned().unwrap(),
        Arc::clone(&foundings),
    );
    let second = OpenPlace::block_file(
        Arc::clone(&places).try_acquire_owned().unwrap(),
        Arc::clone(&foundings),
    );
    assert_eq!(places.available_permits(), 0);
    assert!(first.clone().trade(), "a founding place is free");
    assert!(first.traded());
    assert_eq!(
        places.available_permits(),
        1,
        "its block-file place went back"
    );
    assert_eq!(foundings.available_permits(), 0);
    assert!(!first.trade(), "a traded place trades nothing more");
    assert!(!second.trade(), "no founding place is free");
    assert!(!second.traded());
    assert_eq!(places.available_permits(), 1, "the second keeps its place");
    first.give_back();
    second.give_back();
    assert_eq!(places.available_permits(), 2);
    assert_eq!(foundings.available_permits(), 1);
    assert!(!OpenPlace::none().trade());
}
