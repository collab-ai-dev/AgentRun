use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::fs::FileKind;
use crate::io::HostIo;
use crate::io::file::{O_NONBLOCK, O_RDWR};
use crate::signals::{SIGPIPE, SIGXFSZ};
use crate::task::pending::bit;
use crate::task::rlimit::RLIMIT_FSIZE;
use crate::testhost::io::{
    PIPE_BUF as TEST_PIPE_BUF, PIPE_CAPACITY, call, install_real, io_world, make_pipe, peek,
    pipe_bytes, poke, regular_file,
};

const BUF: u64 = 0x10_0000;

fn raw_of(ctx: &mut ThreadContext, fd: i32) -> i32 {
    lookup(ctx, fd).unwrap().raw().unwrap()
}

fn close(ctx: &mut ThreadContext, fd: i32) {
    crate::fs::fd::close(ctx, fd).unwrap();
}

#[test]
fn the_checks_come_in_the_kernels_order() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    // A negative offset answers before the descriptor.
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[999, BUF, 1, u64::MAX]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::READ, &[999, BUF, 1]), Err(Errno::EBADF));
    // A file with no position answers `ESPIPE` before the access mode.
    assert_eq!(
        call(&mut ctx, nr::PREAD64, &[w as u64, BUF, 1, 0]),
        Err(Errno::ESPIPE)
    );
    assert_eq!(
        call(&mut ctx, nr::READ, &[w as u64, BUF, 1]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[r as u64, BUF, 1]),
        Err(Errno::EBADF)
    );
    // The buffer: past user space, or a count with its sign bit set.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        call(&mut ctx, nr::READ, &[r as u64, top - 1, 2]),
        Err(Errno::EFAULT)
    );
    assert_eq!(
        call(&mut ctx, nr::READ, &[r as u64, BUF, u64::MAX]),
        Err(Errno::EFAULT)
    );
    // A positioned call whose end passes `i64::MAX`.
    let f = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDWR);
    assert_eq!(
        call(
            &mut ctx,
            nr::PREAD64,
            &[f as u64, BUF, 10, i64::MAX as u64 - 5]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::PREAD64, &[f as u64, BUF, 10, 1]), Ok(2));
    assert_eq!(peek(&ctx, BUF, 2), b"bc");
}

#[test]
fn a_pipe_moves_bytes_and_ends_at_eof() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    poke(&ctx, BUF, b"hello");
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, BUF, 5]), Ok(5));
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, BUF + 100, 100]), Ok(5));
    assert_eq!(peek(&ctx, BUF + 100, 5), b"hello");
    // A read of no bytes still reaches the pipe.
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, BUF, 0]), Ok(0));
    close(&mut ctx, w);
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, BUF, 100]), Ok(0));
}

#[test]
fn a_write_of_at_most_pipe_buf_is_whole_or_nothing() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let raw = raw_of(&mut ctx, r);
    // Fill the pipe up to 100 bytes short of its capacity.
    let fill = PIPE_CAPACITY - 100;
    let mut left = fill;
    while left > 0 {
        let n = left.min(TEST_PIPE_BUF * 4);
        let got = call(&mut ctx, nr::WRITE, &[w as u64, BUF, n as u64]).unwrap();
        left -= got as usize;
    }
    // 4,096 bytes do not fit: nothing moves.
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[w as u64, BUF, PIPE_BUF]),
        Err(Errno::EAGAIN)
    );
    assert_eq!(pipe_bytes(raw).len(), fill);
    // A longer non-blocking write moves what fits, after one request.
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, BUF, 5000]), Ok(100));
    assert_eq!(pipe_bytes(raw).len(), PIPE_CAPACITY);
    // An empty non-blocking read answers `EAGAIN`.
    let (r2, _w2) = make_pipe(&mut ctx, O_NONBLOCK);
    assert_eq!(
        call(&mut ctx, nr::READ, &[r2 as u64, BUF, 10]),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn a_write_to_a_pipe_with_no_reader_raises_sigpipe() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    close(&mut ctx, r);
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[w as u64, BUF, 3]),
        Err(Errno::EPIPE)
    );
    assert!(ctx.thread.signals.pending.has(SIGPIPE));
    assert!(ctx.thread.interrupted());
}

#[test]
fn a_blocking_read_waits_for_a_writer() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let wraw = raw_of(&mut ctx, w);
    let host = Arc::clone(&world.host);
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        host.io_write(wraw, b"late", None).unwrap();
    });
    assert_eq!(call(&mut ctx, nr::READ, &[r as u64, BUF, 10]), Ok(4));
    assert_eq!(peek(&ctx, BUF, 4), b"late");
    writer.join().unwrap();
}

#[test]
fn a_blocking_read_with_nothing_moved_answers_the_restart_at_an_interrupt() {
    let (world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    let thread = Arc::clone(&ctx.thread);
    let host = Arc::clone(&world.host);
    let log = Arc::clone(&world.log);
    let kicker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        thread.interrupt(&*host, &*log);
    });
    assert_eq!(
        call(&mut ctx, nr::READ, &[r as u64, BUF, 10]),
        Err(Errno::ERESTARTSYS)
    );
    kicker.join().unwrap();
}

#[test]
fn a_blocking_write_loops_until_every_byte_went() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let rraw = raw_of(&mut ctx, r);
    let total = 3 * PIPE_CAPACITY + 123;
    let host = Arc::clone(&world.host);
    let reader = std::thread::spawn(move || {
        let mut got = 0;
        let mut buf = vec![0u8; 8192];
        while got < total {
            match host.io_read(rraw, &mut buf, None) {
                Ok(n) => got += n,
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        got
    });
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[w as u64, BUF, total as u64]),
        Ok(total as u64)
    );
    assert_eq!(reader.join().unwrap(), total);
}

#[test]
fn vectors_are_read_as_import_iovec_reads_them() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let iov = BUF + 0x1000;
    let put = |ctx: &ThreadContext, at: u64, v: &[(u64, u64)]| {
        let mut b = Vec::new();
        for (base, len) in v {
            b.extend_from_slice(&base.to_ne_bytes());
            b.extend_from_slice(&len.to_ne_bytes());
        }
        poke(ctx, at, &b);
    };
    poke(&ctx, BUF, b"abcdef");
    put(&ctx, iov, &[(BUF, 2), (BUF + 2, 0), (BUF + 2, 4)]);
    assert_eq!(call(&mut ctx, nr::WRITEV, &[w as u64, iov, 3]), Ok(6));
    put(&ctx, iov, &[(BUF + 100, 3), (BUF + 200, 3)]);
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, iov, 2]), Ok(6));
    assert_eq!(peek(&ctx, BUF + 100, 3), b"abc");
    assert_eq!(peek(&ctx, BUF + 200, 3), b"def");
    // An array with no bytes answers 0 and reaches no file: an empty pipe would answer EAGAIN.
    put(&ctx, iov, &[(BUF, 0)]);
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, iov, 1]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::READV, &[r as u64, iov, 1025]),
        Err(Errno::EINVAL)
    );
    put(&ctx, iov, &[(BUF, 1), (BUF, u64::MAX)]);
    assert_eq!(
        call(&mut ctx, nr::READV, &[r as u64, iov, 2]),
        Err(Errno::EINVAL)
    );
    let top = agentrun_aspace_sys::abi::USER_TOP;
    put(&ctx, iov, &[(top + 1, 0)]);
    assert_eq!(
        call(&mut ctx, nr::READV, &[r as u64, iov, 1]),
        Err(Errno::EFAULT)
    );
    // The access mode answers before the array is read.
    assert_eq!(
        call(&mut ctx, nr::READV, &[w as u64, 0, 1]),
        Err(Errno::EBADF)
    );
}

#[test]
fn preadv2_and_pwritev2_flags_answer_after_every_check() {
    let (_world, mut ctx) = io_world();
    let f = install_real(
        &mut ctx,
        regular_file(b"0123456789"),
        FileKind::Regular,
        O_RDWR,
    );
    let iov = BUF + 0x1000;
    let mut b = Vec::new();
    b.extend_from_slice(&BUF.to_ne_bytes());
    b.extend_from_slice(&4u64.to_ne_bytes());
    poke(&ctx, iov, &b);
    assert_eq!(
        call(
            &mut ctx,
            nr::PREADV2,
            &[f as u64, iov, 1, (-2i64) as u64, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::PREADV2, &[f as u64, iov, 1, 3, 0, 0x8]),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::PREADV2,
            &[f as u64, iov, 1, 3, 0, u64::from(RWF_HIPRI)]
        ),
        Ok(4)
    );
    assert_eq!(peek(&ctx, BUF, 4), b"3456");
    // An array with no bytes answers 0 before the flags.
    assert_eq!(
        call(&mut ctx, nr::PREADV2, &[f as u64, iov, 0, 3, 0, 0x8]),
        Ok(0)
    );
    // -1 is the file's position.
    assert_eq!(
        call(&mut ctx, nr::PREADV2, &[f as u64, iov, 1, u64::MAX, 0, 0]),
        Ok(4)
    );
    assert_eq!(peek(&ctx, BUF, 4), b"0123");
}

#[test]
fn an_eventfd_moves_its_count_through_the_sentry() {
    let (_world, mut ctx) = io_world();
    let fd = call(&mut ctx, nr::EVENTFD2, &[3, u64::from(O_NONBLOCK)]).unwrap();
    assert_eq!(call(&mut ctx, nr::READ, &[fd, BUF, 4]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, nr::READ, &[fd, BUF, 8]), Ok(8));
    assert_eq!(peek(&ctx, BUF, 8), 3u64.to_ne_bytes());
    assert_eq!(call(&mut ctx, nr::READ, &[fd, BUF, 8]), Err(Errno::EAGAIN));
    poke(&ctx, BUF, &5u64.to_ne_bytes());
    assert_eq!(call(&mut ctx, nr::WRITE, &[fd, BUF, 8]), Ok(8));
    // A write of more than its 8-byte count is refused.
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[fd, BUF, 16]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::READ, &[fd, BUF, 8]), Ok(8));
    assert_eq!(peek(&ctx, BUF, 8), 5u64.to_ne_bytes());
    // A semaphore takes one at a time.
    let sem = call(
        &mut ctx,
        nr::EVENTFD2,
        &[2, u64::from(O_NONBLOCK | crate::io::make::EFD_SEMAPHORE)],
    )
    .unwrap();
    assert_eq!(call(&mut ctx, nr::READ, &[sem, BUF, 8]), Ok(8));
    assert_eq!(peek(&ctx, BUF, 8), 1u64.to_ne_bytes());
    assert_eq!(call(&mut ctx, nr::EVENTFD2, &[0, 0x40]), Err(Errno::EINVAL));
}

#[test]
fn the_file_size_limit_cuts_a_write_and_signals_at_the_limit() {
    let (_world, mut ctx) = io_world();
    let memfd = install_real(&mut ctx, regular_file(b""), FileKind::MemFd, O_RDWR);
    let mut limits = ctx.process.state.lock().rlimits;
    limits.set(RLIMIT_FSIZE, 10, 10).unwrap();
    ctx.process.state.lock().rlimits = limits;
    ctx.process.publish_limits(&limits);
    assert_eq!(call(&mut ctx, nr::WRITE, &[memfd as u64, BUF, 16]), Ok(10));
    assert!(!ctx.thread.signals.pending.has(SIGXFSZ));
    // An empty write takes no limit.
    assert_eq!(call(&mut ctx, nr::WRITE, &[memfd as u64, BUF, 0]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[memfd as u64, BUF, 1]),
        Err(Errno::EFBIG)
    );
    assert!(ctx.thread.signals.pending.set() & bit(SIGXFSZ) != 0);
}

#[test]
fn lseek_answers_by_kind() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[r as u64, 0, 0]),
        Err(Errno::ESPIPE)
    );
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[r as u64, 0, 5]),
        Err(Errno::EINVAL)
    );
    let f = install_real(
        &mut ctx,
        regular_file(b"0123456789"),
        FileKind::Regular,
        O_RDWR,
    );
    assert_eq!(
        call(&mut ctx, nr::LSEEK, &[f as u64, (-3i64) as u64, 2]),
        Ok(7)
    );
    assert_eq!(call(&mut ctx, nr::READ, &[f as u64, BUF, 10]), Ok(3));
    assert_eq!(peek(&ctx, BUF, 3), b"789");
}

#[test]
fn the_io_counts_of_a_served_call() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctx.regs.set_args([w as u64, BUF, 7, 0, 0, 0]);
    crate::serve::serve(&mut ctx, u64::from(nr::WRITE));
    assert_eq!(ctx.regs.rax, 7);
    ctx.regs.set_args([r as u64, BUF, 100, 0, 0, 0]);
    crate::serve::serve(&mut ctx, u64::from(nr::READ));
    assert_eq!(ctx.regs.rax, 7);
    // A refused descriptor counts nothing; another error counts a call of 0 bytes.
    ctx.regs.set_args([999, BUF, 1, 0, 0, 0]);
    crate::serve::serve(&mut ctx, u64::from(nr::READ));
    ctx.regs.set_args([r as u64, BUF, 1, 0, 0, 0]);
    crate::serve::serve(&mut ctx, u64::from(nr::READ));
    assert_eq!(ctx.regs.rax, Errno::EAGAIN.to_rax());
    assert_eq!(ctx.thread.io_counts.read(), [2, 7, 1, 7]);
}

#[test]
fn a_readv_of_more_ranges_than_one_request_takes_reads_them_all() {
    let (_world, mut ctx) = crate::testhost::io::io_world();
    let (r, w) = crate::testhost::io::make_pipe(&mut ctx, 0);
    let data = [7u8; 284];
    crate::testhost::io::poke(&ctx, 0x40_0000, &data);
    assert_eq!(
        crate::testhost::io::call(&mut ctx, crate::sys::nr::WRITE, &[w as u64, 0x40_0000, 284]),
        Ok(284)
    );
    // 284 ranges of one byte each.
    let mut iov = Vec::new();
    for i in 0..284u64 {
        iov.extend_from_slice(&(0x50_0000 + 2 * i).to_le_bytes());
        iov.extend_from_slice(&1u64.to_le_bytes());
    }
    crate::testhost::io::poke(&ctx, 0x60_0000, &iov);
    assert_eq!(
        crate::testhost::io::call(&mut ctx, crate::sys::nr::READV, &[r as u64, 0x60_0000, 284]),
        Ok(284)
    );
}

#[test]
fn a_readv_fills_its_vectors_whether_they_go_as_given_or_through_a_copied_window() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, 0);
    let iov_at = 0x60_0000u64;
    let put_iov = |ctx: &ThreadContext, ranges: &[(u64, u64)]| {
        let mut iov = Vec::new();
        for &(base, len) in ranges {
            iov.extend_from_slice(&base.to_le_bytes());
            iov.extend_from_slice(&len.to_le_bytes());
        }
        poke(ctx, iov_at, &iov);
    };
    // Two vectors: the request goes as given.
    poke(&ctx, BUF, b"abcdef");
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, BUF, 6]), Ok(6));
    put_iov(&ctx, &[(0x50_0000, 2), (0x50_1000, 4)]);
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, iov_at, 2]), Ok(6));
    assert_eq!(peek(&ctx, 0x50_0000, 2), b"ab");
    assert_eq!(peek(&ctx, 0x50_1000, 4), b"cdef");
    // An empty vector between two: the request goes through the copied window.
    poke(&ctx, BUF, b"uvwxyz");
    assert_eq!(call(&mut ctx, nr::WRITE, &[w as u64, BUF, 6]), Ok(6));
    put_iov(&ctx, &[(0x52_0000, 3), (0x52_8000, 0), (0x53_0000, 3)]);
    assert_eq!(call(&mut ctx, nr::READV, &[r as u64, iov_at, 3]), Ok(6));
    assert_eq!(peek(&ctx, 0x52_0000, 3), b"uvw");
    assert_eq!(peek(&ctx, 0x53_0000, 3), b"xyz");
}

#[test]
fn a_read_of_the_zero_devices_fills_with_zeros_small_or_large() {
    let (_world, mut ctx) = io_world();
    for name in [&b"/zero"[..], b"/full"] {
        let fd = crate::testhost::io::open_tree(
            &mut ctx,
            crate::fs::trees::Tree::Dev,
            name,
            crate::io::file::O_RDONLY,
        )
        .unwrap();
        for len in [1usize, 300] {
            poke(&ctx, BUF, &vec![7u8; len + 1]);
            assert_eq!(
                call(&mut ctx, nr::READ, &[fd as u64, BUF, len as u64]),
                Ok(len as u64)
            );
            assert_eq!(peek(&ctx, BUF, len), vec![0u8; len]);
            assert_eq!(peek(&ctx, BUF + len as u64, 1), [7], "exact length");
        }
    }
}

/// A Unix stream pair made by `socketpair` on a space that moves sockets, whose first end takes
/// 1,000 bytes: the two numbers and the first end's real descriptor.
fn stream_with_room(world: &crate::testhost::World, ctx: &mut ThreadContext) -> (i32, i32, i32) {
    const SV: u64 = 0x7100_0000;
    call(ctx, nr::SOCKETPAIR, &[1, 1, 0, SV]).unwrap();
    let sv = peek(ctx, SV, 8);
    let (a, b) = (
        i32::from_ne_bytes([sv[0], sv[1], sv[2], sv[3]]),
        i32::from_ne_bytes([sv[4], sv[5], sv[6], sv[7]]),
    );
    let raw = raw_of(ctx, a);
    world.space_moves_sockets(ctx);
    world.host.set_room(raw, Some(1000)).unwrap();
    (a, b, raw)
}

fn write_request(asked: u64, answer: SysResult<u64>) -> crate::testhost::Request {
    crate::testhost::Request {
        op: crate::testhost::RequestOp::Io(IO_WRITE),
        asked,
        answer,
    }
}

#[test]
fn a_blocking_socket_write_that_meets_an_error_in_its_wait_answers_the_part_and_leaves_it() {
    let (world, mut ctx) = io_world();
    let (a, _b, raw) = stream_with_room(&world, &mut ctx);
    // The peer resets the connection while the write waits for room.
    world.host.on_wait(raw, move |h| {
        h.plant_error(raw, Errno::ECONNRESET).unwrap();
    });
    assert_eq!(call(&mut ctx, nr::WRITE, &[a as u64, BUF, 8192]), Ok(1000));
    // The part, the full socket's `EAGAIN`, and no request after the wait.
    assert_eq!(
        world.space_of(&ctx).requests(raw),
        [
            write_request(8192, Ok(1000)),
            write_request(7192, Err(Errno::EAGAIN))
        ]
    );
    assert!(!ctx.thread.signals.pending.has(SIGPIPE));
    // The error stayed for the next call, which answers it with no signal.
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[a as u64, BUF, 8192]),
        Err(Errno::ECONNRESET)
    );
    assert!(!ctx.thread.signals.pending.has(SIGPIPE));
    // The reset connection: `EPIPE`, and its signal.
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[a as u64, BUF, 8192]),
        Err(Errno::EPIPE)
    );
    assert!(ctx.thread.signals.pending.has(SIGPIPE));
}

#[test]
fn a_blocking_socket_write_that_meets_room_in_its_wait_goes_on_writing() {
    let (world, mut ctx) = io_world();
    let (a, _b, raw) = stream_with_room(&world, &mut ctx);
    world.host.on_wait(raw, move |h| {
        h.set_room(raw, None).unwrap();
    });
    assert_eq!(call(&mut ctx, nr::WRITE, &[a as u64, BUF, 8192]), Ok(8192));
    assert_eq!(
        world.space_of(&ctx).requests(raw),
        [
            write_request(8192, Ok(1000)),
            write_request(7192, Err(Errno::EAGAIN)),
            write_request(7192, Ok(7192)),
        ]
    );
    assert!(!ctx.thread.signals.pending.has(SIGPIPE));
}
