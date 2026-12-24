use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::testkit;

const TICK: Duration = Duration::from_secs(1);

fn target(n: usize, address: &str) -> NodeTarget {
    NodeTarget {
        key: testkit::key(&format!("node-{n}"), 1),
        address: address.to_owned(),
    }
}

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
}
