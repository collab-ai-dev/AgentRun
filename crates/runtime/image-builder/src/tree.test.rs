use std::collections::BTreeMap;

use super::{
    FileData, MAX_NAME_BYTES, Metadata, Node, NodeKind, StagingTree, join_path, split_path,
};
use crate::content::ContentStore;

fn dir() -> Node {
    Node::new(
        Metadata::with_mode(0o755),
        NodeKind::Directory(BTreeMap::new()),
    )
}

fn symlink(target: &str) -> Node {
    Node::new(
        Metadata::with_mode(0o777),
        NodeKind::Symlink(target.as_bytes().to_vec()),
    )
}

fn file(store: &mut ContentStore, bytes: &[u8]) -> Node {
    Node::new(
        Metadata::with_mode(0o644),
        NodeKind::File(FileData::Stored(store.store_bytes(bytes).unwrap())),
    )
}

fn put(tree: &mut StagingTree, path: &str, node: Node) -> super::NodeId {
    let components = split_path(path.as_bytes()).unwrap();
    let place = tree
        .place(&components, Some(&Metadata::with_mode(0o755)))
        .unwrap()
        .unwrap();
    tree.put(&place, node).unwrap()
}

fn store() -> (tempfile::TempDir, ContentStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::create(&dir.path().join("spill")).unwrap();
    (dir, store)
}

#[test]
fn paths_drop_leading_slashes_and_dots() {
    assert_eq!(
        split_path(b"./usr//bin/./ls").unwrap(),
        vec![b"usr".to_vec(), b"bin".to_vec(), b"ls".to_vec()]
    );
    assert_eq!(split_path(b"/etc/").unwrap(), vec![b"etc".to_vec()]);
    assert!(split_path(b"./").unwrap().is_empty());
    assert_eq!(join_path(&split_path(b"/a/b/c").unwrap()), b"a/b/c");
}

#[test]
fn a_dot_dot_component_refuses_the_path() {
    for bad in [&b"../etc/passwd"[..], b"a/../../b", b"a/.."] {
        let error = split_path(bad).unwrap_err();
        assert!(error.to_string().contains("`..`"), "{error}");
    }
    assert!(split_path(b"a\0b").is_err());
    let long = vec![b'x'; MAX_NAME_BYTES + 1];
    assert!(split_path(&long).is_err());
    assert!(split_path(&vec![b'x'; MAX_NAME_BYTES]).is_ok());
}

#[test]
fn parents_are_made_and_a_directory_keeps_its_entries() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "a/b/c", file(&mut store, b"c"));
    let b = tree.find(b"a/b", false).unwrap().unwrap();
    assert!(tree.node(b).unwrap().kind.is_dir());

    // A directory entry over a directory changes its metadata only.
    let mut meta = Metadata::with_mode(0o700);
    meta.uid = 1000;
    let again = put(
        &mut tree,
        "a/b",
        Node::new(meta, NodeKind::Directory(BTreeMap::new())),
    );
    assert_eq!(again, b);
    assert_eq!(tree.node(b).unwrap().meta.mode, 0o700);
    assert_eq!(tree.node(b).unwrap().meta.uid, 1000);
    assert!(tree.find(b"a/b/c", false).unwrap().is_some());
}

#[test]
fn a_file_over_a_directory_frees_everything_under_it() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "a/b/c", file(&mut store, b"c"));
    put(&mut tree, "a/b/d", file(&mut store, b"d"));
    assert_eq!(tree.node_count(), 5);
    put(&mut tree, "a", file(&mut store, b"now a file"));
    assert_eq!(tree.node_count(), 2);
    assert!(tree.find(b"a/b", false).unwrap().is_none());
}

#[test]
fn hard_links_share_a_node_until_the_last_name_goes() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    let id = put(&mut tree, "x", file(&mut store, b"shared"));
    tree.attach(tree.root(), b"y", id).unwrap();
    assert_eq!(tree.node(id).unwrap().links(), 2);
    tree.detach(tree.root(), b"x").unwrap();
    assert_eq!(tree.node(id).unwrap().links(), 1);
    assert_eq!(tree.find(b"y", false).unwrap(), Some(id));
    tree.detach(tree.root(), b"y").unwrap();
    assert!(tree.get(id).is_none());
    assert_eq!(tree.node_count(), 1);
}

#[test]
fn a_directory_takes_one_name() {
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    let id = put(&mut tree, "d", dir());
    let error = tree.attach(tree.root(), b"e", id).unwrap_err();
    assert!(error.to_string().contains("second name"), "{error}");
}

#[test]
fn absolute_links_resolve_from_the_trees_root() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "usr/lib/x", file(&mut store, b"x"));
    put(&mut tree, "lib", symlink("/usr/lib"));
    // An entry under the link lands in its target.
    put(&mut tree, "lib/y", file(&mut store, b"y"));
    assert!(tree.find(b"usr/lib/y", false).unwrap().is_some());
    let lib = tree.find(b"lib", false).unwrap().unwrap();
    assert!(matches!(tree.node(lib).unwrap().kind, NodeKind::Symlink(_)));
    let followed = tree.find(b"lib", true).unwrap().unwrap();
    assert_eq!(Some(followed), tree.find(b"usr/lib", false).unwrap());
}

#[test]
fn dot_dot_in_a_link_target_is_held_at_the_root() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "etc", dir());
    put(&mut tree, "escape", symlink("../../../../etc"));
    put(&mut tree, "escape/passwd", file(&mut store, b"root:x:0:0"));
    assert!(tree.find(b"etc/passwd", false).unwrap().is_some());
    // A relative link with `..` steps up inside the tree.
    put(&mut tree, "a/b", dir());
    put(&mut tree, "a/b/up", symlink("../../etc"));
    assert_eq!(
        tree.find(b"a/b/up/passwd", false).unwrap(),
        tree.find(b"etc/passwd", false).unwrap()
    );
}

#[test]
fn link_loops_are_refused() {
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "a", symlink("b"));
    put(&mut tree, "b", symlink("a"));
    let components = split_path(b"a/x").unwrap();
    let error = tree
        .place(&components, Some(&Metadata::with_mode(0o755)))
        .unwrap_err();
    assert!(error.to_string().contains("symbolic links"), "{error}");
}

#[test]
fn a_parent_that_is_a_file_is_refused() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "f", file(&mut store, b"f"));
    let components = split_path(b"f/x").unwrap();
    let error = tree
        .place(&components, Some(&Metadata::with_mode(0o755)))
        .unwrap_err();
    assert!(error.to_string().contains("not a directory"), "{error}");
    // A read-only lookup answers absence instead.
    assert!(tree.find(b"f/x", false).unwrap().is_none());
}

#[test]
fn a_missing_parent_without_create_is_absent() {
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    let components = split_path(b"no/such/entry").unwrap();
    assert!(tree.place(&components, None).unwrap().is_none());
    assert_eq!(tree.node_count(), 1);
}

#[test]
fn walk_is_depth_first_in_name_order() {
    let (_d, mut store) = store();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    put(&mut tree, "b/z", file(&mut store, b"z"));
    put(&mut tree, "a", file(&mut store, b"a"));
    put(&mut tree, "b/c", file(&mut store, b"c"));
    let paths: Vec<String> = tree
        .walk()
        .unwrap()
        .into_iter()
        .map(|(p, _)| String::from_utf8(p).unwrap())
        .collect();
    assert_eq!(paths, ["a", "b", "b/c", "b/z"]);
}

#[test]
fn same_entry_compares_bytes_and_metadata() {
    let (_d, mut store) = store();
    let a = file(&mut store, b"same");
    let b = file(&mut store, b"same");
    let c = file(&mut store, b"other");
    assert!(a.same_entry(&b));
    assert!(!a.same_entry(&c));
    let mut d = b.clone();
    d.meta.mtime = 5;
    assert!(!a.same_entry(&d));
    assert!(dir().same_entry(&dir()));
    assert!(!dir().same_entry(&symlink("x")));
}
