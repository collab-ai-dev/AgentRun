use std::os::unix::fs::PermissionsExt;

use agentrun_cow::delta::Ownership;

use super::*;
use crate::testing::{EngineUpdater, node};

#[test]
fn the_allocate_ahead_chunk_is_a_shift_of_blocks() {
    assert_eq!(allocate_ahead_shift(0).unwrap(), 0);
    assert_eq!(allocate_ahead_shift(8).unwrap(), 1);
    assert_eq!(allocate_ahead_shift(32).unwrap(), 3);
    assert_eq!(allocate_ahead_shift(1024).unwrap(), 8);
    for bad in [4, 12, 2048] {
        assert!(allocate_ahead_shift(bad).is_err(), "{bad}");
    }
    assert_eq!(WriterOptions::default().allocate_ahead, 3);
}

#[test]
fn a_writer_is_made_anew_only_while_it_is_open_and_empty() {
    let root = agentrun_block_sys::test_support::extent_scratch_root()
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = tempfile::tempdir_in(root).unwrap();
    let writer = Writer::create(
        dir.path(),
        "memory.cow",
        ParentKind::RawFile,
        "memory.base",
        1 << 20,
        WriterOptions::default(),
    )
    .unwrap();
    let inode = || std::fs::metadata(&writer.path).unwrap().ino();
    let first = inode();
    // One that a crash left half made is no obstacle.
    std::fs::write(dir.path().join("memory.cow.anew"), b"half").unwrap();
    let made = make_uncached(dir.path(), "memory.cow").unwrap();
    // A file system that keeps no holes shows its writer full, and it stays.
    #[cfg(target_os = "linux")]
    assert!(made);
    assert_eq!(inode() != first, made);
    assert_eq!(header_of(&writer.path).unwrap(), writer.header);
    // A page that a round of the guest's memory left in it is never dropped.
    let second = inode();
    let file = File::options().write(true).open(&writer.path).unwrap();
    let page = writer.header.layout().payload_offset;
    std::os::unix::fs::FileExt::write_all_at(&file, &[7; 4096], page).unwrap();
    assert!(!make_uncached(dir.path(), "memory.cow").unwrap());
    assert_eq!(inode(), second);
}

#[test]
fn a_writer_is_created_empty_over_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let writer = Writer::create(
        dir.path(),
        "drive-0.cow",
        ParentKind::RawFile,
        "drive-0.base",
        1 << 20,
        WriterOptions::default(),
    )
    .unwrap();
    assert!(!writer.header.sealed);
    assert_eq!(writer.header.parent_name, "drive-0.base");
    let meta = std::fs::metadata(&writer.path).unwrap();
    assert_eq!(meta.len(), writer.header.file_length());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert!(
        Writer::create(
            dir.path(),
            "drive-0.cow",
            ParentKind::RawFile,
            "b",
            4096,
            WriterOptions::default()
        )
        .is_err()
    );
    assert!(
        Writer::create(
            dir.path(),
            ".hidden",
            ParentKind::RawFile,
            "b",
            4096,
            WriterOptions::default()
        )
        .is_err()
    );
    // A child takes its parent's size and options.
    std::fs::hard_link(&writer.path, dir.path().join("c.d0.cow")).unwrap();
    let child = Writer::create_child(dir.path(), "drive-0.1.cow", "c.d0.cow", true).unwrap();
    assert_eq!(child.header.size, 1 << 20);
    assert_eq!(child.header.parent_kind, ParentKind::SealedDelta);
    assert!(child.header.rebase);
    assert_eq!(child.header.allocate_ahead, writer.header.allocate_ahead);
}

#[test]
fn the_node_seals_a_writer_no_engine_holds_and_unseals_one_no_chain_links() {
    let node = node(8);
    let drive = node.drive("vm");
    let path = drive.vm().file("drive-0.cow");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    // The engine holds the lock: the node waits its bound, then refuses.
    let error = seal(&path).unwrap_err();
    assert!(
        matches!(
            error,
            crate::ChainError::Delta {
                source: agentrun_cow::EngineError::Locked { .. },
                ..
            }
        ),
        "{error:?}"
    );
    // The VMM died: the node seals what the writer holds.
    drop(updater);
    let sealed = seal(&path).unwrap();
    assert!(sealed.sealed);
    assert!(is_sealed(&path).unwrap());
    let map = crate::index::sealed_map(&path).unwrap();
    assert_eq!(map.get(0), Some(Ownership::Data));
    // Linked by another chain: never unsealed.
    std::fs::hard_link(&path, drive.vm().file("h.d0.cow")).unwrap();
    assert!(unseal(&path).is_err());
    std::fs::remove_file(drive.vm().file("h.d0.cow")).unwrap();
    assert!(!unseal(&path).unwrap().sealed);
    assert!(!is_sealed(&path).unwrap());
}

/// Nothing that the writer stands on is there: a pager gave its guest the chain below.
#[test]
fn blocks_are_marked_as_zero_where_the_parent_is_out_of_reach() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = 40_000u64;
    let options = WriterOptions {
        payload_cache: PayloadCache::PageCache,
        ..WriterOptions::default()
    };
    let writer = Writer::create(
        dir.path(),
        "memory.cow",
        ParentKind::DeviceDescriptor,
        "memory.base",
        blocks * BLOCK,
        options,
    )
    .unwrap();
    let layout = writer.header.layout();
    let file = File::options().write(true).open(&writer.path).unwrap();
    for block in [3, 7] {
        let write = std::os::unix::fs::FileExt::write_all_at;
        let (payload, map) = (layout.payload_offset, layout.map_offset());
        write(&file, &[9; 4096], payload + block * BLOCK).unwrap();
        write(&file, &[Ownership::Data.as_byte()], map + block).unwrap();
    }
    // More than one write of marks, and a block that the guest had written.
    mark_zero(&writer.path, &[7..8, 100..39_000]).unwrap();
    assert!(mark_zero(&writer.path, std::slice::from_ref(&(39_999..40_001))).is_err());
    seal(&writer.path).unwrap();
    let map = crate::index::sealed_map(&writer.path).unwrap();
    let of = |ownership| map.owned().filter(move |(_, owned)| *owned == ownership);
    assert_eq!(
        of(Ownership::Data).map(|(at, _)| at).collect::<Vec<_>>(),
        [3]
    );
    let zeros: Vec<u64> = of(Ownership::Zero).map(|(at, _)| at).collect();
    assert_eq!((zeros[0], zeros[1], zeros.len()), (7, 100, 38_901));
    // A sealed writer is the checkpoint's.
    assert!(mark_zero(&writer.path, std::slice::from_ref(&(0..1))).is_err());
}

#[test]
fn a_writer_stands_again_over_the_parent_of_the_one_that_was_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let options = WriterOptions {
        payload_cache: PayloadCache::PageCache,
        allocate_ahead: 0,
        ..WriterOptions::default()
    };
    let first = Writer::create(
        dir.path(),
        "memory.cow",
        ParentKind::RawFile,
        "memory.base",
        1 << 20,
        options,
    )
    .unwrap();
    // An open writer holds the guest's writes: it stays.
    assert!(!stand_again(dir.path(), "memory.cow").unwrap());
    seal(&first.path).unwrap();
    let kept = dir.path().join("h.d0.cow");
    std::fs::hard_link(&first.path, &kept).unwrap();
    assert!(stand_again(dir.path(), "memory.cow").unwrap());
    // The checkpoint's link keeps the sealed file; the new writer is empty over the old parent.
    assert!(is_sealed(&kept).unwrap());
    assert_eq!(header_of(&first.path).unwrap(), first.header);
    assert_ne!(
        std::fs::metadata(&first.path).unwrap().ino(),
        std::fs::metadata(&kept).unwrap().ino()
    );
    assert!(stand_again(dir.path(), "absent.cow").is_err());
}
