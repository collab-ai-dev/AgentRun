use std::sync::Arc;

use super::consts::*;
use super::*;
use crate::context::ThreadContext;
use crate::fs::fd as fds;
use crate::platform::{Errno, SpaceCore};
use crate::refusal::RefusalKind;
use crate::spawn::SpawnRequest;
use crate::sys::Handler;
use crate::testhost::World;

const HDR: u64 = 0x1000;
const IOV: u64 = 0x2000;
const DATA: u64 = 0x3000;
const CTL: u64 = 0x4000;
const NAME: u64 = 0x5000;
const LEN: u64 = 0x6000;
const VAL: u64 = 0x7000;

fn context_of(world: &World, uid: u32) -> ThreadContext {
    let made = world
        .made_with(&SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            uid,
            gid: uid,
            ..SpawnRequest::default()
        })
        .unwrap();
    ThreadContext::new(
        Arc::clone(&world.kernel),
        made.thread,
        made.process,
        made.space,
    )
}

fn call(ctx: &mut ThreadContext, h: Handler, args: &[u64]) -> SysResult<u64> {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    h(ctx)
}

fn poke(world: &World, ctx: &ThreadContext, addr: u64, b: &[u8]) {
    world.space_of(ctx).poke(addr, b);
}

fn peek(world: &World, ctx: &ThreadContext, addr: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    world.space_of(ctx).read(addr, &mut b).unwrap();
    b
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn cmsg(level: i32, ty: i32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    cmsg::push(&mut out, level, ty, data);
    out
}

/// A send's message header: one range of `data`, a name and a control.
fn send_hdr(world: &World, ctx: &ThreadContext, data: &[u8], name: Option<&[u8]>, control: &[u8]) {
    poke(world, ctx, DATA, data);
    let mut iov = DATA.to_le_bytes().to_vec();
    iov.extend_from_slice(&(data.len() as u64).to_le_bytes());
    poke(world, ctx, IOV, &iov);
    if let Some(n) = name {
        poke(world, ctx, NAME, n);
    }
    poke(world, ctx, CTL, control);
    let mut h = Vec::new();
    h.extend_from_slice(&(if name.is_some() { NAME } else { 0 }).to_le_bytes());
    h.extend_from_slice(&(name.map_or(0, <[u8]>::len) as u64).to_le_bytes());
    h.extend_from_slice(&IOV.to_le_bytes());
    h.extend_from_slice(&1u64.to_le_bytes());
    h.extend_from_slice(&(if control.is_empty() { 0 } else { CTL }).to_le_bytes());
    h.extend_from_slice(&(control.len() as u64).to_le_bytes());
    h.extend_from_slice(&0u64.to_le_bytes());
    poke(world, ctx, HDR, &h);
}

/// A receive's message header: one range of `len` bytes, a name of 128 bytes and `room` bytes of
/// control.
fn recv_hdr(world: &World, ctx: &ThreadContext, len: u64, room: u64) {
    let mut iov = DATA.to_le_bytes().to_vec();
    iov.extend_from_slice(&len.to_le_bytes());
    poke(world, ctx, IOV, &iov);
    let mut h = Vec::new();
    h.extend_from_slice(&NAME.to_le_bytes());
    h.extend_from_slice(&128u64.to_le_bytes());
    h.extend_from_slice(&IOV.to_le_bytes());
    h.extend_from_slice(&1u64.to_le_bytes());
    h.extend_from_slice(&(if room == 0 { 0 } else { CTL }).to_le_bytes());
    h.extend_from_slice(&room.to_le_bytes());
    h.extend_from_slice(&0u64.to_le_bytes());
    poke(world, ctx, HDR, &h);
}

fn pair(world: &World, ctx: &mut ThreadContext, ty: i32) -> (i32, i32) {
    call(ctx, calls::socketpair, &[AF_UNIX as u64, ty as u64, 0, VAL]).unwrap();
    let b = peek(world, ctx, VAL, 8);
    (i32_at(&b, 0), i32_at(&b, 4))
}

fn setopt(
    world: &World,
    ctx: &mut ThreadContext,
    fd: i32,
    level: i32,
    name: i32,
    v: &[u8],
) -> SysResult<u64> {
    poke(world, ctx, VAL, v);
    call(
        ctx,
        calls::setsockopt,
        &[fd as u64, level as u64, name as u64, VAL, v.len() as u64],
    )
}

fn getopt(
    world: &World,
    ctx: &mut ThreadContext,
    fd: i32,
    level: i32,
    name: i32,
    len: i32,
) -> SysResult<Vec<u8>> {
    poke(world, ctx, LEN, &len.to_le_bytes());
    call(
        ctx,
        calls::getsockopt,
        &[fd as u64, level as u64, name as u64, VAL, LEN],
    )?;
    let n = i32_at(&peek(world, ctx, LEN, 4), 0);
    Ok(peek(world, ctx, VAL, n.clamp(0, len) as usize))
}

fn abstract_addr(name: &[u8]) -> Vec<u8> {
    let mut a = vec![1, 0, 0];
    a.extend_from_slice(name);
    a
}

fn bind_to(world: &World, ctx: &mut ThreadContext, fd: i32, a: &[u8]) -> SysResult<u64> {
    poke(world, ctx, NAME, a);
    call(ctx, calls::bind, &[fd as u64, NAME, a.len() as u64])
}

fn connect_to(world: &World, ctx: &mut ThreadContext, fd: i32, a: &[u8]) -> SysResult<u64> {
    poke(world, ctx, NAME, a);
    call(ctx, calls::connect, &[fd as u64, NAME, a.len() as u64])
}

fn socket(ctx: &mut ThreadContext, family: i32, ty: i32, protocol: i32) -> SysResult<i32> {
    call(
        ctx,
        calls::socket,
        &[family as u64, ty as u64, protocol as u64],
    )
    .map(|n| n as i32)
}

#[test]
fn the_socket_calls_are_registered_once() {
    let t = crate::sys::CallTable::build();
    assert!(t.duplicates().is_empty());
    for n in [nr::SOCKET, nr::RECVMMSG, nr::ACCEPT4, nr::GETSOCKOPT] {
        assert!(matches!(t.arm(u64::from(n)), crate::sys::Arm::Handler(_)));
    }
}

#[test]
fn socket_installs_a_whole_record_and_answers_the_errno_table() {
    let world = World::new();
    let mut ctx = world.context();
    let fd = socket(&mut ctx, AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0).unwrap();
    let file = fds::file(&mut ctx, fd).unwrap();
    assert_eq!(file.kind, fds::FileKind::Socket);
    assert_ne!(file.status() & 0o4000, 0);
    let s = tokens::socket_of(&file).unwrap();
    assert_eq!(s.kind.family, AF_INET);
    assert!(s.half.is_none());
    assert_eq!(socket(&mut ctx, AF_INET, SOCK_RAW, 1), Err(Errno::EPERM));
    assert_eq!(socket(&mut ctx, 17, SOCK_RAW, 0), Err(Errno::EAFNOSUPPORT));
    assert_eq!(socket(&mut ctx, AF_UNIX, SOCK_RAW, 0).map(|_| ()), Ok(()));
    // A call on a descriptor that holds no socket: EBADF, then ENOTSOCK.
    assert_eq!(call(&mut ctx, calls::listen, &[999, 1]), Err(Errno::EBADF));
}

#[test]
fn a_failed_socketpair_leaves_no_descriptor() {
    let world = World::new();
    let mut ctx = world.context();
    let mut limits = ctx.process.state.lock().rlimits;
    limits
        .set(crate::task::rlimit::RLIMIT_NOFILE, 1, 1)
        .unwrap();
    ctx.process.publish_limits(&limits);
    assert_eq!(
        call(
            &mut ctx,
            calls::socketpair,
            &[AF_UNIX as u64, SOCK_STREAM as u64, 0, VAL]
        ),
        Err(Errno::EMFILE)
    );
    assert!(fds::table(&mut ctx).is_empty());
    let world = World::new();
    let mut ctx = world.context();
    world.space_of(&ctx).fault_at(VAL + 4);
    assert_eq!(
        call(
            &mut ctx,
            calls::socketpair,
            &[AF_UNIX as u64, SOCK_STREAM as u64, 0, VAL]
        ),
        Err(Errno::EFAULT)
    );
    assert!(fds::table(&mut ctx).is_empty());
    assert_eq!(
        call(
            &mut ctx,
            calls::socketpair,
            &[AF_INET as u64, SOCK_STREAM as u64, 0, VAL]
        ),
        Err(Errno::EOPNOTSUPP)
    );
}

#[test]
fn a_unix_pair_passes_descriptors_and_credentials() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    let x = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    // Named credentials of the sender's own PID and IDs, and one descriptor.
    let pid = ctx.process.id();
    let mut creds = pid.to_le_bytes().to_vec();
    creds.extend_from_slice(&0u32.to_le_bytes());
    creds.extend_from_slice(&0u32.to_le_bytes());
    let mut control = cmsg(SOL_SOCKET, SCM_RIGHTS, &x.to_le_bytes());
    control.extend(cmsg(SOL_SOCKET, SCM_CREDENTIALS, &creds));
    send_hdr(&world, &ctx, b"hi", None, &control);
    assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(2));
    // The guest got a file token and a credential token, and no credentials.
    assert_eq!(world.kernel.net.flight.lock().len(), 1);
    let testhost_send = world.host.net.last_send().unwrap();
    let got = cmsg::parse_received(&testhost_send.1);
    assert_eq!(got.rights.len(), 2);
    assert!(got.creds.is_none());
    assert_eq!(
        testhost_send.2 & (MSG_DONTWAIT | MSG_NOSIGNAL),
        MSG_DONTWAIT | MSG_NOSIGNAL
    );
    // The receiver installs the same open file and reads the sender.
    recv_hdr(&world, &ctx, 16, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(2));
    assert_eq!(peek(&world, &ctx, DATA, 2), b"hi");
    let h = peek(&world, &ctx, HDR, 56);
    let clen = u64::from_le_bytes(h[40..48].try_into().unwrap()) as usize;
    let r = cmsg::parse_received(&peek(&world, &ctx, CTL, clen));
    assert_eq!(r.creds, Some((pid, 0, 0)));
    assert_eq!(r.rights.len(), 1);
    let y = r.rights[0];
    assert_ne!(y, x);
    let fx = fds::file(&mut ctx, x).unwrap();
    let fy = fds::file(&mut ctx, y).unwrap();
    assert!(Arc::ptr_eq(&fx, &fy));
    assert!(world.kernel.net.flight.lock().is_empty());
    assert_eq!(i32_at(&h, 48) & MSG_CTRUNC, 0);
}

#[test]
fn credentials_are_checked_before_they_go() {
    let world = World::new();
    let mut ctx = context_of(&world, 1000);
    let (a, _) = pair(&world, &mut ctx, SOCK_DGRAM);
    let own = ctx.process.id();
    let creds = |pid: i32, uid: u32, gid: u32| {
        let mut c = pid.to_le_bytes().to_vec();
        c.extend_from_slice(&uid.to_le_bytes());
        c.extend_from_slice(&gid.to_le_bytes());
        cmsg(SOL_SOCKET, SCM_CREDENTIALS, &c)
    };
    for (control, want) in [
        (creds(own, u32::MAX, 1000), Errno::EINVAL),
        (creds(own + 1, 1000, 1000), Errno::EPERM),
        (creds(own, 0, 1000), Errno::EPERM),
        (creds(own, 1000, 0), Errno::EPERM),
    ] {
        send_hdr(&world, &ctx, b"x", None, &control);
        assert_eq!(
            call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
            Err(want)
        );
    }
    // Root may name another PID, which must name a process.
    let mut root = world.context();
    let (r, _) = pair(&world, &mut root, SOCK_DGRAM);
    send_hdr(&world, &root, b"x", None, &creds(999_999, 0, 0));
    assert_eq!(
        call(&mut root, calls::sendmsg, &[r as u64, HDR, 0]),
        Err(Errno::ESRCH)
    );
}

#[test]
fn a_send_checks_its_flags_and_its_descriptors() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, _) = pair(&world, &mut ctx, SOCK_STREAM);
    send_hdr(&world, &ctx, b"x", None, &[]);
    assert_eq!(
        call(
            &mut ctx,
            calls::sendmsg,
            &[999, HDR, MSG_CMSG_COMPAT as u32 as u64]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, MSG_OOB as u64]),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0x2000_0000]),
        Err(Errno::EOPNOTSUPP)
    );
    // 254 descriptors.
    let many: Vec<u8> = (0..254).flat_map(|_| a.to_le_bytes()).collect();
    send_hdr(
        &world,
        &ctx,
        b"x",
        None,
        &cmsg(SOL_SOCKET, SCM_RIGHTS, &many),
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::EINVAL)
    );
    // A descriptor that is not open, and a send that failed leaves no token.
    send_hdr(
        &world,
        &ctx,
        b"x",
        None,
        &cmsg(
            SOL_SOCKET,
            SCM_RIGHTS,
            &[a, 777]
                .iter()
                .flat_map(|f| f.to_le_bytes())
                .collect::<Vec<_>>(),
        ),
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::EBADF)
    );
    world.host.net.fail("send", Errno::ENOBUFS);
    send_hdr(
        &world,
        &ctx,
        b"x",
        None,
        &cmsg(SOL_SOCKET, SCM_RIGHTS, &a.to_le_bytes()),
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::ENOBUFS)
    );
    assert!(world.kernel.net.flight.lock().is_empty());
    // MSG_OOB on a Unix receive.
    recv_hdr(&world, &ctx, 4, 0);
    assert_eq!(
        call(&mut ctx, calls::recvmsg, &[a as u64, HDR, MSG_OOB as u64]),
        Err(Errno::EOPNOTSUPP)
    );
}

#[test]
fn a_users_files_in_flight_keep_to_its_limit() {
    let world = World::new();
    let mut ctx = context_of(&world, 1000);
    let (a, _) = pair(&world, &mut ctx, SOCK_DGRAM);
    ctx.process
        .state
        .lock()
        .rlimits
        .set(crate::task::rlimit::RLIMIT_NOFILE, 2, 2)
        .unwrap();
    let rights = cmsg(SOL_SOCKET, SCM_RIGHTS, &a.to_le_bytes());
    for _ in 0..3 {
        send_hdr(&world, &ctx, b"x", None, &rights);
        assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(1));
    }
    send_hdr(&world, &ctx, b"x", None, &rights);
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::ETOOMANYREFS)
    );
    assert_eq!(world.kernel.net.flight.lock().count(1000), 3);
}

#[test]
fn listen_accept_and_connect_keep_peer_identity() {
    let world = World::new();
    let mut server = world.context();
    let mut client = context_of(&world, 1000);
    let s = socket(&mut server, AF_UNIX, SOCK_STREAM, 0).unwrap();
    bind_to(&world, &mut server, s, &abstract_addr(b"srv")).unwrap();
    call(&mut server, calls::listen, &[s as u64, 8]).unwrap();
    // A listener is its own peer.
    let own = getopt(&world, &mut server, s, SOL_SOCKET, SO_PEERCRED, 12).unwrap();
    assert_eq!(i32_at(&own, 0), server.process.id());
    let c = socket(&mut client, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let fresh = getopt(&world, &mut client, c, SOL_SOCKET, SO_PEERCRED, 12).unwrap();
    assert_eq!(fresh, [0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255]);
    connect_to(&world, &mut client, c, &abstract_addr(b"srv")).unwrap();
    poke(&world, &server, LEN, &64i32.to_le_bytes());
    let n = call(
        &mut server,
        calls::accept4,
        &[s as u64, NAME, LEN, SOCK_CLOEXEC as u64],
    )
    .unwrap() as i32;
    assert_eq!(i32_at(&peek(&world, &server, LEN, 4), 0), 2);
    let peer = getopt(&world, &mut server, n, SOL_SOCKET, SO_PEERCRED, 12).unwrap();
    assert_eq!(i32_at(&peer, 0), client.process.id());
    assert_eq!(&peer[4..], &[0xe8, 3, 0, 0, 0xe8, 3, 0, 0]);
    let theirs = getopt(&world, &mut client, c, SOL_SOCKET, SO_PEERCRED, 4).unwrap();
    assert_eq!(theirs, server.process.id().to_le_bytes());
    // The names: the listener's, and the peer's as the client sees it.
    poke(&world, &client, LEN, &128i32.to_le_bytes());
    call(&mut client, calls::getpeername, &[c as u64, NAME, LEN]).unwrap();
    assert_eq!(i32_at(&peek(&world, &client, LEN, 4), 0), 6);
    assert_eq!(peek(&world, &client, NAME, 6), abstract_addr(b"srv"));
    poke(&world, &client, LEN, &(-1i32).to_le_bytes());
    assert_eq!(
        call(&mut client, calls::getsockname, &[c as u64, NAME, LEN]),
        Err(Errno::EINVAL)
    );
    // Data flows both ways over the accepted socket.
    poke(&world, &client, DATA, b"ping");
    assert_eq!(
        call(&mut client, calls::sendto, &[c as u64, DATA, 4, 0, 0, 0]),
        Ok(4)
    );
    assert_eq!(
        call(
            &mut server,
            calls::recvfrom,
            &[n as u64, DATA + 0x100, 16, 0, 0, 0]
        ),
        Ok(4)
    );
    assert_eq!(peek(&world, &server, DATA + 0x100, 4), b"ping");
    // A non-blocking accept with nothing queued.
    let nb = socket(&mut server, AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0).unwrap();
    bind_to(&world, &mut server, nb, &abstract_addr(b"nb")).unwrap();
    call(&mut server, calls::listen, &[nb as u64, 1]).unwrap();
    assert_eq!(
        call(&mut server, calls::accept, &[nb as u64, 0, 0]),
        Err(Errno::EAGAIN)
    );
    assert_eq!(
        call(&mut server, calls::accept4, &[nb as u64, 0, 0, 1]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_blocking_receive_waits_for_data() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let mut other = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&ctx.thread),
        Arc::clone(&ctx.process),
        Arc::clone(&ctx.space),
    );
    let thread = Arc::clone(&ctx.thread);
    let handle = std::thread::spawn(move || {
        call(
            &mut other,
            calls::recvfrom,
            &[b as u64, DATA + 0x100, 16, 0, 0, 0],
        )
    });
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!handle.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    poke(&world, &ctx, DATA, b"late");
    // A sender on another context of the same table.
    let mut sender = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&ctx.thread),
        Arc::clone(&ctx.process),
        Arc::clone(&ctx.space),
    );
    assert_eq!(
        call(&mut sender, calls::sendto, &[a as u64, DATA, 4, 0, 0, 0]),
        Ok(4)
    );
    assert_eq!(handle.join().unwrap(), Ok(4));
    // A receive timeout answers EAGAIN, and a datagram socket shut for reading answers 0.
    let mut tv = 0i64.to_le_bytes().to_vec();
    tv.extend_from_slice(&1000i64.to_le_bytes());
    setopt(&world, &mut ctx, b, SOL_SOCKET, SO_RCVTIMEO, &tv).unwrap();
    assert_eq!(
        call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 16, 0, 0, 0]),
        Err(Errno::EAGAIN)
    );
    call(&mut ctx, calls::shutdown, &[b as u64, SHUT_RD as u64]).unwrap();
    assert_eq!(
        call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 16, 0, 0, 0]),
        Ok(0)
    );
}

#[test]
fn options_round_trip_and_refuse_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    let t = socket(&mut ctx, AF_INET, SOCK_STREAM, 0).unwrap();
    let u = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    let (x, _) = pair(&world, &mut ctx, SOCK_STREAM);
    setopt(
        &world,
        &mut ctx,
        t,
        SOL_SOCKET,
        SO_KEEPALIVE,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(
        getopt(&world, &mut ctx, t, SOL_SOCKET, SO_KEEPALIVE, 4).unwrap(),
        1i32.to_le_bytes()
    );
    setopt(&world, &mut ctx, t, IPPROTO_TCP, 1, &1i32.to_le_bytes()).unwrap();
    assert_eq!(
        getopt(&world, &mut ctx, t, IPPROTO_TCP, 1, 4).unwrap(),
        1i32.to_le_bytes()
    );
    // The bytes are cut to the option's size.
    setopt(
        &world,
        &mut ctx,
        t,
        SOL_SOCKET,
        SO_PRIORITY,
        &[3, 0, 0, 0, 9, 9, 9, 9],
    )
    .unwrap();
    let raw = fds::file(&mut ctx, t).unwrap().raw().unwrap();
    assert!(world.host.net.options_set().contains(&(
        raw,
        SOL_SOCKET,
        SO_PRIORITY,
        vec![3, 0, 0, 0]
    )));
    // A negative length before the descriptor.
    assert_eq!(
        call(
            &mut ctx,
            calls::setsockopt,
            &[999, 1, 2, VAL, u32::MAX as u64]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, calls::setsockopt, &[999, 1, 2, VAL, 4]),
        Err(Errno::EBADF)
    );
    // Off the table.
    assert_eq!(
        setopt(&world, &mut ctx, t, SOL_SOCKET, 999, &[0; 4]),
        Err(Errno::ENOPROTOOPT)
    );
    assert_eq!(
        setopt(&world, &mut ctx, x, IPPROTO_IP, 1, &[0; 4]),
        Err(Errno::EOPNOTSUPP)
    );
    assert_eq!(
        setopt(&world, &mut ctx, x, SOL_SOCKET, 999, &[0; 4]),
        Err(Errno::ENOPROTOOPT)
    );
    assert_eq!(
        getopt(&world, &mut ctx, x, IPPROTO_TCP, 1, 4),
        Err(Errno::EOPNOTSUPP)
    );
    // The options that need CAP_NET_ADMIN, after their length checks.
    assert_eq!(
        setopt(&world, &mut ctx, t, SOL_SOCKET, SO_SNDBUFFORCE, &[1, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            t,
            SOL_SOCKET,
            SO_SNDBUFFORCE,
            &[1, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            t,
            SOL_SOCKET,
            SO_PREFER_BUSY_POLL,
            &[0; 4]
        ),
        Ok(0)
    );
    assert_eq!(
        setopt(&world, &mut ctx, t, IPPROTO_TCP, TCP_REPAIR, &[1, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        setopt(&world, &mut ctx, u, IPPROTO_TCP, TCP_REPAIR, &[1, 0, 0, 0]),
        Err(Errno::ENOPROTOOPT)
    );
    assert_eq!(
        setopt(&world, &mut ctx, t, IPPROTO_IP, 16, &[0; 4]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        setopt(&world, &mut ctx, t, IPPROTO_TCP, TCP_ULP, b"tls\0"),
        Err(Errno::ENOENT)
    );
    // Filters never reach the guest.
    assert_eq!(
        setopt(&world, &mut ctx, t, SOL_SOCKET, SO_ATTACH_FILTER, &[0; 16]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        setopt(&world, &mut ctx, u, SOL_SOCKET, SO_ATTACH_FILTER, &[0; 16]),
        Err(Errno::ENOPROTOOPT)
    );
    assert_eq!(
        world.kernel.stats.refusals.kind(RefusalKind::SocketFilter),
        2
    );
    let mut prog = 1u16.to_le_bytes().to_vec();
    prog.extend_from_slice(&[0; 6]);
    prog.extend_from_slice(&(VAL + 0x100).to_le_bytes());
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            u,
            SOL_SOCKET,
            SO_ATTACH_REUSEPORT_CBPF,
            &prog
        ),
        Ok(0)
    );
    // Exactly one request with no effect in all, whatever it names: no other option made one.
    assert_eq!(world.log.of("request with no effect").len(), 1);
    assert!(
        world
            .kernel
            .stats
            .refusals
            .kind(RefusalKind::ReuseportFilter)
            >= 1
    );
    // The filter is a request with no effect, never a refused one.
    let reuseport = |event: &str| {
        world
            .log
            .of(event)
            .into_iter()
            .filter(|r| {
                r.fields
                    .iter()
                    .any(|(k, v)| k == "what" && v.contains("reuseport"))
            })
            .count()
    };
    assert_eq!(reuseport("request with no effect"), 1);
    assert_eq!(reuseport("refused request"), 0);
    // The sentry keeps the timeouts.
    let tv = |s: i64, us: i64| [s.to_le_bytes(), us.to_le_bytes()].concat();
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            t,
            SOL_SOCKET,
            SO_SNDTIMEO,
            &tv(1, 1_000_000)
        ),
        Err(Errno::EDOM)
    );
    assert_eq!(
        setopt(&world, &mut ctx, t, SOL_SOCKET, SO_SNDTIMEO, &tv(1, 0)[..8]),
        Err(Errno::EINVAL)
    );
    setopt(&world, &mut ctx, t, SOL_SOCKET, SO_SNDTIMEO, &tv(-1, 0)).unwrap();
    let file = fds::file(&mut ctx, t).unwrap();
    assert_eq!(
        tokens::socket_of(&file).unwrap().sndtimeo(),
        Some(socket::Timeout::Now)
    );
    // A negative length of getsockopt after the descriptor.
    assert_eq!(
        getopt(&world, &mut ctx, t, SOL_SOCKET, SO_TYPE, -1),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        getopt(&world, &mut ctx, t, SOL_SOCKET, SO_TYPE, 2).unwrap(),
        vec![1, 0]
    );
}

#[test]
fn abstract_names_of_each_namespace_stay_apart() {
    let world = World::new();
    let mut first = world.context();
    let mut made = context_of(&world, 0);
    let ns = new_namespace(&world.kernel).unwrap();
    drop(set_namespace(&made.thread, Arc::clone(&ns)));
    let a = socket(&mut first, AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK, 0).unwrap();
    bind_to(&world, &mut first, a, &abstract_addr(b"same")).unwrap();
    call(&mut first, calls::listen, &[a as u64, 4]).unwrap();
    let b = socket(&mut made, AF_UNIX, SOCK_STREAM, 0).unwrap();
    bind_to(&world, &mut made, b, &abstract_addr(b"same")).unwrap();
    call(&mut made, calls::listen, &[b as u64, 4]).unwrap();
    // The made namespace's name shows without its tag.
    poke(&world, &made, LEN, &128i32.to_le_bytes());
    call(&mut made, calls::getsockname, &[b as u64, NAME, LEN]).unwrap();
    assert_eq!(peek(&world, &made, NAME, 7), abstract_addr(b"same"));
    // A connect of the made namespace reaches its own listener.
    let c = socket(&mut made, AF_UNIX, SOCK_STREAM, 0).unwrap();
    connect_to(&world, &mut made, c, &abstract_addr(b"same")).unwrap();
    let n = call(&mut made, calls::accept, &[b as u64, 0, 0]).unwrap() as i32;
    assert!(n >= 0);
    assert_eq!(
        call(
            &mut first,
            calls::accept4,
            &[a as u64, 0, 0, SOCK_NONBLOCK as u64]
        ),
        Err(Errno::EAGAIN)
    );
    // An IP socket of the made namespace comes from its helper.
    socket(&mut made, AF_INET6, SOCK_STREAM, 0).unwrap();
    assert!(
        world
            .host
            .net
            .helper_sockets()
            .contains(&(AF_INET6, SOCK_STREAM, 0))
    );
    // An autobind of the made namespace takes the tag.
    let d = socket(&mut made, AF_UNIX, SOCK_DGRAM, 0).unwrap();
    bind_to(&world, &mut made, d, &[1, 0]).unwrap();
    poke(&world, &made, LEN, &128i32.to_le_bytes());
    call(&mut made, calls::getsockname, &[d as u64, NAME, LEN]).unwrap();
    assert_eq!(i32_at(&peek(&world, &made, LEN, 4), 0), 8);
    // The ping range of a made namespace is empty.
    assert_eq!(
        socket(&mut made, AF_INET, SOCK_DGRAM, IPPROTO_ICMP),
        Err(Errno::EACCES)
    );
}

#[test]
fn route_sockets_are_written_anew() {
    let world = World::new();
    let mut ctx = world.context();
    let r = socket(&mut ctx, AF_NETLINK, SOCK_RAW, NETLINK_ROUTE).unwrap();
    let mut a = netlink::address(0, 0x2).to_vec();
    assert_eq!(bind_to(&world, &mut ctx, r, &a), Err(Errno::EPERM));
    assert_eq!(world.kernel.stats.refusals.kind(RefusalKind::RouteGroup), 1);
    a = netlink::address(0, 0x1).to_vec();
    bind_to(&world, &mut ctx, r, &a).unwrap();
    let pid = ctx.process.id() as u32;
    assert!(
        world
            .host
            .net
            .binds()
            .iter()
            .any(|(_, b)| b[4..8] == pid.to_le_bytes())
    );
    // A change goes with its family byte alone.
    let mut m = Vec::new();
    m.extend_from_slice(&24u32.to_le_bytes());
    m.extend_from_slice(&16u16.to_le_bytes());
    m.extend_from_slice(&5u16.to_le_bytes());
    m.extend_from_slice(&[0; 8]);
    m.extend_from_slice(&[2, 0, 0, 0, 1, 0, 0, 0]);
    poke(&world, &ctx, DATA, &m);
    assert_eq!(
        call(&mut ctx, calls::sendto, &[r as u64, DATA, 24, 0, 0, 0]),
        Ok(24)
    );
    assert_eq!(
        world.kernel.stats.refusals.kind(RefusalKind::RouteChange),
        1
    );
    let last = world.host.net.last_send().map(|(d, _, _)| d);
    assert_eq!(last.map(|d| d.len()), Some(20));
    // A group off the list.
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            r,
            SOL_NETLINK,
            NETLINK_ADD_MEMBERSHIP,
            &2u32.to_le_bytes()
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            r,
            SOL_NETLINK,
            NETLINK_ADD_MEMBERSHIP,
            &40u32.to_le_bytes()
        ),
        Err(Errno::EINVAL)
    );
    setopt(
        &world,
        &mut ctx,
        r,
        SOL_NETLINK,
        NETLINK_ADD_MEMBERSHIP,
        &5u32.to_le_bytes(),
    )
    .unwrap();
}

#[test]
fn device_event_sockets_keep_their_groups_and_drop_sends() {
    let world = World::new();
    let mut ctx = world.context();
    let e = socket(&mut ctx, AF_NETLINK, SOCK_DGRAM, NETLINK_KOBJECT_UEVENT).unwrap();
    assert_eq!(
        getopt(&world, &mut ctx, e, SOL_SOCKET, SO_PROTOCOL, 4).unwrap(),
        15i32.to_le_bytes()
    );
    bind_to(&world, &mut ctx, e, &netlink::address(0, 1)).unwrap();
    setopt(
        &world,
        &mut ctx,
        e,
        SOL_NETLINK,
        NETLINK_ADD_MEMBERSHIP,
        &3u32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(
        getopt(
            &world,
            &mut ctx,
            e,
            SOL_NETLINK,
            NETLINK_LIST_MEMBERSHIPS,
            4
        )
        .unwrap(),
        5u32.to_le_bytes()
    );
    poke(&world, &ctx, LEN, &12i32.to_le_bytes());
    call(&mut ctx, calls::getsockname, &[e as u64, NAME, LEN]).unwrap();
    assert_eq!(&peek(&world, &ctx, NAME, 12)[8..], &5u32.to_le_bytes());
    poke(&world, &ctx, DATA, &[1; 40]);
    assert_eq!(
        call(&mut ctx, calls::sendto, &[e as u64, DATA, 40, 0, 0, 0]),
        Ok(40)
    );
    assert_eq!(
        setopt(&world, &mut ctx, e, SOL_SOCKET, SO_DETACH_FILTER, &[0; 4]),
        Err(Errno::ENOENT)
    );
    let mut prog = 1u16.to_le_bytes().to_vec();
    prog.extend_from_slice(&[0; 6]);
    prog.extend_from_slice(&(VAL + 0x100).to_le_bytes());
    setopt(&world, &mut ctx, e, SOL_SOCKET, SO_ATTACH_FILTER, &prog).unwrap();
    assert_eq!(
        setopt(&world, &mut ctx, e, SOL_SOCKET, SO_DETACH_FILTER, &[0; 4]),
        Ok(0)
    );
    assert_eq!(
        setopt(
            &world,
            &mut ctx,
            e,
            SOL_SOCKET,
            SO_ATTACH_REUSEPORT_CBPF,
            &prog
        ),
        Err(Errno::ENOPROTOOPT)
    );
}

#[test]
fn a_connected_unix_sendto_resolves_no_address() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, _) = pair(&world, &mut ctx, SOCK_STREAM);
    poke(&world, &ctx, NAME, &abstract_addr(b"nowhere"));
    poke(&world, &ctx, DATA, b"x");
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, 1, 0, NAME, 10]),
        Ok(1)
    );
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, 1, 0, NAME, 129]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_write_goes_through_the_send_where_the_sentry_must_see_it() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    let fa = fds::file(&mut ctx, a).unwrap();
    assert!(!calls::write_needs_send(&fa));
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    assert!(calls::write_needs_send(&fa));
    let r = socket(&mut ctx, AF_NETLINK, SOCK_RAW, NETLINK_ROUTE).unwrap();
    let fr = fds::file(&mut ctx, r).unwrap();
    assert!(calls::write_needs_send(&fr));
    let mut m = Vec::new();
    m.extend_from_slice(&24u32.to_le_bytes());
    m.extend_from_slice(&17u16.to_le_bytes());
    m.extend_from_slice(&1u16.to_le_bytes());
    m.extend_from_slice(&[0; 8]);
    m.extend_from_slice(&[10, 0, 0, 0, 0, 0, 0, 0]);
    poke(&world, &ctx, DATA, &m);
    assert_eq!(
        calls::write_as_send(&mut ctx, &fr, vec![(DATA, 12), (DATA + 12, 12)].into()),
        Ok(24)
    );
    assert_eq!(
        world.host.net.last_send().map(|(d, _, _)| d.len()),
        Some(20)
    );
    // The write to the Unix end carries a credential token the reader resolves.
    poke(&world, &ctx, DATA, b"hey");
    assert_eq!(
        calls::write_as_send(&mut ctx, &fa, vec![(DATA, 3)].into()),
        Ok(3)
    );
    recv_hdr(&world, &ctx, 8, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(3));
    let h = peek(&world, &ctx, HDR, 56);
    let clen = u64::from_le_bytes(h[40..48].try_into().unwrap()) as usize;
    let got = cmsg::parse_received(&peek(&world, &ctx, CTL, clen));
    assert_eq!(got.creds, Some((ctx.process.id(), 0, 0)));
    assert!(got.rights.is_empty());
}

/// A Unix path address of `path`.
fn path_addr(path: &[u8]) -> Vec<u8> {
    let mut a = vec![1, 0];
    a.extend_from_slice(path);
    a.push(0);
    a
}

#[test]
fn unix_paths_resolve_in_the_view_and_go_to_the_guest_by_descriptor() {
    use crate::fs::types::{MNT_RDONLY, S_IFSOCK};
    use crate::testhost::fs::Caller;
    let c = Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"tmp", 0o777);
        fs.dir(dev, b"data", 0o755);
        fs.node(dev, b"tmp/sock", S_IFSOCK | 0o755);
        fs.link(dev, b"tmp/l", b"sock");
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
        let data = fs.mount(dev, b"data", true, false);
        fs.bind(b"/ro", data, MNT_RDONLY);
    });
    let world = c.world;
    let mut ctx = c.ctx;
    let s = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    // The last name is made as the kernel makes a new name.
    assert_eq!(
        bind_to(&world, &mut ctx, s, &path_addr(b"/ro/x")),
        Err(Errno::EROFS)
    );
    assert_eq!(
        bind_to(&world, &mut ctx, s, &path_addr(b"/tmp/sock")),
        Err(Errno::EADDRINUSE)
    );
    assert_eq!(
        bind_to(&world, &mut ctx, s, &path_addr(b"/tmp/l")),
        Err(Errno::EADDRINUSE)
    );
    assert_eq!(
        bind_to(&world, &mut ctx, s, &path_addr(b"/tmp/new/")),
        Err(Errno::ENOENT)
    );
    assert!(world.host.net.binds().is_empty());
    // The guest binds the name below the parent's descriptor.
    assert_eq!(bind_to(&world, &mut ctx, s, &path_addr(b"/tmp/new")), Ok(0));
    let binds = world.host.net.binds();
    let guest = String::from_utf8_lossy(&binds[0].1[2..]).into_owned();
    assert!(
        guest.starts_with("/proc/self/fd/") && guest.ends_with("/new\0"),
        "{guest}"
    );
    // Its own name reads as the tenant gave it.
    poke(&world, &ctx, LEN, &128i32.to_le_bytes());
    call(&mut ctx, calls::getsockname, &[s as u64, NAME, LEN]).unwrap();
    let n = i32_at(&peek(&world, &ctx, LEN, 4), 0) as usize;
    assert_eq!(peek(&world, &ctx, NAME, n), path_addr(b"/tmp/new"));
    // A connect follows the last link and names the socket by its open descriptor.
    let c2 = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let _ = connect_to(&world, &mut ctx, c2, &path_addr(b"/tmp/l"));
    let connects = world.host.net.connects();
    let to = String::from_utf8_lossy(&connects[0].1[2..]).into_owned();
    assert!(
        to.starts_with("/proc/self/fd/") && !to[14..].contains('/'),
        "{to}"
    );
    assert_eq!(
        connect_to(&world, &mut ctx, c2, &path_addr(b"/tmp/sock/")),
        Err(Errno::ENOTDIR)
    );
    // A path through a process's root link reaches the guest; a node of `/proc` is no socket.
    let c3 = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let through = format!("/proc/{}/root/tmp/sock", ctx.process.id());
    let _ = connect_to(&world, &mut ctx, c3, &path_addr(through.as_bytes()));
    assert_eq!(world.host.net.connects().len(), 2);
    assert_eq!(
        connect_to(&world, &mut ctx, c3, &path_addr(b"/proc/self/status")),
        Err(Errno::ECONNREFUSED)
    );
}

#[test]
fn socket_ioctls_reach_the_guest_or_the_namespaces_helper() {
    use crate::testhost::net::NetCall;
    const SIOCGIFINDEX: u32 = 0x8933;
    let world = World::new();
    let mut ctx = world.context();
    let s = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    let ioctl = |ctx: &mut ThreadContext, fd: i32, req: u32, arg: u64| {
        crate::testhost::io::call(
            ctx,
            crate::sys::nr::IOCTL,
            &[fd as u64, u64::from(req), arg],
        )
    };
    poke(&world, &ctx, VAL, &[0u8; 40]);
    assert_eq!(ioctl(&mut ctx, s, SIOCGIFINDEX, VAL), Ok(0));
    assert_eq!(i32_at(&peek(&world, &ctx, VAL, 40), 16), 1);
    assert_eq!(ioctl(&mut ctx, s, 0x8946, VAL), Err(Errno::EOPNOTSUPP));
    assert_eq!(ioctl(&mut ctx, s, 0x8914, VAL), Err(Errno::ENOTTY));
    // SIOCGIFCONF with no buffer answers the length.
    poke(&world, &ctx, VAL, &[0u8; 16]);
    assert_eq!(ioctl(&mut ctx, s, 0x8912, VAL), Ok(0));
    assert_eq!(i32_at(&peek(&world, &ctx, VAL, 4), 0), 40);
    // The owner requests set and read the O_ASYNC owner.
    poke(&world, &ctx, VAL, &ctx.process.id().to_ne_bytes());
    assert_eq!(ioctl(&mut ctx, s, 0x8901, VAL), Ok(0));
    poke(&world, &ctx, VAL, &[0u8; 4]);
    assert_eq!(ioctl(&mut ctx, s, 0x8903, VAL), Ok(0));
    assert_eq!(i32_at(&peek(&world, &ctx, VAL, 4), 0), ctx.process.id());
    // A Unix socket of a made namespace asks the namespace's query socket.
    let ns = new_namespace(&world.kernel).unwrap();
    drop(set_namespace(&ctx.thread, ns));
    let u = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let raw = fds::file(&mut ctx, u).unwrap().raw().unwrap();
    poke(&world, &ctx, VAL, &[0u8; 40]);
    assert_eq!(ioctl(&mut ctx, u, SIOCGIFINDEX, VAL), Ok(0));
    let asked: Vec<i32> = world
        .host
        .net
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NetCall::Ioctl(fd, SIOCGIFINDEX) => Some(fd),
            _ => None,
        })
        .collect();
    assert_eq!(asked.len(), 2);
    assert_ne!(asked[1], raw);
}

/// A call through the dispatch table.
fn sys(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> SysResult<u64> {
    crate::testhost::io::call(ctx, nr, args)
}

/// The sends the guest was asked of number `fd`: their data lengths.
fn sends_of(world: &World, fd: i32) -> Vec<usize> {
    use crate::testhost::net::NetCall;
    world
        .host
        .net
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NetCall::Send(f, d, _, _) if f == fd => Some(d.len()),
            _ => None,
        })
        .collect()
}

fn raw_of(ctx: &mut ThreadContext, fd: i32) -> i32 {
    fds::file(ctx, fd).unwrap().raw().unwrap()
}

/// A route change: `RTM_NEWLINK` with a 16-byte body and one name attribute, 40 bytes.
fn route_change() -> Vec<u8> {
    let mut m = Vec::new();
    m.extend_from_slice(&40u32.to_le_bytes());
    m.extend_from_slice(&16u16.to_le_bytes());
    m.extend_from_slice(&1u16.to_le_bytes());
    m.extend_from_slice(&[0; 8]);
    m.extend_from_slice(&[0; 16]);
    m.extend_from_slice(&8u16.to_le_bytes());
    m.extend_from_slice(&3u16.to_le_bytes());
    m.extend_from_slice(b"lo\0\0");
    m
}

#[test]
fn a_write_or_a_splice_to_a_route_socket_is_written_anew() {
    let world = World::new();
    let mut ctx = world.context();
    let r = socket(&mut ctx, AF_NETLINK, SOCK_RAW, NETLINK_ROUTE).unwrap();
    let raw = raw_of(&mut ctx, r);
    poke(&world, &ctx, DATA, &route_change());
    // A write answers the length the process asked; the guest gets the family byte alone.
    assert_eq!(sys(&mut ctx, nr::WRITE, &[r as u64, DATA, 40]), Ok(40));
    assert_eq!(sends_of(&world, raw), vec![20]);
    // A splice from a pipe goes through the same rewrite.
    sys(&mut ctx, nr::PIPE2, &[VAL, 0]).unwrap();
    let p = peek(&world, &ctx, VAL, 8);
    let (pr, pw) = (i32_at(&p, 0), i32_at(&p, 4));
    assert_eq!(sys(&mut ctx, nr::WRITE, &[pw as u64, DATA, 40]), Ok(40));
    assert_eq!(
        sys(&mut ctx, nr::SPLICE, &[pr as u64, 0, r as u64, 0, 40, 0]),
        Ok(40)
    );
    assert_eq!(sends_of(&world, raw), vec![20, 20]);
}

#[test]
fn a_vectored_write_of_a_message_past_one_request_stays_one_message() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, _b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let raw = raw_of(&mut ctx, a);
    // 65 ranges of one byte: past one request of the guest.
    let mut iov = Vec::new();
    for i in 0..65u64 {
        iov.extend_from_slice(&(DATA + i).to_le_bytes());
        iov.extend_from_slice(&1u64.to_le_bytes());
    }
    poke(&world, &ctx, IOV, &iov);
    assert_eq!(sys(&mut ctx, nr::WRITEV, &[a as u64, IOV, 65]), Ok(65));
    assert_eq!(sends_of(&world, raw), vec![65]);
}

#[test]
fn a_stream_send_goes_in_pieces_and_a_long_message_is_bounded() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, _b) = pair(&world, &mut ctx, SOCK_STREAM);
    let raw = raw_of(&mut ctx, a);
    let len = (5u64 << 20) / 2;
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, len, 0, 0, 0]),
        Ok(len)
    );
    assert_eq!(sends_of(&world, raw), vec![1 << 20, 1 << 20, 1 << 19]);
    // A datagram above 8 MiB: sendmsg refuses it before a byte is read, sendto cuts it.
    let (d, _e) = pair(&world, &mut ctx, SOCK_DGRAM);
    let draw = raw_of(&mut ctx, d);
    let mut iov = DATA.to_le_bytes().to_vec();
    iov.extend_from_slice(&(9u64 << 20).to_le_bytes());
    poke(&world, &ctx, IOV, &iov);
    let mut h = vec![0u8; 56];
    h[16..24].copy_from_slice(&IOV.to_le_bytes());
    h[24..32].copy_from_slice(&1u64.to_le_bytes());
    poke(&world, &ctx, HDR, &h);
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[d as u64, HDR, 0]),
        Err(Errno::EMSGSIZE)
    );
    assert!(sends_of(&world, draw).is_empty());
    assert_eq!(
        call(&mut ctx, calls::sendto, &[d as u64, DATA, 9 << 20, 0, 0, 0]),
        Ok(8 << 20)
    );
    assert_eq!(sends_of(&world, draw), vec![8 << 20]);
}

#[test]
fn a_send_whose_bytes_fault_answers_the_length_check_first() {
    // The sentry's own copy, then the space's request from the application's pages.
    for direct in [false, true] {
        let world = World::new();
        let mut ctx = world.context();
        if direct {
            world.space_moves_sockets(&ctx);
        }
        world.space_of(&ctx).fault_at(DATA + 10);
        let udp = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
        let send = |ctx: &mut ThreadContext, fd: i32, len: u64| {
            call(ctx, calls::sendto, &[fd as u64, DATA, len, 0, 0, 0])
        };
        assert_eq!(send(&mut ctx, udp, 70_000), Err(Errno::EMSGSIZE));
        assert_eq!(send(&mut ctx, udp, 100), Err(Errno::EFAULT));
        let ping = socket(&mut ctx, AF_INET, SOCK_DGRAM, IPPROTO_ICMP).unwrap();
        assert_eq!(send(&mut ctx, ping, 65_536), Err(Errno::EMSGSIZE));
        world.space_of(&ctx).fault_at(DATA + 2);
        assert_eq!(send(&mut ctx, ping, 4), Err(Errno::EINVAL));
        let tcp6 = socket(&mut ctx, AF_INET6, SOCK_DGRAM, 0).unwrap();
        assert_eq!(send(&mut ctx, tcp6, 70_000), Err(Errno::EFAULT));
    }
}

#[test]
fn bind_and_connect_look_the_socket_up_before_they_read_the_address() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(
        call(&mut ctx, calls::bind, &[999, NAME, 200]),
        Err(Errno::EBADF)
    );
    assert_eq!(
        call(&mut ctx, calls::connect, &[999, NAME, 200]),
        Err(Errno::EBADF)
    );
    world.space_of(&ctx).fault_at(DATA);
    assert_eq!(
        call(&mut ctx, calls::sendto, &[999, DATA, 4, 0, NAME, 200]),
        Err(Errno::EBADF)
    );
    let s = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    assert_eq!(
        call(&mut ctx, calls::bind, &[s as u64, NAME, 200]),
        Err(Errno::EINVAL)
    );
    // A device-event socket's connect: a port needs CAP_NET_ADMIN.
    let u = socket(&mut ctx, AF_NETLINK, SOCK_RAW, NETLINK_KOBJECT_UEVENT).unwrap();
    let mut a = vec![16, 0, 0, 0];
    a.extend_from_slice(&5u32.to_le_bytes());
    a.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(connect_to(&world, &mut ctx, u, &a), Err(Errno::EPERM));
}

#[test]
fn a_receive_installs_descriptors_only_after_its_data_reached_the_process() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let x = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    let numbers = |ctx: &mut ThreadContext| fds::table(ctx).numbers().len();
    let before = numbers(&mut ctx);
    let control = cmsg(SOL_SOCKET, SCM_RIGHTS, &x.to_le_bytes());
    // 1. A data buffer that faults: no file stays installed, the fault answers.
    send_hdr(&world, &ctx, b"one", None, &control);
    assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(3));
    recv_hdr(&world, &ctx, 8, 64);
    world.space_of(&ctx).fault_at(DATA + 1);
    assert_eq!(
        call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]),
        Err(Errno::EFAULT)
    );
    assert_eq!(numbers(&mut ctx), before);
    assert!(world.kernel.net.flight.lock().is_empty());
    // 2. A control buffer that faults: the data answers, no file stays, MSG_CTRUNC and a
    //    control length of 0.
    world.space_of(&ctx).fault_at(0xdead_0000);
    send_hdr(&world, &ctx, b"two", None, &control);
    assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(3));
    recv_hdr(&world, &ctx, 8, 64);
    world.space_of(&ctx).fault_at(CTL + 4);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(3));
    world.space_of(&ctx).fault_at(0xdead_0000);
    let h = peek(&world, &ctx, HDR, 56);
    assert_eq!(u64::from_le_bytes(h[40..48].try_into().unwrap()), 0);
    assert_ne!(i32_at(&h, 48) & MSG_CTRUNC, 0);
    assert_eq!(numbers(&mut ctx), before);
    assert_eq!(peek(&world, &ctx, DATA, 3), b"two");
}

#[test]
fn a_descriptor_from_outside_passes_the_type_check_and_keeps_its_senders_status() {
    use crate::testhost::net::FD_DEVICES;
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let raw_a = raw_of(&mut ctx, a);
    let host = Arc::clone(ctx.kernel.host());
    // A sender outside the sentry passes real descriptors: a pipe's write end, then a device.
    let (pr, pw) = host.pipe2(false).unwrap();
    let control = cmsg(SOL_SOCKET, SCM_RIGHTS, &pw.to_le_bytes());
    let out = OutMsg {
        data: b"p",
        control: &control,
        ..OutMsg::default()
    };
    host.net_sendmsg(raw_a, &out).unwrap();
    recv_hdr(&world, &ctx, 8, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(1));
    let h = peek(&world, &ctx, HDR, 56);
    let clen = u64::from_le_bytes(h[40..48].try_into().unwrap()) as usize;
    let got = cmsg::parse_received(&peek(&world, &ctx, CTL, clen));
    assert_eq!(got.rights.len(), 1);
    let f = fds::file(&mut ctx, got.rights[0]).unwrap();
    assert_eq!(f.kind, fds::FileKind::Fifo);
    // Write-only and appending as its sender opened it; never the guest's O_NONBLOCK. Its
    // description is the sender's too.
    assert_eq!(f.status() & 0o4003, 1);
    assert_ne!(f.status() & 0o2000, 0);
    assert!(f.shared_out());
    let control = cmsg(SOL_SOCKET, SCM_RIGHTS, &FD_DEVICES.to_le_bytes());
    let out = OutMsg {
        data: b"d",
        control: &control,
        ..OutMsg::default()
    };
    host.net_sendmsg(raw_a, &out).unwrap();
    recv_hdr(&world, &ctx, 8, 64);
    assert_eq!(
        call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]),
        Err(Errno::EPERM)
    );
    host.close(pr);
}

#[test]
fn a_descriptor_sent_where_no_peer_of_the_sentry_takes_it_is_shared_outside() {
    use crate::testhost::io::make_pipe;
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let raw_a = raw_of(&mut ctx, a);
    let host = Arc::clone(ctx.kernel.host());
    // A process outside the sentry passes in one end of a socket pair of its own.
    let (x, y) = host.net_socketpair(AF_UNIX, SOCK_DGRAM, 0).unwrap();
    let control = cmsg(SOL_SOCKET, SCM_RIGHTS, &x.to_le_bytes());
    let out = OutMsg {
        data: b"s",
        control: &control,
        ..OutMsg::default()
    };
    host.net_sendmsg(raw_a, &out).unwrap();
    recv_hdr(&world, &ctx, 8, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(1));
    let h = peek(&world, &ctx, HDR, 56);
    let clen = u64::from_le_bytes(h[40..48].try_into().unwrap()) as usize;
    let outward = cmsg::parse_received(&peek(&world, &ctx, CTL, clen)).rights[0];
    let (inner, _) = make_pipe(&mut ctx, 0);
    let (outer, _) = make_pipe(&mut ctx, 0);
    // To a peer of the sentry: a token carries the file, whose description stays the sentry's.
    send_hdr(
        &world,
        &ctx,
        b"i",
        None,
        &cmsg(SOL_SOCKET, SCM_RIGHTS, &inner.to_le_bytes()),
    );
    assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(1));
    assert!(!fds::file(&mut ctx, inner).unwrap().shared_out());
    // To the outside process: the real descriptor goes, and the file is marked.
    send_hdr(
        &world,
        &ctx,
        b"o",
        None,
        &cmsg(SOL_SOCKET, SCM_RIGHTS, &outer.to_le_bytes()),
    );
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[outward as u64, HDR, 0]),
        Ok(1)
    );
    let outer_file = fds::file(&mut ctx, outer).unwrap();
    assert!(outer_file.shared_out());
    let (_, got) = host.net_recvmsg(y, 8, 64, 0).unwrap();
    assert_eq!(cmsg::parse_received(&got.control).rights.len(), 1);
}

#[test]
fn the_count_of_passcred_ends_follows_each_half() {
    let world = World::new();
    let mut ctx = world.context();
    let ends = || {
        world
            .kernel
            .net
            .passcred_ends
            .load(std::sync::atomic::Ordering::Acquire)
    };
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(ends(), 1);
    call(&mut ctx, calls::listen, &[a as u64, 1]).ok();
    sys(&mut ctx, nr::CLOSE, &[b as u64]).unwrap();
    assert_eq!(ends(), 0);
    // A connection takes credentials until its accept; the accepted socket keeps the listener's
    // flag.
    let l = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    bind_to(&world, &mut ctx, l, &abstract_addr(b"svc")).unwrap();
    call(&mut ctx, calls::listen, &[l as u64, 4]).unwrap();
    let c = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    connect_to(&world, &mut ctx, c, &abstract_addr(b"svc")).unwrap();
    assert_eq!(ends(), 1);
    let n = call(&mut ctx, calls::accept, &[l as u64, 0, 0]).unwrap() as i32;
    assert_eq!(ends(), 0);
    sys(&mut ctx, nr::CLOSE, &[n as u64]).unwrap();
    assert_eq!(ends(), 0);
}

#[test]
fn a_stream_read_reads_on_past_the_parts_of_one_sender() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    // Two writes, each with the sender's credential token: the guest keeps two parts.
    for chunk in [&b"abc"[..], b"defg"] {
        poke(&world, &ctx, DATA, chunk);
        assert_eq!(
            sys(&mut ctx, nr::WRITE, &[a as u64, DATA, chunk.len() as u64]),
            Ok(chunk.len() as u64)
        );
    }
    recv_hdr(&world, &ctx, 16, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(7));
    assert_eq!(peek(&world, &ctx, DATA, 7), b"abcdefg");
    // A read that fills its buffers keeps the sender for the rest of its part.
    poke(&world, &ctx, DATA, b"hijk");
    sys(&mut ctx, nr::WRITE, &[a as u64, DATA, 4]).unwrap();
    recv_hdr(&world, &ctx, 2, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(2));
    let half = tokens::half_of(&fds::file(&mut ctx, b).unwrap())
        .cloned()
        .unwrap();
    assert_eq!(
        half.unread_sender.lock().map(|i| i.0.pid),
        Some(ctx.process.id())
    );
    recv_hdr(&world, &ctx, 8, 64);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(2));
    let h = peek(&world, &ctx, HDR, 56);
    let clen = u64::from_le_bytes(h[40..48].try_into().unwrap()) as usize;
    let got = cmsg::parse_received(&peek(&world, &ctx, CTL, clen));
    assert_eq!(got.creds.map(|c| c.0), Some(ctx.process.id()));
}

#[test]
fn a_long_unix_name_binds_a_short_name_and_renames_it() {
    use crate::testhost::fs::{Caller, FsLog};
    let c = Caller::with_binds(|fs, dev| {
        fs.dir(dev, b"tmp", 0o777);
        let root = fs.mount(dev, b"", false, false);
        fs.bind(b"/", root, 0);
    });
    let world = c.world;
    let mut ctx = c.ctx;
    let s = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let name = vec![b'n'; 100];
    let path = [&b"/tmp/"[..], &name].concat();
    assert_eq!(bind_to(&world, &mut ctx, s, &path_addr(&path)), Ok(0));
    let binds = world.host.net.binds();
    let guest = String::from_utf8_lossy(&binds[0].1[2..]).into_owned();
    assert!(guest.contains("/.agentrun-sentry-"), "{guest}");
    assert!(guest.len() < 108);
    let renamed = world.host.fs.log().into_iter().any(|e| match e {
        FsLog::Rename(_, old, _, new, 1) => old.starts_with(b".agentrun-sentry-") && new == name,
        _ => false,
    });
    assert!(renamed);
    // The socket's name reads as the tenant gave it.
    poke(&world, &ctx, LEN, &128i32.to_le_bytes());
    call(&mut ctx, calls::getsockname, &[s as u64, NAME, LEN]).unwrap();
    let n = i32_at(&peek(&world, &ctx, LEN, 4), 0) as usize;
    assert_eq!(peek(&world, &ctx, NAME, n), path_addr(&path));
}

#[test]
fn the_ping_range_and_the_ipc_limits_show_read_only() {
    let world = World::new();
    let mut ctx = world.context();
    let render = |ctx: &ThreadContext, name: &[u8]| {
        crate::pseudo::trees::render(ctx, &crate::pseudo::trees::FileNode::Sysctl(name.to_vec()))
    };
    assert_eq!(
        render(&ctx, b"net/ipv4/ping_group_range"),
        Ok(b"0\t2147483647\n".to_vec())
    );
    assert_eq!(render(&ctx, b"kernel/msgmnb"), Ok(b"16384\n".to_vec()));
    assert_eq!(
        render(&ctx, b"kernel/sem"),
        Ok(b"32000\t1024000000\t500\t32000\n".to_vec())
    );
    assert_eq!(
        render(&ctx, b"kernel/shmmax"),
        Ok(b"18446744073692774399\n".to_vec())
    );
    let ns = new_namespace(&world.kernel).unwrap();
    drop(set_namespace(&ctx.thread, ns));
    assert_eq!(
        render(&ctx, b"net/ipv4/ping_group_range"),
        Ok(b"1\t0\n".to_vec())
    );
    let node = crate::pseudo::trees::resolve(
        &ctx,
        crate::fs::trees::Tree::Proc,
        b"/sys/net/ipv4/ping_group_range",
    );
    assert!(node.is_ok());
    let _ = &mut ctx;
}

#[test]
fn a_read_of_a_message_past_one_request_takes_it_whole() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    let big = 3u64 << 19;
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, big, 0, 0, 0]),
        Ok(big)
    );
    // One read of 2 MiB takes the 1.5 MiB message whole.
    assert_eq!(sys(&mut ctx, nr::READ, &[b as u64, DATA, 2 << 20]), Ok(big));
}

#[test]
fn the_write_looks_made_with_one_lookup_answer_as_the_looks_one_by_one() {
    let world = World::new();
    let mut ctx = world.context();
    let (stream, peer) = pair(&world, &mut ctx, SOCK_STREAM);
    let (dgram, _) = pair(&world, &mut ctx, SOCK_DGRAM);
    let route = socket(&mut ctx, AF_NETLINK, SOCK_RAW, NETLINK_ROUTE).unwrap();
    let check = |ctx: &mut ThreadContext, fd: i32| {
        let f = fds::file(ctx, fd).unwrap();
        assert!(tokens::socket_of(&f).is_some());
        assert!(crate::io::file::sentry_of(&f).is_none());
        for (total, ranges) in [(1u64, 1usize), (70_000, 1), (1, 2_000)] {
            let one_by_one = !calls::write_needs_send(&f)
                && !calls::write_too_long(&f, total)
                && !calls::write_is_one_message(&f, total, 1)
                && calls::sends_as_write(&f);
            assert_eq!(
                calls::blocking_write_goes_as_send(&f, total),
                one_by_one,
                "{fd} {total}"
            );
            let guests = !calls::write_needs_send(&f)
                && !calls::write_too_long(&f, total)
                && !calls::write_is_one_message(&f, total, ranges);
            assert_eq!(
                calls::write_is_guests(&f, total, ranges),
                guests,
                "{fd} {total} {ranges}"
            );
        }
    };
    for fd in [stream, dgram, route] {
        check(&mut ctx, fd);
    }
    let f = fds::file(&mut ctx, stream).unwrap();
    assert!(calls::blocking_write_goes_as_send(&f, 1));
    // A Unix socket that is no byte stream ends a record at each write.
    let d = fds::file(&mut ctx, dgram).unwrap();
    assert!(!calls::blocking_write_goes_as_send(&d, 1));
    // The peer's `SO_PASSCRED` makes the sentry see the bytes.
    setopt(
        &world,
        &mut ctx,
        peer,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    check(&mut ctx, stream);
    assert!(!calls::blocking_write_goes_as_send(&f, 1));
}

#[test]
fn a_send_and_a_receive_with_no_address_are_left_to_the_enter() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space
        .carries
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    let (raw_a, raw_b) = (raw_of(&mut ctx, a), raw_of(&mut ctx, b));
    // The calls armed since the last look; the thread's flag says the same, and both reset.
    let take_armed = |ctx: &mut ThreadContext| {
        let armed = std::mem::take(&mut *space.armed.lock().unwrap());
        let flag = std::mem::replace(&mut ctx.carry.armed, false);
        assert_eq!(flag, !armed.is_empty(), "the armed flag for {armed:?}");
        armed
    };
    poke(&world, &ctx, DATA, b"ping");
    // A blocking send stays in the sentry and moves its bytes.
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, 4, 0, 0, 0]),
        Ok(4)
    );
    assert!(take_armed(&mut ctx).is_empty());
    // A send that does not wait goes to the enter.
    let dontwait = MSG_DONTWAIT as u64;
    assert_eq!(
        call(
            &mut ctx,
            calls::sendto,
            &[a as u64, DATA, 4, dontwait, 0, 0]
        ),
        Ok(0)
    );
    let both = (MSG_DONTWAIT | MSG_NOSIGNAL) as u64;
    assert_eq!(
        take_armed(&mut ctx),
        [(
            crate::sys::nr::SENDTO,
            [raw_a as u64, DATA, 4, both, 0, 0],
            11,
            0
        )]
    );
    // A blocking receive goes with `MSG_DONTWAIT`, its `EAGAIN` back to wait in the sentry.
    assert_eq!(
        call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 4, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        take_armed(&mut ctx),
        [(
            crate::sys::nr::RECVFROM,
            [raw_b as u64, DATA, 4, dontwait, 0, 0],
            0,
            0
        )]
    );
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[b as u64, DATA, 4, dontwait, 0, 0]
        ),
        Ok(0)
    );
    assert_eq!(
        take_armed(&mut ctx),
        [(
            crate::sys::nr::RECVFROM,
            [raw_b as u64, DATA, 4, dontwait, 0, 0],
            11,
            0
        )]
    );
    // A peek stays in the sentry.
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[b as u64, DATA, 4, MSG_PEEK as u64, 0, 0]
        ),
        Ok(4)
    );
    assert!(take_armed(&mut ctx).is_empty());
    // A receiver with `SO_PASSCRED` stays in the sentry, on either end.
    setopt(
        &world,
        &mut ctx,
        b,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(
        call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 4, 0, 0, 0]),
        Ok(4)
    );
    assert!(take_armed(&mut ctx).is_empty());
    // A send that does not wait toward an end with `SO_PASSCRED` carries a credential token: the
    // sentry serves it.
    assert_eq!(
        call(
            &mut ctx,
            calls::sendto,
            &[a as u64, DATA, 4, dontwait, 0, 0]
        ),
        Ok(4)
    );
    assert!(take_armed(&mut ctx).is_empty());
    let (c, d) = pair(&world, &mut ctx, SOCK_STREAM);
    setopt(
        &world,
        &mut ctx,
        c,
        SOL_SOCKET,
        SO_PASSCRED,
        &1i32.to_le_bytes(),
    )
    .unwrap();
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[d as u64, DATA, 4, dontwait, 0, 0]
        ),
        Err(Errno::EAGAIN)
    );
    assert!(take_armed(&mut ctx).is_empty());
    // A redo answers the error the enter met first, the waiting forms too.
    ctx.carry.serve_yourself = true;
    ctx.carry.standing_error = Some(Errno::ECONNRESET);
    assert_eq!(
        call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 16, 0, 0, 0]),
        Err(Errno::ECONNRESET)
    );
    assert!(take_armed(&mut ctx).is_empty());
    ctx.carry.standing_error = Some(Errno::ECONNRESET);
    assert_eq!(
        call(
            &mut ctx,
            calls::sendto,
            &[a as u64, DATA, 4, MSG_NOSIGNAL as u64, 0, 0]
        ),
        Err(Errno::ECONNRESET)
    );
    assert!(take_armed(&mut ctx).is_empty());
    ctx.carry.standing_error = Some(Errno::ECONNRESET);
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[b as u64, DATA, 4, dontwait, 0, 0]
        ),
        Err(Errno::ECONNRESET)
    );
    ctx.carry.standing_error = Some(Errno::ECONNRESET);
    assert_eq!(
        call(
            &mut ctx,
            calls::sendto,
            &[a as u64, DATA, 4, dontwait, 0, 0]
        ),
        Err(Errno::ECONNRESET)
    );
    assert!(take_armed(&mut ctx).is_empty());
}

#[test]
fn a_message_moves_between_the_sockets_and_the_applications_pages() {
    for direct in [false, true] {
        let world = World::new();
        let mut ctx = world.context();
        if direct {
            world.space_moves_sockets(&ctx);
        }
        let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
        poke(&world, &ctx, DATA, b"hello world");
        assert_eq!(
            call(&mut ctx, calls::sendto, &[a as u64, DATA, 11, 0, 0, 0]),
            Ok(11)
        );
        poke(&world, &ctx, DATA, &[0; 16]);
        assert_eq!(
            call(&mut ctx, calls::recvfrom, &[b as u64, DATA, 16, 0, 0, 0]),
            Ok(11)
        );
        assert_eq!(peek(&world, &ctx, DATA, 11), b"hello world");
        // A message header: the same bytes and counts.
        send_hdr(&world, &ctx, b"by header", None, &[]);
        assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(9));
        poke(&world, &ctx, DATA, &[0; 16]);
        recv_hdr(&world, &ctx, 16, 0);
        assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(9));
        assert_eq!(peek(&world, &ctx, DATA, 9), b"by header");
        let h = peek(&world, &ctx, HDR, 56);
        assert_eq!(u64::from_le_bytes(h[40..48].try_into().unwrap()), 0);
        assert_eq!(i32_at(&h, 48), 0);
        // An empty receive that does not wait.
        assert_eq!(
            call(
                &mut ctx,
                calls::recvfrom,
                &[b as u64, DATA, 16, MSG_DONTWAIT as u64, 0, 0]
            ),
            Err(Errno::EAGAIN),
            "direct {direct}"
        );
    }
    // A byte stream, by the space's requests.
    let world = World::new();
    let mut ctx = world.context();
    world.space_moves_sockets(&ctx);
    let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
    poke(&world, &ctx, DATA, b"ping");
    assert_eq!(
        call(&mut ctx, calls::sendto, &[a as u64, DATA, 4, 0, 0, 0]),
        Ok(4)
    );
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[b as u64, DATA + 16, 16, 0, 0, 0]
        ),
        Ok(4)
    );
    assert_eq!(peek(&world, &ctx, DATA + 16, 4), b"ping");
    send_hdr(&world, &ctx, b"abcdef", None, &[]);
    assert_eq!(call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]), Ok(6));
    poke(&world, &ctx, DATA, &[0; 6]);
    recv_hdr(&world, &ctx, 6, 0);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(6));
    assert_eq!(peek(&world, &ctx, DATA, 6), b"abcdef");
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[b as u64, DATA, 16, MSG_DONTWAIT as u64, 0, 0]
        ),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn a_receive_with_no_name_keeps_the_headers_name_length() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, b) = pair(&world, &mut ctx, SOCK_DGRAM);
    poke(&world, &ctx, DATA, b"abc");
    call(&mut ctx, calls::sendto, &[a as u64, DATA, 3, 0, 0, 0]).unwrap();
    recv_hdr(&world, &ctx, 16, 0);
    // No name: the length stays as the caller left it; the control's length and the flags are
    // written.
    let mut h = peek(&world, &ctx, HDR, 56);
    h[..8].copy_from_slice(&0u64.to_le_bytes());
    h[8..12].copy_from_slice(&77i32.to_le_bytes());
    h[40..48].copy_from_slice(&5u64.to_le_bytes());
    h[48..52].copy_from_slice(&(-1i32).to_le_bytes());
    poke(&world, &ctx, HDR, &h);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(3));
    let h = peek(&world, &ctx, HDR, 56);
    assert_eq!(i32_at(&h, 8), 77);
    assert_eq!(u64::from_le_bytes(h[40..48].try_into().unwrap()), 0);
    assert_eq!(i32_at(&h, 48), 0);
    // The same with `MSG_DONTWAIT`.
    poke(&world, &ctx, DATA, b"hi");
    call(&mut ctx, calls::sendto, &[a as u64, DATA, 2, 0, 0, 0]).unwrap();
    recv_hdr(&world, &ctx, 16, 0);
    let mut h = peek(&world, &ctx, HDR, 56);
    h[..8].copy_from_slice(&0u64.to_le_bytes());
    h[8..12].copy_from_slice(&77i32.to_le_bytes());
    h[48..52].copy_from_slice(&u32::MAX.to_le_bytes());
    poke(&world, &ctx, HDR, &h);
    assert_eq!(
        call(
            &mut ctx,
            calls::recvmsg,
            &[b as u64, HDR, MSG_DONTWAIT as u64]
        ),
        Ok(2)
    );
    let h = peek(&world, &ctx, HDR, 56);
    assert_eq!(i32_at(&h, 8), 77);
    assert_eq!(u64::from_le_bytes(h[40..48].try_into().unwrap()), 0);
    assert_eq!(i32_at(&h, 48), 0);
    // With a name, its length is written.
    call(&mut ctx, calls::sendto, &[a as u64, DATA, 3, 0, 0, 0]).unwrap();
    recv_hdr(&world, &ctx, 16, 0);
    assert_eq!(call(&mut ctx, calls::recvmsg, &[b as u64, HDR, 0]), Ok(3));
    let h = peek(&world, &ctx, HDR, 56);
    assert_ne!(i32_at(&h, 8), 128);
}

/// A Unix stream pair on a space that moves sockets, whose first end takes 1,000 bytes, and a
/// send header of one 8,192-byte range: the two numbers and the first end's real descriptor.
fn stream_with_room(world: &World, ctx: &mut ThreadContext) -> (i32, i32, i32) {
    world.space_moves_sockets(ctx);
    let (a, b) = pair(world, ctx, SOCK_STREAM);
    let raw = raw_of(ctx, a);
    world.host.set_room(raw, Some(1000)).unwrap();
    send_hdr(world, ctx, &[7; 8192], None, &[]);
    (a, b, raw)
}

fn send_request(asked: u64, answer: SysResult<u64>) -> crate::testhost::Request {
    crate::testhost::Request {
        op: crate::testhost::RequestOp::Send,
        asked,
        answer,
    }
}

#[test]
fn a_blocking_sendmsg_that_meets_an_error_in_its_wait_answers_the_part_and_leaves_it() {
    use crate::signals::SIGPIPE;
    let world = World::new();
    let mut ctx = world.context();
    let (a, _b, raw) = stream_with_room(&world, &mut ctx);
    // The peer resets the connection while the send waits for room.
    world.host.on_wait(raw, move |h| {
        h.plant_error(raw, Errno::ECONNRESET).unwrap();
    });
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Ok(1000)
    );
    assert_eq!(
        world.space_of(&ctx).requests(raw),
        [
            send_request(8192, Ok(1000)),
            send_request(7192, Err(Errno::EAGAIN))
        ]
    );
    assert!(!ctx.thread.signals.pending.has(SIGPIPE));
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::ECONNRESET)
    );
    assert!(!ctx.thread.signals.pending.has(SIGPIPE));
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Err(Errno::EPIPE)
    );
    assert!(ctx.thread.signals.pending.has(SIGPIPE));
}

#[test]
fn a_blocking_sendmsg_that_meets_room_in_its_wait_goes_on_sending() {
    let world = World::new();
    let mut ctx = world.context();
    let (a, _b, raw) = stream_with_room(&world, &mut ctx);
    world.host.on_wait(raw, move |h| {
        h.set_room(raw, None).unwrap();
    });
    assert_eq!(
        call(&mut ctx, calls::sendmsg, &[a as u64, HDR, 0]),
        Ok(8192)
    );
    assert_eq!(
        world.space_of(&ctx).requests(raw),
        [
            send_request(8192, Ok(1000)),
            send_request(7192, Err(Errno::EAGAIN)),
            send_request(7192, Ok(7192)),
        ]
    );
}

/// What an accept's name buffer meets.
#[derive(Clone, Copy, Debug)]
enum NameBuffer {
    Valid,
    ReadOnly,
    Unmapped,
}

/// One accept (`accept`, or `accept4` with `SOCK_CLOEXEC`) of a connection to a fresh listener,
/// its name buffer at NAME, on a traced thread or on a space that defers its writes to the
/// thread's return (and keeps a faulting one to fail there).
fn accept_into(traced: bool, four: bool, buffer: NameBuffer) {
    use crate::testhost::{HostLog, SpaceLog};
    let what = format!("traced {traced}, accept4 {four}, {buffer:?}");
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let l = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    bind_to(&world, &mut ctx, l, &abstract_addr(b"acc")).unwrap();
    call(&mut ctx, calls::listen, &[l as u64, 8]).unwrap();
    let c = socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    bind_to(&world, &mut ctx, c, &abstract_addr(b"cli")).unwrap();
    connect_to(&world, &mut ctx, c, &abstract_addr(b"acc")).unwrap();
    let raw_l = raw_of(&mut ctx, l);
    poke(&world, &ctx, NAME, &[0; 16]);
    poke(&world, &ctx, LEN, &16i32.to_le_bytes());
    match buffer {
        NameBuffer::Valid => {}
        NameBuffer::ReadOnly => space.read_only(NAME, 128),
        NameBuffer::Unmapped => space.fault_at(NAME),
    }
    if traced {
        ctx.thread
            .set_work(crate::task::thread::WORK_TRACED, false, false, false);
    } else {
        space
            .defers
            .store(true, std::sync::atomic::Ordering::SeqCst);
        space
            .defers_faults
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    let numbers = fds::table(&mut ctx).numbers();
    let lowest = (0..).find(|n| !numbers.contains(n)).unwrap();
    let open = world.host.net.open_numbers();
    let logged = world.host.log().len();
    let answer = if four {
        call(
            &mut ctx,
            calls::accept4,
            &[l as u64, NAME, LEN, SOCK_CLOEXEC as u64],
        )
    } else {
        call(&mut ctx, calls::accept, &[l as u64, NAME, LEN])
    };
    let accepted: Vec<i32> = world
        .host
        .net
        .accepts()
        .into_iter()
        .filter(|&(of, _)| of == raw_l)
        .map(|(_, n)| n)
        .collect();
    assert_eq!(accepted.len(), 1, "{what}");
    if let NameBuffer::Valid = buffer {
        // The peer's name and length, and the lowest free number.
        assert_eq!(answer, Ok(lowest as u64), "{what}");
        assert_eq!(i32_at(&peek(&world, &ctx, LEN, 4), 0), 6, "{what}");
        assert_eq!(peek(&world, &ctx, NAME, 6), abstract_addr(b"cli"), "{what}");
        assert_eq!(
            fds::file(&mut ctx, lowest).unwrap().raw(),
            Some(accepted[0]),
            "{what}"
        );
        return;
    }
    assert_eq!(answer, Err(Errno::EFAULT), "{what}");
    // No number was taken: the table is as it was, the lowest free number still free.
    assert_eq!(fds::table(&mut ctx).numbers(), numbers, "{what}");
    assert_eq!(
        fds::file(&mut ctx, lowest).map(|_| ()),
        Err(Errno::EBADF),
        "{what}"
    );
    // The accepted descriptor was closed: the peer reads the end of the stream.
    assert!(
        world.host.log()[logged..].contains(&HostLog::Close(accepted[0])),
        "{what}"
    );
    assert_eq!(world.host.net.open_numbers(), open, "{what}");
    // Nothing is left to fail at the thread's return, and the name was never left to it.
    assert_eq!(space.flush_writes(), Ok(()), "{what}");
    assert!(
        !space
            .log()
            .iter()
            .any(|e| matches!(e, SpaceLog::Deferred(at, _) if *at == NAME)),
        "{what}"
    );
    space.clear_fault();
    assert_eq!(
        call(
            &mut ctx,
            calls::recvfrom,
            &[c as u64, DATA, 16, MSG_DONTWAIT as u64, 0, 0]
        ),
        Ok(0),
        "{what}"
    );
    // The next descriptor takes the lowest free number.
    assert_eq!(
        socket(&mut ctx, AF_UNIX, SOCK_STREAM, 0),
        Ok(lowest),
        "{what}"
    );
}

#[test]
fn an_accept_whose_name_faults_answers_efault_installs_nothing_and_closes_the_connection() {
    for traced in [true, false] {
        for four in [false, true] {
            for buffer in [NameBuffer::ReadOnly, NameBuffer::Unmapped] {
                accept_into(traced, four, buffer);
            }
        }
    }
}

#[test]
fn an_accept_whose_name_lands_takes_the_lowest_free_number() {
    for traced in [true, false] {
        for four in [false, true] {
            accept_into(traced, four, NameBuffer::Valid);
        }
    }
}

#[test]
fn a_waitall_receive_keeps_the_part_that_landed_and_puts_the_rest_after_it() {
    for (call_of, held) in [("recvmsg", false), ("recvfrom", false), ("recvmsg", true)] {
        let what = format!("{call_of}, rest held by the sentry {held}");
        let world = World::new();
        let mut ctx = world.context();
        world.space_moves_sockets(&ctx);
        let (a, b) = pair(&world, &mut ctx, SOCK_STREAM);
        let (raw_a, raw_b) = (raw_of(&mut ctx, a), raw_of(&mut ctx, b));
        // The first part lands in the pages by the space's request.
        poke(&world, &ctx, DATA, b"head-");
        assert_eq!(
            call(&mut ctx, calls::sendto, &[a as u64, DATA, 5, 0, 0, 0]),
            Ok(5)
        );
        poke(&world, &ctx, DATA, &[0; 16]);
        // The rest comes while the receive waits: it lands after the first part, or, where the
        // space no longer moves sockets, the sentry holds it and writes it there.
        let space = world.space_of(&ctx);
        world.host.on_wait(raw_b, move |h| {
            if held {
                *space.sockets.lock().unwrap() = None;
            }
            let msg = OutMsg {
                name: None,
                data: b"tail.",
                control: &[],
                flags: 0,
            };
            assert_eq!(h.net_sendmsg(raw_a, &msg), Ok(5));
        });
        let got = if call_of == "recvmsg" {
            recv_hdr(&world, &ctx, 10, 0);
            call(
                &mut ctx,
                calls::recvmsg,
                &[b as u64, HDR, MSG_WAITALL as u64],
            )
        } else {
            call(
                &mut ctx,
                calls::recvfrom,
                &[b as u64, DATA, 10, MSG_WAITALL as u64, 0, 0],
            )
        };
        assert_eq!(got, Ok(10), "{what}");
        assert_eq!(peek(&world, &ctx, DATA, 10), b"head-tail.", "{what}");
        let requests = world.space_of(&ctx).requests(raw_b);
        let landed = requests
            .iter()
            .filter(|r| r.op == crate::testhost::RequestOp::Recv && r.answer == Ok(5))
            .count();
        assert_eq!(landed, if held { 1 } else { 2 }, "{what}: {requests:?}");
    }
}

/// A listener on a Unix path with one connection in its queue: the listener's number and its real
/// descriptor.
fn listener_with_a_connection(world: &World, ctx: &mut ThreadContext) -> (i32, i32) {
    let l = socket(ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    let mut name = vec![1, 0];
    name.extend_from_slice(b"\0full-table");
    poke(world, ctx, NAME, &name);
    let len = name.len() as u64;
    call(ctx, calls::bind, &[l as u64, NAME, len]).unwrap();
    call(ctx, calls::listen, &[l as u64, 4]).unwrap();
    let c = socket(ctx, AF_UNIX, SOCK_STREAM, 0).unwrap();
    call(ctx, calls::connect, &[c as u64, NAME, len]).unwrap();
    (l, raw_of(ctx, l))
}

#[test]
fn an_accept_on_a_full_table_leaves_the_connection_in_the_queue() {
    use crate::task::rlimit::{RLIMIT_NOFILE, Rlimits};
    let world = World::new();
    let mut ctx = world.context();
    let (l, raw) = listener_with_a_connection(&world, &mut ctx);
    // The table is full: every number below the limit has a file.
    let spare = socket(&mut ctx, AF_INET, SOCK_DGRAM, 0).unwrap();
    let mut limits = Rlimits::default();
    limits
        .set(RLIMIT_NOFILE, spare as u64 + 1, spare as u64 + 1)
        .unwrap();
    ctx.process.publish_limits(&limits);
    assert!(!fds::number_free(&mut ctx));
    // The number of a file that is no socket answers the full table first, a free one `EBADF`,
    // and a bad flag comes between the two.
    let args = [l as u64, 0, 0, 0];
    assert_eq!(call(&mut ctx, calls::accept4, &args), Err(Errno::EMFILE));
    assert_eq!(
        call(&mut ctx, calls::accept4, &[l as u64, 0, 0, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, calls::accept4, &[spare as u64 + 1, 0, 0, 1]),
        Err(Errno::EBADF)
    );
    assert!(world.host.net.accepts().is_empty(), "nothing was taken");
    fds::close(&mut ctx, spare).unwrap();
    assert_eq!(call(&mut ctx, calls::accept4, &args), Ok(spare as u64));
    assert_eq!(world.host.net.accepts().len(), 1);
    assert_eq!(world.host.net.accepts()[0].0, raw);
}

#[test]
fn a_waiting_accept_holds_its_number_until_a_signal_ends_it() {
    let world = World::new();
    let mut ctx = world.context();
    let (l, raw) = listener_with_a_connection(&world, &mut ctx);
    let first = call(&mut ctx, calls::accept, &[l as u64, 0, 0]).unwrap() as i32;
    let mut other = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&ctx.thread),
        Arc::clone(&ctx.process),
        Arc::clone(&ctx.space),
    );
    let (told, tells) = std::sync::mpsc::channel();
    world.host.on_wait(raw, move |_| {
        let opened = socket(&mut other, AF_INET, SOCK_DGRAM, 0);
        told.send(opened).unwrap();
        other.thread.interrupted.store(true, Ordering::SeqCst);
    });
    assert_eq!(
        call(&mut ctx, calls::accept, &[l as u64, 0, 0]),
        Err(Errno::ERESTARTSYS)
    );
    ctx.thread.interrupted.store(false, Ordering::SeqCst);
    assert_eq!(tells.recv().unwrap(), Ok(first + 2), "past the held number");
    assert_eq!(socket(&mut ctx, AF_INET, SOCK_DGRAM, 0), Ok(first + 1));
}
