use super::{check_shards, thread_slot};

#[test]
fn a_thread_keeps_its_slot_and_threads_differ() {
    let mine = thread_slot();
    assert_eq!(mine, thread_slot());
    let other = std::thread::spawn(thread_slot).join().unwrap();
    assert_ne!(mine, other);
}

#[test]
fn powers_of_two_pass() {
    check_shards(1);
    check_shards(8);
    check_shards(16);
    check_shards(64);
}

#[test]
#[should_panic(expected = "a sharded family has a power of two of shards")]
fn other_shard_counts_are_refused() {
    check_shards(std::hint::black_box(12));
}
