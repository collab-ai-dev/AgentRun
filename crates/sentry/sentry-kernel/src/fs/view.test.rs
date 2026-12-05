use std::sync::Arc;

use super::*;
use crate::testhost::TestHost;

fn tree(id: u64, parent: u64, path: &[u8], tree: Tree) -> Mount {
    Mount {
        id,
        parent,
        path: path.into(),
        root_path: std::sync::Arc::from(&b"/"[..]),
        source: Source::Tree {
            tree,
            inner: b"/".as_slice().into(),
        },
        flags: 0,
        locked: 0,
        fs_type: b"tmpfs".as_slice().into(),
        src: b"none".as_slice().into(),
        own: None,
        made: None,
        guest: GuestFlags::new(0),
        live: MountLive::new(0),
        held: false,
        holds: None,
        devpts: None,
    }
}

fn real(id: u64, parent: u64, path: &[u8], host: &Arc<dyn Host>, fd: i32) -> Mount {
    Mount {
        id,
        parent,
        path: path.into(),
        root_path: std::sync::Arc::from(&b"/"[..]),
        source: Source::Real {
            root: HostFd::new(fd, Arc::clone(host)),
            file: None,
        },
        flags: 0,
        locked: 0,
        fs_type: b"ext4".as_slice().into(),
        src: b"/dev/vda".as_slice().into(),
        own: None,
        made: None,
        guest: GuestFlags::new(0),
        live: MountLive::new(0),
        held: false,
        holds: None,
        devpts: None,
    }
}

fn host() -> Arc<dyn Host> {
    Arc::new(TestHost::new())
}

fn holder_id(v: &View, path: &[u8]) -> SysResult<(u64, Vec<u8>)> {
    v.holder(path).map(|h| (h.mount.id, h.rel))
}

#[test]
fn the_longest_prefix_wins() {
    let h = host();
    let v = View::new(
        FIRST_VIEW_ID,
        vec![
            real(2, 0, b"/", &h, 1),
            real(4, 2, b"/a", &h, 2),
            real(6, 4, b"/a/b", &h, 3),
        ],
    );
    assert_eq!(holder_id(&v, b"/a/b/c"), Ok((6, b"c".to_vec())));
    assert_eq!(holder_id(&v, b"/a/b"), Ok((6, Vec::new())));
    assert_eq!(holder_id(&v, b"/a/x/y"), Ok((4, b"x/y".to_vec())));
    // A place holds its names only at a name's boundary.
    assert_eq!(holder_id(&v, b"/ab"), Ok((2, b"ab".to_vec())));
    assert_eq!(holder_id(&v, b"/"), Ok((2, Vec::new())));
    assert!(v.is_mount_root(b"/a"));
    assert!(!v.is_mount_root(b"/a/x"));
    assert!(v.mount_at_or_below(b"/a"));
    assert!(!v.mount_at_or_below(b"/c"));
    assert_eq!(
        v.read().visible().iter().map(|m| m.id).collect::<Vec<_>>(),
        [6, 4, 2]
    );
}

#[test]
fn trees_with_real_mounts_below() {
    let h = host();
    let v = View::new(
        FIRST_VIEW_ID,
        vec![
            real(2, 0, b"/", &h, 1),
            tree(4, 2, b"/dev", Tree::Dev),
            real(6, 4, b"/dev/shm", &h, 2),
        ],
    );
    assert_eq!(holder_id(&v, b"/dev/null"), Ok((4, b"/null".to_vec())));
    assert_eq!(holder_id(&v, b"/dev"), Ok((4, b"/".to_vec())));
    assert_eq!(holder_id(&v, b"/dev/shm/x"), Ok((6, b"x".to_vec())));
}

#[test]
fn a_mount_covering_its_own_path_takes_it() {
    let h = host();
    let v = View::new(
        FIRST_VIEW_ID,
        vec![
            real(2, 0, b"/", &h, 1),
            real(4, 2, b"/a", &h, 2),
            real(6, 4, b"/a", &h, 3),
        ],
    );
    assert_eq!(holder_id(&v, b"/a/x"), Ok((6, b"x".to_vec())));
    assert!(!v.read().visible().iter().any(|m| m.id == 4));
    // Two roots at one path: the newest.
    let r = View::new(
        FIRST_VIEW_ID,
        vec![real(2, 0, b"/", &h, 1), real(4, 0, b"/", &h, 2)],
    );
    assert_eq!(holder_id(&r, b"/x"), Ok((4, b"x".to_vec())));
}

#[test]
fn a_later_cover_hides_a_deeper_place() {
    let h = host();
    // `/a/b` was mounted on `/` before `/a` covered its place.
    let v = View::new(
        FIRST_VIEW_ID,
        vec![
            real(2, 0, b"/", &h, 1),
            real(4, 2, b"/a/b", &h, 2),
            real(6, 2, b"/a", &h, 3),
        ],
    );
    assert_eq!(holder_id(&v, b"/a/b/c"), Ok((6, b"b/c".to_vec())));
    // At one place on a mount the newest child wins.
    let w = View::new(
        FIRST_VIEW_ID,
        vec![
            real(2, 0, b"/", &h, 1),
            real(4, 2, b"/m", &h, 2),
            real(6, 2, b"/m", &h, 3),
        ],
    );
    assert_eq!(holder_id(&w, b"/m"), Ok((6, Vec::new())));
}

#[test]
fn a_mount_of_one_file() {
    let h = host();
    let file = Mount {
        source: Source::Real {
            root: HostFd::new(5, Arc::clone(&h)),
            file: Some(b"hosts".as_slice().into()),
        },
        ..real(4, 2, b"/etc/hosts", &h, 9)
    };
    let v = View::new(FIRST_VIEW_ID, vec![real(2, 0, b"/", &h, 1), file]);
    assert_eq!(holder_id(&v, b"/etc/hosts"), Ok((4, b"hosts".to_vec())));
    assert_eq!(
        holder_id(&v, b"/etc/hosts/x").map(|_| ()),
        Err(Errno::ENOTDIR)
    );
    assert_eq!(
        holder_id(&v, b"/etc/passwd"),
        Ok((2, b"etc/passwd".to_vec()))
    );
}

#[test]
fn no_holder_answers_enoent_and_changes_take_new_generations() {
    let h = host();
    let v = View::new(FIRST_VIEW_ID, vec![real(2, 0, b"/a", &h, 1)]);
    assert_eq!(holder_id(&v, b"/b").map(|_| ()), Err(Errno::ENOENT));
    let g = v.generation();
    let id = v.add(real(new_mount_id(), 0, b"/a/c", &h, 2));
    assert!(v.generation() > g);
    assert_eq!(v.mount(id).map(|m| m.parent), Some(2));
    let g = v.generation();
    assert!(v.remove(id).is_some());
    assert!(v.generation() > g);
    assert!(View::empty().is_empty());
}

#[test]
fn below_and_join() {
    assert_eq!(below(b"/", b"/a/b"), Some(&b"a/b"[..]));
    assert_eq!(below(b"/a", b"/a"), Some(&b""[..]));
    assert_eq!(below(b"/a", b"/ab"), None);
    assert_eq!(below(b"/a", b"/a/b"), Some(&b"b"[..]));
    assert_eq!(join(b"/", b"x"), b"/x");
    assert_eq!(join(b"/a", b"x"), b"/a/x");
    assert_eq!(join(b"/a", b""), b"/a");
}
