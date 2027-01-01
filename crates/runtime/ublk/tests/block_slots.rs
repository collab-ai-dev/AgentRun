#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The block devices that a process opens of its own devices have lower descriptors than every
//! ring and every character device: needs Linux, the ublk driver and the leave to command it
//! (root); the test passes without them, doing nothing. It is alone in its process, whose
//! descriptors it counts.

/// This process's descriptors, each with what it is open on.
#[cfg(target_os = "linux")]
fn descriptors() -> Vec<(i32, String)> {
    let listed = std::fs::read_dir("/proc/self/fd").unwrap();
    let mut open: Vec<(i32, String)> = listed
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let on = std::fs::read_link(entry.path()).ok()?;
            let number = entry.file_name().to_str()?.parse().ok()?;
            Some((number, on.to_string_lossy().into_owned()))
        })
        .collect();
    open.sort_unstable();
    open
}

#[cfg(target_os = "linux")]
#[test]
fn block_devices_sit_below_every_ring_and_character_device() {
    use std::sync::Arc;

    use agentrun_ublk::{
        BackendSlot, BlockFile, ControlCommands, ControlThread, DeviceMark, DeviceShape,
        DeviceTurns, DiskShape, HeldReadAhead, METRICS, QueueThread, ReadPool, RingThreads,
        ServedDevice, SourceBacking, SystemClock, add_device, reserve_block_slots,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_USER_COPY,
    };

    /// The reserved descriptors; a device here takes two.
    const SLOTS: u32 = 64;

    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/ublk-control")
        .is_err()
    {
        eprintln!("skipped: /dev/ublk-control does not open (the ublk driver and root are needed)");
        return;
    }
    reserve_block_slots(SLOTS).unwrap();
    let control = ControlThread::spawn(None).unwrap();
    let features = control.features().unwrap();
    if features & UBLK_F_USER_COPY == 0 {
        eprintln!("skipped: the ublk driver offers no user copy");
        return;
    }
    let caps = agentrun_ublk::DeviceCapabilities {
        features,
        worker_recovery: false,
        user_copy: true,
        update_size: false,
        cachestat: false,
    };
    let shape = DeviceShape {
        queues: 1,
        queue_depth: 16,
        max_io_bytes: 128 << 10,
    };
    let mark = DeviceMark::mint().unwrap();
    let flags =
        caps.add_flags() & (UBLK_F_USER_COPY | UBLK_F_CMD_IOCTL_ENCODE | UBLK_F_NO_AUTO_PART_SCAN);
    let info = add_device(&control, shape, flags, mark).unwrap();
    let bytes: Vec<u8> = (0..1u32 << 20).map(|i| (i % 251) as u8).collect();
    let disk = DiskShape {
        device: shape,
        size: bytes.len() as u64,
        block_size: 4096,
        read_only: true,
        discard: false,
    };
    let backend = Arc::new(BackendSlot::bound(Box::new(SourceBacking::new(
        bytes.clone(),
    ))));
    let pool = ReadPool::start(1).unwrap();
    let rings = RingThreads::start(1, move |n| {
        QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
    })
    .unwrap();
    let turns = DeviceTurns::new();
    let (device, _) = ServedDevice::bring_up(
        &control,
        &SystemClock,
        &turns,
        &rings,
        &caps,
        info,
        disk,
        backend,
    )
    .unwrap();

    let dev_id = device.dev_id();
    let path = device.block_path().to_owned();
    let opened = std::fs::File::open(&path).unwrap();
    let block = BlockFile::hold(opened).read_through(dev_id);
    let read_ahead = HeldReadAhead::hold(dev_id, 256).unwrap();
    let mut read = vec![0u8; bytes.len()];
    block.read_exact_at(&mut read, 0).unwrap();
    assert!(read == bytes);
    let open = descriptors();
    let of = |on: &str| -> Vec<i32> {
        let named = open.iter().filter(|(_, name)| name.starts_with(on));
        named.map(|(number, _)| *number).collect()
    };
    let (blocks, characters, rings_open) = (
        of("/dev/ublkb"),
        of("/dev/ublkc"),
        of("anon_inode:[io_uring]"),
    );
    assert_eq!(blocks.len(), 2, "{open:?}");
    assert!(!characters.is_empty() && !rings_open.is_empty(), "{open:?}");
    let above = characters.iter().chain(&rings_open).min().unwrap();
    assert!(blocks.iter().all(|block| block < above), "{open:?}");
    assert!(*above >= i32::try_from(SLOTS).unwrap(), "{open:?}");
    assert_eq!(METRICS.block_slots(), (2, 0));

    // Both numbers name /dev/null again, and the delete waits for neither open.
    drop(block);
    device
        .take_down(&control, &SystemClock, &turns, || drop(read_ahead))
        .unwrap();
    assert_eq!(METRICS.block_slots(), (0, 0));
    let after = descriptors();
    for number in blocks {
        let on = after.iter().find(|(n, _)| *n == number).unwrap();
        assert_eq!(on.1, "/dev/null");
    }
}
