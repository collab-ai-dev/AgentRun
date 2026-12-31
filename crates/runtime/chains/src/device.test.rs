use agentrun_block_sys::ExpectedDevice;
use agentrun_cow::DeviceDescriptor;

use super::{bind_device, device_alias, device_stands, open_present};
use crate::root::VmDir;

#[test]
fn a_bound_device_names_its_alias_and_its_incarnation() {
    let dir = tempfile::tempdir().unwrap();
    let vm = VmDir::at(dir.path());
    let node = dir.path().join("ublkb7");
    std::fs::write(&node, b"").unwrap();
    let device = ExpectedDevice {
        device_number: 0x1_0007,
        size: 1 << 20,
        disk_sequence: 42,
    };
    let name = bind_device(&vm, 1, &node, device, [7; 32]).unwrap();
    let bytes = std::fs::read(vm.file(&name)).unwrap();
    let descriptor = DeviceDescriptor::decode(&bytes).unwrap();
    assert_eq!(descriptor.name, device_alias(1));
    assert_eq!(descriptor.size, 1 << 20);
    assert_eq!(descriptor.device_number, 0x1_0007);
    assert_eq!(descriptor.disk_sequence, 42);
    assert_eq!(descriptor.content, [7; 32]);
    assert_eq!(std::fs::read_link(vm.file(&device_alias(1))).unwrap(), node);
}

#[test]
fn a_second_binding_of_one_drive_is_refused_and_leaves_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let vm = VmDir::at(dir.path());
    let node = dir.path().join("ublkb7");
    let device = ExpectedDevice {
        device_number: 1,
        size: 4096,
        disk_sequence: 1,
    };
    bind_device(&vm, 0, &node, device, [1; 32]).unwrap();
    assert!(bind_device(&vm, 0, &node, device, [2; 32]).is_err());
    let bytes = std::fs::read(vm.file("drive-0.base")).unwrap();
    assert_eq!(DeviceDescriptor::decode(&bytes).unwrap().content, [1; 32]);
}

/// A run's release takes its device away; the links of the run's directory stay until its end.
#[test]
fn a_device_that_went_with_its_run_does_not_stand() {
    let dir = tempfile::tempdir().unwrap();
    let vm = VmDir::at(dir.path());
    let device = ExpectedDevice {
        device_number: 1,
        size: 4096,
        disk_sequence: 1,
    };
    let gone = dir.path().join("ublkb7");
    let name = bind_device(&vm, 0, &gone, device, [1; 32]).unwrap();
    assert!(!device_stands(&vm, &name).unwrap());
    assert!(open_present(&vm.file(&device_alias(0))).unwrap().is_none());
    std::fs::write(&gone, b"").unwrap();
    assert!(open_present(&vm.file(&device_alias(0))).unwrap().is_some());
    // No descriptor binds it: that is no answer.
    assert!(device_stands(&vm, "drive-1.base").is_err());
}
