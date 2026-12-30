use std::fs::{self, File};

use super::*;
use crate::chain_index::ChainIndex;
use crate::engine::io::{PositionalFactory, PositionalIo};

const BLOCKS: u64 = 3 * INDEX_PAGE;

fn base() -> Arc<dyn FileIo> {
    let file = tempfile::tempfile().unwrap();
    file.set_len(BLOCKS * 4096).unwrap();
    Arc::new(PositionalIo::new(file))
}

fn layer(name: &str) -> Arc<Layer> {
    Arc::new(Layer {
        io: base(),
        payload_offset: 0,
        inode: 1,
        name: name.to_owned(),
        packing: None,
    })
}

fn empty() -> Below {
    Below {
        upper: Vec::new(),
        shift: 0,
        index: None,
        layers: Vec::new(),
        base: base(),
    }
}

#[test]
fn switches_stack_the_sealed_writers_above_the_base() {
    let below = empty();
    assert_eq!(below.source(5).unwrap(), Source::Base);
    let first = LiveMap::new(BLOCKS);
    first.set(1..2, Ownership::Data);
    first.set(2..3, Ownership::Zero);
    first.set(INDEX_PAGE + 1..INDEX_PAGE + 2, Ownership::Data);
    let below = below.over_sealed_writer(layer("w1"), &first).unwrap();
    assert_eq!(below.source(1).unwrap(), Source::Layer(0));
    assert_eq!(below.source(2).unwrap(), Source::Zero);
    assert_eq!(below.source(3).unwrap(), Source::Base);
    assert_eq!(below.source(INDEX_PAGE + 1).unwrap(), Source::Layer(0));
    let second = LiveMap::new(BLOCKS);
    second.set(3..4, Ownership::Data);
    second.set(1..2, Ownership::Zero);
    let below = below.over_sealed_writer(layer("w2"), &second).unwrap();
    assert_eq!(below.layers().len(), 2);
    assert_eq!(below.source(1).unwrap(), Source::Zero);
    assert_eq!(below.source(2).unwrap(), Source::Zero);
    assert_eq!(below.source(3).unwrap(), Source::Layer(0));
    // A page the second writer never wrote is shared with the view before it.
    assert_eq!(below.source(INDEX_PAGE + 1).unwrap(), Source::Layer(1));
    assert_eq!(below.source(2 * INDEX_PAGE).unwrap(), Source::Base);
}

#[test]
fn a_switch_past_the_depth_limit_is_refused() {
    let mut below = empty();
    let map = LiveMap::new(BLOCKS);
    for i in 0..MAX_LAYERS - 1 {
        below = below
            .over_sealed_writer(layer(&format!("w{i}")), &map)
            .unwrap();
    }
    let error = below.over_sealed_writer(layer("full"), &map).unwrap_err();
    assert!(matches!(
        error,
        crate::engine::EngineError::ChainFull { .. }
    ));
}

fn index_file(owners: &[u8], inodes: &[u64]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = crate::testkit::extent_dir();
    let bytes = ChainIndex::encode(BLOCKS * 4096, inodes, owners).unwrap();
    let path = dir.path().join("x.index");
    fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn attach(path: &Path) -> LazyIndex {
    let file = File::open(path).unwrap();
    let length = file.metadata().unwrap().len();
    LazyIndex::attach(file, length, &PositionalFactory).unwrap()
}

#[test]
fn a_lazy_index_reads_a_page_when_a_lookup_reaches_it() {
    let mut owners = vec![0u8; BLOCKS as usize];
    owners[3] = 1;
    owners[4] = 2;
    owners[INDEX_PAGE as usize + 9] = OWNER_ZERO;
    let (_dir, path) = index_file(&owners, &[11, 12]);
    let index = attach(&path);
    assert_eq!(index.owner(3).unwrap(), Owner::Layer(1));
    assert_eq!(index.owner(4).unwrap(), Owner::Layer(2));
    assert_eq!(index.owner(5).unwrap(), Owner::Base);
    assert_eq!(index.owner(INDEX_PAGE + 9).unwrap(), Owner::Zero);
    // A page whose bit is clear is never read.
    assert_eq!(index.owner(2 * INDEX_PAGE + 1).unwrap(), Owner::Base);
    assert!(index.owner(BLOCKS).is_err());
}

#[test]
fn a_page_whose_crc_fails_fails_only_the_lookups_that_reach_it() {
    let mut owners = vec![0u8; BLOCKS as usize];
    owners[3] = 1;
    owners[INDEX_PAGE as usize + 9] = 1;
    let (_dir, path) = index_file(&owners, &[11]);
    let mut bytes = fs::read(&path).unwrap();
    let layout = crate::chain_index::IndexLayout::new(BLOCKS * 4096);
    bytes[(layout.owners_offset + INDEX_PAGE + 100) as usize] = 1;
    fs::write(&path, bytes).unwrap();
    let index = attach(&path);
    assert_eq!(index.owner(3).unwrap(), Owner::Layer(1));
    let error = index.owner(INDEX_PAGE + 9).unwrap_err();
    assert!(
        matches!(error, crate::engine::EngineError::Format { .. }),
        "{error:?}"
    );
    assert_eq!(index.owner(2 * INDEX_PAGE).unwrap(), Owner::Base);
}

#[test]
fn an_index_of_the_wrong_length_is_refused_at_attach() {
    let owners = vec![0u8; BLOCKS as usize];
    let (_dir, path) = index_file(&owners, &[11]);
    let file = File::open(&path).unwrap();
    let length = file.metadata().unwrap().len();
    let error = LazyIndex::attach(file, length + 1, &PositionalFactory);
    assert!(error.is_err());
}

/// An index another process put in its place by a rename, and one whose name is gone, read as
/// they were mapped.
#[test]
fn an_index_replaced_by_name_reads_as_it_was_attached() {
    let mut owners = vec![0u8; BLOCKS as usize];
    owners[3] = 1;
    let (dir, path) = index_file(&owners, &[11, 12]);
    let index = attach(&path);
    owners[3] = 2;
    let next = dir.path().join("next");
    let bytes = ChainIndex::encode(BLOCKS * 4096, &[11, 12], &owners).unwrap();
    fs::write(&next, bytes).unwrap();
    fs::rename(&next, &path).unwrap();
    assert_eq!(index.owner(3).unwrap(), Owner::Layer(1));
    assert_eq!(attach(&path).owner(3).unwrap(), Owner::Layer(2));
    fs::remove_file(&path).unwrap();
    assert_eq!(index.owner(3).unwrap(), Owner::Layer(1));
}

#[test]
fn the_index_owners_shift_under_the_sealed_writers() {
    let mut owners = vec![0u8; BLOCKS as usize];
    owners[0] = 1;
    owners[1] = 2;
    owners[2] = OWNER_ZERO;
    let (_dir, path) = index_file(&owners, &[11, 12]);
    let below = Below {
        upper: Vec::new(),
        shift: 0,
        index: Some(Arc::new(attach(&path))),
        layers: vec![layer("a"), layer("b")],
        base: base(),
    };
    assert_eq!(below.source(0).unwrap(), Source::Layer(0));
    assert_eq!(below.source(1).unwrap(), Source::Layer(1));
    assert_eq!(below.source(2).unwrap(), Source::Zero);
    let map = LiveMap::new(BLOCKS);
    map.set(5..6, Ownership::Data);
    let below = below.over_sealed_writer(layer("w"), &map).unwrap();
    assert_eq!(below.source(5).unwrap(), Source::Layer(0));
    assert_eq!(below.source(0).unwrap(), Source::Layer(1));
    assert_eq!(below.source(1).unwrap(), Source::Layer(2));
    assert_eq!(below.source(2).unwrap(), Source::Zero);
    assert_eq!(below.source(3).unwrap(), Source::Base);
}
