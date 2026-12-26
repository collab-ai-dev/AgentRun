use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use proptest::prelude::*;
use tokio::sync::Semaphore;

use super::*;
use crate::backend::MemoryBackend;
use crate::directory::{Entry, HintState, Owner, Version};

fn version(seq: u64) -> Version {
    Version {
        tenancy: 0,
        owner: Owner {
            node_id: "a".to_owned(),
            instance: "i".to_owned(),
        },
        seq,
    }
}

fn sandbox(n: u32) -> String {
    format!("ar1-tenant01-{n:025}-tagaaaaa")
}

fn publish(n: u32, seq: u64) -> Change {
    Change::Publish(Entry {
        sandbox_id: sandbox(n),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: version(seq),
    })
}

fn writer(batch: usize, pending: usize) -> (Arc<MemoryBackend>, DirectoryWriter<MemoryBackend>) {
    let backend = Arc::new(MemoryBackend::new(0));
    let config = DerivedConfig {
        directory_batch_max: batch,
        directory_pending_max: pending,
        ..DerivedConfig::api_server("cp")
    };
    let writer = DirectoryWriter {
        // Its own families: the process's are shared by every test.
        metrics: Box::leak(Box::new(DerivedMetrics::new())),
        ..DirectoryWriter::new(backend.clone(), config)
    };
    (backend, writer)
}

fn counted(w: &DirectoryWriter<MemoryBackend>, result: ChangeLabel) -> u64 {
    w.metrics.directory_changes_total.get(result)
}

fn key(n: u32) -> String {
    format!("cp:sandbox:{}", sandbox(n))
}

#[tokio::test]
async fn the_queue_keeps_the_newest_change_per_sandbox() {
    let (backend, w) = writer(512, 16);
    w.enqueue(publish(1, 3));
    w.enqueue(publish(1, 2));
    w.enqueue(publish(1, 4));
    w.enqueue(Change::Remove {
        sandbox_id: sandbox(1),
        version: version(4),
    });
    w.enqueue(publish(2, 1));
    assert_eq!(w.pending(), 2);
    assert_eq!(w.flush_once().await.unwrap(), 2);
    assert_eq!(backend.keys(), vec![format!("cp:sandbox:{}", sandbox(2))]);
}

#[tokio::test]
async fn a_batch_is_bounded_and_the_oldest_is_dropped_past_the_queue() {
    let (backend, w) = writer(2, 3);
    for n in 0..5 {
        w.enqueue(publish(n, 1));
    }
    assert_eq!(w.pending(), 3);
    assert_eq!(counted(&w, ChangeLabel::Dropped), 2);
    assert_eq!(w.metrics.directory_pending.value(), 3);
    assert_eq!(w.flush_once().await.unwrap(), 2);
    assert_eq!(w.flush_once().await.unwrap(), 1);
    assert_eq!(backend.keys().len(), 3);
    assert!(
        !backend
            .keys()
            .contains(&format!("cp:sandbox:{}", sandbox(0)))
    );
    assert_eq!(counted(&w, ChangeLabel::Written), 3);
    assert_eq!(w.metrics.directory_pending.value(), 0);
}

#[tokio::test]
async fn a_failed_change_is_kept_and_merged_with_the_next_batch() {
    let (backend, w) = writer(10, 16);
    w.enqueue(publish(1, 1));
    w.enqueue(publish(2, 1));
    backend.fail_next(1);
    assert!(w.flush_once().await.is_err());
    assert_eq!(w.pending(), 2, "nothing of the failed batch is lost");
    w.enqueue(publish(1, 2));
    assert_eq!(w.flush_once().await.unwrap(), 2);
    let stored = backend
        .read(&format!("cp:sandbox:{}", sandbox(1)), &sandbox(1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.version.seq, 2,
        "the newer change merged into the retry"
    );
    assert_eq!(counted(&w, ChangeLabel::Failed), 2);
}

#[tokio::test]
async fn the_loop_sends_at_once_and_retries_after_a_failure() {
    let (backend, w) = writer(10, 16);
    let w = Arc::new(w);
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(w.clone().run(async move {
        let _ = stop_rx.await;
    }));
    backend.fail_next(3);
    w.enqueue(publish(1, 1));
    for _ in 0..200 {
        if !backend.keys().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(
        backend.keys().len(),
        1,
        "the change landed after its retries"
    );
    assert_eq!(counted(&w, ChangeLabel::Failed), 3);
    let _ = stop_tx.send(());
    task.await.unwrap();
}

/// A writer of rounds of two whose store has taken the change of sandbox 1 and does not answer,
/// with the store's answers.
async fn hung() -> (
    Arc<MemoryBackend>,
    Arc<DirectoryWriter<MemoryBackend>>,
    Arc<Semaphore>,
) {
    let (backend, w) = writer(2, 4);
    let (answers, w) = (backend.hold_rounds(), Arc::new(w));
    tokio::spawn(w.clone().run(std::future::pending()));
    w.enqueue(publish(1, 1));
    settle().await;
    assert_eq!(
        (backend.calls(), w.pending()),
        (1, 0),
        "sent alone, at once"
    );
    (backend, w, answers)
}

/// Lets the loop run as far as it can.
async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn what_changes_while_a_round_is_out_goes_with_the_next_ones() {
    let (backend, w, answers) = hung().await;
    w.enqueue_all((2..5).map(|n| publish(n, 1)));
    settle().await;
    assert_eq!(
        (backend.calls(), w.pending()),
        (1, 3),
        "one round at a time"
    );
    for (calls, waiting) in [(2, 1), (3, 0), (3, 0)] {
        answers.add_permits(1);
        settle().await;
        assert_eq!((backend.calls(), w.pending()), (calls, waiting));
    }
    assert_eq!(backend.keys().len(), 4);
}

/// Callers queue their changes on the way to an answer: a store that hangs is none of their wait.
#[tokio::test]
async fn a_store_that_hangs_holds_up_no_change_and_the_bound_stands() {
    let (backend, w, _answers) = hung().await;
    for n in 2..10 {
        w.enqueue(publish(n, 1));
        assert_eq!(w.pending(), usize::try_from(n - 1).unwrap().min(4));
    }
    settle().await;
    assert_eq!((backend.calls(), w.pending()), (1, 4));
    assert_eq!(counted(&w, ChangeLabel::Dropped), 4);
}

#[tokio::test]
async fn a_key_the_store_refuses_holds_nothing_up() {
    let (backend, w) = writer(512, 1_024);
    backend.refuse(key(3));
    for n in 0..100 {
        w.enqueue(publish(n, 1));
    }
    assert_eq!(w.flush_once().await.unwrap(), 100);
    assert_eq!((backend.keys().len(), w.pending()), (99, 0));
    assert_eq!(counted(&w, ChangeLabel::Refused), 1);
    assert_eq!(counted(&w, ChangeLabel::Written), 99);
}

#[tokio::test]
async fn an_outage_keeps_the_changes_and_their_age() {
    let (backend, w) = writer(512, 4);
    for n in 0..3 {
        w.enqueue(publish(n, 1));
    }
    backend.fail_next(1);
    assert!(w.flush_once().await.is_err());
    // The oldest is still the first to go.
    w.enqueue_all([publish(3, 1), publish(4, 1)]);
    w.flush_once().await.unwrap();
    let kept: Vec<String> = (1..5).map(key).collect();
    assert_eq!(backend.keys(), kept);
}

#[tokio::test(start_paused = true)]
async fn the_oldest_change_says_how_long_the_store_is_away() {
    let (backend, w) = writer(512, 16);
    let oldest = || w.metrics.directory_oldest_pending_seconds.get(());
    w.enqueue(publish(1, 1));
    tokio::time::advance(Duration::from_secs(40)).await;
    w.enqueue(publish(2, 1));
    assert_eq!(oldest(), 40);
    backend.fail_next(1);
    w.flush_once().await.unwrap_err();
    tokio::time::advance(Duration::from_secs(20)).await;
    // The newer change of the sandbox that waited longest takes its place.
    w.enqueue(publish(1, 2));
    assert_eq!(oldest(), 20);
    w.flush_once().await.unwrap();
    assert_eq!(oldest(), 0);
}

#[tokio::test]
async fn a_change_that_comes_back_replaces_no_newer_one() {
    // What waits by the time the round comes back, and what is sent then.
    let other_owner = |seq| {
        let mut change = publish(1, seq);
        if let Change::Publish(entry) = &mut change {
            entry.version.owner.node_id = "b".to_owned();
        }
        change
    };
    let removal = Change::Remove {
        sandbox_id: sandbox(1),
        version: version(5),
    };
    for (sent, meanwhile, kept) in [
        (publish(1, 5), publish(1, 6), publish(1, 6)),
        (publish(1, 5), removal.clone(), removal.clone()),
        (removal.clone(), publish(1, 6), publish(1, 6)),
        (removal.clone(), publish(1, 5), removal),
        (publish(1, 5), other_owner(1), other_owner(1)),
    ] {
        let (_, w) = writer(512, 16);
        let since = Instant::now();
        for (change, age) in [(meanwhile, 9), (sent, 2)] {
            w.queue.lock().keep(Waiting { change, age, since });
        }
        let waiting = w.queue.lock().pop_oldest().unwrap();
        assert_eq!(waiting.change, kept);
        assert!(w.queue.lock().by_age.is_empty(), "one place a change");
    }
}

#[tokio::test(start_paused = true)]
async fn a_stop_sends_what_waits_and_waits_for_no_store() {
    for (failures, left) in [(0, 0), (usize::MAX, 600)] {
        let (backend, w) = writer(512, 1_024);
        let w = Arc::new(w);
        backend.fail_next(failures);
        w.enqueue_all((0..600).map(|n| publish(n, 1)));
        let began = Instant::now();
        Arc::clone(&w).run(std::future::ready(())).await;
        assert!(began.elapsed() <= STOP_FLUSH + RETRY_MAX);
        assert_eq!(w.pending(), left);
    }
}

/// What becomes of the queue.
#[derive(Clone, Debug)]
enum Step {
    /// A change of one of three sandboxes, at a tenancy and a sequence of it.
    Change {
        of: u32,
        tenancy: u64,
        seq: u64,
        removes: bool,
    },
    /// The store does not answer the next round.
    Fails,
    /// The store answers it.
    Sends,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (0u32..3, 0u64..3, 0u64..5, any::<bool>()).prop_map(
            |(of, tenancy, seq, removes)| Step::Change { of, tenancy, seq, removes }
        ),
        2 => Just(Step::Fails),
        1 => Just(Step::Sends),
    ]
}

proptest! {
    /// The copy every replica reads is what was last written: a change that a failed round brought
    /// back over a newer one would send callers to a node that has not had the sandbox for long.
    #[test]
    fn the_newest_change_of_each_sandbox_is_the_one_sent(
        steps in proptest::collection::vec(step(), 1..60),
        bound in 1usize..4,
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let (backend, w) = writer(512, 16);
            let (away, narrow) = writer(512, bound);
            away.fail_next(usize::MAX);
            let mut changed = BTreeSet::new();
            // By (tenancy, sequence, a removal over a publish), since the last round that arrived.
            let mut newest: BTreeMap<u32, (u64, u64, bool)> = BTreeMap::new();
            for step in steps {
                match step {
                    Step::Change { of, tenancy, seq, removes } => {
                        let at = Version { tenancy, ..version(seq) };
                        let mut change = publish(of, seq);
                        match &mut change {
                            Change::Publish(entry) if !removes => entry.version = at,
                            _ => change = Change::Remove { sandbox_id: sandbox(of), version: at },
                        }
                        narrow.enqueue(change.clone());
                        changed.insert(of);
                        assert_eq!(narrow.pending(), bound.min(changed.len()));
                        w.enqueue(change);
                        let held = newest.entry(of).or_default();
                        *held = (*held).max((tenancy, seq, removes));
                    }
                    Step::Fails => {
                        backend.fail_next(1);
                        assert_eq!(w.flush_once().await.is_err(), !newest.is_empty());
                        backend.fail_next(0);
                        assert_eq!(narrow.flush_once().await.is_err(), !changed.is_empty());
                        assert_eq!(narrow.pending(), bound.min(changed.len()));
                    }
                    Step::Sends => {
                        w.flush_once().await.unwrap();
                        newest.clear();
                    }
                }
                assert_eq!(w.pending(), newest.len());
            }
            let waiting = std::iter::from_fn(|| w.queue.lock().pop_oldest());
            for Waiting { change, .. } in waiting {
                let of = (0..3).find(|n| sandbox(*n) == change.sandbox_id()).unwrap();
                let removes = matches!(change, Change::Remove { .. });
                let version = change.version();
                assert_eq!((version.tenancy, version.seq, removes), newest[&of]);
            }
        });
    }
}
