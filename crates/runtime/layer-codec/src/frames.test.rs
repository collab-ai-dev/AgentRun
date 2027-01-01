#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::error::LayerError;
use crate::{CODEC_LZ4, Lz4Compressor, ZFile, ZFileEncoder, ZstdCompressor};

/// Bytes that compress in part, of which no two blocks are the same.
fn content(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| {
            let word = i / 64;
            let mixed = (word as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            if i % 3 == 0 {
                (mixed >> 24) as u8
            } else {
                (i / 4096) as u8
            }
        })
        .collect()
}

fn encode<C: BlockCompressor + Send + 'static>(
    data: &[u8],
    block: u32,
    compressor: C,
    pool: Option<&Arc<FramePool>>,
) -> Result<Vec<u8>> {
    let mut encoder = ZFileEncoder::with_compressor(Vec::new(), block, compressor, u64::MAX)?;
    if let Some(pool) = pool {
        encoder = encoder.on_pool(pool)?;
    }
    // Pieces that are no multiple of a block.
    for piece in data.chunks(5_000) {
        encoder.push(piece)?;
    }
    Ok(encoder.finish()?.0)
}

#[test]
fn the_file_of_a_pool_is_the_file_of_one_thread() {
    // The last block is short.
    let data = content(700_001);
    for threads in [1, 2, 8] {
        let pool = FramePool::new(threads).unwrap();
        assert_eq!(pool.threads(), threads);
        for block in [4_096, 65_536] {
            let lz4 = encode(&data, block, Lz4Compressor, None).unwrap();
            assert_eq!(
                encode(&data, block, Lz4Compressor, Some(&pool)).unwrap(),
                lz4
            );
            assert_eq!(ZFile::decode_all(&lz4).unwrap(), data);
            for level in [1, 3] {
                let zstd = || ZstdCompressor::new(level).unwrap();
                let alone = encode(&data, block, zstd(), None).unwrap();
                assert_eq!(encode(&data, block, zstd(), Some(&pool)).unwrap(), alone);
            }
        }
        // Fewer blocks than threads, and one.
        for n in [1, 4_096, 9_000] {
            let alone = encode(&data[..n], 4_096, Lz4Compressor, None).unwrap();
            assert_eq!(
                encode(&data[..n], 4_096, Lz4Compressor, Some(&pool)).unwrap(),
                alone
            );
        }
        assert!(encode(&[], 4_096, Lz4Compressor, Some(&pool)).is_err());
    }
}

/// What a scripted codec does with a block, told by its first byte.
type Script = Arc<dyn Fn(u8) -> Result<()> + Send + Sync>;

/// LZ4 once its script let the block pass.
struct Scripted(Script);

impl BlockCompressor for Scripted {
    fn codec(&self) -> u8 {
        CODEC_LZ4
    }

    fn level(&self) -> u8 {
        1
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<()> {
        (self.0)(input[0])?;
        Lz4Compressor.compress(input, output)
    }

    fn another(&self) -> Result<Self> {
        Ok(Scripted(Arc::clone(&self.0)))
    }
}

/// `blocks` blocks of 512 bytes, each of its number.
fn numbered(blocks: u8) -> Vec<u8> {
    (0..blocks).flat_map(|n| [n; 512]).collect()
}

fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_block_that_fails_or_panics_fails_its_file_and_the_pool_serves_the_next() {
    let pool = FramePool::new(2).unwrap();
    let data = numbered(20);
    for panics in [false, true] {
        let script: Script = Arc::new(move |n| match n {
            5 if panics => panic!("a codec that panics"),
            5 => bad_input("the fifth block"),
            _ => Ok(()),
        });
        let mut encoder =
            ZFileEncoder::with_compressor(Vec::new(), 512, Scripted(script), u64::MAX)
                .unwrap()
                .on_pool(&pool)
                .unwrap();
        let error = encoder.push(&data).unwrap_err();
        let told = if panics {
            "panicked"
        } else {
            "the fifth block"
        };
        assert!(error.to_string().contains(told), "{error}");
        // The file has a hole: it takes nothing more, and never ends as a whole one.
        assert!(encoder.push(&data[..512]).is_err());
        assert!(encoder.finish().is_err());

        let whole = encode(&data, 512, Lz4Compressor, Some(&pool)).unwrap();
        assert_eq!(ZFile::decode_all(&whole).unwrap(), data);
    }
}

#[test]
fn a_slow_first_block_holds_its_file_at_a_window_of_blocks_and_in_order() {
    let pool = FramePool::new(4).unwrap();
    let data = numbered(12);
    let (passed, first) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(false)));
    let script: Script = Arc::new({
        let (passed, first) = (Arc::clone(&passed), Arc::clone(&first));
        move |n| {
            if n == 0 {
                until("the first block's leave", || *first.lock());
            }
            passed.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    });
    let writing = std::thread::spawn({
        let (pool, data) = (Arc::clone(&pool), data.clone());
        move || encode(&data, 512, Scripted(script), Some(&pool)).unwrap()
    });
    // The three others of the window are done, and no block past it was given out.
    until("the window", || passed.load(Ordering::SeqCst) == 3);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(passed.load(Ordering::SeqCst), 3);
    *first.lock() = true;
    let file = writing.join().unwrap();
    assert_eq!(file, encode(&data, 512, Lz4Compressor, None).unwrap());
}

#[test]
fn no_file_has_more_blocks_at_once_than_the_pool_has_threads() {
    let pool = FramePool::new(4).unwrap();
    let writers: Vec<_> = (0..2)
        .map(|_| {
            let pool = Arc::clone(&pool);
            std::thread::spawn(move || {
                let data = content(300_000);
                let file = encode(&data, 512, Lz4Compressor, Some(&pool)).unwrap();
                assert_eq!(ZFile::decode_all(&file).unwrap(), data);
            })
        })
        .collect();
    while writers.iter().any(|writer| !writer.is_finished()) {
        assert!(pool.shared.queue.lock().jobs.len() <= 8);
    }
    for writer in writers {
        writer.join().unwrap();
    }
}

#[test]
fn a_pool_that_closes_fails_the_files_that_wait_for_it() {
    let pool = FramePool::new(1).unwrap();
    let (at_work, leave) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(false)));
    let script: Script = Arc::new({
        let (at_work, leave) = (Arc::clone(&at_work), Arc::clone(&leave));
        move |_| {
            at_work.fetch_add(1, Ordering::SeqCst);
            until("the leave", || *leave.lock());
            Ok(())
        }
    });
    // The thread is busy with another file: this one waits in the queue.
    let busy = std::thread::spawn({
        let pool = Arc::clone(&pool);
        move || encode(&numbered(1), 512, Scripted(script), Some(&pool))
    });
    until("the thread's work", || at_work.load(Ordering::SeqCst) == 1);
    let waits = std::thread::spawn({
        let pool = Arc::clone(&pool);
        move || encode(&numbered(3), 512, Lz4Compressor, Some(&pool))
    });
    until("the queue", || pool.shared.queue.lock().jobs.len() == 1);
    pool.close();
    let stopped = |error: LayerError| error.to_string().contains("have stopped");
    assert!(stopped(waits.join().unwrap().unwrap_err()));
    assert!(stopped(
        encode(&numbered(1), 512, Lz4Compressor, Some(&pool)).unwrap_err()
    ));
    // The frame under way is finished.
    *leave.lock() = true;
    busy.join().unwrap().unwrap();
}

#[test]
fn a_file_given_up_with_blocks_under_way_leaves_the_pool_whole() {
    let pool = FramePool::new(2).unwrap();
    for _ in 0..20 {
        let mut encoder = ZFileEncoder::new(Vec::new(), 512)
            .unwrap()
            .on_pool(&pool)
            .unwrap();
        encoder.push(&numbered(9)).unwrap();
    }
    let data = numbered(9);
    let file = encode(&data, 512, Lz4Compressor, Some(&pool)).unwrap();
    assert_eq!(ZFile::decode_all(&file).unwrap(), data);
    // A pool set after the first bytes would lose their order.
    let mut late = ZFileEncoder::new(Vec::new(), 512).unwrap();
    late.push(&[1]).unwrap();
    assert!(late.on_pool(&pool).is_err());
}
