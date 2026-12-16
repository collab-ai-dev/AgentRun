use super::{SPARE_BYTES, Spares};

#[test]
fn here_is_stable_for_a_thread_and_differs_across_threads() {
    let spares = Spares::new(SPARE_BYTES, 64);
    let mine = spares.here() as *const _ as usize;
    assert_eq!(spares.here() as *const _ as usize, mine);
    let theirs = std::thread::scope(|scope| {
        scope
            .spawn(|| spares.here() as *const _ as usize)
            .join()
            .unwrap()
    });
    assert_ne!(theirs, mine);
}

#[test]
fn a_lend_with_no_spare_allocates() {
    let spares = Spares::new(1 << 20, 1);
    let buffer = spares.here().lend(100_000);
    assert_eq!(buffer.len(), 100_000);
    assert!(buffer.capacity() >= 128 << 10);
    assert_eq!(spares.kept_bytes(), 0);
}

#[test]
fn a_spare_given_back_is_lent_again_with_its_allocation() {
    let spares = Spares::new(1 << 20, 1);
    let shard = spares.here();
    let buffer = shard.lend(256 << 10);
    let at = buffer.as_ptr();
    shard.give_back(buffer);
    assert_eq!(spares.kept_bytes(), 256 << 10);
    let again = shard.lend(200 << 10);
    assert_eq!(again.as_ptr(), at);
    assert_eq!(again.len(), 200 << 10);
    assert_eq!(spares.kept_bytes(), 0);
}

#[test]
fn a_shard_keeps_no_more_than_its_share() {
    let spares = Spares::new(512 << 10, 2);
    let shard = spares.here();
    let a = shard.lend(256 << 10);
    let b = shard.lend(256 << 10);
    shard.give_back(a);
    shard.give_back(b);
    assert_eq!(spares.kept_bytes(), 256 << 10);
}
