use std::collections::HashMap;
use std::path::Path;

use agentrun_remote::keeper::DeviceKey;

use super::{InFlight, SysfsInFlight, in_flight_of};

fn device(id: u32, disk_sequence: u64) -> DeviceKey {
    DeviceKey { id, disk_sequence }
}

/// Writes device `id`'s sysfs files under `root`.
fn block(root: &Path, id: u32, disk_sequence: u64, in_flight: &str) {
    let dir = root.join(format!("ublkb{id}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("diskseq"), format!("{disk_sequence}\n")).unwrap();
    std::fs::write(dir.join("inflight"), in_flight).unwrap();
}

#[test]
fn the_count_in_flight_is_the_reads_and_the_writes() {
    assert_eq!(in_flight_of(b"       3        2\n"), Some(5));
    assert_eq!(in_flight_of(b"0 0\n"), Some(0));
    assert_eq!(in_flight_of(b"7\n"), None);
    assert_eq!(in_flight_of(b"a b\n"), None);
}

#[test]
fn a_device_is_read_from_its_kept_file_and_only_as_the_disk_asked_for() {
    let root = tempfile::tempdir().unwrap();
    block(root.path(), 4, 104, "       1        0\n");
    let mut sysfs = SysfsInFlight::under(root.path().to_path_buf());
    assert_eq!(sysfs.read(device(4, 104)), Some(1));
    // The kept file is read again from its start.
    std::fs::write(root.path().join("ublkb4/inflight"), "       6        1\n").unwrap();
    assert_eq!(sysfs.read(device(4, 104)), Some(7));
    // Another disk under the same ID is not the device asked for.
    assert_eq!(sysfs.read(device(4, 999)), None);
    // A device that is gone cannot be read, and is opened anew once it is there.
    assert_eq!(sysfs.read(device(5, 105)), None);
    block(root.path(), 5, 105, "0 0\n");
    assert_eq!(sysfs.read(device(5, 105)), Some(0));
}

#[test]
fn the_devices_no_backing_reads_through_are_let_go() {
    let root = tempfile::tempdir().unwrap();
    block(root.path(), 1, 101, "1 0\n");
    block(root.path(), 2, 102, "2 0\n");
    let mut sysfs = SysfsInFlight::under(root.path().to_path_buf());
    sysfs.read(device(1, 101));
    sysfs.read(device(2, 102));
    let kept = HashMap::from([(device(2, 102), Some(2))]);
    sysfs.keep_only(&kept);
    assert_eq!(sysfs.open.len(), 1);
    assert!(sysfs.open.contains_key(&device(2, 102)));
}
