use super::*;
use crate::cut::Cut;
use crate::testing::{BLOCK as B, EngineUpdater, base_byte, node};

#[test]
fn a_chain_s_content_is_what_its_guest_reads_with_an_index_and_without() {
    let node = node(64);
    let (drive, names, expected) = node.cuts("vm", 5);
    let dir = drive.vm().path();
    let chain = DiskChain::from_head(dir, names.last().unwrap()).unwrap();
    let read = || {
        let content = ChainContent::open(&chain, &node.base).unwrap();
        assert_eq!((content.size(), content.blocks()), (64 * B, 64));
        let mut got = vec![0u8; expected.len()];
        content.read(0, &mut got).unwrap();
        // Two pieces that begin inside a run of one owner read the same.
        let mut piece = vec![0u8; 3 * B as usize];
        content.read(2 * B, &mut piece).unwrap();
        assert_eq!(piece, got[2 * B as usize..5 * B as usize]);
        let owners: Vec<_> = (0..64).map(|block| content.owner(block)).collect();
        assert_eq!(content.owner(64), None);
        (got, owners)
    };
    let index = dir.join(crate::names::index_name(names.last().unwrap()));
    let _ = std::fs::remove_file(&index);
    let (bytes, owners) = read();
    assert_eq!(bytes, expected);
    assert_eq!(owners[0], Some(Owner::Data(0)));
    assert_eq!(owners[1], Some(Owner::Data(4)));
    assert_eq!(owners[9], Some(Owner::Base));
    crate::index::ensure_index(&chain).unwrap();
    assert_eq!(read(), (bytes, owners));
}

#[test]
fn zeros_are_owned_and_a_read_past_the_disk_is_refused() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(3 * B, &[7; 4096]).unwrap();
    updater.engine.discard(4 * B, 2 * B).unwrap();
    updater.engine.discard(9 * B, B).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    let chain = DiskChain::from_head(drive.vm().path(), "a.d0.cow").unwrap();
    let content = ChainContent::open(&chain, &node.base).unwrap();
    assert_eq!(content.owner(4), Some(Owner::Zero));
    let mut got = vec![1u8; 4 * B as usize];
    content.read(3 * B, &mut got).unwrap();
    assert_eq!(got[..B as usize], [7; 4096]);
    assert!(got[B as usize..3 * B as usize].iter().all(|b| *b == 0));
    assert_eq!(got[3 * B as usize], base_byte(6));
    assert!(content.read(15 * B, &mut vec![0; 2 * B as usize]).is_err());
    assert!(content.read(1, &mut [0; 4096]).is_err());
    assert!(content.read(0, &mut [0; 100]).is_err());
    let owned = owned_blocks(&drive.vm().file("a.d0.cow")).unwrap();
    assert_eq!(owned, [3..6, 9..10]);
}

#[test]
fn a_chain_that_is_written_has_no_content_to_read() {
    let node = node(8);
    let (drive, _, _) = node.cuts("vm", 1);
    let chain = drive.chain().unwrap();
    assert!(chain.writer().is_some());
    assert!(ChainContent::open(&chain, &node.base).is_err());
}
