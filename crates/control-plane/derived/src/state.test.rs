use std::sync::Arc;

use super::*;
use crate::backend::MemoryBackend;
use crate::directory::{HintState, Owner, Warm};

const SANDBOX: &str = "ar1-tenant01-0000000000000000000000001-tagaaaaa";

fn sandbox() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

fn version(seq: u64) -> Version {
    Version {
        tenancy: 1,
        owner: Owner {
            node_id: "node-a".to_owned(),
            instance: "i".to_owned(),
        },
        seq,
    }
}

fn entry(seq: u64) -> Entry {
    Entry {
        sandbox_id: SANDBOX.to_owned(),
        data_plane_address: "https://a:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: version(seq),
    }
}

fn state() -> (Arc<MemoryBackend>, DerivedState<MemoryBackend>) {
    let backend = Arc::new(MemoryBackend::new(0));
    (
        backend.clone(),
        DerivedState::new(backend, DerivedConfig::api_server("cp")).unwrap(),
    )
}

#[tokio::test]
async fn a_publish_lands_locally_at_once_and_in_the_shared_directory_through_the_writer() {
    let (backend, s) = state();
    assert_eq!(s.publish(entry(1)).unwrap(), Answer::Written);
    assert_eq!(s.lookup(&sandbox()).await, Hint::Local(entry(1)));
    assert!(backend.keys().is_empty());
    s.writer().flush_once().await.unwrap();
    assert_eq!(backend.keys().len(), 1);
    // Another replica finds it in the shared directory and keeps it locally.
    let other = DerivedState::new(backend.clone(), DerivedConfig::api_server("cp")).unwrap();
    assert_eq!(other.lookup(&sandbox()).await, Hint::Shared(entry(1)));
    assert_eq!(other.view().get(&sandbox()), Some(entry(1)));
    assert_eq!(s.remove(&sandbox(), version(1)), Answer::Written);
    s.writer().flush_once().await.unwrap();
    assert!(backend.keys().is_empty());
    assert_eq!(s.lookup(&sandbox()).await, Hint::None);
}

#[tokio::test]
async fn a_failed_shared_read_is_skipped_and_counted() {
    let (backend, s) = state();
    backend.fail_next(1);
    assert_eq!(s.lookup(&sandbox()).await, Hint::None);
    assert_eq!(s.read_failures(), 1);
}

#[tokio::test]
async fn idle_warm_stock_is_no_hint_and_an_invalid_entry_is_refused() {
    let (_, s) = state();
    let mut idle = entry(1);
    idle.warm = Some(Warm::Idle);
    s.publish(idle).unwrap();
    assert_eq!(s.lookup(&sandbox()).await, Hint::None);
    let mut bad = entry(2);
    bad.sandbox_id = "nope".to_owned();
    assert!(s.publish(bad).is_err());
    let config = DerivedConfig {
        deadline_ms: 0,
        ..DerivedConfig::api_server("cp")
    };
    assert!(DerivedState::new(Arc::new(MemoryBackend::new(0)), config).is_err());
    assert_eq!(s.config().key_prefix, "cp");
    assert!(matches!(
        s.deadlines().read("n", "i").await,
        crate::DeadlineView::Unknown
    ));
}

#[tokio::test]
async fn a_replica_without_a_shared_store_keeps_its_view_alone() {
    let s = DerivedState::new(
        Arc::new(crate::backend::NoBackend),
        DerivedConfig::api_server("cp"),
    )
    .unwrap();
    s.publish(entry(1)).unwrap();
    assert_eq!(s.writer().pending(), 0, "nothing waits for a store");
    assert_eq!(s.lookup(&sandbox()).await, Hint::Local(entry(1)));
    assert_eq!(s.remove(&sandbox(), version(1)), Answer::Written);
    assert_eq!(s.lookup(&sandbox()).await, Hint::None);
    assert_eq!(s.read_failures(), 0);
}
