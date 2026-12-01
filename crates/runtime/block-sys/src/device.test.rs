use super::*;
use crate::BlockError;

fn identity() -> BlockIdentity {
    BlockIdentity {
        device_number: 0x0103_0007,
        read_only: true,
        size: DeviceSize(1 << 30),
        disk_sequence: 42,
    }
}

fn expected() -> ExpectedDevice {
    ExpectedDevice {
        device_number: 0x0103_0007,
        size: 1 << 30,
        disk_sequence: 42,
    }
}

fn refused_field(error: BlockError) -> &'static str {
    match error {
        BlockError::Mismatch { field, .. } => field,
        BlockError::Writable { .. } => "read_only",
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn the_named_read_only_incarnation_is_accepted() {
    identity().verify(&expected()).unwrap();
}

#[test]
fn each_mismatch_refuses_the_open_and_names_its_field() {
    let mut other = identity();
    other.device_number += 1;
    assert_eq!(
        refused_field(other.verify(&expected()).unwrap_err()),
        "device_number"
    );

    let mut other = identity();
    other.read_only = false;
    assert_eq!(
        refused_field(other.verify(&expected()).unwrap_err()),
        "read_only"
    );

    let mut other = identity();
    other.size = DeviceSize(1 << 29);
    assert_eq!(
        refused_field(other.verify(&expected()).unwrap_err()),
        "size"
    );

    let mut other = identity();
    other.disk_sequence = 43;
    assert_eq!(
        refused_field(other.verify(&expected()).unwrap_err()),
        "disk_sequence"
    );
}

#[test]
fn a_regular_file_is_not_a_block_device() {
    let file = tempfile::tempfile().unwrap();
    let error = BlockIdentity::read(&file).unwrap_err();
    if cfg!(target_os = "linux") {
        assert!(
            matches!(error, BlockError::NotBlockDevice { .. }),
            "{error:?}"
        );
    } else {
        assert!(matches!(error, BlockError::Unsupported { .. }), "{error:?}");
    }
    assert!(DeviceSize::read(&file).is_err());
}
