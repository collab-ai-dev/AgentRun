use std::sync::Arc;
use std::sync::Barrier;

use super::{BufferPool, CLASSES, Decoded, MIN_BYTES, class_bytes, class_holding, class_of};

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

#[test]
fn two_threads_take_from_different_shards() {
    let pool = Arc::new(BufferPool::with_shards(4 << 20, 64));
    let given = Arc::new(Barrier::new(2));
    let taken = Arc::new(Barrier::new(2));
    let threads: Vec<_> = (0..2)
        .map(|_| {
            let pool = Arc::clone(&pool);
            let given = Arc::clone(&given);
            let taken = Arc::clone(&taken);
            std::thread::spawn(move || {
                let buffer = pool.take(64 << 10);
                let at = buffer.as_ptr() as usize;
                pool.give_back(buffer);
                given.wait();
                // Each thread finds the buffer it gave back in its own shard.
                let again = pool.take(64 << 10);
                let same = again.as_ptr() as usize == at;
                taken.wait();
                same
            })
        })
        .collect();
    for thread in threads {
        assert!(thread.join().unwrap());
    }
}

#[test]
fn a_decoded_block_returns_its_buffer_on_drop() {
    // The process pool is shared with every other test thread: count on this thread's shard
    // through the allocation it hands back.
    let buffer = Decoded::buffer(32 << 10);
    let at = buffer.as_ptr();
    let decoded = Decoded::from(buffer);
    assert_eq!(decoded.len(), 32 << 10);
    assert!(decoded.capacity() >= 32 << 10);
    drop(decoded);
    let again = Decoded::buffer(32 << 10);
    assert_eq!(again.as_ptr(), at);
}
