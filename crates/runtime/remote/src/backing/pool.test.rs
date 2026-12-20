use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use super::{BlockFilePool, OpenPlace, spawn_named};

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

#[test]
fn a_job_runs_on_the_thread_an_earlier_job_left_idle() {
    let pool = BlockFilePool::new("test-block-file", Duration::from_secs(10));
    let places = Arc::new(Semaphore::new(1));
    let foundings = Arc::new(Semaphore::new(1));
    let (sent, got) = mpsc::channel();
    let place = OpenPlace::block_file(
        Arc::clone(&places).try_acquire_owned().unwrap(),
        Arc::clone(&foundings),
    );
    let first = sent.clone();
    pool.run(Box::new(move || {
        first.send(std::thread::current().id()).unwrap();
        place
    }))
    .unwrap();
    // The second open waits for the one place and runs as soon as it has it.
    let permit = loop {
        if let Ok(permit) = Arc::clone(&places).try_acquire_owned() {
            break permit;
        }
        std::thread::yield_now();
    };
    let place = OpenPlace::block_file(permit, foundings);
    pool.run(Box::new(move || {
        sent.send(std::thread::current().id()).unwrap();
        place
    }))
    .unwrap();
    let (first, second) = (got.recv().unwrap(), got.recv().unwrap());
    assert_eq!(
        first, second,
        "the second job ran on the first job's thread"
    );
    assert_eq!(pool.threads(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_threads_holding_a_place_and_the_idle_ones_are_never_more_than_the_places() {
    const PLACES: usize = 32;
    let pool = BlockFilePool::new("test-block-file", Duration::from_secs(10));
    let places = Arc::new(Semaphore::new(PLACES));
    let foundings = Arc::new(Semaphore::new(0));
    let most = Arc::new(AtomicUsize::new(0));
    let mut opens = tokio::task::JoinSet::new();
    for _ in 0..200 {
        let (pool, places, foundings, most) = (
            Arc::clone(&pool),
            Arc::clone(&places),
            Arc::clone(&foundings),
            Arc::clone(&most),
        );
        opens.spawn(async move {
            let permit = places.acquire_owned().await.unwrap();
            let place = OpenPlace::block_file(permit, foundings);
            let (sent, got) = tokio::sync::oneshot::channel();
            let watched = Arc::clone(&pool);
            pool.run(Box::new(move || {
                most.fetch_max(watched.threads(), Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(1));
                let _ = sent.send(());
                place
            }))
            .unwrap();
            got.await.unwrap();
        });
    }
    while let Some(open) = opens.join_next().await {
        open.unwrap();
    }
    assert!(
        most.load(Ordering::SeqCst) <= PLACES,
        "{} threads stood for {PLACES} places",
        most.load(Ordering::SeqCst)
    );
    assert!(pool.threads() <= PLACES);
}

#[test]
fn a_thread_whose_job_traded_its_place_ends_with_the_job() {
    let pool = BlockFilePool::new("test-block-file", Duration::from_secs(10));
    let places = Arc::new(Semaphore::new(1));
    let foundings = Arc::new(Semaphore::new(1));
    let place = OpenPlace::block_file(
        Arc::clone(&places).try_acquire_owned().unwrap(),
        Arc::clone(&foundings),
    );
    let (sent, got) = mpsc::channel();
    pool.run(Box::new(move || {
        sent.send(place.trade()).unwrap();
        place
    }))
    .unwrap();
    assert!(got.recv().unwrap(), "the job traded its place");
    until("the thread ends with its job", || pool.threads() == 0);
    assert_eq!(pool.idle(), 0, "no idle thread is left");
    until("the founding's place goes back", || {
        foundings.available_permits() == 1
    });
    assert_eq!(places.available_permits(), 1);
}

/// Whether the refusing spawner below refuses.
static REFUSE: AtomicBool = AtomicBool::new(false);

/// Makes threads as the pool does, unless told to refuse.
fn refusing(name: String, body: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    if REFUSE.load(Ordering::SeqCst) {
        drop(body);
        return Err(io::Error::other("no thread"));
    }
    spawn_named(name, body)
}

#[test]
fn a_job_whose_thread_did_not_start_never_runs() {
    let pool = BlockFilePool::with_spawner("test-block-file", Duration::from_secs(10), refusing);
    // One thread stands, busy.
    let (release, released) = mpsc::channel::<()>();
    pool.run(Box::new(move || {
        released.recv().unwrap();
        OpenPlace::none()
    }))
    .unwrap();
    until("the thread stands", || pool.threads() == 1);
    REFUSE.store(true, Ordering::SeqCst);
    let ran = Arc::new(AtomicBool::new(false));
    let marked = Arc::clone(&ran);
    let refused = pool.run(Box::new(move || {
        marked.store(true, Ordering::SeqCst);
        OpenPlace::none()
    }));
    REFUSE.store(false, Ordering::SeqCst);
    assert!(refused.is_err(), "no thread could be made");
    // The standing thread finishes its job and waits idle: the refused job is not its next.
    release.send(()).unwrap();
    until("the standing thread waits idle", || pool.idle() == 1);
    std::thread::sleep(Duration::from_millis(50));
    assert!(!ran.load(Ordering::SeqCst), "the refused job never ran");
    assert_eq!(pool.threads(), 1);
}
