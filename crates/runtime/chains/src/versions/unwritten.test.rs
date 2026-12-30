use agentrun_cow::{CowEngine, EngineOptions};

use super::*;
use crate::cut::{BaseSource, Drive, DriveUpdater};
use crate::testing::{EngineUpdater, Node, node};
use crate::writer::WriterOptions;

const HOLES: usize = 1_000;

/// A drive whose writer allocates 32 KiB at its first write into a chunk.
fn drive(node: &Node) -> (Drive, EngineUpdater) {
    let vm = node.root.vm("vm").unwrap();
    let drive = Drive::new(vm, 0, &node.run.join("vm-drive-0"));
    drive
        .create(
            BaseSource::File(&node.base),
            node.blocks * BLOCK,
            WriterOptions::default(),
        )
        .unwrap();
    let engine = EngineUpdater {
        engine: CowEngine::open(drive.link(), EngineOptions::default()).unwrap(),
        serving: std::fs::canonicalize(drive.link()).unwrap(),
    };
    (drive, engine)
}

fn write(engine: &mut EngineUpdater, block: u64, blocks: u64, byte: u8) {
    (engine.engine)
        .write(block * BLOCK, &vec![byte; (blocks * BLOCK) as usize])
        .unwrap();
}

/// Seals the drive's writer and answers its path. The mode of a sealed file lets user 0 alone
/// write it; a test runs as somebody else.
fn seal(drive: &Drive, engine: &mut EngineUpdater) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    engine.update(&agentrun_cow::DriveUpdate::Seal).unwrap();
    let path = std::fs::canonicalize(drive.link()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    path
}

fn stat(path: &std::path::Path) -> (u64, u64, std::time::SystemTime, u64) {
    let meta = std::fs::metadata(path).unwrap();
    (
        meta.ino(),
        meta.blocks() * 512,
        meta.modified().unwrap(),
        meta.len(),
    )
}

/// The holes that the map asks for: of chunks with data alone, never an owned zero.
#[test]
fn a_hole_is_a_run_that_nobody_owns_in_a_chunk_with_data() {
    let mut map = OwnershipMap::new(3 * MAP_PAGE * BLOCK).unwrap();
    map.set_range(2..3, Ownership::Data).unwrap();
    map.set_range(5..6, Ownership::Zero).unwrap();
    // A chunk that has zeros alone was never allocated; one of data alone has no gap.
    map.set_range(8..10, Ownership::Zero).unwrap();
    map.set_range(16..24, Ownership::Data).unwrap();
    // The page between has nothing at all.
    let far = 2 * MAP_PAGE + 7;
    map.set_range(far..far + 1, Ownership::Data).unwrap();
    let holes: Vec<(u64, u64)> = Unwritten::new(&map, 8, 0)
        .map(|hole| (hole.start, hole.blocks))
        .collect();
    assert_eq!(holes, [(0, 2), (3, 2), (6, 2), (2 * MAP_PAGE, 7)]);
    let rest: Vec<u64> = Unwritten::new(&map, 8, 5).map(|hole| hole.start).collect();
    assert_eq!(rest, [6, 2 * MAP_PAGE]);
}

/// Linux alone gives blocks of a file back.
#[cfg(target_os = "linux")]
#[test]
fn scattered_writes_give_their_gaps_back_and_read_on() {
    let node = node(1024);
    let (drive, mut engine) = drive(&node);
    for at in 0..32u64 {
        write(&mut engine, at * 32 + 3, 1, at as u8 + 1);
    }
    (engine.engine).discard(64 * BLOCK, 2 * BLOCK).unwrap();
    let expected = engine.read_all();
    let path = seal(&drive, &mut engine);
    let (inode, bytes, modified, length) = stat(&path);
    assert!(bytes >= 32 * 8 * BLOCK, "{bytes}");

    // In turns of ten holes: each says where the next one goes on.
    let mut from = 0;
    let mut given = 0;
    let mut turns = 0;
    loop {
        turns += 1;
        match give_back_unwritten(&path, inode, from, 10).unwrap() {
            GivenBack::GoOn { from: next, bytes } => {
                assert!(next > from);
                from = next;
                given += bytes;
            }
            GivenBack::Done { bytes } => {
                given += bytes;
                break;
            }
        }
    }
    assert!(turns > 3, "{turns}");
    let after = stat(&path);
    assert_eq!((after.0, after.2, after.3), (inode, modified, length));
    assert_eq!(after.1 + given, bytes);
    // What the map owns, with its pages and the header, and little more.
    assert!(after.1 <= (32 + 8) * BLOCK, "{} bytes stay", after.1);
    assert_eq!(engine.read_all(), expected);
    // A process that begins anew finds nothing to do.
    assert_eq!(
        give_back_unwritten(&path, inode, 0, HOLES).unwrap(),
        GivenBack::Done { bytes: 0 }
    );
}

#[test]
fn a_file_with_few_gaps_another_file_and_a_writer_are_left_alone() {
    let node = node(256);
    let (drive, mut engine) = drive(&node);
    write(&mut engine, 0, 127, 7);
    let nothing = GivenBack::Done { bytes: 0 };
    let writer = std::fs::canonicalize(drive.link()).unwrap();
    let (inode, bytes, ..) = stat(&writer);
    // The guest writes it yet.
    assert_eq!(
        give_back_unwritten(&writer, inode, 0, HOLES).unwrap(),
        nothing
    );
    let path = seal(&drive, &mut engine);
    assert_eq!(
        give_back_unwritten(&path, inode, 0, HOLES).unwrap(),
        nothing
    );
    // Another file has the name by now.
    assert_eq!(
        give_back_unwritten(&path, inode + 1, 0, HOLES).unwrap(),
        nothing
    );
    assert!(stat(&path).1 <= bytes + 2 * BLOCK);
}
