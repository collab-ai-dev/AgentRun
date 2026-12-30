use super::*;
use crate::capture::{ParentIndex, ensure_parent_index};
use crate::cut::{BaseSource, Cut};
use crate::testing::{BLOCK, EngineUpdater, Node, node};
use crate::versions::counts::count_store;
use crate::versions::fold::{Placed, place_fold, write_fold};
use crate::writer::WriterOptions;

/// A running drive after `cuts` cuts, its engine, and a store that holds every sealed file.
fn running(node: &Node, cuts: u64) -> (Drive, EngineUpdater, VersionsDir, Vec<String>) {
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    let store = VersionsDir::open(&node.root, "sbx").unwrap();
    let mut names = Vec::new();
    for i in 0..cuts {
        updater
            .engine
            .write(0, &[0x80 + i as u8; BLOCK as usize])
            .unwrap();
        updater
            .engine
            .write((i + 1) * BLOCK, &[i as u8 + 1; BLOCK as usize])
            .unwrap();
        let name = format!("c{i}.d0.cow");
        Cut::run(&drive, &name, i > 0, &mut updater).unwrap();
        store.link_delta(drive.vm().path(), &name).unwrap();
        names.push(name);
    }
    (drive, updater, store, names)
}

/// Folds the places `first..=last` of the chain of `head` in the store.
fn fold(node: &Node, store: &VersionsDir, heads: &[String], head: &str, first: usize, last: usize) {
    let mut counted = count_store(store, heads, &[]).unwrap();
    let fold = write_fold(&node.root, store, head, first, last).unwrap();
    let Placed::Yes(gone) = place_fold(&node.root, store, &mut counted, head, &fold).unwrap()
    else {
        panic!("not placed");
    };
    for path in gone {
        std::fs::remove_file(path).unwrap();
    }
}

fn inodes_from(dir: &Path, head: &str) -> Vec<u64> {
    DiskChain::from_head(dir, head).unwrap().inodes()
}

/// The next cut of the drive, made to look the names below its parent up again.
fn cut_again(drive: &Drive, updater: &mut EngineUpdater, name: &str) {
    ensure_parent_index(drive).unwrap();
    Cut::run(drive, name, true, updater).unwrap();
}

#[test]
fn the_vm_stands_on_the_fold_and_the_old_files_wait_for_the_next_cut() {
    let node = node(16);
    let (drive, mut updater, store, names) = running(&node, 6);
    let head = names[5].clone();
    let before = updater.read_all();
    let old = inodes_from(drive.vm().path(), &head);
    fold(&node, &store, std::slice::from_ref(&head), &head, 0, 5);
    let stood = stand_on_store(&drive, &store, &head, &head).unwrap();
    assert_eq!(
        stood,
        Stood {
            exchanged: 1,
            removed: 5,
            unkept: 0
        }
    );
    assert!(stood.changed());
    // From the store's head down the VM has the store's files.
    assert_eq!(
        inodes_from(drive.vm().path(), &head),
        inodes_from(store.path(), &head)
    );
    assert_eq!(drive.chain().unwrap().sealed().len(), 1);
    // The engine still reads its old files, which have a name of the node's.
    assert_eq!(updater.read_all(), before);
    let kept = drive.vm().file(REPLACED_DIR).join(&head);
    for inode in &old {
        assert!(kept.join(inode.to_string()).exists(), "{inode}");
    }
    assert!(replaced_bytes(drive.vm()) >= 6 * 2 * BLOCK);
    // A second pass finds nothing to do.
    assert_eq!(
        stand_on_store(&drive, &store, &head, &head).unwrap(),
        Stood::default()
    );
    updater
        .engine
        .write(9 * BLOCK, &[9; BLOCK as usize])
        .unwrap();
    let after = updater.read_all();
    cut_again(&drive, &mut updater, "c6.d0.cow");
    assert_eq!(updater.read_all(), after);
    assert_eq!(drive.chain().unwrap().sealed().len(), 2);
    // After the cut the old files go, and those of the newest cut would stay.
    let none = release_replaced(drive.vm(), &node.root.merging(), &[&head]).unwrap();
    assert!(none.is_empty());
    let gone = release_replaced(drive.vm(), &node.root.merging(), &["c6.d0.cow"]).unwrap();
    assert_eq!(gone.len(), 1);
    assert!(gone[0].starts_with(node.root.merging()));
    assert_eq!(replaced_bytes(drive.vm()), 0);
    assert_eq!(updater.read_all(), after);
}

#[test]
fn the_index_that_a_fold_took_away_is_built_before_the_next_cut_asks_for_it() {
    let node = node(16);
    let merging = node.root.merging();
    let left = || std::fs::read_dir(&merging).unwrap().count();
    let (drive, mut updater, store, names) = running(&node, 6);
    ensure_parent_index(&drive).unwrap();
    // One that fits is left alone.
    assert!(ParentIndex::stage(&drive, &merging).unwrap().is_none());
    let head = names[5].clone();
    let before = updater.read_all();
    fold(&node, &store, &names, &head, 0, 5);
    stand_on_store(&drive, &store, &head, &head).unwrap();

    let staged = ParentIndex::stage(&drive, &merging).unwrap().unwrap();
    assert!(!drive.vm().file(&index_name(&head)).exists());
    assert!(staged.place(&drive).unwrap());
    assert_eq!(left(), 0);
    // The cut finds it, and has nothing to build.
    assert!(!ensure_parent_index(&drive).unwrap());
    cut_again(&drive, &mut updater, "c6.d0.cow");
    assert_eq!(updater.read_all(), before);

    // A cut that comes between the two: the index is of a chain that was.
    assert!(!drive.vm().file(&index_name("c6.d0.cow")).exists());
    let staged = ParentIndex::stage(&drive, &merging).unwrap().unwrap();
    cut_again(&drive, &mut updater, "c7.d0.cow");
    assert!(!staged.place(&drive).unwrap());
    assert_eq!(left(), 0);
    assert_eq!(updater.read_all(), before);
}

#[test]
fn what_the_guest_wrote_above_the_stores_head_is_never_touched() {
    let node = node(16);
    let (drive, mut updater, store, names) = running(&node, 6);
    // The store's newest version is at the fourth cut: the two above it are the guest's alone.
    let head = names[3].clone();
    for name in &names[4..] {
        std::fs::remove_file(store.file(name)).unwrap();
    }
    let above: Vec<u64> = inodes_from(drive.vm().path(), &names[5])[..2].to_vec();
    let before = updater.read_all();
    fold(&node, &store, std::slice::from_ref(&head), &head, 0, 3);
    let stood = stand_on_store(&drive, &store, &head, &names[5]).unwrap();
    assert_eq!((stood.exchanged, stood.removed), (1, 3));
    let now = inodes_from(drive.vm().path(), &names[5]);
    assert_eq!(now[..2], above[..]);
    assert_eq!(now[2..], inodes_from(store.path(), &head)[..]);
    cut_again(&drive, &mut updater, "c6.d0.cow");
    assert_eq!(updater.read_all(), before);
    assert!(drive.vm().file(REPLACED_DIR).join(&names[5]).is_dir());
}

#[test]
fn a_vm_that_does_not_hold_the_stores_head_is_left_alone() {
    let node = node(16);
    let (drive, _updater, store, names) = running(&node, 3);
    let other = VersionsDir::open(&node.root, "other").unwrap();
    let before = inodes_from(drive.vm().path(), &names[2]);
    assert_eq!(
        stand_on_store(&drive, &other, "c9.d0.cow", "c9.d0.cow").unwrap(),
        Stood::default()
    );
    assert_eq!(inodes_from(drive.vm().path(), &names[2]), before);
    assert!(stand_on_store(&drive, &store, &names[2], "../x").is_err());
    assert!(!drive.vm().file(REPLACED_DIR).exists());
}

#[test]
fn a_name_that_no_chain_reaches_goes_and_another_drives_files_stay() {
    let node = node(16);
    let (drive, mut updater, store, names) = running(&node, 3);
    // A second drive of the VM with a cut of its own.
    let second = Drive::new(drive.vm().clone(), 1, &node.run.join("vm-drive-1"));
    second
        .create(
            BaseSource::File(&node.base),
            node.blocks * BLOCK,
            WriterOptions {
                allocate_ahead: 0,
                ..WriterOptions::default()
            },
        )
        .unwrap();
    let mut other = EngineUpdater::open(&second);
    other.engine.write(0, &[7; BLOCK as usize]).unwrap();
    Cut::run(&second, "other.d1.cow", false, &mut other).unwrap();
    // What a kill after an exchange leaves: a sealed name that no writer's chain has.
    std::fs::copy(drive.vm().file(&names[0]), drive.vm().file("left.d0.cow")).unwrap();
    std::fs::write(drive.vm().file("left.d0.cow.index"), b"index").unwrap();
    // The writer and a layer of the guest's memory are no disk's files.
    for memory in ["memory.cow", "hold-1.m.cow", "memory.fold.hold-1.m.cow"] {
        std::fs::write(drive.vm().file(memory), b"memory").unwrap();
    }
    let before = (updater.read_all(), other.read_all());
    let head = names[2].clone();
    let stood = stand_on_store(&drive, &store, &head, &head).unwrap();
    assert_eq!((stood.exchanged, stood.removed), (0, 1));
    for memory in ["memory.cow", "hold-1.m.cow", "memory.fold.hold-1.m.cow"] {
        assert!(drive.vm().file(memory).exists(), "{memory}");
    }
    assert!(!drive.vm().file("left.d0.cow").exists());
    assert!(!drive.vm().file("left.d0.cow.index").exists());
    assert!(drive.vm().file("other.d1.cow").exists());
    assert_eq!(second.chain().unwrap().sealed().len(), 1);
    assert_eq!((updater.read_all(), other.read_all()), before);
}
