//! The hooks of the files subsystem and the coreutils scenarios, each a call sequence as the tool
//! makes it, judged against the tree the test host holds.

use std::sync::Arc;

use super::*;
use crate::fs::types::{
    AT_FDCWD, AT_NO_AUTOMOUNT, AT_REMOVEDIR, AT_SYMLINK_NOFOLLOW, O_CLOEXEC, O_CREAT, O_DIRECTORY,
    O_EXCL, O_NOFOLLOW, O_NONBLOCK, O_RDONLY, O_WRONLY, RENAME_NOREPLACE, S_IFDIR, S_IFLNK,
    S_IFREG,
};
use crate::platform::HostFd;
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog, parse_stat};
use crate::testhost::{HostLog, TestHost, World};

fn tree() -> Caller {
    Caller::new(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root:x:0:0", 0o644);
        fs.dir(dev, b"usr", 0o755);
        fs.dir(dev, b"usr/bin", 0o755);
        fs.link(dev, b"bin", b"usr/bin");
        fs.dir(dev, b"dev", 0o755);
        fs.dir(dev, b"proc", 0o755);
        fs.dir(dev, b"sys", 0o755);
        fs.dir(dev, b"tmp", 0o1777);
        fs.dir(dev, b"scratch", 0o755);
        fs.dir(dev, b"scratch/a", 0o755);
        fs.file(dev, b"scratch/a/x", b"x", 0o644);
        fs.dir(dev, b"scratch/a/y", 0o755);
        fs.file(dev, b"scratch/a/y/z", b"zz", 0o600);
        fs.link(dev, b"scratch/l", b"a");
        fs.file(dev, b"scratch/f", b"f", 0o644);
    })
}

fn names_of(c: &mut Caller, fd: i32) -> Vec<(Vec<u8>, u8)> {
    let mut v = c.dents(fd).unwrap_or_else(|e| panic!("{e}"));
    v.sort();
    v
}

fn statx(c: &mut Caller, dirfd: i32, path: &[u8], flags: u32) -> SysResult<(Stat, Vec<u8>)> {
    let p = c.str(path);
    let buf = c.alloc(256);
    c.call(
        nr::STATX,
        &[i64::from(dirfd) as u64, p, u64::from(flags), 0x1fff, buf],
    )?;
    let b = c.read(buf, 256);
    let w = |at: usize| u64::from_ne_bytes(b[at..at + 8].try_into().unwrap_or_default());
    let h = |at: usize| u32::from_ne_bytes(b[at..at + 4].try_into().unwrap_or_default());
    let s = Stat {
        nlink: u64::from(h(16)),
        uid: h(20),
        gid: h(24),
        mode: u32::from(u16::from_ne_bytes([b[28], b[29]])),
        ino: w(32),
        size: w(40) as i64,
        dev: types::make_dev(h(136), h(140)),
        ..Stat::default()
    };
    Ok((s, b))
}

#[test]
fn ls_la_of_the_root() {
    let mut c = tree();
    let fd = c
        .open(b"/", O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let b = c.alloc(144);
    assert_eq!(c.call(nr::FSTAT, &[fd as u64, b]), Ok(0));
    assert!(parse_stat(&c.read(b, 144)).is_dir());
    let entries = names_of(&mut c, fd);
    let names: Vec<&[u8]> = entries.iter().map(|(n, _)| n.as_slice()).collect();
    assert_eq!(
        names,
        [
            &b"."[..],
            b"..",
            b"bin",
            b"dev",
            b"etc",
            b"proc",
            b"scratch",
            b"sys",
            b"tmp",
            b"usr"
        ]
    );
    let mut lines = Vec::new();
    for (name, _) in &entries {
        let mut path = b"/".to_vec();
        if name != b"." {
            path.extend_from_slice(name);
        }
        let (s, _) = statx(
            &mut c,
            AT_FDCWD,
            &path,
            AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT,
        )
        .unwrap_or_else(|e| panic!("{}: {e}", String::from_utf8_lossy(&path)));
        let target = if s.mode & 0o170_000 == S_IFLNK {
            c.readlink(&path).unwrap_or_else(|e| panic!("{e}"))
        } else {
            Vec::new()
        };
        lines.push((name.clone(), s.mode & 0o170_000, s.mode & 0o7777, target));
    }
    let find = |n: &[u8]| {
        lines
            .iter()
            .find(|l| l.0 == n)
            .cloned()
            .unwrap_or_else(|| panic!("no line"))
    };
    assert_eq!(find(b"bin").3, b"usr/bin");
    assert_eq!(find(b"bin").1, S_IFLNK);
    assert_eq!(find(b"etc").1, S_IFDIR);
    // The trees show their roots, not the covered directories.
    assert_eq!(find(b"proc").2, 0o555);
    assert_eq!(find(b"dev").2, 0o555);
    assert_eq!(find(b"tmp").2, 0o1777);
    assert_eq!(c.call(nr::CLOSE, &[fd as u64]), Ok(0));
}

#[test]
fn cp_of_a_file() {
    let mut c = tree();
    assert_eq!(c.stat(b"/tmp/copy").map(|_| ()), Err(Errno::ENOENT));
    let src = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let b = c.alloc(144);
    assert_eq!(c.call(nr::FSTAT, &[src as u64, b]), Ok(0));
    let st = parse_stat(&c.read(b, 144));
    let dst = c
        .open(b"/tmp/copy", O_WRONLY | O_CREAT | O_EXCL, st.mode & 0o7777)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FSTAT, &[dst as u64, b]), Ok(0));
    assert!(parse_stat(&c.read(b, 144)).is_reg());
    assert_eq!(c.call(nr::CLOSE, &[dst as u64]), Ok(0));
    assert_eq!(c.call(nr::CLOSE, &[src as u64]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/copy").map(|s| s.mode),
        Some(S_IFREG | 0o644)
    );
    // A second cp meets the copy.
    assert_eq!(
        c.open(b"/tmp/copy", O_WRONLY | O_CREAT | O_EXCL, 0o644),
        Err(Errno::EEXIST)
    );
}

#[test]
fn mv_of_a_file_and_a_directory() {
    let mut c = tree();
    let (a, b) = (c.str(b"/scratch/f"), c.str(b"/tmp/f"));
    let at = AT_FDCWD as u64;
    assert_eq!(
        c.call(nr::RENAMEAT2, &[at, a, at, b, u64::from(RENAME_NOREPLACE)]),
        Ok(0)
    );
    assert_eq!(c.fs().read(c.dev, b"tmp/f"), Some(b"f".to_vec()));
    assert!(c.fs().stat(c.dev, b"scratch/f").is_none());
    assert_eq!(c.two_paths(nr::RENAME, b"/scratch/a", b"/tmp/a2"), Ok(0));
    assert_eq!(c.fs().read(c.dev, b"tmp/a2/y/z"), Some(b"zz".to_vec()));
    // A directory into itself.
    assert_eq!(
        c.two_paths(nr::RENAME, b"/tmp/a2", b"/tmp/a2/y/in"),
        Err(Errno::EINVAL)
    );
}

/// `rm -r`: a walk by directory descriptors, each name stat'ed with no follow and removed.
fn rm_r(c: &mut Caller, dirfd: i32, name: &[u8]) {
    let s = c
        .stat_at(dirfd, name, AT_SYMLINK_NOFOLLOW)
        .unwrap_or_else(|e| panic!("{e}"));
    if s.is_dir() {
        let p = c.str(name);
        let fd = c
            .call(
                nr::OPENAT,
                &[
                    i64::from(dirfd) as u64,
                    p,
                    u64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC),
                    0,
                ],
            )
            .unwrap_or_else(|e| panic!("{e}")) as i32;
        for (n, _) in names_of(c, fd) {
            if n != b"." && n != b".." {
                rm_r(c, fd, &n);
            }
        }
        assert_eq!(c.call(nr::CLOSE, &[fd as u64]), Ok(0));
        let p = c.str(name);
        assert_eq!(
            c.call(
                nr::UNLINKAT,
                &[i64::from(dirfd) as u64, p, u64::from(AT_REMOVEDIR)]
            ),
            Ok(0)
        );
    } else {
        let p = c.str(name);
        assert_eq!(
            c.call(nr::UNLINKAT, &[i64::from(dirfd) as u64, p, 0]),
            Ok(0)
        );
    }
}

#[test]
fn rm_r_of_a_tree() {
    let mut c = tree();
    rm_r(&mut c, AT_FDCWD, b"/scratch");
    assert!(c.fs().stat(c.dev, b"scratch").is_none());
    assert_eq!(c.stat(b"/scratch").map(|_| ()), Err(Errno::ENOENT));
    assert!(c.fs().stat(c.dev, b"usr/bin").is_some());
}

#[test]
fn mkdir_p() {
    let mut c = tree();
    for p in [&b"/tmp/p"[..], b"/tmp/p/q", b"/tmp/p/q/r"] {
        match c.path_call(nr::MKDIR, p, &[0o777]) {
            Ok(_) => {}
            Err(e) if e == Errno::EEXIST => {
                assert!(c.stat(p).unwrap_or_else(|e| panic!("{e}")).is_dir());
            }
            Err(e) => panic!("{e}"),
        }
    }
    // Again: every name exists.
    for p in [&b"/tmp/p"[..], b"/tmp/p/q", b"/tmp/p/q/r"] {
        assert_eq!(c.path_call(nr::MKDIR, p, &[0o777]), Err(Errno::EEXIST));
        assert!(c.stat(p).unwrap_or_else(|e| panic!("{e}")).is_dir());
    }
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/p/q/r").map(|s| s.mode & 0o777),
        Some(0o755)
    );
    // Through a link of a parent.
    assert_eq!(c.path_call(nr::MKDIR, b"/bin/new", &[0o777]), Ok(0));
    assert!(c.fs().stat(c.dev, b"usr/bin/new").is_some());
}

#[test]
fn stat_of_a_file() {
    let mut c = tree();
    let (s, raw) = statx(
        &mut c,
        AT_FDCWD,
        b"/etc/passwd",
        AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let want = c
        .fs()
        .stat(c.dev, b"etc/passwd")
        .unwrap_or_else(|| panic!("passwd"));
    assert_eq!(
        (s.size, s.mode, s.nlink, s.uid, s.ino, s.dev),
        (
            want.size, want.mode, want.nlink, want.uid, want.ino, want.dev
        )
    );
    // The mask: the basic stats and the mount ID, no birth time.
    assert_eq!(
        u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]),
        0x7ff | 0x1000
    );
    let (l, _) =
        statx(&mut c, AT_FDCWD, b"/bin", AT_SYMLINK_NOFOLLOW).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(l.mode & 0o170_000, S_IFLNK);
    let (d, _) = statx(&mut c, AT_FDCWD, b"/bin", 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(d.mode & 0o170_000, S_IFDIR);
}

/// `find`: directories opened relative to their parent's descriptor, each name stat'ed with no
/// follow, links not followed.
fn find(c: &mut Caller, dirfd: i32, name: &[u8], path: Vec<u8>, out: &mut Vec<Vec<u8>>) {
    out.push(path.clone());
    let s = c
        .stat_at(dirfd, name, AT_SYMLINK_NOFOLLOW)
        .unwrap_or_else(|e| panic!("{e}"));
    if !s.is_dir() {
        return;
    }
    let p = c.str(name);
    let fd = c
        .call(
            nr::OPENAT,
            &[
                i64::from(dirfd) as u64,
                p,
                u64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC),
                0,
            ],
        )
        .unwrap_or_else(|e| panic!("{e}")) as i32;
    for (n, _) in names_of(c, fd) {
        if n == b"." || n == b".." {
            continue;
        }
        let mut child = path.clone();
        child.push(b'/');
        child.extend_from_slice(&n);
        find(c, fd, &n, child, out);
    }
    assert_eq!(c.call(nr::CLOSE, &[fd as u64]), Ok(0));
}

#[test]
fn find_over_a_scratch_tree() {
    let mut c = tree();
    let mut out = Vec::new();
    find(
        &mut c,
        AT_FDCWD,
        b"/scratch",
        b"/scratch".to_vec(),
        &mut out,
    );
    out.sort();
    let want: Vec<&[u8]> = vec![
        b"/scratch",
        b"/scratch/a",
        b"/scratch/a/x",
        b"/scratch/a/y",
        b"/scratch/a/y/z",
        b"/scratch/f",
        b"/scratch/l",
    ];
    assert_eq!(out, want.iter().map(|p| p.to_vec()).collect::<Vec<_>>());
    // Every lookup relative to a directory started at that directory's descriptor.
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Stat(d, p, _, false) if *d >= 60_000 && p == b"z"))
    );
    // The link was not followed: opening it as a directory with O_NOFOLLOW answers ELOOP.
    let p = c.str(b"/scratch/l");
    assert_eq!(
        c.call(
            nr::OPENAT,
            &[
                AT_FDCWD as u64,
                p,
                u64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW),
                0
            ]
        ),
        Err(Errno::ELOOP)
    );
}

#[test]
fn the_room_halves_on_emfile_and_stops_at_64() {
    let host = TestHost::new();
    host.fs.script_room(255, Errno::EMFILE);
    assert_eq!(take_room(&host, 3), Ok(256));
    assert_eq!(
        host.fs.log(),
        [
            FsLog::DupMin(3, 1023),
            FsLog::DupMin(3, 511),
            FsLog::DupMin(3, 255)
        ]
    );
    assert!(host.log().contains(&HostLog::Close(255)));
    let low = TestHost::new();
    low.fs.script_room(10, Errno::EMFILE);
    assert_eq!(take_room(&low, 3), Ok(64));
    assert_eq!(low.fs.log().len(), 4);
    let bad = TestHost::new();
    bad.fs.script_room(10, Errno::EIO);
    assert_eq!(take_room(&bad, 3), Err(Errno::EIO));
    assert_eq!(take_room(&TestHost::new(), 3), Ok(1024));
}

#[test]
fn exec_and_the_threads_end_end_their_descriptors() {
    let mut c = tree();
    let a = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let b = c
        .open(b"/etc/passwd", O_RDONLY | O_CLOEXEC, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let raw_b = fd::file(&mut c.ctx, b)
        .unwrap_or_else(|e| panic!("{e}"))
        .raw()
        .unwrap_or(-1);
    exec_files(&mut c.ctx);
    assert_eq!(fd::table(&mut c.ctx).numbers(), [a]);
    assert!(c.host().log().contains(&HostLog::Close(raw_b)));
    let raw_a = fd::file(&mut c.ctx, a)
        .unwrap_or_else(|e| panic!("{e}"))
        .raw()
        .unwrap_or(-1);
    end_thread_files(&mut c.ctx);
    assert!(c.host().log().contains(&HostLog::Close(raw_a)));
    assert!(fd::table(&mut c.ctx).is_empty());
}

#[test]
fn a_spawn_attaches_its_descriptors_and_resolves_a_working_directory_through_a_link() {
    let host = TestHost::new();
    let dev = host.fs.mkfs();
    host.fs.dir(dev, b"usr", 0o755);
    host.fs.dir(dev, b"usr/lib", 0o755);
    host.fs.link(dev, b"lib", b"usr/lib");
    let root = host.fs.mount(dev, b"", false, false);
    host.fs.bind(b"/", root, 0);
    let world = World::with(host, crate::sys::CallTable::build());
    let h: Arc<dyn crate::platform::Host> =
        Arc::clone(&world.host) as Arc<dyn crate::platform::Host>;
    let pipe = HostFd::new(5000, Arc::clone(&h));
    let req = crate::spawn::SpawnRequest {
        argv: vec![b"/bin/true".to_vec()],
        cwd: b"/lib".to_vec(),
        attached: vec![
            Attached {
                target: 0,
                fd: pipe.clone(),
                status: O_RDONLY | O_NONBLOCK,
                kind: AttachedKind::Pipe,
            },
            Attached {
                target: 2,
                fd: pipe,
                status: O_WRONLY,
                kind: AttachedKind::Pipe,
            },
        ],
        ..crate::spawn::SpawnRequest::default()
    };
    let mut c = Caller::over(world, dev, &req);
    let t = fd::table(&mut c.ctx);
    assert_eq!(t.numbers(), [0, 2]);
    assert_eq!(
        t.get(0).map(|f| (f.kind, f.status())),
        Some((FileKind::Pipe, O_RDONLY))
    );
    assert_eq!(c.call(nr::DUP, &[0]), Ok(1));
    // The open of the working directory met a link: no descriptor until the walk.
    assert!(c.ctx.thread.fs.context.get().state().cwd_fd.is_none());
    assert_eq!(resolve_cwd(&mut c.ctx), Ok(()));
    let state = c.ctx.thread.fs.context.get().state();
    assert_eq!(&*state.cwd, b"/usr/lib");
    assert!(state.cwd_fd.is_some());
    // A target named twice is refused.
    let dup = vec![
        Attached {
            target: 3,
            fd: HostFd::new(5002, Arc::clone(&h)),
            status: 0,
            kind: AttachedKind::File,
        };
        2
    ];
    assert_eq!(FdTable::from_attached(dup).map(|_| ()), Err(Errno::EINVAL));
}

#[test]
fn the_kernels_table_names_every_file_call_once() {
    let t = crate::sys::CallTable::build();
    assert!(t.duplicates().is_empty(), "{:?}", t.duplicates());
    for n in [
        nr::OPEN,
        nr::OPENAT2,
        nr::CLOSE,
        nr::STATX,
        nr::RENAMEAT2,
        nr::GETCWD,
    ] {
        assert!(matches!(t.arm(u64::from(n)), crate::sys::Arm::Handler(_)));
    }
}
