use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::ipc::ns::{IPC_CREAT, IPC_EXCL, IPC_PRIVATE, get_u64};
use crate::ipc::tests::{call, context_of, space};
use crate::ipc::{new_namespace, set_namespace};
use crate::testhost::World;

const BUF: u64 = 0x10000;

fn send(
    ctx: &mut ThreadContext,
    world: &World,
    id: i32,
    mtype: i64,
    text: &[u8],
    flags: i32,
) -> SysResult<u64> {
    let mut b = mtype.to_le_bytes().to_vec();
    b.extend_from_slice(text);
    space(world, ctx).poke(BUF, &b);
    call(
        ctx,
        msgsnd,
        &[id as u64, BUF, text.len() as u64, flags as u64],
    )
}

fn recv(
    ctx: &mut ThreadContext,
    world: &World,
    id: i32,
    size: u64,
    mtype: i64,
    flags: i32,
) -> SysResult<(i64, Vec<u8>)> {
    let n = call(
        ctx,
        msgrcv,
        &[id as u64, BUF, size, mtype as u64, flags as u64],
    )?;
    let mut b = vec![0u8; 8 + n as usize];
    use crate::platform::SpaceCore;
    space(world, ctx).read(BUF, &mut b).unwrap();
    Ok((
        i64::from_le_bytes(b[..8].try_into().unwrap()),
        b[8..].to_vec(),
    ))
}

fn queue(ctx: &mut ThreadContext) -> i32 {
    call(ctx, msgget, &[IPC_PRIVATE as u64, 0o600]).unwrap() as i32
}

#[test]
fn msgget_finds_makes_and_refuses_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(call(&mut ctx, msgget, &[7, 0o600]), Err(Errno::ENOENT));
    let id = call(&mut ctx, msgget, &[7, (IPC_CREAT | 0o600) as u64]).unwrap();
    assert_eq!(call(&mut ctx, msgget, &[7, 0]), Ok(id));
    assert_eq!(
        call(&mut ctx, msgget, &[7, (IPC_CREAT | IPC_EXCL) as u64]),
        Err(Errno::EEXIST)
    );
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(call(&mut other, msgget, &[7, 0o400]), Err(Errno::EACCES));
    let private = call(&mut ctx, msgget, &[0, 0o600]).unwrap();
    assert_ne!(private, id);
}

#[test]
fn messages_are_picked_by_type() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    for (t, text) in [(3, b"c"), (1, b"a"), (2, b"b"), (1, b"d")] {
        send(&mut ctx, &world, q, t, text, 0).unwrap();
    }
    // A negative type: the lowest type up to its absolute value, the first of it.
    assert_eq!(
        recv(&mut ctx, &world, q, 10, -2, 0).unwrap(),
        (1, b"a".to_vec())
    );
    // MSG_EXCEPT: the first of any other type.
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 3, MSG_EXCEPT).unwrap(),
        (2, b"b".to_vec())
    );
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 3, 0).unwrap(),
        (3, b"c".to_vec())
    );
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 0, 0).unwrap(),
        (1, b"d".to_vec())
    );
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 0, IPC_NOWAIT).err(),
        Some(Errno::ENOMSG)
    );
}

#[test]
fn a_long_message_needs_msg_noerror_and_msg_copy_takes_no_cut() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    send(&mut ctx, &world, q, 1, b"hello", 0).unwrap();
    assert_eq!(recv(&mut ctx, &world, q, 3, 0, 0).err(), Some(Errno::E2BIG));
    // MSG_COPY needs IPC_NOWAIT and no MSG_EXCEPT.
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 0, MSG_COPY).err(),
        Some(Errno::EINVAL)
    );
    assert_eq!(
        recv(
            &mut ctx,
            &world,
            q,
            10,
            0,
            MSG_COPY | IPC_NOWAIT | MSG_EXCEPT
        )
        .err(),
        Some(Errno::EINVAL)
    );
    assert_eq!(
        recv(
            &mut ctx,
            &world,
            q,
            3,
            0,
            MSG_COPY | IPC_NOWAIT | MSG_NOERROR
        )
        .err(),
        Some(Errno::EINVAL)
    );
    assert_eq!(
        recv(&mut ctx, &world, q, 3, 0, MSG_COPY | IPC_NOWAIT).err(),
        Some(Errno::E2BIG)
    );
    // A negative index names no message.
    assert_eq!(
        recv(&mut ctx, &world, q, 10, -1, MSG_COPY | IPC_NOWAIT).err(),
        Some(Errno::ENOMSG)
    );
    assert_eq!(
        recv(&mut ctx, &world, q, 10, 0, MSG_COPY | IPC_NOWAIT).unwrap(),
        (1, b"hello".to_vec())
    );
    // The copy left it; a cut receive takes it.
    assert_eq!(
        recv(&mut ctx, &world, q, 3, 0, MSG_NOERROR).unwrap(),
        (1, b"hel".to_vec())
    );
}

#[test]
fn msgsnd_checks_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    // The type is read first.
    space(&world, &ctx).fault_at(BUF);
    assert_eq!(
        call(&mut ctx, msgsnd, &[u64::MAX, BUF, 99_999, 0]),
        Err(Errno::EFAULT)
    );
    let world = World::new();
    let mut ctx = world.context();
    let q2 = queue(&mut ctx);
    assert_eq!(q, q2);
    assert_eq!(
        send(&mut ctx, &world, q, 1, &[0; 8193], 0),
        Err(Errno::EINVAL)
    );
    assert_eq!(send(&mut ctx, &world, -1, 1, b"x", 0), Err(Errno::EINVAL));
    assert_eq!(send(&mut ctx, &world, q, 0, b"x", 0), Err(Errno::EINVAL));
    assert_eq!(
        send(&mut ctx, &world, q + 1, 1, b"x", 0),
        Err(Errno::EINVAL)
    );
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(send(&mut other, &world, q, 1, b"x", 0), Err(Errno::EACCES));
}

#[test]
fn a_full_queue_answers_eagain_with_ipc_nowait() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    send(&mut ctx, &world, q, 1, &[1; 8192], 0).unwrap();
    send(&mut ctx, &world, q, 1, &[1; 8192], 0).unwrap();
    assert_eq!(
        send(&mut ctx, &world, q, 1, b"x", IPC_NOWAIT),
        Err(Errno::EAGAIN)
    );
    // The count is bounded too: a limit of 2 bytes holds at most 2 empty messages.
    let q2 = queue(&mut ctx);
    let mut ds = [0u8; DS_SIZE];
    crate::ipc::ns::put_u64(&mut ds, 88, 2);
    space(&world, &ctx).poke(BUF + 0x1000, &ds);
    call(&mut ctx, msgctl, &[q2 as u64, IPC_SET as u64, BUF + 0x1000]).unwrap();
    send(&mut ctx, &world, q2, 1, b"", 0).unwrap();
    send(&mut ctx, &world, q2, 1, b"", 0).unwrap();
    assert_eq!(
        send(&mut ctx, &world, q2, 1, b"", IPC_NOWAIT),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn one_room_holds_the_messages_of_all_namespaces() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    let shared = Arc::clone(world.kernel.ipc.shared());
    shared.message_room.store(ROOM - 50, Ordering::SeqCst);
    // A message of no text still costs its record.
    send(&mut ctx, &world, q, 1, b"", 0).unwrap();
    assert_eq!(send(&mut ctx, &world, q, 1, b"x", 0), Err(Errno::ENOMEM));
    // Another namespace shares the room.
    let made = new_namespace(&world.kernel, 0).unwrap();
    drop(set_namespace(&ctx.thread, made));
    let q2 = queue(&mut ctx);
    assert_eq!(send(&mut ctx, &world, q2, 1, b"", 0), Err(Errno::ENOMEM));
    shared.message_room.fetch_sub(ROOM - 50, Ordering::SeqCst);
    send(&mut ctx, &world, q2, 1, b"abc", 0).unwrap();
    assert_eq!(shared.message_room.load(Ordering::SeqCst), 48 + 51);
    recv(&mut ctx, &world, q2, 10, 0, 0).unwrap();
    assert_eq!(shared.message_room.load(Ordering::SeqCst), 48);
}

#[test]
fn each_namespace_numbers_its_own_queues() {
    let world = World::new();
    let mut ctx = world.context();
    let a = queue(&mut ctx);
    let made = new_namespace(&world.kernel, 0).unwrap();
    drop(set_namespace(&ctx.thread, made));
    let b = queue(&mut ctx);
    assert_eq!(a, b);
    assert_eq!(call(&mut ctx, msgget, &[9, 0]), Err(Errno::ENOENT));
}

#[test]
fn msgctl_stat_set_and_rmid() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    send(&mut ctx, &world, q, 1, b"abc", 0).unwrap();
    call(&mut ctx, msgctl, &[q as u64, IPC_STAT as u64, BUF]).unwrap();
    let mut ds = [0u8; DS_SIZE];
    use crate::platform::SpaceCore;
    space(&world, &ctx).read(BUF, &mut ds).unwrap();
    assert_eq!(get_u64(&ds, 72), 3);
    assert_eq!(get_u64(&ds, 80), 1);
    assert_eq!(get_u64(&ds, 88), MSGMNB);
    assert_eq!(
        i32::from_le_bytes(ds[96..100].try_into().unwrap()),
        ctx.process.id()
    );
    // MSG_STAT takes the index and answers the whole ID.
    assert_eq!(
        call(&mut ctx, msgctl, &[0, MSG_STAT as u64, BUF]),
        Ok(q as u64)
    );
    assert_eq!(call(&mut ctx, msgctl, &[0, IPC_INFO as u64, BUF]), Ok(0));
    // A byte limit above 16,384 needs CAP_SYS_RESOURCE.
    let mut other = context_of(&world, 1000, 1000);
    let theirs = queue(&mut other);
    crate::ipc::ns::put_u64(&mut ds, 88, MSGMNB + 1);
    crate::ipc::ns::put_u32(&mut ds, 4, 1000);
    crate::ipc::ns::put_u32(&mut ds, 8, 1000);
    space(&world, &other).poke(BUF, &ds);
    assert_eq!(
        call(&mut other, msgctl, &[theirs as u64, IPC_SET as u64, BUF]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        call(&mut other, msgctl, &[q as u64, IPC_RMID as u64]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        call(&mut ctx, msgctl, &[q as u64, 99, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, msgctl, &[u64::MAX, IPC_RMID as u64]),
        Err(Errno::EINVAL)
    );
    let room = world
        .kernel
        .ipc
        .shared()
        .message_room
        .load(Ordering::SeqCst);
    call(&mut ctx, msgctl, &[q as u64, IPC_RMID as u64]).unwrap();
    assert_eq!(
        world
            .kernel
            .ipc
            .shared()
            .message_room
            .load(Ordering::SeqCst),
        room - 51
    );
    assert_eq!(send(&mut ctx, &world, q, 1, b"x", 0), Err(Errno::EINVAL));
}

#[test]
fn a_blocked_receive_wakes_at_a_send_and_a_removal_ends_a_wait() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    let mut waiter = context_of(&world, 0, 0);
    let wspace = space(&world, &waiter);
    let thread = Arc::clone(&waiter.thread);
    let (tell, told) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let first = call(&mut waiter, msgrcv, &[q as u64, BUF, 10, 0, 0]);
        let _ = tell.send(first);
        call(&mut waiter, msgrcv, &[q as u64, BUF, 10, 0, 0])
    });
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!handle.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    send(&mut ctx, &world, q, 5, b"hi", 0).unwrap();
    assert_eq!(told.recv().unwrap(), Ok(2));
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!handle.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    call(&mut ctx, msgctl, &[q as u64, IPC_RMID as u64]).unwrap();
    assert_eq!(handle.join().unwrap(), Err(Errno::EIDRM));
    let mut b = [0u8; 10];
    use crate::platform::SpaceCore;
    wspace.read(BUF, &mut b).unwrap();
    assert_eq!(&b[8..10], b"hi");
}

#[test]
fn an_interrupted_wait_answers_erestartnohand() {
    let world = World::new();
    let mut ctx = world.context();
    let q = queue(&mut ctx);
    ctx.thread
        .interrupt(&**world.kernel.host(), world.kernel.log());
    assert_eq!(
        call(&mut ctx, msgrcv, &[q as u64, BUF, 10, 0, 0]),
        Err(Errno::ERESTARTNOHAND)
    );
}
