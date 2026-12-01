use std::collections::BTreeMap;

use super::{HostsSource, LOOPBACK_NAMES, ensure_loopback_names, names_localhost};
use crate::content::ContentStore;
use crate::tree::{FileData, Metadata, Node, NodeKind, StagingTree, split_path};

fn setup() -> (tempfile::TempDir, ContentStore, StagingTree) {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::create(&dir.path().join("spill")).unwrap();
    (dir, store, StagingTree::new(Metadata::with_mode(0o755)))
}

fn put(tree: &mut StagingTree, path: &str, node: Node) {
    let place = tree
        .place(
            &split_path(path.as_bytes()).unwrap(),
            Some(&Metadata::with_mode(0o755)),
        )
        .unwrap()
        .unwrap();
    tree.put(&place, node).unwrap();
}

fn hosts_of(tree: &StagingTree, store: &ContentStore) -> Vec<u8> {
    let id = tree.find(b"etc/hosts", false).unwrap().unwrap();
    match &tree.node(id).unwrap().kind {
        NodeKind::File(FileData::Stored(c)) => store.read_all(c, 1 << 20).unwrap(),
        other => panic!("not a file: {other:?}"),
    }
}

#[test]
fn localhost_is_a_name_outside_a_comment_in_any_case() {
    assert!(names_localhost(b"127.0.0.1 localhost\n"));
    assert!(names_localhost(b"127.0.0.1\tLocalHost\n"));
    assert!(names_localhost(b"::1 ip6-localhost localhost # loop\n"));
    assert!(!names_localhost(b""));
    assert!(!names_localhost(b"# 127.0.0.1 localhost\n"));
    assert!(!names_localhost(b"127.0.0.1 # localhost\n"));
    assert!(!names_localhost(b"10.0.0.1 db\n"));
    // An address alone is no name.
    assert!(!names_localhost(b"localhost\n"));
    assert!(!names_localhost(b"127.0.0.1 localhost.localdomain\n"));
}

#[test]
fn an_absent_file_is_written_with_its_directory() {
    let (_d, mut store, mut tree) = setup();
    assert_eq!(
        ensure_loopback_names(&mut tree, &mut store).unwrap(),
        HostsSource::Written
    );
    assert_eq!(hosts_of(&tree, &store), LOOPBACK_NAMES);
    let id = tree.find(b"etc/hosts", false).unwrap().unwrap();
    assert_eq!(tree.node(id).unwrap().meta.mode, 0o644);
    assert!(LOOPBACK_NAMES.starts_with(b"127.0.0.1\tlocalhost\n"));
    assert!(LOOPBACK_NAMES.ends_with(b"127.0.1.1\tsandbox\n"));
}

#[test]
fn the_images_entries_follow_the_written_names_with_their_metadata() {
    let (_d, mut store, mut tree) = setup();
    let content = store.store_bytes(b"10.0.0.5\tdb\n").unwrap();
    let mut meta = Metadata::with_mode(0o600);
    meta.mtime = 1_700_000_000;
    meta.xattrs = BTreeMap::from([(b"user.k".to_vec(), b"v".to_vec())]);
    put(
        &mut tree,
        "etc/hosts",
        Node::new(meta.clone(), NodeKind::File(FileData::Stored(content))),
    );
    assert_eq!(
        ensure_loopback_names(&mut tree, &mut store).unwrap(),
        HostsSource::Written
    );
    let mut want = LOOPBACK_NAMES.to_vec();
    want.extend_from_slice(b"10.0.0.5\tdb\n");
    assert_eq!(hosts_of(&tree, &store), want);
    let id = tree.find(b"etc/hosts", false).unwrap().unwrap();
    assert_eq!(tree.node(id).unwrap().meta, meta);
}

#[test]
fn a_file_that_names_localhost_is_kept() {
    let (_d, mut store, mut tree) = setup();
    let content = store.store_bytes(b"127.0.0.1 localhost\n").unwrap();
    put(
        &mut tree,
        "etc/hosts",
        Node::new(
            Metadata::with_mode(0o644),
            NodeKind::File(FileData::Stored(content)),
        ),
    );
    let before = tree.node_count();
    assert_eq!(
        ensure_loopback_names(&mut tree, &mut store).unwrap(),
        HostsSource::Image
    );
    assert_eq!(tree.node_count(), before);
    assert_eq!(hosts_of(&tree, &store), b"127.0.0.1 localhost\n");
}

#[test]
fn a_linked_file_is_read_inside_the_root_and_replaced_by_a_file() {
    let (_d, mut store, mut tree) = setup();
    let content = store.store_bytes(b"10.1.1.1 cache\n").unwrap();
    put(
        &mut tree,
        "usr/share/hosts",
        Node::new(
            Metadata::with_mode(0o644),
            NodeKind::File(FileData::Stored(content)),
        ),
    );
    put(
        &mut tree,
        "etc/hosts",
        Node::new(
            Metadata::with_mode(0o777),
            NodeKind::Symlink(b"/usr/share/hosts".to_vec()),
        ),
    );
    ensure_loopback_names(&mut tree, &mut store).unwrap();
    let mut want = LOOPBACK_NAMES.to_vec();
    want.extend_from_slice(b"10.1.1.1 cache\n");
    assert_eq!(hosts_of(&tree, &store), want);
    // The link's target is untouched.
    let target = tree.find(b"usr/share/hosts", false).unwrap().unwrap();
    match &tree.node(target).unwrap().kind {
        NodeKind::File(FileData::Stored(c)) => {
            assert_eq!(store.read_all(c, 100).unwrap(), b"10.1.1.1 cache\n");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_directory_at_etc_hosts_is_refused() {
    let (_d, mut store, mut tree) = setup();
    put(
        &mut tree,
        "etc/hosts",
        Node::new(
            Metadata::with_mode(0o755),
            NodeKind::Directory(BTreeMap::new()),
        ),
    );
    assert!(ensure_loopback_names(&mut tree, &mut store).is_err());
}
