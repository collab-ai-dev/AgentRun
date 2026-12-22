use std::sync::Arc;
use std::sync::Barrier;

use super::{
    BufferPool, CLASSES, Decoded, MIN_BYTES, THREAD_SHARD, class_bytes, class_holding, class_of,
};

#[test]
fn a_class_holds_its_size_and_the_next_one_up_takes_the_class_above() {
    assert_eq!(class_of(0), Some(0));
    assert_eq!(class_of(1), Some(0));
    assert_eq!(class_of(MIN_BYTES), Some(0));
    assert_eq!(class_of(MIN_BYTES + 1), Some(1));
    assert_eq!(class_of(64 << 10), Some(4));
    assert_eq!(class_of((64 << 10) + 1), Some(5));
    assert_eq!(class_of(4 << 20), Some(CLASSES - 1));
    assert_eq!(class_bytes(CLASSES - 1), 4 << 20);
    assert_eq!(class_holding(64 << 10), Some(4));
    assert_eq!(class_holding((64 << 10) + 100), Some(4));
    assert_eq!(class_holding(MIN_BYTES - 1), None);

    let pool = BufferPool::with_shards(1 << 20, 1);
    let buffer = pool.take(5000);
    assert_eq!(buffer.len(), 5000);
    assert!(buffer.capacity() >= 8192);
}

#[test]
fn a_buffer_above_the_largest_class_is_not_pooled() {
    assert_eq!(class_of((4 << 20) + 1), None);
    assert_eq!(class_holding(8 << 20), None);
    let pool = BufferPool::with_shards(64 << 20, 1);
    let big = pool.take((4 << 20) + 1);
    assert_eq!(big.len(), (4 << 20) + 1);
    pool.give_back(big);
    assert_eq!(pool.kept_bytes(), 0);
}

#[test]
fn a_buffer_given_back_is_taken_again_with_its_allocation() {
    let pool = BufferPool::with_shards(1 << 20, 1);
    let mut first = pool.take(64 << 10);
    first[0] = 7;
    let at = first.as_ptr();
    pool.give_back(first);
    assert_eq!(pool.kept_bytes(), 64 << 10);
    let again = pool.take(60 << 10);
    assert_eq!(again.as_ptr(), at);
    assert_eq!(again.len(), 60 << 10);
    // Not zeroed: the decode that takes it overwrites what it reads back.
    assert_eq!(again[0], 7);
    assert_eq!(pool.kept_bytes(), 0);
}

#[test]
fn a_buffer_given_back_on_another_thread_is_taken_again() {
    let pool = Arc::new(BufferPool::new(32 << 20));
    let buffer = pool.take(64 << 10);
    let at = buffer.as_ptr() as usize;
    // Another thread drops it, into a shard that is not this thread's.
    let other = Arc::clone(&pool);
    std::thread::spawn(move || other.give_back(buffer))
        .join()
        .unwrap();
    assert_eq!(pool.kept_bytes(), 64 << 10);
    let again = pool.take(64 << 10);
    assert_eq!(again.as_ptr() as usize, at, "the allocation is reused");
    assert_eq!(pool.kept_bytes(), 0);
}

#[test]
fn the_pool_keeps_no_more_than_its_bound() {
    let pool = Arc::new(BufferPool::with_shards(256 << 10, 4));
    let mut ours: Vec<Vec<u8>> = (0..12).map(|_| pool.take(64 << 10)).collect();
    // Half given back on another thread, half on this one: each shard keeps one, the rest go.
    let theirs = ours.split_off(6);
    let other = Arc::clone(&pool);
    std::thread::spawn(move || {
        for buffer in theirs {
            other.give_back(buffer);
        }
    })
    .join()
    .unwrap();
    for buffer in ours {
        pool.give_back(buffer);
    }
    assert_eq!(pool.kept_bytes(), 256 << 10);
    let held: usize = pool.shards.iter().map(|shard| shard.0.lock().kept).sum();
    assert_eq!(held, 256 << 10);
    assert!(
        pool.shards
            .iter()
            .all(|shard| shard.0.lock().kept <= 64 << 10)
    );
}

#[test]
fn an_empty_buffer_reuses_an_allocation_and_zeroes_nothing() {
    let pool = BufferPool::with_shards(1 << 20, 1);
    let mut first = pool.take(64 << 10);
    first[0] = 9;
    let at = first.as_ptr();
    pool.give_back(first);
    let again = pool.take_empty(60 << 10);
    assert_eq!(again.as_ptr(), at);
    assert!(again.is_empty());
    assert!(again.capacity() >= 64 << 10);
    let fresh = pool.take_empty(10 << 10);
    assert!(fresh.is_empty());
    assert!(fresh.capacity() >= 16 << 10);
}

#[test]
fn give_back_beyond_a_shards_share_frees_the_buffer() {
    let pool = BufferPool::with_shards(128 << 10, 1);
    let a = pool.take(64 << 10);
    let b = pool.take(64 << 10);
    let c = pool.take(64 << 10);
    pool.give_back(a);
    pool.give_back(b);
    assert_eq!(pool.kept_bytes(), 128 << 10);
    pool.give_back(c);
    assert_eq!(pool.kept_bytes(), 128 << 10);
}

#[test]
fn kept_bytes_account_takes_and_gives() {
    let pool = BufferPool::with_shards(1 << 20, 1);
    let small = pool.take(4096);
    let large = pool.take(16 << 10);
    pool.give_back(small);
    pool.give_back(large);
    assert_eq!(pool.kept_bytes(), (4 << 10) + (16 << 10));
    let _ = pool.take(4096);
    assert_eq!(pool.kept_bytes(), 16 << 10);
}

/// Two threads that each take a buffer of `pool` at once, give it back and take again: the shard
/// of each, and whether it took its own buffer again.
fn take_again_on_two_threads(pool: &Arc<BufferPool>) -> Vec<(usize, bool)> {
    let allocated = Arc::new(Barrier::new(2));
    let given = Arc::new(Barrier::new(2));
    let taken = Arc::new(Barrier::new(2));
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let pool = Arc::clone(pool);
            let allocated = Arc::clone(&allocated);
            let given = Arc::clone(&given);
            let taken = Arc::clone(&taken);
            std::thread::spawn(move || {
                let buffer = pool.take(64 << 10);
                let at = buffer.as_ptr() as usize;
                // Both allocate before either gives back: a take finds another shard's buffer
                // where its own has none.
                allocated.wait();
                pool.give_back(buffer);
                given.wait();
                // Each thread finds the buffer it gave back in its own shard.
                let again = pool.take(64 << 10);
                let same = again.as_ptr() as usize == at;
                taken.wait();
                (THREAD_SHARD.with(|n| *n) % pool.shards.len(), same)
            })
        })
        .collect();
    threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect()
}

#[test]
fn two_threads_take_from_different_shards() {
    // The other tests' threads draw shard numbers from the same count: two threads whose numbers
    // came 64 apart share a shard, and say nothing of two shards. Another two draw again.
    let apart = (0..8)
        .map(|_| take_again_on_two_threads(&Arc::new(BufferPool::with_shards(4 << 20, 64))))
        .find(|threads| threads[0].0 != threads[1].0)
        .expect("two threads on different shards");
    assert!(apart.iter().all(|(_, same)| *same), "{apart:?}");
}

#[test]
fn a_decoded_block_returns_its_buffer_on_drop() {
    // The process pool is shared with every other test thread, any of which may take a buffer
    // from this thread's shard between the drop and the take: one of a few tries reuses it.
    let reused = (0..4).any(|_| {
        let buffer = Decoded::buffer(32 << 10);
        let at = buffer.as_ptr();
        let decoded = Decoded::from(buffer);
        assert_eq!(decoded.len(), 32 << 10);
        assert!(decoded.capacity() >= 32 << 10);
        drop(decoded);
        let again = Decoded::from(Decoded::buffer(32 << 10));
        again.as_ptr() == at
    });
    assert!(reused);
}

#[test]
fn the_kept_total_never_wraps_while_threads_take_and_give_back_at_once() {
    // One shard: a take on one thread finds the buffer another gave back an instant before.
    let pool = Arc::new(BufferPool::with_shards(1 << 20, 1));
    let bound = 1 << 20;
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watcher = {
        let (pool, done) = (Arc::clone(&pool), Arc::clone(&done));
        std::thread::spawn(move || {
            let mut most = 0;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                most = most.max(pool.kept_bytes());
            }
            most
        })
    };
    let workers: Vec<_> = (0..64)
        .map(|_| {
            let pool = Arc::clone(&pool);
            std::thread::spawn(move || {
                for _ in 0..20_000 {
                    let buffer = pool.take(4096);
                    pool.give_back(buffer);
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let most = watcher.join().unwrap();
    assert!(most <= bound, "the kept total read {most}, past the bound");
    let held: usize = pool.shards.iter().map(|shard| shard.0.lock().kept).sum();
    assert_eq!(pool.kept_bytes(), held);
}
