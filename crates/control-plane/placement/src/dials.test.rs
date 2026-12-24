<<<<<<< mine
use super::*;
use crate::testkit;

fn targets(names: impl IntoIterator<Item = usize>) -> Vec<NodeTarget> {
    names.into_iter().map(|n| target(n, 1, "a")).collect()
}

fn target(n: usize, incarnation: u8, address: &str) -> NodeTarget {
    NodeTarget {
        key: testkit::key(&format!("node-{n}"), incarnation),
=======
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::testkit;

const TICK: Duration = Duration::from_secs(1);

fn target(n: usize, address: &str) -> NodeTarget {
    NodeTarget {
        key: testkit::key(&format!("node-{n}"), 1),
>>>>>>> theirs
        address: address.to_owned(),
    }
}

<<<<<<< mine
fn names(targets: &[NodeTarget]) -> BTreeSet<NodeKey> {
    targets.iter().map(|target| target.key.clone()).collect()
}

#[test]
fn a_node_that_cannot_be_reached_is_dialled_at_a_pause_that_grows() {
    let mut dials = Dials::default();
    let start = Instant::now();
    // The supervisor looks once a second for five minutes; the node never answers.
    let mut dialled = Vec::new();
    for second in 0..300 {
        let now = start + Duration::from_secs(second);
        for due in dials.take(targets([1]), now) {
            dialled.push(second);
            dials.failed(&due, "refused".to_owned(), now);
        }
    }
    let pauses: Vec<u64> = dialled.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!((1..=2).contains(&pauses[0]), "{pauses:?}");
    // Thirty seconds, a quarter to either side.
    assert!(
        pauses[6..].iter().all(|pause| (22..=39).contains(pause)),
        "{pauses:?}"
    );
    assert!(dialled.len() < 20, "{dialled:?}");
}

#[test]
fn another_address_and_another_incarnation_are_dialled_at_once() {
    let now = Instant::now();
    for moved in [target(1, 1, "b"), target(1, 2, "a")] {
        let mut dials = Dials::default();
        for _ in 0..8 {
            dials.failed(&target(1, 1, "a"), "refused".to_owned(), now);
        }
        assert!(dials.take(targets([1]), now).is_empty());
        assert_eq!(dials.take(vec![moved.clone()], now), [moved]);
        assert!(dials.failed.is_empty(), "nothing is kept of what is gone");
    }
}

#[test]
fn a_dial_under_way_is_not_begun_again_and_one_that_ended_is() {
    let mut dials = Dials::default();
    let now = Instant::now();
    let due = dials.take(targets(0..3), now);
    assert_eq!(names(&due), names(&targets(0..3)));
    assert!(dials.take(targets(0..3), now).is_empty());
    // Its channel opened and ended since.
    dials.opened(&due[0]);
    assert_eq!(dials.take(targets(0..3), now), [due[0].clone()]);
}

#[test]
fn a_failure_is_news_once_for_each_reason() {
    let mut dials = Dials::default();
    let (node, now) = (target(1, 1, "a"), Instant::now());
    let mut told = |why: &str| dials.failed(&node, why.to_owned(), now);
    assert!(told("refused"));
    assert!(!told("refused"));
    assert!(told("no answer"));
    assert!(!told("no answer"));
    dials.opened(&node);
    assert!(dials.failed(&node, "no answer".to_owned(), now));
}

#[test]
fn replicas_meet_the_nodes_in_their_own_orders_and_the_failed_ones_last() {
    let now = Instant::now();
    let (mut one, mut other) = (Dials::default(), Dials::default());
    let (first, second) = (
        one.take(targets(0..100), now),
        other.take(targets(0..100), now),
    );
    assert_eq!(names(&first), names(&second));
    assert_ne!(first, second);

    let mut dials = Dials::default();
    for n in 0..50 {
        dials.failed(&target(n, 1, "a"), "refused".to_owned(), now);
    }
    let later = dials.take(targets(0..100), now + Duration::from_secs(2));
    assert_eq!(names(&later[..50]), names(&targets(50..100)));
=======
fn targets(count: usize) -> Vec<NodeTarget> {
    (0..count).map(|n| target(n, "a:1")).collect()
}

/// Supervises `members` for `passes` ticks while no node takes a channel; answers the dials of
/// each pass.
async fn supervise_dead(dials: &Arc<Dials>, members: &[NodeTarget], passes: usize) -> Vec<usize> {
    let mut made = Vec::new();
    for _ in 0..passes {
        let due = dials.take(members.to_vec(), |_| false, TICK);
        made.push(due.len());
        for (_, dialling) in due {
            tokio::spawn(async move {
                let _permit = dialling.turn().await;
            });
        }
        tokio::time::sleep(TICK).await;
    }
    made
}

#[tokio::test(start_paused = true)]
async fn dead_nodes_are_dialled_less_and_less() {
    let dials = Dials::new(TICK);
    let members = targets(200);
    let made = supervise_dead(&dials, &members, 120).await;
    assert_eq!(made[0], 200);
    let later: usize = made[60..].iter().sum();
    assert!(later <= 20 * 60, "{later} dials in the second minute");
    assert!(later >= 200 * 2, "{later}: every node is still dialled");
}

#[tokio::test(start_paused = true)]
async fn a_node_that_registers_again_is_dialled_at_once() {
    let dials = Dials::new(TICK);
    supervise_dead(&dials, &[target(1, "a:1")], 30).await;
    let moved = dials.take(vec![target(1, "b:1")], |_| false, Duration::ZERO);
    assert_eq!(moved.len(), 1, "another address");
    // The dial of the last address still runs: one dial of a node at a time.
    assert!(
        dials
            .take(vec![target(1, "c:1")], |_| false, TICK)
            .is_empty()
    );
    drop(moved);
    let mut booted = target(1, "b:1");
    booted.key = testkit::key("node-1", 2);
    let due = dials.take(vec![booted], |_| false, Duration::ZERO);
    assert_eq!(due.len(), 1, "another incarnation");
}

#[tokio::test(start_paused = true)]
async fn a_channel_that_was_open_ends_the_long_pauses() {
    let dials = Dials::new(TICK);
    let members = [target(1, "a:1")];
    supervise_dead(&dials, &members, 60).await;
    tokio::time::sleep(LONGEST * 2).await;
    let mut due = dials.take(members.to_vec(), |_| false, TICK);
    due.remove(0).1.opened();
    assert!(dials.take(members.to_vec(), |_| true, LONGEST).is_empty());
    let again = dials.take(members.to_vec(), |_| false, TICK * 2);
    assert_eq!(again.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_replica_that_starts_dials_64_nodes_at_a_time_over_a_second() {
    let dials = Dials::new(TICK);
    assert!(dials.take(Vec::new(), |_| false, TICK).is_empty());
    let due = dials.take(targets(1_000), |_| false, TICK);
    assert_eq!(due.len(), 1_000);
    let began = Instant::now();
    let waits: BTreeSet<u128> = due
        .iter()
        .map(|(_, dialling)| (dialling.due - began).as_millis())
        .collect();
    assert!(
        waits.len() > 100 && waits.last() <= Some(&1_000),
        "{waits:?}"
    );
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let tasks: Vec<_> = due
        .into_iter()
        .map(|(_, dialling)| {
            let (now, most) = (Arc::clone(&now), Arc::clone(&most));
            tokio::spawn(async move {
                let _permit = dialling.turn().await;
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(200)).await;
                now.fetch_sub(1, Ordering::SeqCst);
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(most.load(Ordering::SeqCst), AT_ONCE);
>>>>>>> theirs
}
