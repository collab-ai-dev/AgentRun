use super::*;
use crate::fs::HostFs;
use crate::fs::types::{O_DIRECTORY, O_RDONLY, O_WRONLY};
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"mnt", 0o755);
        fs.dir(dev, b"mnt/a", 0o755);
        fs.dir(dev, b"mnt/b", 0o755);
        fs.dir(dev, b"src", 0o755);
        fs.dir(dev, b"src/sub", 0o755);
        fs.file(dev, b"src/f", b"data", 0o644);
        fs.file(dev, b"src/sub/g", b"deep", 0o644);
        fs.file(dev, b"file", b"one", 0o644);
        fs.file(dev, b"other", b"two", 0o644);
        fs.dir(dev, b"newroot", 0o755);
        fs.dir(dev, b"newroot/old", 0o755);
        fs.file(dev, b"newroot/inside", b"new", 0o644);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, MNT_RELATIME);
    })
}

/// `mount(src, target, type, flags, data)`; an empty string argument passes a null pointer.
fn mount(
    c: &mut Caller,
    src: &[u8],
    target: &[u8],
    ty: &[u8],
    flags: u64,
    data: &[u8],
) -> SysResult<u64> {
    let s = if src.is_empty() { 0 } else { c.str(src) };
    let t = c.str(target);
    let y = if ty.is_empty() { 0 } else { c.str(ty) };
    let d = if data.is_empty() { 0 } else { c.str(data) };
    c.call(nr::MOUNT, &[s, t, y, flags, d])
}

fn umount(c: &mut Caller, target: &[u8], flags: u64) -> SysResult<u64> {
    let t = c.str(target);
    c.call(nr::UMOUNT2, &[t, flags])
}

fn view(c: &Caller) -> Arc<View> {
    Arc::clone(&c.ctx.thread.fs.context.get().state().view)
}

fn holder(c: &Caller, path: &[u8]) -> Arc<Mount> {
    view(c)
        .holder(path)
        .unwrap_or_else(|e| panic!("no holder of {}: {e}", String::from_utf8_lossy(path)))
        .mount
}

fn read_file(c: &mut Caller, path: &[u8]) -> SysResult<Vec<u8>> {
    let fd = c.open(path, O_RDONLY, 0)?;
    let file = crate::fs::fd::file(&mut c.ctx, fd)?;
    let real = file.real.as_ref().map_or(-1, HostFd::raw);
    drop(file);
    let out = c.fs().content(real).map(|(b, _)| b).ok_or(Errno::EBADF);
    c.call(nr::CLOSE, &[fd as u64])?;
    out
}

#[test]
fn every_mount_call_needs_the_capability() {
    let mut c = world();
    c.become_user(1000, 1000);
    assert_eq!(
        mount(&mut c, b"none", b"/mnt", b"tmpfs", 0, b""),
        Err(Errno::EPERM)
    );
    assert_eq!(umount(&mut c, b"/", 0), Err(Errno::EPERM));
    let (a, b) = (c.str(b"/newroot"), c.str(b"/newroot/old"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Err(Errno::EPERM));
}

#[test]
fn the_flags_are_checked_before_the_walk() {
    let mut c = world();
    // The magic of the top 16 bits is stripped; MS_NOUSER is refused.
    assert_eq!(
        mount(&mut c, b"none", b"/mnt", b"tmpfs", MS_NOUSER, b""),
        Err(Errno::EINVAL)
    );
    // MS_NOUSER lies inside the magic, which goes.
    assert_eq!(
        mount(
            &mut c,
            b"none",
            b"/mnt",
            b"tmpfs",
            0xC0ED_0000 | MS_NOUSER,
            b""
        ),
        Ok(0)
    );
    assert_eq!(
        mount(&mut c, b"none", b"/nothing", b"tmpfs", 0, b""),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        mount(
            &mut c,
            b"none",
            b"/mnt",
            b"tmpfs",
            u64::from(MS_NOSYMFOLLOW),
            b""
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/",
            b"",
            u64::from(MS_REMOUNT | MS_NOSYMFOLLOW),
            b""
        ),
        Err(Errno::EINVAL)
    );
    // A bind takes no mount flag and ignores it.
    assert_eq!(
        mount(
            &mut c,
            b"/src",
            b"/newroot",
            b"",
            u64::from(MS_BIND | MS_NOSYMFOLLOW),
            b""
        ),
        Ok(0)
    );
}

#[test]
fn the_types_a_tenant_may_not_mount() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/dev/vda", b"/mnt", b"ext4", 0, b""),
        Err(Errno::EPERM)
    );
    assert_eq!(
        mount(&mut c, b"x", b"/mnt", b"fuse.sshfs", 0, b""),
        Err(Errno::EPERM)
    );
    assert_eq!(
        mount(&mut c, b"x", b"/mnt", b"overlay", 0, b""),
        Err(Errno::EPERM)
    );
    assert_eq!(
        mount(&mut c, b"x", b"/mnt", b"nosuchfs", 0, b""),
        Err(Errno::ENODEV)
    );
    assert_eq!(
        mount(&mut c, b"x", b"/mnt", b"", 0, b""),
        Err(Errno::EINVAL)
    );
    // A new mount needs a directory.
    assert_eq!(
        mount(&mut c, b"x", b"/file", b"tmpfs", 0, b""),
        Err(Errno::ENOTDIR)
    );
    // Data past 4,095 bytes.
    let long = vec![b'a'; 5000];
    assert_eq!(
        mount(&mut c, b"x", b"/mnt", b"tmpfs", 0, &long),
        Err(Errno::ENAMETOOLONG)
    );
}

#[test]
fn a_tmpfs_is_a_real_tmpfs_of_the_broker_released_with_its_last_mount() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"tmp",
            b"/mnt",
            b"tmpfs",
            u64::from(MS_NOEXEC),
            b"size=1m,mode=0755"
        ),
        Ok(0)
    );
    let log = c.fs().log();
    assert!(log.iter().any(|e| matches!(
        e,
        FsLog::Tmpfs(attrs, o) if *attrs == 0x8 && o == b"size=1m,mode=0755,uid=0,gid=0"
    )));
    let m = holder(&c, b"/mnt");
    assert_eq!(&*m.fs_type, b"tmpfs");
    assert_eq!(&*m.src, b"tmp");
    assert!(m.has(MNT_NOEXEC) && m.has(MNT_RELATIME));
    assert_eq!(m.made.as_ref().map(|f| f.kind), Some(MadeKind::Tmpfs));
    drop(m);
    // Files made there land on the tmpfs; the directories below are hidden.
    let fd = c.open(b"/mnt/new", O_WRONLY | crate::fs::types::O_CREAT, 0o644);
    assert!(fd.is_ok());
    assert_eq!(c.stat(b"/mnt/a").map(|_| ()), Err(Errno::ENOENT));
    let token = c.fs().live_tokens();
    assert_eq!(token.len(), 1);
    // Unmount: busy while a file of it is open; then the trash is emptied.
    assert_eq!(umount(&mut c, b"/mnt", 0), Err(Errno::EBUSY));
    let fd = fd.unwrap_or(-1);
    assert_eq!(c.call(nr::CLOSE, &[fd as u64]), Ok(0));
    assert_eq!(umount(&mut c, b"/mnt", 0), Ok(0));
    assert!(c.stat(b"/mnt/a").is_ok());
    assert_eq!(c.fs().released(), token);
    assert!(c.fs().trash().is_empty());
}

#[test]
fn tmpfs_options_are_checked() {
    let mut c = world();
    for bad in [&b"bogus=1"[..], b"uid=4294967295", b"sync"] {
        assert_eq!(
            mount(&mut c, b"t", b"/mnt", b"tmpfs", 0, bad),
            Err(Errno::EINVAL)
        );
    }
    assert_eq!(
        mount(
            &mut c,
            b"t",
            b"/mnt",
            b"tmpfs",
            0,
            b"uid=7,gid=8,nr_inodes=10,rw"
        ),
        Ok(0)
    );
    assert!(c.fs().log().iter().any(|e| matches!(
        e,
        FsLog::Tmpfs(_, o) if o == b"nr_inodes=10,uid=7,gid=8"
    )));
    // A read-only tmpfs has a read-only superblock.
    assert_eq!(
        mount(&mut c, b"t", b"/src", b"tmpfs", u64::from(MS_RDONLY), b""),
        Ok(0)
    );
    assert!(holder(&c, b"/src").read_only());
    // `noswap` needs CAP_SYS_ADMIN; a user without it is refused by the capability first.
}

#[test]
fn a_sentry_with_no_mount_namespace_of_its_own_makes_no_tmpfs() {
    let mut c = Caller::new(|fs, dev| {
        fs.dir(dev, b"mnt", 0o755);
        fs.dir(dev, b"src", 0o755);
        fs.no_copies();
    });
    assert_eq!(
        mount(&mut c, b"t", b"/mnt", b"tmpfs", 0, b""),
        Err(Errno::ENODEV)
    );
    assert_eq!(
        mount(&mut c, b"t", b"/mnt", b"ramfs", 0, b""),
        Err(Errno::ENODEV)
    );
    // A bind is the view's record alone.
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert!(holder(&c, b"/mnt").own.is_none());
}

#[test]
fn a_ramfs_is_a_scratch_directory_with_a_copy_of_its_own() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"r", b"/mnt", b"ramfs", u64::from(MS_NOATIME), b""),
        Err(Errno::EPERM)
    );
    assert_eq!(
        mount(&mut c, b"r", b"/mnt", b"ramfs", 0, b"bogus"),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"r",
            b"/mnt",
            b"ramfs",
            0,
            b"size=1m,mode=700,uid=5"
        ),
        Ok(0)
    );
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Ramfs(0o700, Some((5, 0)))))
    );
    let m = holder(&c, b"/mnt");
    assert_eq!(&*m.fs_type, b"tmpfs");
    assert!(m.own.is_some());
    assert_eq!(m.made.as_ref().map(|f| f.kind), Some(MadeKind::Ramfs));
    drop(m);
    let s = c.stat(b"/mnt").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((s.mode & 0o7777, s.uid), (0o700, 5));
    // Its directory and its copy go with its last mount.
    assert_eq!(c.fs().live_tokens().len(), 2);
    assert_eq!(umount(&mut c, b"/mnt", 0), Ok(0));
    assert_eq!(c.fs().released().len(), 2);
    // A read-only ramfs keeps its superblock mark through a remount to rw.
    assert_eq!(
        mount(&mut c, b"r", b"/mnt", b"ramfs", u64::from(MS_RDONLY), b""),
        Ok(0)
    );
    assert_eq!(
        mount(&mut c, b"", b"/mnt", b"", u64::from(MS_REMOUNT), b""),
        Ok(0)
    );
    assert!(holder(&c, b"/mnt").read_only());
}

#[test]
fn a_bind_of_a_directory_reads_through_its_sources_guest_mount() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"", b"/mnt", b"", u64::from(MS_BIND), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(&mut c, b"/src", b"/file", b"", u64::from(MS_BIND), b""),
        Err(Errno::ENOTDIR)
    );
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert!(
        !c.fs().log().iter().any(|e| matches!(e, FsLog::Copy(..))),
        "a bind whose flags are its source's makes no copy"
    );
    assert_eq!(read_file(&mut c, b"/mnt/f"), Ok(b"data".to_vec()));
    let (m, source) = (holder(&c, b"/mnt"), holder(&c, b"/"));
    assert!(Arc::ptr_eq(&m.guest, &source.guest));
    assert!(m.own.is_none());
    drop((m, source));
    assert!(c.fs().live_tokens().is_empty());
    assert_eq!(umount(&mut c, b"/mnt", 0), Ok(0));
    assert_eq!(c.stat(b"/mnt/f").map(|_| ()), Err(Errno::ENOENT));
}

/// A bind remount of the mount at `place` with `flags`.
fn remount(c: &mut Caller, place: &[u8], flags: u32) -> SysResult<u64> {
    mount(
        c,
        b"",
        place,
        b"",
        u64::from(MS_REMOUNT | MS_BIND | flags),
        b"",
    )
}

#[test]
fn a_remount_of_a_shared_guest_mount_takes_a_copy_of_its_own_first() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let shared = holder(&c, b"/mnt").root().map_or(-1, HostFd::raw);
    let source = holder(&c, b"/").root().map_or(-1, HostFd::raw);
    // A refused change releases the copy and changes nothing.
    c.fs().script_change(Errno::EPERM);
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Err(Errno::EPERM));
    assert!(c.fs().log().contains(&FsLog::Copy(shared, false, false)));
    assert!(c.fs().live_tokens().is_empty());
    assert!(!holder(&c, b"/mnt").read_only());
    // The copy takes the change; the source's guest mount stays as it was.
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Ok(0));
    let m = holder(&c, b"/mnt");
    let own = m.root().map_or(-1, HostFd::raw);
    assert_ne!(own, shared);
    assert!(m.own.is_some());
    assert!(!Arc::ptr_eq(&m.guest, &holder(&c, b"/").guest));
    drop(m);
    assert!(c.fs().log().contains(&FsLog::Change(own, 1, 0)));
    assert_eq!(c.fs().guest_flags(own), Some((true, false)));
    assert_eq!(c.fs().guest_flags(source), Some((false, false)));
    assert_eq!(c.open(b"/mnt/f", O_WRONLY, 0), Err(Errno::EROFS));
    assert!(c.open(b"/src/f", O_WRONLY, 0).is_ok());
    // A guest mount no other view mount reads through changes in place.
    let copies = |c: &Caller| {
        c.fs()
            .log()
            .iter()
            .filter(|e| matches!(e, FsLog::Copy(..)))
            .count()
    };
    let before = copies(&c);
    assert_eq!(remount(&mut c, b"/mnt", 0), Ok(0));
    assert!(c.fs().log().contains(&FsLog::Change(own, 0, 1)));
    assert_eq!(copies(&c), before);
    let writer = c
        .open(b"/mnt/f", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::CLOSE, &[writer as u64]), Ok(0));
    // Its copy goes with its unmount.
    assert_eq!(c.fs().live_tokens().len(), 1);
    assert_eq!(umount(&mut c, b"/mnt", 0), Ok(0));
    assert!(c.fs().live_tokens().is_empty());
}

#[test]
fn a_mount_a_copy_reads_through_takes_a_copy_of_its_own_at_its_remount() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert_eq!(
        mount(&mut c, b"/mnt", b"/mnt/sub", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let copy = holder(&c, b"/mnt/sub").root().map_or(-1, HostFd::raw);
    // The source, not the copy, changes: it takes a guest mount of its own.
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Ok(0));
    assert_eq!(c.fs().guest_flags(copy), Some((false, false)));
    assert!(c.open(b"/mnt/sub/f", O_WRONLY, 0).is_ok());
    assert_eq!(c.open(b"/mnt/f", O_WRONLY, 0), Err(Errno::EROFS));
}

#[test]
fn a_remount_to_read_only_waits_for_the_writers_through_its_mount_alone() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let through_bind = c
        .open(b"/mnt/f", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let through_source = c
        .open(b"/src/f", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(holder(&c, b"/mnt").live.writers(), 1);
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Err(Errno::EBUSY));
    assert!(
        !c.fs().log().iter().any(|e| matches!(e, FsLog::Copy(..))),
        "a busy remount makes no copy"
    );
    assert_eq!(c.call(nr::CLOSE, &[through_bind as u64]), Ok(0));
    assert_eq!(holder(&c, b"/mnt").live.writers(), 0);
    // A writer through another mount of the same guest mount is not this mount's.
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Ok(0));
    assert_eq!(c.call(nr::CLOSE, &[through_source as u64]), Ok(0));
    // A file opened for reading is no writer.
    assert_eq!(remount(&mut c, b"/mnt", 0), Ok(0));
    let reader = c
        .open(b"/mnt/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Ok(0));
    assert_eq!(c.call(nr::CLOSE, &[reader as u64]), Ok(0));
}

#[test]
fn a_remount_to_noexec_reaches_a_file_opened_before_it() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let fd = c
        .open(b"/mnt/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let noexec = |c: &mut Caller| {
        crate::mm::calls::map_source(&mut c.ctx, fd)
            .map(|s| s.noexec)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    assert!(!noexec(&mut c));
    // The remount gives the bind a guest mount of its own; the file stays on the shared one,
    // and the view answers for it.
    assert_eq!(remount(&mut c, b"/mnt", MS_NOEXEC), Ok(0));
    assert!(noexec(&mut c));
    assert_eq!(remount(&mut c, b"/mnt", 0), Ok(0));
    assert!(!noexec(&mut c));
}

#[test]
fn a_bind_of_one_file_is_the_views_record() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/file", b"/other", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert_eq!(read_file(&mut c, b"/other"), Ok(b"one".to_vec()));
    assert!(holder(&c, b"/other").is_file());
    assert_eq!(umount(&mut c, b"/other", 0), Ok(0));
    assert_eq!(read_file(&mut c, b"/other"), Ok(b"two".to_vec()));
}

#[test]
fn a_recursive_bind_copies_the_mounts_below_and_leaves_out_unbindable_ones() {
    let mut c = world();
    assert_eq!(mount(&mut c, b"t", b"/src/sub", b"tmpfs", 0, b""), Ok(0));
    assert!(
        c.open(b"/src/sub/t", O_WRONLY | crate::fs::types::O_CREAT, 0o644)
            .is_ok()
    );
    // Without MS_REC the mount below is not copied.
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt/a", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert_eq!(read_file(&mut c, b"/mnt/a/sub/g"), Ok(b"deep".to_vec()));
    assert_eq!(
        mount(
            &mut c,
            b"/src",
            b"/mnt/b",
            b"",
            u64::from(MS_BIND | MS_REC),
            b""
        ),
        Ok(0)
    );
    assert!(c.stat(b"/mnt/b/sub/t").is_ok());
    assert!(Arc::ptr_eq(
        &holder(&c, b"/mnt/b/sub").guest,
        &holder(&c, b"/src/sub").guest
    ));
    // An unbindable mount is left out of a recursive bind, and is no source.
    assert_eq!(
        mount(&mut c, b"", b"/src/sub", b"", u64::from(MS_UNBINDABLE), b""),
        Ok(0)
    );
    assert_eq!(
        mount(&mut c, b"/src/sub", b"/mnt", b"", u64::from(MS_BIND), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"/src",
            b"/mnt",
            b"",
            u64::from(MS_BIND | MS_REC),
            b""
        ),
        Ok(0)
    );
    assert_eq!(read_file(&mut c, b"/mnt/sub/g"), Ok(b"deep".to_vec()));
}

#[test]
fn a_recursive_bind_that_doubles_a_tree_makes_no_copy() {
    let mut c = world();
    assert_eq!(mount(&mut c, b"t", b"/mnt", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(c.path_call(nr::MKDIR, b"/mnt/a", &[0o755]), Ok(0));
    let before = view(&c).mounts().len();
    for _ in 0..10 {
        assert_eq!(
            mount(
                &mut c,
                b"/mnt",
                b"/mnt/a",
                b"",
                u64::from(MS_BIND | MS_REC),
                b""
            ),
            Ok(0)
        );
    }
    assert_eq!(view(&c).mounts().len(), before + 1023);
    assert!(!c.fs().log().iter().any(|e| matches!(e, FsLog::Copy(..))));
    let tmpfs = holder(&c, b"/mnt");
    assert!(
        view(&c)
            .mounts()
            .iter()
            .filter(|m| m.path.starts_with(b"/mnt/a"))
            .all(|m| Arc::ptr_eq(&m.guest, &tmpfs.guest))
    );
}

#[test]
fn a_remount_changes_the_guest_mount_first() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let root = holder(&c, b"/mnt").root().map_or(-1, HostFd::raw);
    // Not a mount root.
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt/sub",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_RDONLY),
            b""
        ),
        Err(Errno::EINVAL)
    );
    // The guest holds relatime: another time mode answers EPERM.
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_NOATIME),
            b""
        ),
        Err(Errno::EPERM)
    );
    // A guest refusal changes nothing.
    c.fs().script_change(Errno::EBUSY);
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_RDONLY),
            b""
        ),
        Err(Errno::EBUSY)
    );
    assert!(!holder(&c, b"/mnt").read_only());
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_RDONLY),
            b""
        ),
        Ok(0)
    );
    assert!(holder(&c, b"/mnt").read_only());
    // The bind read through its source's guest mount: the change went to a copy of its own.
    let own = holder(&c, b"/mnt").root().map_or(-1, HostFd::raw);
    assert_ne!(own, root);
    assert!(c.fs().log().contains(&FsLog::Change(own, 1, 0)));
    assert_eq!(c.fs().guest_flags(own), Some((true, false)));
    assert_eq!(c.open(b"/mnt/f", O_WRONLY, 0), Err(Errno::EROFS));
    // The time flags stay when the call names none.
    assert!(holder(&c, b"/mnt").has(MNT_RELATIME));
    // Back to read-write.
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND),
            b""
        ),
        Ok(0)
    );
    assert!(c.open(b"/mnt/f", O_WRONLY, 0).is_ok());
}

#[test]
fn a_superblock_remount_of_a_tmpfs_reconfigures_it() {
    let mut c = world();
    assert_eq!(mount(&mut c, b"t", b"/mnt", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(
        mount(&mut c, b"", b"/mnt", b"", u64::from(MS_REMOUNT), b"bogus"),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_RDONLY),
            b"size=2m"
        ),
        Ok(0)
    );
    assert!(c.fs().log().iter().any(|e| matches!(
        e,
        FsLog::Reconfigure(_, o) if o == b"size=2m,uid=0,gid=0,ro"
    )));
    let m = holder(&c, b"/mnt");
    assert!(
        m.made
            .as_ref()
            .is_some_and(|f| f.sb_rdonly.load(std::sync::atomic::Ordering::Acquire))
    );
    // Every mount of the filesystem reads the superblock mark.
    drop(m);
    assert_eq!(
        mount(
            &mut c,
            b"/mnt",
            b"/mnt/../src",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Ok(0)
    );
    assert!(holder(&c, b"/src").read_only());
}

#[test]
fn propagation_is_private() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"", b"/", b"", u64::from(MS_SHARED), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/",
            b"",
            u64::from(MS_SLAVE | MS_REC | MS_SILENT),
            b""
        ),
        Ok(0)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/",
            b"",
            u64::from(MS_PRIVATE | MS_UNBINDABLE),
            b""
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/",
            b"",
            u64::from(MS_PRIVATE | MS_RDONLY),
            b""
        ),
        Err(Errno::EINVAL)
    );
    // On a mount root only.
    assert_eq!(
        mount(&mut c, b"", b"/src", b"", u64::from(MS_PRIVATE), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/",
            b"",
            u64::from(MS_UNBINDABLE | MS_REC),
            b""
        ),
        Ok(0)
    );
    assert!(holder(&c, b"/").has(MNT_UNBINDABLE));
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(&mut c, b"", b"/", b"", u64::from(MS_PRIVATE), b""),
        Ok(0)
    );
    assert!(!holder(&c, b"/").has(MNT_UNBINDABLE));
}

#[test]
fn a_move_changes_places_in_the_view() {
    let mut c = world();
    assert_eq!(mount(&mut c, b"t", b"/mnt/a", b"tmpfs", 0, b""), Ok(0));
    assert!(
        c.open(b"/mnt/a/x", O_WRONLY | crate::fs::types::O_CREAT, 0o644)
            .is_ok()
    );
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt/b", b"", u64::from(MS_MOVE), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(&mut c, b"/mnt/a", b"/mnt/a", b"", u64::from(MS_MOVE), b""),
        Err(Errno::ELOOP)
    );
    assert_eq!(
        mount(&mut c, b"/", b"/mnt/b", b"", u64::from(MS_MOVE), b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(&mut c, b"/mnt/a", b"/mnt/b", b"", u64::from(MS_MOVE), b""),
        Ok(0)
    );
    assert!(c.stat(b"/mnt/b/x").is_ok());
    assert_eq!(c.stat(b"/mnt/a/x").map(|_| ()), Err(Errno::ENOENT));
    // No guest mount moved: one tmpfs, still live.
    assert_eq!(c.fs().live_tokens().len(), 1);
}

#[test]
fn trees_mount_with_their_options() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"proc", b"/mnt/a", b"proc", 0, b"hidepid=2"),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(&mut c, b"proc", b"/mnt/a", b"proc", 0, b"hidepid=0,rw"),
        Ok(0)
    );
    assert_eq!(holder(&c, b"/mnt/a").tree(), Some(Tree::Proc));
    assert!(c.lstat(b"/mnt/a/self").is_ok());
    assert_eq!(
        mount(&mut c, b"s", b"/mnt/b", b"sysfs", 0, b"gid=5"),
        Err(Errno::EINVAL)
    );
    assert_eq!(mount(&mut c, b"s", b"/mnt/b", b"sysfs", 0, b""), Ok(0));
    assert_eq!(mount(&mut c, b"m", b"/src", b"mqueue", 0, b""), Ok(0));
    assert_eq!(
        mount(&mut c, b"d", b"/newroot", b"devpts", 0, b"bogus=1"),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"d",
            b"/newroot",
            b"devpts",
            0,
            b"newinstance,ptmxmode=0666"
        ),
        Ok(0)
    );
    // Each mount is a new instance, held by its mount.
    let Some(Tree::Devpts(n)) = holder(&c, b"/newroot").tree() else {
        panic!("not a devpts instance");
    };
    assert_ne!(n, 0);
    let devpts = crate::pseudo::devpts::instance(&c.ctx, n).unwrap();
    assert_eq!(devpts.options.ptmxmode, 0o666);
    assert_eq!(devpts.options.mode, 0o600);
    assert_eq!(mount(&mut c, b"d", b"/mnt/b", b"devpts", 0, b""), Ok(0));
    assert_ne!(holder(&c, b"/mnt/b").tree(), Some(Tree::Devpts(n)));
}

#[test]
fn unmount_flags_and_refusals() {
    let mut c = world();
    assert_eq!(umount(&mut c, b"/", 0x10), Err(Errno::EINVAL));
    assert_eq!(
        umount(&mut c, b"/", u64::from(MNT_EXPIRE | MNT_DETACH)),
        Err(Errno::EINVAL)
    );
    // Not a mount root; the namespace root.
    assert_eq!(umount(&mut c, b"/src", 0), Err(Errno::EINVAL));
    assert_eq!(umount(&mut c, b"/", 0), Err(Errno::EBUSY));
    assert_eq!(mount(&mut c, b"t", b"/mnt", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(
        mount(&mut c, b"t", b"/mnt/x", b"tmpfs", 0, b"").map(|_| ()),
        Err(Errno::ENOENT)
    );
    assert_eq!(c.path_call(nr::MKDIR, b"/mnt/x", &[0o755]), Ok(0));
    assert_eq!(mount(&mut c, b"t", b"/mnt/x", b"tmpfs", 0, b""), Ok(0));
    // A mount with mounts below it.
    assert_eq!(umount(&mut c, b"/mnt", 0), Err(Errno::EBUSY));
    // An expiry answers EAGAIN, or EBUSY when busy.
    assert_eq!(
        umount(&mut c, b"/mnt/x", u64::from(MNT_EXPIRE)),
        Err(Errno::EAGAIN)
    );
    assert_eq!(
        umount(&mut c, b"/mnt", u64::from(MNT_EXPIRE)),
        Err(Errno::EBUSY)
    );
    assert_eq!(
        umount(&mut c, b"/", u64::from(MNT_EXPIRE)),
        Err(Errno::EINVAL)
    );
    // A forced unmount by the owner of the superblock does nothing more.
    assert_eq!(umount(&mut c, b"/mnt/x", u64::from(MNT_FORCE)), Ok(0));
    // A detaching unmount with no holder takes the whole tree.
    assert_eq!(mount(&mut c, b"t", b"/mnt/x", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(umount(&mut c, b"/mnt", u64::from(MNT_DETACH)), Ok(0));
    assert_eq!(c.stat(b"/mnt/x").map(|_| ()), Err(Errno::ENOENT));
    assert!(c.stat(b"/mnt/a").is_ok());
    assert!(c.fs().live_tokens().is_empty());
}

#[test]
fn a_detaching_unmount_moves_its_holders_to_a_detached_place() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    // A remount gives the bind a guest mount of its own, which the detached tree holds.
    assert_eq!(remount(&mut c, b"/mnt", MS_NOEXEC), Ok(0));
    assert_eq!(c.path_call(nr::CHDIR, b"/mnt/sub", &[]), Ok(0));
    let dir = c.open(b"/mnt", O_RDONLY | O_DIRECTORY, 0).unwrap_or(-1);
    assert!(dir >= 0);
    let sub = c.open(b"/mnt/sub", O_RDONLY | O_DIRECTORY, 0).unwrap_or(-1);
    assert!(sub >= 0);
    // Busy without MNT_DETACH.
    assert_eq!(umount(&mut c, b"/mnt", 0), Err(Errno::EBUSY));
    assert_eq!(umount(&mut c, b"/mnt", u64::from(MNT_DETACH)), Ok(0));
    // A descriptor's link shows and walks its place from the detached tree's root.
    let dir_link = format!("/proc/self/fd/{dir}");
    let sub_link = format!("/proc/self/fd/{sub}");
    assert_eq!(c.readlink(dir_link.as_bytes()), Ok(b"/".to_vec()));
    assert_eq!(c.readlink(b"/proc/self/cwd"), Ok(b"/sub".to_vec()));
    assert_eq!(
        read_file(&mut c, format!("{dir_link}/sub/g").as_bytes()),
        Ok(b"deep".to_vec())
    );
    // `..` at the detached tree's root stays at that root.
    assert_eq!(
        read_file(&mut c, format!("{dir_link}/../f").as_bytes()),
        Ok(b"data".to_vec())
    );
    assert_eq!(
        read_file(&mut c, format!("{sub_link}/../f").as_bytes()),
        Ok(b"data".to_vec())
    );
    assert!(
        c.stat(format!("{dir_link}/").as_bytes())
            .is_ok_and(|s| s.is_dir())
    );
    assert_eq!(c.readlink(sub_link.as_bytes()), Ok(b"/sub".to_vec()));
    assert_eq!(umount(&mut c, sub_link.as_bytes(), 0), Err(Errno::EINVAL));
    assert_eq!(
        mount(
            &mut c,
            sub_link.as_bytes(),
            b"/mnt/b",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(c.call(nr::CLOSE, &[sub as u64]), Ok(0));
    // The place is gone from the view; the holders still reach the detached tree.
    assert_eq!(c.stat(b"/mnt/f").map(|_| ()), Err(Errno::ENOENT));
    assert_eq!(c.getcwd(), Ok(b"(unreachable)/sub".to_vec()));
    assert_eq!(read_file(&mut c, b"g"), Ok(b"deep".to_vec()));
    assert_eq!(read_file(&mut c, b"../f"), Ok(b"data".to_vec()));
    // `..` stops at the tree's root.
    assert_eq!(read_file(&mut c, b"../../../f"), Ok(b"data".to_vec()));
    let p = c.str(b"f");
    let fd = c.call(nr::OPENAT, &[dir as u64, p, u64::from(O_RDONLY), 0]);
    assert!(fd.is_ok());
    // No mount call into a detached place.
    assert_eq!(
        mount(&mut c, b"t", b".", b"tmpfs", 0, b""),
        Err(Errno::EINVAL)
    );
    assert_eq!(umount(&mut c, b".", 0), Err(Errno::EINVAL));
    assert!(c.fs().live_tokens().len() == 1);
    // The last holder's drop dissolves the tree and releases its copy.
    assert_eq!(c.call(nr::CLOSE, &[fd.unwrap_or(0)]), Ok(0));
    assert_eq!(c.call(nr::CLOSE, &[dir as u64]), Ok(0));
    assert_eq!(view(&c).counts().1, 1);
    assert_eq!(c.path_call(nr::CHDIR, b"/", &[]), Ok(0));
    // The thread's copy of its context goes at its next path call.
    assert!(c.stat(b"/").is_ok());
    assert_eq!(view(&c).counts().1, 0);
    c.host().empty_trash();
    assert!(c.fs().live_tokens().is_empty());
}

#[test]
fn the_bound_of_mounts() {
    let mut c = world();
    let (attached, _) = view(&c).counts();
    let max = format!("{}", attached + 2);
    let ctx = &c.ctx;
    assert!(
        ctx.kernel
            .pseudo
            .write_sysctl(ctx, b"fs/mount-max", max.as_bytes())
            .is_ok()
    );
    assert_eq!(mount(&mut c, b"t", b"/mnt/a", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(mount(&mut c, b"t", b"/mnt/b", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(
        mount(&mut c, b"t", b"/src", b"tmpfs", 0, b""),
        Err(Errno::ENOSPC)
    );
    // A refused tmpfs leaves no guest mount behind.
    c.host().empty_trash();
    assert_eq!(c.fs().live_tokens().len(), 2);
}

#[test]
fn pivot_root_as_bubblewrap_uses_it() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"/newroot",
            b"/newroot",
            b"",
            u64::from(MS_BIND | MS_REC),
            b""
        ),
        Ok(0)
    );
    let (a, b) = (c.str(b"/newroot"), c.str(b"/src"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Err(Errno::EINVAL));
    let (a, b) = (c.str(b"/file"), c.str(b"/file"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Err(Errno::ENOTDIR));
    let (a, b) = (c.str(b"/"), c.str(b"/mnt"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Err(Errno::EBUSY));
    assert_eq!(c.path_call(nr::CHDIR, b"/newroot", &[]), Ok(0));
    let (a, b) = (c.str(b"."), c.str(b"."));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Ok(0));
    // The old root covers the new one until it is detached.
    assert_eq!(umount(&mut c, b".", u64::from(MNT_DETACH)), Ok(0));
    assert_eq!(c.path_call(nr::CHDIR, b"/", &[]), Ok(0));
    assert_eq!(read_file(&mut c, b"/inside"), Ok(b"new".to_vec()));
    assert_eq!(c.stat(b"/src").map(|_| ()), Err(Errno::ENOENT));
    assert_eq!(c.getcwd(), Ok(b"/".to_vec()));
}

#[test]
fn pivot_root_puts_the_old_root_at_put_old() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"/newroot",
            b"/newroot",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Ok(0)
    );
    let (a, b) = (c.str(b"/newroot"), c.str(b"/newroot/old"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Ok(0));
    assert_eq!(read_file(&mut c, b"/inside"), Ok(b"new".to_vec()));
    assert_eq!(read_file(&mut c, b"/old/src/f"), Ok(b"data".to_vec()));
    assert_eq!(umount(&mut c, b"/old", u64::from(MNT_DETACH)), Ok(0));
    assert_eq!(c.stat(b"/old/src").map(|_| ()), Err(Errno::ENOENT));
}

#[test]
fn a_copy_of_the_view_keeps_ids_and_reads_through_the_same_guest_mounts() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let before = c.fs().live_tokens().len();
    let v = view(&c);
    let host = Arc::clone(c.ctx.kernel.host());
    let (copy, _) = v
        .copy(&host, &crate::lock::Lock::new(()), v.owner())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        copy.mounts().iter().map(|m| m.id).collect::<Vec<_>>(),
        v.mounts().iter().map(|m| m.id).collect::<Vec<_>>()
    );
    assert_eq!(c.fs().live_tokens().len(), before, "no copy");
    for (copied, source) in copy.mounts().iter().zip(v.mounts().iter()) {
        assert!(Arc::ptr_eq(&copied.guest, &source.guest));
        assert!(!Arc::ptr_eq(&copied.live, &source.live));
    }
    // A copy owned by another namespace locks every mount.
    let (locked, _) = v
        .copy(&host, &crate::lock::Lock::new(()), 7)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(locked.mounts().iter().all(|m| m.locked & LOCKED_MOUNT != 0));
    drop(locked);
    drop(copy);
    host.empty_trash();
    assert_eq!(c.fs().live_tokens().len(), before);
}

#[test]
fn a_bind_of_a_namespace_file_holds_the_namespace() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"/proc/self/ns/net",
            b"/mnt",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Err(Errno::ENOTDIR)
    );
    // The caller's own mount namespace would hold itself.
    assert_eq!(
        mount(
            &mut c,
            b"/proc/self/ns/mnt",
            b"/file",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        mount(
            &mut c,
            b"/proc/self/ns/net",
            b"/file",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Ok(0)
    );
    let s = c.stat(b"/file").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.mode, crate::fs::types::S_IFREG | 0o444);
    assert_eq!(s.ino, 4_026_531_840);
    assert_eq!(c.stat(b"/file/x").map(|_| ()), Err(Errno::ENOTDIR));
    let fd = c
        .open(b"/file", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let f = crate::fs::fd::file(&mut c.ctx, fd).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.kind, crate::fs::FileKind::Namespace);
    drop(f);
    assert_eq!(c.open(b"/file", O_WRONLY, 0), Err(Errno::EACCES));
    // A bind of the bind holds the same namespace.
    assert_eq!(
        mount(&mut c, b"/file", b"/other", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert_eq!(c.stat(b"/other").map(|s| s.ino), Ok(4_026_531_840));
    // A copy of the view leaves namespace mounts out.
    let v = view(&c);
    let host = Arc::clone(c.ctx.kernel.host());
    let (copy, _) = v
        .copy(&host, &crate::lock::Lock::new(()), v.owner())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        copy.mounts()
            .iter()
            .all(|m| m.tree() != Some(Tree::Namespace))
    );
}

#[test]
fn a_view_copied_into_a_new_user_namespace_locks_its_mounts() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"/src",
            b"/mnt",
            b"",
            u64::from(MS_BIND | MS_RDONLY),
            b""
        ),
        Ok(0)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_RDONLY),
            b""
        ),
        Ok(0)
    );
    // A user namespace and a mount namespace of the process's own.
    assert_eq!(c.call(nr::UNSHARE, &[0x1000_0000 | 0x2_0000]), Ok(0));
    let v = view(&c);
    assert_ne!(v.owner(), crate::fs::view::FIRST_USERNS);
    assert!(v.mounts().iter().all(|m| m.locked & LOCKED_MOUNT != 0));
    // The owner of the view may mount on it, but a locked mount stays.
    assert_eq!(mount(&mut c, b"t", b"/newroot", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(umount(&mut c, b"/mnt", 0), Err(Errno::EINVAL));
    assert_eq!(umount(&mut c, b"/newroot", 0), Ok(0));
    // A remount may not clear a locked flag.
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/mnt",
            b"",
            u64::from(MS_REMOUNT | MS_BIND),
            b""
        ),
        Err(Errno::EPERM)
    );
    // A tmpfs owner the namespace does not map answers EINVAL.
    assert_eq!(
        mount(&mut c, b"t", b"/newroot", b"tmpfs", 0, b"uid=5"),
        Err(Errno::EINVAL)
    );
    // `quota` is refused outside the first user namespace.
    assert_eq!(
        mount(&mut c, b"t", b"/newroot", b"tmpfs", 0, b"quota"),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_descriptor_meets_the_mounts_below_it_after_a_cover_above() {
    let mut c = world();
    let dir = c.open(b"/src", O_DIRECTORY | O_RDONLY, 0).unwrap() as u64;
    // A bind below the directory, then a cover of the directory's place.
    assert_eq!(
        mount(
            &mut c,
            b"/src/sub",
            b"/src/sub",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Ok(0)
    );
    assert_eq!(
        mount(
            &mut c,
            b"",
            b"/src/sub",
            b"",
            u64::from(MS_REMOUNT | MS_BIND | MS_RDONLY),
            b""
        ),
        Ok(0)
    );
    assert_eq!(
        mount(&mut c, b"/mnt", b"/src", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    // By path the cover answers, and it holds no `sub`.
    assert_eq!(c.stat(b"/src/sub/g").map(|_| ()), Err(Errno::ENOENT));
    // The descriptor meets the bind below it on its own mount.
    let name = c.str(b"sub/g");
    let f = c.call(nr::OPENAT, &[dir, name, 0, 0]);
    assert!(f.is_ok(), "{f:?}");
    let name = c.str(b"f");
    let f = c.call(nr::OPENAT, &[dir, name, 0, 0]);
    assert!(f.is_ok(), "{f:?}");
    // A create below the read-only bind answers for that bind; a missing parent for itself.
    let create = u64::from(O_WRONLY | crate::fs::types::O_CREAT);
    let name = c.str(b"sub/new");
    assert_eq!(
        c.call(nr::OPENAT, &[dir, name, create, 0o644]),
        Err(Errno::EROFS)
    );
    let name = c.str(b"sub/none/new");
    assert_eq!(
        c.call(nr::OPENAT, &[dir, name, create, 0o644]),
        Err(Errno::ENOENT)
    );
}

#[test]
fn pivot_root_into_a_mount_on_top_of_another() {
    let mut c = world();
    assert_eq!(
        mount(
            &mut c,
            b"/newroot",
            b"/newroot",
            b"",
            u64::from(MS_BIND),
            b""
        ),
        Ok(0)
    );
    assert_eq!(mount(&mut c, b"t", b"/newroot", b"tmpfs", 0, b""), Ok(0));
    assert_eq!(c.path_call(nr::MKDIR, b"/newroot/old", &[0o755]), Ok(0));
    let proc_fd = c
        .open(b"/proc", crate::fs::types::O_PATH | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (a, b) = (c.str(b"/newroot"), c.str(b"/newroot/old"));
    assert_eq!(c.call(nr::PIVOT_ROOT, &[a, b]), Ok(0));
    assert_eq!(c.stat(b"/inside").map(|_| ()), Err(Errno::ENOENT));
    // The covered bind went below `put_old` with the old root.
    assert_eq!(
        read_file(&mut c, b"/old/newroot/inside"),
        Ok(b"new".to_vec())
    );
    assert_eq!(read_file(&mut c, b"/old/src/f"), Ok(b"data".to_vec()));
    assert!(c.stat(b"/old/proc/self/fd").is_ok());
    // A descriptor of `/proc` reaches proc after the pivot.
    let status = c.str(b"self/status");
    assert!(
        c.call(
            nr::OPENAT,
            &[proc_fd as u64, status, u64::from(O_RDONLY), 0]
        )
        .is_ok()
    );
}

#[test]
fn a_bind_remount_of_the_cgroup2_line_that_keeps_it() {
    let mut c = world();
    let shown = MS_RDONLY | MS_NOSUID | MS_NODEV | MS_RELATIME;
    assert_eq!(remount(&mut c, b"/sys", shown), Ok(0));
    assert_eq!(remount(&mut c, b"/sys/fs/cgroup", shown | MS_NOEXEC), Ok(0));
    assert_eq!(
        remount(&mut c, b"/sys/fs/cgroup", (shown | MS_NOEXEC) & !MS_RDONLY),
        Err(Errno::EPERM)
    );
    assert_eq!(remount(&mut c, b"/sys/fs", shown), Err(Errno::EINVAL));
}

#[test]
fn a_tree_node_opened_through_its_bind_is_shown_at_that_bind() {
    let mut c = world();
    let link_of = |c: &mut Caller, fd: i32| {
        c.readlink(format!("/proc/self/fd/{fd}").as_bytes())
            .unwrap_or_else(|e| panic!("{e}"))
    };
    assert_eq!(
        mount(&mut c, b"/dev/null", b"/file", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let f = c
        .open(b"/file", crate::fs::types::O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(link_of(&mut c, f), b"/file");
    assert_eq!(
        mount(&mut c, b"/proc", b"/mnt/a", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    let s = c
        .open(b"/mnt/a/self/status", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let pid = c.ctx.process.id();
    assert_eq!(
        link_of(&mut c, s),
        format!("/mnt/a/{pid}/status").as_bytes()
    );
    let d = c
        .open(b"/mnt/a", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(link_of(&mut c, d), b"/mnt/a");
    assert_eq!(
        mount(&mut c, b"/mnt/a", b"/mnt/b", b"", u64::from(MS_MOVE), b""),
        Ok(0)
    );
    assert_eq!(link_of(&mut c, d), b"/mnt/b");
    let status = c.str(b"self/status");
    assert!(
        c.call(nr::OPENAT, &[d as u64, status, u64::from(O_RDONLY), 0])
            .is_ok()
    );
    let null = c
        .open(b"/dev/null", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(link_of(&mut c, null), b"/dev/null");
}

#[test]
fn a_path_open_of_a_mount_root_with_no_rights_asks_none() {
    let mut c = world();
    c.fs().dir(c.dev, b"zero", 0);
    c.fs().dir(c.dev, b"locked", 0o755);
    assert_eq!(
        mount(&mut c, b"/zero", b"/locked", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    c.become_user(1000, 1000);
    let path = crate::fs::types::O_PATH;
    assert!(c.open(b"/locked", path, 0).is_ok());
    assert!(c.open(b"/locked", path | O_DIRECTORY, 0).is_ok());
    assert_eq!(c.open(b"/locked", O_RDONLY, 0), Err(Errno::EACCES));
}

#[test]
fn an_open_that_would_create_a_file_that_is_there_below_a_read_only_bind() {
    let mut c = world();
    assert_eq!(
        mount(&mut c, b"/src", b"/mnt", b"", u64::from(MS_BIND), b""),
        Ok(0)
    );
    assert_eq!(remount(&mut c, b"/mnt", MS_RDONLY), Ok(0));
    let create = crate::fs::types::O_CREAT;
    assert!(c.open(b"/mnt/f", O_RDONLY | create, 0o644).is_ok());
    assert_eq!(
        c.open(b"/mnt/none", O_RDONLY | create, 0o644),
        Err(Errno::EROFS)
    );
}

#[test]
fn a_fresh_instance_needs_the_right_over_what_it_shows() {
    use crate::proc::clone::{CLONE_NEWIPC, CLONE_NEWNET, CLONE_NEWNS, CLONE_NEWUSER};
    let mut c = world();
    // Its mount namespace is its own; the network, the processes and the queues are not.
    let flags = CLONE_NEWUSER | CLONE_NEWNS;
    assert_eq!(c.call(nr::UNSHARE, &[flags]), Ok(0));
    let kept = u64::from(MS_NOSUID | MS_NODEV | MS_NOEXEC);
    for fs in [&b"proc"[..], b"sysfs", b"mqueue"] {
        assert_eq!(
            mount(&mut c, b"s", b"/mnt", fs, kept, b""),
            Err(Errno::EPERM),
            "{fs:?}"
        );
    }
    assert_eq!(c.call(nr::UNSHARE, &[CLONE_NEWNET | CLONE_NEWIPC]), Ok(0));
    for (fs, answer) in [
        (&b"sysfs"[..], Ok(0)),
        (b"mqueue", Ok(0)),
        (b"proc", Err(Errno::EPERM)),
    ] {
        assert_eq!(
            mount(&mut c, b"s", b"/mnt", fs, kept, b""),
            answer,
            "{fs:?}"
        );
    }
}

#[test]
fn a_fresh_sysfs_of_a_child_user_namespace_sees_past_a_mount_on_its_cgroup_place() {
    for (place, answer) in [
        (&b"/sys/fs/cgroup"[..], Ok(0)),
        (b"/sys/kernel", Err(Errno::EPERM)),
    ] {
        let mut c = world();
        assert_eq!(mount(&mut c, b"t", place, b"tmpfs", 0, b""), Ok(0));
        let flags = crate::proc::clone::CLONE_NEWUSER
            | crate::proc::clone::CLONE_NEWNS
            | crate::proc::clone::CLONE_NEWNET;
        assert_eq!(c.call(nr::UNSHARE, &[flags]), Ok(0));
        let kept = u64::from(MS_NOSUID | MS_NODEV | MS_NOEXEC);
        assert_eq!(
            mount(&mut c, b"s", b"/mnt", b"sysfs", kept, b""),
            answer,
            "{place:?}"
        );
    }
}
