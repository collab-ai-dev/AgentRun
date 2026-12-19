use super::*;
use crate::fs::types::{O_RDONLY, O_WRONLY};
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root", 0o644);
        fs.file(dev, b"etc/hosts", b"127.0.0.1", 0o644);
        fs.dir(dev, b"dev", 0o755);
        fs.dir(dev, b"proc", 0o755);
        fs.dir(dev, b"sys", 0o755);
        fs.dir(dev, b"srv", 0o755);
        fs.dir(dev, b"srv/in", 0o755);
        fs.file(dev, b"srv/f", b"", 0o644);
        fs.dir(dev, b"keys", 0o755);
        fs.file(dev, b"keys/k", b"secret", 0o600);
        fs.dir(dev, b"w", 0o777);
        fs.link(dev, b"w/k", b"../keys/k");
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let shm = fs.mkfs();
        fs.file(shm, b"seg", b"", 0o600);
        let s = fs.mount(shm, b"", false, false);
        fs.bind(b"/dev/shm", s, 0);
        let inner = fs.mkfs();
        fs.file(inner, b"g", b"", 0o644);
        let i = fs.mount(inner, b"", false, false);
        fs.bind(b"/srv/in", i, 0);
        let etc = fs.mount(dev, b"etc", false, false);
        fs.bind_file(b"/etc/hosts", etc, b"hosts", MNT_RDONLY);
    })
}

#[test]
fn the_first_view_places_trees_before_real_mounts_of_equal_depth() {
    let mut c = world();
    let state = crate::fs::fs_state(&mut c.ctx);
    let v = &state.view;
    let dev = v.holder(b"/dev/null").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(dev.mount.tree(), Some(Tree::Dev));
    let shm = v.holder(b"/dev/shm/seg").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shm.mount.parent, dev.mount.id);
    assert_eq!(shm.rel, b"seg");
    assert_eq!(
        v.holder(b"/proc/self").map(|h| h.mount.tree()),
        Ok(Some(Tree::Proc))
    );
    assert_eq!(
        v.holder(b"/sys").map(|h| h.mount.tree()),
        Ok(Some(Tree::Sys))
    );
    assert!(c.stat(b"/dev/shm/seg").is_ok());
    assert!(c.stat(b"/proc").unwrap_or_else(|e| panic!("{e}")).is_dir());
    // Below a tree the pseudo files answer.
    assert!(c.lstat(b"/proc/self").is_ok());
    // No bind leaves the view empty.
    let empty = Caller::with_binds(|_, _| {});
    assert!(empty.ctx.thread.fs.context.get().state().view.is_empty());
}

#[test]
fn a_bind_of_one_file_is_held_by_the_view_alone() {
    let mut c = world();
    let s = c.stat(b"/etc/hosts").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.size, 9);
    assert_eq!(c.stat(b"/etc/hosts/x").map(|_| ()), Err(Errno::ENOTDIR));
    // The guest mount of the file's directory is writable: the sentry refuses the write.
    assert_eq!(c.open(b"/etc/hosts", O_WRONLY, 0), Err(Errno::EROFS));
    assert!(c.open(b"/etc/hosts", O_RDONLY, 0).is_ok());
    assert_eq!(
        c.path_call(nr::CHMOD, b"/etc/hosts", &[0o600]),
        Err(Errno::EROFS)
    );
    assert_eq!(
        c.path_call(nr::UNLINK, b"/etc/hosts", &[]),
        Err(Errno::EBUSY)
    );
    assert!(c.open(b"/etc/passwd", O_WRONLY, 0).is_ok());
}

#[test]
fn read_only_paths_bind_the_walked_object_with_the_mounts_below_it() {
    let mut c = world();
    let paths = [b"/srv".to_vec(), b"/nothing".to_vec(), b"/w/k".to_vec()];
    assert_eq!(crate::fs::prepare_paths(&mut c.ctx, &paths, &[]), Ok(()));
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Copy(_, true, false)))
    );
    assert_eq!(c.open(b"/srv/f", O_WRONLY, 0), Err(Errno::EROFS));
    assert_eq!(
        c.path_call(nr::MKDIR, b"/srv/x", &[0o755]),
        Err(Errno::EROFS)
    );
    // The mount below the place stays visible and writable.
    assert!(c.open(b"/srv/in/g", O_WRONLY, 0).is_ok());
    // A path through a link binds its target.
    assert_eq!(c.open(b"/keys/k", O_WRONLY, 0), Err(Errno::EROFS));
    assert!(c.open(b"/etc/passwd", O_WRONLY, 0).is_ok());
    // A second application changes nothing.
    let before = c.ctx.thread.fs.context.get().state().view.mounts().len();
    assert_eq!(crate::fs::prepare_paths(&mut c.ctx, &paths, &[]), Ok(()));
    assert_eq!(
        c.ctx.thread.fs.context.get().state().view.mounts().len(),
        before
    );
}

#[test]
fn a_read_only_path_with_no_copy_is_held_by_the_view() {
    let mut c = Caller::new(|fs, dev| {
        fs.dir(dev, b"srv", 0o755);
        fs.file(dev, b"srv/f", b"", 0o644);
        fs.no_copies();
    });
    assert_eq!(
        crate::fs::prepare_paths(&mut c.ctx, &[b"/srv".to_vec()], &[]),
        Ok(())
    );
    assert_eq!(c.open(b"/srv/f", O_WRONLY, 0), Err(Errno::EROFS));
}

#[test]
fn masked_paths_show_nothing() {
    let mut c = world();
    let masked = [b"/keys".to_vec(), b"/etc/passwd".to_vec()];
    assert_eq!(crate::fs::prepare_paths(&mut c.ctx, &[], &masked), Ok(()));
    let s = c.stat(b"/keys").unwrap_or_else(|e| panic!("{e}"));
    assert!(s.is_dir());
    assert_eq!(s.mode & 0o777, 0o555);
    assert_eq!(c.stat(b"/keys/k").map(|_| ()), Err(Errno::ENOENT));
    // A link into the masked directory shows nothing either.
    assert_eq!(c.stat(b"/w/k").map(|_| ()), Err(Errno::ENOENT));
    assert_eq!(c.open(b"/keys/k", O_RDONLY, 0), Err(Errno::ENOENT));
    // A masked file is the device `/dev/null` of the trees.
    let state = crate::fs::fs_state(&mut c.ctx);
    let held = state
        .view
        .holder(b"/etc/passwd")
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(held.mount.tree(), Some(Tree::Dev));
    assert_eq!(held.rel, b"/null");
    assert_eq!(c.path_call(nr::UNLINK, b"/keys/k", &[]), Err(Errno::EROFS));
    assert!(c.open(b"/keys", O_RDONLY, 0).is_ok());
    // The cover lists as an empty directory on a device of its own.
    let d = c
        .open(b"/keys", crate::fs::types::O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<Vec<u8>> = c
        .dents(d)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, [b".".to_vec(), b"..".to_vec()]);
    let buf = c.alloc(144);
    assert_eq!(c.call(nr::FSTAT, &[d as u64, buf]), Ok(0));
    let word =
        |b: &[u8], at: usize| u64::from_ne_bytes(b[at..at + 8].try_into().unwrap_or_default());
    let b = c.read(buf, 144);
    assert_eq!((word(&b, 0), word(&b, 8)), (s.dev, s.ino));
    let dev = c.stat(b"/dev").unwrap_or_else(|e| panic!("{e}"));
    assert_ne!((s.dev, s.ino), (dev.dev, dev.ino));
    assert_eq!(
        c.open(b"/keys", crate::fs::types::O_WRONLY, 0),
        Err(Errno::EISDIR)
    );
    assert_eq!(
        c.open(
            b"/keys/new",
            crate::fs::types::O_CREAT | crate::fs::types::O_WRONLY,
            0o644
        ),
        Err(Errno::EROFS)
    );
}

#[test]
fn tree_links_and_fd_links_open_their_targets() {
    use crate::fs::types::O_DIRECTORY;
    let mut c = world();
    // A link of a tree opens its target; a tree directory stats as a directory.
    assert!(c.open(b"/proc/mounts", 0, 0).is_ok());
    let d = c.open(b"/proc", O_DIRECTORY, 0).unwrap();
    let st = c.call(nr::FSTAT, &[d as u64, 0x50_0000]);
    assert_eq!(st, Ok(0));
    let mode = u32::from_ne_bytes(c.read(0x50_0000 + 24, 4).try_into().unwrap());
    assert_eq!(mode & 0o170_000, 0o040_000);
    // `fd/N` of a real file opens its path; of an object, the same open file.
    let f = c.open(b"/etc/hosts", 0, 0).unwrap();
    assert!(
        c.open(format!("/proc/self/fd/{f}").as_bytes(), 0, 0)
            .is_ok()
    );
    let fds = c.alloc(8);
    assert_eq!(c.call(nr::PIPE2, &[fds, 0]), Ok(0));
    let r = i32::from_ne_bytes(c.read(fds, 4).try_into().unwrap());
    let again = c
        .open(format!("/proc/self/fd/{r}").as_bytes(), 0, 0)
        .unwrap();
    let a = crate::fs::fd::file(&mut c.ctx, r).unwrap();
    let b = crate::fs::fd::file(&mut c.ctx, again).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
}
