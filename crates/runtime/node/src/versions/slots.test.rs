use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::versions::store::Policy;
use crate::versions::testing::{Bench, sandbox};

fn other() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w7").unwrap()
}

fn open(bench: &Bench, sandbox: SandboxId, create: bool) -> Result<Option<VersionStore>> {
    VersionStore::open(&bench.root, sandbox, Policy::default(), create)
}

#[test]
fn every_caller_of_a_sandbox_has_the_one_store_object() {
    let bench = Bench::new(16);
    let stores = Stores::default();
    // A sandbox that never took a version leaves no slot behind.
    assert!(
        stores
            .get(sandbox(), 1, || open(&bench, sandbox(), false))
            .unwrap()
            .is_none()
    );
    assert!(stores.slots.lock().is_empty());
    let first = stores
        .get(sandbox(), 1, || open(&bench, sandbox(), true))
        .unwrap()
        .unwrap();
    let second = stores
        .get(sandbox(), 2, || panic!("opened twice"))
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert!(Arc::ptr_eq(&first, &stores.opened(sandbox()).unwrap()));
    assert!(stores.opened(other()).is_none());
    assert_eq!(stores.open_count(), 1);
}

#[test]
fn a_store_that_cannot_be_read_fails_its_own_calls_alone() {
    let mut bench = Bench::new(16);
    let stores = Stores::default();
    {
        let store = stores
            .get(sandbox(), 1, || open(&bench, sandbox(), true))
            .unwrap()
            .unwrap();
        bench.version(&mut store.lock(), 0, 1);
        let record = agentrun_chains::versions::record_name(0);
        std::fs::write(store.lock().dir().file(&record), b"{}").unwrap();
    }
    assert_eq!(stores.close_unused(10, |_| false), [sandbox()]);
    let error = stores
        .get(sandbox(), 11, || open(&bench, sandbox(), true))
        .unwrap_err();
    assert!(error.to_string().contains(".version"), "{error}");
    // The next call tries again, and another sandbox is served.
    assert!(
        stores
            .get(sandbox(), 12, || open(&bench, sandbox(), true))
            .is_err()
    );
    assert!(
        stores
            .get(other(), 12, || open(&bench, other(), true))
            .unwrap()
            .is_some()
    );
}

#[test]
fn while_one_store_opens_a_call_of_another_sandbox_passes() {
    let bench = Bench::new(16);
    let stores = Stores::default();
    let (entered, is_in) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (shared, root) = (&stores, &bench.root);
    std::thread::scope(|scope| {
        let slow = scope.spawn(move || {
            shared.get(sandbox(), 1, || {
                entered.send(()).unwrap();
                released.recv().unwrap();
                VersionStore::open(root, sandbox(), Policy::default(), true)
            })
        });
        is_in.recv_timeout(Duration::from_secs(10)).unwrap();
        // The open of the first store stands still: the other sandbox is served.
        let passed = stores
            .get(other(), 1, || open(&bench, other(), true))
            .unwrap();
        assert!(passed.is_some());
        release.send(()).unwrap();
        assert!(slow.join().unwrap().unwrap().is_some());
    });
    assert_eq!(stores.open_count(), 2);
}

#[test]
fn a_store_that_nobody_uses_is_closed_and_opened_again_at_the_next_call() {
    let mut bench = Bench::new(16);
    let stores = Stores::default();
    let store = stores
        .get(sandbox(), 100, || open(&bench, sandbox(), true))
        .unwrap()
        .unwrap();
    let id = bench.version(&mut store.lock(), 0, 1);
    // Somebody holds it; then it was used too lately; then something is on its way.
    assert!(stores.close_unused(200, |_| false).is_empty());
    drop(store);
    assert!(stores.close_unused(100, |_| false).is_empty());
    assert!(stores.close_unused(200, |_| true).is_empty());
    assert_eq!(stores.close_unused(200, |_| false), [sandbox()]);
    assert_eq!(stores.open_count(), 0);
    assert!(stores.slots.lock().is_empty());
    let again = stores
        .get(sandbox(), 300, || open(&bench, sandbox(), false))
        .unwrap()
        .unwrap();
    assert!(again.lock().version(id).is_some());
    drop(again);
    assert!(stores.remove(sandbox()).is_some());
    assert!(stores.remove(sandbox()).is_none());
}

#[test]
fn a_store_waits_for_its_compaction_once_and_one_thread_works_the_queue() {
    let queue = CompactQueue::default();
    assert_eq!(queue.waiting(), (0, None));
    // The first event starts the thread; the others find one.
    assert!(queue.push(sandbox()));
    assert!(!queue.push(sandbox()));
    assert!(!queue.push(other()));
    let (waiting, oldest) = queue.waiting();
    assert_eq!(waiting, 2);
    assert!(oldest.is_some());
    assert_eq!(queue.next(), Some(sandbox()));
    // An event for the store that is being worked on puts it in again, behind the others.
    assert!(!queue.push(sandbox()));
    queue.done(sandbox(), AfterTurn::Rests);
    assert_eq!(queue.next(), Some(other()));
    // So does more work in it.
    queue.done(other(), AfterTurn::Again);
    assert_eq!(queue.next(), Some(sandbox()));
    queue.done(sandbox(), AfterTurn::Rests);
    assert_eq!(queue.next(), Some(other()));
    queue.done(other(), AfterTurn::Rests);
    // The queue is empty and the thread is gone in one step: the next event starts one.
    assert_eq!(queue.next(), None);
    assert!(queue.push(other()));
    assert_eq!(queue.next(), Some(other()));
    queue.done(other(), AfterTurn::Rests);
    assert_eq!(queue.next(), None);
}

#[test]
fn a_store_whose_fold_found_no_room_waits_until_it_is_asked_for_or_has_an_event() {
    let queue = CompactQueue::default();
    assert!(queue.push(sandbox()));
    assert_eq!(queue.next(), Some(sandbox()));
    queue.done(sandbox(), AfterTurn::WaitsForRoom);
    assert_eq!(queue.waiting(), (1, None));
    // The thread does not turn round and round on a full node.
    assert_eq!(queue.next(), None);
    assert_eq!(queue.take_without_room(), [sandbox()]);
    assert!(queue.take_without_room().is_empty());
    // An event that came during the turn has it in the queue: it waits there alone.
    assert!(queue.push(sandbox()));
    assert_eq!(queue.next(), Some(sandbox()));
    assert!(!queue.push(sandbox()));
    queue.done(sandbox(), AfterTurn::WaitsForRoom);
    assert!(queue.take_without_room().is_empty());
    assert_eq!(queue.next(), Some(sandbox()));
    queue.done(sandbox(), AfterTurn::WaitsForRoom);
    assert_eq!(queue.next(), None);
    assert!(queue.push(sandbox()));
    assert!(queue.take_without_room().is_empty());
}

#[test]
fn a_store_has_one_turn_at_a_time_on_two_threads() {
    let queue = CompactQueue::new(2);
    assert!(queue.push(sandbox()));
    assert!(queue.push(other()));
    assert!(!queue.push(other()));
    assert_eq!(queue.next(), Some(sandbox()));
    // The second thread finds the other store, and then only the one that is worked on.
    assert_eq!(queue.next(), Some(other()));
    assert!(!queue.push(sandbox()));
    queue.done(other(), AfterTurn::Rests);
    assert_eq!(queue.next(), None);
    // The first thread takes it once its turn is over.
    queue.done(sandbox(), AfterTurn::Rests);
    assert_eq!(queue.next(), Some(sandbox()));
}
