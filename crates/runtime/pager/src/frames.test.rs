use std::sync::{Arc, Barrier};

use agentrun_artifact_format::ObjectName;
use agentrun_layer_codec::{BlockKey, Decoded, DecodedBlocks};

use super::{DECODED_FRAMES_PER_GENERATION, GenerationFrames};

fn key(n: u64) -> BlockKey {
    BlockKey {
        object: ObjectName::parse(&format!("sha256:{}", "ab".repeat(32))).unwrap(),
        offset: 512 + n * 70_000,
        encoded: 70_000,
        decoded: 65_536,
        representation: 0x81,
    }
}

fn block(byte: u8) -> Arc<Decoded> {
    Arc::new(Decoded::from(vec![byte; 64]))
}

#[test]
fn a_kept_frame_is_returned_and_reported() {
    let frames = GenerationFrames::new();
    assert!(frames.is_empty());
    assert!(frames.get(&key(1)).is_none());
    frames.insert(&key(1), &block(1));
    assert!(frames.contains(&key(1)));
    assert_eq!(frames.get(&key(1)).unwrap()[0], 1);
    assert!(!frames.contains(&key(2)));
    // The first insert of a key stays.
    frames.insert(&key(1), &block(9));
    assert_eq!(frames.get(&key(1)).unwrap()[0], 1);
    assert_eq!(frames.len(), 1);
}

#[test]
fn the_ninth_insert_evicts_the_first() {
    let frames = GenerationFrames::new();
    for n in 0..DECODED_FRAMES_PER_GENERATION as u64 {
        frames.insert(&key(n), &block(n as u8));
    }
    assert_eq!(frames.len(), DECODED_FRAMES_PER_GENERATION);
    frames.insert(&key(100), &block(100));
    assert_eq!(frames.len(), DECODED_FRAMES_PER_GENERATION);
    assert!(!frames.contains(&key(0)));
    assert!(frames.contains(&key(1)));
    assert!(frames.contains(&key(100)));
}

#[test]
fn keeping_honours_its_capacity() {
    let frames = GenerationFrames::keeping(2);
    for n in 0..5 {
        frames.insert(&key(n), &block(n as u8));
    }
    assert_eq!(frames.len(), 2);
    assert!(frames.contains(&key(3)) && frames.contains(&key(4)));
    let none = GenerationFrames::keeping(0);
    none.insert(&key(0), &block(0));
    assert!(none.is_empty());
}

#[test]
fn concurrent_gets_of_one_key_do_not_block_each_other() {
    let frames = Arc::new(GenerationFrames::new());
    frames.insert(&key(7), &block(7));
    let start = Arc::new(Barrier::new(8));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let frames = Arc::clone(&frames);
            let start = Arc::clone(&start);
            std::thread::spawn(move || {
                start.wait();
                // Held at once by every thread: a shared lock.
                let held: Vec<_> = (0..1000).filter_map(|_| frames.get(&key(7))).collect();
                held.len()
            })
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), 1000);
    }
}
