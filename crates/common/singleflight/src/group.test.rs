use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use super::*;

const PATIENCE: Duration = Duration::from_secs(20);

fn lead<K: Hash + Eq + Clone, V>(group: &FlightGroup<K, V>, key: K) -> Leader<K, V> {
    match group.join(key) {
        Flight::Leader(leader) => leader,
        Flight::Follower(_) => panic!("expected to lead"),
    }
}

fn follow<K: Hash + Eq + Clone, V>(group: &FlightGroup<K, V>, key: K) -> Follower<V> {
    match group.join(key) {
        Flight::Follower(follower) => follower,
        Flight::Leader(_) => panic!("expected to follow"),
    }
}

/// Spins until `condition` holds, failing the test after a long wait.
fn eventually(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < PATIENCE, "the condition never held");
        thread::sleep(Duration::from_millis(1));
    }
}

async fn eventually_async(mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < PATIENCE, "the condition never held");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// A value that counts its clones.
#[derive(Debug)]
struct Counted {
    value: u32,
    clones: Arc<AtomicUsize>,
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        self.clones.fetch_add(1, Ordering::SeqCst);
        Self {
            value: self.value,
            clones: Arc::clone(&self.clones),
        }
    }
}

#[test]
fn a_lone_caller_leads_and_its_key_leaves_the_group() {
    let group: FlightGroup<u32, &str> = FlightGroup::new();
    let leader = lead(&group, 1);
    assert_eq!(leader.key(), Some(&1));
    assert_eq!(group.in_flight(), 1);
    assert_eq!(group.followers(&1), Some(0));
    assert_eq!(leader.complete("owner"), "owner");
    assert_eq!(group.in_flight(), 0);
    assert_eq!(group.followers(&1), None);
}

#[test]
fn a_second_caller_follows_and_shares_the_answer() {
    let group: FlightGroup<&str, u64> = FlightGroup::new();
    let leader = lead(&group, "a");
    let first = follow(&group, "a");
    let second = follow(&group, "a");
    assert_eq!(leader.followers(), 2);
    assert_eq!(group.followers(&"a"), Some(2));
    assert!(!first.is_settled());
    assert_eq!(leader.complete(42), 42);
    assert!(first.is_settled());
    assert_eq!(first.wait(), Some(42));
    assert_eq!(second.wait(), Some(42));
}

#[test]
fn keys_fly_apart() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    let a = lead(&group, 1);
    let b = lead(&group, 2);
    let follows_a = follow(&group, 1);
    assert_eq!(group.in_flight(), 2);
    b.complete(20);
    assert_eq!(group.in_flight(), 1);
    a.complete(10);
    assert_eq!(follows_a.wait(), Some(10));
}

#[test]
fn a_caller_after_the_answer_asks_again() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    lead(&group, 1).complete(1);
    let again = lead(&group, 1);
    let follower = follow(&group, 1);
    again.complete(2);
    assert_eq!(follower.wait(), Some(2));
}

#[test]
fn a_dropped_leader_abandons_its_flight_and_wakes_every_follower() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    let leader = lead(&group, 1);
    let followers: Vec<_> = (0..4).map(|_| follow(&group, 1)).collect();
    let waiters: Vec<_> = followers
        .into_iter()
        .map(|follower| thread::spawn(move || follower.wait()))
        .collect();
    eventually(|| group.followers(&1) == Some(4));
    drop(leader);
    assert_eq!(group.in_flight(), 0);
    for waiter in waiters {
        assert_eq!(waiter.join().unwrap(), None);
    }
    // The next caller leads a new flight.
    lead(&group, 1).complete(3);
}

#[test]
fn a_failed_question_is_shared_like_an_answer() {
    let group: FlightGroup<u8, Result<u32, Arc<String>>> = FlightGroup::new();
    let leader = lead(&group, 9);
    let follower = follow(&group, 9);
    let failure = Err(Arc::new("the tag node is unavailable".to_owned()));
    assert_eq!(leader.complete(failure.clone()), failure);
    assert_eq!(follower.wait(), Some(failure));
}

#[test]
fn wait_timeout_gives_the_follower_back() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    let leader = lead(&group, 1);
    let follower = follow(&group, 1);
    let follower = match follower.wait_timeout(Duration::from_millis(5)) {
        Err(follower) => follower,
        Ok(answer) => panic!("answered {answer:?} before the leader"),
    };
    assert_eq!(group.followers(&1), Some(1));
    leader.complete(8);
    assert_eq!(
        follower.wait_timeout(Duration::from_secs(5)).ok(),
        Some(Some(8))
    );
}

#[test]
fn the_answer_is_cloned_only_for_the_followers_that_read_it() {
    let clones = Arc::new(AtomicUsize::new(0));
    let answer = Counted {
        value: 5,
        clones: Arc::clone(&clones),
    };

    let group: FlightGroup<u8, Counted> = FlightGroup::new();
    let alone = lead(&group, 1).complete(answer.clone());
    assert_eq!(alone.value, 5);
    assert_eq!(
        clones.load(Ordering::SeqCst),
        1,
        "only the test's own clone"
    );

    clones.store(0, Ordering::SeqCst);
    let leader = lead(&group, 1);
    let followers: Vec<_> = (0..3).map(|_| follow(&group, 1)).collect();
    leader.complete(answer.clone());
    for follower in followers {
        assert_eq!(follower.wait().map(|counted| counted.value), Some(5));
    }
    // The test's clone, one into the flight, and one for each follower but the last, which takes
    // the answer itself.
    assert_eq!(clones.load(Ordering::SeqCst), 1 + 1 + 2);
}

#[test]
fn a_dropped_follower_leaves_the_flight() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    let leader = lead(&group, 1);
    let stays = follow(&group, 1);
    let leaves = follow(&group, 1);
    assert_eq!(leader.followers(), 2);
    drop(leaves);
    assert_eq!(leader.followers(), 1);
    leader.complete(4);
    assert_eq!(stays.wait(), Some(4));
}

#[test]
fn many_threads_ask_once() {
    const THREADS: usize = 64;
    let group: FlightGroup<&'static str, usize> = FlightGroup::new();
    let asks = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(THREADS));
    let workers: Vec<_> = (0..THREADS)
        .map(|_| {
            let group = group.clone();
            let asks = Arc::clone(&asks);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                match group.join("sandbox") {
                    Flight::Leader(leader) => {
                        asks.fetch_add(1, Ordering::SeqCst);
                        // Answer only once every other thread follows, so the count is exact.
                        eventually(|| leader.followers() == THREADS - 1);
                        leader.complete(77)
                    }
                    Flight::Follower(follower) => follower.wait().unwrap_or(0),
                }
            })
        })
        .collect();
    for worker in workers {
        assert_eq!(worker.join().unwrap(), 77);
    }
    assert_eq!(asks.load(Ordering::SeqCst), 1);
    assert_eq!(group.in_flight(), 0);
}

#[test]
fn many_threads_on_many_keys_ask_once_per_flight() {
    const THREADS: usize = 32;
    const ROUNDS: usize = 200;
    let group: FlightGroup<usize, usize> = FlightGroup::new();
    let asks = Arc::new(AtomicUsize::new(0));
    let workers: Vec<_> = (0..THREADS)
        .map(|thread_index| {
            let group = group.clone();
            let asks = Arc::clone(&asks);
            thread::spawn(move || {
                for round in 0..ROUNDS {
                    let key = (thread_index + round) % 7;
                    let answer = group.run_blocking(key, || {
                        asks.fetch_add(1, Ordering::SeqCst);
                        key * 10
                    });
                    assert_eq!(answer, key * 10);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let asked = asks.load(Ordering::SeqCst);
    assert!((1..=THREADS * ROUNDS).contains(&asked), "{asked}");
    assert_eq!(group.in_flight(), 0);
}

#[test]
fn a_leader_that_panics_lets_a_follower_ask_again() {
    const FOLLOWERS: usize = 8;
    let group: FlightGroup<u8, u32> = FlightGroup::new();
    let asks = Arc::new(AtomicUsize::new(0));
    let leader = lead(&group, 1);
    let followers: Vec<_> = (0..FOLLOWERS)
        .map(|_| {
            let group = group.clone();
            let asks = Arc::clone(&asks);
            thread::spawn(move || {
                group.run_blocking(1, || {
                    asks.fetch_add(1, Ordering::SeqCst);
                    11
                })
            })
        })
        .collect();
    eventually(|| group.followers(&1) == Some(FOLLOWERS));
    let unwound = catch_unwind(AssertUnwindSafe(move || {
        let _leader = leader;
        panic!("the question failed in a way nobody answered");
    }));
    assert!(unwound.is_err());
    for follower in followers {
        assert_eq!(follower.join().unwrap(), 11);
    }
    assert!(asks.load(Ordering::SeqCst) >= 1);
    assert_eq!(group.in_flight(), 0);
}

#[test]
fn run_blocking_shares_one_answer() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    assert_eq!(group.run_blocking(1, || 3), 3);
    assert_eq!(group.in_flight(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_tasks_ask_once() {
    const TASKS: usize = 200;
    let group: FlightGroup<u64, Arc<str>> = FlightGroup::new();
    let asks = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(tokio::sync::Notify::new());
    let tasks: Vec<_> = (0..TASKS)
        .map(|_| {
            let group = group.clone();
            let asks = Arc::clone(&asks);
            let gate = Arc::clone(&gate);
            tokio::spawn(async move {
                group
                    .run(7, || async move {
                        asks.fetch_add(1, Ordering::SeqCst);
                        gate.notified().await;
                        Arc::<str>::from("node-a")
                    })
                    .await
            })
        })
        .collect();
    eventually_async(|| group.followers(&7) == Some(TASKS - 1)).await;
    gate.notify_one();
    for task in tasks {
        let answer = tokio::time::timeout(PATIENCE, task).await.unwrap().unwrap();
        assert_eq!(&*answer, "node-a");
    }
    assert_eq!(asks.load(Ordering::SeqCst), 1);
    assert_eq!(group.in_flight(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_leader_task_lets_a_follower_ask_again() {
    const FOLLOWERS: usize = 16;
    let group: FlightGroup<u8, u32> = FlightGroup::new();
    let asks = Arc::new(AtomicUsize::new(0));

    let leader_group = group.clone();
    let leader_asks = Arc::clone(&asks);
    let stuck = tokio::spawn(async move {
        leader_group
            .run(1, || async move {
                leader_asks.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<u32>().await
            })
            .await
    });
    eventually_async(|| asks.load(Ordering::SeqCst) == 1).await;

    let followers: Vec<_> = (0..FOLLOWERS)
        .map(|_| {
            let group = group.clone();
            let asks = Arc::clone(&asks);
            tokio::spawn(async move {
                group
                    .run(1, || async move {
                        asks.fetch_add(1, Ordering::SeqCst);
                        21
                    })
                    .await
            })
        })
        .collect();
    eventually_async(|| group.followers(&1) == Some(FOLLOWERS)).await;
    stuck.abort();
    assert!(stuck.await.unwrap_err().is_cancelled());
    for follower in followers {
        let answer = tokio::time::timeout(PATIENCE, follower)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(answer, 21);
    }
    assert!(asks.load(Ordering::SeqCst) >= 2);
    assert_eq!(group.in_flight(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_follower_frees_its_place() {
    let group: FlightGroup<u8, u32> = FlightGroup::new();
    let leader = lead(&group, 1);

    // A follower polled once, then cancelled by its deadline.
    let cancelled = follow(&group, 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(5), cancelled)
            .await
            .is_err()
    );
    assert_eq!(group.followers(&1), Some(0));

    // Followers that come and go while the leader asks reuse the freed waker slots.
    for _ in 0..10 {
        let follower = follow(&group, 1);
        assert!(
            tokio::time::timeout(Duration::from_millis(1), follower)
                .await
                .is_err()
        );
    }
    let stays = tokio::spawn(follow(&group, 1));
    eventually_async(|| group.followers(&1) == Some(1)).await;
    leader.complete(5);
    assert_eq!(
        tokio::time::timeout(PATIENCE, stays)
            .await
            .unwrap()
            .unwrap(),
        Some(5)
    );
}

#[tokio::test]
async fn an_abandoned_flight_answers_waiting_futures_with_nothing() {
    let group: FlightGroup<u8, u32> = FlightGroup::new();
    let leader = lead(&group, 1);
    let follower = tokio::spawn(follow(&group, 1));
    eventually_async(|| group.followers(&1) == Some(1)).await;
    drop(leader);
    assert_eq!(
        tokio::time::timeout(PATIENCE, follower)
            .await
            .unwrap()
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn work_that_outlives_its_callers_is_followed_by_the_first_of_them_too() {
    let group: FlightGroup<u8, u32> = FlightGroup::new();
    let (first, leader) = group.attend(1);
    let leader = leader.expect("nobody asks yet");
    let (second, other) = group.attend(1);
    assert!(other.is_none(), "one flight per key");
    assert!(matches!(group.join(1), Flight::Follower(_)));
    assert!(matches!(group.join(2), Flight::Leader(_)));
    // The first caller leaves: the work goes on, and who joined it hears the answer.
    drop(first);
    let work = tokio::spawn(async move { leader.complete(9) });
    assert_eq!(second.await, Some(9));
    assert_eq!(work.await.unwrap(), 9);
    // The next caller asks again.
    assert!(group.attend(1).1.is_some());
}

#[test]
fn debug_names_the_state() {
    let group: FlightGroup<u8, u8> = FlightGroup::new();
    let flight = group.join(1);
    assert!(format!("{flight:?}").starts_with("Leader"));
    let follower = follow(&group, 1);
    assert!(format!("{follower:?}").contains("settled: false"));
    assert!(format!("{group:?}").contains("in_flight: 1"));
    drop(flight);
    assert!(format!("{follower:?}").contains("settled: true"));
}
