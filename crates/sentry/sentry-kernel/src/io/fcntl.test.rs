use super::*;
use crate::fs::trees::Tree;
use crate::io::file::{O_CLOEXEC, O_LARGEFILE, O_PATH, O_RDONLY, O_RDWR};
use crate::testhost::io::{
    call, file_bytes, install_real, io_world, make_pipe, open_tree, peek, poke, regular_file,
};

const ARG: u64 = 0xA0_0000;

#[test]
fn dup_and_the_descriptor_flags() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    let n = call(
        &mut ctx,
        nr::FCNTL,
        &[r as u64, u64::from(F_DUPFD_CLOEXEC), 10],
    )
    .unwrap();
    assert!(n >= 10);
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[n, u64::from(F_GETFD), 0]),
        Ok(1)
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[n, u64::from(F_SETFD), 0]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[n, u64::from(F_GETFD), 0]),
        Ok(0)
    );
    // A negative minimum, or one at the open-file limit.
    assert_eq!(
        call(
            &mut ctx,
            nr::FCNTL,
            &[r as u64, u64::from(F_DUPFD), u64::MAX]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[999, u64::from(F_DUPFD), 0]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, 9999, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn setfl_keeps_o_nonblock_the_sentrys() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, O_CLOEXEC);
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_GETFL), 0]),
        Ok(0)
    );
    call(
        &mut ctx,
        nr::FCNTL,
        &[r as u64, u64::from(F_SETFL), u64::from(O_NONBLOCK | 1)],
    )
    .unwrap();
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_GETFL), 0]),
        Ok(u64::from(O_NONBLOCK))
    );
    assert_eq!(
        call(&mut ctx, nr::READ, &[r as u64, ARG, 1]),
        Err(Errno::EAGAIN)
    );
    // A file an open made shows `O_LARGEFILE`.
    let f = open_tree(&mut ctx, Tree::Proc, b"/version", O_RDONLY).unwrap();
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_GETFL), 0]),
        Ok(u64::from(O_LARGEFILE))
    );
    // A sentry file makes the kernel's check of `O_DIRECT` itself.
    assert_eq!(
        call(
            &mut ctx,
            nr::FCNTL,
            &[f as u64, u64::from(F_SETFL), u64::from(O_DIRECT)]
        ),
        Err(Errno::EINVAL)
    );
}

#[test]
fn an_o_path_descriptor_takes_five_commands() {
    let (_world, mut ctx) = io_world();
    let file = crate::io::file::real_file(
        crate::platform::HostFd::new(regular_file(b""), std::sync::Arc::clone(ctx.kernel.host())),
        FileKind::Regular,
        O_PATH,
    );
    let p = crate::io::file::install(&mut ctx, &file, false).unwrap();
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[p as u64, u64::from(F_GETFL), 0]),
        Ok(u64::from(O_PATH))
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[p as u64, u64::from(F_SETFL), 0]),
        Err(Errno::EBADF)
    );
    assert_eq!(call(&mut ctx, nr::FSYNC, &[p as u64]), Err(Errno::EBADF));
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[p as u64, u64::from(LOCK_EX)]),
        Err(Errno::EBADF)
    );
}

#[test]
fn owners_and_signals() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    let pid = ctx.process.id() as u64;
    assert_eq!(
        call(
            &mut ctx,
            nr::FCNTL,
            &[r as u64, u64::from(F_SETOWN), 99_999]
        ),
        Err(Errno::ESRCH)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::FCNTL,
            &[r as u64, u64::from(F_SETOWN), i32::MIN as u32 as u64]
        ),
        Err(Errno::EINVAL)
    );
    call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_SETOWN), pid]).unwrap();
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_GETOWN), 0]),
        Ok(pid)
    );
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_SETSIG), 65]),
        Err(Errno::EINVAL)
    );
    call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_SETSIG), 40]).unwrap();
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[r as u64, u64::from(F_GETSIG), 0]),
        Ok(40)
    );
    call(
        &mut ctx,
        nr::FCNTL,
        &[r as u64, u64::from(F_GETOWN_EX), ARG],
    )
    .unwrap();
    assert_eq!(peek(&ctx, ARG, 8)[4..], (pid as i32).to_ne_bytes());
}

#[test]
fn record_locks_check_their_struct_and_the_access_mode() {
    let (_world, mut ctx) = io_world();
    let f = install_real(&mut ctx, regular_file(b"data"), FileKind::Regular, O_RDONLY);
    let lock = |kind: i16, whence: i16, start: i64, len: i64| {
        let mut b = [0u8; 32];
        b[0..2].copy_from_slice(&kind.to_ne_bytes());
        b[2..4].copy_from_slice(&whence.to_ne_bytes());
        b[8..16].copy_from_slice(&start.to_ne_bytes());
        b[16..24].copy_from_slice(&len.to_ne_bytes());
        b
    };
    poke(&ctx, ARG, &lock(F_WRLCK, 0, 0, 0));
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_SETLK), ARG]),
        Err(Errno::EBADF)
    );
    poke(&ctx, ARG, &lock(F_RDLCK, 0, 0, 0));
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_SETLK), ARG]),
        Ok(0)
    );
    poke(&ctx, ARG, &lock(F_RDLCK, 3, 0, 0));
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_SETLK), ARG]),
        Err(Errno::EINVAL)
    );
    poke(&ctx, ARG, &lock(F_UNLCK, 0, 0, 0));
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_GETLK), ARG]),
        Err(Errno::EINVAL)
    );
    poke(&ctx, ARG, &lock(F_WRLCK, 0, 0, 0));
    assert_eq!(
        call(&mut ctx, nr::FCNTL, &[f as u64, u64::from(F_GETLK), ARG]),
        Ok(0)
    );
    assert_eq!(peek(&ctx, ARG, 2), F_UNLCK.to_ne_bytes());
}

#[test]
fn flock_and_the_file_calls() {
    let (_world, mut ctx) = io_world();
    let raw = regular_file(b"0123456789");
    let f = install_real(&mut ctx, raw, FileKind::Regular, O_RDWR);
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, 3]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[999, u64::from(LOCK_MAND)]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, u64::from(LOCK_EX)]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, u64::from(LOCK_UN)]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::FTRUNCATE, &[f as u64, (-1i64) as u64]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::FTRUNCATE, &[f as u64, 4]), Ok(0));
    assert_eq!(file_bytes(raw), b"0123");
    let (r, w) = make_pipe(&mut ctx, 0);
    assert_eq!(
        call(&mut ctx, nr::FTRUNCATE, &[w as u64, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::FALLOCATE, &[w as u64, 0, 0, 1]),
        Err(Errno::ESPIPE)
    );
    assert_eq!(
        call(&mut ctx, nr::FALLOCATE, &[f as u64, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::FALLOCATE, &[f as u64, 2, 0, 1]),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(call(&mut ctx, nr::FALLOCATE, &[f as u64, 0, 0, 8]), Ok(0));
    assert_eq!(file_bytes(raw).len(), 8);
    assert_eq!(
        call(&mut ctx, nr::READAHEAD, &[r as u64, 0, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::FSYNC, &[f as u64]), Ok(0));
    let version = open_tree(&mut ctx, Tree::Proc, b"/version", O_RDONLY).unwrap();
    assert_eq!(
        call(&mut ctx, nr::FSYNC, &[version as u64]),
        Err(Errno::EINVAL)
    );
    let thp = open_tree(
        &mut ctx,
        Tree::Sys,
        b"/kernel/mm/transparent_hugepage/enabled",
        O_RDONLY,
    )
    .unwrap();
    assert_eq!(call(&mut ctx, nr::FDATASYNC, &[thp as u64]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::FADVISE64, &[version as u64, 0, 0, 6]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::FADVISE64, &[version as u64, 0, 0, 4]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::SYNC_FILE_RANGE, &[version as u64, 0, 0, 8]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_description_shared_outside_takes_its_flags_from_the_real_descriptor() {
    use crate::io::file::O_APPEND;
    let (world, mut ctx) = io_world();
    let raw = regular_file(b"x");
    let f = install_real(&mut ctx, raw, FileKind::Regular, O_RDWR);
    let io = &world.host.io;
    let getfl = |ctx: &mut ThreadContext| {
        call(ctx, nr::FCNTL, &[f as u64, u64::from(F_GETFL), 0]).map(|v| v as u32 & !O_LARGEFILE)
    };
    let setfl = |ctx: &mut ThreadContext, flags: u32| {
        call(
            ctx,
            nr::FCNTL,
            &[f as u64, u64::from(F_SETFL), u64::from(flags)],
        )
    };
    // The set reaches the real descriptor, which stays non-blocking.
    assert_eq!(setfl(&mut ctx, O_APPEND), Ok(0));
    assert_eq!(io.real_status(raw), O_APPEND | O_NONBLOCK);
    // A file of the sentry alone trusts its copy: a set the copy already has asks nothing.
    io.set_real_status(raw, 0);
    assert_eq!(setfl(&mut ctx, O_APPEND), Ok(0));
    assert_eq!(io.real_status(raw), 0);
    assert_eq!(getfl(&mut ctx), Ok(O_RDWR | O_APPEND));
    // Shared outside, where that process cleared `O_APPEND`: the look reads the real
    // descriptor, and the same set goes to it.
    crate::fs::fd::file(&mut ctx, f).unwrap().share_out();
    io.set_real_status(raw, O_NONBLOCK);
    assert_eq!(getfl(&mut ctx), Ok(O_RDWR));
    assert_eq!(setfl(&mut ctx, O_APPEND), Ok(0));
    assert_eq!(io.real_status(raw), O_APPEND | O_NONBLOCK);
    // The real descriptor's `O_NONBLOCK` never shows: that flag is the sentry's.
    assert_eq!(getfl(&mut ctx), Ok(O_RDWR | O_APPEND));
    assert_eq!(setfl(&mut ctx, O_NONBLOCK), Ok(0));
    assert_eq!(io.real_status(raw), O_NONBLOCK);
    assert_eq!(getfl(&mut ctx), Ok(O_RDWR | O_NONBLOCK));
}

#[test]
fn a_blocking_flock_asks_again_until_the_lock_or_a_signal() {
    use crate::io::HostIo;
    let (world, mut ctx) = io_world();
    let raw = regular_file(b"0123456789");
    let f = install_real(&mut ctx, raw, FileKind::Regular, O_RDWR);
    // An open of the same file outside the sandbox holds the lock.
    let outside = crate::testhost::io::file_again(raw).unwrap();
    let host = Arc::clone(&world.host);
    host.io_flock(outside, LOCK_EX).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::FLOCK,
            &[f as u64, u64::from(LOCK_EX | LOCK_NB)]
        ),
        Err(Errno::EWOULDBLOCK)
    );
    // A signal ends the wait, for the restart rules to answer, as Linux's `EINTR` or restart.
    ctx.thread
        .interrupted
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, u64::from(LOCK_EX)]),
        Err(Errno::ERESTARTSYS)
    );
    ctx.thread
        .interrupted
        .store(false, std::sync::atomic::Ordering::SeqCst);
    // Otherwise the request asks again until the holder lets go, as Linux's waits.
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        host.io_flock(outside, LOCK_UN).unwrap();
    });
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, u64::from(LOCK_EX)]),
        Ok(0)
    );
    releaser.join().unwrap();
    let again = crate::testhost::io::file_again(raw).unwrap();
    assert_eq!(
        world.host.io_flock(again, LOCK_EX | LOCK_NB),
        Err(Errno::EAGAIN)
    );
    assert_eq!(
        call(&mut ctx, nr::FLOCK, &[f as u64, u64::from(LOCK_UN)]),
        Ok(0)
    );
}
