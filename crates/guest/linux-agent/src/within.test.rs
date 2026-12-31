#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::TransferCommit;

use super::*;

fn upload(path: &str, commit: TransferCommit) -> UploadOpen {
    UploadOpen {
        path: path.to_owned(),
        commit,
        create: true,
        truncate: true,
        mode: None,
        transfer_id: 7,
    }
}

fn stat_of(path: &str, follow: bool) -> FileStatRequest {
    FileStatRequest {
        path: path.to_owned(),
        follow_symlinks: Some(follow),
    }
}

#[test]
fn a_tenant_path_lands_below_the_tree_and_a_tenant_id_in_its_range() {
    let root = Places::root();
    assert_eq!(root.at("/data"), "/data");
    assert_eq!(root.owner((1000, 1000)), (1000, 1000));
    assert_eq!(root.created_owner(), None);
    let tree = Places::tree("/run/agentrun-tenant/", false);
    assert_eq!(tree.tree_path(), Some("/run/agentrun-tenant"));
    assert_eq!(tree.at("/data"), "/run/agentrun-tenant/data");
    assert_eq!(tree.at("/"), "/run/agentrun-tenant");
    assert_eq!(tree.owner((1000, 1001)), (1000, 1001));
    let ranged = Places::tree("/run/agentrun-tenant", true);
    assert_eq!(ranged.owner((1000, 1001)), (101_000, 101_001));
    assert_eq!(ranged.created_owner(), Some((100_000, 100_000)));
}

#[test]
fn a_tenant_path_is_at_or_below_the_tree_alone() {
    const TREE: &str = "/run/agentrun-tenant";
    assert_eq!(tenant_path(TREE, TREE).as_deref(), Some("/"));
    assert_eq!(
        tenant_path(&format!("{TREE}/x"), TREE).as_deref(),
        Some("/x")
    );
    assert_eq!(
        tenant_path(&format!("{TREE}/x"), &format!("{TREE}/")).as_deref(),
        Some("/x")
    );
    assert_eq!(tenant_path("/run/agentrun-tenant-other", TREE), None);
    assert_eq!(tenant_path("/run", TREE), None);
}

#[test]
fn a_requests_files_land_in_the_tree_and_keep_their_tenant_paths() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(tree.join("home")).unwrap();
    let places = Places::tree(tree.to_str().unwrap(), false);

    let mut sink = open_upload(&places, &upload("/home/a.txt", TransferCommit::Atomic)).unwrap();
    sink.write_at(0, b"atomic").unwrap();
    assert!(tree.join("home/.a.txt.agentrun-upload.7").exists());
    sink.commit().unwrap();
    assert_eq!(std::fs::read(tree.join("home/a.txt")).unwrap(), b"atomic");
    assert!(!tree.join("home/.a.txt.agentrun-upload.7").exists());

    let mut sink = open_upload(&places, &upload("/home/b.txt", TransferCommit::InPlace)).unwrap();
    sink.write_at(2, b"in").unwrap();
    sink.commit().unwrap();
    assert_eq!(std::fs::read(tree.join("home/b.txt")).unwrap(), b"\0\0in");

    let (mut source, size) = open_download(&places, "/home/a.txt").unwrap();
    assert_eq!(size, 6);
    let mut read = [0u8; 6];
    assert_eq!(source.read_at(0, &mut read).unwrap(), 6);
    assert_eq!(&read, b"atomic");

    let answer = stat(&places, &stat_of("/home/a.txt", false)).unwrap();
    assert_eq!(answer.path, "/home/a.txt");
    assert_eq!(answer.size, 6);

    // Nothing landed outside the tree.
    assert!(!dir.path().join("home").exists());
    let missing = stat(&places, &stat_of("/home/none", true)).unwrap_err();
    assert_eq!(missing.code, AgentErrorCode::NotFound);
    let relative = open_download(&places, "home/a.txt").err().unwrap();
    assert_eq!(relative.code, AgentErrorCode::InvalidRequest);
}

#[test]
fn an_aborted_atomic_upload_leaves_its_target_in_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(tree.join("kept"), b"kept").unwrap();
    let places = Places::tree(tree.to_str().unwrap(), false);
    let mut sink = open_upload(&places, &upload("/kept", TransferCommit::Atomic)).unwrap();
    sink.write_at(0, b"lost").unwrap();
    sink.abort();
    assert_eq!(std::fs::read(tree.join("kept")).unwrap(), b"kept");
    assert_eq!(std::fs::read_dir(&tree).unwrap().count(), 1);
}

// `RESOLVE_IN_ROOT` is Linux's: elsewhere a link is followed as the system follows it.
#[cfg(target_os = "linux")]
#[test]
fn a_link_the_tenant_made_resolves_within_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(tree.join("inside")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret"), b"agent's").unwrap();
    std::fs::write(tree.join("inside/secret"), b"tenant's").unwrap();
    // An absolute link to the agent's directory, and one that climbs out.
    std::os::unix::fs::symlink(&outside, tree.join("escape")).unwrap();
    std::os::unix::fs::symlink("../../outside", tree.join("inside/climb")).unwrap();
    std::os::unix::fs::symlink("/inside", tree.join("tenant")).unwrap();
    let places = Places::tree(tree.to_str().unwrap(), false);

    for path in ["/escape/secret", "/inside/climb/secret"] {
        let refused = open_download(&places, path).err().unwrap();
        assert_eq!(refused.code, AgentErrorCode::NotFound, "{path}");
    }
    // A link within the tree is followed as the tree's root would follow it.
    let (mut source, _) = open_download(&places, "/tenant/secret").unwrap();
    let mut read = [0u8; 8];
    assert_eq!(source.read_at(0, &mut read).unwrap(), 8);
    assert_eq!(&read, b"tenant's");
    // An upload through the escaping link lands in the tree, never in the agent's directory.
    let mut sink = open_upload(&places, &upload("/escape", TransferCommit::InPlace));
    if let Ok(sink) = sink.as_mut() {
        sink.write_at(0, b"x").unwrap();
    }
    assert_eq!(std::fs::read(outside.join("secret")).unwrap(), b"agent's");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
    // A link is its own metadata unless the stat follows it.
    let link = stat(&places, &stat_of("/tenant", false)).unwrap();
    assert_eq!(
        link.kind,
        agentrun_guest_wire::operations::FileKind::Symlink
    );

    // The link leads to a path the tree does not hold: nothing is made outside it.
    let _ = resolve::make_dirs(tree.to_str().unwrap(), "/escape/made/deeper", 0o755);
    assert!(!outside.join("made").exists());
    resolve::make_dirs(tree.to_str().unwrap(), "/tenant/made/deeper", 0o755).unwrap();
    assert!(tree.join("inside/made/deeper").is_dir());
    assert!(resolve::without_links(tree.to_str().unwrap(), "/escape").is_err());
    assert!(resolve::without_links(tree.to_str().unwrap(), "/inside").is_ok());
}

// Elsewhere the system follows a link by its own root.
#[cfg(target_os = "linux")]
#[test]
fn an_atomic_upload_lands_where_a_link_leads_within_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(tree.join("etc")).unwrap();
    std::fs::create_dir_all(tree.join("home")).unwrap();
    std::fs::write(tree.join("etc/config"), b"before").unwrap();
    for (name, to) in [("absolute", "/etc/config"), ("climbs", "../../../etc/new")] {
        std::os::unix::fs::symlink(to, tree.join("home").join(name)).unwrap();
    }
    let places = Places::tree(tree.to_str().unwrap(), false);
    for (path, lands) in [("/home/absolute", "config"), ("/home/climbs", "new")] {
        let mut sink = open_upload(&places, &upload(path, TransferCommit::Atomic)).unwrap();
        sink.write_at(0, b"after").unwrap();
        sink.commit().unwrap();
        assert_eq!(
            std::fs::read(tree.join("etc").join(lands)).unwrap(),
            b"after"
        );
        let link = std::fs::symlink_metadata(tree.join(&path[1..])).unwrap();
        assert!(link.is_symlink(), "{path}");
    }
    // One that is dropped leaves nothing.
    drop(open_upload(&places, &upload("/home/absolute", TransferCommit::Atomic)).unwrap());
    assert_eq!(std::fs::read_dir(tree.join("etc")).unwrap().count(), 2);
    assert!(!dir.path().join("etc").exists());
}
