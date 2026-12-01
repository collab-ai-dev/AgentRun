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
    let lock = store.lock().unwrap();
    assert_eq!(lock.read().unwrap(), None);
    assert!(!has_record(&dir));
    let owned = record(3, RecordState::Preparing);
    lock.write(&owned).unwrap();
    assert_eq!(lock.read().unwrap(), Some(owned));
    assert!(has_record(&dir));
    drop(lock);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_lock_serializes_helpers() {
    let dir = folder("lock");
    let store = RecordStore::new(&dir);
    let held = store.lock().unwrap();
    let (taken, heard) = mpsc::channel();
    let waiter = {
        let store = store.clone();
        std::thread::spawn(move || {
            let _lock = store.lock().unwrap();
            taken.send(()).unwrap();
        })
    };
    assert!(heard.recv_timeout(Duration::from_millis(100)).is_err());
    drop(held);
    assert!(heard.recv_timeout(Duration::from_secs(5)).is_ok());
    waiter.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
