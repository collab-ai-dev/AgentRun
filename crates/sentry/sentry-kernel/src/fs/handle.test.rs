use super::*;
use crate::fs::types::{MNT_RDONLY, O_PATH, O_RDONLY};
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"etc", 0o755);
        fs.file(dev, b"etc/f", b"data", 0o644);
        fs.link(dev, b"etc/l", b"f");
        fs.dir(dev, b"data", 0o755);
        fs.file(dev, b"data/g", b"g", 0o644);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
    })
}

/// A `struct file_handle` with room for `room` bytes.
fn handle_room(c: &mut Caller, room: u32) -> u64 {
    let mut b = room.to_ne_bytes().to_vec();
    b.extend_from_slice(&[0u8; 4 + 128]);
    c.bytes(&b)
}

fn view_mount(c: &mut Caller, path: &[u8]) -> u64 {
    let state = crate::fs::fs_state(&mut c.ctx);
    state
        .view
        .holder(path)
        .unwrap_or_else(|e| panic!("{e}"))
        .mount
        .id
}

#[test]
fn a_handle_carries_the_view_mounts_id() {
    let mut c = world();
    let (p, h, id) = (c.str(b"/ro/g"), handle_room(&mut c, 128), c.alloc(8));
    let at = (-100i64) as u64;
    assert_eq!(c.call(nr::NAME_TO_HANDLE_AT, &[at, p, h, id, 0]), Ok(0));
    let mount = view_mount(&mut c, b"/ro/g");
    let got = c.read(id, 4);
    assert_eq!(
        i32::from_ne_bytes([got[0], got[1], got[2], got[3]]) as u64,
        mount
    );
    let head = c.read(h, 16);
    assert_eq!(u32::from_ne_bytes([head[0], head[1], head[2], head[3]]), 8);
    assert_eq!(i32::from_ne_bytes([head[4], head[5], head[6], head[7]]), 1);
    // The unique form writes 64 bits.
    let id64 = c.alloc(8);
    assert_eq!(
        c.call(
            nr::NAME_TO_HANDLE_AT,
            &[at, p, h, id64, u64::from(AT_HANDLE_MNT_ID_UNIQUE)]
        ),
        Ok(0)
    );
    let got = c.read(id64, 8);
    assert_eq!(u64::from_ne_bytes(got.try_into().unwrap_or([0; 8])), mount);
}

#[test]
fn a_short_room_answers_eoverflow_with_the_size_and_the_mount() {
    let mut c = world();
    let (p, h, id) = (c.str(b"/etc/f"), handle_room(&mut c, 4), c.alloc(8));
    let at = (-100i64) as u64;
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, p, h, id, 0]),
        Err(Errno::EOVERFLOW)
    );
    let head = c.read(h, 8);
    assert_eq!(u32::from_ne_bytes([head[0], head[1], head[2], head[3]]), 8);
    let mount = view_mount(&mut c, b"/etc/f");
    let got = c.read(id, 4);
    assert_eq!(
        i32::from_ne_bytes([got[0], got[1], got[2], got[3]]) as u64,
        mount
    );
}

#[test]
fn name_to_handle_checks_in_the_kernels_order() {
    let mut c = world();
    let at = (-100i64) as u64;
    let (h, id) = (handle_room(&mut c, 129), c.alloc(8));
    let none = c.str(b"/etc/none");
    // A bad flag first.
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, none, h, id, 0x8000]),
        Err(Errno::EINVAL)
    );
    // The lookup before the room.
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, none, h, id, 0]),
        Err(Errno::ENOENT)
    );
    // An object of the sentry's trees before the room.
    let proc = c.str(b"/proc");
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, proc, h, id, 0]),
        Err(Errno::EOPNOTSUPP)
    );
    let f = c.str(b"/etc/f");
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, f, h, id, 0]),
        Err(Errno::EINVAL)
    );
    // An empty path needs AT_EMPTY_PATH, and then names the descriptor's file.
    let empty = c.str(b"");
    let h = handle_room(&mut c, 128);
    assert_eq!(
        c.call(nr::NAME_TO_HANDLE_AT, &[at, empty, h, id, 0]),
        Err(Errno::ENOENT)
    );
    let fd = c
        .open(b"/etc/f", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(
            nr::NAME_TO_HANDLE_AT,
            &[fd as u64, empty, h, id, u64::from(AT_EMPTY_PATH)]
        ),
        Ok(0)
    );
}

#[test]
fn a_link_is_followed_only_when_asked() {
    let mut c = world();
    let at = (-100i64) as u64;
    let (p, h, id) = (c.str(b"/etc/l"), handle_room(&mut c, 128), c.alloc(8));
    assert_eq!(c.call(nr::NAME_TO_HANDLE_AT, &[at, p, h, id, 0]), Ok(0));
    let link_ino = c.read(h + 8, 8);
    assert_eq!(
        c.call(
            nr::NAME_TO_HANDLE_AT,
            &[at, p, h, id, u64::from(AT_SYMLINK_FOLLOW)]
        ),
        Ok(0)
    );
    let file_ino = c.read(h + 8, 8);
    assert_ne!(link_ino, file_ino);
    let st = c.stat(b"/etc/f").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(file_ino, st.ino.to_ne_bytes().to_vec());
}

#[test]
fn open_by_handle_checks_its_descriptor_then_refuses() {
    let mut c = world();
    let h = handle_room(&mut c, 128);
    assert_eq!(
        c.call(nr::OPEN_BY_HANDLE_AT, &[(-100i64) as u64, h, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        c.call(nr::OPEN_BY_HANDLE_AT, &[999, h, 0]),
        Err(Errno::EBADF)
    );
    let opath = c.open(b"/etc", O_PATH, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::OPEN_BY_HANDLE_AT, &[opath as u64, h, 0]),
        Err(Errno::EBADF)
    );
    let dir = c
        .open(b"/etc", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        c.call(nr::OPEN_BY_HANDLE_AT, &[dir as u64, h, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn sync_reaches_each_mount_once_and_syncfs_refuses_o_path() {
    let mut c = world();
    c.fs().clear_log();
    assert_eq!(c.call(nr::SYNC, &[]), Ok(0));
    let synced: Vec<i32> = c
        .fs()
        .log()
        .iter()
        .filter_map(|e| match e {
            FsLog::Syncfs(fd) => Some(*fd),
            _ => None,
        })
        .collect();
    // The two real mounts of the view; the trees ask nothing.
    assert_eq!(synced.len(), 2);
    let fd = c
        .open(b"/etc/f", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::SYNCFS, &[fd as u64]), Ok(0));
    let opath = c
        .open(b"/etc/f", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::SYNCFS, &[opath as u64]), Err(Errno::EBADF));
    assert_eq!(c.call(nr::SYNCFS, &[999]), Err(Errno::EBADF));
    // A pipe's descriptor reaches the guest too.
    let (r, _w) = crate::testhost::io::make_pipe(&mut c.ctx, 0);
    assert_eq!(c.call(nr::SYNCFS, &[r as u64]), Ok(0));
}
