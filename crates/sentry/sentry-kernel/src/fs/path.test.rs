use super::*;
use crate::fs::types::{
    AT_SYMLINK_NOFOLLOW, O_CREAT, O_DIRECTORY, O_NOFOLLOW, O_PATH, O_RDONLY, RESOLVE_CACHED,
};
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog};

/// The scratch tree: `/` on one filesystem, `/mnt` on another.
fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root:x:0:0", 0o644);
        fs.dir(dev, b"usr", 0o755);
        fs.dir(dev, b"usr/lib", 0o755);
        fs.file(dev, b"usr/lib/libc.so", b"ELF", 0o755);
        fs.dir(dev, b"usr/bin", 0o755);
        fs.file(dev, b"usr/bin/sh", b"ELF", 0o755);
        fs.link(dev, b"lib", b"usr/lib");
        fs.link(dev, b"bin", b"/usr/bin");
        fs.dir(dev, b"a", 0o755);
        fs.dir(dev, b"a/b", 0o755);
        fs.dir(dev, b"a/b/c", 0o755);
        fs.link(dev, b"a/l", b"../usr");
        fs.link(dev, b"a/m", b"../mnt/f");
        fs.link(dev, b"a/abs", b"/etc");
        fs.link(dev, b"loop1", b"loop2");
        fs.link(dev, b"loop2", b"loop1");
        fs.dir(dev, b"secret", 0o700);
        fs.file(dev, b"secret/x", b"", 0o644);
        fs.dir(dev, b"mnt", 0o755);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let other = fs.mkfs();
        fs.file(other, b"f", b"other", 0o644);
        fs.dir(other, b"sub", 0o755);
        fs.file(other, b"sub/g", b"", 0o644);
        let m = fs.mount(other, b"", false, false);
        fs.bind(b"/mnt", m, 0);
    })
}

fn dev_of(c: &Caller, path: &[u8]) -> u64 {
    c.fs().stat(c.dev, path).map_or(0, |s| s.dev)
}

/// Every guest lookup the walk made refused links.
fn no_lookup_follows(c: &Caller) {
    for e in c.fs().log() {
        match e {
            FsLog::Open(_, ref p, _, r) | FsLog::Stat(_, ref p, r, _) if !p.is_empty() => {
                assert!(
                    r & RESOLVE_NO_SYMLINKS != 0,
                    "a lookup that may follow a link: {e:?}"
                );
            }
            _ => {}
        }
    }
}

#[test]
fn a_link_on_the_way_resolves_in_the_sentry() {
    let mut c = world();
    let s = c.stat(b"/lib/libc.so").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.size, 3);
    let s = c.stat(b"/bin/sh").unwrap_or_else(|e| panic!("{e}"));
    assert!(s.is_reg());
    // The link itself, with no follow.
    assert!(c.lstat(b"/lib").unwrap_or_else(|e| panic!("{e}")).is_link());
    assert!(c.stat(b"/lib").unwrap_or_else(|e| panic!("{e}")).is_dir());
    no_lookup_follows(&c);
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Readlink(..)))
    );
}

#[test]
fn dot_dot_checks_the_name_before_it() {
    let mut c = world();
    assert!(c.stat(b"/a/b/../b/c").is_ok());
    assert_eq!(c.stat(b"/etc/passwd/..").map(|_| ()), Err(Errno::ENOTDIR));
    assert_eq!(c.stat(b"/nothing/..").map(|_| ()), Err(Errno::ENOENT));
    assert_eq!(c.stat(b"/etc/passwd/.").map(|_| ()), Err(Errno::ENOTDIR));
    // `..` at the root stays at the root.
    assert!(c.stat(b"/../../etc/passwd").is_ok());
    // `..` after a link pops the link's target.
    assert!(c.stat(b"/a/l/../etc/passwd").is_ok());
    no_lookup_follows(&c);
}

#[test]
fn a_dot_dot_after_a_directory_the_caller_may_not_search_answers_eacces() {
    let mut c = world();
    c.become_user(1000, 1000);
    assert_eq!(
        c.stat(b"/secret/../etc/passwd").map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(c.stat(b"/secret/x").map(|_| ()), Err(Errno::EACCES));
    assert!(c.stat(b"/a/b/../../etc/passwd").is_ok());
}

#[test]
fn links_past_forty_answer_eloop() {
    let mut c = world();
    assert_eq!(c.stat(b"/loop1").map(|_| ()), Err(Errno::ELOOP));
    assert!(c.lstat(b"/loop1").is_ok());
}

#[test]
fn mount_crossings_take_the_mounted_file() {
    let mut c = world();
    let f = c.stat(b"/mnt/f").unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(f.dev, dev_of(&c, b"etc/passwd"));
    assert_eq!(f.size, 5);
    assert_eq!(c.stat(b"/mnt/sub/../f").map(|s| s.ino), Ok(f.ino));
    // `..` from the mount's root leaves it by path in the view.
    assert!(c.stat(b"/mnt/../etc/passwd").is_ok());
    // A relative link across a view mount point reaches the mounted file.
    assert_eq!(c.stat(b"/a/m").map(|s| s.ino), Ok(f.ino));
    // The covered directory's own name shows the mount's root.
    assert_eq!(
        c.stat(b"/mnt").map(|s| s.ino),
        Ok(c.fs().stat(f.dev & 0xff, b"").map_or(0, |s| s.ino))
    );
}

#[test]
fn a_relative_path_uses_the_directory_as_anchor() {
    let mut c = world();
    let p = c.str(b"/a/b");
    let dir = c
        .call(
            nr::OPENAT,
            &[AT_FDCWD as u64, p, u64::from(O_PATH | O_DIRECTORY), 0],
        )
        .unwrap_or_else(|e| panic!("{e}")) as i32;
    let raw = crate::fs::fd::file(&mut c.ctx, dir)
        .unwrap_or_else(|e| panic!("{e}"))
        .raw()
        .unwrap_or_else(|| panic!("real"));
    c.fs().clear_log();
    assert!(c.stat_at(dir, b"c", 0).is_ok());
    // The lookup started at the directory's own descriptor.
    assert!(
        c.fs()
            .log()
            .contains(&FsLog::Stat(raw, b"c".to_vec(), PROBE_SCOPE, true))
    );
    // A path that leaves the directory resolves by path in the view.
    assert!(c.stat_at(dir, b"../../etc/passwd", 0).is_ok());
    assert_eq!(c.stat_at(dir, b"x", 0).map(|_| ()), Err(Errno::ENOENT));
    // A descriptor that is no directory answers `ENOTDIR`.
    let file = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.stat_at(file, b"x", 0).map(|_| ()), Err(Errno::ENOTDIR));
    assert_eq!(c.stat_at(77, b"x", 0).map(|_| ()), Err(Errno::EBADF));
    assert!(c.stat_at(77, b"/etc/passwd", 0).is_ok());
    let _ = AT_SYMLINK_NOFOLLOW;
}

fn openat2(c: &mut Caller, dirfd: i32, path: &[u8], flags: u64, resolve: u64) -> SysResult<i32> {
    let p = c.str(path);
    let mut how = [0u8; 24];
    how[..8].copy_from_slice(&flags.to_ne_bytes());
    how[16..].copy_from_slice(&resolve.to_ne_bytes());
    let h = c.bytes(&how);
    c.call(nr::OPENAT2, &[i64::from(dirfd) as u64, p, h, 24])
        .map(|fd| fd as i32)
}

#[test]
fn openat2_checks_the_struct_before_the_path() {
    let mut c = world();
    let p = c.str(b"/etc/passwd");
    let how = c.bytes(&[0u8; 40]);
    assert_eq!(
        c.call(nr::OPENAT2, &[AT_FDCWD as u64, p, how, 23]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        c.call(nr::OPENAT2, &[AT_FDCWD as u64, p, how, 4097]),
        Err(Errno::E2BIG)
    );
    let mut big = [0u8; 40];
    big[30] = 1;
    let how = c.bytes(&big);
    assert_eq!(
        c.call(nr::OPENAT2, &[AT_FDCWD as u64, p, how, 40]),
        Err(Errno::E2BIG)
    );
    let cases: [(u64, u64, u64, Errno); 6] = [
        (1 << 40, 0, 0, Errno::EINVAL),
        (0, 0, 0x40, Errno::EINVAL),
        (0, 0, RESOLVE_BENEATH | RESOLVE_IN_ROOT, Errno::EINVAL),
        (0, 0o644, 0, Errno::EINVAL),
        (u64::from(O_PATH | O_CREAT), 0, 0, Errno::EINVAL),
        (u64::from(O_CREAT), 0, RESOLVE_CACHED, Errno::EAGAIN),
    ];
    for (flags, mode, resolve, want) in cases {
        let mut how = [0u8; 24];
        how[..8].copy_from_slice(&flags.to_ne_bytes());
        how[8..16].copy_from_slice(&mode.to_ne_bytes());
        how[16..].copy_from_slice(&resolve.to_ne_bytes());
        let h = c.bytes(&how);
        assert_eq!(
            c.call(nr::OPENAT2, &[AT_FDCWD as u64, 0, h, 24]),
            Err(want),
            "flags {flags:o} mode {mode:o} resolve {resolve:x}"
        );
    }
    assert!(openat2(&mut c, AT_FDCWD, b"/etc/passwd", 0, RESOLVE_CACHED).is_ok());
}

#[test]
fn resolve_beneath_and_in_root() {
    let mut c = world();
    let a = c
        .open(b"/a", O_PATH | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let b = RESOLVE_BENEATH;
    assert!(openat2(&mut c, a, b"b/c", u64::from(O_PATH), b).is_ok());
    assert_eq!(openat2(&mut c, a, b"/etc/passwd", 0, b), Err(Errno::EXDEV));
    assert_eq!(
        openat2(&mut c, a, b"../etc/passwd", 0, b),
        Err(Errno::EXDEV)
    );
    assert!(openat2(&mut c, a, b"b/../b/c", u64::from(O_PATH), b).is_ok());
    assert_eq!(openat2(&mut c, a, b"abs/passwd", 0, b), Err(Errno::EXDEV));
    assert_eq!(openat2(&mut c, a, b"l/bin/sh", 0, b), Err(Errno::EXDEV));
    // In root: an absolute path and an absolute link restart at the directory.
    let r = RESOLVE_IN_ROOT;
    assert_eq!(openat2(&mut c, a, b"/etc/passwd", 0, r), Err(Errno::ENOENT));
    assert!(openat2(&mut c, a, b"/b/c", u64::from(O_PATH), r).is_ok());
    assert!(openat2(&mut c, a, b"../../b", u64::from(O_PATH), r).is_ok());
    assert_eq!(openat2(&mut c, a, b"abs/passwd", 0, r), Err(Errno::ENOENT));
}

#[test]
fn resolve_no_xdev_and_no_symlinks() {
    let mut c = world();
    let x = RESOLVE_NO_XDEV;
    assert_eq!(
        openat2(&mut c, AT_FDCWD, b"/mnt/f", 0, x),
        Err(Errno::EXDEV)
    );
    assert!(openat2(&mut c, AT_FDCWD, b"/etc/passwd", 0, x).is_ok());
    let m = c
        .open(b"/mnt", O_PATH | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(openat2(&mut c, m, b"sub/g", 0, x).is_ok());
    assert_eq!(
        openat2(&mut c, m, b"../etc/passwd", 0, x),
        Err(Errno::EXDEV)
    );
    let s = RESOLVE_NO_SYMLINKS;
    assert_eq!(
        openat2(&mut c, AT_FDCWD, b"/lib/libc.so", 0, s),
        Err(Errno::ELOOP)
    );
    assert_eq!(openat2(&mut c, AT_FDCWD, b"/lib", 0, s), Err(Errno::ELOOP));
    assert!(openat2(&mut c, AT_FDCWD, b"/lib", u64::from(O_PATH | O_NOFOLLOW), s).is_ok());
    assert_eq!(
        openat2(&mut c, AT_FDCWD, b"/lib", u64::from(O_NOFOLLOW), 0),
        Err(Errno::ELOOP)
    );
}

#[test]
fn a_scoped_dot_dot_after_a_move_answers_eagain() {
    let mut c = world();
    let state = fs_state(&mut c.ctx);
    let scope = Scope {
        resolve: RESOLVE_BENEATH,
        moves: c.ctx.kernel.fs.moves(),
        mounts: 0,
    };
    assert!(walk_scoped(&c.ctx, &state.view, b"/a", b"/a", b"b/../b", true, scope).is_ok());
    c.ctx.kernel.fs.moved(7);
    assert_eq!(
        walk_scoped(&c.ctx, &state.view, b"/a", b"/a", b"b/../b", true, scope),
        Err(Errno::EAGAIN)
    );
    // An unscoped walk takes no count.
    assert!(walk(&c.ctx, &state.view, b"/", b"/a", b"b/../b", true).is_ok());
}

#[test]
fn reading_a_path() {
    let mut c = world();
    let long = vec![b'a'; 4095];
    let p = c.str(&long);
    assert_eq!(read_path(&c.ctx, p).map(|v| v.len()), Ok(4095));
    let longer = vec![b'a'; 4096];
    let p = c.str(&longer);
    assert_eq!(read_path(&c.ctx, p), Err(Errno::ENAMETOOLONG));
    assert_eq!(read_path(&c.ctx, 0), Err(Errno::EFAULT));
    let e = c.str(b"");
    assert_eq!(read_nonempty(&c.ctx, e), Err(Errno::ENOENT));
    // A string across a page boundary.
    let at = 0x20_0000 - 3;
    c.world.space_of(&c.ctx).poke(at, b"/etc\0");
    assert_eq!(read_path(&c.ctx, at), Ok(b"/etc".to_vec()));
}

#[test]
fn lexical_forms() {
    assert_eq!(lexical(b"/a", b"b//./c"), b"/a/b/c");
    assert_eq!(lexical(b"/", b"b"), b"/b");
    assert_eq!(lexical(b"/a", b"/x/./y/"), b"/x/y");
    assert_eq!(lexical(b"/a", b"."), b"/a");
    assert_eq!(lexical(b"/", b"/"), b"/");
    assert!(is_normal(b"/a/b"));
    assert!(is_normal(b"/"));
    assert!(!is_normal(b"/a//b"));
    assert!(!is_normal(b"/a/./b"));
    assert!(!is_normal(b"/a/"));
    assert!(!is_normal(b"a"));
    assert!(has_dotdot(b"a/../b"));
    assert!(!has_dotdot(b"a/..b"));
    assert_eq!(split(b"/a/b/"), (&b"/a"[..], &b"b"[..], true));
    assert_eq!(split(b"/a"), (&b"/"[..], &b"a"[..], false));
    assert_eq!(split(b"a"), (&b"."[..], &b"a"[..], false));
    assert_eq!(split(b"/"), (&b"/"[..], &b""[..], false));
    assert_eq!(split(b".."), (&b"."[..], &b".."[..], false));
    assert_eq!(parent_path(b"/a/b"), b"/a");
    assert_eq!(parent_path(b"/a"), b"/");
    assert_eq!(parent_path(b"/"), b"/");
    assert!(trailing_slash(b"a/"));
    assert!(!trailing_slash(b"/"));
}

#[test]
fn a_top_link_is_noted_by_the_walk_and_read_once_after() {
    let mut c = world();
    // The first path through `/lib` meets the link and walks; the walk notes it.
    assert!(c.stat(b"/lib/libc.so").is_ok());
    let state = crate::fs::fs_state(&mut c.ctx);
    assert_eq!(state.view.top().find(b"/lib/libc.so"), Some(3));
    drop(state);
    // Now one read of the link and one stat of the spliced path.
    c.fs().clear_log();
    assert!(c.stat(b"/lib/libc.so").is_ok());
    let log = c.fs().lookups();
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(matches!(&log[0], FsLog::Readlink(_, n) if n == b"lib"));
    assert!(matches!(&log[1], FsLog::Stat(_, p, ..) if p == b"usr/lib/libc.so"));
    // An absolute target splices too.
    assert!(c.stat(b"/bin/sh").is_ok());
    c.fs().clear_log();
    assert!(c.stat(b"/bin/sh").is_ok());
    assert_eq!(c.fs().lookups().len(), 2);
    // A hint needs a name after the link.
    let state = crate::fs::fs_state(&mut c.ctx);
    assert_eq!(state.view.top().find(b"/lib"), None);
    assert_eq!(state.view.top().find(b"/lib/"), None);
}

#[test]
fn a_top_link_that_is_no_link_is_forgotten() {
    let mut c = world();
    let state = crate::fs::fs_state(&mut c.ctx);
    state.view.top().note(b"etc");
    assert_eq!(state.view.top().find(b"/etc/passwd"), Some(3));
    assert!(c.stat(b"/etc/passwd").is_ok());
    assert_eq!(state.view.top().find(b"/etc/passwd"), None);
    // Four words: a fifth name takes the word its value picks.
    for n in [&b"a"[..], b"b", b"c", b"d", b"e"] {
        state.view.top().note(n);
    }
    let held = [&b"/a/x"[..], b"/b/x", b"/c/x", b"/d/x", b"/e/x"]
        .iter()
        .filter(|p| state.view.top().find(p).is_some())
        .count();
    assert_eq!(held, 4);
    // Names past 8 bytes are never hints.
    state.view.top().note(b"ninebytes");
    assert_eq!(state.view.top().find(b"/ninebytes/x"), None);
}
