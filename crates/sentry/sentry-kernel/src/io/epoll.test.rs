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
fn a_one_shot_interest_of_a_terminal_reports_once_for_both_sides() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let m = open_tree(&mut ctx, Tree::Dev, b"/ptmx", crate::io::file::O_RDWR).unwrap();
    let both = EPOLLIN | EPOLLOUT | EPOLLONESHOT;
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, m, both, 3).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLOUT, 3)]);
    // The room fired: input reports nothing before the interest is armed again.
    let file = crate::io::file::lookup(&mut ctx, m).unwrap();
    let t = Arc::clone(&crate::pseudo::pty::side_of(&file).unwrap().terminal);
    t.slave_write(b"out").unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
    ctl(&mut ctx, ep, EPOLL_CTL_MOD, m, both, 4).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN | EPOLLOUT, 4)]);
    assert!(take(&mut ctx, ep, 8).is_empty());
    // A wait for one event takes one side, and the other is spent with it.
    ctl(&mut ctx, ep, EPOLL_CTL_MOD, m, both, 5).unwrap();
    assert_eq!(take(&mut ctx, ep, 1).len(), 1);
    assert!(take(&mut ctx, ep, 8).is_empty());
}

#[test]
fn a_one_shot_interest_spent_on_a_stale_mirror_reports_the_next_signal() {
    use crate::signals::{SFD_NONBLOCK, SigInfo, send_process};
    use crate::task::pending::bit;
    let (world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let usr1 = crate::signals::SIGUSR1;
    ctx.thread
        .signals
        .blocked
        .store(bit(usr1), std::sync::atomic::Ordering::SeqCst);
    poke(&ctx, BUF, &bit(usr1).to_ne_bytes());
    let args = [u64::MAX, BUF, 8, u64::from(SFD_NONBLOCK)];
    let sfd = call(&mut ctx, nr::SIGNALFD4, &args).unwrap() as i32;
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, sfd, EPOLLIN | EPOLLONESHOT, 2).unwrap();
    let file = lookup(&mut ctx, sfd).unwrap();
    let PollSource::Fd(mirror) = poll_source(&file) else {
        panic!("a signalfd polls its mirror");
    };
    crate::platform::HostCore::write(&*world.host, mirror, &1u64.to_ne_bytes()).unwrap();
    assert!(take(&mut ctx, ep, 8).is_empty());
    let sent = SigInfo::sent(usr1, crate::signals::SI_QUEUE, 9, 0);
    send_process(&world.kernel, &ctx.process, sent, false).unwrap();
    assert_eq!(take(&mut ctx, ep, 8), [(EPOLLIN, 2)]);
    // It reported: now it is spent.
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

/// The tables of an `epoll` agree with each other.
fn check_tables(e: &Epoll) {
    let interests = e.interests.lock();
    let rooms = e.rooms.lock();
    assert_eq!(interests.named.len(), interests.map.len());
    for (key, i) in &interests.map {
        let name = (i.number, i.file.as_ptr() as usize);
        assert_eq!(interests.named.get(&name), Some(key));
        assert_eq!(interests.holding.contains(key), i.holds());
        if let Shape::Terminal { room } = i.shape {
            assert_eq!(interests.terminals.get(&name.1), Some(&i.number));
            assert!(room.is_none_or(|r| rooms.map.get(&r) == Some(key)));
        }
    }
    assert!(rooms.map.values().all(|k| interests.map.contains_key(k)));
    assert_eq!(interests.map.len() + rooms.map.len(), e.len());
}

#[test]
fn a_table_of_many_interests_keeps_few_dead_ones() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let efile = crate::io::file::lookup(&mut ctx, ep).unwrap();
    let e = epoll_of(&efile).unwrap();
    let mut live: Vec<(i32, i32)> = Vec::new();
    let mut most = 0;
    for round in 0..400u64 {
        let (r, w) = make_pipe(&mut ctx, O_NONBLOCK);
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, round).unwrap();
        assert_eq!(
            ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, round),
            Err(Errno::EEXIST)
        );
        live.push((r, w));
        // Three connections of four end without a word to the `epoll`.
        if round % 4 != 0 {
            let (r, w) = live.remove(live.len() / 2);
            crate::fs::fd::close(&mut ctx, r).unwrap();
            crate::fs::fd::close(&mut ctx, w).unwrap();
        }
        most = most.max(e.len());
        if round % 50 == 0 {
            check_tables(e);
        }
    }
    check_tables(e);
    assert_eq!(live.len(), 100);
    assert!(most <= FIRST_SWEEP.max(2 * live.len()), "{most}");
    // Each that lives is found, and the dead ones say nothing.
    for (i, &(r, w)) in live.iter().enumerate() {
        ctl(&mut ctx, ep, EPOLL_CTL_MOD, r, EPOLLIN, i as u64).unwrap();
        write(&mut ctx, w, b"x");
    }
    let mut got: Vec<u64> = take(&mut ctx, ep, 1000).iter().map(|e| e.1).collect();
    got.sort_unstable();
    assert_eq!(got, (0..live.len() as u64).collect::<Vec<_>>());
    for &(r, _) in &live {
        ctl(&mut ctx, ep, EPOLL_CTL_DEL, r, 0, 0).unwrap();
        assert_eq!(
            ctl(&mut ctx, ep, EPOLL_CTL_DEL, r, 0, 0),
            Err(Errno::ENOENT)
        );
    }
    check_tables(e);
}

#[test]
fn a_dead_interest_gives_up_its_number_and_its_duplicate() {
    let (_world, mut ctx) = io_world();
    let ep = epoll(&mut ctx);
    let efile = crate::io::file::lookup(&mut ctx, ep).unwrap();
    let e = epoll_of(&efile).unwrap();
    // A file under two numbers: the second interest holds a duplicate.
    let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
    let file = crate::io::file::lookup(&mut ctx, r).unwrap();
    let real = file.raw().unwrap();
    let r2 = crate::fs::fd::install(&mut ctx, Arc::clone(&file), 0, false).unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 1).unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, r2, EPOLLIN, 2).unwrap();
    assert_eq!(e.interests.lock().holding.len(), 1);
    drop(file);
    crate::fs::fd::close(&mut ctx, r).unwrap();
    crate::fs::fd::close(&mut ctx, r2).unwrap();
    // The next call takes the one with the duplicate out, and leaves the other.
    let (other, _w2) = make_pipe(&mut ctx, O_NONBLOCK);
    let other_real = crate::io::file::lookup(&mut ctx, other)
        .unwrap()
        .raw()
        .unwrap();
    ctl(&mut ctx, ep, EPOLL_CTL_ADD, other, EPOLLIN, 3).unwrap();
    assert!(e.interests.lock().holding.is_empty());
    assert!(other_real == real || e.interests.lock().is_dead(real));
    check_tables(e);
    // The dead one's number is another file's: its interest makes way.
    let mut reused = None;
    for _ in 0..64 {
        let (r, _w) = make_pipe(&mut ctx, O_NONBLOCK);
        let file = crate::io::file::lookup(&mut ctx, r).unwrap();
        if file.raw() == Some(real) {
            reused = Some(r);
            break;
        }
    }
    if let Some(r) = reused {
        ctl(&mut ctx, ep, EPOLL_CTL_ADD, r, EPOLLIN, 4).unwrap();
        assert!(!e.interests.lock().is_dead(real));
        assert!(e.interests.lock().holding.is_empty());
    }
    check_tables(e);
}
