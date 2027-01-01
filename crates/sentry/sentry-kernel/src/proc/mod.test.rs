use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::context::ThreadContext;
use crate::platform::{Exit, SpaceCore};
use crate::sys::{Handler, nr};
use crate::task::cred::CAP_SETUID;
use crate::task::rlimit::{RLIMIT_NOFILE, RLIMIT_STACK};
use crate::task::{ExitStatus, Process, ThreadInit};
use crate::testhost::{HostLog, SpawnMode, TestSpace, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn read_i32(space: &TestSpace, at: u64) -> i32 {
    let mut b = [0u8; 4];
    space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    i32::from_le_bytes(b)
}

const ANY: u64 = u64::MAX;

#[test]
fn fork_exit_and_wait() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Threads);
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.script_fork_exits([Ok(Exit::Syscall {
        nr: u64::from(nr::EXIT_GROUP),
    })]);
    ctx.regs.rdi = 3;
    let pid = ok(clone::fork(&mut ctx)) as i32;
    assert!(pid > ctx.process.id());
    world.host.join();
    // The child is a zombie of its parent; the sentry's process 1 does not take it.
    assert!(world.events.all().is_empty());
    assert_eq!(
        world.kernel.table.lock().process(pid).map(|p| p.id()),
        Some(pid)
    );
    // A zombie keeps its directory but has no places left.
    let tree = crate::fs::trees::Tree::Proc;
    let at = |inner: String| crate::pseudo::trees::resolve(&ctx, tree, inner.as_bytes()).err();
    assert_eq!(at(format!("/{pid}")), None);
    for place in ["cwd", "root", "exe"] {
        assert_eq!(
            at(format!("/{pid}/{place}")),
            Some(Errno::ENOENT),
            "{place}"
        );
    }
    assert_eq!(at(format!("/{}/cwd", ctx.process.id())), None);
    let got = ok(sys(&mut ctx, wait::wait4, [ANY, 0x5000, 0, 0, 0, 0])) as i32;
    assert_eq!(got, pid);
    assert_eq!(read_i32(&space, 0x5000), 3 << 8);
    // Reaped: out of the table and the parent's children.
    assert!(world.kernel.table.lock().process(pid).is_none());
    assert!(ctx.process.state.lock().children.is_empty());
    assert_eq!(
        sys(&mut ctx, wait::wait4, [ANY, 0, 0, 0, 0, 0]),
        Err(Errno::ECHILD)
    );
}

/// A sentry thread serves one task after another, and holds the state of the last one.
#[test]
fn a_child_whose_fpu_state_cannot_be_loaded_starts_with_the_initial_one() {
    let sets = |fails: bool| {
        let world = World::new();
        world.host.set_spawn(SpawnMode::Threads);
        let mut ctx = world.context();
        world.space_of(&ctx).script_fork_exits([Ok(Exit::Syscall {
            nr: u64::from(nr::EXIT_GROUP),
        })]);
        if fails {
            world.host.fail_fpu();
        }
        ok(clone::fork(&mut ctx));
        world.host.join();
        let log = world.host.log();
        log.iter().filter(|&done| *done == HostLog::FpuSet).count()
    };
    assert_eq!((sets(false), sets(true)), (1, 2));
}

#[test]
fn vfork_waits_for_the_child() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Threads);
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    // The child runs in the parent's own space.
    space.script_exits([Ok(Exit::Syscall {
        nr: u64::from(nr::EXIT_GROUP),
    })]);
    ctx.regs.rdi = 7;
    let pid = ok(clone::vfork(&mut ctx)) as i32;
    // The parent came back only once the child released it, at the start of its end.
    let child = world.kernel.table.lock().process(pid).cloned();
    assert!(child.is_some_and(|c| c.threads().iter().all(|t| t.proc.vfork.lock().is_none())));
    world.host.join();
    let got = ok(sys(&mut ctx, wait::wait4, [pid as u64, 0x5000, 0, 0, 0, 0])) as i32;
    assert_eq!(got, pid);
    assert_eq!(read_i32(&space, 0x5000), 7 << 8);
}

/// A child of `parent` with one thread, made by hand.
fn child_of(world: &World, parent: &Arc<Process>) -> (Arc<Process>, Arc<crate::task::Thread>) {
    let made = world.made();
    {
        let mut s = made.process.state.lock();
        s.parent = Arc::downgrade(parent);
    }
    made.process.set_parent_id(parent.id());
    world
        .kernel
        .init()
        .state
        .lock()
        .children
        .retain(|c| !Arc::ptr_eq(c, &made.process));
    parent.state.lock().children.push(Arc::clone(&made.process));
    (made.process, made.thread)
}

#[test]
fn wnohang_waitid_and_wnowait() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let (child, thread) = child_of(&world, &ctx.process);
    assert_eq!(
        sys(
            &mut ctx,
            wait::wait4,
            [ANY, 0, u64::from(wait::WNOHANG), 0, 0, 0]
        ),
        Ok(0)
    );
    // waitid with nothing: 128 zero bytes at the info address.
    space.poke(0x6000, &[0xff; 128]);
    let opts = u64::from(wait::WNOHANG | wait::WEXITED);
    assert_eq!(
        sys(&mut ctx, wait::waitid, [0, 0, 0x6000, opts, 0, 0]),
        Ok(0)
    );
    let mut info = [0xffu8; 128];
    space
        .read(0x6000, &mut info)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(info, [0; 128]);
    // The child ends, killed.
    child.state.lock().exiting = Some(ExitStatus::Signaled {
        signo: 9,
        core: false,
    });
    exit::end_thread(&world.kernel, &child, &thread);
    // WNOWAIT keeps it.
    let keep = u64::from(wait::WEXITED | wait::WNOWAIT);
    assert_eq!(
        sys(
            &mut ctx,
            wait::waitid,
            [1, child.id() as u64, 0x6000, keep, 0, 0]
        ),
        Ok(0)
    );
    assert_eq!(read_i32(&space, 0x6000), 17);
    assert_eq!(read_i32(&space, 0x6008), crate::signals::CLD_KILLED);
    assert_eq!(read_i32(&space, 0x6010), child.id());
    assert_eq!(read_i32(&space, 0x6018), 9);
    assert!(world.kernel.table.lock().process(child.id()).is_some());
    // wait4 takes it: the killed status, no core bit.
    let got = ok(sys(&mut ctx, wait::wait4, [ANY, 0x5000, 0, 0x7000, 0, 0]));
    assert_eq!(got as i32, child.id());
    assert_eq!(read_i32(&space, 0x5000), 9);
    assert!(world.kernel.table.lock().process(child.id()).is_none());
    // Refusals.
    assert_eq!(
        sys(&mut ctx, wait::wait4, [ANY, 0, 0x100, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            wait::wait4,
            [i32::MIN as u32 as u64, 0, 0, 0, 0, 0]
        ),
        Err(Errno::ESRCH)
    );
    assert_eq!(
        sys(
            &mut ctx,
            wait::waitid,
            [0, 0, 0, u64::from(wait::WNOHANG), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            wait::waitid,
            [1, 0, 0, u64::from(wait::WEXITED), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            wait::waitid,
            [9, 0, 0, u64::from(wait::WEXITED), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_clone_child_needs_wclone() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, thread) = child_of(&world, &ctx.process);
    child.state.lock().exit_signal = 0;
    exit::end_thread(&world.kernel, &child, &thread);
    assert_eq!(
        sys(
            &mut ctx,
            wait::wait4,
            [ANY, 0, u64::from(wait::WNOHANG), 0, 0, 0]
        ),
        Err(Errno::ECHILD)
    );
    let got = ok(sys(
        &mut ctx,
        wait::wait4,
        [ANY, 0, u64::from(wait::WCLONE), 0, 0, 0],
    ));
    assert_eq!(got as i32, child.id());
}

#[test]
fn the_last_thread_to_begin_its_exit_gives_the_status() {
    let world = World::new();
    let mut first = world.context();
    let second = crate::task::Thread::new(ThreadInit {
        id: 77,
        process: Arc::downgrade(&first.process),
        start_ns: 0,
        creds: first.thread.creds.get(),
        fs: first.thread.fs.for_clone(true, true),
    });
    first.process.state.lock().threads.push(Arc::clone(&second));
    let mut other = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&second),
        Arc::clone(&first.process),
        Arc::clone(&first.space),
    );
    // The leader first, then the other: the other's code.
    ok(sys(&mut first, exit::exit, [1, 0, 0, 0, 0, 0]));
    ok(sys(&mut other, exit::exit, [2, 0, 0, 0, 0, 0]));
    assert!(first.result.ends && other.result.ends);
    exit::end_thread(&world.kernel, &first.process, &first.thread);
    exit::end_thread(&world.kernel, &other.process, &second);
    // The sentry's process 1 reaped it at once.
    assert_eq!(
        world.events.all(),
        [crate::kernel::KernelEvent::Exited {
            pid: first.process.id(),
            status: ExitStatus::Exited(2)
        }]
    );
}

#[test]
fn orphans_go_to_the_sentrys_process_1() {
    let world = World::new();
    let ctx = world.context();
    let (child, child_thread) = child_of(&world, &ctx.process);
    // The child ends first: a zombie the parent did not wait for.
    exit::end_thread(&world.kernel, &child, &child_thread);
    // The parent ends: process 1 adopts and reaps the zombie, and reaps the parent.
    exit::end_thread(&world.kernel, &ctx.process, &ctx.thread);
    let events = world.events.all();
    assert_eq!(events.len(), 2);
    assert!(world.kernel.table.lock().process(child.id()).is_none());
    assert!(world.kernel.init().state.lock().children.is_empty());
}

#[test]
fn clone_refusals() {
    let world = World::new();
    let mut ctx = world.context();
    let thread_no_sighand = clone::CLONE_THREAD | clone::CLONE_VM;
    assert_eq!(
        sys(&mut ctx, clone::clone, [thread_no_sighand, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            clone::clone,
            [clone::CLONE_SIGHAND, 0, 0, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    // An exit signal above 64.
    assert_eq!(
        sys(&mut ctx, clone::clone, [65, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // PIDFD with PARENT_SETTID names one word in the legacy call.
    let pidfd = clone::CLONE_PIDFD | clone::CLONE_PARENT_SETTID;
    assert_eq!(
        sys(&mut ctx, clone::clone, [pidfd, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A TLS past the top.
    let tls = clone::CLONE_SETTLS | 17;
    assert_eq!(
        sys(&mut ctx, clone::clone, [tls, 0, 0, 0, u64::MAX, 0]),
        Err(Errno::EPERM)
    );
    // clone3: sizes, a nonzero tail, set_tid.
    let space = world.space_of(&ctx);
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 4097, 0, 0, 0, 0]),
        Err(Errno::E2BIG)
    );
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 63, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    space.poke(0x8000 + 88, &[1]);
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 96, 0, 0, 0, 0]),
        Err(Errno::E2BIG)
    );
    space.poke(0x8000 + 88, &[0]);
    // An exit signal above 64 in clone3.
    space.poke(0x8000 + 32, &65u64.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 88, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    space.poke(0x8000 + 32, &17u64.to_le_bytes());
    // set_tid: the sentry chooses every ID.
    space.poke(0x9000, &5i32.to_le_bytes());
    space.poke(0x8000 + 64, &0x9000u64.to_le_bytes());
    space.poke(0x8000 + 72, &1u64.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 88, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    // CLONE_NEWTIME.
    space.poke(0x8000 + 64, &[0; 16]);
    space.poke(0x8000, &clone::CLONE_NEWTIME.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, clone::clone3, [0x8000, 88, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_failed_start_leaves_nothing() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(Errno::ENOMEM.0));
    let mut ctx = world.context();
    let before = world.kernel.table.lock().in_use();
    assert_eq!(sys(&mut ctx, clone::fork, [0; 6]), Err(Errno::ENOMEM));
    assert_eq!(world.kernel.table.lock().in_use(), before);
    assert!(ctx.process.state.lock().children.is_empty());
}

#[test]
fn ids_groups_and_sessions() {
    let world = World::new();
    let mut ctx = world.context();
    let pid = ctx.process.id() as u64;
    assert_eq!(sys(&mut ctx, ids::getpid, [0; 6]), Ok(pid));
    assert_eq!(sys(&mut ctx, ids::gettid, [0; 6]), Ok(pid));
    // A top-level tenant's parent reads 0.
    assert_eq!(sys(&mut ctx, ids::getppid, [0; 6]), Ok(0));
    assert_eq!(sys(&mut ctx, ids::getpgrp, [0; 6]), Ok(1));
    assert_eq!(sys(&mut ctx, ids::setsid, [0; 6]), Ok(pid));
    assert_eq!(sys(&mut ctx, ids::getsid, [0; 6]), Ok(pid));
    assert_eq!(sys(&mut ctx, ids::getpgid, [pid, 0, 0, 0, 0, 0]), Ok(pid));
    // It leads its group now.
    assert_eq!(sys(&mut ctx, ids::setsid, [0; 6]), Err(Errno::EPERM));
    // A session leader cannot change its group.
    assert_eq!(
        sys(&mut ctx, ids::setpgid, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(&mut ctx, ids::setpgid, [0, u64::MAX, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, ids::getpgid, [9999, 0, 0, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    // A child: into a new group of its own; after its exec, EACCES.
    let (child, _t) = child_of(&world, &ctx.process);
    {
        let mut s = child.state.lock();
        s.sid = ctx.process.id();
        s.pgid = ctx.process.id();
    }
    assert_eq!(
        sys(&mut ctx, ids::setpgid, [child.id() as u64, 0, 0, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(child.state.lock().pgid, child.id());
    child.state.lock().proc.execed = true;
    assert_eq!(
        sys(&mut ctx, ids::setpgid, [child.id() as u64, pid, 0, 0, 0, 0]),
        Err(Errno::EACCES)
    );
    // set_tid_address answers the caller's ID.
    assert_eq!(
        sys(&mut ctx, ids::set_tid_address, [0x1234, 0, 0, 0, 0, 0]),
        Ok(pid)
    );
    assert_eq!(
        ctx.thread.futex.clear_child_tid.load(Ordering::SeqCst),
        0x1234
    );
}

#[test]
fn credential_calls() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let gen0 = ctx.thread.creds.generation();
    ok(sys(&mut ctx, creds::setresuid, [1000, 1000, 1000, 0, 0, 0]));
    assert_eq!(sys(&mut ctx, creds::getuid, [0; 6]), Ok(1000));
    assert_eq!(sys(&mut ctx, creds::geteuid, [0; 6]), Ok(1000));
    let c = ctx.thread.creds.get();
    assert_eq!(c.caps.permitted, 0);
    assert!(!c.has(CAP_SETUID));
    assert!(ctx.thread.creds.generation() > gen0);
    // The change cleared the dump flag; the leader's change is the process's.
    assert!(!ctx.process.state.lock().dumpable);
    assert_eq!(ctx.process.credentials().euid, 1000);
    // No way back.
    assert_eq!(
        sys(&mut ctx, creds::setuid, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(
            &mut ctx,
            creds::setuid,
            [u64::from(u32::MAX), 0, 0, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    // setfsuid answers the old ID and refuses quietly.
    assert_eq!(sys(&mut ctx, creds::setfsuid, [5, 0, 0, 0, 0, 0]), Ok(1000));
    assert_eq!(ctx.thread.creds.get().fsuid, 1000);
    // getresuid.
    ok(sys(
        &mut ctx,
        creds::getresuid,
        [0x100, 0x104, 0x108, 0, 0, 0],
    ));
    assert_eq!(read_i32(&space, 0x108), 1000);
    // getgroups: a count below the number of groups.
    assert_eq!(sys(&mut ctx, creds::getgroups, [0, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, creds::getgroups, [u64::MAX, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, creds::setgroups, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn capget_and_capset() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(0x100, &creds::CAP_V3.to_le_bytes());
    space.poke(0x104, &0i32.to_le_bytes());
    ok(sys(&mut ctx, creds::capget, [0x100, 0x200, 0, 0, 0, 0]));
    let root = crate::task::cred::ROOT_CAPS;
    assert_eq!(read_i32(&space, 0x200) as u32, root as u32);
    assert_eq!(read_i32(&space, 0x20c) as u32, (root >> 32) as u32);
    // An unknown version writes the newest; with no data it answers 0.
    space.poke(0x100, &1u32.to_le_bytes());
    assert_eq!(sys(&mut ctx, creds::capget, [0x100, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(read_i32(&space, 0x100) as u32, creds::CAP_V3);
    space.poke(0x100, &1u32.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, creds::capget, [0x100, 0x200, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // capset: drop all but CAP_KILL.
    space.poke(0x100, &creds::CAP_V3.to_le_bytes());
    let kill = 1u32 << 5;
    let data: Vec<u8> = [kill, kill, 0, 0, 0, 0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    space.poke(0x300, &data);
    ok(sys(&mut ctx, creds::capset, [0x100, 0x300, 0, 0, 0, 0]));
    assert_eq!(ctx.thread.creds.get().caps.permitted, u64::from(kill));
    // Raising the permitted set again is refused.
    let more: Vec<u8> = [kill | 1, kill | 1, 0, 0, 0, 0]
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .collect();
    space.poke(0x300, &more);
    assert_eq!(
        sys(&mut ctx, creds::capset, [0x100, 0x300, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    // Another thread's ID.
    space.poke(0x104, &9999i32.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, creds::capset, [0x100, 0x300, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    // The version is read first: an unreadable pid word matters only after a known version.
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(0x100, &0x1234u32.to_le_bytes());
    space.fault_at(0x104);
    assert_eq!(
        sys(&mut ctx, creds::capget, [0x100, 0x200, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(read_i32(&space, 0x100) as u32, creds::CAP_V3);
    space.poke(0x100, &0x1234u32.to_le_bytes());
    assert_eq!(sys(&mut ctx, creds::capget, [0x100, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(read_i32(&space, 0x100) as u32, creds::CAP_V3);
    assert_eq!(sys(&mut ctx, creds::capget, [0x100, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, creds::capget, [0x100, 0x200, 0, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn a_new_thread_and_a_forked_process_take_the_calling_threads_name() {
    // A thread with a name of its own beside the process's: what it makes takes its name.
    {
        let world = World::new();
        world.host.set_spawn(SpawnMode::Answer(0));
        let mut ctx = world.context();
        ctx.process.state.lock().set_comm(b"proc");
        let mut own = [0u8; 16];
        own[..6].copy_from_slice(b"worker");
        *ctx.thread.proc.name.lock() = own;
        let flags = clone::CLONE_THREAD | clone::CLONE_SIGHAND | clone::CLONE_VM;
        let tid = ok(sys(
            &mut ctx,
            clone::clone,
            [flags, 0x7000_0000, 0, 0, 0, 0],
        )) as i32;
        let made = world.kernel.table.lock().thread(tid).cloned().unwrap();
        assert_eq!(&made.proc.name.lock()[..7], b"worker\0");
        assert_eq!(ctx.process.state.lock().comm(), b"proc");
        // The process's comm file shows the process's name, the thread's its own.
        assert_eq!(
            crate::pseudo::proc::small(&ctx, &ctx.process, None, "comm"),
            Ok(b"proc\n".to_vec())
        );
        assert_eq!(
            crate::pseudo::proc::small(&ctx, &ctx.process, Some(&made), "comm"),
            Ok(b"worker\n".to_vec())
        );
        let pid = ok(clone::fork(&mut ctx)) as i32;
        let child = world.kernel.table.lock().process(pid).cloned().unwrap();
        assert_eq!(child.state.lock().comm(), b"worker");
        let first = world.kernel.table.lock().thread(pid).cloned().unwrap();
        assert_eq!(&first.proc.name.lock()[..7], b"worker\0");
    }
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let ctx = world.context();
    let space = world.space_of(&ctx);
    // A thread that is not the leader names itself: the process's name stays.
    let leader_name = ctx.process.state.lock().comm;
    let worker = Thread::new(ThreadInit {
        id: 77,
        process: Arc::downgrade(&ctx.process),
        start_ns: 0,
        creds: ctx.thread.creds.get(),
        fs: ctx.thread.fs.for_clone(true, true),
    });
    ctx.process.state.lock().threads.push(Arc::clone(&worker));
    world.kernel.table.lock().insert_thread(Arc::clone(&worker));
    drop(worker.set_space(Some(Arc::clone(&ctx.space))));
    let mut wctx = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&worker),
        Arc::clone(&ctx.process),
        Arc::clone(&ctx.space),
    );
    space.poke(0x500, b"worker\0");
    ok(sys(
        &mut wctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_NAME), 0x500, 0, 0, 0, 0],
    ));
    assert_eq!(ctx.process.state.lock().comm, leader_name);
    // A thread it makes takes its name.
    let flags = clone::CLONE_THREAD | clone::CLONE_VM | clone::CLONE_SIGHAND;
    let tid = ok(sys(&mut wctx, clone::clone, [flags, 0, 0, 0, 0, 0])) as i32;
    let made = world.kernel.table.lock().thread(tid).cloned().unwrap();
    assert_eq!(&made.proc.name.lock()[..7], b"worker\0");
    // A process it forks is named as it is.
    let pid = ok(clone::fork(&mut wctx)) as i32;
    let child = world.kernel.table.lock().process(pid).cloned().unwrap();
    assert_eq!(child.state.lock().comm(), b"worker");
    // PR_GET_NAME answers the thread's own name, NUL-padded.
    ok(sys(
        &mut wctx,
        prctl::prctl,
        [u64::from(prctl::PR_GET_NAME), 0x600, 0, 0, 0, 0],
    ));
    let mut got = [0u8; 16];
    space.read(0x600, &mut got).unwrap();
    assert_eq!(&got[..7], b"worker\0");
    assert_eq!(got[7..], [0; 9]);
}

#[test]
fn a_child_takes_a_user_and_keeps_an_ambient_capability_of_its_root() {
    use crate::task::cred::CAP_NET_BIND_SERVICE;
    const CAP_SYS_TIME: u32 = 25;
    // A capability of the tenant's root set is kept and raised; one outside it is refused.
    for (cap, allowed) in [(CAP_NET_BIND_SERVICE, true), (CAP_SYS_TIME, false)] {
        let world = World::new();
        let mut ctx = world.context();
        let space = world.space_of(&ctx);
        // The sequence of a Go child with a user and ambient capabilities.
        assert_eq!(
            sys(
                &mut ctx,
                prctl::prctl,
                [u64::from(prctl::PR_SET_KEEPCAPS), 1, 0, 0, 0, 0],
            ),
            Ok(0)
        );
        assert_eq!(sys(&mut ctx, creds::setgroups, [0, 0, 0, 0, 0, 0]), Ok(0));
        assert_eq!(sys(&mut ctx, creds::setgid, [65534, 0, 0, 0, 0, 0]), Ok(0));
        assert_eq!(sys(&mut ctx, creds::setuid, [65534, 0, 0, 0, 0, 0]), Ok(0));
        // With keepcaps, the change of user keeps the permitted set and clears the effective.
        let c = ctx.thread.creds.get();
        assert_eq!(c.caps.permitted, crate::task::cred::ROOT_CAPS);
        assert_eq!(c.caps.effective, 0);
        space.poke(0x100, &creds::CAP_V3.to_le_bytes());
        space.poke(0x104, &0i32.to_le_bytes());
        ok(sys(&mut ctx, creds::capget, [0x100, 0x200, 0, 0, 0, 0]));
        let mut data = [0u8; 24];
        space.read(0x200, &mut data).unwrap();
        // The bit in the permitted and inheritable words.
        let (word, bit) = ((cap / 32) as usize, 1u32 << (cap % 32));
        for set in [1, 2] {
            let at = word * 12 + set * 4;
            let v = u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) | bit;
            data[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        space.poke(0x300, &data);
        let set = sys(&mut ctx, creds::capset, [0x100, 0x300, 0, 0, 0, 0]);
        let raise = sys(
            &mut ctx,
            prctl::prctl,
            [
                u64::from(prctl::PR_CAP_AMBIENT),
                prctl::PR_CAP_AMBIENT_RAISE,
                u64::from(cap),
                0,
                0,
                0,
            ],
        );
        if allowed {
            assert_eq!((set, raise), (Ok(0), Ok(0)), "{cap}");
            assert_ne!(ctx.thread.creds.get().caps.ambient & (1 << cap), 0);
        } else {
            assert_eq!(
                (set, raise),
                (Err(Errno::EPERM), Err(Errno::EPERM)),
                "{cap}"
            );
        }
    }
}

#[test]
fn limits() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let mut l = Vec::new();
    l.extend_from_slice(&(4u64 << 20).to_le_bytes());
    l.extend_from_slice(&(16u64 << 20).to_le_bytes());
    space.poke(0x100, &l);
    ok(sys(
        &mut ctx,
        limits::setrlimit,
        [u64::from(RLIMIT_STACK), 0x100, 0, 0, 0, 0],
    ));
    ok(sys(
        &mut ctx,
        limits::getrlimit,
        [u64::from(RLIMIT_STACK), 0x200, 0, 0, 0, 0],
    ));
    let mut got = [0u8; 16];
    space
        .read(0x200, &mut got)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&got[..], &l[..]);
    assert_eq!(
        sys(&mut ctx, limits::getrlimit, [16, 0x200, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // Soft above hard.
    let mut bad = Vec::new();
    bad.extend_from_slice(&(32u64 << 20).to_le_bytes());
    bad.extend_from_slice(&(16u64 << 20).to_le_bytes());
    space.poke(0x300, &bad);
    assert_eq!(
        sys(
            &mut ctx,
            limits::setrlimit,
            [u64::from(RLIMIT_STACK), 0x300, 0, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    // RLIMIT_NOFILE past fs.nr_open.
    let mut nofile = Vec::new();
    nofile.extend_from_slice(&1024u64.to_le_bytes());
    nofile.extend_from_slice(&((1u64 << 20) + 1).to_le_bytes());
    space.poke(0x400, &nofile);
    assert_eq!(
        sys(
            &mut ctx,
            limits::setrlimit,
            [u64::from(RLIMIT_NOFILE), 0x400, 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    // prlimit64 of the caller: the old one comes back.
    ok(sys(
        &mut ctx,
        limits::prlimit64,
        [0, u64::from(RLIMIT_STACK), 0, 0x500, 0, 0],
    ));
    space
        .read(0x500, &mut got)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&got[..], &l[..]);
    // Without CAP_SYS_RESOURCE a hard limit only falls.
    ok(sys(&mut ctx, creds::setresuid, [1000, 1000, 1000, 0, 0, 0]));
    let mut up = Vec::new();
    up.extend_from_slice(&(4u64 << 20).to_le_bytes());
    up.extend_from_slice(&(32u64 << 20).to_le_bytes());
    space.poke(0x600, &up);
    assert_eq!(
        sys(
            &mut ctx,
            limits::setrlimit,
            [u64::from(RLIMIT_STACK), 0x600, 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(
            &mut ctx,
            limits::prlimit64,
            [9999, u64::from(RLIMIT_STACK), 0, 0, 0, 0]
        ),
        Err(Errno::ESRCH)
    );
}

#[test]
fn prctl_arch_prctl_and_personality() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(0x100, b"a-very-long-thread-name\0");
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_NAME), 0x100, 0, 0, 0, 0],
    ));
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_GET_NAME), 0x200, 0, 0, 0, 0],
    ));
    let mut name = [0u8; 16];
    space
        .read(0x200, &mut name)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&name, b"a-very-long-thr\0");
    assert_eq!(ctx.process.state.lock().comm(), b"a-very-long-thr");
    // Dumpable 0 or 1.
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_SET_DUMPABLE), 2, 0, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_DUMPABLE), 0, 0, 0, 0, 0],
    ));
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_GET_DUMPABLE), 0, 0, 0, 0, 0]
        ),
        Ok(0)
    );
    // no_new_privs: 1 only, the other arguments 0.
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_SET_NO_NEW_PRIVS), 1, 1, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_NO_NEW_PRIVS), 1, 0, 0, 0, 0],
    ));
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_GET_NO_NEW_PRIVS), 0, 0, 0, 0, 0]
        ),
        Ok(1)
    );
    // Securebits: a lock cannot be cleared.
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_SECUREBITS), 0x3, 0, 0, 0, 0],
    ));
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_SET_SECUREBITS), 0x1, 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_SET_SECUREBITS), 0x1003, 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    // The bounding set.
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_CAPBSET_READ), 41, 0, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_CAPBSET_READ), 21, 0, 0, 0, 0]
        ),
        Ok(1)
    );
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_CAPBSET_DROP), 21, 0, 0, 0, 0],
    ));
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_CAPBSET_READ), 21, 0, 0, 0, 0]
        ),
        Ok(0)
    );
    // Subreaper, timer slack, an unknown option.
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_CHILD_SUBREAPER), 1, 0, 0, 0, 0],
    ));
    assert!(ctx.process.state.lock().subreaper);
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [u64::from(prctl::PR_SET_TIMERSLACK), 1000, 0, 0, 0, 0],
    ));
    assert_eq!(
        sys(
            &mut ctx,
            prctl::prctl,
            [u64::from(prctl::PR_GET_TIMERSLACK), 0, 0, 0, 0, 0]
        ),
        Ok(1000)
    );
    assert_eq!(
        sys(&mut ctx, prctl::prctl, [9999, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // PR_SET_MM_MAP_SIZE writes 104.
    ok(sys(
        &mut ctx,
        prctl::prctl,
        [
            u64::from(prctl::PR_SET_MM),
            prctl::PR_SET_MM_MAP_SIZE,
            0x700,
            0,
            0,
            0,
        ],
    ));
    assert_eq!(read_i32(&space, 0x700), 104);
    // arch_prctl.
    ok(sys(
        &mut ctx,
        prctl::arch_prctl,
        [u64::from(prctl::ARCH_SET_FS), 0x7000_1000, 0, 0, 0, 0],
    ));
    assert_eq!(ctx.regs.fsbase, 0x7000_1000);
    ok(sys(
        &mut ctx,
        prctl::arch_prctl,
        [u64::from(prctl::ARCH_GET_FS), 0x800, 0, 0, 0, 0],
    ));
    assert_eq!(read_i32(&space, 0x800), 0x7000_1000);
    assert_eq!(
        sys(
            &mut ctx,
            prctl::arch_prctl,
            [u64::from(prctl::ARCH_SET_GS), u64::MAX, 0, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(&mut ctx, prctl::arch_prctl, [0x3001, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // personality.
    assert_eq!(
        sys(&mut ctx, prctl::personality, [0x0040_0000, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, prctl::personality, [0x0004_0000, 0, 0, 0, 0, 0]),
        Ok(0)
    );
    assert_eq!(
        sys(&mut ctx, prctl::personality, [0xffff_ffff, 0, 0, 0, 0, 0]),
        Ok(0x0004_0000)
    );
}

#[test]
fn the_kernels_table_has_my_arms() {
    let t = crate::sys::CallTable::build();
    for n in [
        nr::CLONE,
        nr::FORK,
        nr::EXECVE,
        nr::WAIT4,
        nr::MMAP,
        nr::BRK,
        nr::PRCTL,
    ] {
        assert!(t.armed().any(|a| a == n), "{n}");
    }
    let _ = TestSpace::new().id();
}

/// A second thread of `ctx`'s process, made by hand.
fn second_thread(ctx: &ThreadContext, id: i32) -> Arc<crate::task::Thread> {
    let t = crate::task::Thread::new(ThreadInit {
        id,
        process: Arc::downgrade(&ctx.process),
        start_ns: 0,
        creds: ctx.thread.creds.get(),
        fs: ctx.thread.fs.for_clone(true, true),
    });
    ctx.process.state.lock().threads.push(Arc::clone(&t));
    t
}

#[test]
fn a_thread_that_ends_during_a_stop_completes_it() {
    use crate::signals::{SIGSTOP, Stop, WaitReport};
    let world = World::new();
    let ctx = world.context();
    let other = second_thread(&ctx, 88_001);
    {
        let mut s = ctx.process.state.lock();
        s.signals.stop = Stop::Stopping { signo: SIGSTOP };
        other.stop_pending.store(true, Ordering::SeqCst);
        ctx.process.update_attention(&s);
    }
    // The other thread ends before it counted: the stop completes and is reported.
    exit::end_thread(&world.kernel, &ctx.process, &other);
    let s = ctx.process.state.lock();
    assert_eq!(s.signals.stop, Stop::Stopped { signo: SIGSTOP });
    assert_eq!(s.signals.report, Some(WaitReport::Stopped(SIGSTOP)));
}

#[test]
fn a_new_thread_joins_a_stop_and_a_child_takes_the_terminal_and_the_undo_record() {
    use crate::signals::{SIGSTOP, Stop};
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let mut ctx = world.context();
    let t = world
        .kernel
        .pseudo
        .devpts
        .allocate(world.kernel.host(), (0, 0))
        .unwrap_or_else(|e| panic!("{e}"));
    ctx.process.state.lock().pseudo.tty = Some(Arc::clone(&t));
    ctx.process.state.lock().ipc.undo = Some(crate::ipc::UndoRecord::new());
    // A fork: the terminal; the undo record only with CLONE_SYSVSEM.
    let pid = ok(sys(&mut ctx, clone::fork, [0; 6])) as i32;
    let child = world.kernel.table.lock().process(pid).cloned().unwrap();
    assert!(
        child
            .state
            .lock()
            .pseudo
            .tty
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &t))
    );
    assert!(child.state.lock().ipc.undo.is_none());
    let flags = clone::CLONE_SYSVSEM | u64::from(crate::signals::SIGCHLD);
    let pid = ok(sys(&mut ctx, clone::clone, [flags, 0, 0, 0, 0, 0])) as i32;
    let child = world.kernel.table.lock().process(pid).cloned().unwrap();
    let mine = ctx.process.state.lock().ipc.undo.as_ref().map(|u| u.id());
    assert_eq!(child.state.lock().ipc.undo.as_ref().map(|u| u.id()), mine);
    // CLONE_SIGHAND without a thread shares the actions.
    let flags = clone::CLONE_VM | clone::CLONE_SIGHAND | u64::from(crate::signals::SIGCHLD);
    let pid = ok(sys(
        &mut ctx,
        clone::clone,
        [flags, 0x7000_0000, 0, 0, 0, 0],
    )) as i32;
    let child = world.kernel.table.lock().process(pid).cloned().unwrap();
    assert!(Arc::ptr_eq(
        &child.signals.actions.get(),
        &ctx.process.signals.actions.get()
    ));
    // A thread made while the process stops gets "stop pending".
    ctx.process.state.lock().signals.stop = Stop::Stopping { signo: SIGSTOP };
    let flags = clone::CLONE_THREAD | clone::CLONE_SIGHAND | clone::CLONE_VM;
    let tid = ok(sys(
        &mut ctx,
        clone::clone,
        [flags, 0x7000_0000, 0, 0, 0, 0],
    )) as i32;
    let thread = world.kernel.table.lock().thread(tid).cloned().unwrap();
    assert!(thread.stop_pending.load(Ordering::SeqCst));
}

#[test]
fn the_end_of_a_process_lets_its_undo_record_go_and_hangs_up_its_session() {
    use crate::signals::SIGHUP;
    let world = World::new();
    let ctx = world.context();
    let (leader, leader_thread) = child_of(&world, &ctx.process);
    {
        let mut s = leader.state.lock();
        s.sid = leader.id();
        s.pgid = leader.id();
    }
    // A member of the session in the foreground group.
    let (member, _) = child_of(&world, &leader);
    {
        let mut s = member.state.lock();
        s.sid = leader.id();
        s.pgid = member.id();
    }
    let t = world
        .kernel
        .pseudo
        .devpts
        .allocate(world.kernel.host(), (0, 0))
        .unwrap_or_else(|e| panic!("{e}"));
    t.set_session(leader.id());
    t.set_foreground(member.id());
    leader.state.lock().pseudo.tty = Some(Arc::clone(&t));
    member.state.lock().pseudo.tty = Some(Arc::clone(&t));
    let undo = crate::ipc::UndoRecord::new();
    leader.state.lock().ipc.undo = Some(Arc::clone(&undo));
    exit::end_thread(&world.kernel, &leader, &leader_thread);
    assert!(leader.state.lock().ipc.undo.is_none());
    assert_eq!(Arc::strong_count(&undo), 1);
    // The session leader's end: SIGHUP to the foreground group, the terminal leaves the session.
    assert!(member.signals.pending.has(SIGHUP));
    assert_eq!(t.session(), 0);
    assert!(member.state.lock().pseudo.tty.is_none());
}

#[test]
fn an_orphaned_group_with_a_stopped_member_gets_sighup_and_sigcont() {
    use crate::signals::{SIGHUP, SIGSTOP, Stop};
    let world = World::new();
    let ctx = world.context();
    world
        .kernel
        .signals
        .any_stopped
        .store(true, Ordering::Relaxed);
    let (parent, parent_thread) = child_of(&world, &ctx.process);
    let (child, _) = child_of(&world, &parent);
    let sid = ctx.process.state.lock().sid;
    {
        let mut s = parent.state.lock();
        s.sid = sid;
        s.pgid = parent.id();
    }
    {
        let mut s = child.state.lock();
        s.sid = sid;
        s.pgid = child.id();
        s.signals.stop = Stop::Stopped { signo: SIGSTOP };
    }
    let continues = child.signals.continue_seq.load(Ordering::SeqCst);
    // The parent was the group's only tie to the session: its end orphans the child's group.
    exit::end_thread(&world.kernel, &parent, &parent_thread);
    assert!(child.signals.pending.has(SIGHUP));
    assert_eq!(
        child.signals.continue_seq.load(Ordering::SeqCst),
        continues + 1
    );
    assert!(!child.state.lock().signals.stopped());
}

#[test]
fn the_end_of_a_namespaces_init_kills_its_members() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let mut ctx = world.context();
    let flags = clone::CLONE_NEWPID | u64::from(crate::signals::SIGCHLD);
    let init_local = ok(sys(&mut ctx, clone::clone, [flags, 0, 0, 0, 0, 0])) as i32;
    let init = world
        .kernel
        .table
        .lock()
        .process(init_local)
        .cloned()
        .unwrap();
    assert_eq!(init.pidns().local_id(init.id()), Some(1));
    // A member of the new namespace, made by the init.
    let init_thread = init.threads()[0].clone();
    let mut in_ns = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&init_thread),
        Arc::clone(&init),
        Arc::clone(&ctx.space),
    );
    let member_id = ok(sys(&mut in_ns, clone::fork, [0; 6]));
    assert_eq!(member_id, 2);
    let member = init.state.lock().children[0].clone();
    exit::end_thread(&world.kernel, &init, &init_thread);
    assert!(member.state.lock().exiting.is_some());
    assert!(init.pidns().init_ended());
}

#[test]
fn a_zombie_is_no_child_to_a_wait_without_wexited() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, thread) = child_of(&world, &ctx.process);
    child.state.lock().exiting = Some(ExitStatus::Exited(0));
    exit::end_thread(&world.kernel, &child, &thread);
    // P_ALL with `WSTOPPED` alone: the zombie will neither stop nor continue.
    let stopped = u64::from(wait::WSTOPPED);
    assert_eq!(
        sys(&mut ctx, wait::waitid, [0, 0, 0, stopped, 0, 0]),
        Err(Errno::ECHILD)
    );
    let exited = u64::from(wait::WEXITED);
    assert_eq!(sys(&mut ctx, wait::waitid, [0, 0, 0, exited, 0, 0]), Ok(0));
}

#[test]
fn the_end_of_a_traced_child_is_told_to_its_tracing_parent_once() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let (child, thread) = child_of(&world, &ctx.process);
    // The parent traces its child, as `PTRACE_TRACEME` leaves it.
    let trace =
        crate::ptrace::Trace::new(&ctx.thread, &ctx.process, false, 0, ctx.creds().to_arc());
    *thread.ptrace.trace.lock() = Some(trace);
    ctx.process.ptrace.tracees.lock().push(Arc::clone(&thread));
    child.state.lock().exiting = Some(ExitStatus::Exited(5));
    exit::end_thread(&world.kernel, &child, &thread);
    let got = ok(sys(&mut ctx, wait::wait4, [ANY, 0x5000, 0, 0, 0, 0])) as i32;
    assert_eq!(got, child.id());
    assert_eq!(read_i32(&space, 0x5000), 5 << 8);
    assert!(child.state.lock().reaped);
    drop(child);
    // One end, one report: nothing is left to wait for.
    assert_eq!(
        sys(
            &mut ctx,
            wait::wait4,
            [ANY, 0, u64::from(wait::WNOHANG), 0, 0, 0]
        ),
        Err(Errno::ECHILD)
    );
    assert_eq!(
        sys(&mut ctx, wait::wait4, [ANY, 0, 0, 0, 0, 0]),
        Err(Errno::ECHILD)
    );
    assert!(ctx.process.ptrace.tracees.lock().is_empty());
}
