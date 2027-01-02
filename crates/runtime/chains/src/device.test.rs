use agentrun_block_sys::ExpectedDevice;
use agentrun_cow::DeviceDescriptor;

use super::{
    MEMORY_DEVICE_ALIAS, bind_device, bind_paged_memory, check_bound, device_alias, device_stands,
    open_present, paged_memory,
};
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

/// A chain in a run's directory names its device by a descriptor, one in a hold by a record or not
/// at all; a file in the device's place is taken by its size.
#[test]
fn a_file_in_a_device_s_place_is_held_to_what_its_chain_says_of_the_device() {
    use agentrun_cow::DeviceRecord;
    let dir = tempfile::tempdir().unwrap();
    let vm = VmDir::at(dir.path());
    let file = |name: &str, size: u64| {
        let file = std::fs::File::create(dir.path().join(name)).unwrap();
        file.set_len(size).unwrap();
        file
    };
    let (whole, short) = (file("whole", 1 << 20), file("short", 4096));
    let device = ExpectedDevice {
        device_number: 7,
        size: 1 << 20,
        disk_sequence: 3,
    };
    let name = bind_device(&vm, 0, &dir.path().join("ublkb7"), device, [1; 32]).unwrap();
    assert!(check_bound(dir.path(), &name, &whole).is_ok());
    let refused = check_bound(dir.path(), &name, &short).unwrap_err();
    assert!(refused.to_string().contains("another size"), "{refused}");
    let record = DeviceRecord {
        size: 1 << 20,
        content: [1; 32],
        metadata_len: 0,
    };
    std::fs::write(dir.path().join("held.base"), record.encode().unwrap()).unwrap();
    for held in ["held.base", "nothing.base"] {
        assert!(check_bound(dir.path(), held, &whole).is_ok(), "{held}");
    }
    // A pin names the decoded copy itself so, through a link to where it retains it.
    std::os::unix::fs::symlink(dir.path().join("whole"), dir.path().join("pinned.base")).unwrap();
    assert!(check_bound(dir.path(), "pinned.base", &whole).is_ok());
    assert!(check_bound(dir.path(), "pinned.base", &short).is_err());
    std::fs::write(dir.path().join("torn.base"), b"torn").unwrap();
    assert!(check_bound(dir.path(), "torn.base", &whole).is_err());
}

/// A writer stands on a chain that a pager serves as on one whose device went: nothing opens it.
#[test]
fn a_paged_chain_is_named_by_its_size_and_content_and_no_device_presents_it() {
    let dir = tempfile::tempdir().unwrap();
    let vm = VmDir::at(dir.path());
    bind_paged_memory(&vm, "memory.base", 8 << 20, [5; 32]).unwrap();
    let bytes = std::fs::read(vm.file("memory.base")).unwrap();
    assert_eq!(DeviceDescriptor::decode(&bytes).unwrap().content, [5; 32]);
    assert_eq!(paged_memory(&vm, "memory.base"), Some(8 << 20));
    assert!(std::fs::symlink_metadata(vm.file(MEMORY_DEVICE_ALIAS)).is_ok());
    assert!(!device_stands(&vm, "memory.base").unwrap());
    // A device's descriptor, a file of memory and no file are no paged chain.
    let device = ExpectedDevice {
        device_number: 1,
        size: 4096,
        disk_sequence: 1,
    };
    let name = bind_device(&vm, 0, &dir.path().join("ublkb7"), device, [1; 32]).unwrap();
    assert_eq!(paged_memory(&vm, &name), None);
    std::fs::write(vm.file("image"), vec![0; 8192]).unwrap();
    assert_eq!(paged_memory(&vm, "image"), None);
    assert_eq!(paged_memory(&vm, "nothing"), None);
}
