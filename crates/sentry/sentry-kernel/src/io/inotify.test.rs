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
