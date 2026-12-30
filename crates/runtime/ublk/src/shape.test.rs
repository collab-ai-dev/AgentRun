use std::time::Duration;

use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::{
    UBLK_ATTR_READ_ONLY, UBLK_ATTR_VOLATILE_CACHE, UBLK_PARAM_TYPE_BASIC, UBLK_PARAM_TYPE_DISCARD,
};

use super::*;

fn disk(read_only: bool, discard: bool) -> DiskShape {
    DiskShape {
        device: DeviceShape::DEFAULT,
        size: 8 << 30,
        block_size: 4096,
        read_only,
        discard,
    }
}

#[test]
fn a_read_only_disk_publishes_no_discard() {
    let p = disk(true, true).parameters();
    assert_eq!(p.types, UBLK_PARAM_TYPE_BASIC);
    assert_eq!(p.basic.attrs, UBLK_ATTR_READ_ONLY);
    assert_eq!(p.basic.logical_bs_shift, 12);
    assert_eq!(p.basic.physical_bs_shift, 12);
    assert_eq!(p.basic.io_opt_shift, 12);
    assert_eq!(p.basic.io_min_shift, 12);
    assert_eq!(p.basic.max_sectors, 512);
    assert_eq!(p.basic.chunk_sectors, 0);
    assert_eq!(p.basic.dev_sectors, (8u64 << 30) / 512);
    assert_eq!(p.discard.max_discard_sectors, 0);
}

#[test]
fn a_writable_disk_publishes_its_discard() {
    let p = disk(false, true).parameters();
    assert_eq!(p.types, UBLK_PARAM_TYPE_BASIC | UBLK_PARAM_TYPE_DISCARD);
    assert_eq!(p.basic.attrs, UBLK_ATTR_VOLATILE_CACHE);
    assert_eq!(p.discard.discard_granularity, 4096);
    assert_eq!(p.discard.max_discard_sectors, 512);
    assert_eq!(p.discard.max_write_zeroes_sectors, 512);
    assert_eq!(p.discard.max_discard_segments, 1);
    assert_eq!(p.len, 152);
    let plain = disk(false, false).parameters();
    assert_eq!(plain.types, UBLK_PARAM_TYPE_BASIC);
}

#[test]
fn shapes_are_validated() {
    assert!(DeviceShape::DEFAULT.validate().is_ok());
    for bad in [
        DeviceShape {
            queues: 0,
            ..DeviceShape::DEFAULT
        },
        DeviceShape {
            queue_depth: 4097,
            ..DeviceShape::DEFAULT
        },
        DeviceShape {
            max_io_bytes: 300 << 10,
            ..DeviceShape::DEFAULT
        },
        DeviceShape {
            max_io_bytes: 2048,
            ..DeviceShape::DEFAULT
        },
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    assert!(disk(true, false).validate().is_ok());
    let odd = DiskShape {
        size: 4097,
        ..disk(true, false)
    };
    assert!(odd.validate().is_err());
    let block = DiskShape {
        block_size: 8192,
        ..disk(true, false)
    };
    assert!(block.validate().is_err());
}

#[test]
fn a_shape_differing_in_size_is_resizable() {
    let a = disk(true, false);
    let b = DiskShape { size: 1 << 30, ..a };
    assert!(a.differs_only_in_size(&b));
    let c = DiskShape {
        block_size: 512,
        ..b
    };
    assert!(!a.differs_only_in_size(&c));
}

#[test]
fn the_shape_of_a_device_info() {
    let info = UblkDeviceInfo {
        nr_hw_queues: 4,
        queue_depth: 64,
        max_io_buf_bytes: 256 << 10,
        ..UblkDeviceInfo::default()
    };
    assert_eq!(DeviceShape::of_info(&info), DeviceShape::DEFAULT);
    assert_eq!(DeviceShape::DEFAULT.tags(), 256);
    assert_eq!(
        DeviceShape::DEFAULT.to_string(),
        "4 queues of 64 tags, 256 KiB transfers"
    );
}

#[test]
fn settings_have_their_defaults_and_bounds() {
    let s = DeviceSettings::default();
    assert!(s.validate().is_ok());
    assert_eq!(s.lower.queue_depth, 256);
    assert_eq!(s.memory_read_ahead_sectors(), 256);
    assert_eq!(s.image_read_ahead_sectors(), 8192);
    let zero = DeviceSettings {
        memory_read_ahead_kib: 0,
        image_read_ahead_kib: 0,
        ..s
    };
    assert_eq!(zero.memory_read_ahead_sectors(), 256);
    assert_eq!(zero.image_read_ahead_sectors(), 8192);
    let stall = DeviceSettings {
        worker_stall: Duration::from_secs(30),
        ..s
    };
    assert!(stall.validate().is_err());
}
