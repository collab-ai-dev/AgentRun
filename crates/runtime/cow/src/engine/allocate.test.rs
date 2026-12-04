use super::*;

#[test]
fn zero_and_out_of_range_shifts_allocate_nothing() {
    assert!(AllocateAhead::new(0, 100).is_none());
    assert!(AllocateAhead::new(MAX_ALLOCATE_AHEAD + 1, 100).is_none());
    let policy = AllocateAhead::new(3, 100).unwrap();
    assert_eq!(policy.chunk_bytes(), 8 * BLOCK);
}

#[test]
fn a_small_write_allocates_the_chunks_it_touches_once() {
    let mut policy = AllocateAhead::new(3, 100).unwrap();
    assert_eq!(policy.plan(0, 4096, |_| false), [Some(0..8), None]);
    assert_eq!(policy.plan(4096, 4096, |_| false), [None, None]);
    // A write across a chunk boundary touches two chunks.
    assert_eq!(
        policy.plan(15 * BLOCK, 2 * BLOCK, |_| false),
        [Some(8..16), Some(16..24)]
    );
    // The last chunk ends at the disk's end.
    assert_eq!(
        policy.plan(98 * BLOCK, 512, |_| false),
        [Some(96..100), None]
    );
}

#[test]
fn a_write_of_a_chunk_or_more_or_into_data_allocates_nothing() {
    let mut policy = AllocateAhead::new(2, 100).unwrap();
    assert_eq!(policy.plan(0, 4 * BLOCK, |_| false), [None, None]);
    assert_eq!(policy.plan(0, 0, |_| false), [None, None]);
    assert_eq!(policy.plan(0, BLOCK, |r| r.contains(&2)), [None, None]);
    // Not remembered: the chunk is allocated once it holds no data.
    assert_eq!(policy.plan(0, BLOCK, |_| false), [Some(0..4), None]);
}

#[test]
fn only_the_last_32_chunks_are_remembered() {
    let mut policy = AllocateAhead::new(1, 1 << 20).unwrap();
    for chunk in 0..RECENT_CHUNKS as u64 {
        assert!(policy.plan(chunk * 2 * BLOCK, BLOCK, |_| false)[0].is_some());
    }
    assert!(policy.plan(0, BLOCK, |_| false)[0].is_none());
    assert!(policy.plan(64 * 2 * BLOCK, BLOCK, |_| false)[0].is_some());
    // Chunk 0 was the oldest; it was forgotten.
    assert!(policy.plan(0, BLOCK, |_| false)[0].is_some());
}
