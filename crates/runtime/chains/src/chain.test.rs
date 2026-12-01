use super::*;
use crate::cut::Cut;
use crate::testing::{BLOCK, EngineUpdater, base_byte, node};

#[test]
fn a_chain_walks_from_its_writer_by_the_names_its_headers_give() {
    let node = node(32);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    updater.engine.discard(2 * BLOCK, BLOCK).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(3 * BLOCK, &[3; 4096]).unwrap();
    let chain = drive.chain().unwrap();
    assert_eq!(chain.writer().unwrap().name, "drive-0.2.cow");
    let names: Vec<_> = chain.sealed().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["b.d0.cow", "a.d0.cow"]);
    assert_eq!(chain.base(), (ParentKind::RawFile, "drive-0.base"));
    assert_eq!(chain.layers(), 3);
    assert_eq!(chain.size(), 32 * BLOCK);
    assert!(
        chain
            .sealed()
            .iter()
            .all(|s| s.level() == 0 && s.inode != 0)
    );
    let head = DiskChain::from_head(drive.vm().path(), "b.d0.cow").unwrap();
    assert!(head.writer().is_none());
    assert_eq!(head.inodes(), chain.inodes());
    // A sealed delta is not a writer, and a writer is not a head.
    assert!(DiskChain::from_writer(drive.vm().path(), "b.d0.cow").is_err());
    assert!(DiskChain::from_head(drive.vm().path(), "drive-0.2.cow").is_err());
    // The files read what the engine reads, the writer through its rebuilt map.
    let expected = updater.read_all();
    drop(updater);
    let reader = ChainReader::open(&chain, &node.base).unwrap();
    let mut got = vec![0u8; expected.len()];
    reader.read(0, &mut got).unwrap();
    assert_eq!(got, expected);
    assert_eq!(got[4 * BLOCK as usize], base_byte(4));
    assert_eq!(reader.map(1).unwrap().get(2), Some(Ownership::Zero));
    assert!(reader.read(1, &mut [0; 4096]).is_err());
}

#[test]
fn the_room_for_a_cut_counts_the_sealed_writer_and_its_child() {
    let node = node(4);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    for i in 0..MAX_LAYERS - 2 {
        drive.chain().unwrap().check_room_for_cut().unwrap();
        Cut::run(&drive, &format!("c{i}.d0.cow"), false, &mut updater).unwrap();
    }
    let chain = drive.chain().unwrap();
    assert_eq!(chain.sealed().len(), MAX_LAYERS - 2);
    chain.check_room_for_cut().unwrap();
    Cut::run(&drive, "last.d0.cow", false, &mut updater).unwrap();
    let full = drive.chain().unwrap();
    assert_eq!(full.layers(), MAX_LAYERS);
    assert!(matches!(
        full.check_room_for_cut(),
        Err(crate::ChainError::ChainFull { .. })
    ));
}
