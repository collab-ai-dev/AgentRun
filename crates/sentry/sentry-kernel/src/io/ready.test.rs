use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::ThreadContext;
use crate::net::HostNet;
use crate::net::consts::{
    AF_INET, IP_RECVERR, IPPROTO_IP, MSG_PEEK, MSG_WAITALL, SO_RCVTIMEO, SO_SNDTIMEO, SOCK_DGRAM,
    SOCK_STREAM, SOL_SOCKET,
};
use crate::platform::{Errno, SysResult};
use crate::sys::nr;
use crate::testhost::io::{call, io_world, peek, poke};

const BUF: u64 = 0x10_0000;
const ARG: u64 = 0x7000_0000;

fn socket(ctx: &mut ThreadContext, ty: i32) -> (i32, i32) {
    let fd = call(ctx, nr::SOCKET, &[AF_INET as u64, ty as u64, 0]).unwrap() as i32;
    let raw = crate::fs::fd::file(ctx, fd).unwrap().raw().unwrap();
    (fd, raw)
}

fn set_timeout(ctx: &mut ThreadContext, fd: i32, name: i32, ms: i64) {
    let mut value = (ms / 1000).to_le_bytes().to_vec();
    value.extend_from_slice(&(ms % 1000 * 1000).to_le_bytes());
    poke(ctx, ARG, &value);
    let args = [fd as u64, SOL_SOCKET as u64, name as u64, ARG, 16];
    call(ctx, nr::SETSOCKOPT, &args).unwrap();
}

fn receive(ctx: &mut ThreadContext, fd: i32, len: u64, flags: i32) -> SysResult<u64> {
    call(
        ctx,
        nr::RECVFROM,
        &[fd as u64, BUF, len, flags as u64, 0, 0],
    )
}

/// The tries of a call beside an unread report: before the first wait, after it, after the
/// `epoll` was made, and after the change it slept for.
const TRIES: usize = 4;

#[test]
fn a_receive_beside_an_unread_report_sleeps_until_a_datagram_comes() {
    for by_read in [false, true] {
        let (world, mut ctx) = io_world();
        let (fd, raw) = socket(&mut ctx, SOCK_DGRAM);
        world.host.plant_report(raw).unwrap();
        // Runs at a wait that finds nothing ready: a call that turns never comes to one.
        world
            .host
            .on_wait(raw, move |h| h.deliver(raw, b"late").unwrap());
        let got = if by_read {
            world.space_moves_sockets(&ctx);
            call(&mut ctx, nr::READ, &[fd as u64, BUF, 16])
        } else {
            receive(&mut ctx, fd, 16, 0)
        };
        assert_eq!(got, Ok(4), "read {by_read}");
        assert_eq!(peek(&ctx, BUF, 4), b"late");
        assert!(world.host.net.receives(raw) <= TRIES, "read {by_read}");
    }
}

#[test]
fn the_timeout_ends_a_receive_beside_an_unread_report_once_for_the_call() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = socket(&mut ctx, SOCK_DGRAM);
    set_timeout(&mut ctx, fd, SO_RCVTIMEO, 60);
    world.host.plant_report(raw).unwrap();
    let start = std::time::Instant::now();
    assert_eq!(receive(&mut ctx, fd, 16, 0), Err(Errno::EAGAIN));
    assert!(start.elapsed() >= std::time::Duration::from_millis(60));
    assert!(world.host.net.receives(raw) <= TRIES);
}

#[test]
fn an_interrupt_ends_a_receive_beside_an_unread_report() {
    for (timeout, answer) in [(false, Errno::ERESTARTSYS), (true, Errno::EINTR)] {
        let (world, mut ctx) = io_world();
        let (fd, raw) = socket(&mut ctx, SOCK_DGRAM);
        if timeout {
            set_timeout(&mut ctx, fd, SO_RCVTIMEO, 60_000);
        }
        world.host.plant_report(raw).unwrap();
        let thread = Arc::clone(&ctx.thread);
        world.host.on_wait(raw, move |_| {
            thread.interrupted.store(true, Ordering::SeqCst);
        });
        assert_eq!(receive(&mut ctx, fd, 16, 0), Err(answer));
        assert!(world.host.net.receives(raw) <= TRIES);
    }
}

#[test]
fn a_connect_waits_until_the_connection_is_made() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = socket(&mut ctx, SOCK_STREAM);
    world.host.plant_report(raw).unwrap();
    for answer in [
        Errno::EINPROGRESS,
        Errno::EALREADY,
        Errno::EALREADY,
        Errno::EISCONN,
    ] {
        world.host.net.fail("connect", answer);
    }
    poke(
        &ctx,
        ARG,
        &[2, 0, 0, 80, 192, 0, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(call(&mut ctx, nr::CONNECT, &[fd as u64, ARG, 16]), Ok(0));
    assert_eq!(world.host.net.connects().len(), 4);
}

/// A TCP pair: the client's number and the real descriptors of both ends.
fn tcp_pair(ctx: &mut ThreadContext) -> (i32, i32) {
    const NAME: [u8; 16] = [2, 0, 0x1f, 0x90, 127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    let (listener, _) = socket(ctx, SOCK_STREAM);
    poke(ctx, ARG, &NAME);
    call(ctx, nr::BIND, &[listener as u64, ARG, 16]).unwrap();
    call(ctx, nr::LISTEN, &[listener as u64, 4]).unwrap();
    let (fd, raw) = socket(ctx, SOCK_STREAM);
    poke(ctx, ARG, &NAME);
    call(ctx, nr::CONNECT, &[fd as u64, ARG, 16]).unwrap();
    (fd, raw)
}

#[test]
fn a_reset_after_a_part_of_a_waitall_receive_is_the_next_calls() {
    for more in [false, true] {
        let (world, mut ctx) = io_world();
        let (fd, raw) = tcp_pair(&mut ctx);
        world.host.deliver(raw, &[1; 10]).unwrap();
        world.host.on_wait(raw, move |h| {
            if more {
                h.deliver(raw, &[2; 20]).unwrap();
            }
            h.plant_error(raw, Errno::ECONNRESET).unwrap();
        });
        let part = if more { 30 } else { 10 };
        assert_eq!(receive(&mut ctx, fd, 100, MSG_WAITALL), Ok(part));
        assert_eq!(receive(&mut ctx, fd, 100, 0), Err(Errno::ECONNRESET));
        assert_eq!(receive(&mut ctx, fd, 100, 0), Ok(0));
    }
}

#[test]
fn the_peers_end_after_a_part_of_a_waitall_receive_leaves_no_error() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = tcp_pair(&mut ctx);
    world.host.deliver(raw, &[1; 10]).unwrap();
    world.host.on_wait(raw, move |h| h.end_stream(raw).unwrap());
    assert_eq!(receive(&mut ctx, fd, 100, MSG_WAITALL), Ok(10));
    assert_eq!(receive(&mut ctx, fd, 100, 0), Ok(0));
}

#[test]
fn an_unread_report_does_not_cut_a_waitall_receive_short() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = tcp_pair(&mut ctx);
    world.host.plant_report(raw).unwrap();
    world.host.deliver(raw, &[1; 10]).unwrap();
    world
        .host
        .on_wait(raw, move |h| h.deliver(raw, &[2; 90]).unwrap());
    assert_eq!(receive(&mut ctx, fd, 100, MSG_WAITALL), Ok(100));
    // The time ends it with the part.
    world.host.deliver(raw, &[3; 10]).unwrap();
    set_timeout(&mut ctx, fd, SO_RCVTIMEO, 30);
    assert_eq!(receive(&mut ctx, fd, 100, MSG_WAITALL), Ok(10));
}

#[test]
fn a_waitall_receive_that_takes_nothing_gives_each_byte_once() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = tcp_pair(&mut ctx);
    world.host.deliver(raw, b"once").unwrap();
    assert_eq!(receive(&mut ctx, fd, 100, MSG_WAITALL | MSG_PEEK), Ok(4));
    assert_eq!(receive(&mut ctx, fd, 4, MSG_WAITALL), Ok(4));
    assert_eq!(peek(&ctx, BUF, 4), b"once");
}

#[test]
fn a_send_beside_an_unread_report_moves_every_byte() {
    for (by_write, asked) in [(false, false), (true, false), (false, true)] {
        let (world, mut ctx) = io_world();
        let (fd, raw) = tcp_pair(&mut ctx);
        world.host.plant_report(raw).unwrap();
        world.host.set_room(raw, Some(1000)).unwrap();
        // The program asked for the reports: one may be the connection's own error, which the
        // next call answers.
        if asked {
            world
                .host
                .net_setsockopt(raw, IPPROTO_IP, IP_RECVERR, &1i32.to_le_bytes())
                .unwrap();
        }
        world.host.on_wait(raw, move |h| h.make_room(raw).unwrap());
        if by_write {
            world.space_moves_sockets(&ctx);
        }
        let number = if by_write { nr::WRITE } else { nr::SENDTO };
        let got = call(&mut ctx, number, &[fd as u64, BUF, 8192, 0, 0, 0]);
        let whole = if asked { 1000 } else { 8192 };
        assert_eq!(got, Ok(whole), "write {by_write}, asked {asked}");
    }
}

#[test]
fn the_timeout_ends_a_send_beside_an_unread_report() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = tcp_pair(&mut ctx);
    world.host.plant_report(raw).unwrap();
    world.host.set_room(raw, Some(0)).unwrap();
    set_timeout(&mut ctx, fd, SO_SNDTIMEO, 30);
    assert_eq!(
        call(&mut ctx, nr::SENDTO, &[fd as u64, BUF, 64, 0, 0, 0]),
        Err(Errno::EAGAIN)
    );
    world.space_moves_sockets(&ctx);
    assert_eq!(
        call(&mut ctx, nr::WRITE, &[fd as u64, BUF, 64]),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn a_splice_beside_an_unread_report_sleeps_until_bytes_come_or_its_time_ends() {
    let (world, mut ctx) = io_world();
    let (fd, raw) = tcp_pair(&mut ctx);
    let (_r, w) = crate::testhost::io::make_pipe(&mut ctx, 0);
    world.host.plant_report(raw).unwrap();
    world
        .host
        .on_wait(raw, move |h| h.deliver(raw, b"late").unwrap());
    let args = [fd as u64, 0, w as u64, 0, 64, 0];
    assert_eq!(call(&mut ctx, nr::SPLICE, &args), Ok(4));
    assert!(world.host.net.receives(raw) <= TRIES + 1);
    set_timeout(&mut ctx, fd, SO_RCVTIMEO, 30);
    assert_eq!(call(&mut ctx, nr::SPLICE, &args), Err(Errno::EAGAIN));
}
