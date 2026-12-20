#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A device brought up, read through its block device, and taken down: needs Linux, the ublk
//! driver and the leave to command it (root); the test passes without them, doing nothing.

#[cfg(target_os = "linux")]
#[test]
fn a_device_serves_its_backing_and_goes_away() {
    use std::io::Read;
    use std::sync::Arc;

    use agentrun_ublk::{
        BackendSlot, ControlCommands, ControlThread, DeviceMark, DeviceShape, DeviceTurns,
        DiskShape, QueueThread, ReadPool, ServedDevice, SourceBacking, SystemClock, add_device,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_USER_COPY,
    };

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
        worker_recovery: false,
        user_copy: true,
        update_size: false,
        cachestat: false,
    };
    let shape = DeviceShape {
        queues: 2,
        queue_depth: 16,
        max_io_bytes: 128 << 10,
    };
    let mark = DeviceMark::mint().unwrap();
    let flags =
        caps.add_flags() & (UBLK_F_USER_COPY | UBLK_F_CMD_IOCTL_ENCODE | UBLK_F_NO_AUTO_PART_SCAN);
    let info = add_device(&control, shape, flags, mark).unwrap();
    assert_eq!(info.ublksrv_flags, mark.value());
    let bytes: Vec<u8> = (0..4u32 << 20).map(|i| (i % 251) as u8).collect();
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
    let rings = vec![
        QueueThread::spawn("ublk-ring-0".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
        QueueThread::spawn("ublk-ring-1".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
    ];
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
    let mut read = Vec::new();
    std::fs::File::open(device.block_path())
        .unwrap()
        .read_to_end(&mut read)
        .unwrap();
    assert!(read == bytes);
    assert!(!device.failed());
    let dev_id = device.dev_id();
    device
        .take_down(&control, &SystemClock, &turns, || Ok(()))
        .unwrap();
    // The kernel gives a freed ID to the next device added, which a test running beside this one
    // may add at once: the device this test marked is gone.
    assert!(
        !control
            .info(dev_id)
            .is_ok_and(|info| info.ublksrv_flags == mark.value()),
        "the device is deleted"
    );
}

/// A writable device over memory carries a filesystem: `mkfs.ext4` (with its discards) writes
/// through it, the kernel mounts it and a file written there survives an unmount, and `e2fsck`
/// finds the disk sound; the backing holds the filesystem after the device is gone. Needs Linux,
/// the ublk driver, root, and e2fsprogs; the test passes without them, saying so.
#[cfg(target_os = "linux")]
#[test]
fn a_writable_device_carries_a_filesystem() {
    use std::process::Command;
    use std::sync::Arc;

    use agentrun_error::BoxError;
    use agentrun_ublk::{
        BackendSlot, BlockBacking, ControlCommands, ControlThread, DeviceMark, DeviceShape,
        DeviceTurns, DiskShape, QueueThread, ReadPool, ServedDevice, SystemClock, add_device,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_USER_COPY,
    };

    /// A disk in memory, written and discarded in place.
    struct Memory(Arc<parking_lot::Mutex<Vec<u8>>>);
    impl BlockBacking for Memory {
        fn size(&self) -> u64 {
            self.0.lock().len() as u64
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
            let at = offset as usize;
            buf.copy_from_slice(&self.0.lock()[at..at + buf.len()]);
            Ok(())
        }
        fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), BoxError> {
            let at = offset as usize;
            self.0.lock()[at..at + data.len()].copy_from_slice(data);
            Ok(())
        }
        fn discard(&self, offset: u64, length: u64, _zero: bool) -> Result<(), BoxError> {
            let at = offset as usize;
            self.0.lock()[at..at + length as usize].fill(0);
            Ok(())
        }
    }

    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/ublk-control")
        .is_err()
    {
        eprintln!("skipped: /dev/ublk-control does not open (the ublk driver and root are needed)");
        return;
    }
    if Command::new("mkfs.ext4").arg("-V").output().is_err() {
        eprintln!("skipped: mkfs.ext4 is not installed (e2fsprogs)");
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
        worker_recovery: false,
        user_copy: true,
        update_size: false,
        cachestat: false,
    };
    let shape = DeviceShape {
        queues: 2,
        queue_depth: 32,
        max_io_bytes: 512 << 10,
    };
    let mark = DeviceMark::mint().unwrap();
    let flags =
        caps.add_flags() & (UBLK_F_USER_COPY | UBLK_F_CMD_IOCTL_ENCODE | UBLK_F_NO_AUTO_PART_SCAN);
    let info = add_device(&control, shape, flags, mark).unwrap();
    let disk_bytes = Arc::new(parking_lot::Mutex::new(vec![0u8; 64 << 20]));
    let disk = DiskShape {
        device: shape,
        size: 64 << 20,
        block_size: 4096,
        read_only: false,
        discard: true,
    };
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory(Arc::clone(
        &disk_bytes,
    )))));
    let rings = vec![
        QueueThread::spawn("ublk-ring-0".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
        QueueThread::spawn("ublk-ring-1".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
    ];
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
    let block = std::path::PathBuf::from(device.block_path());
    let run = |command: &mut Command| -> Result<(), String> {
        let out = command.output().map_err(|e| format!("{command:?}: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{command:?}: {}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ))
        }
    };
    let mount = tempfile::tempdir().unwrap();
    let written: Vec<u8> = (0..3 << 20).map(|i| (i % 241) as u8).collect();
    let file = mount.path().join("payload");
    // Every step runs before any assertion, so a failed one still takes the device down.
    let steps = (|| -> Result<Vec<u8>, String> {
        run(Command::new("mkfs.ext4")
            .args(["-q", "-F", "-b", "4096"])
            .arg(&block))?;
        run(Command::new("mount").arg(&block).arg(mount.path()))?;
        let wrote = std::fs::write(&file, &written).map_err(|e| e.to_string());
        let synced = run(Command::new("sync").arg("-f").arg(&file));
        run(Command::new("umount").arg(mount.path()))?;
        wrote?;
        synced?;
        run(Command::new("mount")
            .args(["-o", "ro"])
            .arg(&block)
            .arg(mount.path()))?;
        let read = std::fs::read(&file).map_err(|e| e.to_string());
        run(Command::new("umount").arg(mount.path()))?;
        let read = read?;
        run(Command::new("e2fsck").args(["-f", "-n"]).arg(&block))?;
        Ok(read)
    })();
    let failed = device.failed();
    device
        .take_down(&control, &SystemClock, &turns, || Ok(()))
        .unwrap();
    let read = steps.unwrap();
    assert!(read == written, "the file read back differs");
    assert!(!failed);
    // The ext4 superblock's magic, in the backing the device served.
    let magic = &disk_bytes.lock()[1024 + 0x38..1024 + 0x3a];
    assert_eq!(magic, &0xEF53u16.to_le_bytes());
}

/// A served read-only device taken down after its consumer is gone ends within a close's wait,
/// and one whose block device an opener still holds waits in `DEL_DEV` until that open closes:
/// the reason a node lets its own open of a device go before it asks for the device's close.
/// The consumer is a process that reads through the device and is then killed, as a VMM is.
/// Needs Linux, the ublk driver and root; the test passes without them, saying so.
#[cfg(target_os = "linux")]
#[test]
fn a_device_whose_consumer_is_gone_is_taken_down_at_once_and_an_open_one_waits() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_ublk::{
        BackendSlot, ControlCommands, ControlThread, DeviceMark, DeviceShape, DeviceTurns,
        DiskShape, QueueThread, ReadPool, ServedDevice, SourceBacking, SystemClock, add_device,
    };
    use agentrun_ublk_sys::abi::{
        UBLK_F_CMD_IOCTL_ENCODE, UBLK_F_NO_AUTO_PART_SCAN, UBLK_F_USER_COPY,
    };

    /// How long the remote process waits for a backing's device to close before it gives up.
    const CLOSE_WAIT: Duration = Duration::from_secs(10);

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
        worker_recovery: false,
        user_copy: true,
        update_size: false,
        cachestat: false,
    };
    let shape = DeviceShape {
        queues: 2,
        queue_depth: 16,
        max_io_bytes: 128 << 10,
    };
    let flags =
        caps.add_flags() & (UBLK_F_USER_COPY | UBLK_F_CMD_IOCTL_ENCODE | UBLK_F_NO_AUTO_PART_SCAN);
    let bytes: Vec<u8> = (0..4u32 << 20).map(|i| (i % 251) as u8).collect();
    let disk = DiskShape {
        device: shape,
        size: bytes.len() as u64,
        block_size: 4096,
        read_only: true,
        discard: false,
    };
    let rings = vec![
        QueueThread::spawn("ublk-ring-0".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
        QueueThread::spawn("ublk-ring-1".to_owned(), ReadPool::start(4).unwrap()).unwrap(),
    ];
    let turns = DeviceTurns::new();
    let bring_up = || {
        let info = add_device(&control, shape, flags, DeviceMark::mint().unwrap()).unwrap();
        let backend = Arc::new(BackendSlot::bound(Box::new(SourceBacking::new(
            bytes.clone(),
        ))));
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
        device
    };

    // A consumer reads through the device, holds it, and is killed.
    let device = bring_up();
    let mut consumer = Command::new("sh")
        .args([
            "-c",
            "head -c 1048576 >/dev/null && echo read && exec sleep 60",
        ])
        .stdin(std::fs::File::open(device.block_path()).unwrap())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(consumer.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "read", "the consumer read through the device");
    consumer.kill().unwrap();
    consumer.wait().unwrap();
    let dev_id = device.dev_id();
    let begun = Instant::now();
    let report = device
        .take_down(&control, &SystemClock, &turns, || Ok(()))
        .unwrap();
    let took = begun.elapsed();
    eprintln!("a device whose consumer is gone: {report:?}, {took:?}");
    assert!(took < CLOSE_WAIT, "the take-down took {took:?}: {report:?}");
    assert!(control.info(dev_id).is_err(), "the device is deleted");

    // An open still held: the delete waits for it, and ends once it closes.
    let device = bring_up();
    let dev_id = device.dev_id();
    let held = std::fs::File::open(device.block_path()).unwrap();
    let report = std::thread::scope(|scope| {
        let taking = scope.spawn(|| device.take_down(&control, &SystemClock, &turns, || Ok(())));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!taking.is_finished(), "the delete waits for the open");
        drop(held);
        taking.join().unwrap().unwrap()
    });
    eprintln!("a device whose block device was held: {report:?}");
    assert!(report.delete >= Duration::from_millis(400), "{report:?}");
    assert!(control.info(dev_id).is_err(), "the device is deleted");
}
