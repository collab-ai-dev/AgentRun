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
fn a_chain_is_written_once_a_sealed_delta_owns_a_block_as_data_or_as_zeros() {
    let node = node(8);
    for zeros in [false, true] {
        let drive = node.drive(if zeros { "zeros" } else { "data" });
        let mut updater = EngineUpdater::open(&drive);
        // A cut of a guest that wrote nothing: the disk is its base.
        Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
        assert!(!drive.chain().unwrap().is_written().unwrap());
        if zeros {
            updater.engine.discard(2 * BLOCK, BLOCK).unwrap();
        } else {
            updater.engine.write(2 * BLOCK, &[9; 4096]).unwrap();
        }
        // The open writer is not of the sealed disk.
        assert!(!drive.chain().unwrap().is_written().unwrap());
        Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
        Cut::run(&drive, "c.d0.cow", false, &mut updater).unwrap();
        let chain = drive.chain().unwrap();
        assert_eq!(chain.sealed().len(), 3);
        assert!(chain.is_written().unwrap(), "zeros {zeros}");
    }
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
    let refused = crate::METRICS.cuts_refused_full();
    assert!(matches!(
        full.check_room_for_cut(),
        Err(crate::ChainError::ChainFull { .. })
    ));
    assert!(crate::METRICS.cuts_refused_full() > refused);
}

#[test]
fn a_reader_refuses_the_data_of_a_remote_part_descriptor() {
    use agentrun_cow::delta::{FlushPolicy, PayloadCache, RemotePart};
    use agentrun_cow::file::{create_delta, write_map_pages, write_seal_tail};

    let node = crate::testing::node(16);
    let vm = node.root.vm("parts").unwrap();
    std::os::unix::fs::symlink(&node.base, vm.file("memory.base")).unwrap();
    let header = DeltaHeader {
        size: 16 * crate::testing::BLOCK,
        sealed: true,
        parent_kind: ParentKind::RawFile,
        parent_name: "memory.base".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::PageCache,
        level: 0,
        part_kind: PartKind::RemoteDescriptor,
        allocate_ahead: 0,
        rebase: false,
        remote: Some(RemotePart {
            digest: [7; 32],
            first: 1,
            last: 2,
        }),
    };
    let path = vm.file("part.c.1-2.m.cow");
    create_delta(&path, &header).unwrap();
    let mut map = OwnershipMap::new(header.size).unwrap();
    map.set(3, Ownership::Data).unwrap();
    map.set(4, Ownership::Zero).unwrap();
    let io =
        agentrun_cow::PositionalIo::new(std::fs::File::options().write(true).open(&path).unwrap());
    write_map_pages(&io, &header.layout(), [0], |p, out| {
        out.copy_from_slice(map.page(p).unwrap());
    })
    .unwrap();
    write_seal_tail(&io, &header, &map.encode_crc_table()).unwrap();
    let chain = DiskChain::from_head(vm.path(), "part.c.1-2.m.cow").unwrap();
    let reader = ChainReader::open(&chain, &node.base).unwrap();
    let mut block = vec![0u8; crate::testing::BLOCK as usize];
    reader.read_block(4, &mut block).unwrap();
    assert!(block.iter().all(|b| *b == 0));
    reader.read_block(5, &mut block).unwrap();
    assert_eq!(block[0], crate::testing::base_byte(5));
    assert!(reader.read_block(3, &mut block).is_err());
}
