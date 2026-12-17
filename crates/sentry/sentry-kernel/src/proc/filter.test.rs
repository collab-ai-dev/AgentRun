use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::platform::SpaceCore;
use crate::proc::bpf::insn::{jeq, load, ret, ret_a};
use crate::proc::prctl::{PR_GET_SECCOMP, PR_SET_SECCOMP, prctl};
use crate::serve::serve;
use crate::spawn::SpawnRequest;
use crate::task::ThreadInit;
use crate::testhost::{TestSpace, World};

/// Where a test puts its `sock_fprog` and its instructions.
const FPROG: u64 = 0x10_000;
const INSNS: u64 = 0x20_000;

fn sys(ctx: &mut ThreadContext, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    seccomp(ctx)
}

fn ok<T>(r: SysResult<T>) -> T {
    r.unwrap_or_else(|e| panic!("{e}"))
}

/// Writes a program and its `sock_fprog` into the space.
fn put(space: &TestSpace, prog: &[Insn]) {
    let mut bytes = Vec::new();
    for i in prog {
        bytes.extend_from_slice(&i.to_bytes());
    }
    space.poke(INSNS, &bytes);
    let mut fprog = [0u8; 16];
    fprog[..2].copy_from_slice(&(prog.len() as u16).to_le_bytes());
    fprog[8..].copy_from_slice(&INSNS.to_le_bytes());
    space.poke(FPROG, &fprog);
}

/// Installs `prog` with `flags` on the context's thread.
fn install(world: &World, ctx: &mut ThreadContext, prog: &[Insn], flags: u32) -> SysResult<u64> {
    put(&world.space_of(ctx), prog);
    sys(
        ctx,
        [
            u64::from(SECCOMP_SET_MODE_FILTER),
            u64::from(flags),
            FPROG,
            0,
            0,
            0,
        ],
    )
}

/// A program that answers `answer` for call `nr` and allows every other.
fn deny(nr: u32, answer: u32) -> Vec<Insn> {
    vec![load(0), jeq(nr, 0, 1), ret(answer), ret(RET_ALLOW)]
}

/// A context of a process of uid 1000 with no capability.
fn plain_context(world: &World) -> ThreadContext {
    let made = ok(world.made_with(&SpawnRequest {
        argv: vec![b"/bin/true".to_vec()],
        uid: 1000,
        gid: 1000,
        ..SpawnRequest::default()
    }));
    let ctx = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&made.thread),
        Arc::clone(&made.process),
        Arc::clone(&made.space),
    );
    made.thread.set_host_tid(4343);
    ctx
}

/// A second thread of the context's process, made by hand, with an ID in its PID namespace.
fn second_thread(ctx: &ThreadContext, id: i32) -> Arc<Thread> {
    let t = Thread::new(ThreadInit {
        id,
        process: Arc::downgrade(&ctx.process),
        start_ns: 0,
        creds: ctx.thread.creds.get(),
        fs: ctx.thread.fs.for_clone(true, true),
    });
    ok(ctx.process.pidns().attach(id));
    ctx.process.state.lock().threads.push(Arc::clone(&t));
    t
}

fn mode(t: &Thread) -> u32 {
    t.work() & WORK_SECCOMP_MASK
}

fn set_nnp(ctx: &mut ThreadContext) {
    ctx.regs.set_args([38, 1, 0, 0, 0, 0]);
    ok(prctl(ctx));
}

#[test]
fn action_avail_and_notif_sizes() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    for a in ACTIONS {
        space.poke(0x3000, &a.to_ne_bytes());
        assert_eq!(sys(&mut ctx, [2, 0, 0x3000, 0, 0, 0]), Ok(0), "{a:#x}");
    }
    for a in [RET_ERRNO | 1, 0x0001_0000, 0x7ffd_0000] {
        space.poke(0x3000, &a.to_ne_bytes());
        assert_eq!(
            sys(&mut ctx, [2, 0, 0x3000, 0, 0, 0]),
            Err(Errno::EOPNOTSUPP)
        );
    }
    assert_eq!(sys(&mut ctx, [2, 1, 0x3000, 0, 0, 0]), Err(Errno::EINVAL));
    space.fault_at(0x5000);
    assert_eq!(sys(&mut ctx, [2, 0, 0x5000, 0, 0, 0]), Err(Errno::EFAULT));
    assert_eq!(sys(&mut ctx, [3, 0, 0x4000, 0, 0, 0]), Ok(0));
    let mut b = [0u8; 6];
    ok(space.read(0x4000, &mut b));
    assert_eq!(b, [80, 0, 24, 0, 64, 0]);
    assert_eq!(sys(&mut ctx, [3, 1, 0x4000, 0, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(sys(&mut ctx, [3, 0, 0x5000, 0, 0, 0]), Err(Errno::EFAULT));
    // Other operations.
    assert_eq!(sys(&mut ctx, [4, 0, 0, 0, 0, 0]), Err(Errno::EINVAL));
}

#[test]
fn the_operation_and_the_flags_are_their_low_halves() {
    let world = World::new();
    let mut ctx = world.context();
    set_nnp(&mut ctx);
    put(&world.space_of(&ctx), &[ret(RET_ALLOW)]);
    let op = (1u64 << 32) | u64::from(SECCOMP_SET_MODE_FILTER);
    assert_eq!(sys(&mut ctx, [op, 1 << 32, FPROG, 0, 0, 0]), Ok(0));
    assert_eq!(mode(&ctx.thread), SECCOMP_FILTER);
}

#[test]
fn the_flags_in_order() {
    let world = World::new();
    // A plain caller with no `no_new_privs` sees the flag checks first.
    let mut ctx = plain_context(&world);
    let filter = u64::from(SECCOMP_SET_MODE_FILTER);
    for flags in [
        64,
        FLAG_WAIT_KILLABLE_RECV,
        FLAG_NEW_LISTENER,
        FLAG_TSYNC | FLAG_NEW_LISTENER,
        FLAG_NEW_LISTENER | FLAG_WAIT_KILLABLE_RECV,
    ] {
        assert_eq!(
            sys(&mut ctx, [filter, u64::from(flags), 0, 0, 0, 0]),
            Err(Errno::EINVAL),
            "{flags:#x}"
        );
    }
    // Then the header's read, its length, then the right.
    let space = world.space_of(&ctx);
    space.fault_at(0);
    assert_eq!(sys(&mut ctx, [filter, 0, 0, 0, 0, 0]), Err(Errno::EFAULT));
    put(&space, &[ret(RET_ALLOW)]);
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EACCES)
    );
    space.poke(FPROG, &0u16.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    space.poke(FPROG, &4097u16.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // With `no_new_privs`: a null program address, a fault of the instructions, a bad program.
    set_nnp(&mut ctx);
    space.poke(FPROG, &1u16.to_le_bytes());
    space.poke(FPROG + 8, &0u64.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    space.poke(FPROG + 8, &0x5_0000u64.to_le_bytes());
    space.fault_at(0x5_0000);
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
    put(&space, &[Insn::new(0x64, 0, 0, 32), ret(RET_ALLOW)]);
    assert_eq!(
        sys(&mut ctx, [filter, 0, FPROG, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(mode(&ctx.thread), 0);
    // And a good one.
    put(&space, &[ret(RET_ALLOW)]);
    assert_eq!(
        sys(
            &mut ctx,
            [
                filter,
                u64::from(FLAG_LOG | FLAG_SPEC_ALLOW),
                FPROG,
                0,
                0,
                0
            ]
        ),
        Ok(0)
    );
    assert_eq!(mode(&ctx.thread), SECCOMP_FILTER);
    assert!(
        ctx.thread
            .proc
            .filter
            .lock()
            .as_ref()
            .is_some_and(|f| f.log())
    );
}

#[test]
fn root_needs_no_no_new_privs() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(install(&world, &mut ctx, &[ret(RET_ALLOW)], 0), Ok(0));
}

#[test]
fn a_chain_counts_and_caches() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::OPENAT, RET_ERRNO | 13),
        0,
    ));
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_ERRNO | 1),
        0,
    ));
    let chain = ctx.thread.proc.filter.lock().clone();
    let chain = chain.unwrap_or_else(|| panic!("no chain"));
    assert_eq!(chain.count(), 2);
    assert!(chain.always_allows(nr::READ));
    assert!(!chain.always_allows(nr::OPENAT));
    assert!(!chain.always_allows(nr::GETPID));
    assert!(!chain.always_allows(600));
    // `getpid` is answered by value: the answered flag goes; the file calls and `write` stay.
    assert_eq!(ctx.thread.filter_allows(), (false, true, true));
}

#[test]
fn the_cache_equals_the_uncached_answer() {
    // A profile that reads arguments for some numbers.
    let prog = vec![
        load(4),
        jeq(bpf::ARCH_X86_64, 1, 0),
        ret(RET_KILL_PROCESS),
        load(0),
        jeq(nr::MMAP, 0, 3),
        load(32),
        jeq(7, 0, 1),
        ret(RET_ERRNO | 1),
        load(0),
        jeq(nr::PTRACE, 0, 1),
        ret(RET_ERRNO | 1),
        jeq(nr::KILL, 0, 1),
        ret(RET_TRAP),
        ret(RET_ALLOW),
    ];
    let mut bytes = Vec::new();
    for i in &prog {
        bytes.extend_from_slice(&i.to_bytes());
    }
    let f = ok(Filter::link(ok(prepare(&bytes)), None, false));
    let sets = [[0u64; 6], [1, 2, 7, 4, 5, 6], [u64::MAX; 6]];
    for n in 0..520u32 {
        for args in &sets {
            let got = f.run(&bpf::data(n, 0x401000, args));
            if f.always_allows(n) {
                assert_eq!(got, RET_ALLOW, "{n}");
            }
        }
    }
    assert!(!f.always_allows(nr::MMAP));
    assert!(!f.always_allows(nr::PTRACE));
    assert!(f.always_allows(nr::READ));
}

#[test]
fn the_most_severe_action_wins() {
    let p = |a: u32| {
        let bytes = ret(a).to_bytes();
        ok(prepare(&bytes))
    };
    let one = Arc::new(ok(Filter::link(p(RET_ERRNO | 5), None, false)));
    let two = Arc::new(ok(Filter::link(
        p(RET_TRAP | 2),
        Some(Arc::clone(&one)),
        false,
    )));
    let three = Arc::new(ok(Filter::link(
        p(RET_ALLOW),
        Some(Arc::clone(&two)),
        false,
    )));
    let d = bpf::data(0, 0, &[0; 6]);
    assert_eq!(three.run(&d), RET_TRAP | 2);
    // The first of equals: the newest.
    let four = ok(Filter::link(
        p(RET_TRAP | 9),
        Some(Arc::clone(&three)),
        false,
    ));
    assert_eq!(four.run(&d), RET_TRAP | 9);
    // `KILL_PROCESS` passes every other.
    let five = ok(Filter::link(
        p(RET_KILL_PROCESS | 3),
        Some(Arc::clone(&three)),
        false,
    ));
    assert_eq!(five.run(&d), RET_KILL_PROCESS | 3);
    assert!(three.descends_from(&one));
    assert!(!one.descends_from(&three));
}

#[test]
fn a_chain_is_bounded_at_32768_instructions() {
    let world = World::new();
    let mut ctx = world.context();
    let big = vec![ret(RET_ALLOW); 4096];
    // Seven filters of 4,096 hold 28,700; an eighth would pass 32,768.
    for _ in 0..7 {
        assert_eq!(install(&world, &mut ctx, &big, 0), Ok(0));
    }
    assert_eq!(install(&world, &mut ctx, &big, 0), Err(Errno::ENOMEM));
    assert_eq!(
        install(&world, &mut ctx, &vec![ret(RET_ALLOW); 4068], 0),
        Ok(0)
    );
    let count = ctx.thread.proc.filter.lock().as_ref().map(|f| f.count());
    assert_eq!(count, Some(8));
}

#[test]
fn strict_mode() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(sys(&mut ctx, [0, 1, 0, 0, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(sys(&mut ctx, [0, 0, 8, 0, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(sys(&mut ctx, [0, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(mode(&ctx.thread), SECCOMP_STRICT);
    assert_eq!(ctx.thread.filter_allows(), (false, false, false));
    // No filter in strict mode.
    assert_eq!(
        install(&world, &mut ctx, &[ret(RET_ALLOW)], 0),
        Err(Errno::EINVAL)
    );
    // `read`, `write`, `exit` and `rt_sigreturn` run; anything else ends the process.
    ctx.regs.set_args([0, 0, 0, 0, 0, 0]);
    serve(&mut ctx, u64::from(nr::WRITE));
    assert!(ctx.process.state.lock().exiting.is_none());
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(
        ctx.process.state.lock().exiting,
        Some(ExitStatus::Signaled {
            signo: SIGKILL,
            core: false
        })
    );
    assert!(ctx.result.ends);
}

#[test]
fn no_strict_mode_over_a_filter() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(&world, &mut ctx, &[ret(RET_ALLOW)], 0));
    assert_eq!(sys(&mut ctx, [0, 0, 0, 0, 0, 0]), Err(Errno::EINVAL));
    assert_eq!(mode(&ctx.thread), SECCOMP_FILTER);
}

#[test]
fn prctl_sets_both_modes() {
    let world = World::new();
    let mut ctx = world.context();
    let get = |ctx: &mut ThreadContext| {
        ctx.regs
            .set_args([u64::from(PR_GET_SECCOMP), 0, 0, 0, 0, 0]);
        prctl(ctx)
    };
    assert_eq!(get(&mut ctx), Ok(0));
    ctx.regs
        .set_args([u64::from(PR_SET_SECCOMP), 3, 0, 0, 0, 0]);
    assert_eq!(prctl(&mut ctx), Err(Errno::EINVAL));
    put(&world.space_of(&ctx), &[ret(RET_ALLOW)]);
    ctx.regs
        .set_args([u64::from(PR_SET_SECCOMP), 2, FPROG, 0, 0, 0]);
    assert_eq!(prctl(&mut ctx), Ok(0));
    assert_eq!(get(&mut ctx), Ok(2));
    let other = world.context();
    let mut other = other;
    other
        .regs
        .set_args([u64::from(PR_SET_SECCOMP), 1, 0, 0, 0, 0]);
    assert_eq!(prctl(&mut other), Ok(0));
    assert_eq!(mode(&other.thread), SECCOMP_STRICT);
}

#[test]
fn errno_allow_and_log() {
    let world = World::new();
    let mut ctx = world.context();
    let pid = ctx.process.id() as u64;
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_ERRNO | 13),
        0,
    ));
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(ctx.regs.rax, Errno::EACCES.to_rax());
    serve(&mut ctx, u64::from(nr::GETTID));
    assert_eq!(ctx.regs.rax, pid);
    // The errno is at most 4,095; 0 answers 0.
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPPID, RET_ERRNO | 0xffff),
        0,
    ));
    serve(&mut ctx, u64::from(nr::GETPPID));
    assert_eq!(ctx.regs.rax, (-4095i64) as u64);
    ok(install(&world, &mut ctx, &deny(nr::GETUID, RET_ERRNO), 0));
    serve(&mut ctx, u64::from(nr::GETUID));
    assert_eq!(ctx.regs.rax, 0);
    // `LOG` runs the call.
    ok(install(&world, &mut ctx, &deny(nr::GETTID, RET_LOG), 0));
    serve(&mut ctx, u64::from(nr::GETTID));
    assert_eq!(ctx.regs.rax, pid);
}

#[test]
fn a_filter_reads_the_arguments_and_the_instruction_pointer() {
    let world = World::new();
    let mut ctx = world.context();
    // Refuse `getpid` when argument 2's high word is 9, or from an address of 0x5000.
    let prog = vec![
        load(0),
        jeq(nr::GETPID, 0, 5),
        load(36),
        jeq(9, 2, 0),
        load(8),
        jeq(0x5000, 0, 1),
        ret(RET_ERRNO | 1),
        ret(RET_ALLOW),
    ];
    ok(install(&world, &mut ctx, &prog, 0));
    let pid = ctx.process.id() as u64;
    ctx.regs.rip = 0x1000;
    ctx.regs.set_args([0, 0, 9 << 32, 0, 0, 0]);
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(ctx.regs.rax, Errno::EPERM.to_rax());
    ctx.regs.set_args([0, 0, 9, 0, 0, 0]);
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(ctx.regs.rax, pid);
    ctx.regs.rip = 0x5000;
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(ctx.regs.rax, Errno::EPERM.to_rax());
}

#[test]
fn trap_forces_sigsys() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_TRAP | 42),
        0,
    ));
    ctx.regs.rip = 0x40_1234;
    serve(&mut ctx, u64::from(nr::GETPID));
    // `rax` keeps the call number.
    assert_eq!(ctx.regs.rax, u64::from(nr::GETPID));
    // The forced signal waits in the context's slot, else in the thread's queue.
    let info = ctx
        .signals
        .forced
        .take()
        .or_else(|| ctx.thread.signals.pending.take(0));
    let info = info.unwrap_or_else(|| panic!("no SIGSYS"));
    assert_eq!(info.signo, SIGSYS);
    assert_eq!(info.code, SYS_SECCOMP);
    assert_eq!(info.errno, 42);
    assert_eq!(info.addr, 0x40_1234);
    assert_eq!(
        info.value,
        u64::from(nr::GETPID) | (u64::from(AUDIT_ARCH_X86_64) << 32)
    );
    let b = info.to_bytes();
    assert_eq!(&b[16..24], &0x40_1234u64.to_ne_bytes());
    assert_eq!(&b[24..28], &(nr::GETPID as i32).to_ne_bytes());
    assert_eq!(&b[28..32], &AUDIT_ARCH_X86_64.to_ne_bytes());
}

#[test]
fn trace_and_user_notif_with_no_listener_answer_enosys() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_TRACE | 1),
        0,
    ));
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETTID, RET_USER_NOTIF),
        0,
    ));
    serve(&mut ctx, u64::from(nr::GETPID));
    assert_eq!(ctx.regs.rax, Errno::ENOSYS.to_rax());
    serve(&mut ctx, u64::from(nr::GETTID));
    assert_eq!(ctx.regs.rax, Errno::ENOSYS.to_rax());
}

#[test]
fn kill_process_ends_the_process_by_sigsys_with_a_core() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_KILL_PROCESS),
        0,
    ));
    serve(&mut ctx, u64::from(nr::GETPID));
    assert!(ctx.result.ends);
    assert_eq!(
        ctx.process.state.lock().exiting,
        Some(ExitStatus::Signaled {
            signo: SIGSYS,
            core: true
        })
    );
}

#[test]
fn kill_thread_ends_the_thread_or_the_last_thread_s_process() {
    let world = World::new();
    let mut ctx = world.context();
    let other = second_thread(&ctx, 9101);
    // An unknown action counts as a kill of the process; KILL_THREAD is 0.
    ok(install(
        &world,
        &mut ctx,
        &deny(nr::GETPID, RET_KILL_THREAD),
        0,
    ));
    serve(&mut ctx, u64::from(nr::GETPID));
    assert!(ctx.result.ends);
    assert!(ctx.thread.proc.exit_begun.load(Ordering::SeqCst));
    assert!(ctx.process.state.lock().exiting.is_none());
    drop(other);
    // The last live thread: the process exits by `SIGSYS`.
    let mut solo = world.context();
    ok(install(
        &world,
        &mut solo,
        &deny(nr::GETPID, RET_KILL_THREAD),
        0,
    ));
    serve(&mut solo, u64::from(nr::GETPID));
    assert_eq!(
        solo.process.state.lock().exiting,
        Some(ExitStatus::Signaled {
            signo: SIGSYS,
            core: true
        })
    );
    // An action no kernel names ends the process too.
    let mut odd = world.context();
    ok(install(&world, &mut odd, &deny(nr::GETPID, 0x0001_0000), 0));
    serve(&mut odd, u64::from(nr::GETPID));
    assert!(odd.process.state.lock().exiting.is_some());
}

#[test]
fn tsync_gives_every_thread_the_chain() {
    let world = World::new();
    let mut ctx = world.context();
    let other = second_thread(&ctx, 9201);
    set_nnp(&mut ctx);
    assert!(!other.creds.get().no_new_privs);
    assert_eq!(
        install(
            &world,
            &mut ctx,
            &deny(nr::GETPID, RET_ERRNO | 1),
            FLAG_TSYNC
        ),
        Ok(0)
    );
    assert_eq!(mode(&other), SECCOMP_FILTER);
    assert!(other.creds.get().no_new_privs);
    let mine = ctx.thread.proc.filter.lock().clone();
    let theirs = other.proc.filter.lock().clone();
    assert!(matches!((&mine, &theirs), (Some(a), Some(b)) if Arc::ptr_eq(a, b)));
    assert_eq!(other.filter_allows(), ctx.thread.filter_allows());
    // A new filter on the shared chain syncs again.
    assert_eq!(
        install(&world, &mut ctx, &[ret(RET_ALLOW)], FLAG_TSYNC),
        Ok(0)
    );
    assert_eq!(
        other.proc.filter.lock().as_ref().map(|f| f.count()),
        Some(2)
    );
}

#[test]
fn tsync_answers_the_thread_that_cannot_take_it() {
    let world = World::new();
    let mut ctx = world.context();
    let other = second_thread(&ctx, 9301);
    // The other thread holds a filter of its own: no chain of the caller descends from it.
    let theirs = ok(compile_filter(&ret(RET_ALLOW).to_bytes(), false));
    install_filter(&other, theirs);
    let local = ctx.process.pidns().local_id(9301).unwrap_or(-1) as u64;
    assert_eq!(
        install(&world, &mut ctx, &[ret(RET_ALLOW)], FLAG_TSYNC),
        Ok(local)
    );
    // Nothing changed for the caller.
    assert_eq!(mode(&ctx.thread), 0);
    assert_eq!(
        install(
            &world,
            &mut ctx,
            &[ret(RET_ALLOW)],
            FLAG_TSYNC | FLAG_TSYNC_ESRCH
        ),
        Err(Errno::ESRCH)
    );
    // A thread in strict mode cannot take it either.
    let mut strict = world.context();
    let s2 = second_thread(&strict, 9302);
    s2.set_work(SECCOMP_STRICT, false, false, false);
    let local = strict.process.pidns().local_id(9302).unwrap_or(-1) as u64;
    assert_eq!(
        install(&world, &mut strict, &[ret(RET_ALLOW)], FLAG_TSYNC),
        Ok(local)
    );
    // A thread that began its end is passed over.
    s2.proc.exit_begun.store(true, Ordering::SeqCst);
    assert_eq!(
        install(&world, &mut strict, &[ret(RET_ALLOW)], FLAG_TSYNC),
        Ok(0)
    );
    assert_eq!(mode(&s2), SECCOMP_STRICT);
}

#[test]
fn a_tsync_kicks_a_thread_in_its_application() {
    let world = World::new();
    let mut ctx = world.context();
    let other = second_thread(&ctx, 9401);
    other.set_host_tid(777);
    drop(other.set_space(Some(Arc::clone(&ctx.space))));
    other.progress.store(1, Ordering::SeqCst);
    let space = world.space_of(&ctx);
    let before = space.kicked.load(Ordering::SeqCst);
    ok(install(&world, &mut ctx, &[ret(RET_ALLOW)], FLAG_TSYNC));
    assert_eq!(space.kicked.load(Ordering::SeqCst), before + 1);
}

#[test]
fn a_clone_s_thread_takes_the_filter_again_as_it_joins() {
    let world = World::new();
    let ctx = world.context();
    let late = second_thread(&ctx, 9501);
    let f = ok(compile_filter(&ret(RET_ALLOW).to_bytes(), false));
    install_filter(&ctx.thread, f);
    {
        let mut new = (*ctx.thread.creds.get()).clone();
        new.no_new_privs = true;
        drop(ctx.thread.creds.commit(Arc::new(new)));
    }
    join(&ctx.thread, &late);
    assert_eq!(mode(&late), SECCOMP_FILTER);
    assert!(late.creds.get().no_new_privs);
    assert_eq!(late.creds.id(), ctx.thread.creds.id());
}

#[test]
fn status_shows_the_mode_and_the_count() {
    let world = World::new();
    let mut ctx = world.context();
    ok(install(&world, &mut ctx, &[ret(RET_ALLOW)], 0));
    ok(install(&world, &mut ctx, &[ret_a()], 0));
    let text = ok(crate::pseudo::proc::status(
        &ctx,
        &ctx.process,
        Some(&ctx.thread),
    ));
    let text = String::from_utf8_lossy(&text);
    assert!(text.contains("Seccomp:\t2\n"), "{text}");
    assert!(text.contains("Seccomp_filters:\t2\n"), "{text}");
}

/// A call served on `ctx`; answers `rax` as a signed value.
fn call(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> i64 {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    serve(ctx, u64::from(nr));
    ctx.regs.rax as i64
}

fn ptrace_call(ctx: &mut ThreadContext, request: u64, pid: i32, addr: u64, data: u64) -> i64 {
    call(ctx, nr::PTRACE, &[request, pid as u32 as u64, addr, data])
}

/// Waits until the tracer's wait reports a stop; answers its status.
fn stopped(tracer: &ThreadContext) -> i32 {
    let start = std::time::Instant::now();
    loop {
        if let Some(r) = crate::ptrace::wait_tracees(tracer, None, 0) {
            return r.status;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "no stop"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn trace_stops_at_the_seccomp_event_then_runs_the_filters_again() {
    use crate::ptrace::{
        PTRACE_CONT, PTRACE_GET_SYSCALL_INFO, PTRACE_GETEVENTMSG, PTRACE_POKEUSR, PTRACE_SEIZE,
    };
    use crate::signals::SIGTRAP;
    const BUF: u64 = 0x30_0000;
    let world = World::new();
    let mut tracer = world.context();
    let mut tracee = world.context();
    let tid = tracee.thread.id();
    let pid = tracee.process.id() as i64;
    ok(install(
        &world,
        &mut tracee,
        &deny(nr::GETPID, RET_TRACE | 0x77),
        0,
    ));
    assert_eq!(
        ptrace_call(
            &mut tracer,
            PTRACE_SEIZE,
            tid,
            0,
            u64::from(PTRACE_O_TRACESECCOMP)
        ),
        0
    );
    let run = std::thread::spawn(move || {
        let mut t = tracee;
        let first = call(&mut t, nr::GETPID, &[]);
        let second = call(&mut t, nr::GETPID, &[]);
        (first, second, t)
    });
    let event = SIGTRAP as i32 | (PTRACE_EVENT_SECCOMP as i32) << 8;
    // The first stop: the tracer reads the event and lets the call go on; the filters run again
    // and the second `TRACE` runs the call.
    assert_eq!(stopped(&tracer), 0x7f | event << 8);
    assert_eq!(ptrace_call(&mut tracer, PTRACE_GETEVENTMSG, tid, 0, BUF), 0);
    let mut msg = [0u8; 8];
    ok(world.space_of(&tracer).read(BUF, &mut msg));
    assert_eq!(u64::from_ne_bytes(msg), 0x77);
    assert_eq!(
        ptrace_call(&mut tracer, PTRACE_GET_SYSCALL_INFO, tid, 88, BUF + 0x100),
        84
    );
    let mut info = [0u8; 84];
    ok(world.space_of(&tracer).read(BUF + 0x100, &mut info));
    assert_eq!(info[0], 3);
    assert_eq!(&info[24..32], &u64::from(nr::GETPID).to_ne_bytes());
    assert_eq!(&info[80..84], &0x77u32.to_ne_bytes());
    assert_eq!(ptrace_call(&mut tracer, PTRACE_CONT, tid, 0, 0), 0);
    // The second stop: the tracer takes the call away and leaves its answer.
    assert_eq!(stopped(&tracer), 0x7f | event << 8);
    assert_eq!(
        ptrace_call(&mut tracer, PTRACE_POKEUSR, tid, 15 * 8, u64::MAX),
        0
    );
    assert_eq!(
        ptrace_call(&mut tracer, PTRACE_POKEUSR, tid, 10 * 8, 555),
        0
    );
    assert_eq!(ptrace_call(&mut tracer, PTRACE_CONT, tid, 0, 0), 0);
    let joined = run.join();
    let (first, second, _t) = joined.unwrap_or_else(|_| panic!("the tracee panicked"));
    assert_eq!(first, pid);
    assert_eq!(second, 555);
    assert!(crate::ptrace::wait_tracees(&tracer, None, 0).is_none());
}

#[test]
fn strace_s_program() {
    // As `strace --seccomp-bpf -e trace=open,openat,execve` builds it: the architecture, the x32
    // bit, each traced number, then ALLOW and TRACE.
    let traced = [nr::OPEN, nr::EXECVE, nr::OPENAT];
    let mut prog = vec![
        load(4),
        jeq(bpf::ARCH_X86_64, 0, 6),
        load(0),
        Insn::new(0x35, 4, 0, 0x4000_0000),
    ];
    for (i, n) in traced.iter().enumerate() {
        prog.push(jeq(*n, (traced.len() - i) as u8, 0));
    }
    prog.push(ret(RET_ALLOW));
    prog.push(ret(RET_TRACE));
    let mut bytes = Vec::new();
    for i in &prog {
        bytes.extend_from_slice(&i.to_bytes());
    }
    let f = ok(Filter::link(ok(prepare(&bytes)), None, false));
    for n in 0..520u32 {
        let got = f.run(&bpf::data(n, 0, &[0; 6]));
        let want = if traced.contains(&n) {
            RET_TRACE
        } else {
            RET_ALLOW
        };
        assert_eq!(got, want, "{n}");
        assert_eq!(f.always_allows(n), n < 512 && want == RET_ALLOW, "{n}");
    }
    assert_eq!(f.run(&bpf::data(0x4000_0001, 0, &[0; 6])), RET_TRACE);
    assert_eq!(f.allows(), (true, true, true));
}

#[test]
fn a_call_the_filter_decides_is_counted() {
    use crate::account::SWITCH_CALLS;
    let world = World::new();
    let mut ctx = world.context();
    world.kernel.stats.calls.set_switches(SWITCH_CALLS);
    ctx.switches = world.kernel.stats.calls.switches();
    assert_eq!(sys(&mut ctx, [0, 0, 0, 0, 0, 0]), Ok(0));
    // Strict mode ends the process at `getpid`, before any dispatch; the call still counts.
    serve(&mut ctx, u64::from(nr::GETPID));
    assert!(ctx.result.ends);
    let counted = ctx.metrics.as_ref().map(|m| m.slot(nr::GETPID as usize));
    assert_eq!(counted, Some(1));
}
