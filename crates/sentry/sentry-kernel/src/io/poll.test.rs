use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::io::file::O_NONBLOCK;
use crate::testhost::io::{call, io_world, make_pipe, peek, poke};

const SET: u64 = 0x70_0000;
const BUF: u64 = 0x71_0000;

fn entries(ctx: &ThreadContext, e: &[(i32, i16)]) {
    let mut b = Vec::new();
    for (fd, ev) in e {
        b.extend_from_slice(&fd.to_ne_bytes());
        b.extend_from_slice(&ev.to_ne_bytes());
        b.extend_from_slice(&0i16.to_ne_bytes());
    }
    poke(ctx, SET, &b);
}

fn revents(ctx: &ThreadContext, n: usize) -> Vec<i16> {
    let b = peek(ctx, SET, n * 8);
    b.chunks_exact(8)
        .map(|c| i16::from_ne_bytes([c[6], c[7]]))
        .collect()
}

#[test]
fn poll_reports_ready_bad_and_negative_entries() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    entries(
        &ctx,
        &[(r, POLLIN), (w, POLLOUT), (999, POLLIN), (-1, POLLIN)],
    );
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 4, 0]), Ok(2));
    assert_eq!(revents(&ctx, 4), [0, POLLOUT, POLLNVAL, 0]);
    poke(&ctx, BUF, b"x");
    call(&mut ctx, nr::WRITE, &[w as u64, BUF, 1]).unwrap();
    entries(&ctx, &[(r, POLLIN | POLLRDNORM)]);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 1, 0]), Ok(1));
    assert_ne!(revents(&ctx, 1)[0] & POLLIN, 0);
    // More entries than the open-file limit.
    let mut limits = ctx.process.state.lock().rlimits;
    limits
        .set(crate::task::rlimit::RLIMIT_NOFILE, 2, 2)
        .unwrap();
    ctx.process.publish_limits(&limits);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 3, 0]), Err(Errno::EINVAL));
}

#[test]
fn a_blocking_poll_wakes_and_an_interrupted_one_restarts() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let wraw = crate::io::file::lookup(&mut ctx, w).unwrap().raw().unwrap();
    let host = Arc::clone(&world.host);
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        crate::io::HostIo::io_write(&*host, wraw, b"x", None).unwrap();
    });
    entries(&ctx, &[(r, POLLIN)]);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 1, u64::MAX]), Ok(1));
    writer.join().unwrap();
    // A timeout passes.
    let (r2, _w2) = make_pipe(&mut ctx, O_NONBLOCK);
    entries(&ctx, &[(r2, POLLIN)]);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 1, 10]), Ok(0));
    // An interrupt: `poll` restarts by its block, `ppoll` with no handler.
    let thread = Arc::clone(&ctx.thread);
    let (host, log) = (Arc::clone(&world.host), Arc::clone(&world.log));
    let kicker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        thread.interrupt(&*host, &*log);
    });
    assert_eq!(
        call(&mut ctx, nr::POLL, &[SET, 1, u64::MAX]),
        Err(Errno::ERESTART_RESTARTBLOCK)
    );
    kicker.join().unwrap();
    assert!(ctx.signals.restart.is_some());
}

#[test]
fn ppoll_reads_its_timeout_and_its_mask() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    entries(&ctx, &[(r, POLLIN)]);
    let ts = BUF + 0x100;
    let mut t = Vec::new();
    t.extend_from_slice(&0i64.to_ne_bytes());
    t.extend_from_slice(&1_000_000_000i64.to_ne_bytes());
    poke(&ctx, ts, &t);
    assert_eq!(
        call(&mut ctx, nr::PPOLL, &[SET, 1, ts, 0, 8]),
        Err(Errno::EINVAL)
    );
    let mut t = Vec::new();
    t.extend_from_slice(&0i64.to_ne_bytes());
    t.extend_from_slice(&5_000_000i64.to_ne_bytes());
    poke(&ctx, ts, &t);
    poke(&ctx, BUF, &0u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::PPOLL, &[SET, 1, ts, BUF, 7]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::PPOLL, &[SET, 1, ts, BUF, 8]), Ok(0));
    // The time left is written back.
    let left = peek(&ctx, ts, 16);
    assert_eq!(i64::from_ne_bytes(left[..8].try_into().unwrap()), 0);
    assert!(i64::from_ne_bytes(left[8..].try_into().unwrap()) < 5_000_000);
}

#[test]
fn select_rewrites_each_set_and_refuses_a_closed_number() {
    let (_world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let bits = |fds: &[i32]| {
        let mut set = [0u8; 8];
        for &fd in fds {
            set[fd as usize / 8] |= 1 << (fd % 8);
        }
        set
    };
    let (rs, ws) = (SET, SET + 8);
    poke(&ctx, rs, &bits(&[r]));
    poke(&ctx, ws, &bits(&[w]));
    let n = (w.max(r) + 1) as u64;
    assert_eq!(call(&mut ctx, nr::SELECT, &[n, rs, ws, 0, 0]), Ok(1));
    assert_eq!(peek(&ctx, rs, 8), [0; 8]);
    assert_eq!(peek(&ctx, ws, 8), bits(&[w]));
    poke(&ctx, BUF, b"x");
    call(&mut ctx, nr::WRITE, &[w as u64, BUF, 1]).unwrap();
    poke(&ctx, rs, &bits(&[r]));
    poke(&ctx, ws, &bits(&[w]));
    assert_eq!(call(&mut ctx, nr::SELECT, &[n, rs, ws, 0, 0]), Ok(2));
    assert_eq!(peek(&ctx, rs, 8), bits(&[r]));
    // A closed number.
    poke(&ctx, rs, &bits(&[40]));
    assert_eq!(
        call(&mut ctx, nr::SELECT, &[41, rs, 0, 0, 0]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, nr::SELECT, &[(-1i64) as u64, rs, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A timeval with a negative microsecond; a microsecond past a second is taken.
    let tv = BUF + 0x200;
    let mut t = Vec::new();
    t.extend_from_slice(&0i64.to_ne_bytes());
    t.extend_from_slice(&(-1i64).to_ne_bytes());
    poke(&ctx, tv, &t);
    assert_eq!(
        call(&mut ctx, nr::SELECT, &[0, 0, 0, 0, tv]),
        Err(Errno::EINVAL)
    );
    let mut t = Vec::new();
    t.extend_from_slice(&0i64.to_ne_bytes());
    t.extend_from_slice(&1_000_001i64.to_ne_bytes());
    poke(&ctx, tv, &t);
    assert_eq!(call(&mut ctx, nr::SELECT, &[0, 0, 0, 0, tv]), Ok(0));
}

#[test]
fn a_set_it_may_not_write_answers_efault_with_a_timeout_too() {
    let (world, mut ctx) = io_world();
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    poke(&ctx, BUF, b"x");
    call(&mut ctx, nr::WRITE, &[w as u64, BUF, 1]).unwrap();
    let space = world.space_of(&ctx);
    space
        .defers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    space
        .defers_faults
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let timeval = |ctx: &ThreadContext, usec: i64| {
        let mut t = Vec::new();
        t.extend_from_slice(&0i64.to_ne_bytes());
        t.extend_from_slice(&usec.to_ne_bytes());
        poke(ctx, BUF, &t);
    };
    // A readable read end in the read set, and a writable write end in the write set.
    for (fd, events, at) in [(r, POLLIN, 1), (w, POLLOUT, 2)] {
        space.clear_fault();
        let n = (fd + 1) as u64;
        let mut set = [0u8; 8];
        set[fd as usize / 8] |= 1 << (fd % 8);
        let mut args = [n, 0, 0, 0, BUF];
        args[at] = SET;
        // A set that cannot be written, with a timeout: the fault answers, and the time left is
        // written.
        poke(&ctx, SET, &set);
        space.read_only(SET, 8);
        timeval(&ctx, 50_000);
        assert_eq!(call(&mut ctx, nr::SELECT, &args), Err(Errno::EFAULT));
        let left = peek(&ctx, BUF, 16);
        let sec = i64::from_ne_bytes(left[..8].try_into().unwrap());
        let usec = i64::from_ne_bytes(left[8..].try_into().unwrap());
        assert_eq!(sec, 0);
        assert!(usec > 0 && usec <= 50_000, "{usec}");
        // With a zero timeout the count answers, and the fault waits for the flush.
        timeval(&ctx, 0);
        assert_eq!(call(&mut ctx, nr::SELECT, &args), Ok(1));
        assert_eq!(ctx.space.flush_writes(), Err(Errno::EFAULT));
        // ppoll with a timeout: the same.
        space.clear_fault();
        entries(&ctx, &[(fd, events)]);
        space.read_only(SET, 8);
        let ts = BUF + 0x100;
        let mut t = Vec::new();
        t.extend_from_slice(&0i64.to_ne_bytes());
        t.extend_from_slice(&50_000_000i64.to_ne_bytes());
        poke(&ctx, ts, &t);
        assert_eq!(
            call(&mut ctx, nr::PPOLL, &[SET, 1, ts, 0, 8]),
            Err(Errno::EFAULT)
        );
        let left = peek(&ctx, ts, 16);
        let sec = i64::from_ne_bytes(left[..8].try_into().unwrap());
        let nsec = i64::from_ne_bytes(left[8..].try_into().unwrap());
        assert_eq!(sec, 0);
        assert!(nsec > 0 && nsec <= 50_000_000, "{nsec}");
        // A set it may write answers its count.
        space.clear_fault();
        poke(&ctx, SET, &set);
        timeval(&ctx, 50_000);
        assert_eq!(call(&mut ctx, nr::SELECT, &args), Ok(1));
    }
}

#[test]
fn a_wait_on_more_numbers_than_the_cache_holds_answers_each() {
    let (_world, mut ctx) = io_world();
    let pipes: Vec<(i32, i32)> = (0..4).map(|_| make_pipe(&mut ctx, O_NONBLOCK)).collect();
    poke(&ctx, BUF, b"x");
    call(&mut ctx, nr::WRITE, &[pipes[1].1 as u64, BUF, 1]).unwrap();
    const { assert!(crate::fs::fd::CACHE_SLOTS < 7) };
    let mut e: Vec<(i32, i16)> = pipes.iter().map(|&(r, _)| (r, POLLIN)).collect();
    e.extend([(pipes[2].1, POLLOUT), (999, POLLIN), (-1, POLLIN)]);
    assert_eq!(e.len(), 7);
    entries(&ctx, &e);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 7, 0]), Ok(3));
    assert_eq!(revents(&ctx, 7), [0, POLLIN, 0, 0, POLLOUT, POLLNVAL, 0]);
    entries(&ctx, &[(pipes[1].0, POLLIN)]);
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 1, 0]), Ok(1));
    // Empty pipes, a negative number past -1, and both ends of each.
    let ((r, w), (r2, w2)) = (pipes[0], pipes[2]);
    entries(
        &ctx,
        &[
            (r, POLLIN),
            (w, POLLOUT),
            (r2, POLLIN),
            (-1, POLLIN),
            (w2, POLLOUT),
            (999, POLLIN),
            (-5, POLLOUT),
        ],
    );
    assert_eq!(call(&mut ctx, nr::POLL, &[SET, 7, 0]), Ok(3));
    let got = revents(&ctx, 7);
    assert_eq!(got, [0, POLLOUT, 0, 0, POLLOUT, POLLNVAL, 0]);
    // select over the read ends answers the readable one.
    let top = pipes.iter().map(|&(r, w)| r.max(w)).max().unwrap_or(0);
    let mut set = [0u8; 8];
    for &(fd, _) in &pipes {
        set[fd as usize / 8] |= 1 << (fd % 8);
    }
    poke(&ctx, SET, &set);
    assert_eq!(
        call(&mut ctx, nr::SELECT, &[(top + 1) as u64, SET, 0, 0, 0]),
        Ok(1)
    );
    // select with a closed number among more than the cache holds: EBADF.
    set[40 / 8] |= 1 << (40 % 8);
    poke(&ctx, SET, &set);
    assert_eq!(
        call(&mut ctx, nr::SELECT, &[41, SET, 0, 0, 0]),
        Err(Errno::EBADF)
    );
}
