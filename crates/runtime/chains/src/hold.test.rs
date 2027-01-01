use std::os::unix::fs::MetadataExt;

use agentrun_cow::DriveUpdate;

use super::*;
use crate::cut::{Cut, DriveUpdater};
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
    let pin = Pin::create(&node.root, "cut-1", node.root.path()).unwrap();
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
    // A second pin of the same base has a link of its own, which outlives the first.
    let other = Pin::create(&node.root, "cut-2", node.root.path()).unwrap();
    assert_eq!(
        other
            .retain_base(&node.data, &node.base, "drive-0.base")
            .unwrap(),
        LinkOutcome::Linked
    );
    let links = || std::fs::metadata(&node.base).unwrap().nlink();
    assert_eq!(links(), 3);
    pin.release().unwrap();
    assert!(!retained.exists());
    assert_eq!(links(), 2);
    let kept = std::fs::read(other.dir().join("drive-0.base")).unwrap();
    assert_eq!(kept, node.base_image());
    other.release().unwrap();
    assert_eq!(links(), 1, "no base outlives its pin");
    let left = std::fs::read_dir(node.data.retained_bases().unwrap()).unwrap();
    assert_eq!(left.count(), 0);
}

#[test]
fn a_released_pin_leaves_what_it_does_not_own() {
    let node = node(8);
    let pin = Pin::create(&node.root, "cut-1", node.root.path()).unwrap();
    // A served device's node, and a base that another pin retains.
    let device = node.run.join("device");
    std::fs::write(&device, b"device").unwrap();
    std::os::unix::fs::symlink(&device, pin.dir().join("drive-0.device")).unwrap();
    let other = Pin::create(&node.root, "cut-2", node.root.path()).unwrap();
    other
        .retain_base(&node.data, &node.base, "drive-0.base")
        .unwrap();
    let theirs = std::fs::read_link(other.dir().join("drive-0.base")).unwrap();
    std::os::unix::fs::symlink(&theirs, pin.dir().join("drive-0.base")).unwrap();
    let dir = pin.dir().to_path_buf();
    pin.release().unwrap();
    assert!(!dir.exists());
    assert!(device.exists() && theirs.exists());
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

/// A stop at any link of a hold leaves no head there: the head is linked last, so a head that
/// stands says that its chain is whole.
#[test]
fn a_hold_links_its_head_last_whichever_way_it_takes_a_chain() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    let vm = drive.vm().path().to_owned();
    // Another file at the oldest name stands for the stop: the first link fails.
    let stopped = |name: &str| {
        let hold = Hold::create(&node.root, name, &node.checkpoint(name)).unwrap();
        std::fs::write(hold.dir().join("a.d0.cow"), b"other").unwrap();
        hold
    };
    let hold = stopped("cut");
    assert!(hold.link_chain(&vm, "b.d0.cow").is_err());
    assert!(std::fs::symlink_metadata(hold.dir().join("b.d0.cow")).is_err());
    let hold = stopped("paused");
    updater.engine.write(2 * BLOCK, &[3; 4096]).unwrap();
    let writer = drive.writer_name().unwrap();
    updater.update(&DriveUpdate::Seal).unwrap();
    assert!(hold.link_paused(&vm, &writer, "paused.d0.cow").is_err());
    assert!(std::fs::symlink_metadata(hold.dir().join("paused.d0.cow")).is_err());
    // Taken again once the stop is behind it, the chain is whole.
    std::fs::remove_file(hold.dir().join("a.d0.cow")).unwrap();
    let chain = hold.link_paused(&vm, &writer, "paused.d0.cow").unwrap();
    assert_eq!(chain.sealed().len(), 3);
}

/// A hold whose index a stop kept from being written is laid out all the same: the index is built
/// again in the hold, and the restored engine attaches.
#[test]
fn a_layout_writes_the_index_a_stop_kept_from_its_hold() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(2 * BLOCK, &[3; 4096]).unwrap();
    Cut::run(&drive, "ck.d0.cow", false, &mut updater).unwrap();
    let snapshot = updater.read_all();
    let hold = Hold::create(&node.root, "ck", &node.checkpoint("ck")).unwrap();
    let chain = hold.link_chain(drive.vm().path(), "ck.d0.cow").unwrap();
    assert!(!crate::index::index_fits(&chain));
    let restored = Drive::new(
        node.root.vm("restored").unwrap(),
        0,
        &node.run.join("restored-0"),
    );
    lay_out(
        &hold,
        "ck.d0.cow",
        &restored,
        BaseSource::File(&node.base),
        WriterOptions::default(),
    )
    .unwrap();
    assert!(crate::index::index_fits(&hold.chain("ck.d0.cow").unwrap()));
    let mut engine = EngineUpdater::open(&restored);
    assert_eq!(engine.read_all(), snapshot);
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
    let pin = Pin::create(&node.root, "cut-served", node.root.path()).unwrap();
    let kept = pin.keep_device(vm.path(), &descriptor).unwrap();
    assert_eq!(kept, pin.dir().join(crate::device_alias(0)));
    assert_eq!(std::fs::read_link(&kept).unwrap(), device);
    assert_eq!(std::fs::read(&kept).unwrap(), b"served bytes");
    // The descriptor is linked, not copied: the pin holds the device's lease.
    let linked = std::fs::metadata(pin.dir().join(&descriptor)).unwrap();
    let held = std::fs::metadata(vm.file(&descriptor)).unwrap();
    assert_eq!(linked.ino(), held.ino());
    // A descriptor that does not decode keeps nothing.
    let other = Pin::create(&node.root, "cut-other", node.root.path()).unwrap();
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
    let pin = Pin::create(&node.root, "cut-node", node.root.path()).unwrap();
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
    for i in 0..=LAY_OUT_MOST {
        Cut::run(&drive, &format!("c{i}.d0.cow"), false, &mut updater).unwrap();
    }
    let head = format!("c{LAY_OUT_MOST}.d0.cow");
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
    // One less deep, and deeper than a capture's folds leave a hold: the folds failed.
    let head = format!("c{}.d0.cow", LAY_OUT_MOST - 1);
    const { assert!(LAY_OUT_MOST > HOLD_MOST) };
    let hold = Hold::create(&node.root, "unfolded", &node.checkpoint("unfolded")).unwrap();
    hold.link_chain(drive.vm().path(), &head).unwrap();
    ensure_index(&hold.chain(&head).unwrap()).unwrap();
    let restored = Drive::new(node.root.vm("s").unwrap(), 0, &node.run.join("s-0"));
    lay_out(
        &hold,
        &head,
        &restored,
        BaseSource::File(&node.base),
        WriterOptions::default(),
    )
    .unwrap();
    // The guest of that restore is captured again: there is room for a cut.
    let mut updater = EngineUpdater::open(&restored);
    updater.engine.write(0, &[9; BLOCK as usize]).unwrap();
    Cut::run(&restored, "again.d0.cow", false, &mut updater).unwrap();
}

/// A hold of the chain of two cuts of `drive`, and what its disk reads.
fn held_cuts(node: &crate::testing::Node, drive: &Drive, name: &str) -> (Hold, Vec<u8>) {
    let mut updater = EngineUpdater::open(drive);
    for i in 0..2u64 {
        updater
            .engine
            .write(i * BLOCK, &[i as u8 + 1; 4096])
            .unwrap();
        Cut::run(drive, &format!("{name}{i}.cow"), false, &mut updater).unwrap();
    }
    let hold = Hold::create(&node.root, name, &node.checkpoint(name)).unwrap();
    let chain = hold
        .link_chain(drive.vm().path(), &format!("{name}1.cow"))
        .unwrap();
    // A start opens the chain by its index.
    ensure_index(&chain).unwrap();
    (hold, updater.read_all())
}

#[test]
fn a_versioned_disk_is_laid_out_at_any_place_and_a_numbered_one_at_its_own() {
    let node = node(16);
    let options = WriterOptions {
        allocate_ahead: 0,
        ..WriterOptions::default()
    };
    let size = node.blocks * BLOCK;
    // The data disk that keeps versions, at place 1 of its source.
    let source = Drive::new(
        node.root.vm("source").unwrap(),
        1,
        &node.run.join("source-1"),
    );
    source.create_versioned(&node.base, size, options).unwrap();
    assert_eq!(
        source.base_link().unwrap(),
        Some(source.vm().file(crate::names::VERSIONED_BASE))
    );
    assert_eq!(
        crate::cut::base_link(source.vm(), 1),
        source.vm().file(crate::names::VERSIONED_BASE)
    );
    let (hold, bytes) = held_cuts(&node, &source, "v");
    // A clone has one more mount before it: the disk comes at place 4.
    let clone = Drive::new(node.root.vm("clone").unwrap(), 4, &node.run.join("clone-4"));
    lay_out(
        &hold,
        "v1.cow",
        &clone,
        BaseSource::File(&node.base),
        options,
    )
    .unwrap();
    assert_eq!(EngineUpdater::open(&clone).read_all(), bytes);
    assert_eq!(
        crate::cut::base_link(clone.vm(), 4),
        clone.vm().file(crate::names::VERSIONED_BASE)
    );
    // A chain over a numbered base is another drive's at any other place.
    let numbered = node.drive("numbered");
    assert_eq!(
        crate::cut::base_link(numbered.vm(), 0),
        numbered.vm().file("drive-0.base")
    );
    let (hold, bytes) = held_cuts(&node, &numbered, "n");
    let moved = Drive::new(node.root.vm("moved").unwrap(), 2, &node.run.join("moved-2"));
    let refused = lay_out(
        &hold,
        "n1.cow",
        &moved,
        BaseSource::File(&node.base),
        options,
    );
    assert!(refused.is_err());
    let same = Drive::new(node.root.vm("same").unwrap(), 0, &node.run.join("same-0"));
    lay_out(
        &hold,
        "n1.cow",
        &same,
        BaseSource::File(&node.base),
        options,
    )
    .unwrap();
    assert_eq!(EngineUpdater::open(&same).read_all(), bytes);
}
