use super::*;
use crate::fs::HostFs;
use crate::fs::types::{MNT_RELATIME, O_CREAT, O_WRONLY};
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"mnt", 0o755);
        fs.dir(dev, b"src", 0o755);
        fs.dir(dev, b"src/sub", 0o755);
        fs.file(dev, b"src/f", b"data", 0o644);
        fs.file(dev, b"file", b"one", 0o644);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, MNT_RELATIME);
    })
}

fn fsopen(c: &mut Caller, name: &[u8], flags: u64) -> SysResult<u64> {
    let n = c.str(name);
    c.call(nr::FSOPEN, &[n, flags])
}

fn fsconfig(
    c: &mut Caller,
    fd: u64,
    cmd: u32,
    key: &[u8],
    value: &[u8],
    aux: i64,
) -> SysResult<u64> {
    let k = if key.is_empty() { 0 } else { c.str(key) };
    let v = if value.is_empty() { 0 } else { c.str(value) };
    c.call(nr::FSCONFIG, &[fd, u64::from(cmd), k, v, aux as u64])
}

fn move_mount(
    c: &mut Caller,
    from_fd: i64,
    from: &[u8],
    to_fd: i64,
    to: &[u8],
    flags: u32,
) -> SysResult<u64> {
    let (f, t) = (c.str(from), c.str(to));
    c.call(
        nr::MOVE_MOUNT,
        &[from_fd as u64, f, to_fd as u64, t, u64::from(flags)],
    )
}

fn view(c: &Caller) -> Arc<View> {
    Arc::clone(&c.ctx.thread.fs.context.get().state().view)
}

#[test]
fn fsopen_checks_in_the_kernels_order() {
    let mut c = world();
    assert_eq!(fsopen(&mut c, b"tmpfs", 2), Err(Errno::EINVAL));
    assert_eq!(fsopen(&mut c, b"ext4", 0), Err(Errno::EPERM));
    assert_eq!(fsopen(&mut c, b"nosuch", 0), Err(Errno::ENODEV));
    assert_eq!(fsopen(&mut c, &[b'a'; 300], 0), Err(Errno::ENAMETOOLONG));
    assert!(fsopen(&mut c, b"tmpfs", u64::from(FSOPEN_CLOEXEC)).is_ok());
    c.become_user(1000, 1000);
    assert_eq!(fsopen(&mut c, b"tmpfs", 0), Err(Errno::EPERM));
}

#[test]
fn fsconfig_shapes_and_parameters() {
    let mut c = world();
    let fd = fsopen(&mut c, b"tmpfs", 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fsconfig(&mut c, u64::MAX, FSCONFIG_SET_FLAG, b"ro", b"", 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, 99, b"", b"", 0),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_FLAG, b"ro", b"x", 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_CREATE, b"k", b"", 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_BINARY, b"size", b"1", 1),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_STRING, b"bogus", b"1", 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_FLAG, b"sync", b"", 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_STRING, b"size", b"1m", 0),
        Ok(0)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_STRING, b"source", b"t", 0),
        Ok(0)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_STRING, b"source", b"u", 0),
        Err(Errno::EINVAL)
    );
    // A descriptor that is no context.
    let other = c.open(b"/file", 0, 0).unwrap_or(-1) as u64;
    assert_eq!(
        fsconfig(&mut c, other, FSCONFIG_SET_FLAG, b"ro", b"", 0),
        Err(Errno::EINVAL)
    );
    // fsmount before the create.
    assert_eq!(c.call(nr::FSMOUNT, &[fd, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_CREATE, b"", b"", 0),
        Ok(0)
    );
    assert!(c.fs().log().iter().any(|e| matches!(
        e,
        FsLog::Tmpfs(_, o) if o == b"size=1m,uid=0,gid=0"
    )));
    // Parameters wait for the mount now.
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_STRING, b"size", b"2m", 0),
        Err(Errno::EBUSY)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_CREATE, b"", b"", 0),
        Err(Errno::EBUSY)
    );
}

#[test]
fn fsmount_makes_a_detached_tree_that_move_mount_attaches() {
    let mut c = world();
    let fd = fsopen(&mut c, b"tmpfs", 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_CREATE, b"", b"", 0),
        Ok(0)
    );
    assert_eq!(c.call(nr::FSMOUNT, &[fd, 2, 0]), Err(Errno::EINVAL));
    assert_eq!(
        c.call(nr::FSMOUNT, &[fd, 0, 0x20_0000]),
        Err(Errno::EINVAL),
        "MOUNT_ATTR_NOSYMFOLLOW is refused"
    );
    assert_eq!(
        c.call(nr::FSMOUNT, &[fd, 0, u64::from(MOUNT_ATTR_NOATIME)]),
        Err(Errno::EPERM)
    );
    let tree = c
        .call(nr::FSMOUNT, &[fd, 0, u64::from(MOUNT_ATTR_NOEXEC)])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FSMOUNT, &[fd, 0, 0]), Err(Errno::EBUSY));
    assert_eq!(view(&c).counts().1, 1);
    // A file made through the tree's descriptor lands on the tmpfs.
    let p = c.str(b"made");
    assert!(
        c.call(nr::OPENAT, &[tree, p, u64::from(O_WRONLY | O_CREAT), 0o644])
            .is_ok()
    );
    // Attach the tree at /mnt.
    assert_eq!(
        move_mount(&mut c, tree as i64, b"", -100, b"/mnt", 0),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        move_mount(
            &mut c,
            tree as i64,
            b"",
            -100,
            b"/file",
            MOVE_MOUNT_F_EMPTY_PATH
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        move_mount(&mut c, tree as i64, b"", -100, b"/mnt", MOVE_MOUNT_BENEATH),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        move_mount(
            &mut c,
            tree as i64,
            b"",
            -100,
            b"/mnt",
            MOVE_MOUNT_F_EMPTY_PATH
        ),
        Ok(0)
    );
    assert!(c.stat(b"/mnt/made").is_ok());
    assert_eq!(view(&c).counts().1, 0);
    let m = view(&c)
        .holder(b"/mnt")
        .map(|h| h.mount)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(m.has(MNT_NOEXEC));
    drop(m);
    // The file's close leaves the attached mount.
    assert_eq!(c.call(nr::CLOSE, &[tree]), Ok(0));
    assert!(c.stat(b"/mnt/made").is_ok());
    // A reconfigure after the mount.
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_SET_FLAG, b"ro", b"", 0),
        Ok(0)
    );
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_RECONFIGURE, b"", b"", 0),
        Ok(0)
    );
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Reconfigure(_, o) if o == b"ro"))
    );
    assert!(view(&c).holder(b"/mnt").is_ok_and(|h| h.mount.read_only()));
}

#[test]
fn a_tree_no_one_attached_dissolves_at_its_last_close() {
    let mut c = world();
    let fd = fsopen(&mut c, b"tmpfs", 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        fsconfig(&mut c, fd, FSCONFIG_CMD_CREATE, b"", b"", 0),
        Ok(0)
    );
    let tree = c
        .call(nr::FSMOUNT, &[fd, 0, 0])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::CLOSE, &[fd]), Ok(0));
    assert_eq!(view(&c).counts().1, 1);
    assert_eq!(c.call(nr::CLOSE, &[tree]), Ok(0));
    assert_eq!(view(&c).counts().1, 0);
    c.host().empty_trash();
    assert!(c.fs().live_tokens().is_empty());
}

#[test]
fn open_tree_clones_a_mount_as_a_detached_tree() {
    let mut c = world();
    let p = c.str(b"/src");
    assert_eq!(
        c.call(nr::OPEN_TREE, &[(-100i64) as u64, p, 0x4_0000]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(
            nr::OPEN_TREE,
            &[(-100i64) as u64, p, u64::from(AT_RECURSIVE)]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(
            nr::OPEN_TREE,
            &[(-100i64) as u64, 0, u64::from(OPEN_TREE_CLONE)]
        ),
        Err(Errno::EFAULT)
    );
    // Without the clone: an O_PATH open.
    let plain = c
        .call(nr::OPEN_TREE, &[(-100i64) as u64, p, 0])
        .unwrap_or_else(|e| panic!("{e}"));
    let f = crate::fs::fd::file(&mut c.ctx, plain as i32).unwrap_or_else(|e| panic!("{e}"));
    assert!(f.status() & O_PATH != 0);
    drop(f);
    let tree = c
        .call(
            nr::OPEN_TREE,
            &[
                (-100i64) as u64,
                p,
                u64::from(OPEN_TREE_CLONE | AT_RECURSIVE),
            ],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !c.fs().log().iter().any(|e| matches!(e, FsLog::Copy(..))),
        "the clone reads through its source's guest mount"
    );
    assert_eq!(view(&c).counts().1, 1);
    assert_eq!(
        move_mount(
            &mut c,
            tree as i64,
            b"",
            -100,
            b"/mnt",
            MOVE_MOUNT_F_EMPTY_PATH
        ),
        Ok(0)
    );
    assert!(c.stat(b"/mnt/f").is_ok());
    // The descriptor follows its tree to where it is attached.
    let name = c.str(b"f");
    let f = c.call(nr::OPENAT, &[tree, name, 0, 0]);
    assert!(f.is_ok(), "{f:?}");
    // A moved mount.
    assert_eq!(c.path_call(nr::MKDIR, b"/src/sub/x", &[0o755]), Ok(0));
    assert_eq!(
        move_mount(&mut c, -100, b"/mnt", -100, b"/src/sub/x", 0),
        Ok(0)
    );
    assert!(c.stat(b"/src/sub/x/f").is_ok());
    let f = c.call(nr::OPENAT, &[tree, name, 0, 0]);
    assert!(f.is_ok(), "{f:?}");
    // And moves as the mount it is now.
    assert_eq!(
        move_mount(
            &mut c,
            tree as i64,
            b"",
            -100,
            b"/mnt",
            MOVE_MOUNT_F_EMPTY_PATH
        ),
        Ok(0)
    );
    assert!(c.stat(b"/mnt/f").is_ok());
    assert!(c.stat(b"/src/sub/x/f").is_err());
    assert_eq!(c.path_call(nr::MKDIR, b"/src/sub/x2", &[0o755]), Ok(0));
    assert_eq!(
        move_mount(&mut c, -100, b"/mnt", -100, b"/src/sub/x2", 0),
        Ok(0)
    );
    assert_eq!(
        move_mount(&mut c, -100, b"/src", -100, b"/mnt", 0),
        Err(Errno::EINVAL)
    );
}
