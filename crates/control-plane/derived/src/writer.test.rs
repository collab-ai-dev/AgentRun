use std::sync::Arc;
use std::sync::atomic::Ordering;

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
    (backend.clone(), DirectoryWriter::new(backend, config))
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
    assert_eq!(w.counts().dropped.load(Ordering::Relaxed), 2);
    assert_eq!(w.flush_once().await.unwrap(), 2);
    assert_eq!(w.flush_once().await.unwrap(), 1);
    assert_eq!(backend.keys().len(), 3);
    assert!(
        !backend
            .keys()
            .contains(&format!("cp:sandbox:{}", sandbox(0)))
    );
    assert_eq!(w.counts().written.load(Ordering::Relaxed), 3);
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
    assert_eq!(w.counts().failures.load(Ordering::Relaxed), 1);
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
    assert_eq!(w.counts().failures.load(Ordering::Relaxed), 3);
    let _ = stop_tx.send(());
    task.await.unwrap();
}
