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
        DiskShape, QueueThread, ServedDevice, SourceBacking, SystemClock, add_device,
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
        return;
    }
    let control = ControlThread::spawn(None).unwrap();
    let features = control.features().unwrap();
    if features & UBLK_F_USER_COPY == 0 {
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
        QueueThread::spawn("ublk-ring-0".to_owned()).unwrap(),
        QueueThread::spawn("ublk-ring-1".to_owned()).unwrap(),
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
    device.take_down(&control, &turns, || Ok(())).unwrap();
    assert!(control.info(dev_id).is_err());
}
