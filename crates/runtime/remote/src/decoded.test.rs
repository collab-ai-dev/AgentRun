use agentrun_artifact_format::ObjectName;
use agentrun_layer_codec::{CHECKSUMMED, KeptBlocks};

use super::*;

fn name(seed: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", format!("{seed:02x}").repeat(32))).unwrap()
}

fn block(len: usize, fill: u8) -> Arc<Decoded> {
    let mut bytes = vec![fill; len];
    bytes[0] = fill ^ 0xff;
    Arc::new(Decoded::from(bytes))
}

fn key(object: u8, offset: u64, decoded: u32) -> BlockKey {
    BlockKey {
        object: name(object),
        offset,
        encoded: decoded / 2,
        decoded,
        representation: 1 | CHECKSUMMED,
    }
}

#[test]
fn a_key_names_the_object_the_place_the_lengths_and_the_representation() {
    let cache = DecodedCache::new(8 << 20);
    let kept = KeptBlocks::new(
        Arc::new(DecodedCache::new(8 << 20)) as Arc<dyn DecodedBlocks>,
        name(1),
        4096,
    );
    // The base of the layer is part of the frame's place in the object.
    assert_eq!(kept.key(0, 10, 20, 1).offset, 4096);
    assert_ne!(kept.key(0, 10, 20, 1), kept.key(64, 10, 20, 1));
    assert_ne!(kept.key(0, 10, 20, 1), kept.key(0, 11, 20, 1));
    assert_ne!(kept.key(0, 10, 20, 1), kept.key(0, 10, 21, 1));
    assert_ne!(kept.key(0, 10, 20, 1), kept.key(0, 10, 20, 2));
    let other = KeptBlocks::new(
        Arc::new(DecodedCache::new(8 << 20)) as Arc<dyn DecodedBlocks>,
        name(2),
        4096,
    );
    assert_ne!(kept.key(0, 10, 20, 1), other.key(0, 10, 20, 1));
    // A block of one key is served to its own key alone.
    let one = block(4096, 7);
    cache.insert(&key(1, 0, 4096), &one);
    assert!(cache.contains(&key(1, 0, 4096)));
    assert!(!cache.contains(&key(1, 4096, 4096)));
    assert!(!cache.contains(&key(2, 0, 4096)));
    assert!(!cache.contains(&key(1, 0, 8192)));
}

#[test]
fn the_first_insert_of_a_block_wins() {
    let cache = DecodedCache::new(8 << 20);
    let first = block(4096, 1);
    let second = block(4096, 2);
    cache.insert(&key(1, 0, 4096), &first);
    cache.insert(&key(1, 0, 4096), &second);
    let held = cache.get(&key(1, 0, 4096)).unwrap();
    assert_eq!(held[1], 1, "the first block is the one kept");
    assert_eq!(held[0], 1 ^ 0xff);
    assert_eq!(cache.report().blocks, 1);
}

#[test]
fn the_bound_counts_each_blocks_bookkeeping() {
    // A shard of 4 MiB, filled with 4 KiB blocks: without the bookkeeping it would hold 1,024.
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    assert_eq!(cache.shards(), 1);
    for n in 0..4096u64 {
        cache.insert(&key(1, n * 4096, 4096), &block(4096, n as u8));
    }
    let report = cache.report();
    assert!(
        report.held_bytes <= MIN_SHARD_BYTES as u64,
        "{} bytes held past the bound",
        report.held_bytes
    );
    assert!(
        report.blocks < 1024,
        "{} blocks is more than the bytes allow",
        report.blocks
    );
    assert!(report.blocks > 800, "{} blocks is too few", report.blocks);
}

#[test]
fn a_scan_does_not_push_out_the_blocks_that_are_read() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    // Blocks read twice stand in the main queue.
    let hot: Vec<BlockKey> = (0..8).map(|n| key(1, n * 65_536, 65_536)).collect();
    for (n, key) in hot.iter().enumerate() {
        cache.insert(key, &block(65_536, n as u8));
        assert!(cache.get(key).is_some());
        assert!(cache.get(key).is_some());
    }
    // A scan of blocks read once each.
    for n in 0..200u64 {
        let cold = key(2, n * 65_536, 65_536);
        cache.insert(&cold, &block(65_536, 0xaa));
    }
    let kept = hot.iter().filter(|key| cache.contains(key)).count();
    assert!(
        kept >= 6,
        "the scan pushed out {} of 8 hot blocks",
        8 - kept
    );
}

#[test]
fn a_block_the_shard_let_go_of_returns_to_the_main_queue() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    let ghost = key(1, 0, 65_536);
    cache.insert(&ghost, &block(65_536, 1));
    // Push it out unread: its key is remembered, the shard holding as many ghosts as blocks.
    for n in 1..72u64 {
        cache.insert(&key(1, n * 65_536, 65_536), &block(65_536, 2));
    }
    assert!(!cache.contains(&ghost));
    // It comes back: the ghost key admits it to the main queue, which a scan of the small
    // queue does not reach.
    cache.insert(&ghost, &block(65_536, 3));
    for n in 72..144u64 {
        cache.insert(&key(1, n * 65_536, 65_536), &block(65_536, 4));
    }
    assert!(cache.contains(&ghost), "a returning block was not kept");
    // A key let go of long ago is forgotten: the shard remembers no more ghosts than blocks.
    let forgotten = key(1, 65_536, 65_536);
    assert!(!cache.contains(&forgotten));
}

#[test]
fn a_cache_shards_by_its_capacity_and_never_past_sixty_four() {
    assert_eq!(DecodedCache::new(1 << 20).shards(), 1);
    assert_eq!(DecodedCache::new(MIN_SHARD_BYTES).shards(), 1);
    assert_eq!(DecodedCache::new(8 * MIN_SHARD_BYTES).shards(), 8);
    assert_eq!(DecodedCache::new(12 * MIN_SHARD_BYTES).shards(), 8);
    assert_eq!(
        DecodedCache::new(4096 * MIN_SHARD_BYTES).shards(),
        MAX_SHARDS
    );
    assert!(DecodedCache::of_mib(0).is_none());
    let cache = DecodedCache::of_mib(128).unwrap();
    assert_eq!(cache.capacity_bytes(), 128 << 20);
    assert_eq!(cache.shards(), 32);
}

#[test]
fn eight_threads_read_and_keep_blocks_at_once() {
    let cache = Arc::new(DecodedCache::new(16 * MIN_SHARD_BYTES));
    std::thread::scope(|scope| {
        for thread in 0..8u64 {
            let cache = Arc::clone(&cache);
            scope.spawn(move || {
                for n in 0..256u64 {
                    let key = key(1, ((thread * 256 + n) % 512) * 65_536, 65_536);
                    if cache.get(&key).is_none() {
                        cache.insert(&key, &block(65_536, n as u8));
                    }
                }
            });
        }
    });
    let report = cache.report();
    assert!(report.hits > 0 && report.misses > 0);
    assert!(report.held_bytes <= cache.capacity_bytes() as u64);
}

#[test]
fn ageing_releases_what_no_read_touched_and_sets_the_gauges() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    let read = key(1, 0, 65_536);
    let idle = key(1, 65_536, 65_536);
    cache.insert(&read, &block(65_536, 1));
    cache.insert(&idle, &block(65_536, 2));
    // One age: nothing is two ages old yet.
    assert_eq!(cache.age(IDLE_AGES), Released::default());
    assert!(cache.get(&read).is_some());
    let released = cache.age(IDLE_AGES);
    assert_eq!(released.blocks, 1, "the block no read touched is released");
    assert!(released.bytes >= 65_536);
    assert!(cache.contains(&read));
    assert!(!cache.contains(&idle));

    let metrics = crate::metrics::RemoteMetrics::new();
    cache.publish(&metrics, released);
    assert_eq!(
        metrics.decoded_cache_capacity_bytes.value(),
        MIN_SHARD_BYTES as i64
    );
    assert_eq!(metrics.decoded_cache_blocks.value(), 1);
    assert!(metrics.decoded_cache_held_bytes.value() >= 65_536);
    assert_eq!(metrics.decoded_cache_idle_released_blocks_total.value(), 1);
}

#[test]
fn reads_and_doubled_decodes_are_told_once() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    let metrics = crate::metrics::RemoteMetrics::new();
    let known = key(1, 0, 4096);
    assert!(cache.get(&known).is_none());
    assert!(cache.get(&known).is_none());
    // Two readers missed the block and both decoded it.
    cache.insert(&known, &block(4096, 1));
    cache.insert(&known, &block(4096, 1));
    assert!(cache.get(&known).is_some());
    let told = || {
        cache.publish(&metrics, Released::default());
        [
            metrics.decoded_cache_hits_total.value(),
            metrics.decoded_cache_misses_total.value(),
            metrics.decoded_cache_duplicate_decodes_total.value(),
        ]
    };
    assert_eq!(told(), [1, 2, 1]);
    assert_eq!(told(), [1, 2, 1], "what was told is not told again");
    assert!(cache.get(&known).is_some());
    assert_eq!(told(), [2, 2, 1]);
}

#[test]
fn a_check_of_what_it_holds_counts_no_read() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    cache.insert(&key(1, 0, 4096), &block(4096, 1));
    let before = cache.report();
    assert!(cache.contains(&key(1, 0, 4096)));
    assert!(!cache.contains(&key(1, 4096, 4096)));
    let after = cache.report();
    assert_eq!(
        (after.hits, after.misses),
        (before.hits, before.misses),
        "a check is no read"
    );
}

/// Each shard's tallies against what it holds: its bytes, its small queue's bytes, and one
/// queue place a block.
fn assert_consistent(cache: &DecodedCache) {
    for shard in &cache.shards {
        let state = read(&shard.state);
        let held: usize = state.blocks.values().map(|entry| entry.bytes).sum();
        let small: usize = state
            .blocks
            .values()
            .filter(|entry| entry.small)
            .map(|entry| entry.bytes)
            .sum();
        assert_eq!(state.held, held, "held bytes");
        assert_eq!(state.small_bytes, small, "small queue bytes");
        assert!(state.held <= shard.capacity, "past the shard's bound");
        assert_eq!(state.small.len() + state.main.len(), state.blocks.len());
        assert!(state.ghosts.len() <= state.blocks.len().max(1));
    }
}

#[test]
fn a_check_before_a_read_counts_and_marks_nothing() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    let checked = key(1, 0, 65_536);
    cache.insert(&checked, &block(65_536, 1));
    for _ in 0..10 {
        assert!(cache.contains(&checked));
        assert!(!cache.contains(&key(1, 65_536, 65_536)));
    }
    let report = cache.report();
    assert_eq!((report.hits, report.misses), (0, 0));
    // Checked and never read, it earned no credit: a scan pushes it out of the small queue.
    for n in 1..200u64 {
        cache.insert(&key(2, n * 65_536, 65_536), &block(65_536, 2));
    }
    assert!(!cache.contains(&checked), "a check credited the block");
}

#[test]
fn ageing_some_blocks_leaves_the_queues_consistent() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    // Blocks read once stand to enter the main queue; a scan fills the rest.
    let touched: Vec<BlockKey> = (0..16).map(|n| key(1, n * 65_536, 65_536)).collect();
    for key in &touched {
        cache.insert(key, &block(65_536, 1));
        assert!(cache.get(key).is_some());
    }
    for n in 0..80u64 {
        cache.insert(&key(2, n * 65_536, 65_536), &block(65_536, 2));
    }
    assert_consistent(&cache);
    assert_eq!(cache.age(IDLE_AGES), Released::default());
    for key in &touched[..8] {
        let _ = cache.get(key);
    }
    let released = cache.age(IDLE_AGES);
    assert!(
        released.blocks > 0,
        "what no read touched for two ages goes"
    );
    assert_consistent(&cache);

    // Filled again, eviction bounds the shard exactly: never past it, and within a block of it.
    let each = (65_536 + ENTRY_OVERHEAD) as u64;
    for n in 0..200u64 {
        cache.insert(&key(3, n * 65_536, 65_536), &block(65_536, 3));
        assert!(cache.report().held_bytes <= MIN_SHARD_BYTES as u64);
    }
    assert_consistent(&cache);
    assert!(cache.report().held_bytes + each > MIN_SHARD_BYTES as u64);
}

#[test]
fn a_cache_aged_empty_keeps_and_bounds_blocks_as_before() {
    let cache = DecodedCache::new(MIN_SHARD_BYTES);
    for n in 0..100u64 {
        cache.insert(&key(1, n * 65_536, 65_536), &block(65_536, 1));
    }
    assert_eq!(cache.age(IDLE_AGES), Released::default());
    let released = cache.age(IDLE_AGES);
    assert!(released.blocks > 0);
    let report = cache.report();
    assert_eq!((report.blocks, report.held_bytes), (0, 0));
    assert_consistent(&cache);

    // Emptied, the shard keeps and bounds blocks as a new one does.
    for n in 0..200u64 {
        cache.insert(&key(2, n * 65_536, 65_536), &block(65_536, 2));
    }
    let report = cache.report();
    assert!(report.held_bytes <= MIN_SHARD_BYTES as u64);
    assert!(report.blocks > 50, "{} blocks", report.blocks);
    assert!(cache.contains(&key(2, 199 * 65_536, 65_536)));
    assert_consistent(&cache);
}

#[test]
fn neighbouring_blocks_land_in_different_shards() {
    let cache = DecodedCache::new(64 * MIN_SHARD_BYTES);
    assert_eq!(cache.shards(), MAX_SHARDS);
    let shards: std::collections::HashSet<*const Shard> = (0..64u64)
        .map(|n| std::ptr::from_ref(cache.shard(&key(1, n * 65_536, 65_536))))
        .collect();
    assert!(
        shards.len() >= 16,
        "64 neighbouring blocks fell in {} shards",
        shards.len()
    );
}

#[test]
fn what_it_holds_never_passes_its_bound() {
    let cache = DecodedCache::new(4 * MIN_SHARD_BYTES);
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for n in 0..4000u64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let len = [4096usize, 16_384, 65_536][(seed % 3) as usize];
        let key = key((seed % 4) as u8, (seed >> 8) % 512 * 65_536, len as u32);
        if seed.is_multiple_of(5) {
            let _ = cache.get(&key);
        } else {
            cache.insert(&key, &block(len, n as u8));
        }
        if n % 500 == 499 {
            let _ = cache.age(IDLE_AGES);
        }
        if n % 50 == 0 {
            assert_consistent(&cache);
        }
        assert!(cache.report().held_bytes <= cache.capacity_bytes() as u64);
    }
    assert_consistent(&cache);
}
