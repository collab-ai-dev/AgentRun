use super::*;
use crate::fs::types::{MNT_RDONLY, O_PATH, O_RDONLY, O_WRONLY};
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/f", b"data", 0o644);
        fs.link(dev, b"etc/l", b"f");
        fs.node(dev, b"etc/fifo", crate::fs::types::S_IFIFO | 0o644);
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/g", b"g", 0o644);
        fs.dir(dev, b"secret", 0o700);
        fs.file(dev, b"secret/s", b"s", 0o600);
        fs.dir(dev, b"w", 0o777);
        fs.link(dev, b"w/into_ro", b"../ro/g");
        fs.set_xattr(dev, b"etc/f", b"user.a", b"1");
        fs.set_xattr(dev, b"etc/f", b"security.capability", b"cap");
        fs.set_xattr(dev, b"etc/f", b"trusted.t", b"t");
        fs.set_xattr(dev, b"etc/f", b"system.posix_acl_access", b"acl");
        fs.set_xattr(dev, b"etc/f", b"system.nfs4_acl", b"nfs");
        fs.set_xattr(dev, b"etc/l", b"user.onlink", b"x");
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
    })
}

fn get(c: &mut Caller, nr: u32, path: &[u8], name: &[u8], size: u64) -> SysResult<Vec<u8>> {
    let (p, n) = (c.str(path), c.str(name));
    let buf = c.alloc(size.max(1) as usize);
    let got = c.call(nr, &[p, n, buf, size])?;
    if size == 0 {
        return Ok(got.to_ne_bytes().to_vec());
    }
    Ok(c.read(buf, got as usize))
}

fn set(
    c: &mut Caller,
    nr: u32,
    path: &[u8],
    name: &[u8],
    value: &[u8],
    flags: u64,
) -> SysResult<u64> {
    let (p, n, v) = (c.str(path), c.str(name), c.bytes(value));
    c.call(nr, &[p, n, v, value.len() as u64, flags])
}

fn list(c: &mut Caller, nr: u32, path: &[u8], size: u64) -> SysResult<Vec<u8>> {
    let p = c.str(path);
    let buf = c.alloc(size.max(1) as usize);
    let got = c.call(nr, &[p, buf, size])?;
    if size == 0 {
        return Ok(got.to_ne_bytes().to_vec());
    }
    Ok(c.read(buf, got as usize))
}

fn remove(c: &mut Caller, nr: u32, path: &[u8], name: &[u8]) -> SysResult<u64> {
    let (p, n) = (c.str(path), c.str(name));
    c.call(nr, &[p, n])
}

#[test]
fn names_fall_in_their_classes() {
    assert_eq!(class(b"user.x"), Class::User);
    assert_eq!(class(b"system.posix_acl_access"), Class::Acl);
    assert_eq!(class(b"system.posix_acl_default"), Class::Acl);
    assert_eq!(class(b"system.sockprotoname"), Class::SockProto);
    assert_eq!(class(b"system.nfs4_acl"), Class::System);
    assert_eq!(class(b"security.capability"), Class::Security);
    assert_eq!(class(b"trusted.overlay.opaque"), Class::Trusted);
    assert_eq!(class(b"btrfs.compression"), Class::Unknown);
    assert_eq!(class(b"user"), Class::Unknown);
    assert!(Class::User.allowed() && Class::Acl.allowed() && Class::SockProto.allowed());
    assert!(!Class::Security.allowed() && !Class::System.allowed());
    assert_eq!(
        filter_list(
            b"user.a\0security.selinux\0system.posix_acl_access\0trusted.x\0system.nfs4_acl\0"
        ),
        b"user.a\0system.posix_acl_access\0".to_vec()
    );
}

#[test]
fn a_get_reaches_the_guest_for_an_allowed_name_alone() {
    let mut c = world();
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"user.a", 16),
        Ok(b"1".to_vec())
    );
    assert_eq!(
        get(
            &mut c,
            nr::GETXATTR,
            b"/etc/f",
            b"system.posix_acl_access",
            16
        ),
        Ok(b"acl".to_vec())
    );
    // A size of 0 asks the length.
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"user.a", 0),
        Ok(1u64.to_ne_bytes().to_vec())
    );
    // Hidden names: file capabilities and trusted names read as absent, and no request carries
    // their name to the guest.
    c.fs().clear_log();
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"security.capability", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"trusted.t", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"system.nfs4_acl", 16),
        Err(Errno::EOPNOTSUPP)
    );
    assert!(c.fs().log().iter().all(|e| !matches!(e, FsLog::Xattr(..))));
    // The lookup's error comes before a hidden name's answer.
    assert_eq!(
        get(
            &mut c,
            nr::GETXATTR,
            b"/etc/none",
            b"security.capability",
            16
        ),
        Err(Errno::ENOENT)
    );
    // A name of no known prefix asks the read right first.
    c.become_user(1000, 1000);
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"foo.bar", 16),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/secret/s", b"foo.bar", 16),
        Err(Errno::EACCES)
    );
}

#[test]
fn the_name_is_read_before_the_path() {
    let mut c = world();
    // An empty name, or one past 255 bytes, answers ERANGE before the lookup.
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/none", b"", 16),
        Err(Errno::ERANGE)
    );
    let long = vec![b'u'; 256];
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/none", &long, 16),
        Err(Errno::ERANGE)
    );
    let just = [b"user.".as_slice(), &[b'x'; 250]].concat();
    assert_eq!(just.len(), 255);
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", &just, 16),
        Err(Errno::ENODATA)
    );
    // A name the caller cannot read faults.
    let p = c.str(b"/etc/f");
    let buf = c.alloc(16);
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(c.call(nr::GETXATTR, &[p, top, buf, 16]), Err(Errno::EFAULT));
    // An empty path answers ENOENT once the name is good.
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"", b"user.a", 16),
        Err(Errno::ENOENT)
    );
}

#[test]
fn getxattr_follows_a_link_and_lgetxattr_reads_the_link() {
    let mut c = world();
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/l", b"user.a", 16),
        Ok(b"1".to_vec())
    );
    // The link's own names: a `user.*` name of a link is the guest's ENODATA.
    assert_eq!(
        get(&mut c, nr::LGETXATTR, b"/etc/l", b"user.a", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/fifo", b"user.a", 16),
        Err(Errno::ENODATA)
    );
    // A value larger than the room is the guest's ERANGE.
    let (p, n) = (c.str(b"/etc/f"), c.str(b"system.posix_acl_access"));
    let buf = c.alloc(4);
    assert_eq!(c.call(nr::GETXATTR, &[p, n, buf, 2]), Err(Errno::ERANGE));
}

#[test]
fn a_change_takes_the_kernels_order() {
    let mut c = world();
    // Flags, then the name, then the value's size, before the path.
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/none", b"user.x", b"v", 4),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/none", b"", b"v", 0),
        Err(Errno::ERANGE)
    );
    let (p, n) = (c.str(b"/none"), c.str(b"user.x"));
    assert_eq!(
        c.call(nr::SETXATTR, &[p, n, 0x1000, 65_537, 0]),
        Err(Errno::E2BIG)
    );
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(c.call(nr::SETXATTR, &[p, n, top, 8, 0]), Err(Errno::EFAULT));
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/none", b"user.x", b"v", 0),
        Err(Errno::ENOENT)
    );
    // A set reaches the guest and is read back; create and replace keep their rules.
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/etc/f", b"user.b", b"two", 0),
        Ok(0)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/f", b"user.b", 8),
        Ok(b"two".to_vec())
    );
    assert_eq!(
        set(
            &mut c,
            nr::SETXATTR,
            b"/etc/f",
            b"user.b",
            b"3",
            u64::from(XATTR_CREATE)
        ),
        Err(Errno::EEXIST)
    );
    assert_eq!(
        set(
            &mut c,
            nr::SETXATTR,
            b"/etc/f",
            b"user.c",
            b"3",
            u64::from(XATTR_REPLACE)
        ),
        Err(Errno::ENODATA)
    );
    // Hidden names: setcap fails; another system name is not supported.
    assert_eq!(
        set(
            &mut c,
            nr::SETXATTR,
            b"/etc/f",
            b"security.capability",
            b"c",
            0
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/etc/f", b"trusted.t", b"c", 0),
        Err(Errno::EPERM)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/etc/f", b"system.nfs4_acl", b"c", 0),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/etc/f", b"foo.bar", b"c", 0),
        Err(Errno::EOPNOTSUPP)
    );
    // lsetxattr of `user.*` on a link is the guest's EPERM.
    assert_eq!(
        set(&mut c, nr::LSETXATTR, b"/etc/l", b"user.x", b"c", 0),
        Err(Errno::EPERM)
    );
    assert_eq!(
        c.fs().xattrs(c.dev, b"etc/f").get(b"user.b".as_slice()),
        Some(&b"two".to_vec())
    );
}

#[test]
fn a_read_only_view_mount_refuses_a_change_after_the_lookup() {
    let mut c = world();
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/ro/none", b"user.x", b"v", 0),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/ro/g", b"user.x", b"v", 0),
        Err(Errno::EROFS)
    );
    assert_eq!(
        set(
            &mut c,
            nr::SETXATTR,
            b"/ro/g",
            b"security.capability",
            b"v",
            0
        ),
        Err(Errno::EROFS)
    );
    assert_eq!(
        remove(&mut c, nr::REMOVEXATTR, b"/ro/g", b"user.x"),
        Err(Errno::EROFS)
    );
    // A link in a writable mount into the read-only bind meets the bind's mount.
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/w/into_ro", b"user.x", b"v", 0),
        Err(Errno::EROFS)
    );
    // A descriptor reads the mount its open went through.
    let fd = c
        .open(b"/ro/g", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (n, v) = (c.str(b"user.x"), c.bytes(b"v"));
    assert_eq!(
        c.call(nr::FSETXATTR, &[fd as u64, n, v, 1, 0]),
        Err(Errno::EROFS)
    );
    assert_eq!(c.call(nr::FREMOVEXATTR, &[fd as u64, n]), Err(Errno::EROFS));
}

#[test]
fn a_list_leaves_hidden_names_out_and_counts_the_rest() {
    let mut c = world();
    let all = list(&mut c, nr::LISTXATTR, b"/etc/f", 256).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(all, b"system.posix_acl_access\0user.a\0".to_vec());
    // A size of 0 answers the filtered length, and the filtered size decides ERANGE.
    assert_eq!(
        list(&mut c, nr::LISTXATTR, b"/etc/f", 0),
        Ok((all.len() as u64).to_ne_bytes().to_vec())
    );
    assert_eq!(
        list(&mut c, nr::LISTXATTR, b"/etc/f", all.len() as u64),
        Ok(all.clone())
    );
    assert_eq!(
        list(&mut c, nr::LISTXATTR, b"/etc/f", all.len() as u64 - 1),
        Err(Errno::ERANGE)
    );
    // llistxattr lists the link's own names.
    assert_eq!(
        list(&mut c, nr::LLISTXATTR, b"/etc/l", 64),
        Ok(b"user.onlink\0".to_vec())
    );
    assert_eq!(list(&mut c, nr::LISTXATTR, b"/etc/l", 64), Ok(all.clone()));
    // A list of a descriptor.
    let fd = c
        .open(b"/etc/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let buf = c.alloc(256);
    let n = c
        .call(nr::FLISTXATTR, &[fd as u64, buf, 256])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.read(buf, n as usize), all);
}

#[test]
fn a_long_list_takes_the_second_buffer() {
    let mut c = Caller::new(|fs, dev| {
        fs.file(dev, b"f", b"", 0o644);
        for i in 0..40 {
            fs.set_xattr(
                dev,
                b"f",
                format!("user.name_number_{i:03}").as_bytes(),
                b"v",
            );
            fs.set_xattr(
                dev,
                b"f",
                format!("security.hidden_{i:03}").as_bytes(),
                b"v",
            );
        }
    });
    let got = list(&mut c, nr::LISTXATTR, b"/f", 4096).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(got.len(), 40 * "user.name_number_000\0".len());
    assert!(
        got.split(|&b| b == 0)
            .filter(|n| !n.is_empty())
            .all(|n| n.starts_with(b"user."))
    );
}

#[test]
fn a_removal_reaches_the_guest_for_an_allowed_name() {
    let mut c = world();
    assert_eq!(remove(&mut c, nr::REMOVEXATTR, b"/etc/f", b"user.a"), Ok(0));
    assert_eq!(
        remove(&mut c, nr::REMOVEXATTR, b"/etc/f", b"user.a"),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        remove(&mut c, nr::REMOVEXATTR, b"/etc/f", b"security.capability"),
        Err(Errno::EPERM)
    );
    assert_eq!(
        remove(&mut c, nr::REMOVEXATTR, b"/etc/f", b"system.nfs4_acl"),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        remove(&mut c, nr::REMOVEXATTR, b"/etc/f", b""),
        Err(Errno::ERANGE)
    );
    // The hidden name stays.
    assert!(
        c.fs()
            .xattrs(c.dev, b"etc/f")
            .contains_key(b"security.capability".as_slice())
    );
}

#[test]
fn the_descriptor_forms_read_the_name_first_and_refuse_o_path() {
    let mut c = world();
    let fd = c
        .open(b"/etc/f", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (n, buf) = (c.str(b"user.a"), c.alloc(16));
    // The name answers before the descriptor.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        c.call(nr::FGETXATTR, &[fd as u64, top, buf, 16]),
        Err(Errno::EFAULT)
    );
    assert_eq!(c.call(nr::FGETXATTR, &[999, n, buf, 16]), Err(Errno::EBADF));
    assert_eq!(
        c.call(nr::FGETXATTR, &[fd as u64, n, buf, 16]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        c.call(nr::FLISTXATTR, &[fd as u64, buf, 16]),
        Err(Errno::EBADF)
    );
    let v = c.bytes(b"v");
    assert_eq!(
        c.call(nr::FSETXATTR, &[fd as u64, n, v, 1, 0]),
        Err(Errno::EBADF)
    );
    assert_eq!(c.call(nr::FREMOVEXATTR, &[fd as u64, n]), Err(Errno::EBADF));
    // A descriptor that reads reaches the guest through itself, not through its link.
    let fd = c
        .open(b"/etc/f", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    c.fs().clear_log();
    assert_eq!(c.call(nr::FGETXATTR, &[fd as u64, n, buf, 16]), Ok(1));
    assert!(
        c.fs()
            .log()
            .iter()
            .any(|e| matches!(e, FsLog::Xattr(_, false, name) if name == b"user.a"))
    );
    let cap = c.str(b"security.capability");
    assert_eq!(
        c.call(nr::FGETXATTR, &[fd as u64, cap, buf, 16]),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        c.call(nr::FSETXATTR, &[fd as u64, cap, v, 1, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn a_descriptor_of_no_disk_hides_security_names_as_unsupported() {
    let mut c = world();
    let (r, _w) = crate::testhost::io::make_pipe(&mut c.ctx, 0);
    let buf = c.alloc(16);
    let sec = c.str(b"security.selinux");
    let trusted = c.str(b"trusted.t");
    assert_eq!(
        c.call(nr::FGETXATTR, &[r as u64, sec, buf, 16]),
        Err(Errno::EOPNOTSUPP)
    );
    // Root holds CAP_SYS_ADMIN: a trusted name finds no handler either.
    assert_eq!(
        c.call(nr::FGETXATTR, &[r as u64, trusted, buf, 16]),
        Err(Errno::EOPNOTSUPP)
    );
    c.become_user(1000, 1000);
    assert_eq!(
        c.call(nr::FGETXATTR, &[r as u64, trusted, buf, 16]),
        Err(Errno::ENODATA)
    );
}

#[test]
fn objects_of_the_sentry_hold_no_name() {
    let mut c = world();
    // /proc keeps no name; /dev keeps the kinds of a tmpfs; a node that is no regular file or
    // directory has no `user.*` names.
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/proc", b"security.selinux", 16),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/dev", b"security.selinux", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/dev", b"user.x", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(
            &mut c,
            nr::GETXATTR,
            b"/dev",
            b"system.posix_acl_access",
            16
        ),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        get(
            &mut c,
            nr::GETXATTR,
            b"/sys",
            b"system.posix_acl_access",
            16
        ),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/proc/none", b"user.x", 16),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, b"/dev", b"user.x", b"v", 0),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(list(&mut c, nr::LISTXATTR, b"/proc", 16), Ok(Vec::new()));
    // Without CAP_SYS_ADMIN a trusted name reads as absent.
    c.become_user(1000, 1000);
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/proc", b"trusted.x", 16),
        Err(Errno::ENODATA)
    );
}

#[test]
fn sentry_rules_by_node() {
    let file = Stat {
        mode: crate::fs::types::S_IFREG | 0o644,
        ..Stat::default()
    };
    let chr = Stat {
        mode: crate::fs::types::S_IFCHR | 0o666,
        ..Stat::default()
    };
    assert_eq!(sentry_change(&chr, Class::User), Errno::EPERM);
    assert_eq!(sentry_change(&file, Class::User), Errno::EOPNOTSUPP);
    assert_eq!(sentry_change(&file, Class::Security), Errno::EOPNOTSUPP);
    assert!(tree_keeps(Some(Tree::Dev), &chr, Class::Acl));
    assert!(!tree_keeps(Some(Tree::Sys), &chr, Class::Acl));
    assert!(tree_keeps(Some(Tree::Sys), &chr, Class::User));
    assert!(!tree_keeps(Some(Tree::Proc), &chr, Class::Security));
    assert!(!tree_keeps(None, &chr, Class::Security));
    // A node of a devpts instance keeps no name, whichever tree shows it.
    let pts = Stat {
        dev: crate::pseudo::trees::pts_identity(0, 0).0,
        ..chr
    };
    assert!(crate::pseudo::trees::is_devpts(pts.dev));
    assert!(!tree_keeps(Some(Tree::Dev), &pts, Class::Acl));
    assert!(!tree_keeps(Some(Tree::Dev), &pts, Class::User));
}

#[test]
fn a_followed_descriptors_link_reads_the_names_of_its_file() {
    let mut c = world();
    let f = c
        .open(b"/etc/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let link = format!("/proc/self/fd/{f}");
    assert_eq!(
        get(&mut c, nr::GETXATTR, link.as_bytes(), b"user.a", 16),
        Ok(b"1".to_vec())
    );
    let of_link = list(&mut c, nr::LISTXATTR, link.as_bytes(), 256);
    let of_file = list(&mut c, nr::LISTXATTR, b"/etc/f", 256);
    assert_eq!(of_link, of_file);
    assert!(of_file.is_ok_and(|l| !l.is_empty()));
}

#[test]
fn the_calls_through_a_followed_descriptors_link_act_on_its_file_and_agree() {
    let mut c = world();
    let f = c
        .open(b"/etc/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let g = c
        .open(b"/ro/g", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    // The file's name goes: the link still leads to it, as Linux's does.
    assert_eq!(c.two_paths(nr::RENAME, b"/etc/f", b"/etc/moved"), Ok(0));
    // The `l` forms act on the link itself, as Linux's: no value, no change of a user name, no
    // names.
    let flink = format!("/proc/self/fd/{f}");
    let flink = flink.as_bytes();
    assert_eq!(
        get(&mut c, nr::LGETXATTR, flink, b"user.a", 16),
        Err(Errno::ENODATA)
    );
    assert_eq!(
        set(&mut c, nr::LSETXATTR, flink, b"user.b", b"2", 0),
        Err(Errno::EPERM)
    );
    assert_eq!(list(&mut c, nr::LLISTXATTR, flink, 256), Ok(Vec::new()));
    // `/proc` read-only: a change through the link is the file's, on the file's own mount.
    let t = c.str(b"/proc");
    let ro = crate::fs::mount::MS_REMOUNT | crate::fs::mount::MS_BIND | crate::fs::mount::MS_RDONLY;
    assert_eq!(c.call(nr::MOUNT, &[0, t, 0, u64::from(ro), 0]), Ok(0));
    let link = format!("/proc/self/fd/{f}");
    let link = link.as_bytes();
    assert_eq!(set(&mut c, nr::SETXATTR, link, b"user.b", b"2", 0), Ok(0));
    assert_eq!(
        get(&mut c, nr::GETXATTR, link, b"user.b", 16),
        Ok(b"2".to_vec())
    );
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/moved", b"user.b", 16),
        Ok(b"2".to_vec())
    );
    let of_link = list(&mut c, nr::LISTXATTR, link, 256);
    assert_eq!(of_link, list(&mut c, nr::LISTXATTR, b"/etc/moved", 256));
    let buf = c.alloc(256);
    let n = c
        .call(nr::FLISTXATTR, &[f as u64, buf, 256])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(of_link, Ok(c.read(buf, n as usize)));
    assert!(of_link.is_ok_and(|l| l.windows(7).any(|w| w == b"user.b\0")));
    assert_eq!(remove(&mut c, nr::REMOVEXATTR, link, b"user.b"), Ok(0));
    assert_eq!(
        get(&mut c, nr::GETXATTR, b"/etc/moved", b"user.b", 16),
        Err(Errno::ENODATA)
    );
    // A file opened on a read-only mount refuses the change, through its link too.
    let glink = format!("/proc/self/fd/{g}");
    assert_eq!(
        set(&mut c, nr::SETXATTR, glink.as_bytes(), b"user.b", b"2", 0),
        Err(Errno::EROFS)
    );
    // A closed descriptor: no link to follow, for each of the three.
    assert_eq!(c.call(nr::CLOSE, &[f as u64]), Ok(0));
    assert_eq!(
        get(&mut c, nr::GETXATTR, link, b"user.a", 16),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        set(&mut c, nr::SETXATTR, link, b"user.b", b"2", 0),
        Err(Errno::ENOENT)
    );
    assert_eq!(list(&mut c, nr::LISTXATTR, link, 256), Err(Errno::ENOENT));
}

#[test]
fn the_calls_through_a_followed_pipes_link_answer_as_the_descriptors_own() {
    let mut c = world();
    let fds = c.alloc(8);
    assert_eq!(c.call(nr::PIPE2, &[fds, 0]), Ok(0));
    let b = c.read(fds, 8);
    let r = i32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    let link = format!("/proc/self/fd/{r}");
    let link = link.as_bytes();
    // Each of the three goes to the pipe itself, as the `f` form does: what the guest kernel
    // answers for a pipe is Linux's own.
    let n = c.str(b"user.a");
    let buf = c.alloc(16);
    let fget = c.call(nr::FGETXATTR, &[r as u64, n, buf, 16]);
    assert_eq!(
        get(&mut c, nr::GETXATTR, link, b"user.a", 16).map(|v| v.len() as u64),
        fget
    );
    let v = c.bytes(b"1");
    let fset = c.call(nr::FSETXATTR, &[r as u64, n, v, 1, 0]);
    assert_eq!(set(&mut c, nr::SETXATTR, link, b"user.a", b"1", 0), fset);
    let flist = c.call(nr::FLISTXATTR, &[r as u64, buf, 16]);
    assert_eq!(
        list(&mut c, nr::LISTXATTR, link, 16).map(|l| l.len() as u64),
        flist
    );
}
