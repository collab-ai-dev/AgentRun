use std::os::unix::fs::MetadataExt;

use super::*;
use crate::cut::Cut;
use crate::index::ensure_index;
use crate::testing::{BLOCK, EngineUpdater, node};

#[test]
fn a_hold_keeps_its_deltas_alive_until_it_is_released() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    let owner = node.checkpoint("ck");
    let hold = Hold::create(&node.root, "ck", &owner).unwrap();
    assert!(Hold::create(&node.root, "ck", &owner).is_err());
    let chain = hold.link_chain(drive.vm().path(), "b.d0.cow").unwrap();
    assert_eq!(chain.sealed().len(), 2);
    assert_eq!(chain.dir(), hold.dir());
    // Its sealed name in the VM's directory and the hold's link: its writer's name went at the cut.
    let links = std::fs::metadata(hold.dir().join("a.d0.cow"))
        .unwrap()
        .nlink();
    assert_eq!(links, 2);
    // Linking again is the same links.
    hold.link_chain(drive.vm().path(), "b.d0.cow").unwrap();
    assert!(hold.owner_exists());
    let record = DeviceRecord {
        size: 8 * BLOCK,
        content: [7; 32],
        metadata_len: 0,
    };
    hold.put_device_record("disk.dev", &record).unwrap();
    let bytes = std::fs::read(hold.dir().join("disk.dev")).unwrap();
    assert_eq!(DeviceRecord::decode(&bytes).unwrap(), record);
    let opened = Hold::open(&node.root, "ck").unwrap();
    assert_eq!(opened, hold);
    // The VM ends: the hold's links keep the deltas readable.
    drop(updater);
    drive.vm().clone().remove().unwrap();
    assert_eq!(
        std::fs::metadata(hold.dir().join("a.d0.cow"))
            .unwrap()
            .nlink(),
        1
    );
    std::fs::remove_dir(&owner).unwrap();
    assert!(!hold.owner_exists());
    hold.release().unwrap();
    assert!(Hold::open(&node.root, "ck").is_err());
}

#[test]
fn a_pin_retains_its_chain_and_its_file_base() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    let pin = Pin::create(&node.root, "cut-1").unwrap();
    pin.link_chain(drive.vm().path(), "a.d0.cow").unwrap();
    let outcome = pin
        .retain_base(&node.data, &node.base, "drive-0.base")
        .unwrap();
    assert_eq!(outcome, LinkOutcome::Linked);
    let retained = std::fs::canonicalize(pin.dir().join("drive-0.base")).unwrap();
    assert!(
        retained.starts_with(std::fs::canonicalize(node.data.retained_bases().unwrap()).unwrap())
    );
    assert_eq!(std::fs::read(&retained).unwrap(), node.base_image());
    // A second pin of the same base shares the retained link.
    let other = Pin::create(&node.root, "cut-2").unwrap();
    assert_eq!(
        other
            .retain_base(&node.data, &node.base, "drive-0.base")
            .unwrap(),
        LinkOutcome::Existing
    );
    // A base whose time changed (another file in the same inode) is never taken for the
    // retained one.
    let file = std::fs::File::options()
        .write(true)
        .open(&node.base)
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    let third = Pin::create(&node.root, "cut-3").unwrap();
    assert_eq!(
        third
            .retain_base(&node.data, &node.base, "drive-0.base")
            .unwrap(),
        LinkOutcome::Linked
    );
    assert_ne!(
        std::fs::canonicalize(third.dir().join("drive-0.base")).unwrap(),
        retained
    );
    pin.release().unwrap();
    other.release().unwrap();
    third.release().unwrap();
}

#[test]
fn a_restore_lays_out_a_writer_over_the_hold_and_merges_nothing() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.discard(BLOCK, BLOCK).unwrap();
    updater.engine.write(2 * BLOCK, &[3; 4096]).unwrap();
    Cut::run(&drive, "ck.d0.cow", false, &mut updater).unwrap();
    let snapshot = updater.read_all();
    updater.engine.write(0, &[9; 4096]).unwrap();
    let hold = Hold::create(&node.root, "ck", &node.checkpoint("ck")).unwrap();
    let chain = hold.link_chain(drive.vm().path(), "ck.d0.cow").unwrap();
    ensure_index(&chain).unwrap();
    let restored = Drive::new(
        node.root.vm("restored").unwrap(),
        0,
        &node.run.join("restored-0"),
    );
    let writer = lay_out(
        &hold,
        "ck.d0.cow",
        &restored,
        BaseSource::File(&node.base),
        WriterOptions::default(),
    )
    .unwrap();
    assert_eq!(writer.header.parent_name, "ck.d0.cow");
    let mut engine = EngineUpdater::open(&restored);
    assert_eq!(engine.engine.depth(), 2);
    assert_eq!(engine.read_all(), snapshot);
    // A device chain does not lay out over a file base.
    let other = Drive::new(node.root.vm("other").unwrap(), 0, &node.run.join("other-0"));
    assert!(
        lay_out(
            &hold,
            "ck.d0.cow",
            &other,
            BaseSource::Device("dev"),
            WriterOptions::default()
        )
        .is_err()
    );
}

#[test]
fn a_pin_keeps_a_served_device_by_its_descriptor() {
    let node = node(8);
    let vm = node.root.vm("served").unwrap();
    // A device node stands in for the served device; the VM names it by its alias.
    let device = node.run.join("ublkb3");
    std::fs::write(&device, b"served bytes").unwrap();
    let descriptor = crate::bind_device(
        &vm,
        0,
        &device,
        crate::ExpectedDevice {
            device_number: 0x1_0003,
            size: 8 * BLOCK,
            disk_sequence: 3,
        },
        [9; 32],
    )
    .unwrap();
    let pin = Pin::create(&node.root, "cut-served").unwrap();
    let kept = pin.keep_device(vm.path(), &descriptor).unwrap();
    assert_eq!(kept, pin.dir().join(crate::device_alias(0)));
    assert_eq!(std::fs::read_link(&kept).unwrap(), device);
    assert_eq!(std::fs::read(&kept).unwrap(), b"served bytes");
    // The descriptor is linked, not copied: the pin holds the device's lease.
    let linked = std::fs::metadata(pin.dir().join(&descriptor)).unwrap();
    let held = std::fs::metadata(vm.file(&descriptor)).unwrap();
    assert_eq!(linked.ino(), held.ino());
    // A descriptor that does not decode keeps nothing.
    let other = Pin::create(&node.root, "cut-other").unwrap();
    std::fs::write(vm.file("drive-1.base"), b"not a descriptor").unwrap();
    assert!(other.keep_device(vm.path(), "drive-1.base").is_err());
    assert!(!other.dir().join("drive-1.base").exists());
}

#[test]
fn a_pin_links_an_alias_that_is_a_node_of_its_device_itself() {
    let node = node(8);
    let vm = node.root.vm("served").unwrap();
    let device = node.run.join("ublkb4");
    std::fs::write(&device, b"served bytes").unwrap();
    let descriptor = crate::bind_device(
        &vm,
        0,
        &device,
        crate::ExpectedDevice {
            device_number: 0x1_0004,
            size: 8 * BLOCK,
            disk_sequence: 4,
        },
        [9; 32],
    )
    .unwrap();
    // A jailed VMM's start made the alias a node of the device in place (here a file of its
    // own stands in for the node, which only user 0 makes).
    let alias = vm.file(&crate::device_alias(0));
    let staged = vm.file(".drive-0.device.tmp");
    std::fs::write(&staged, b"served bytes").unwrap();
    std::fs::rename(&staged, &alias).unwrap();
    let pin = Pin::create(&node.root, "cut-node").unwrap();
    let kept = pin.keep_device(vm.path(), &descriptor).unwrap();
    assert_eq!(kept, pin.dir().join(crate::device_alias(0)));
    // The pin links the node itself, never a name in the VM's directory.
    assert!(
        !std::fs::symlink_metadata(&kept)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let ino = |path: &Path| std::fs::symlink_metadata(path).unwrap().ino();
    assert_eq!(ino(&kept), ino(&alias));
    assert_eq!(
        ino(&pin.dir().join(&descriptor)),
        ino(&vm.file(&descriptor))
    );
    // Keeping it again is the same links.
    assert_eq!(pin.keep_device(vm.path(), &descriptor).unwrap(), kept);
    assert_eq!(ino(&kept), ino(&alias));
    // The VM's directory goes with its VMM; the pin still reads the device.
    std::fs::remove_dir_all(vm.path()).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), b"served bytes");
}

#[test]
fn a_hold_deeper_than_a_restore_lays_out_is_refused() {
    let node = node(4);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    for i in 0..=HOLD_MOST {
        Cut::run(&drive, &format!("c{i}.d0.cow"), false, &mut updater).unwrap();
    }
    let head = format!("c{HOLD_MOST}.d0.cow");
    let hold = Hold::create(&node.root, "deep", &node.checkpoint("deep")).unwrap();
    hold.link_chain(drive.vm().path(), &head).unwrap();
    let restored = Drive::new(node.root.vm("r").unwrap(), 0, &node.run.join("r-0"));
    assert!(
        lay_out(
            &hold,
            &head,
            &restored,
            BaseSource::File(&node.base),
            WriterOptions::default()
        )
        .is_err()
    );
}
