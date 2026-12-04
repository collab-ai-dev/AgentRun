use super::*;
use crate::fs::types::{MNT_RDONLY, O_APPEND, O_PATH, O_RDONLY, O_RDWR, O_WRONLY};
use crate::sys::nr;
use crate::testhost::fs::Caller;

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"w", 0o777);
        fs.file(dev, b"w/a", b"aaaa", 0o666);
        fs.file(dev, b"w/b", b"bbbb", 0o666);
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/g", b"g", 0o644);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
    })
}

fn ioctl(c: &mut Caller, fd: i32, request: u32, arg: u64) -> SysResult<u64> {
    c.call(nr::IOCTL, &[fd as u64, u64::from(request), arg])
}

#[test]
fn the_flags_read_and_change_on_the_guest() {
    let mut c = world();
    let fd = c.open(b"/w/a", O_RDWR, 0).unwrap_or_else(|e| panic!("{e}"));
    let buf = c.bytes(&0x8_0000u32.to_ne_bytes());
    assert_eq!(ioctl(&mut c, fd, FS_IOC_SETFLAGS, buf), Ok(0));
    let out = c.alloc(8);
    assert_eq!(ioctl(&mut c, fd, FS_IOC_GETFLAGS, out), Ok(0));
    assert_eq!(c.read(out, 4), 0x8_0000u32.to_ne_bytes());
    // The immutable flag is the guest's EPERM, for root too.
    let imm = c.bytes(&0x10u32.to_ne_bytes());
    assert_eq!(ioctl(&mut c, fd, FS_IOC_SETFLAGS, imm), Err(Errno::EPERM));
    // fsxattr: 28 bytes each way.
    let mut x = [0u8; FSXATTR_SIZE];
    x[0] = 7;
    let xa = c.bytes(&x);
    assert_eq!(ioctl(&mut c, fd, FS_IOC_FSSETXATTR, xa), Ok(0));
    let xo = c.alloc(FSXATTR_SIZE);
    assert_eq!(ioctl(&mut c, fd, FS_IOC_FSGETXATTR, xo), Ok(0));
    assert_eq!(c.read(xo, FSXATTR_SIZE), x);
    // The argument is read before the read-only mount answers; a read-only mount refuses the
    // change, and the reads pass.
    let ro = c
        .open(b"/ro/g", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(ioctl(&mut c, ro, FS_IOC_SETFLAGS, top), Err(Errno::EFAULT));
    assert_eq!(ioctl(&mut c, ro, FS_IOC_SETFLAGS, buf), Err(Errno::EROFS));
    assert_eq!(ioctl(&mut c, ro, FS_IOC_FSSETXATTR, xa), Err(Errno::EROFS));
    assert_eq!(ioctl(&mut c, ro, FS_IOC_GETFLAGS, out), Ok(0));
    // An O_PATH descriptor answers EBADF to every request.
    let p = c.open(b"/w/a", O_PATH, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, p, FS_IOC_GETFLAGS, out), Err(Errno::EBADF));
}

#[test]
fn an_extent_map_keeps_the_callers_count() {
    let mut c = world();
    let fd = c
        .open(b"/w/a", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut head = [0u8; FIEMAP_HEADER];
    head[8..16].copy_from_slice(&u64::MAX.to_ne_bytes());
    head[24..28].copy_from_slice(&1000u32.to_ne_bytes());
    let arg = c.alloc(FIEMAP_HEADER + 1000 * FIEMAP_EXTENT);
    c.ctx
        .space
        .write(arg, &head)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, fd, FS_IOC_FIEMAP, arg), Ok(0));
    let back = c.read(arg, FIEMAP_HEADER + FIEMAP_EXTENT);
    assert_eq!(u32::from_ne_bytes(back[20..24].try_into().unwrap()), 1);
    assert_eq!(u32::from_ne_bytes(back[24..28].try_into().unwrap()), 1000);
    assert_eq!(
        u64::from_ne_bytes(
            back[FIEMAP_HEADER + 16..FIEMAP_HEADER + 24]
                .try_into()
                .unwrap()
        ),
        4096
    );
    // A count past the bound.
    head[24..28].copy_from_slice(&(FIEMAP_MAX_EXTENTS + 1).to_ne_bytes());
    c.ctx
        .space
        .write(arg, &head)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, fd, FS_IOC_FIEMAP, arg), Err(Errno::EINVAL));
    // A directory takes no extent map.
    let dir = c.open(b"/w", O_RDONLY, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, dir, FS_IOC_FIEMAP, arg), Err(Errno::ENOTTY));
}

#[test]
fn a_clone_makes_the_kernels_checks_then_is_not_supported() {
    let mut c = world();
    let a = c
        .open(b"/w/a", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let b = c
        .open(b"/w/b", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, b, FICLONE, a as u64), Err(Errno::EOPNOTSUPP));
    assert_eq!(ioctl(&mut c, b, FICLONE, 999), Err(Errno::EBADF));
    // The source must read and the destination write, with no append.
    assert_eq!(ioctl(&mut c, a, FICLONE, b as u64), Err(Errno::EBADF));
    let app = c
        .open(b"/w/b", O_WRONLY | O_APPEND, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, app, FICLONE, a as u64), Err(Errno::EBADF));
    let dir = c.open(b"/w", O_RDONLY, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, b, FICLONE, dir as u64), Err(Errno::EISDIR));
    // A range: its 32 bytes read whole.
    let mut r = [0u8; 32];
    r[..8].copy_from_slice(&i64::from(a).to_ne_bytes());
    let range = c.bytes(&r);
    assert_eq!(
        ioctl(&mut c, b, FICLONERANGE, range),
        Err(Errno::EOPNOTSUPP)
    );
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(ioctl(&mut c, b, FICLONERANGE, top), Err(Errno::EFAULT));
    // A source of the sentry's trees is of another filesystem.
    let proc = crate::testhost::io::open_tree(
        &mut c.ctx,
        crate::fs::trees::Tree::Proc,
        b"/version",
        O_RDONLY,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, b, FICLONE, proc as u64), Err(Errno::EXDEV));
}

#[test]
fn a_dedupe_checks_its_size_and_fields() {
    let mut c = world();
    let a = c
        .open(b"/w/a", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut req = vec![0u8; 24 + 32];
    req[16..18].copy_from_slice(&1u16.to_ne_bytes());
    let arg = c.bytes(&req);
    assert_eq!(ioctl(&mut c, a, FIDEDUPERANGE, arg), Err(Errno::EOPNOTSUPP));
    // A reserved field.
    req[20] = 1;
    let arg = c.bytes(&req);
    assert_eq!(ioctl(&mut c, a, FIDEDUPERANGE, arg), Err(Errno::EINVAL));
    // More than a page of request.
    let mut big = vec![0u8; 24];
    big[16..18].copy_from_slice(&200u16.to_ne_bytes());
    let arg = c.bytes(&big);
    assert_eq!(ioctl(&mut c, a, FIDEDUPERANGE, arg), Err(Errno::ENOMEM));
    // A source not open for reading.
    let w = c
        .open(b"/w/b", O_WRONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    req[20] = 0;
    let arg = c.bytes(&req);
    assert_eq!(ioctl(&mut c, w, FIDEDUPERANGE, arg), Err(Errno::EINVAL));
    let dir = c.open(b"/w", O_RDONLY, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ioctl(&mut c, dir, FIDEDUPERANGE, arg), Err(Errno::EISDIR));
}
