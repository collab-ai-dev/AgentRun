use std::sync::Arc;

use super::*;
use crate::fs::trees::Tree;
use crate::io::file::O_NONBLOCK;
use crate::testhost::io::{
    call, install_real, io_world, make_pipe, open_tree, peek, poke, regular_file,
};

const EV: u64 = 0x40_0000;
const OUT: u64 = 0x41_0000;
const BUF: u64 = 0x42_0000;

fn event(ctx: &ThreadContext, events: u32, data: u64) {
    let mut b = Vec::new();
    b.extend_from_slice(&events.to_ne_bytes());
    b.extend_from_slice(&data.to_ne_bytes());
    poke(ctx, EV, &b);
}

fn ctl(
    ctx: &mut ThreadContext,
    ep: i32,
    op: u32,
    fd: i32,
    events: u32,
    data: u64,
) -> SysResult<u64> {
    event(ctx, events, data);
    call(
        ctx,
        nr::EPOLL_CTL,
        &[ep as u64, u64::from(op), fd as u64, EV],
    )
}

/// Waits with no timeout; answers each (events, data).
fn take(ctx: &mut ThreadContext, ep: i32, max: u64) -> Vec<(u32, u64)> {
    let n = call(ctx, nr::EPOLL_WAIT, &[ep as u64, OUT, max, 0]).unwrap() as usize;
    let b = peek(ctx, OUT, n * EVENT_SIZE);
    b.chunks_exact(EVENT_SIZE)
        .map(|c| {
            (
                u32::from_ne_bytes([c[0], c[1], c[2], c[3]]),
                u64::from_ne_bytes(c[4..12].try_into().unwrap()),
            )
        })
        .collect()
}

fn write(ctx: &mut ThreadContext, fd: i32, data: &[u8]) {
    poke(ctx, BUF, data);
    call(ctx, nr::WRITE, &[fd as u64, BUF, data.len() as u64]).unwrap();
}

fn epoll(ctx: &mut ThreadContext) -> i32 {
    call(ctx, nr::EPOLL_CREATE1, &[0]).unwrap() as i32
}

#[test]
fn a_level_triggered_interest_reports_until_drained() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 7).unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
    write(&mut ctx, w, b"abc");
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 7)]);
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 7)]);
    call(&mut ctx, nr::READ, &[r as u64, BUF, 10]).unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
}

#[test]
fn an_edge_triggered_interest_reports_each_new_edge_once() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN | EPOLLET, 9).unwrap();
    write(&mut ctx, w, b"a");
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 9)]);
    // Still readable, but no new edge.
    assert!(take(&mut ctx, ep, 8).is_empty());
    write(&mut ctx, w, b"b");
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 9)]);
    // A one-shot interest fires once, until modified.
    ctl(&mut ctx, ep, EPOLL_CTL_MOD, r, EPOLLIN | EPOLLONESHOT, 10).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 10)]);
    assert!(take(&mut ctx, ep, 8).is_empty());
    ctl(&mut ctx, ep, EPOLL_CTL_MOD, r, EPOLLIN, 11).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 11)]);
}

#[test]
fn a_blocking_wait_wakes_at_a_write() {
    let (world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 1).unwrap();
    let wraw = crate::io::file::lookup(&mut ctx, w).unwrap().raw().unwrap();
    let host = Arc::clone(&world.host);
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        crate::io::HostIo::io_write(&*host, wraw, b"x", None).unwrap();
    });
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[ep as u64, OUT, 4, u64::MAX]),
        Ok(1)
    );
    writer.join().unwrap();
    // A timeout passes with nothing.
    call(&mut ctx, nr::READ, &[r as u64, BUF, 10]).unwrap();
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[ep as u64, OUT, 4, 10]),
        Ok(0)
    );
}

#[test]
fn epoll_ctl_checks_in_the_kernels_order() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, _w) = make_pipe(&mut ctx, 0);
    let f = install_real(
        &mut ctx,
        regular_file(b"x"),
        FileKind::Regular,
        crate::io::file::O_RDWR,
    );
    // The event is read first, but for a delete.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        call(
            &mut ctx,
            nr::EPOLL_CTL,
            &[999, u64::from(EPOLL_CTL_ADD), 999, top]
        ),
        Err(Errno::EFAULT)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::EPOLL_CTL,
            &[999, u64::from(EPOLL_CTL_DEL), 999, top]
        ),
        Err(Errno::EBADF)
    );
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, 999, EPOLLIN, 0),
        Err(Errno::EBADF)
    );
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, f, EPOLLIN, 0),
        Err(Errno::EPERM)
    );
    assert_eq!(
        ctl(&mut ctx, r, EPOLL_CTL_ADD, r, EPOLLIN, 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, ep, EPOLLIN, 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_MOD, r, EPOLLIN, 0),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_DEL, r, 0, 0),
        Err(Errno::ENOENT)
    );
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 0).unwrap();
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 0),
        Err(Errno::EEXIST)
    );
    assert_eq!(ctl(&mut ctx, ep, 9, r, EPOLLIN, 0), Err(Errno::EINVAL));
    // `EPOLLEXCLUSIVE`.
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_MOD, r, EPOLLIN | EPOLLEXCLUSIVE, 0),
        Err(Errno::EINVAL)
    );
    let (r2, _w2) = make_pipe(&mut ctx, 0);
    assert_eq!(
        ctl(
            &mut ctx,
            ep,
            EPOLL_CTL_ADD,
            r2,
            EPOLLIN | EPOLLRDHUP | EPOLLEXCLUSIVE,
            0
        ),
        Err(Errno::EINVAL)
    );
    let ep2 = epoll(&mut ctx);
    assert_eq!(
        ctl(
            &mut ctx,
            ep,
            EPOLL_CTL_ADD,
            ep2,
            EPOLLIN | EPOLLEXCLUSIVE,
            0
        ),
        Err(Errno::EINVAL)
    );
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r2, EPOLLIN | EPOLLEXCLUSIVE, 0).unwrap();
    // `/dev/random` is pollable; `/dev/urandom` and `/dev/null` are not.
    let random = open_tree(&mut ctx, Tree::Dev, b"/random", 0).unwrap();
    let urandom = open_tree(&mut ctx, Tree::Dev, b"/urandom", 0).unwrap();
    assert_eq!(
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, urandom, EPOLLIN, 0),
        Err(Errno::EPERM)
    );
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, random, EPOLLIN | EPOLLOUT, 5).unwrap();
    let ep3 = epoll(&mut ctx);
    ctl(&mut ctx, ep3, EPOLL_CTL_ADD, random, EPOLLIN | EPOLLOUT, 5).unwrap();
    assert_eq!(take(&mut ctx, ep3, 4), [(EPOLLIN, 5)]);
}

#[test]
fn the_waits_check_maxevents_before_the_descriptor() {
    let (_world, mut ctx) = io_world();
    let (r, _w) = make_pipe(&mut ctx, 0);
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[999, OUT, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::EPOLL_WAIT,
            &[999, OUT, (i32::MAX / 12 + 1) as u64, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[999, OUT, 1, 0]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[r as u64, OUT, 1, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, nr::EPOLL_CREATE, &[0]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, nr::EPOLL_CREATE1, &[1]), Err(Errno::EINVAL));
    let ep = epoll(&mut ctx);
    assert_eq!(
        call(&mut ctx, nr::EPOLL_PWAIT, &[ep as u64, OUT, 1, 0, EV, 4]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_duplicate_descriptor_is_its_own_interest() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let file = crate::io::file::lookup(&mut ctx, r).unwrap();
    let r2 = crate::fs::fd::install(&mut ctx, Arc::clone(&file), 0, false).unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 1).unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r2, EPOLLIN, 2).unwrap();
    write(&mut ctx, w, b"z");
    let mut got = take(&mut ctx, ep, 8);
    got.sort_unstable();
    assert_eq!(got, [(EPOLLIN, 1), (EPOLLIN, 2)]);
    // A wait takes the interests of a file that died out of the real `epoll`.
    let epoll = epoll_of(&crate::io::file::lookup(&mut ctx, ep).unwrap())
        .map(|e| e.len())
        .unwrap();
    assert_eq!(epoll, 2);
    drop(file);
    crate::fs::fd::close(&mut ctx, r).unwrap();
    crate::fs::fd::close(&mut ctx, r2).unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
    let efile = crate::io::file::lookup(&mut ctx, ep).unwrap();
    assert_eq!(epoll_of(&efile).unwrap().len(), 0);
}

#[test]
fn a_terminals_read_and_room_events_merge_into_one_record() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let m = open_tree(&mut ctx, Tree::Dev, b"/ptmx", crate::io::file::O_RDWR).unwrap();
    // A second interest: the capacity of a wait grows with the interests.
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 1).unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, m, EPOLLIN | EPOLLOUT, 3).unwrap();
    // Room, no input.
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLOUT, 3)]);
    let file = crate::io::file::lookup(&mut ctx, m).unwrap();
    let t = Arc::clone(&crate::pseudo::pty::side_of(&file).unwrap().terminal);
    t.slave_write(b"out").unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN | EPOLLOUT, 3)]);
    // Without EPOLLOUT the room mirror leaves.
    ctl(&mut ctx, ep, EPOLL_CTL_MOD, m, EPOLLIN, 4).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 4)]);
    ctl(&mut ctx, ep, EPOLL_CTL_DEL, m, 0, 0).unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
}

#[test]
fn a_signalfd_interest_reports_its_signal_and_not_a_stale_mirror() {
    use crate::signals::{SFD_NONBLOCK, SigInfo, send_process};
    use crate::task::pending::bit;
    let (world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
    let usr1 = crate::signals::SIGUSR1;
    ctx.thread
        .signals
        .blocked
        .store(bit(usr1), std::sync::atomic::Ordering::SeqCst);
    poke(&ctx, BUF, &bit(usr1).to_ne_bytes());
    let sfd = call(
        &mut ctx,
        nr::SIGNALFD4,
        &[u64::MAX, BUF, 8, u64::from(SFD_NONBLOCK)],
    )
    .unwrap() as i32;
    assert_eq!(ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 1), Ok(0));
    assert_eq!(ctl(&mut ctx, ep, EPOLL_CTL_ADD, sfd, EPOLLIN, 2), Ok(0));
    // A plain interest reports alone.
    write(&mut ctx, w, b"x");
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 1)]);
    // A sent signal shows on the signalfd's interest, in the same wait as the unread pipe.
    send_process(
        &world.kernel,
        &ctx.process,
        SigInfo::sent(usr1, crate::signals::SI_QUEUE, 9, 0),
        false,
    )
    .unwrap();
    let mut both = take(&mut ctx, ep, 8);
    both.sort_by_key(|&(_, data)| data);
    assert_eq!(both, [(EPOLLIN, 1), (EPOLLIN, 2)]);
    // Once read, a mirror set by hand is no event while another interest is ready.
    assert_eq!(call(&mut ctx, nr::READ, &[sfd as u64, BUF, 128]), Ok(128));
    let file = lookup(&mut ctx, sfd).unwrap();
    let PollSource::Fd(mirror) = poll_source(&file) else {
        panic!("a signalfd polls its mirror");
    };
    crate::platform::HostCore::write(&*world.host, mirror, &1u64.to_ne_bytes()).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 1)]);
    // Nor once nothing else is.
    poke(&ctx, BUF, &[0u8; 8]);
    call(&mut ctx, nr::READ, &[r as u64, BUF, 1]).unwrap();
    assert_eq!(
        call(&mut ctx, nr::EPOLL_WAIT, &[ep as u64, OUT, 8, 0]),
        Ok(0)
    );
}
