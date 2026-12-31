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

/// Readers that come to one frame together decode it once, and each has it.
#[test]
fn readers_that_meet_at_a_frame_share_one_decode() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let frames = GenerationFrames::new();
    let (decodes, waiting) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let readers = 8;
    let decode = || {
        // Not over before every other reader waits for it, or is about to.
        while waiting.load(Ordering::SeqCst) < readers {
            std::thread::yield_now();
        }
        decodes.fetch_add(1, Ordering::SeqCst);
        Ok::<_, ()>(block(7))
    };
    let own = std::thread::scope(|scope| {
        let read = || {
            waiting.fetch_add(1, Ordering::SeqCst);
            let (frame, is_own) = frames.decoded_once(&key(1), true, decode).unwrap();
            assert_eq!(frame[0], 7);
            is_own
        };
        let readers: Vec<_> = (0..readers).map(|_| scope.spawn(read)).collect();
        let own = readers.into_iter().map(|reader| reader.join().unwrap());
        own.filter(|is_own| *is_own).count()
    });
    assert_eq!((own, decodes.into_inner()), (1, 1));
    assert!(frames.turns.lock().is_empty());
}

/// Whoever decodes may fail, or not come back at all: the readers that wait go on by themselves.
#[test]
fn a_decode_that_fails_or_panics_leaves_the_frame_to_the_next_reader() {
    let frames = GenerationFrames::new();
    for panics in [false, true] {
        let began = Barrier::new(2);
        let (failed, next) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                frames.decoded_once(&key(1), true, || {
                    began.wait();
                    // The other reader has the turn or waits for it by the time this ends.
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    assert!(!panics, "a decode that panics");
                    Err::<Arc<Decoded>, _>("damaged")
                })
            });
            let second = scope.spawn(|| {
                began.wait();
                frames.decoded_once(&key(1), true, || Ok::<_, ()>(block(3)))
            });
            (first.join().map(|read| read.is_err()), second.join())
        });
        assert!(failed.unwrap_or(true));
        let (frame, is_own) = next.unwrap().unwrap();
        assert_eq!((frame[0], is_own), (3, true));
        assert!(frames.turns.lock().is_empty());
        assert_eq!(frames.len(), 1);
        frames
            .frames
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// A device's ring thread waits for nobody: it decodes a frame that another reader decodes now.
#[test]
fn a_reader_that_does_not_wait_decodes_for_itself() {
    let frames = GenerationFrames::new();
    let (began, go_on) = (Barrier::new(2), Barrier::new(2));
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            frames.decoded_once(&key(1), true, || {
                began.wait();
                go_on.wait();
                Ok::<_, ()>(block(1))
            })
        });
        began.wait();
        let ring = frames.decoded_once(&key(1), false, || Ok::<_, ()>(block(2)));
        assert!(ring.unwrap().1);
        go_on.wait();
        assert!(first.join().unwrap().unwrap().1);
    });
    // Kept by now: nobody decodes it again.
    let kept = frames.decoded_once(&key(1), false, || Err("never asked"));
    assert_eq!(
        kept.map(|(frame, is_own)| (frame[0], is_own)),
        Ok((2, false))
    );
}
