use std::sync::Arc;

use super::*;
use crate::context::ThreadContext;
use crate::platform::SysResult;
use crate::spawn::SpawnRequest;
use crate::sys::Handler;
use crate::testhost::{TestSpace, World};

/// A context of a process of `uid` and `gid` (root holds the root capabilities).
pub(crate) fn context_of(world: &World, uid: u32, gid: u32) -> ThreadContext {
    let made = world
        .made_with(&SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            uid,
            gid,
            ..SpawnRequest::default()
        })
        .unwrap_or_else(|e| panic!("a process: {e}"));
    made.thread.set_host_tid(4242);
    ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&made.thread),
        Arc::clone(&made.process),
        Arc::clone(&made.space),
    )
}

/// Serves a handler with these arguments.
pub(crate) fn call(ctx: &mut ThreadContext, h: Handler, args: &[u64]) -> SysResult<u64> {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    h(ctx)
}

/// The test space of a context.
pub(crate) fn space(world: &World, ctx: &ThreadContext) -> Arc<TestSpace> {
    world.space_of(ctx)
}

#[test]
fn the_ipc_calls_are_registered_once() {
    let t = crate::sys::CallTable::build();
    assert!(t.duplicates().is_empty());
    for n in [
        nr::MSGGET,
        nr::MSGSND,
        nr::MSGRCV,
        nr::MSGCTL,
        nr::SEMGET,
        nr::SEMOP,
        nr::SEMTIMEDOP,
        nr::SEMCTL,
        nr::SHMGET,
        nr::SHMAT,
        nr::SHMDT,
        nr::SHMCTL,
    ] {
        assert!(matches!(t.arm(u64::from(n)), crate::sys::Arm::Handler(_)));
    }
}

#[test]
fn a_thread_reads_the_first_namespace_until_it_switches() {
    let world = World::new();
    let ctx = world.context();
    let first = namespace(&ctx);
    assert!(first.is_first());
    assert_eq!(first.creator_uid(), 0);
    let made = new_namespace(&world.kernel, 1000).unwrap();
    assert!(!made.is_first());
    assert_eq!(made.creator_uid(), 1000);
    drop(set_namespace(&ctx.thread, Arc::clone(&made)));
    assert!(Arc::ptr_eq(&namespace(&ctx), &made));
}

#[test]
fn at_most_1024_made_namespaces_live() {
    let world = World::new();
    let mut live = Vec::new();
    for _ in 0..ns::MAX_MADE {
        live.push(new_namespace(&world.kernel, 0).unwrap());
    }
    assert_eq!(
        new_namespace(&world.kernel, 0).err(),
        Some(crate::platform::Errno::ENOSPC)
    );
    live.pop();
    assert!(new_namespace(&world.kernel, 0).is_ok());
}

#[test]
fn a_child_shares_the_undo_record_only_with_sysvsem() {
    let parent = StatePart {
        undo: Some(UndoRecord::new()),
    };
    assert!(clone_state(&parent, false).undo.is_none());
    let child = clone_state(&parent, true);
    assert!(Arc::ptr_eq(
        child.undo.as_ref().unwrap(),
        parent.undo.as_ref().unwrap()
    ));
}
