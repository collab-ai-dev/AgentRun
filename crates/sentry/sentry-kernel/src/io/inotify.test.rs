use super::*;
use crate::testhost::io::{call, inotify_event, io_world, make_pipe, peek};

#[test]
fn an_instance_and_its_checks() {
    let (_world, mut ctx) = io_world();
    assert_eq!(call(&mut ctx, nr::INOTIFY_INIT1, &[1]), Err(Errno::EINVAL));
    let fd = call(&mut ctx, nr::INOTIFY_INIT1, &[u64::from(IN_NONBLOCK)]).unwrap();
    let (r, _w) = make_pipe(&mut ctx, 0);
    // The mask comes before the descriptor.
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_ADD_WATCH, &[999, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_ADD_WATCH, &[999, 0, 0x0800_0000]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_ADD_WATCH, &[999, 0, 1]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_ADD_WATCH, &[r as u64, 0, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::INOTIFY_ADD_WATCH,
            &[fd, 0, u64::from(1 | IN_MASK_ADD | IN_MASK_CREATE)]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_RM_WATCH, &[r as u64, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::INOTIFY_RM_WATCH, &[fd, 7]),
        Err(Errno::EINVAL)
    );
    // Events read in pieces; it opens read-only, so a write is `EBADF`.
    let raw = crate::io::file::lookup(&mut ctx, fd as i32)
        .unwrap()
        .raw()
        .unwrap();
    inotify_event(raw, 1, 2);
    assert_eq!(call(&mut ctx, nr::READ, &[fd, 0x9000, 64]), Ok(16));
    assert_eq!(peek(&ctx, 0x9000, 8)[..4], 1i32.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::READ, &[fd, 0x9000, 64]),
        Err(Errno::EAGAIN)
    );
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[fd, 0x9000, 1]),
        Err(Errno::EBADF)
    );
}

#[test]
fn a_proc_node_is_watched_through_its_mirror() {
    use crate::testhost::io::MirrorLog;
    let mut c = crate::testhost::fs::Caller::with_binds(|fs, dev| {
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
    });
    let ifd = c.call(nr::INOTIFY_INIT1, &[0]).unwrap();
    let path = c.str(b"/proc/self/status");
    let wd = c.call(nr::INOTIFY_ADD_WATCH, &[ifd, path, 0x2]).unwrap();
    assert!(c.ctx.kernel.io.mirrors.any());
    // `self` is named by the caller's ID.
    let status = format!("/proc/{}/status", c.ctx.process.id()).into_bytes();
    let log = c.host().io.mirrors.lock().unwrap().clone();
    assert_eq!(log, [MirrorLog::Made(status.clone(), None)]);
    // An open of the node opens its mirror beside it.
    let f = c.open(b"/proc/self/status", 0, 0).unwrap();
    let log = c.host().io.mirrors.lock().unwrap().clone();
    assert_eq!(log[1], MirrorLog::Opened(status.clone(), 0));
    let _ = f;
    // A directory's mirror holds its entries.
    let dir = c.str(b"/proc/sys/fs");
    c.call(nr::INOTIFY_ADD_WATCH, &[ifd, dir, 0x2]).unwrap();
    let log = c.host().io.mirrors.lock().unwrap().clone();
    assert!(
        matches!(&log[2], MirrorLog::Made(p, Some(e)) if p == b"/proc/sys/fs" && !e.is_empty())
    );
    // The last watch of a mirror removes it.
    assert_eq!(c.call(nr::INOTIFY_RM_WATCH, &[ifd, wd]), Ok(0));
    let log = c.host().io.mirrors.lock().unwrap().clone();
    assert_eq!(log[3], MirrorLog::Removed(status));
    // `/dev` nodes have none.
    let null = c.str(b"/dev/null");
    assert_eq!(
        c.call(nr::INOTIFY_ADD_WATCH, &[ifd, null, 0x2]),
        Err(Errno::ENOENT)
    );
}
