use std::sync::atomic::Ordering;

use super::*;
use crate::fs::types::{MNT_RDONLY, O_DIRECTORY, O_PATH, O_RDONLY, S_IFIFO, S_IFLNK};
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root", 0o644);
        fs.dir(dev, b"tmp", 0o777);
        fs.dir(dev, b"tmp/d", 0o755);
        fs.file(dev, b"tmp/d/f", b"", 0o644);
        fs.file(dev, b"tmp/f", b"f", 0o644);
        fs.link(dev, b"tmp/l", b"d");
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/x", b"", 0o644);
        fs.dir(dev, b"ro", 0o755);
        fs.dir(dev, b"mnt", 0o755);
        fs.dir(dev, b"tmp/point", 0o755);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
        let other = fs.mkfs();
        fs.file(other, b"g", b"", 0o644);
        let m = fs.mount(other, b"", false, false);
        fs.bind(b"/mnt", m, 0);
        let p = fs.mount(other, b"", false, false);
        fs.bind(b"/tmp/point", p, 0);
    })
}

fn root_fd(c: &mut Caller) -> i32 {
    let state = crate::fs::fs_state(&mut c.ctx);
    let held = state.view.holder(b"/").unwrap_or_else(|e| panic!("{e}"));
    held.mount.root().map_or(-1, crate::platform::HostFd::raw)
}

#[test]
fn a_name_below_a_mounts_root_takes_no_descriptor_of_the_root() {
    let mut c = world();
    let root = root_fd(&mut c);
    c.fs().clear_log();
    assert_eq!(c.path_call(nr::MKDIR, b"/x", &[0o777]), Ok(0));
    // The root of a real mount of a directory is known to be a directory: no stat of it.
    assert_eq!(c.fs().log(), [FsLog::Mkdir(root, b"x".to_vec(), 0o755)]);
    // The umask applies.
    assert_eq!(
        c.fs().stat(c.dev, b"x").map(|s| s.mode & 0o7777),
        Some(0o755)
    );
}

#[test]
fn mkdir_and_the_new_name_order() {
    let mut c = world();
    assert_eq!(
        c.path_call(nr::MKDIR, b"/tmp/f", &[0o755]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.path_call(nr::MKDIR, b"/tmp/.", &[0o755]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.path_call(nr::MKDIR, b"/tmp/..", &[0o755]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.path_call(nr::MKDIR, b"/nothing/x", &[0o755]),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        c.path_call(nr::MKDIR, b"/etc/passwd/x", &[0o755]),
        Err(Errno::ENOTDIR)
    );
    assert_eq!(c.path_call(nr::MKDIR, b"/tmp/new/", &[0o700]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/new").map(|s| s.is_dir()),
        Some(true)
    );
    // A create on a read-only mount answers the name first.
    assert_eq!(
        c.path_call(nr::MKDIR, b"/ro/x", &[0o755]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.path_call(nr::MKDIR, b"/ro/y", &[0o755]),
        Err(Errno::EROFS)
    );
    // Through a link of its parent.
    assert_eq!(c.path_call(nr::MKDIR, b"/tmp/l/sub", &[0o755]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/d/sub").map(|s| s.is_dir()),
        Some(true)
    );
    let d = c
        .open(b"/tmp", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let p = c.str(b"at");
    assert_eq!(c.call(nr::MKDIRAT, &[d as u64, p, 0o755]), Ok(0));
    assert!(c.fs().stat(c.dev, b"tmp/at").is_some());
}

#[test]
fn mknod_makes_no_device_and_checks_in_the_kernels_order() {
    let mut c = world();
    assert_eq!(
        c.call(nr::MKNOD, &[0, u64::from(S_IFDIR | 0o644), 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        c.call(nr::MKNOD, &[0, u64::from(S_IFLNK | 0o644), 0]),
        Err(Errno::EINVAL)
    );
    let chr = u64::from(S_IFCHR | 0o644);
    assert_eq!(
        c.path_call(nr::MKNOD, b"/tmp/f", &[chr, 0]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.path_call(nr::MKNOD, b"/ro/z", &[chr, 0]),
        Err(Errno::EROFS)
    );
    assert_eq!(
        c.path_call(nr::MKNOD, b"/tmp/dev", &[chr, 0x103]),
        Err(Errno::EPERM)
    );
    assert!(c.fs().stat(c.dev, b"tmp/dev").is_none());
    assert_eq!(
        c.path_call(nr::MKNOD, b"/tmp/fifo", &[u64::from(S_IFIFO | 0o644), 0]),
        Ok(0)
    );
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/fifo").map(|s| s.kind()),
        Some(S_IFIFO)
    );
    assert_eq!(c.path_call(nr::MKNOD, b"/tmp/reg", &[0o600, 0]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/reg").map(|s| s.kind()),
        Some(S_IFREG)
    );
    c.become_user(1000, 1000);
    assert_eq!(
        c.path_call(nr::MKNOD, b"/etc/dev", &[chr, 0]),
        Err(Errno::EACCES)
    );
}

#[test]
fn symlink_rules() {
    let mut c = world();
    assert_eq!(c.two_paths(nr::SYMLINK, b"", b"/tmp/s"), Err(Errno::ENOENT));
    assert_eq!(
        c.two_paths(nr::SYMLINK, b"target", b"/tmp/s/"),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        c.two_paths(nr::SYMLINK, b"target", b"/tmp/f/"),
        Err(Errno::EEXIST)
    );
    assert_eq!(c.two_paths(nr::SYMLINK, b"target", b"/tmp/s"), Ok(0));
    assert_eq!(c.fs().read(c.dev, b"tmp/s"), Some(b"target".to_vec()));
    assert_eq!(
        c.two_paths(nr::SYMLINK, b"target", b"/ro/s"),
        Err(Errno::EROFS)
    );
}

#[test]
fn unlink_and_rmdir_rules() {
    let mut c = world();
    let p = c.str(b"/tmp/f");
    assert_eq!(
        c.call(nr::UNLINKAT, &[AT_FDCWD as u64, p, 0x100]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.path_call(nr::UNLINK, b"/tmp/f/", &[]),
        Err(Errno::ENOTDIR)
    );
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/d/", &[]), Err(Errno::EISDIR));
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/d", &[]), Err(Errno::EISDIR));
    assert_eq!(c.path_call(nr::UNLINK, b"/ro/x", &[]), Err(Errno::EROFS));
    assert_eq!(
        c.path_call(nr::UNLINK, b"/tmp/point", &[]),
        Err(Errno::EBUSY)
    );
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/..", &[]), Err(Errno::EISDIR));
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/f", &[]), Ok(0));
    assert!(c.fs().stat(c.dev, b"tmp/f").is_none());
    assert_eq!(c.path_call(nr::RMDIR, b"/tmp/.", &[]), Err(Errno::EINVAL));
    assert_eq!(
        c.path_call(nr::RMDIR, b"/tmp/..", &[]),
        Err(Errno::ENOTEMPTY)
    );
    assert_eq!(c.path_call(nr::RMDIR, b"/", &[]), Err(Errno::EBUSY));
    assert_eq!(
        c.path_call(nr::RMDIR, b"/tmp/point", &[]),
        Err(Errno::EBUSY)
    );
    assert_eq!(
        c.path_call(nr::RMDIR, b"/tmp/d", &[]),
        Err(Errno::ENOTEMPTY)
    );
    let before = c.ctx.kernel.fs.removed_dirs.load(Ordering::SeqCst);
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/d/f", &[]), Ok(0));
    assert_eq!(c.path_call(nr::RMDIR, b"/tmp/d", &[]), Ok(0));
    assert_eq!(
        c.ctx.kernel.fs.removed_dirs.load(Ordering::SeqCst),
        before + 1
    );
    let p = c.str(b"/tmp/l");
    assert_eq!(c.call(nr::UNLINKAT, &[AT_FDCWD as u64, p, 0]), Ok(0));
}

#[test]
fn a_hard_link_and_a_rename_across_two_view_mounts_answer_exdev_before_erofs() {
    let mut c = world();
    // `/data` and `/ro` are two view mounts of one filesystem.
    assert_eq!(
        c.two_paths(nr::LINK, b"/data/x", b"/ro/y"),
        Err(Errno::EROFS)
    );
    assert_eq!(
        c.two_paths(nr::LINK, b"/data/x", b"/mnt/y"),
        Err(Errno::EXDEV)
    );
    assert_eq!(
        c.two_paths(nr::LINK, b"/data/x", b"/mnt/g"),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/data/x", b"/ro/y"),
        Err(Errno::EXDEV)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/ro/x", b"/ro/y"),
        Err(Errno::EROFS)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/f", b"/mnt/f"),
        Err(Errno::EXDEV)
    );
    // A link of a descriptor into another view mount.
    let f = c
        .open(b"/data/x", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let e = c.str(b"");
    let n = c.str(b"/mnt/z");
    assert_eq!(
        c.call(
            nr::LINKAT,
            &[f as u64, e, AT_FDCWD as u64, n, u64::from(AT_EMPTY_PATH)]
        ),
        Err(Errno::EXDEV)
    );
    let n = c.str(b"/tmp/z");
    assert_eq!(
        c.call(
            nr::LINKAT,
            &[f as u64, e, AT_FDCWD as u64, n, u64::from(AT_EMPTY_PATH)]
        ),
        Ok(0)
    );
    assert_eq!(c.fs().stat(c.dev, b"tmp/z").map(|s| s.nlink), Some(2));
    assert_eq!(c.two_paths(nr::LINK, b"/tmp/f", b"/tmp/f2"), Ok(0));
    assert_eq!(
        c.two_paths(nr::LINK, b"/nothing", b"/tmp/f/"),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        c.two_paths(nr::LINK, b"/tmp/d", b"/tmp/d2"),
        Err(Errno::EPERM)
    );
    let a = c.str(b"/tmp/f");
    let b = c.str(b"/tmp/f3");
    assert_eq!(
        c.call(nr::LINKAT, &[AT_FDCWD as u64, a, AT_FDCWD as u64, b, 0x1]),
        Err(Errno::EINVAL)
    );
    // A followed descriptor's link names the descriptor's file; a directory's is refused.
    let held = c.str(format!("/proc/self/fd/{f}").as_bytes());
    let n = c.str(b"/tmp/z3");
    assert_eq!(
        c.call(
            nr::LINKAT,
            &[AT_FDCWD as u64, held, AT_FDCWD as u64, n, 0x400]
        ),
        Ok(0)
    );
    assert_eq!(c.fs().stat(c.dev, b"tmp/z3").map(|s| s.nlink), Some(3));
    let d = c
        .open(b"/tmp/d", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let held = c.str(format!("/proc/self/fd/{d}").as_bytes());
    let n = c.str(b"/tmp/z4");
    assert_eq!(
        c.call(
            nr::LINKAT,
            &[AT_FDCWD as u64, held, AT_FDCWD as u64, n, 0x400]
        ),
        Err(Errno::EPERM)
    );
    // Another identity than the opener's needs CAP_DAC_READ_SEARCH.
    c.become_user(1000, 1000);
    let n = c.str(b"/tmp/z2");
    assert_eq!(
        c.call(
            nr::LINKAT,
            &[f as u64, e, AT_FDCWD as u64, n, u64::from(AT_EMPTY_PATH)]
        ),
        Err(Errno::ENOENT)
    );
}

#[test]
fn a_directory_s_link_answers_for_its_new_name_first() {
    let mut c = world();
    for (new, answer) in [
        (&b"/tmp/f/"[..], Errno::EEXIST),
        (b"/tmp/f", Errno::EEXIST),
        (b"/tmp/none/x", Errno::ENOENT),
        (b"/mnt/y", Errno::EXDEV),
        (b"/tmp/e", Errno::EPERM),
    ] {
        assert_eq!(
            c.two_paths(nr::LINK, b"/tmp/d", new),
            Err(answer),
            "{new:?}"
        );
    }
}

#[test]
fn rename_rules() {
    let mut c = world();
    let (a, b) = (c.str(b"/tmp/f"), c.str(b"/tmp/g"));
    let at = AT_FDCWD as u64;
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, b, 8]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, b, 3]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/.", b"/tmp/x"),
        Err(Errno::EBUSY)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/f", b"/tmp/.."),
        Err(Errno::EBUSY)
    );
    let dd = c.str(b"/tmp/..");
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, dd, 1]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/f/", b"/tmp/x"),
        Err(Errno::ENOTDIR)
    );
    // Busy: a mount at or below the old name, a mount at the new one.
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp", b"/tmp2"),
        Err(Errno::EBUSY)
    );
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/f", b"/tmp/point"),
        Err(Errno::EBUSY)
    );
    // No-replace answers EEXIST before a mount point's EBUSY.
    let p = c.str(b"/tmp/point");
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, p, 1]),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, b, 4]),
        Err(Errno::EINVAL)
    );
    // One parent open for a rename within one directory.
    c.fs().clear_log();
    let moves = c.ctx.kernel.fs.moves();
    assert_eq!(c.two_paths(nr::RENAME, b"/tmp/f", b"/tmp/g"), Ok(0));
    let opens = c
        .fs()
        .log()
        .iter()
        .filter(|e| matches!(e, FsLog::Open(..)))
        .count();
    assert_eq!(opens, 1);
    assert!(c.ctx.kernel.fs.moves() > moves);
    assert_eq!(c.fs().read(c.dev, b"tmp/g"), Some(b"f".to_vec()));
    assert_eq!(c.two_paths(nr::RENAME, b"/tmp/g", b"/etc/g"), Ok(0));
    assert_eq!(c.fs().read(c.dev, b"etc/g"), Some(b"f".to_vec()));
    let (x, y) = (c.str(b"/etc/g"), c.str(b"/etc/passwd"));
    assert_eq!(c.call(nr::RENAMEAT2, &[at, x, at, y, 2]), Ok(0));
    assert_eq!(c.fs().read(c.dev, b"etc/passwd"), Some(b"f".to_vec()));
    assert_eq!(c.fs().read(c.dev, b"etc/g"), Some(b"root".to_vec()));
}
