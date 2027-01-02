use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::fs::trees::Tree;
use crate::io::file::{O_NOCTTY, O_NONBLOCK, O_RDWR};
use crate::platform::PollEntry;
use crate::pseudo::tty::{ECHO, ICANON, ISIG};
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek, peek_i32, poke};

const BUF: u64 = 0x20_0000;
const ARG: u64 = 0x30_0000;

/// Opens a master, unlocks it, and opens its slave; answers (master, slave, index).
fn pair(ctx: &mut ThreadContext, slave_flags: u32) -> (i32, i32, u32) {
    let m = open_tree(ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    call(ctx, nr::IOCTL, &[m as u64, u64::from(TIOCGPTN), ARG]).unwrap();
    let n = peek_i32(ctx, ARG) as u32;
    // A new terminal is locked until unlocked.
    let path = format!("/{n}").into_bytes();
    assert_eq!(
        open_tree(ctx, Tree::Devpts(0), &path, O_RDWR).map(|_| ()),
        Err(Errno::EIO)
    );
    poke(ctx, ARG, &0i32.to_ne_bytes());
    call(ctx, nr::IOCTL, &[m as u64, u64::from(TIOCSPTLCK), ARG]).unwrap();
    let s = open_tree(ctx, Tree::Devpts(0), &path, O_RDWR | slave_flags).unwrap();
    (m, s, n)
}

fn write(ctx: &mut ThreadContext, fd: i32, data: &[u8]) -> SysResult<u64> {
    poke(ctx, BUF, data);
    call(ctx, nr::WRITE, &[fd as u64, BUF, data.len() as u64])
}

fn read(ctx: &mut ThreadContext, fd: i32, count: usize) -> SysResult<Vec<u8>> {
    let n = call(ctx, nr::READ, &[fd as u64, BUF + 0x1000, count as u64])?;
    Ok(peek(ctx, BUF + 0x1000, n as usize))
}

fn set_nonblock(ctx: &mut ThreadContext, fd: i32) {
    let file = crate::io::file::lookup(ctx, fd).unwrap();
    file.set_status(file.status() | O_NONBLOCK);
}

#[test]
fn a_pty_echoes_and_serves_a_canonical_line() {
    let (_world, mut ctx) = io_world();
    let (m, s, n) = pair(&mut ctx, O_NOCTTY);
    assert_eq!(n, 0);
    set_nonblock(&mut ctx, s);
    set_nonblock(&mut ctx, m);
    assert_eq!(write(&mut ctx, m, b"echo hi"), Ok(7));
    // No line yet.
    assert_eq!(read(&mut ctx, s, 100), Err(Errno::EAGAIN));
    assert_eq!(read(&mut ctx, m, 100).unwrap(), b"echo hi");
    write(&mut ctx, m, b"\r").unwrap();
    assert_eq!(read(&mut ctx, s, 100).unwrap(), b"echo hi\n");
    assert_eq!(read(&mut ctx, m, 100).unwrap(), b"\r\n");
    // The slave's output reaches the master through output processing.
    write(&mut ctx, s, b"hi\n").unwrap();
    assert_eq!(read(&mut ctx, m, 100).unwrap(), b"hi\r\n");
}

#[test]
fn a_blocking_slave_read_waits_for_a_line() {
    let (world, mut ctx) = io_world();
    let (m, s, _) = pair(&mut ctx, O_NOCTTY);
    let file = crate::io::file::lookup(&mut ctx, m).unwrap();
    let side = side_of(&file).unwrap();
    let t = Arc::clone(&side.terminal);
    let typist = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        t.master_write(b"late\n");
    });
    assert_eq!(read(&mut ctx, s, 100).unwrap(), b"late\n");
    typist.join().unwrap();
    drop(world);
}

#[test]
fn vmin_and_vtime_serve_non_canonical_reads() {
    let (_world, mut ctx) = io_world();
    let (m, s, _) = pair(&mut ctx, O_NOCTTY);
    let file = crate::io::file::lookup(&mut ctx, s).unwrap();
    let t = Arc::clone(&side_of(&file).unwrap().terminal);
    let mut tio = t.lock().termios;
    tio.lflag &= !(ICANON | ECHO | ISIG);
    tio.cc[VMIN] = 0;
    tio.cc[VTIME] = 0;
    t.set_termios(tio, false);
    // `VMIN` 0 and `VTIME` 0 answer at once.
    assert_eq!(read(&mut ctx, s, 10).unwrap(), b"");
    // `VTIME` bounds the wait for a first byte.
    tio.cc[VTIME] = 1;
    t.set_termios(tio, false);
    let start = std::time::Instant::now();
    assert_eq!(read(&mut ctx, s, 10).unwrap(), b"");
    assert!(start.elapsed() >= Duration::from_millis(90));
    // `VMIN` above 0 waits for that many bytes.
    tio.cc[VMIN] = 3;
    tio.cc[VTIME] = 0;
    t.set_termios(tio, false);
    write(&mut ctx, m, b"abcd").unwrap();
    assert_eq!(read(&mut ctx, s, 10).unwrap(), b"abcd");
}

#[test]
fn the_terminal_requests() {
    let (_world, mut ctx) = io_world();
    let (m, s, n) = pair(&mut ctx, O_NOCTTY);
    // TCGETS lands the 36 bytes.
    call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCGETS), ARG]).unwrap();
    let tio = Termios::from_bytes(&peek(&ctx, ARG, 36), &Termios::default());
    assert_eq!(tio, Termios::default());
    call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCGETS2), ARG]).unwrap();
    assert_eq!(peek(&ctx, ARG + 36, 4), 38_400u32.to_ne_bytes());
    // Window size.
    let ws: Vec<u8> = [24u16, 80, 0, 0]
        .iter()
        .flat_map(|v| v.to_ne_bytes())
        .collect();
    poke(&ctx, ARG, &ws);
    call(&mut ctx, nr::IOCTL, &[m as u64, u64::from(TIOCSWINSZ), ARG]).unwrap();
    call(
        &mut ctx,
        nr::IOCTL,
        &[s as u64, u64::from(TIOCGWINSZ), ARG + 64],
    )
    .unwrap();
    assert_eq!(peek(&ctx, ARG + 64, 8), ws);
    // Master-only requests.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCGPTN), ARG]),
        Err(Errno::ENOTTY)
    );
    call(&mut ctx, nr::IOCTL, &[m as u64, u64::from(TIOCGPTN), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), n as i32);
    // No flow control, no injected input.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCXONC), 0]),
        Err(Errno::ENOTTY)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCSTI), ARG]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCSBRK), 1]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCFLSH), 3]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, 0x1234, 0]),
        Err(Errno::ENOTTY)
    );
    // Not the controlling terminal: no foreground group to ask.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCGPGRP), ARG]),
        Err(Errno::ENOTTY)
    );
    // FIONREAD of each side.
    set_nonblock(&mut ctx, s);
    write(&mut ctx, m, b"ab\n").unwrap();
    call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(FIONREAD), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), 3);
    call(&mut ctx, nr::IOCTL, &[m as u64, u64::from(FIONREAD), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), 4);
}

#[test]
fn a_session_leader_takes_its_controlling_terminal_at_an_open() {
    let world = crate::testhost::World::new();
    let made = world
        .made_with(&crate::spawn::SpawnRequest {
            argv: vec![b"/bin/sh".to_vec()],
            new_session: true,
            ..crate::spawn::SpawnRequest::default()
        })
        .unwrap();
    let mut ctx = crate::context::ThreadContext::new(
        Arc::clone(&world.kernel),
        made.thread,
        made.process,
        made.space,
    );
    let (_m, s, _) = pair(&mut ctx, 0);
    assert!(controlling(&ctx).is_some());
    call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCGPGRP), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), ctx.process.id());
    call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCGSID), ARG]).unwrap();
    assert_eq!(peek_i32(&ctx, ARG), ctx.process.id());
    // A second TIOCSCTTY of the same terminal is 0.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCSCTTY), 0]),
        Ok(0)
    );
    // TIOCNOTTY of a leader clears the session.
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCNOTTY), 0]),
        Ok(0)
    );
    assert!(controlling(&ctx).is_none());
}

/// A leader of a new PID namespace reads its terminal's group and session as the namespace shows
/// them, and names a group so.
#[test]
fn a_terminals_group_is_named_in_the_callers_namespace() {
    let world = crate::testhost::World::new();
    // A process before it, so the table numbers the leader apart from its namespace.
    let _before = world
        .made_with(&crate::spawn::SpawnRequest {
            argv: vec![b"/bin/sh".to_vec()],
            ..crate::spawn::SpawnRequest::default()
        })
        .unwrap();
    let made = world
        .made_with(&crate::spawn::SpawnRequest {
            argv: vec![b"/bin/sh".to_vec()],
            new_session: true,
            new_pid_ns: true,
            ..crate::spawn::SpawnRequest::default()
        })
        .unwrap();
    let mut ctx = crate::context::ThreadContext::new(
        Arc::clone(&world.kernel),
        made.thread,
        made.process,
        made.space,
    );
    assert_ne!(ctx.process.id(), 1);
    let (_m, s, _) = pair(&mut ctx, 0);
    for request in [TIOCGPGRP, TIOCGSID] {
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(request), ARG]).unwrap();
        assert_eq!(peek_i32(&ctx, ARG), 1, "{request:#x}");
    }
    poke(&ctx, ARG, &1i32.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCSPGRP), ARG]),
        Ok(0)
    );
    assert_eq!(controlling(&ctx).unwrap().foreground(), ctx.process.id());
    // The table's number of the leader names no group in its namespace.
    let table_id = ctx.process.id();
    poke(&ctx, ARG, &table_id.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCSPGRP), ARG]),
        Err(Errno::ESRCH)
    );
}

#[test]
fn tiocgptpeer_opens_a_slave_by_its_flags() {
    let (_world, mut ctx) = io_world();
    let m = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[m as u64, u64::from(TIOCGPTPEER), u64::from(O_RDWR)]
        ),
        Err(Errno::EIO)
    );
    poke(&ctx, ARG, &0i32.to_ne_bytes());
    call(&mut ctx, nr::IOCTL, &[m as u64, u64::from(TIOCSPTLCK), ARG]).unwrap();
    assert_eq!(
        call(
            &mut ctx,
            nr::IOCTL,
            &[
                m as u64,
                u64::from(TIOCGPTPEER),
                u64::from(crate::io::file::O_PATH)
            ]
        ),
        Err(Errno::EINVAL)
    );
    let s = call(
        &mut ctx,
        nr::IOCTL,
        &[
            m as u64,
            u64::from(TIOCGPTPEER),
            u64::from(O_RDWR | O_NOCTTY),
        ],
    )
    .unwrap() as i32;
    write(&mut ctx, s, b"x").unwrap();
    set_nonblock(&mut ctx, m);
    assert_eq!(read(&mut ctx, m, 10).unwrap(), b"x");
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCGPTPEER), 0]),
        Err(Errno::EIO)
    );
}

#[test]
fn the_masters_close_hangs_the_slave_up() {
    let (_world, mut ctx) = io_world();
    let (m, s, n) = pair(&mut ctx, O_NOCTTY);
    crate::fs::fd::close(&mut ctx, m).unwrap();
    // The slave reads 0, writes `EIO`, and every request answers `EIO`.
    assert_eq!(read(&mut ctx, s, 10).unwrap(), b"");
    assert_eq!(write(&mut ctx, s, b"x"), Err(Errno::EIO));
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TCGETS), ARG]),
        Err(Errno::EIO)
    );
    assert_eq!(
        call(&mut ctx, nr::IOCTL, &[s as u64, u64::from(TIOCSPGRP), ARG]),
        Err(Errno::ENOTTY)
    );
    // The node is gone with its master.
    let path = format!("/{n}").into_bytes();
    assert_eq!(
        open_tree(&mut ctx, Tree::Devpts(0), &path, O_RDWR).map(|_| ()),
        Err(Errno::ENOENT)
    );
}

#[test]
fn devpts_numbers_from_the_lowest_free_index_and_frees_a_closed_pair() {
    let (_world, mut ctx) = io_world();
    let a = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    let b = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    let ptn = |ctx: &mut ThreadContext, fd: i32| {
        call(ctx, nr::IOCTL, &[fd as u64, u64::from(TIOCGPTN), ARG]).unwrap();
        peek_i32(ctx, ARG)
    };
    assert_eq!((ptn(&mut ctx, a), ptn(&mut ctx, b)), (0, 1));
    // A pair whose master closes before a slave opens frees its number.
    crate::fs::fd::close(&mut ctx, a).unwrap();
    let c = open_tree(&mut ctx, Tree::Dev, b"/ptmx", O_RDWR).unwrap();
    assert_eq!(ptn(&mut ctx, c), 0);
    assert_eq!(ctx.kernel.pseudo.devpts.indexes(), [0, 1]);
}

#[test]
fn devpts_options() {
    let o = Options::parse(b"newinstance,ptmxmode=0666,mode=620,gid=5,max=4").unwrap();
    assert_eq!(
        o,
        Options {
            ptmxmode: 0o666,
            mode: 0o620,
            uid: None,
            gid: Some(5),
            max: 4,
        }
    );
    assert_eq!(Options::parse(b"").unwrap(), Options::new_instance());
    assert_eq!(Options::parse(b"bogus"), Err(Errno::EINVAL));
    assert_eq!(Options::parse(b"max=1048577"), Err(Errno::EINVAL));
    let host: Arc<dyn crate::platform::Host> = Arc::new(crate::testhost::TestHost::new());
    let d = Devpts::new(
        1,
        Options {
            max: 1,
            ..Options::first()
        },
        Arc::new(Hangups::default()),
    );
    let t = d.allocate(&host, (0, 0)).unwrap();
    assert_eq!(d.allocate(&host, (0, 0)).map(|_| ()), Err(Errno::ENOSPC));
    assert_eq!(*t.node.lock(), (0, 5, 0o620));
}

#[test]
fn a_terminal_polls_through_its_state() {
    let (_world, mut ctx) = io_world();
    let (m, s, _) = pair(&mut ctx, O_NOCTTY);
    let entries = |ctx: &ThreadContext| {
        let mut b = Vec::new();
        for fd in [s, m] {
            let e = PollEntry {
                fd,
                events: crate::platform::POLLIN | crate::platform::POLLOUT,
                revents: 0,
            };
            b.extend_from_slice(&e.fd.to_ne_bytes());
            b.extend_from_slice(&e.events.to_ne_bytes());
            b.extend_from_slice(&0i16.to_ne_bytes());
        }
        poke(ctx, ARG, &b);
    };
    entries(&ctx);
    assert_eq!(call(&mut ctx, nr::POLL, &[ARG, 2, 0]), Ok(2));
    let revents = |ctx: &ThreadContext, i: u64| {
        let b = peek(ctx, ARG + i * 8 + 6, 2);
        i16::from_ne_bytes([b[0], b[1]])
    };
    // Room on both sides, input on neither.
    assert_eq!(revents(&ctx, 0) & crate::platform::POLLIN, 0);
    assert_ne!(revents(&ctx, 0) & crate::platform::POLLOUT, 0);
    write(&mut ctx, m, b"q\n").unwrap();
    entries(&ctx);
    call(&mut ctx, nr::POLL, &[ARG, 2, 0]).unwrap();
    assert_ne!(revents(&ctx, 0) & crate::platform::POLLIN, 0);
    assert_ne!(revents(&ctx, 1) & crate::platform::POLLIN, 0, "the echo");
}

#[test]
fn a_terminals_stat_names_its_node_as_its_path_does() {
    let (_world, mut ctx) = io_world();
    let (m, s, n) = pair(&mut ctx, O_NOCTTY);
    let fstat = |ctx: &mut ThreadContext, fd: i32| {
        call(ctx, nr::FSTAT, &[fd as u64, BUF]).unwrap();
        let b = peek(ctx, BUF, 16);
        (
            u64::from_ne_bytes(b[..8].try_into().unwrap()),
            u64::from_ne_bytes(b[8..16].try_into().unwrap()),
        )
    };
    let of_path = |ctx: &ThreadContext, tree: Tree, inner: &[u8]| {
        let node = crate::pseudo::trees::resolve(ctx, tree, inner).unwrap();
        let st = crate::pseudo::trees::stat_of(ctx, tree, inner, &node).unwrap();
        (st.dev, st.ino)
    };
    let slave_path = format!("/{n}").into_bytes();
    assert_eq!(
        fstat(&mut ctx, s),
        of_path(&ctx, Tree::Devpts(0), &slave_path)
    );
    assert_eq!(fstat(&mut ctx, m), of_path(&ctx, Tree::Dev, b"/ptmx"));
}
