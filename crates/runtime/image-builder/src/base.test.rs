use super::{ExplicitBase, diff_from_base};
use crate::testkit::{Kit, describe_tree, dir, link, put, symlink, tree};
use crate::tree::{NodeKind, StagingTree, split_path};

fn base(kit: &mut Kit) -> StagingTree {
    let mut t = tree();
    put(&mut t, "etc/hosts", kit.file(b"", 0o644));
    put(&mut t, "etc/passwd", kit.file(b"root", 0o644));
    put(&mut t, "usr/bin/a", kit.file(b"a", 0o755));
    put(&mut t, "usr/bin/b", kit.file(b"b", 0o755));
    put(&mut t, "var/cache/x", kit.file(b"x", 0o644));
    put(&mut t, "home/user/.profile", kit.file(b"p", 0o644));
    put(&mut t, "link", symlink(b"/usr"));
    t
}

fn paths(t: &StagingTree) -> Vec<String> {
    t.walk()
        .unwrap()
        .into_iter()
        .map(|(p, _)| String::from_utf8(p).unwrap())
        .collect()
}

fn kind_at(t: &StagingTree, path: &str) -> NodeKind {
    let id = t.find(path.as_bytes(), false).unwrap().unwrap();
    t.node(id).unwrap().kind.clone()
}

#[test]
fn an_image_that_changes_nothing_is_the_base_alone() {
    let mut kit = Kit::new();
    let b = base(&mut kit);
    let merged = b.clone();
    assert!(diff_from_base(&b, &merged, &[]).unwrap().is_none());
    // The same bytes stored again are no change.
    let mut again = b.clone();
    put(&mut again, "etc/passwd", kit.file(b"root", 0o644));
    assert!(diff_from_base(&b, &again, &[]).unwrap().is_none());
}

#[test]
fn layer_two_holds_changes_with_their_parents_and_whiteouts() {
    let mut kit = Kit::new();
    let b = base(&mut kit);
    let mut m = b.clone();
    put(
        &mut m,
        "etc/hosts",
        kit.file(b"127.0.0.1\tlocalhost\n", 0o644),
    );
    put(&mut m, "usr/bin/c", kit.file(b"c", 0o755));
    let var = m.find(b"var", false).unwrap().unwrap();
    m.detach(var, b"cache").unwrap();
    let bin = m.find(b"usr/bin", false).unwrap().unwrap();
    m.detach(bin, b"b").unwrap();
    m.meta_mut(m.find(b"usr", false).unwrap().unwrap())
        .unwrap()
        .mode = 0o700;
    put(&mut m, "link", symlink(b"/opt"));

    let diff = diff_from_base(&b, &m, &[]).unwrap().unwrap();
    assert_eq!(
        paths(&diff),
        [
            "etc",
            "etc/hosts",
            "link",
            "usr",
            "usr/bin",
            "usr/bin/b",
            "usr/bin/c",
            "var",
            "var/cache"
        ]
    );
    assert!(kind_at(&diff, "usr/bin/b").is_whiteout());
    assert!(kind_at(&diff, "var/cache").is_whiteout());
    assert_eq!(kind_at(&diff, "link"), NodeKind::Symlink(b"/opt".to_vec()));
    // Parents carry the merged tree's metadata.
    let usr = diff.find(b"usr", false).unwrap().unwrap();
    assert_eq!(diff.node(usr).unwrap().meta.mode, 0o700);
    let whiteout = diff.find(b"var/cache", false).unwrap().unwrap();
    assert_eq!(diff.node(whiteout).unwrap().meta.mode, 0);
    let want = describe_tree(&m, &kit.store);
    let got = describe_tree(&diff, &kit.store);
    assert_eq!(got["etc/hosts"].data, want["etc/hosts"].data);
}

#[test]
fn a_replaced_kind_copies_the_whole_merged_entry() {
    let mut kit = Kit::new();
    let b = base(&mut kit);
    let mut m = b.clone();
    // A directory replaced by a file, a file replaced by a directory with entries.
    put(&mut m, "var", kit.file(b"var is a file", 0o644));
    put(&mut m, "etc/passwd", dir(0o755));
    put(&mut m, "etc/passwd/inner", kit.file(b"i", 0o644));
    put(&mut m, "new/deep/tree", kit.file(b"t", 0o644));
    link(&mut m, "new/deep/twin", "new/deep/tree");
    let diff = diff_from_base(&b, &m, &[]).unwrap().unwrap();
    assert!(matches!(kind_at(&diff, "var"), NodeKind::File(_)));
    assert!(kind_at(&diff, "etc/passwd").is_dir());
    assert!(diff.find(b"etc/passwd/inner", false).unwrap().is_some());
    let tree_id = diff.find(b"new/deep/tree", false).unwrap();
    assert_eq!(diff.find(b"new/deep/twin", false).unwrap(), tree_id);
}

#[test]
fn direct_subtrees_compare_only_their_directory() {
    let mut kit = Kit::new();
    let b = base(&mut kit);
    let mut m = b.clone();
    // Changes under a direct subtree are not layer 2's: the writable disk covers the path.
    let user = m.find(b"home/user", false).unwrap().unwrap();
    m.detach(user, b".profile").unwrap();
    put(&mut m, "home/user/new", kit.file(b"n", 0o644));
    put(&mut m, "workspace", dir(0o777));
    let skip = vec![
        split_path(b"/home/user").unwrap(),
        split_path(b"/workspace").unwrap(),
    ];
    let diff = diff_from_base(&b, &m, &skip).unwrap().unwrap();
    assert_eq!(paths(&diff), ["workspace"]);
    assert!(kind_at(&diff, "workspace").is_dir());
    let mut unchanged = b.clone();
    let user = unchanged.find(b"home/user", false).unwrap().unwrap();
    unchanged.detach(user, b".profile").unwrap();
    assert!(
        diff_from_base(&b, &unchanged, &skip[..1])
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_base_must_be_the_images_first_layers() {
    let base = ExplicitBase {
        identity: "sha256:base".into(),
        diff_ids: vec![[1; 32], [2; 32]],
        tree: tree(),
    };
    base.check_prefix(&[[1; 32], [2; 32], [3; 32]]).unwrap();
    base.check_prefix(&[[1; 32], [2; 32]]).unwrap();
    assert!(base.check_prefix(&[[1; 32]]).is_err());
    assert!(base.check_prefix(&[[2; 32], [1; 32], [3; 32]]).is_err());
    let empty = ExplicitBase {
        diff_ids: Vec::new(),
        ..base
    };
    assert!(empty.check_prefix(&[[1; 32]]).is_err());
}
