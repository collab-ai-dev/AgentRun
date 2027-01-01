//! A ring thread whose ring breaks, over the kernel's driver: a process of its own, since it
//! takes a descriptor of the ring away.

#![allow(clippy::unwrap_used, clippy::expect_used)]

/// Two devices share one ring thread, and its ring's descriptor leads elsewhere from one entry to
/// the next. Both devices fail within a second and say why, both can be stopped and deleted, a
/// reader is answered an error, and the next device is served by a thread that took the place.
/// Needs Linux, the ublk driver and root; the test passes without them, saying so.
#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn a_broken_ring_costs_its_devices_and_no_later_one() {
    use std::collections::BTreeSet;
    use std::io::Read;
    use std::mem::ManuallyDrop;
    use std::os::fd::{FromRawFd, OwnedFd, RawFd};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_ublk::{
        BackendSlot, ControlCommands, ControlThread, DeviceMark, DeviceShape, DeviceTurns,
        DiskShape, QueueThread, ReadPool, RingThreads, ServedDevice, SourceBacking, SystemClock,
        add_device,
    };
    use agentrun_ublk_sys::abi::UBLK_F_USER_COPY;

    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/ublk-control")
        .is_err()
    {
        eprintln!("skipped: /dev/ublk-control does not open (the ublk driver and root are needed)");
        return;
    }
    let control = ControlThread::spawn(None).unwrap();
    let features = control.features().unwrap();
    if features & UBLK_F_USER_COPY == 0 {
        eprintln!("skipped: the ublk driver offers no user copy");
        return;
    }
    let caps = agentrun_ublk::DeviceCapabilities {
        features,
        worker_recovery: features & agentrun_ublk_sys::abi::UBLK_F_USER_RECOVERY_REISSUE != 0,
        user_copy: true,
        update_size: false,
        cachestat: false,
    };
    let rings_open = || -> BTreeSet<RawFd> {
        let entries = std::fs::read_dir("/proc/self/fd").unwrap();
        entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let path = std::fs::read_link(entry.path()).ok()?;
                let is_ring = path.to_str()?.contains("[io_uring]");
                is_ring.then(|| entry.file_name().to_str()?.parse().ok())?
            })
            .collect()
    };
    let before = rings_open();
    let pool = ReadPool::start(2).unwrap();
    let rings = RingThreads::start(1, move |n| {
        QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
    })
    .unwrap();
    // The ring that the thread serves with; its spare one was opened after it.
    let ring = *rings_open().difference(&before).next().unwrap();

    let shape = DeviceShape {
        queues: 2,
        queue_depth: 16,
        max_io_bytes: 128 << 10,
    };
    let bytes: Vec<u8> = (0..4u32 << 20).map(|i| (i % 251) as u8).collect();
    let disk = DiskShape {
        device: shape,
        size: bytes.len() as u64,
        block_size: 4096,
        read_only: true,
        discard: false,
    };
    let turns = DeviceTurns::new();
    let bring_up = || {
        let mark = DeviceMark::mint().unwrap();
        let info = add_device(&control, shape, caps.add_flags(), mark).unwrap();
        let backing = SourceBacking::new(bytes.clone());
        let backend = Arc::new(BackendSlot::bound(Box::new(backing)));
        let brought = ServedDevice::bring_up(
            &control,
            &SystemClock,
            &turns,
            &rings,
            &caps,
            info,
            disk,
            backend,
        );
        brought.unwrap().0
    };
    let read = |device: &ServedDevice| {
        let mut file = std::fs::File::open(device.block_path()).unwrap();
        let mut read = Vec::new();
        file.read_to_end(&mut read).map(|_| read)
    };
    let devices = [bring_up(), bring_up()];
    for device in &devices {
        assert!(read(device).unwrap() == bytes);
    }

    let null = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: the ring's thread owns the descriptor and closes it. It is only lent here, for the
    // call that puts another file under its number.
    let mut lent = ManuallyDrop::new(unsafe { OwnedFd::from_raw_fd(ring) });
    rustix::io::dup2(&null, &mut lent).unwrap();
    // The thread waits in the ring that it entered; a request brings it back.
    let path = devices[0].block_path();
    let reader = std::thread::spawn(move || {
        // Bytes that no page holds yet: the read of the whole device left them cached.
        let file = std::fs::File::open(path).unwrap();
        rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::DontNeed).unwrap();
        let mut read = Vec::new();
        (&file).read_to_end(&mut read).map(|_| read.len())
    });
    let begun = Instant::now();
    while !devices.iter().all(ServedDevice::failed) {
        assert!(
            begun.elapsed() < Duration::from_secs(1),
            "a device does not know that its ring broke"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    for device in devices {
        let reason = device.failure().unwrap().to_owned();
        assert!(reason.contains("ring failed"), "{reason}");
        let dev_id = device.dev_id();
        let begun = Instant::now();
        let report = device
            .take_down(&control, &SystemClock, &turns, || ())
            .unwrap();
        let took = begun.elapsed();
        eprintln!("device {dev_id} of a broken ring: {report:?}, {took:?}");
        assert!(took < Duration::from_secs(5), "{report:?}");
        assert!(control.info(dev_id).is_err(), "the device is deleted");
    }
    let begun = Instant::now();
    while !reader.is_finished() {
        assert!(
            begun.elapsed() < Duration::from_secs(20),
            "a read of a deleted device is not answered"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let answered = reader.join().unwrap();
    assert!(
        !answered.as_ref().is_ok_and(|read| *read == bytes.len()),
        "the broken ring's reader read everything: {answered:?}"
    );

    let next = bring_up();
    assert!(read(&next).unwrap() == bytes);
    assert!(!next.failed());
    next.take_down(&control, &SystemClock, &turns, || ())
        .unwrap();
}
