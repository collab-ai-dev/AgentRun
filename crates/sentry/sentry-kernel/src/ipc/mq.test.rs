use std::sync::Arc;

use super::*;
use crate::ipc::tests::context_of;
use crate::ipc::{namespace, new_namespace};
use crate::testhost::World;

fn req(name: &[u8], oflag: i32, attr: Option<Attr>) -> OpenRequest<'_> {
    OpenRequest {
        name,
        oflag,
        mode: 0o640,
        umask: 0o022,
        attr,
        limit: 819_200,
    }
}

fn attr(maxmsg: i64, msgsize: i64) -> Option<Attr> {
    Some(Attr {
        maxmsg,
        msgsize,
        ..Attr::default()
    })
}

#[test]
fn names_are_checked_in_order() {
    assert_eq!(check_name(b"", Errno::EINVAL), Err(Errno::ENOENT));
    assert_eq!(check_name(b".", Errno::EINVAL), Err(Errno::EACCES));
    assert_eq!(check_name(b"..", Errno::EINVAL), Err(Errno::EACCES));
    assert_eq!(check_name(b"a/b", Errno::EINVAL), Err(Errno::EACCES));
    assert_eq!(
        check_name(&[b'a'; 256], Errno::EINVAL),
        Err(Errno::ENAMETOOLONG)
    );
    assert_eq!(check_name(&[0xff], Errno::EINVAL), Err(Errno::EINVAL));
    assert_eq!(check_name(&[0xff], Errno::ENOENT), Err(Errno::ENOENT));
    assert_eq!(check_name(&[b'a'; 255], Errno::EINVAL), Ok(()));
}

#[test]
fn open_finds_makes_and_refuses() {
    let world = World::new();
    let ctx = world.context();
    let ns = namespace(&ctx);
    let host = Arc::clone(world.kernel.host());
    let root = ctx.thread.creds.get();
    assert_eq!(
        open(&ns, &host, &root, req(b"q", O_RDWR, None)).err(),
        Some(Errno::ENOENT)
    );
    let q = open(&ns, &host, &root, req(b"q", O_RDWR | O_CREAT, None)).unwrap();
    assert_eq!((q.maxmsg, q.msgsize, q.mode), (10, 8192, 0o640));
    assert_eq!(
        open(
            &ns,
            &host,
            &root,
            req(b"q", O_RDWR | O_CREAT | O_EXCL, None)
        )
        .err(),
        Some(Errno::EEXIST)
    );
    assert_eq!(
        open(&ns, &host, &root, req(b"q", 3, None)).err(),
        Some(Errno::EINVAL)
    );
    let other = context_of(&world, 1000, 1000).thread.creds.get();
    assert_eq!(
        open(&ns, &host, &other, req(b"q", O_RDONLY, None)).err(),
        Some(Errno::EACCES)
    );
    assert!(open(&ns, &host, &other, req(b"q", O_WRONLY, None)).is_err());
    // Attributes out of bounds.
    for (m, s) in [(0, 1), (1, 0), (11, 1), (1, 8193)] {
        assert_eq!(
            open(&ns, &host, &other, req(b"r", O_CREAT, attr(m, s))).err(),
            Some(Errno::EINVAL)
        );
    }
    // With CAP_SYS_RESOURCE the hard bounds apply.
    let unlimited = |name: &'static [u8], a| OpenRequest {
        limit: u64::MAX,
        ..req(name, O_CREAT, a)
    };
    assert!(open(&ns, &host, &root, unlimited(b"big", attr(65_536, 16))).is_ok());
    assert_eq!(
        open(&ns, &host, &root, unlimited(b"big2", attr(65_537, 16))).err(),
        Some(Errno::EINVAL)
    );
}

#[test]
fn queues_are_counted_before_the_attributes() {
    let world = World::new();
    let ctx = context_of(&World::new(), 1000, 1000);
    let creds = ctx.thread.creds.get();
    let ns = new_namespace(&world.kernel, 1000).unwrap();
    let host = Arc::clone(world.kernel.host());
    let mut held = Vec::new();
    for i in 0..QUEUES_MAX {
        let name = format!("q{i}");
        let mut r = req(name.as_bytes(), O_CREAT, attr(1, 1));
        r.limit = u64::MAX;
        held.push(open(&ns, &host, &creds, r).unwrap());
    }
    let mut r = req(b"over", O_CREAT, attr(0, 0));
    r.limit = u64::MAX;
    assert_eq!(open(&ns, &host, &creds, r).err(), Some(Errno::ENOSPC));
}

#[test]
fn a_queue_charges_its_real_user_in_every_namespace() {
    let world = World::new();
    let ctx = context_of(&world, 1000, 1000);
    let creds = ctx.thread.creds.get();
    let host = Arc::clone(world.kernel.host());
    let a = new_namespace(&world.kernel, 0).unwrap();
    let b = new_namespace(&world.kernel, 0).unwrap();
    let one = charge_of(MSG_DEFAULT, MSGSIZE_DEFAULT);
    let limit = one * 2;
    let mut r = req(b"x", O_CREAT | O_RDWR, None);
    r.limit = limit;
    let qa = open(&a, &host, &creds, r).unwrap();
    let qb = open(&b, &host, &creds, r).unwrap();
    assert_eq!(
        open(&b, &host, &creds, OpenRequest { name: b"y", ..r }).err(),
        Some(Errno::EMFILE)
    );
    // The charge stays while the queue lives, unlinked or not.
    unlink(&a, &creds, b"x").unwrap();
    assert_eq!(
        open(&b, &host, &creds, OpenRequest { name: b"y", ..r }).err(),
        Some(Errno::EMFILE)
    );
    drop(qa);
    assert!(open(&b, &host, &creds, OpenRequest { name: b"y", ..r }).is_ok());
    drop(qb);
}

#[test]
fn an_unlink_by_another_user_answers_eperm_but_to_the_directorys_owner() {
    let world = World::new();
    let host = Arc::clone(world.kernel.host());
    let owner = context_of(&world, 1000, 1000).thread.creds.get();
    let maker = context_of(&world, 2000, 2000).thread.creds.get();
    let other = context_of(&world, 3000, 3000).thread.creds.get();
    let ns = new_namespace(&world.kernel, 2000).unwrap();
    let mode = OpenRequest {
        mode: 0o666,
        umask: 0,
        ..req(b"q", O_CREAT, None)
    };
    let _q = open(&ns, &host, &owner, mode).unwrap();
    assert_eq!(unlink(&ns, &other, b"q"), Err(Errno::EPERM));
    assert_eq!(unlink(&ns, &maker, b"q"), Ok(()));
    assert_eq!(unlink(&ns, &maker, b"q"), Err(Errno::ENOENT));
    let _q = open(&ns, &host, &owner, mode).unwrap();
    assert_eq!(unlink(&ns, &owner, b"q"), Ok(()));
}

#[test]
fn messages_come_by_priority_then_in_order_and_the_eventfd_follows_the_count() {
    let world = World::new();
    let ctx = world.context();
    let ns = namespace(&ctx);
    let host = Arc::clone(world.kernel.host());
    let creds = ctx.thread.creds.get();
    let q = open(&ns, &host, &creds, req(b"q", O_CREAT | O_RDWR, attr(3, 16))).unwrap();
    let t = &ctx.thread;
    let me = (ctx.process.id(), 0);
    assert_eq!(
        q.send(t, &host, me, vec![0; 17], 1, NOWAIT).err(),
        Some(Errno::EMSGSIZE)
    );
    q.send(t, &host, me, b"low".to_vec(), 1, NOWAIT).unwrap();
    q.send(t, &host, me, b"high".to_vec(), 9, NOWAIT).unwrap();
    q.send(t, &host, me, b"low2".to_vec(), 1, NOWAIT).unwrap();
    assert_eq!(
        q.send(t, &host, me, b"x".to_vec(), 1, NOWAIT).err(),
        Some(Errno::EAGAIN)
    );
    assert_eq!(q.receive(t, &host, 15, NOWAIT).err(), Some(Errno::EMSGSIZE));
    assert_eq!(
        q.receive(t, &host, 16, NOWAIT).unwrap(),
        (b"high".to_vec(), 9)
    );
    assert_eq!(
        q.receive(t, &host, 16, NOWAIT).unwrap(),
        (b"low".to_vec(), 1)
    );
    assert_eq!(
        q.receive(t, &host, 16, NOWAIT).unwrap(),
        (b"low2".to_vec(), 1)
    );
    assert_eq!(q.receive(t, &host, 16, NOWAIT).err(), Some(Errno::EAGAIN));
    assert_eq!(q.attr(0).curmsgs, 0);
    let line = q.status(|_| 0);
    assert_eq!(
        String::from_utf8(line).unwrap(),
        "QSIZE:0          NOTIFY:0     SIGNO:0     NOTIFY_PID:0     \n"
    );
}

#[test]
fn one_registration_and_a_notice_on_the_first_message() {
    let world = World::new();
    let ctx = world.context();
    let ns = namespace(&ctx);
    let host = Arc::clone(world.kernel.host());
    let creds = ctx.thread.creds.get();
    let q = open(&ns, &host, &creds, req(b"q", O_CREAT | O_RDWR, None)).unwrap();
    let reg = Registration {
        owner: Arc::downgrade(&ctx.process),
        exec_count: ctx.process.exec_count(),
        kind: SIGEV_SIGNAL,
        signo: 10,
        value: 42,
    };
    q.notify(&ctx.process, Some(reg.clone())).unwrap();
    let other = context_of(&world, 0, 0);
    assert_eq!(
        q.notify(&other.process, Some(reg.clone())).err(),
        Some(Errno::EBUSY)
    );
    // A null event of another process removes nothing.
    q.notify(&other.process, None).unwrap();
    assert_eq!(
        q.notify(&other.process, Some(reg.clone())).err(),
        Some(Errno::EBUSY)
    );
    let notice = q
        .send(&ctx.thread, &host, (7, 1000), b"m".to_vec(), 0, NOWAIT)
        .unwrap()
        .unwrap();
    assert_eq!(
        (notice.signo, notice.value, notice.pid, notice.uid),
        (10, 42, 7, 1000)
    );
    // The registration left with the notice; a second message tells nobody.
    assert!(
        q.send(&ctx.thread, &host, (7, 0), b"m".to_vec(), 0, NOWAIT)
            .unwrap()
            .is_none()
    );
    // A process that took a new image since is not told, and its registration is pruned.
    q.receive(&ctx.thread, &host, 8192, NOWAIT).unwrap();
    q.receive(&ctx.thread, &host, 8192, NOWAIT).unwrap();
    q.notify(&ctx.process, Some(reg.clone())).unwrap();
    ctx.process.bump_exec_count();
    assert!(
        q.send(&ctx.thread, &host, (7, 0), b"m".to_vec(), 0, NOWAIT)
            .unwrap()
            .is_none()
    );
    q.notify(&ctx.process, Some(reg.clone())).unwrap();
    // An end of a descriptor by the registered process ends it.
    q.descriptor_ended(&ctx.process);
    q.notify(&other.process, Some(reg)).unwrap();
}

mod calls {
    use super::super::*;
    use crate::ipc::tests::{call, space};
    use crate::platform::SpaceCore;
    use crate::testhost::World;

    const NAME: u64 = 0x10000;
    const BUF: u64 = 0x11000;
    const ATTR: u64 = 0x12000;
    const EV: u64 = 0x13000;

    fn name(world: &World, ctx: &ThreadContext, n: &[u8]) {
        let mut b = n.to_vec();
        b.push(0);
        space(world, ctx).poke(NAME, &b);
    }

    #[test]
    fn a_queue_opens_as_a_descriptor_and_moves_messages() {
        let world = World::new();
        let mut ctx = world.context();
        name(&world, &ctx, b"q");
        let fd = call(
            &mut ctx,
            mq_open,
            &[NAME, (O_CREAT | O_RDWR) as u64, 0o600, 0],
        )
        .unwrap() as i32;
        let file = fds::file(&mut ctx, fd).unwrap();
        assert_eq!(file.kind, FileKind::MessageQueue);
        // Always close-on-exec.
        assert_eq!(fds::table(&mut ctx).cloexec(fd), Ok(true));
        assert_eq!(
            call(&mut ctx, mq_timedsend, &[fd as u64, BUF, 3, 32_768, 0]),
            Err(Errno::EINVAL)
        );
        assert_eq!(
            call(&mut ctx, mq_timedsend, &[fd as u64, BUF, 8193, 1, 0]),
            Err(Errno::EMSGSIZE)
        );
        space(&world, &ctx).poke(BUF, b"abc");
        // The priority is the low 32 bits.
        call(
            &mut ctx,
            mq_timedsend,
            &[fd as u64, BUF, 3, (1 << 32) | 5, 0],
        )
        .unwrap();
        assert_eq!(
            call(
                &mut ctx,
                mq_timedreceive,
                &[fd as u64, BUF + 0x100, 100, BUF + 0x50, 0]
            ),
            Err(Errno::EMSGSIZE)
        );
        assert_eq!(
            call(
                &mut ctx,
                mq_timedreceive,
                &[fd as u64, BUF + 0x100, 8192, BUF + 0x50, 0]
            ),
            Ok(3)
        );
        let mut got = [0u8; 3];
        space(&world, &ctx).read(BUF + 0x100, &mut got).unwrap();
        assert_eq!(&got, b"abc");
        let mut prio = [0u8; 4];
        space(&world, &ctx).read(BUF + 0x50, &mut prio).unwrap();
        assert_eq!(u32::from_le_bytes(prio), 5);
        // A non-blocking receive of an empty queue; a bad deadline.
        let mut attr = [0u8; ATTR_SIZE];
        attr[..8].copy_from_slice(&i64::from(O_NONBLOCK).to_le_bytes());
        space(&world, &ctx).poke(ATTR, &attr);
        call(&mut ctx, mq_getsetattr, &[fd as u64, ATTR, ATTR + 0x100]).unwrap();
        assert_eq!(
            call(&mut ctx, mq_timedreceive, &[fd as u64, BUF, 8192, 0, 0]),
            Err(Errno::EAGAIN)
        );
        let mut old = [0u8; ATTR_SIZE];
        space(&world, &ctx).read(ATTR + 0x100, &mut old).unwrap();
        assert_eq!(Attr::parse(&old).maxmsg, 10);
        space(&world, &ctx).poke(EV, &[[0u8; 8], (-1i64).to_le_bytes()].concat());
        assert_eq!(
            call(&mut ctx, mq_timedreceive, &[fd as u64, BUF, 8192, 0, EV]),
            Err(Errno::EINVAL)
        );
        attr[..8].copy_from_slice(&0o2i64.to_le_bytes());
        space(&world, &ctx).poke(ATTR, &attr);
        assert_eq!(
            call(&mut ctx, mq_getsetattr, &[999, ATTR, 0]),
            Err(Errno::EINVAL)
        );
        assert_eq!(
            call(&mut ctx, mq_timedsend, &[999, BUF, 1, 0, 0]),
            Err(Errno::EBADF)
        );
        // Unlink by name.
        assert_eq!(call(&mut ctx, mq_unlink, &[NAME]), Ok(0));
        assert_eq!(call(&mut ctx, mq_unlink, &[NAME]), Err(Errno::ENOENT));
    }

    #[test]
    fn mq_open_at_a_full_table_makes_no_queue() {
        let world = World::new();
        let mut ctx = world.context();
        let mut limits = ctx.process.state.lock().rlimits;
        limits
            .set(crate::task::rlimit::RLIMIT_NOFILE, 0, 0)
            .unwrap();
        ctx.process.publish_limits(&limits);
        name(&world, &ctx, b"q");
        assert_eq!(
            call(
                &mut ctx,
                mq_open,
                &[NAME, (O_CREAT | O_RDWR) as u64, 0o600, 0]
            ),
            Err(Errno::EMFILE)
        );
        assert!(namespace(&ctx).mq.lock().get(b"q").is_none());
        name(&world, &ctx, b"");
        assert_eq!(
            call(&mut ctx, mq_open, &[NAME, 0, 0, 0]),
            Err(Errno::ENOENT)
        );
    }

    #[test]
    fn a_notification_signals_the_registered_process() {
        let world = World::new();
        let mut ctx = world.context();
        name(&world, &ctx, b"n");
        let fd = call(
            &mut ctx,
            mq_open,
            &[NAME, (O_CREAT | O_RDWR) as u64, 0o600, 0],
        )
        .unwrap();
        let mut ev = [0u8; SIGEVENT_SIZE];
        ev[..8].copy_from_slice(&7u64.to_le_bytes());
        ev[8..12].copy_from_slice(&10i32.to_le_bytes());
        ev[12..16].copy_from_slice(&SIGEV_THREAD.to_le_bytes());
        space(&world, &ctx).poke(EV, &ev);
        assert_eq!(call(&mut ctx, mq_notify, &[fd, EV]), Err(Errno::EOPNOTSUPP));
        ev[12..16].copy_from_slice(&SIGEV_SIGNAL.to_le_bytes());
        ev[8..12].copy_from_slice(&65i32.to_le_bytes());
        space(&world, &ctx).poke(EV, &ev);
        assert_eq!(call(&mut ctx, mq_notify, &[fd, EV]), Err(Errno::EINVAL));
        ev[8..12].copy_from_slice(&10i32.to_le_bytes());
        space(&world, &ctx).poke(EV, &ev);
        assert_eq!(call(&mut ctx, mq_notify, &[999, EV]), Err(Errno::EBADF));
        call(&mut ctx, mq_notify, &[fd, EV]).unwrap();
        assert_eq!(call(&mut ctx, mq_notify, &[fd, EV]), Err(Errno::EBUSY));
        space(&world, &ctx).poke(BUF, b"x");
        call(&mut ctx, mq_timedsend, &[fd, BUF, 1, 0, 0]).unwrap();
        assert!(ctx.process.signals.pending.has(10));
        let info = ctx.process.signals.pending.take_signal(10).unwrap();
        assert_eq!((info.code, info.value), (SI_MESGQ, 7));
        // The registration left: another may register.
        call(&mut ctx, mq_notify, &[fd, EV]).unwrap();
        call(&mut ctx, mq_notify, &[fd, 0]).unwrap();
        call(&mut ctx, mq_notify, &[fd, EV]).unwrap();
    }

    #[test]
    fn a_close_or_a_dup2_over_the_descriptor_ends_the_registration() {
        let world = World::new();
        let mut ctx = world.context();
        name(&world, &ctx, b"r");
        let fd = call(
            &mut ctx,
            mq_open,
            &[NAME, (O_CREAT | O_RDWR) as u64, 0o600, 0],
        )
        .unwrap();
        let mut ev = [0u8; SIGEVENT_SIZE];
        ev[8..12].copy_from_slice(&10i32.to_le_bytes());
        ev[12..16].copy_from_slice(&SIGEV_SIGNAL.to_le_bytes());
        space(&world, &ctx).poke(EV, &ev);
        call(&mut ctx, mq_notify, &[fd, EV]).unwrap();
        let q = namespace(&ctx).mq.lock().get(b"r").unwrap();
        let other = world.context();
        let reg = || Registration {
            owner: Arc::downgrade(&other.process),
            exec_count: other.process.exec_count(),
            kind: SIGEV_SIGNAL,
            signo: 10,
            value: 0,
        };
        assert_eq!(q.notify(&other.process, Some(reg())), Err(Errno::EBUSY));
        // A second descriptor of the queue: its close ends the registration.
        use crate::testhost::io::call as sys;
        let second = sys(&mut ctx, crate::sys::nr::DUP, &[fd]).unwrap();
        sys(&mut ctx, crate::sys::nr::CLOSE, &[second]).unwrap();
        assert_eq!(q.notify(&other.process, Some(reg())), Ok(()));
        q.notify(&other.process, None).unwrap();
        call(&mut ctx, mq_notify, &[fd, EV]).unwrap();
        // A dup2 over the number ends it too.
        let (r, _) = crate::testhost::io::make_pipe(&mut ctx, 0);
        sys(&mut ctx, crate::sys::nr::DUP2, &[r as u64, fd]).unwrap();
        assert_eq!(q.notify(&other.process, Some(reg())), Ok(()));
    }
}
