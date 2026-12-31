use std::sync::atomic::AtomicU32;

use agentrun_vmm_driver::device_burst::{DEVICE_BURST_RESTORES, DeviceBursts};

use super::*;

#[test]
fn a_restore_is_counted_by_how_it_read() {
    let (random, normal) = (
        METRICS.restore_reads(AdviceLabel::Random),
        METRICS.restore_reads(AdviceLabel::Normal),
    );
    METRICS.restore_read(true);
    METRICS.restore_read(false);
    METRICS.restore_read(false);
    assert!(METRICS.restore_reads(AdviceLabel::Random) > random);
    assert!(METRICS.restore_reads(AdviceLabel::Normal) >= normal + 2);
    let failures = METRICS.advice_failures();
    METRICS.advice_failed();
    assert!(METRICS.advice_failures() > failures);
}

#[test]
fn a_failed_restore_gives_its_count_back() {
    let count = AtomicU32::new(0);
    let bursts = DeviceBursts::new();
    {
        let counted = Counted::begin(&count);
        let _slot = bursts.begin(&[3]);
        assert_eq!(counted.restores(), 1);
        assert_eq!(bursts.mapping(3), 1);
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert_eq!(bursts.mapping(3), 0);
    // A restore that stands keeps both until its answer.
    let counted = Counted::begin(&count);
    let devices = bursts.begin(&[3]).keep();
    counted.keep();
    assert_eq!((count.load(Ordering::SeqCst), bursts.mapping(3)), (1, 1));
    bursts.end(&devices);
    assert_eq!(bursts.mapping(3), 0);
}

#[test]
fn the_restores_of_a_burst_count_one_another_from_their_start() {
    let count = AtomicU32::new(0);
    let bursts = DeviceBursts::new();
    let restores = 128usize;
    let gate = std::sync::Barrier::new(restores);
    let seen: Vec<(u32, bool)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..restores)
            .map(|_| {
                scope.spawn(|| {
                    // Every restore of the wave begins before any has loaded.
                    let counted = Counted::begin(&count);
                    let slot = bursts.begin(&[9]);
                    let decided = (counted.restores(), slot.crowded());
                    gate.wait();
                    counted.keep();
                    slot.keep();
                    decided
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let mut counts: Vec<u32> = seen.iter().map(|(n, _)| *n).collect();
    counts.sort_unstable();
    assert_eq!(counts, (1..=restores as u32).collect::<Vec<_>>());
    // Every restore past the 63rd on the device reads a page at a time.
    let crowded = seen.iter().filter(|(_, crowded)| *crowded).count();
    assert_eq!(crowded, restores - (DEVICE_BURST_RESTORES as usize - 1));
    assert_eq!(bursts.mapping(9), restores as u32);
}
