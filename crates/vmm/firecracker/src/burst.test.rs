use std::path::Path;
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

/// The device numbers of a fake host: each `/dev/ublkbN` and every `part-device-N` link to it is
/// device N.
fn fake_number(path: &Path) -> Option<u64> {
    let name = path.to_str()?;
    let device = name.rsplit('/').next()?;
    device
        .strip_prefix("ublkb")
        .or_else(|| device.strip_prefix("part-device-"))
        .and_then(|number| number.parse().ok())
}

#[test]
fn a_part_device_over_a_base_file_is_the_memory_s_one_device() {
    let base = Path::new("/vm/1/memory.base");
    let part = Path::new("/vm/1/part-device-9");
    let layer = Path::new("/vm/1/layer.m.cow");
    assert_eq!(numbers_by([base, part, layer], fake_number), vec![9]);
}

#[test]
fn the_links_of_two_vms_to_one_device_count_on_one_number() {
    let bursts = DeviceBursts::default();
    let first = numbers_by([Path::new("/vm/1/part-device-4")], fake_number);
    let second = numbers_by([Path::new("/vm/2/part-device-4")], fake_number);
    assert_eq!(first, second);
    let kept = [bursts.begin(&first).keep(), bursts.begin(&second).keep()];
    assert_eq!(bursts.mapping(4), 2);
    for devices in &kept {
        bursts.end(devices);
    }
    assert_eq!(bursts.mapping(4), 0);
}

#[test]
fn a_device_a_memory_maps_twice_is_counted_once() {
    let numbers = numbers_by(
        [Path::new("/dev/ublkb5"), Path::new("/vm/1/part-device-5")],
        fake_number,
    );
    assert_eq!(numbers, vec![5]);
}

#[test]
fn files_are_no_devices() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("memory.base");
    std::fs::write(&file, b"").unwrap();
    let link = dir.path().join("memory.link");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let missing = dir.path().join("gone");
    assert!(device_numbers([file.as_path(), link.as_path(), missing.as_path()]).is_empty());
}

/// Needs a host block device, which Linux hosts have (a disk, a loop or a ram device): it and a
/// link to it are one device by its number.
#[cfg(target_os = "linux")]
#[test]
fn a_block_device_and_a_link_to_it_are_one_number() {
    use std::os::unix::fs::FileTypeExt as _;
    let Some(block) = [
        "/dev/loop0",
        "/dev/ram0",
        "/dev/sda",
        "/dev/vda",
        "/dev/nvme0n1",
    ]
    .into_iter()
    .map(Path::new)
    .find(|path| std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())) else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("part-device");
    std::os::unix::fs::symlink(block, &link).unwrap();
    let numbers = device_numbers([block, link.as_path()]);
    assert_eq!(numbers.len(), 1);
    assert_eq!(numbers, device_numbers([link.as_path()]));
}
