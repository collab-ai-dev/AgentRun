use super::*;
use crate::fs::fd::file;
use crate::fs::types::{
    MNT_RDONLY, MNT_SB_RDONLY, O_LARGEFILE, O_RDWR, PROBE_SCOPE, S_IFCHR, VIEW_SCOPE,
};
use crate::sys::nr;
use crate::testhost::HostLog;
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/passwd", b"root", 0o644);
        fs.dir(dev, b"usr", 0o755);
        fs.dir(dev, b"usr/lib", 0o755);
        fs.file(dev, b"usr/lib/libc.so", b"ELF", 0o755);
        fs.link(dev, b"lib", b"usr/lib");
        fs.link(dev, b"dangling", b"/etc/newfile");
        fs.node(dev, b"null", S_IFCHR | 0o666);
        fs.dir(dev, b"tmp", 0o1777);
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/f", b"data", 0o644);
        fs.dir(dev, b"data/d", 0o755);
        fs.node(dev, b"data/fifo", S_IFIFO | 0o644);
        fs.dir(dev, b"ro", 0o755);
        fs.dir(dev, b"mnt", 0o755);
        fs.dir(dev, b"a", 0o755);
        fs.link(dev, b"a/m", b"../mnt/f");
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
        let other = fs.mkfs();
        fs.file(other, b"f", b"other", 0o644);
        let m = fs.mount(other, b"", false, false);
        fs.bind(b"/mnt", m, 0);
    })
}

#[test]
fn the_flag_checks_come_before_the_path() {
    let mut c = world();
    for flags in [O_CREAT | O_DIRECTORY, O_TMPFILE_BIT, O_TMPFILE | O_RDONLY] {
        assert_eq!(
            c.call(nr::OPEN, &[0, u64::from(flags), 0]),
            Err(Errno::EINVAL),
            "{flags:o}"
        );
    }
    // A null path faults once the flags pass.
    assert_eq!(c.call(nr::OPEN, &[0, 0, 0]), Err(Errno::EFAULT));
    // Unknown bits are dropped.
    assert!(c.open(b"/etc/passwd", 0x8000_0000 | O_RDONLY, 0).is_ok());
    assert_eq!(c.open(b"", O_RDONLY, 0), Err(Errno::ENOENT));
}

#[test]
fn an_o_path_open_keeps_only_its_three_flags() {
    let mut c = world();
    let n = c
        .open(b"/etc/passwd", O_PATH | O_WRONLY | O_TRUNC | O_CREAT, 0o777)
        .unwrap_or_else(|e| panic!("{e}"));
    let f = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.status(), O_PATH);
    assert_eq!(f.getfl(), O_PATH);
    assert_eq!(c.fs().read(c.dev, b"etc/passwd"), Some(b"root".to_vec()));
    let opens: Vec<_> = c
        .fs()
        .log()
        .into_iter()
        .filter_map(|e| match e {
            FsLog::Open(_, _, flags, resolve) => Some((flags, resolve)),
            _ => None,
        })
        .collect();
    assert_eq!(opens, [(O_PATH | O_CLOEXEC, VIEW_SCOPE)]);
}

#[test]
fn a_real_open_is_non_blocking_and_close_on_exec_and_shows_its_status() {
    let mut c = world();
    let n = c
        .open(b"/etc/passwd", O_RDWR | O_APPEND_FLAG | O_NOCTTY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(n, 0);
    let f = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.kind, FileKind::Regular);
    assert_eq!(f.status(), O_RDWR | O_APPEND_FLAG);
    assert_eq!(f.getfl(), O_RDWR | O_APPEND_FLAG | O_LARGEFILE);
    assert!(c.fs().log().iter().any(|e| matches!(e,
        FsLog::Open(_, p, flags, _) if p == b"etc/passwd"
            && *flags == O_RDWR | O_APPEND_FLAG | O_NONBLOCK | O_CLOEXEC)));
    let t = crate::fs::fd::table(&mut c.ctx);
    assert_eq!(t.cloexec(n), Ok(false));
    let m = c
        .open(b"/etc/passwd", O_RDONLY | O_CLOEXEC, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m, 1);
    assert_eq!(t.cloexec(m), Ok(true));
    assert_eq!(f.path.as_deref(), Some(&b"/etc/passwd"[..]));
}

const O_APPEND_FLAG: u32 = crate::fs::types::O_APPEND;

#[test]
fn the_type_check_refuses_a_device_also_under_o_path() {
    let mut c = world();
    for flags in [O_RDONLY, O_PATH] {
        c.host();
        assert_eq!(c.open(b"/null", flags, 0), Err(Errno::EACCES));
    }
    // Each opened descriptor was closed.
    let opened: Vec<i32> = (60_000..60_100)
        .filter(|fd| c.fs().named(*fd).is_some())
        .collect();
    let closes = c
        .host()
        .log()
        .into_iter()
        .filter(|e| matches!(e, HostLog::Close(fd) if opened.contains(fd)))
        .count();
    assert_eq!(closes, 2);
}

#[test]
fn a_trailing_slash() {
    let mut c = world();
    c.fs().clear_log();
    assert_eq!(c.open(b"/etc/passwd/", O_RDONLY, 0), Err(Errno::ENOTDIR));
    // Nothing of the file opened.
    assert!(!c.fs().log().iter().any(|e| matches!(e, FsLog::Open(..))));
    assert!(c.open(b"/etc/", O_RDONLY, 0).is_ok());
    assert_eq!(
        c.open(b"/tmp/x/", O_CREAT | O_WRONLY, 0o644),
        Err(Errno::EISDIR)
    );
    assert_eq!(c.open(b"/nothing/", O_RDONLY, 0), Err(Errno::ENOENT));
    // A trailing slash follows a link at the last name, `O_NOFOLLOW` or not.
    assert!(c.open(b"/lib/", O_RDONLY | O_NOFOLLOW, 0).is_ok());
}

#[test]
fn an_open_takes_no_link_and_the_umask_applies_to_a_create() {
    let mut c = world();
    assert!(c.open(b"/lib/libc.so", O_RDONLY, 0).is_ok());
    for e in c.fs().log() {
        if let FsLog::Open(_, p, _, r) = &e
            && !p.is_empty()
        {
            assert_eq!(*r, VIEW_SCOPE, "{e:?}");
        }
        if let FsLog::Stat(_, p, r, _) = &e
            && !p.is_empty()
        {
            assert_eq!(*r, PROBE_SCOPE, "{e:?}");
        }
    }
    assert!(c.open(b"/tmp/new", O_CREAT | O_WRONLY, 0o666).is_ok());
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/new").map(|s| s.mode & 0o7777),
        Some(0o644)
    );
    // A create follows a dangling link to its target; with O_EXCL it answers EEXIST.
    assert_eq!(
        c.open(b"/dangling", O_CREAT | O_EXCL | O_WRONLY, 0o600),
        Err(Errno::EEXIST)
    );
    assert!(c.open(b"/dangling", O_CREAT | O_WRONLY, 0o600).is_ok());
    assert_eq!(
        c.fs().stat(c.dev, b"etc/newfile").map(|s| s.mode & 0o777),
        Some(0o600)
    );
    assert_eq!(c.open(b"/lib", O_RDONLY | O_NOFOLLOW, 0), Err(Errno::ELOOP));
    assert!(c.open(b"/lib", O_PATH | O_NOFOLLOW, 0).is_ok());
}

#[test]
fn an_open_on_a_read_only_mount_answers_its_lookup_first() {
    let mut c = world();
    assert_eq!(c.open(b"/ro/f", O_WRONLY, 0), Err(Errno::EROFS));
    assert_eq!(c.open(b"/ro/f", O_RDONLY | O_TRUNC, 0), Err(Errno::EROFS));
    assert_eq!(
        c.open(b"/ro/missing", O_CREAT | O_WRONLY, 0o644),
        Err(Errno::EROFS)
    );
    assert_eq!(
        c.open(b"/ro/nodir/x", O_CREAT | O_WRONLY, 0o644),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        c.open(b"/ro/f", O_CREAT | O_EXCL | O_WRONLY, 0o644),
        Err(Errno::EEXIST)
    );
    assert_eq!(c.open(b"/ro/d", O_WRONLY, 0), Err(Errno::EISDIR));
    assert_eq!(
        c.open(b"/ro/d", O_TMPFILE | O_RDWR, 0o600),
        Err(Errno::EROFS)
    );
    // A create that only reads opens the name that exists; a directory answers `EISDIR`.
    assert!(c.open(b"/ro/f", O_CREAT | O_RDONLY, 0o644).is_ok());
    assert_eq!(
        c.open(b"/ro/d", O_CREAT | O_RDONLY, 0o644),
        Err(Errno::EISDIR)
    );
    // A FIFO opens for writing all the same.
    assert!(c.open(b"/ro/fifo", O_WRONLY, 0).is_ok());
    // The same file through the writable bind opens for writing.
    assert!(c.open(b"/data/f", O_WRONLY, 0).is_ok());
}

#[test]
fn an_open_for_ioctl_only_is_refused_by_a_read_only_superblock_alone() {
    const IOCTL_ONLY: u32 = 3;
    let mut c = Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/f", b"data", 0o644);
        fs.dir(dev, b"data/d", 0o755);
        fs.node(dev, b"data/null", S_IFCHR | 0o666);
        fs.dir(dev, b"ro", 0o755);
        fs.dir(dev, b"sb", 0o755);
        fs.link(dev, b"to-sb", b"sb");
        fs.link(dev, b"to-ro", b"ro");
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        // Two writable guest mounts of the same tree: a read-only bind of the first, and a bind
        // of the second whose superblock alone is read-only, so no host refusal can answer.
        let data = fs.mount(dev, b"data", false, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
        let sb_data = fs.mount(dev, b"data", false, false);
        fs.bind(b"/sb", sb_data, MNT_SB_RDONLY);
    });
    // On the fast path and through a link, on the walk.
    for (ro, sb) in [(&b"/ro"[..], &b"/sb"[..]), (b"/to-ro", b"/to-sb")] {
        let at = |dir: &[u8], name: &[u8]| [dir, name].concat();
        // A read-only bind of a writable superblock opens the file.
        assert!(c.open(&at(ro, b"/f"), IOCTL_ONLY, 0).is_ok());
        assert!(c.open(&at(ro, b"/d/../f"), IOCTL_ONLY, 0).is_ok());
        // A read-only superblock refuses it, after the lookup's own answer.
        assert_eq!(c.open(&at(sb, b"/f"), IOCTL_ONLY, 0), Err(Errno::EROFS));
        assert_eq!(
            c.open(&at(sb, b"/d/../f"), IOCTL_ONLY, 0),
            Err(Errno::EROFS)
        );
        assert_eq!(
            c.open(&at(sb, b"/missing"), IOCTL_ONLY, 0),
            Err(Errno::ENOENT)
        );
        assert_eq!(c.open(&at(sb, b"/d"), IOCTL_ONLY, 0), Err(Errno::EISDIR));
        // A device node answers as a read does.
        assert_eq!(c.open(&at(sb, b"/null"), IOCTL_ONLY, 0), Err(Errno::EACCES));
        assert_eq!(c.open(&at(sb, b"/null"), O_RDONLY, 0), Err(Errno::EACCES));
        // A path open and a read open the file.
        assert!(c.open(&at(sb, b"/f"), O_PATH | IOCTL_ONLY, 0).is_ok());
        assert!(c.open(&at(sb, b"/f"), O_RDONLY, 0).is_ok());
        // A write open is refused by either.
        assert_eq!(c.open(&at(ro, b"/f"), O_RDWR, 0), Err(Errno::EROFS));
        assert_eq!(c.open(&at(sb, b"/f"), O_RDWR, 0), Err(Errno::EROFS));
    }
}

#[test]
fn an_open_through_a_link_keeps_the_linked_files_mount() {
    let mut c = world();
    let n = c.open(b"/a/m", O_PATH, 0).unwrap_or_else(|e| panic!("{e}"));
    let f = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    let state = crate::fs::fs_state(&mut c.ctx);
    let mnt = state
        .view
        .holder(b"/mnt")
        .unwrap_or_else(|e| panic!("{e}"))
        .mount
        .id;
    assert_eq!(f.mount, mnt);
    assert_eq!(f.path.as_deref(), Some(&b"/mnt/f"[..]));
}

#[test]
fn o_tmpfile_makes_an_unnamed_file() {
    let mut c = world();
    let n = c
        .open(b"/tmp", O_TMPFILE | O_RDWR, 0o600)
        .unwrap_or_else(|e| panic!("{e}"));
    let f = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.kind, FileKind::Regular);
    assert!(c.fs().list(c.dev, b"tmp").is_empty());
    assert_eq!(
        c.open(b"/etc/passwd", O_TMPFILE | O_RDWR, 0o600),
        Err(Errno::ENOTDIR)
    );
}

#[test]
fn creat_and_openat_from_a_directory() {
    let mut c = world();
    let p = c.str(b"/tmp/c");
    assert_eq!(c.call(nr::CREAT, &[p, 0o640]), Ok(0));
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/c").map(|s| s.mode & 0o777),
        Some(0o640)
    );
    let dir = c
        .open(b"/etc", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let p = c.str(b"passwd");
    assert!(c.call(nr::OPENAT, &[dir as u64, p, 0, 0]).is_ok());
    assert_eq!(
        c.open(b"/etc", O_RDONLY | O_DIRECTORY | O_CREAT, 0),
        Err(Errno::EINVAL)
    );
}

#[test]
fn openat2_opens_as_open_with_no_resolve_bit() {
    let mut c = world();
    let p = c.str(b"/tmp/o2");
    let mut how = [0u8; 24];
    how[..8].copy_from_slice(&u64::from(O_CREAT | O_WRONLY).to_ne_bytes());
    how[8..16].copy_from_slice(&0o600u64.to_ne_bytes());
    let h = c.bytes(&how);
    assert!(c.call(nr::OPENAT2, &[AT_FDCWD as u64, p, h, 24]).is_ok());
    assert_eq!(
        c.fs().stat(c.dev, b"tmp/o2").map(|s| s.mode & 0o777),
        Some(0o600)
    );
    assert_eq!(
        classic_flags(O_PATH | O_CREAT | O_DIRECTORY),
        Ok(O_PATH | O_DIRECTORY)
    );
}

#[test]
fn a_descriptor_opens_below_the_dev_fd_link() {
    let mut c = world();
    let f = c
        .open(b"/etc/passwd", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let again = c
        .open(format!("/dev/fd/{f}").as_bytes(), O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let buf = c.alloc(144);
    assert_eq!(c.call(nr::FSTAT, &[again as u64, buf]), Ok(0));
    let size = i64::from_ne_bytes(c.read(buf + 48, 8).try_into().unwrap_or_default());
    assert_eq!(size, 4);
    assert_eq!(c.open(b"/dev/fd/99", O_RDONLY, 0), Err(Errno::ENOENT));
    assert!(c.open(b"/dev/stdin/x", O_RDONLY, 0).is_err());
}

#[test]
fn a_path_open_of_a_terminal_node_opens_no_terminal() {
    let mut c = world();
    let path = crate::fs::types::O_PATH;
    assert_eq!(c.open(b"/dev/tty", O_RDONLY, 0), Err(Errno::ENXIO));
    let tty = c
        .open(b"/dev/tty", path, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let buf = c.alloc(144);
    assert_eq!(c.call(nr::FSTAT, &[tty as u64, buf]), Ok(0));
    let mode = u32::from_ne_bytes(c.read(buf + 24, 4).try_into().unwrap_or_default());
    assert_eq!(mode & 0o170_000, S_IFCHR);
    assert_eq!(
        c.readlink(format!("/proc/self/fd/{tty}").as_bytes()),
        Ok(b"/dev/tty".to_vec())
    );
    let ptmx = c
        .open(b"/dev/ptmx", path, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FSTAT, &[ptmx as u64, buf]), Ok(0));
    // No terminal was made.
    assert_eq!(c.stat(b"/dev/pts/0").map(|_| ()), Err(Errno::ENOENT));
}
