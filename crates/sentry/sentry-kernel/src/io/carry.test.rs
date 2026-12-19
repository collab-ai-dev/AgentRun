use super::*;
use std::sync::atomic::Ordering;

use crate::fs::FileKind;
use crate::io::HostIo;
use crate::io::file::{O_RDONLY, O_RDWR};
use crate::platform::Errno;
use crate::sys::nr;
use crate::testhost::io::{call, install_real, io_world, make_pipe, peek, poke, regular_file};
use crate::testhost::{ArmedCall, TestSpace};

#[test]
fn a_read_and_a_write_of_a_pipe_are_left_to_the_enter() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let space = world.space_of(&ctx);
    // A space that carries nothing: the sentry serves the write.
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(0));
    assert!(ctx.carry.armed);
    let armed = space.armed.lock().unwrap().clone();
    let real = crate::fs::fd::file(&mut ctx, r).unwrap().raw().unwrap() as u64;
    assert_eq!(armed, [(nr::READ, [real, 0x10_0000, 4, 0, 0, 0], 0, 0)]);
    // A redo serves the call itself.
    ctx.carry.armed = false;
    ctx.carry.serve_yourself = true;
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, 0x10_0000, 4]), Ok(4));
    assert!(!ctx.carry.armed);
    // A blocking write past `PIPE_BUF` stays in the sentry.
    ctx.carry.serve_yourself = false;
    assert!(call(&mut ctx, nr::WRITE, &[w as u64, 0x10_0000, 8192]).is_ok());
    assert!(!ctx.carry.armed);
}

#[test]
fn no_call_is_left_to_the_enter_while_a_file_it_may_signal_has_the_flag() {
    use crate::io::asyncio::{KIND_EVERY, KIND_PIPE};
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    let pipe = crate::fs::fd::file(&mut ctx, r).unwrap();
    let kernel = std::sync::Arc::clone(&ctx.kernel);
    let watch = &kernel.io.asyncio;
    watch.arm(&pipe, true);
    assert_eq!(watch.kinds(), KIND_PIPE);
    ctx.file_kinds = 0;
    assert!(may_carry(&ctx));
    ctx.file_kinds = KIND_PIPE;
    assert!(!may_carry(&ctx));
    // An inotify instance signals at an event of any file: a call of no kind may not carry.
    let raw = crate::testhost::io::install_real(&mut ctx, 9_000, crate::fs::FileKind::Inotify, 0);
    let inotify = crate::fs::fd::file(&mut ctx, raw).unwrap();
    watch.arm(&inotify, true);
    assert_ne!(watch.kinds() & KIND_EVERY, 0);
    ctx.file_kinds = 0;
    assert!(!may_carry(&ctx));
    watch.arm(&inotify, false);
    watch.arm(&pipe, false);
    assert!(may_carry(&ctx));
}

/// The calls armed since the last look, whole (number, arguments, pass, least), and the thread's
/// armed flag, which must say the same; both are reset.
fn armed(ctx: &mut ThreadContext, space: &TestSpace) -> Vec<ArmedCall> {
    let calls = std::mem::take(&mut *space.armed.lock().unwrap());
    let flag = std::mem::replace(&mut ctx.carry.armed, false);
    assert_eq!(flag, !calls.is_empty(), "the armed flag for {calls:?}");
    calls
}

#[test]
fn mincore_of_a_mapped_range_is_left_to_the_guest_kernel() {
    const PAGE: u64 = 4096;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let a = call(&mut ctx, nr::MMAP, &[0, 2 * PAGE, 3, 0x22, u64::MAX, 0]).unwrap();
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(
        call(&mut ctx, nr::MINCORE, &[a, 2 * PAGE - 1, 0x9000]),
        Ok(0)
    );
    assert!(ctx.carry.armed);
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::MINCORE, [a, 2 * PAGE - 1, 0x9000, 0, 0, 0], 14, 0)]
    );
    // A range past the mappings answers in the sentry.
    assert_eq!(
        call(&mut ctx, nr::MINCORE, &[a, 3 * PAGE, 0x9000]),
        Err(Errno::ENOMEM)
    );
    assert!(!ctx.carry.armed);
    assert!(armed(&mut ctx, &space).is_empty());
    // A redo answers every page resident.
    poke(&ctx, 0x9000, &[7, 7]);
    ctx.carry.serve_yourself = true;
    assert_eq!(call(&mut ctx, nr::MINCORE, &[a, 2 * PAGE, 0x9000]), Ok(0));
    assert!(!ctx.carry.armed);
    assert!(armed(&mut ctx, &space).is_empty());
    assert_eq!(peek(&ctx, 0x9000, 2), [1, 1]);
}

#[test]
fn the_count_of_an_eventfd_is_read_and_written_at_the_enter() {
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    space.carries.store(true, Ordering::SeqCst);
    // A real eventfd of count 3 that blocks.
    let e = call(&mut ctx, nr::EVENTFD2, &[3, 0]).unwrap();
    let raw = crate::fs::fd::file(&mut ctx, e as i32)
        .unwrap()
        .raw()
        .unwrap() as u64;
    // A write of the count.
    assert_eq!(call(&mut ctx, nr::WRITE, &[e, 0x10_0000, 8]), Ok(0));
    assert!(ctx.carry.armed);
    ctx.carry.armed = false;
    // A read of room past the count reads the count alone.
    assert_eq!(call(&mut ctx, nr::READ, &[e, 0x10_0000, 64]), Ok(0));
    assert!(ctx.carry.armed);
    ctx.carry.armed = false;
    // A blocking descriptor passes no error: its `EAGAIN` comes back to wait in the sentry.
    assert_eq!(
        std::mem::take(&mut *space.armed.lock().unwrap()),
        [
            (nr::WRITE, [raw, 0x10_0000, 8, 0, 0, 0], 0, 0),
            (nr::READ, [raw, 0x10_0000, 8, 0, 0, 0], 0, 0),
        ]
    );
    // Less room than the count, or a write of other than 8 bytes, is the sentry's `EINVAL`.
    assert_eq!(
        call(&mut ctx, nr::READ, &[e, 0x10_0000, 4]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[e, 0x10_0000, 16]),
        Err(Errno::EINVAL)
    );
    assert!(armed(&mut ctx, &space).is_empty());
    // A redo answers the error the enter met.
    ctx.carry.serve_yourself = true;
    ctx.carry.standing_error = Some(Errno::EFAULT);
    assert_eq!(
        call(&mut ctx, nr::READ, &[e, 0x10_0000, 8]),
        Err(Errno::EFAULT)
    );
    // A redo with no error serves the count itself.
    ctx.carry.standing_error = None;
    assert_eq!(call(&mut ctx, nr::READ, &[e, 0x10_0000, 8]), Ok(8));
    assert!(armed(&mut ctx, &space).is_empty());
}

#[test]
fn a_stat_a_directory_read_and_random_bytes_are_left_to_the_enter() {
    const PAGE: u64 = 4096;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let buf = call(&mut ctx, nr::MMAP, &[0, 2 * PAGE, 3, 0x22, u64::MAX, 0]).unwrap();
    let rf = regular_file(b"abc");
    let f = install_real(&mut ctx, rf, FileKind::Regular, O_RDWR) as u64;
    let rd = regular_file(b"");
    let d = install_real(&mut ctx, rd, FileKind::Directory, O_RDONLY) as u64;
    let (rf, rd) = (rf as u64, rd as u64);
    space.carries.store(true, Ordering::SeqCst);
    assert_eq!(call(&mut ctx, nr::FSTAT, &[f, buf]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::FSTAT, [rf, buf, 0, 0, 0, 0], u32::MAX, 0)]
    );
    // The empty path of the descriptor itself goes as `fstat`.
    poke(&ctx, buf + PAGE, &[0]);
    assert_eq!(
        call(&mut ctx, nr::NEWFSTATAT, &[f, buf + PAGE, buf, 0x1000]),
        Ok(0)
    );
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::FSTAT, [rf, buf, 0, 0, 0, 0], u32::MAX, 0)]
    );
    assert_eq!(call(&mut ctx, nr::GETDENTS64, &[d, buf, 2 * PAGE]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::GETDENTS64, [rd, buf, 2 * PAGE, 0, 0, 0], u32::MAX, 0)]
    );
    // A buffer the application may not write whole is the sentry's to answer.
    let _ = call(&mut ctx, nr::GETDENTS64, &[d, buf + PAGE, 2 * PAGE]);
    assert!(armed(&mut ctx, &space).is_empty());
    assert_eq!(call(&mut ctx, nr::GETRANDOM, &[buf, 16, 1]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::GETRANDOM, [buf, 16, 1, 0, 0, 0], u32::MAX, 0)]
    );
    // No bytes asked: nothing to leave.
    assert_eq!(call(&mut ctx, nr::GETRANDOM, &[buf, 0, 0]), Ok(0));
    assert!(armed(&mut ctx, &space).is_empty());
    // A redo serves each call itself.
    ctx.carry.serve_yourself = true;
    assert_eq!(call(&mut ctx, nr::GETRANDOM, &[buf, 16, 0]), Ok(16));
    let _ = call(&mut ctx, nr::FSTAT, &[f, buf]);
    let _ = call(&mut ctx, nr::GETDENTS64, &[d, buf, 2 * PAGE]);
    assert!(!ctx.carry.armed);
    assert!(armed(&mut ctx, &space).is_empty());
}

#[test]
fn a_directory_read_of_a_count_above_int_max_goes_to_the_enter_as_0() {
    // A buffer the application may write longer than `INT_MAX`: the record alone, no bytes.
    const LONG: u64 = 0x1_0000_0000;
    const LEN: u64 = 3 << 30;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let prot = crate::mm::record::PROT_READ | crate::mm::record::PROT_WRITE;
    assert!(
        ctx.process
            .mm
            .map
            .get()
            .lock()
            .insert(crate::mm::record::Mapping::anon(LONG, LONG + LEN, prot))
    );
    let rd = regular_file(b"");
    let d = install_real(&mut ctx, rd, FileKind::Directory, O_RDONLY) as u64;
    let rd = rd as u64;
    space.carries.store(true, Ordering::SeqCst);
    // The kernel's count is signed: one above `INT_MAX` takes no entry, as a count of 0 does, so
    // it goes as 0 and the guest kernel answers as Linux (`EINVAL` while an entry is left, 0 at
    // the end); a count of 0 goes as it is; one up to `INT_MAX` is cut to 64 KiB.
    for (count, goes) in [
        (1u64 << 31, 0),
        (u64::from(u32::MAX), 0),
        (LEN, 0),
        (0, 0),
        (i32::MAX as u64, 65_536),
        (4096, 4096),
    ] {
        assert_eq!(
            call(&mut ctx, nr::GETDENTS64, &[d, LONG, count]),
            Ok(0),
            "{count:#x}"
        );
        assert_eq!(
            armed(&mut ctx, &space),
            [(nr::GETDENTS64, [rd, LONG, goes, 0, 0, 0], u32::MAX, 0)],
            "{count:#x}"
        );
    }
}

#[test]
fn a_vectored_read_and_write_are_left_to_the_enter() {
    const IOV: u64 = 0x20_0000;
    let (world, mut ctx) = io_world();
    let space = world.space_of(&ctx);
    let host = std::sync::Arc::clone(&world.host);
    let raw = |ctx: &mut ThreadContext, n: i32| {
        crate::fs::fd::file(ctx, n).unwrap().raw().unwrap() as u64
    };
    let vectors = |v: &[(u64, u64)]| -> Vec<u8> {
        v.iter()
            .flat_map(|&(b, l)| [b.to_ne_bytes(), l.to_ne_bytes()].concat())
            .collect()
    };
    // A blocking pipe, a non-blocking one and a FIFO, each holding 6 bytes: a readv the sentry
    // served would answer at once rather than wait.
    let (r, w) = make_pipe(&mut ctx, 0);
    let (nr_, nw) = make_pipe(&mut ctx, crate::fs::types::O_NONBLOCK);
    let (rr, rw, rnr, rnw) = (
        raw(&mut ctx, r),
        raw(&mut ctx, w),
        raw(&mut ctx, nr_),
        raw(&mut ctx, nw),
    );
    let (fr, fw) = host.io_pipe(false).unwrap();
    let fifo = install_real(&mut ctx, fr, FileKind::Fifo, O_RDONLY);
    for end in [rw, rnw, fw as u64] {
        assert_eq!(host.io_write(end as i32, b"abcdef", None), Ok(6));
    }
    space.carries.store(true, Ordering::SeqCst);
    // 1, 2. One filled range beside an empty one goes as the plain call of that range.
    poke(&ctx, IOV, &vectors(&[(0x10_0000, 0), (0x10_1000, 4)]));
    assert_eq!(call(&mut ctx, nr::WRITEV, &[w as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::WRITE, [rw, 0x10_1000, 4, 0, 0, 0], 0, 0)]
    );
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::READ, [rr, 0x10_1000, 4, 0, 0, 0], 0, 0)]
    );
    // 3. Two filled ranges go as the call itself with the application's array: a blocking pipe
    //    passes no error, so its `EAGAIN` comes back to wait in the sentry.
    poke(&ctx, IOV, &vectors(&[(0x10_0000, 2), (0x10_1000, 4)]));
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::READV, [rr, IOV, 2, 0, 0, 0], 0, 0)]
    );
    // A FIFO alike.
    assert_eq!(call(&mut ctx, nr::READV, &[fifo as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::READV, [fr as u64, IOV, 2, 0, 0, 0], 0, 0)]
    );
    // 4, 5. A non-blocking pipe passes `EAGAIN` to the application.
    assert_eq!(call(&mut ctx, nr::READV, &[nr_ as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::READV, [rnr, IOV, 2, 0, 0, 0], 11, 0)]
    );
    assert_eq!(call(&mut ctx, nr::WRITEV, &[nw as u64, IOV, 2]), Ok(0));
    assert_eq!(
        armed(&mut ctx, &space),
        [(nr::WRITEV, [rnw, IOV, 2, 0, 0, 0], 11, 0)]
    );
    // 6. Two filled ranges to a blocking pipe stay in the sentry until every byte is written.
    assert_eq!(call(&mut ctx, nr::WRITEV, &[w as u64, IOV, 2]), Ok(6));
    assert!(!ctx.carry.armed);
    assert!(armed(&mut ctx, &space).is_empty());
}
