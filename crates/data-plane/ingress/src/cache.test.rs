use std::sync::Arc;

use agentrun_identity::{NodeTag, TenantId};

use super::*;

fn id(n: u128) -> SandboxId {
    SandboxId::new(
        TenantId::parse("t0a1b2c3").unwrap(),
        n,
        NodeTag::parse("n9x8y7w6").unwrap(),
    )
}

#[test]
fn the_cache_keeps_to_its_size_and_holds_the_newest() {
    let cache = Cache::new(64);
    for n in 0..1_024 {
        cache.insert(id(n), n);
        assert_eq!(cache.get(&id(n)), Some(n));
    }
    assert_eq!(cache.len(), 64);
    assert_eq!(cache.get(&id(0)), None);
    let large = Cache::<u8>::new(65_536);
    assert_eq!((large.shards.len(), large.per_shard), (64, 1_024));
    let small = Cache::<u8>::new(100);
    assert_eq!((small.shards.len(), small.per_shard), (1, 100));
}

#[test]
fn an_entry_put_back_is_as_young_as_its_return() {
    let cache = Cache::new(64);
    cache.insert(id(1_000), 0);
    cache.remove_if(&id(1_000), |_| true);
    for n in 0..62 {
        cache.insert(id(n), 1);
    }
    cache.insert(id(1_000), 2);
    cache.insert(id(62), 1);
    assert_eq!(cache.len(), 64);
    // The queue's first place is the removed entry's: it takes neither the new one with it, nor
    // a place in the cache.
    cache.insert(id(63), 1);
    assert_eq!(cache.get(&id(1_000)), Some(2));
    assert_eq!(cache.get(&id(0)), None, "the oldest went");
    assert_eq!(cache.len(), 64);
}

#[test]
fn a_new_value_keeps_the_entry_and_removals_leave_the_queue_bounded() {
    let cache = Cache::new(64);
    cache.insert(id(1), "a");
    cache.insert(id(1), "b");
    assert_eq!((cache.len(), cache.get(&id(1))), (1, Some("b")));
    cache.remove_if(&id(1), |value| *value == "a");
    assert_eq!(cache.get(&id(1)), Some("b"), "another value stays");
    for n in 0..10_000 {
        cache.insert(id(n), "x");
        cache.remove_if(&id(n), |_| true);
    }
    assert!(cache.is_empty());
    assert!(cache.shards[0].inner.lock().order.len() <= 129);
    cache.insert(id(1), "x");
    cache.insert(id(2), "y");
    assert_eq!(cache.retain(|value| *value == "y"), 1);
    assert_eq!((cache.len(), cache.get(&id(2))), (1, Some("y")));
}

#[test]
fn a_read_of_an_empty_shard_takes_no_lock() {
    let cache = Arc::new(Cache::<u8>::new(64));
    let _held = cache.shards[0].inner.lock();
    let reader = Arc::clone(&cache);
    let read = std::thread::spawn(move || reader.get(&id(1)));
    assert_eq!(read.join().unwrap(), None);
}
