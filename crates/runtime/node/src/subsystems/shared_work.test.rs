#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use parking_lot::Mutex;

use super::*;

#[test]
fn a_disk_is_shared_out_in_pieces_that_are_all_of_it() {
    let chunk = CHUNK;
    // Small stretches side by side are one thread's; a long one is cut.
    let stretches = [0..4_096, 8_192..12_288, chunk..3 * chunk + 512];
    let shared = batches(stretches.into_iter().map(|stretch| (stretch, ())));
    assert_eq!(
        shared[0],
        [(0..4_096, ()), (8_192..12_288, ()), (chunk..2 * chunk, ())]
    );
    let (whole, rest) = (2 * chunk..3 * chunk, 3 * chunk..3 * chunk + 512);
    assert_eq!(shared[1..].concat(), [(whole, ()), (rest, ())]);
    assert_eq!(shared.len(), 3);
    assert!(batches(std::iter::empty::<Stretch<()>>()).is_empty());
}

#[test]
fn no_block_is_in_two_batches() {
    // Stretches that begin and end anywhere in a block, so that several have one in common, where a
    // batch is full there and where it is not.
    let mut at = 512;
    let stretches: Vec<Stretch<bool>> = (1..400u64)
        .map(|n| {
            let length = 512 * (1 + n * 37 % 300) + if n % 50 == 0 { 2 * CHUNK } else { 0 };
            let stretch = (at..at + length, n % 3 == 0);
            at += length + 512 * (n % 4);
            stretch
        })
        .collect();
    let shared = batches(stretches.iter().cloned());
    assert!(shared.len() > 10, "{}", shared.len());
    for two in shared.windows(2) {
        let (one, next) = (two[0].last().unwrap(), two[1].first().unwrap());
        assert!(
            (one.0.end - 1) / BLOCK < next.0.start / BLOCK,
            "{one:?} {next:?}"
        );
    }
    // Together they are the stretches, each with its own mark.
    let mut joined: Vec<Stretch<bool>> = Vec::new();
    for (piece, mark) in shared.concat() {
        assert!(piece.end - piece.start <= CHUNK);
        match joined.last_mut() {
            Some((last, of)) if last.end == piece.start && *of == mark => last.end = piece.end,
            _ => joined.push((piece, mark)),
        }
    }
    let mut expected: Vec<Stretch<bool>> = Vec::new();
    for (stretch, mark) in &stretches {
        match expected.last_mut() {
            Some((last, of)) if last.end == stretch.start && of == mark => last.end = stretch.end,
            _ => expected.push((stretch.clone(), *mark)),
        }
    }
    assert_eq!(joined, expected);
}

#[test]
fn every_batch_is_done_once_and_a_failure_ends_the_rest() {
    let numbers: Vec<usize> = (0..500).collect();
    let done = Mutex::new(Vec::new());
    share_out(&numbers, |own| {
        for number in own {
            done.lock().push(*number);
        }
        Ok(())
    })
    .unwrap();
    let mut done = done.into_inner();
    done.sort_unstable();
    assert_eq!(done, numbers);

    let begun = AtomicUsize::new(0);
    let failed = share_out(&numbers, |own| {
        for number in own {
            begun.fetch_add(1, Ordering::SeqCst);
            if *number == 3 {
                return Err(EngineError::invalid("this one does not decode"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    });
    assert!(failed.unwrap_err().to_string().contains("does not decode"));
    assert!(begun.load(Ordering::SeqCst) < numbers.len());
}
