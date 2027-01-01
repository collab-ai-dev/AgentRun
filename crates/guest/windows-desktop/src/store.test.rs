use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::record::RecordState;
use crate::record::tests::record;

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "agentrun-desktop-store-{name}-{}",
        std::process::id()
    ))
}

#[test]
fn a_record_is_published_whole_and_read_back() {
    let dir = folder("publish");
    let store = RecordStore::new(&dir);
    let lock = store.lock(LOCK_WAIT).unwrap();
    assert_eq!(lock.read().unwrap(), None);
    assert!(!has_record(&dir));
    let mut owned = record(3, RecordState::Preparing);
    for durability in [Durability::Synced, Durability::Unsynced] {
        owned.sandbox_id = format!("{durability:?}");
        lock.write(&owned, durability).unwrap();
        assert_eq!(lock.read().unwrap(), Some(owned.clone()));
    }
    // Two files are left: the lock and the record.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    assert!(has_record(&dir));
    drop(lock);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_lock_serializes_helpers() {
    let dir = folder("lock");
    let store = RecordStore::new(&dir);
    let held = store.lock(LOCK_WAIT).unwrap();
    let (taken, heard) = mpsc::channel();
    let waiter = {
        let store = store.clone();
        std::thread::spawn(move || {
            let _lock = store.lock(LOCK_WAIT).unwrap();
            taken.send(()).unwrap();
        })
    };
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
    drop(held);
    assert!(heard.recv_timeout(Duration::from_secs(5)).is_ok());
    waiter.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// The caller waits for both helpers: one that hangs must not hold the next for good.
#[test]
fn a_lock_that_is_not_given_back_is_refused_after_its_wait() {
    let dir = folder("held");
    let store = RecordStore::new(&dir);
    let _held = store.lock(LOCK_WAIT).unwrap();
    let asked = Instant::now();
    let error = store.lock(Duration::from_millis(120)).unwrap_err();
    assert!(error.to_string().contains("under way"), "{error}");
    assert!(asked.elapsed() >= Duration::from_millis(120));
    std::fs::remove_dir_all(dir).unwrap();
}
