use std::sync::atomic::AtomicU32;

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
fn a_memory_of_local_files_is_not_held_back() {
    let bursts = DeviceBursts::new();
    let slot = bursts.begin(&[]);
    assert!(
        slot.crowded(),
        "no device holds a memory of local files back"
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("memory.img");
    std::fs::write(&file, [0u8; 4096]).unwrap();
    assert!(device_numbers([file.as_path(), Path::new("/dev/null")]).is_empty());
    assert!(device_numbers([dir.path().join("gone").as_path()]).is_empty());
}

#[test]
fn the_64th_unanswered_restore_on_a_device_reads_a_page_at_a_time() {
    let bursts = DeviceBursts::new();
    let mut kept = Vec::new();
    for _ in 1..DEVICE_BURST_RESTORES {
        let slot = bursts.begin(&[7]);
        assert!(!slot.crowded());
        kept.push(slot.keep());
    }
    assert_eq!(bursts.mapping(7), DEVICE_BURST_RESTORES - 1);
    let slot = bursts.begin(&[7]);
    assert!(slot.crowded(), "itself included, 64 map the device");
    kept.push(slot.keep());
    // Each answered restore ends its count.
    for devices in &kept {
        bursts.end(devices);
    }
    assert_eq!(bursts.mapping(7), 0);
}

#[test]
fn every_device_of_a_memory_must_be_crowded() {
    let bursts = DeviceBursts::new();
    let held: Vec<_> = (1..DEVICE_BURST_RESTORES)
        .map(|_| bursts.begin(&[1]).keep())
        .collect();
    // Device 1 is crowded with this one; device 2 has only it.
    let slot = bursts.begin(&[1, 2]);
    assert!(!slot.crowded());
    drop(slot);
    assert_eq!(bursts.mapping(1), DEVICE_BURST_RESTORES - 1);
    assert_eq!(bursts.mapping(2), 0);
    for devices in &held {
        bursts.end(devices);
    }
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
