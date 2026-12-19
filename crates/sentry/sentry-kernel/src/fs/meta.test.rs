use super::*;
use crate::fs::types::{
    AT_EMPTY_PATH, AT_FDCWD, MNT_NOEXEC, MNT_NOSUID, MNT_RDONLY, O_DIRECTORY, O_PATH, O_RDONLY,
    O_WRONLY, R_OK, S_IFLNK,
};
use crate::sys::nr;
use crate::task::rlimit::{RLIMIT_FSIZE, Rlimits};
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root", 0o644);
        fs.link(dev, b"etc/l", b"passwd");
        fs.dir(dev, b"bin", 0o755);
        fs.file(dev, b"bin/sh", b"ELF", 0o755);
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/f", b"data", 0o644);
        fs.dir(dev, b"ro", 0o755);
        fs.dir(dev, b"nx", 0o755);
        fs.dir(dev, b"w", 0o777);
        fs.link(dev, b"w/l", b"../ro/f");
        fs.link(dev, b"w/rodir", b"../ro");
        fs.file(dev, b"w/mine", b"", 0o600);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY | MNT_NOSUID);
        let bin = fs.mount(dev, b"bin", false, true);
        fs.bind(b"/nx", bin, MNT_NOEXEC);
    })
}

fn root_fd(c: &mut Caller) -> i32 {
    let state = crate::fs::fs_state(&mut c.ctx);
    let held = state.view.holder(b"/").unwrap_or_else(|e| panic!("{e}"));
    held.mount.root().map_or(-1, HostFd::raw)
}

#[test]
fn a_stat_of_a_mounts_root_asks_its_descriptor_and_no_right() {
    let mut c = world();
    let root = root_fd(&mut c);
    c.fs().clear_log();
    let s = c.stat(b"/").unwrap_or_else(|e| panic!("{e}"));
    assert!(s.is_dir());
    assert_eq!(c.fs().log(), [FsLog::Stat(root, Vec::new(), 0, false)]);
    let s = c.stat(b"/etc/l").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.size, 4);
    assert!(
        c.lstat(b"/etc/l")
            .unwrap_or_else(|e| panic!("{e}"))
            .is_link()
    );
}

#[test]
fn readlink_rules() {
    let mut c = world();
    c.fs().clear_log();
    // A mount's root asks the guest kernel nothing.
    assert_eq!(c.readlink(b"/ro"), Err(Errno::EINVAL));
    assert_eq!(c.readlink(b"/"), Err(Errno::EINVAL));
    assert!(
        c.fs()
            .log()
            .iter()
            .all(|e| !matches!(e, FsLog::Readlink(..)))
    );
    assert_eq!(c.readlink(b"/etc/l"), Ok(b"passwd".to_vec()));
    assert_eq!(c.readlink(b"/etc/passwd"), Err(Errno::EINVAL));
    // A trailing `/` follows and needs a directory, then answers EINVAL.
    assert_eq!(c.readlink(b"/etc/l/"), Err(Errno::ENOTDIR));
    assert_eq!(c.readlink(b"/w/rodir/"), Err(Errno::EINVAL));
    assert_eq!(c.readlink(b"/nothing"), Err(Errno::ENOENT));
    let p = c.str(b"/etc/l");
    let buf = c.alloc(16);
    assert_eq!(c.call(nr::READLINK, &[p, buf, 0]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::READLINK, &[p, buf, 1 << 32]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::READLINK, &[p, buf, 3]), Ok(3));
    assert_eq!(c.read(buf, 3), b"pas");
    // An empty path reads the link a descriptor opened `O_PATH | O_NOFOLLOW` holds.
    let l = c
        .open(b"/etc/l", O_PATH | O_NOFOLLOW, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let e = c.str(b"");
    assert_eq!(c.call(nr::READLINKAT, &[l as u64, e, buf, 16]), Ok(6));
    let f = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::READLINKAT, &[f as u64, e, buf, 16]),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        c.call(nr::READLINKAT, &[AT_FDCWD as u64, e, buf, 16]),
        Err(Errno::ENOENT)
    );
}

#[test]
fn link_targets_of_1_to_4095_bytes() {
    let mut c = world();
    for len in [1usize, 255, 256, 257, 4095] {
        let target = vec![b'x'; len];
        let t = c.str(&target);
        let name = format!("/w/t{len}");
        let p = c.str(name.as_bytes());
        assert_eq!(c.call(nr::SYMLINK, &[t, p]), Ok(0));
        assert_eq!(c.readlink(name.as_bytes()), Ok(target));
    }
}

#[test]
fn newfstatat_and_statx_rules() {
    let mut c = world();
    assert_eq!(
        c.stat_at(AT_FDCWD, b"/etc/passwd", 0x8000).map(|_| ()),
        Err(Errno::EINVAL)
    );
    assert!(c.stat_at(AT_FDCWD, b"/etc/passwd", 0x6000 | 0x800).is_ok());
    assert_eq!(c.stat_at(AT_FDCWD, b"", 0).map(|_| ()), Err(Errno::ENOENT));
    let f = c
        .open(b"/etc/passwd", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.stat_at(f, b"", AT_EMPTY_PATH).map(|s| s.size), Ok(4));
    let buf = c.alloc(144);
    assert_eq!(
        c.call(
            nr::NEWFSTATAT,
            &[f as u64, 0, buf, u64::from(AT_EMPTY_PATH)]
        ),
        Ok(0)
    );
    // The working directory.
    assert!(
        c.stat_at(AT_FDCWD, b"", AT_EMPTY_PATH)
            .unwrap_or_else(|e| panic!("{e}"))
            .is_dir()
    );
    // statx: the mask is always the basic stats, with the mount ID when asked.
    let p = c.str(b"/ro");
    let sx = c.alloc(256);
    assert_eq!(
        c.call(nr::STATX, &[AT_FDCWD as u64, p, 0, 0x1000, sx]),
        Ok(0)
    );
    let b = c.read(sx, 256);
    assert_eq!(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]), 0x7ff | 0x1000);
    let attrs = u64::from_ne_bytes(b[8..16].try_into().unwrap_or_default());
    assert_eq!(attrs, 0x2000);
    let state = crate::fs::fs_state(&mut c.ctx);
    let ro = state
        .view
        .holder(b"/ro")
        .unwrap_or_else(|e| panic!("{e}"))
        .mount
        .id;
    assert_eq!(
        u64::from_ne_bytes(b[144..152].try_into().unwrap_or_default()),
        ro
    );
    let p = c.str(b"/ro/f");
    assert_eq!(
        c.call(nr::STATX, &[AT_FDCWD as u64, p, 0, 0x7ff, sx]),
        Ok(0)
    );
    let b = c.read(sx, 256);
    assert_eq!(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]), 0x7ff);
    assert_eq!(
        u64::from_ne_bytes(b[8..16].try_into().unwrap_or_default()),
        0
    );
    assert_eq!(
        u64::from_ne_bytes(b[56..64].try_into().unwrap_or_default()),
        0x2000
    );
    assert_eq!(
        c.call(nr::STATX, &[AT_FDCWD as u64, p, 0x6000, 0, sx]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::STATX, &[AT_FDCWD as u64, p, 0, 1 << 31, sx]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::STATX, &[AT_FDCWD as u64, 0, 0, 0, sx]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn access_rules() {
    let mut c = world();
    let acc = |c: &mut Caller, path: &[u8], mode: u64| c.path_call(nr::ACCESS, path, &[mode]);
    assert_eq!(acc(&mut c, b"/etc/passwd", 8), Err(Errno::EINVAL));
    assert_eq!(acc(&mut c, b"/etc/passwd", u64::from(R_OK)), Ok(0));
    assert_eq!(acc(&mut c, b"/nothing", 0), Err(Errno::ENOENT));
    assert_eq!(acc(&mut c, b"/ro/f", u64::from(W_OK)), Err(Errno::EROFS));
    assert_eq!(acc(&mut c, b"/ro", u64::from(W_OK)), Err(Errno::EROFS));
    assert_eq!(acc(&mut c, b"/nx/sh", u64::from(X_OK)), Err(Errno::EACCES));
    assert_eq!(acc(&mut c, b"/bin/sh", u64::from(X_OK)), Ok(0));
    let p = c.str(b"/etc/passwd");
    assert_eq!(
        c.call(nr::FACCESSAT2, &[AT_FDCWD as u64, p, 0, 0x8]),
        Err(Errno::EINVAL)
    );
    let e = c.str(b"");
    assert_eq!(
        c.call(nr::FACCESSAT2, &[AT_FDCWD as u64, e, 0, 0]),
        Err(Errno::ENOENT)
    );
    let f = c
        .open(b"/etc/passwd", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(
            nr::FACCESSAT2,
            &[f as u64, e, u64::from(R_OK), u64::from(AT_EMPTY_PATH)]
        ),
        Ok(0)
    );
    // A setting of `/proc/sys` checks its own mode whatever the capabilities; another file of
    // `/proc` takes the override.
    let w = u64::from(W_OK);
    assert_eq!(
        acc(&mut c, b"/proc/sys/kernel/ostype", w),
        Err(Errno::EACCES)
    );
    assert_eq!(
        acc(&mut c, b"/proc/sys/kernel/ostype", u64::from(R_OK)),
        Ok(0)
    );
    assert_eq!(acc(&mut c, b"/proc/sys", w), Err(Errno::EACCES));
    assert_eq!(acc(&mut c, b"/proc/sys/kernel/hostname", w), Ok(0));
    assert_eq!(acc(&mut c, b"/proc/version", w), Ok(0));
    for (setting, answer) in [
        (&b"/proc/sys/kernel/ostype"[..], Err(Errno::EACCES)),
        (b"/proc/sys/kernel/hostname", Ok(0)),
    ] {
        let fd = c
            .open(setting, O_RDONLY, 0)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            c.call(nr::FACCESSAT2, &[fd as u64, e, w, u64::from(AT_EMPTY_PATH)]),
            answer
        );
    }
    // The directories of a process and of a thread refuse a write whatever the name.
    let (pid, tid) = (c.ctx.process.id(), c.ctx.thread.id());
    for dir in [
        "/proc/self".to_string(),
        "/proc/thread-self".to_string(),
        format!("/proc/self/task/{tid}"),
        format!("/proc/{pid}/task/{tid}"),
    ] {
        assert_eq!(acc(&mut c, dir.as_bytes(), w), Err(Errno::EPERM), "{dir}");
        assert_eq!(
            acc(&mut c, dir.as_bytes(), u64::from(R_OK | X_OK)),
            Ok(0),
            "{dir}"
        );
    }
    // Another user.
    c.become_user(1000, 1000);
    assert_eq!(
        acc(&mut c, b"/etc/passwd", u64::from(W_OK)),
        Err(Errno::EACCES)
    );
    assert_eq!(acc(&mut c, b"/w/mine", u64::from(R_OK)), Err(Errno::EACCES));
}

#[test]
fn a_change_through_a_link_into_a_read_only_bind_answers_erofs() {
    let mut c = world();
    // `/w/l` lives on the writable mount and leads into the read-only bind of the same filesystem.
    assert_eq!(c.path_call(nr::CHMOD, b"/w/l", &[0o600]), Err(Errno::EROFS));
    assert_eq!(c.path_call(nr::CHOWN, b"/w/l", &[1, 1]), Err(Errno::EROFS));
    assert_eq!(c.path_call(nr::TRUNCATE, b"/w/l", &[0]), Err(Errno::EROFS));
    assert_eq!(
        c.path_call(nr::MKDIR, b"/w/rodir/x", &[0o755]),
        Err(Errno::EROFS)
    );
    assert_eq!(c.open(b"/w/l", O_WRONLY, 0), Err(Errno::EROFS));
    // The same file through the writable path changes.
    assert_eq!(c.path_call(nr::CHMOD, b"/data/f", &[0o600]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"data/f").map(|s| s.mode & 0o777),
        Some(0o600)
    );
}

#[test]
fn mode_and_owner_changes() {
    let mut c = world();
    assert_eq!(c.path_call(nr::CHMOD, b"/etc/l", &[0o600]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| s.mode & 0o777),
        Some(0o600)
    );
    let p = c.str(b"/etc/l");
    assert_eq!(
        c.call(
            nr::FCHMODAT2,
            &[AT_FDCWD as u64, p, 0o644, u64::from(AT_SYMLINK_NOFOLLOW)]
        ),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        c.call(nr::FCHMODAT2, &[AT_FDCWD as u64, p, 0o644, 0x2]),
        Err(Errno::EINVAL)
    );
    assert_eq!(c.path_call(nr::LCHOWN, b"/etc/l", &[5, 6]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"etc/l").map(|s| (s.uid, s.gid)),
        Some((5, 6))
    );
    assert_eq!(c.fs().stat(c.dev, b"etc/passwd").map(|s| s.uid), Some(0));
    assert_eq!(
        c.path_call(nr::CHOWN, b"/etc/l", &[7, u64::from(u32::MAX)]),
        Ok(0)
    );
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| (s.uid, s.gid)),
        Some((7, 0))
    );
    // By descriptor: an O_PATH descriptor answers EBADF to fchmod, and changes with AT_EMPTY_PATH.
    let f = c
        .open(b"/etc/passwd", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FCHMOD, &[f as u64, 0o640]), Err(Errno::EBADF));
    let e = c.str(b"");
    assert_eq!(
        c.call(
            nr::FCHMODAT2,
            &[f as u64, e, 0o640, u64::from(AT_EMPTY_PATH)]
        ),
        Ok(0)
    );
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| s.mode & 0o777),
        Some(0o640)
    );
    let r = c
        .open(b"/ro/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FCHMOD, &[r as u64, 0o640]), Err(Errno::EROFS));
    assert_eq!(c.call(nr::FCHOWN, &[r as u64, 1, 1]), Err(Errno::EROFS));
    let g = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FCHOWN, &[g as u64, 9, 9]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| (s.uid, s.gid)),
        Some((9, 9))
    );
}

#[test]
fn time_changes() {
    let mut c = world();
    let omit = UTIME_OMIT.to_ne_bytes();
    let mut both = [0u8; 32];
    both[8..16].copy_from_slice(&omit);
    both[24..32].copy_from_slice(&omit);
    let t = c.bytes(&both);
    c.fs().clear_log();
    // Both omitted: 0 with no lookup.
    assert_eq!(
        c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, 0, t, 0x7777]),
        Ok(0)
    );
    assert!(c.fs().log().is_empty());
    let mut bad = [0u8; 32];
    bad[8..16].copy_from_slice(&1_000_000_000i64.to_ne_bytes());
    let b = c.bytes(&bad);
    let p = c.str(b"/etc/passwd");
    assert_eq!(
        c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, p, b, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
    assert_eq!(
        c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, p, 0, 0x2]),
        Err(Errno::EINVAL)
    );
    let f = c
        .open(b"/etc/passwd", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::UTIMENSAT, &[f as u64, 0, 0, 0x100]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::UTIMENSAT, &[f as u64, 0, 0, 0]),
        Err(Errno::EBADF)
    );
    let e = c.str(b"");
    assert_eq!(
        c.call(nr::UTIMENSAT, &[f as u64, e, 0, u64::from(AT_EMPTY_PATH)]),
        Ok(0)
    );
    let mut good = [0u8; 32];
    good[0..8].copy_from_slice(&100i64.to_ne_bytes());
    good[16..24].copy_from_slice(&200i64.to_ne_bytes());
    let g = c.bytes(&good);
    assert_eq!(c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, p, g, 0]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| s.mtime.0),
        Some(200)
    );
    let ro = c.str(b"/ro/f");
    assert_eq!(
        c.call(nr::UTIMENSAT, &[AT_FDCWD as u64, ro, 0, 0]),
        Err(Errno::EROFS)
    );
    // utimes: microseconds outside 0 to 999,999.
    let mut tv = [0u8; 32];
    tv[8..16].copy_from_slice(&1_000_000i64.to_ne_bytes());
    let tvp = c.bytes(&tv);
    assert_eq!(c.call(nr::UTIMES, &[p, tvp]), Err(Errno::EINVAL));
    let mut ub = [0u8; 16];
    ub[8..16].copy_from_slice(&300i64.to_ne_bytes());
    let u = c.bytes(&ub);
    assert_eq!(c.call(nr::UTIME, &[p, u]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"etc/passwd").map(|s| s.mtime.0),
        Some(300)
    );
}

#[test]
fn truncate_rules() {
    let mut c = world();
    assert_eq!(c.call(nr::TRUNCATE, &[0, u64::MAX]), Err(Errno::EINVAL));
    assert_eq!(c.path_call(nr::TRUNCATE, b"/etc", &[0]), Err(Errno::EISDIR));
    assert_eq!(c.path_call(nr::TRUNCATE, b"/ro/f", &[0]), Err(Errno::EROFS));
    assert_eq!(c.path_call(nr::TRUNCATE, b"/etc/passwd", &[2]), Ok(0));
    assert_eq!(c.fs().read(c.dev, b"etc/passwd"), Some(b"ro".to_vec()));
    // Nothing opened the file for writing.
    assert!(
        !c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Open(_, _, f, _) if f & 3 != 0))
    );
    let mut limits = Rlimits::default();
    let _ = limits.set(RLIMIT_FSIZE, 10, 10);
    c.ctx.process.publish_limits(&limits);
    assert_eq!(
        c.path_call(nr::TRUNCATE, b"/etc/passwd", &[11]),
        Err(Errno::EFBIG)
    );
    c.become_user(1000, 1000);
    assert_eq!(
        c.path_call(nr::TRUNCATE, b"/etc/passwd", &[11]),
        Err(Errno::EACCES)
    );
    assert_eq!(
        c.path_call(nr::TRUNCATE, b"/etc/passwd", &[1]),
        Err(Errno::EACCES)
    );
}

#[test]
fn a_stat_answer_lands_at_the_threads_return() {
    use crate::testhost::SpaceLog;
    let mut c = world();
    let buf = c.alloc(256);
    let path = c.str(b"/etc/l");
    c.space_defers(true);
    let wrote_now = |c: &Caller| {
        c.space_log()
            .iter()
            .any(|e| matches!(e, SpaceLog::Write(at, _) if *at == buf))
    };
    assert_eq!(c.call(nr::STAT, &[path, buf]), Ok(0));
    assert!(c.space_log().contains(&SpaceLog::Deferred(buf, 144)));
    let at = AT_FDCWD as u64;
    assert_eq!(c.call(nr::STATX, &[at, path, 0, 0x7ff, buf]), Ok(0));
    assert!(c.space_log().contains(&SpaceLog::Deferred(buf, 256)));
    assert_eq!(c.call(nr::READLINK, &[path, buf, 64]), Ok(6));
    assert!(c.space_log().contains(&SpaceLog::Deferred(buf, 6)));
    assert!(!wrote_now(&c));
    // The answers are there when the thread next runs.
    assert_eq!(c.read(buf, 6), b"passwd");
}

#[test]
fn a_statfs_of_a_path_opens_it_once_and_follows_a_last_link() {
    let mut c = world();
    let buf = c.alloc(120);
    c.fs().clear_log();
    assert_eq!(c.path_call(nr::STATFS, b"/etc/l", &[buf]), Ok(0));
    // No stat beside the open: the link is read and its file opened once, by path.
    let log = c.fs().log();
    assert!(!log.iter().any(|e| matches!(e, FsLog::Stat(..))), "{log:?}");
    let opens: Vec<&[u8]> = log
        .iter()
        .filter_map(|e| match e {
            FsLog::Open(_, path, flags, _) if flags & O_PATH != 0 => Some(path.as_slice()),
            _ => None,
        })
        .collect();
    assert_eq!(opens.iter().filter(|p| **p == b"etc/passwd").count(), 1);
    assert!(log.contains(&FsLog::Readlink(
        match log[0] {
            FsLog::Open(dir, ..) => dir,
            _ => panic!("{log:?}"),
        },
        b"etc/l".to_vec()
    )));
    assert!(matches!(log.last(), Some(FsLog::Statfs(_))), "{log:?}");
    let b = c.read(buf, 120);
    assert_eq!(
        i64::from_ne_bytes(b[0..8].try_into().unwrap_or_default()),
        0xEF53
    );
    // A path with no link: one open of any kind and no stat.
    c.fs().clear_log();
    assert_eq!(c.path_call(nr::STATFS, b"/etc/passwd", &[buf]), Ok(0));
    let log = c.fs().log();
    assert_eq!(
        log.iter().filter(|e| matches!(e, FsLog::Open(..))).count(),
        1,
        "{log:?}"
    );
    assert!(!log.iter().any(|e| matches!(e, FsLog::Stat(..))), "{log:?}");
    // A last link into a read-only, nosuid mount shows that mount's flags.
    assert_eq!(c.path_call(nr::STATFS, b"/w/l", &[buf]), Ok(0));
    let b = c.read(buf, 120);
    assert_eq!(
        i64::from_ne_bytes(b[80..88].try_into().unwrap_or_default()),
        0x20 | 1 | 2
    );
    assert_eq!(
        c.path_call(nr::STATFS, b"/etc/none", &[buf]),
        Err(Errno::ENOENT)
    );
}

#[test]
fn statfs_shows_the_view_mounts_flags() {
    let mut c = world();
    let buf = c.alloc(120);
    assert_eq!(c.path_call(nr::STATFS, b"/ro/f", &[buf]), Ok(0));
    let b = c.read(buf, 120);
    let flags = i64::from_ne_bytes(b[80..88].try_into().unwrap_or_default());
    assert_eq!(flags, 0x20 | 1 | 2);
    let fs_type = i64::from_ne_bytes(b[0..8].try_into().unwrap_or_default());
    assert_eq!(fs_type, 0xEF53);
    assert_eq!(c.path_call(nr::STATFS, b"/proc", &[buf]), Ok(0));
    let b = c.read(buf, 120);
    assert_eq!(
        i64::from_ne_bytes(b[0..8].try_into().unwrap_or_default()),
        0x9fa0
    );
    let f = c
        .open(b"/nx/sh", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FSTATFS, &[f as u64, buf]), Ok(0));
    let b = c.read(buf, 120);
    assert_eq!(
        i64::from_ne_bytes(b[80..88].try_into().unwrap_or_default()),
        0x20 | 8
    );
}

#[test]
fn directory_reads() {
    let mut c = world();
    let d = c
        .open(b"/etc", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<Vec<u8>> = c
        .dents(d)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(
        names,
        [
            b".".to_vec(),
            b"..".to_vec(),
            b"l".to_vec(),
            b"passwd".to_vec()
        ]
    );
    let buf = c.alloc(4096);
    // At the end a count above `INT_MAX` takes nothing, as Linux's signed count: 0.
    assert_eq!(c.call(nr::GETDENTS64, &[d as u64, buf, 1 << 31]), Ok(0));
    let f = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::GETDENTS64, &[f as u64, buf, 4096]),
        Err(Errno::ENOTDIR)
    );
    let p = c.open(b"/etc", O_PATH, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::GETDENTS64, &[p as u64, buf, 4096]),
        Err(Errno::EBADF)
    );
    // The old form: the name one byte sooner, the type in the last byte.
    let d = c
        .open(b"/etc", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let n = c
        .call(nr::GETDENTS, &[d as u64, buf, 4096])
        .unwrap_or_else(|e| panic!("{e}")) as usize;
    let b = c.read(buf, n);
    let reclen = usize::from(u16::from_ne_bytes([b[16], b[17]]));
    assert_eq!(b[18], b'.');
    assert_eq!(b[19], 0);
    assert_eq!(b[reclen - 1], 4);
    let _ = S_IFLNK;
}

#[test]
fn a_directory_read_of_a_count_above_int_max_or_of_0_takes_no_entry() {
    let mut c = world();
    let buf = c.alloc(4096);
    // As Linux answers both: `EINVAL` while an entry is left, 0 at the end; on a real directory
    // and on one of the sentry, by either form.
    for dir in [&b"/etc"[..], b"/proc/self"] {
        for nr in [nr::GETDENTS64, nr::GETDENTS] {
            for count in [1u64 << 31, u64::from(u32::MAX), 0] {
                let what = format!("{} {nr} {count:#x}", String::from_utf8_lossy(dir));
                let d = c
                    .open(dir, O_RDONLY | O_DIRECTORY, 0)
                    .unwrap_or_else(|e| panic!("{what}: {e}"));
                assert_eq!(
                    c.call(nr, &[d as u64, buf, count]),
                    Err(Errno::EINVAL),
                    "{what}"
                );
                while c.call(nr, &[d as u64, buf, 4096]).unwrap_or(0) > 0 {}
                assert_eq!(c.call(nr, &[d as u64, buf, count]), Ok(0), "{what}");
                assert_eq!(c.call(nr::CLOSE, &[d as u64]), Ok(0));
            }
        }
    }
}

#[test]
fn a_directory_read_into_a_partly_writable_buffer_gives_the_records_that_fit() {
    let mut c = world();
    let d = c.open(b"/proc", O_RDONLY | O_DIRECTORY, 0).unwrap();
    let buf = c.alloc(4096);
    // Bytes from 40 on fault: only the first record, `.`, fits.
    c.space_fault_at(buf + 40);
    let n = c.call(nr::GETDENTS64, &[d as u64, buf, 4096]).unwrap();
    assert_eq!(n, 24);
    // The next read starts at the record that did not fit.
    c.space_fault_clear();
    let n = c.call(nr::GETDENTS64, &[d as u64, buf, 4096]).unwrap() as usize;
    let b = c.read(buf, n);
    assert_eq!(&b[19..21], b"..");
}

#[test]
fn the_directories_of_a_process_and_a_thread_are_immutable() {
    assert!(immutable_proc_dir(b"12"));
    assert!(immutable_proc_dir(b"/12/"));
    assert!(immutable_proc_dir(b"12/task/13"));
    assert!(immutable_proc_dir(b"self/task/13"));
    assert!(immutable_proc_dir(b"thread-self"));
    assert!(!immutable_proc_dir(b"thread-self/task"));
    assert!(!immutable_proc_dir(b"12/task"));
    assert!(!immutable_proc_dir(b"12/fd"));
    assert!(!immutable_proc_dir(b"sys"));
    assert!(!immutable_proc_dir(b""));
}

#[test]
fn a_call_through_a_descriptors_link_follows_it_or_acts_on_the_link() {
    let mut c = world();
    let f = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let link = format!("/proc/self/fd/{f}");
    let link = link.as_bytes();
    assert_eq!(c.path_call(nr::TRUNCATE, link, &[2]), Ok(0));
    assert_eq!(c.fs().stat(c.dev, b"etc/passwd").map(|s| s.size), Some(2));
    let ro = c
        .open(b"/ro/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let ro_link = format!("/proc/self/fd/{ro}");
    assert_eq!(
        c.path_call(nr::TRUNCATE, ro_link.as_bytes(), &[0]),
        Err(Errno::EROFS)
    );
    // A change that follows no link acts on the link, which keeps no owner of the file's.
    let owner = |c: &Caller| c.fs().stat(c.dev, b"etc/passwd").map(|s| (s.uid, s.gid));
    let before = owner(&c);
    assert_eq!(c.path_call(nr::LCHOWN, link, &[5, 6]), Ok(0));
    assert_eq!(owner(&c), before);
    assert_eq!(c.path_call(nr::CHOWN, link, &[5, 6]), Ok(0));
    assert_eq!(owner(&c), Some((5, 6)));
    // A link of the link into a read-only bind: the new name's `EROFS` comes first.
    let (old, new) = (c.str(link), c.str(b"/ro/new"));
    assert_eq!(
        c.call(nr::LINKAT, &[AT_FDCWD as u64, old, AT_FDCWD as u64, new, 0]),
        Err(Errno::EROFS)
    );
}

#[test]
fn the_right_of_a_program_through_its_descriptor_is_the_programs() {
    let mut c = world();
    let sh = c
        .open(b"/bin/sh", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let link = format!("/proc/self/fd/{sh}");
    let s = c.stat(link.as_bytes()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.mode & 0o777, 0o755);
    for mode in [X_OK, R_OK] {
        assert_eq!(
            c.path_call(nr::ACCESS, link.as_bytes(), &[u64::from(mode)]),
            Ok(0)
        );
    }
    let d = c
        .open(b"/bin", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let below = format!("/proc/self/fd/{d}/sh");
    let s = c.stat(below.as_bytes()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.mode & 0o777, 0o755);
    assert!(c.stat(format!("/proc/self/fd/{d}/..").as_bytes()).is_ok());
    for flags in [O_RDONLY, crate::fs::types::O_RDWR] {
        assert!(c.open(below.as_bytes(), flags, 0).is_ok());
    }
    assert_eq!(c.path_call(nr::CHDIR, b"/bin", &[]), Ok(0));
    for flags in [O_RDONLY, crate::fs::types::O_RDWR] {
        assert!(c.open(b"/proc/self/cwd/sh", flags, 0).is_ok());
    }
}
