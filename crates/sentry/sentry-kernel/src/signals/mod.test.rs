use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::serve::serve;
use crate::spawn::SpawnRequest;
use crate::sys::{CallTable, nr};
use crate::task::ExitStatus;
use crate::task::pending::bit;
use crate::testhost::{HostLog, TestHost, World};

const HANDLER: u64 = 0x40_2000;
const RESTORER: u64 = 0x40_3000;
const RSP: u64 = 0x7000_0000;
const RIP: u64 = 0x40_1000;
const BUF: u64 = 0x10_0000;

/// Serves call `nr` with `args`; answers `rax` as a signed value.
fn sys(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> i64 {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    serve(ctx, u64::from(nr));
    ctx.regs.rax as i64
}

fn err(e: Errno) -> i64 {
    -i64::from(e.0)
}

fn poke(world: &World, ctx: &ThreadContext, addr: u64, bytes: &[u8]) {
    world.space_of(ctx).poke(addr, bytes);
}

fn peek(ctx: &ThreadContext, addr: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    ctx.space.read(addr, &mut b).unwrap();
    b
}

fn word(b: &[u8], at: usize) -> u64 {
    u64::from_ne_bytes(b[at..at + 8].try_into().unwrap())
}

/// Installs a handler for `signo` with `flags` (and the restorer).
fn handle(world: &World, ctx: &mut ThreadContext, signo: u32, flags: u64, mask: u64) {
    let act = SigAction {
        handler: HANDLER,
        flags: flags | SA_RESTORER,
        restorer: RESTORER,
        mask,
    };
    poke(world, ctx, BUF, &act.to_bytes());
    assert_eq!(
        sys(ctx, nr::RT_SIGACTION, &[u64::from(signo), BUF, 0, 8]),
        0
    );
}

fn context_of(world: &World, req: &SpawnRequest) -> ThreadContext {
    let made = world.made_with(req).unwrap();
    made.thread.set_host_tid(4242);
    ThreadContext::new(
        Arc::clone(&world.kernel),
        made.thread,
        made.process,
        made.space,
    )
}

fn queue_thread(ctx: &ThreadContext, signo: u32) {
    let _ = ctx
        .thread
        .signals
        .pending
        .push(SigInfo::kernel(signo), u64::MAX, false);
}

fn queue_process(ctx: &ThreadContext, signo: u32) {
    let _ = ctx
        .process
        .signals
        .pending
        .push(SigInfo::kernel(signo), u64::MAX, false);
}

#[test]
fn default_actions() {
    assert_eq!(default_action(SIGCHLD), DefaultAction::Ignore);
    assert_eq!(default_action(SIGWINCH), DefaultAction::Ignore);
    assert_eq!(default_action(SIGCONT), DefaultAction::Continue);
    assert_eq!(default_action(SIGTSTP), DefaultAction::Stop);
    assert_eq!(default_action(SIGSEGV), DefaultAction::Core);
    assert_eq!(default_action(SIGSYS), DefaultAction::Core);
    assert_eq!(default_action(SIGTERM), DefaultAction::Terminate);
    assert_eq!(default_action(SIGKILL), DefaultAction::Terminate);
    assert_eq!(default_action(40), DefaultAction::Terminate);
}

#[test]
fn an_ignored_signal_changes_nothing_and_a_fatal_one_ends_the_process() {
    let world = World::new();
    let mut ctx = world.context();
    queue_thread(&ctx, SIGCHLD);
    deliver(&mut ctx);
    assert!(!ctx.result.ends);
    assert!(ctx.thread.signals.pending.is_empty());
    queue_process(&ctx, SIGTERM);
    deliver(&mut ctx);
    assert!(ctx.result.ends);
    let exiting = ctx.process.state.lock().exiting;
    assert_eq!(
        exiting,
        Some(ExitStatus::Signaled {
            signo: SIGTERM,
            core: false
        })
    );
}

#[test]
fn a_forced_fault_is_unblocked_and_a_blocked_one_ends_the_process_whatever_its_handler() {
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGSEGV, 0, 0);
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1) | bit(SIGSEGV), Ordering::SeqCst);
    queue_thread(&ctx, SIGUSR1);
    deliver(&mut ctx);
    assert!(!ctx.result.ends);
    force_fault(&mut ctx, SIGSEGV, 1, 14, 0x10, 4);
    assert_eq!(
        ctx.thread.signals.blocked.load(Ordering::SeqCst),
        bit(SIGUSR1)
    );
    deliver(&mut ctx);
    assert!(ctx.result.ends);
    assert!(ctx.thread.signals.pending.has(SIGUSR1));
    let exiting = ctx.process.state.lock().exiting;
    assert_eq!(
        exiting,
        Some(ExitStatus::Signaled {
            signo: SIGSEGV,
            core: true
        })
    );
}

#[test]
fn delivery_takes_the_threads_queue_first_then_the_lowest_unblocked_number() {
    let world = World::new();
    let mut ctx = world.context();
    for s in [SIGUSR1, SIGUSR2, 40] {
        handle(&world, &mut ctx, s, 0, 0);
    }
    ctx.regs.rsp = RSP;
    queue_process(&ctx, SIGUSR2);
    queue_process(&ctx, SIGUSR1);
    queue_thread(&ctx, 40);
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    let mut order = Vec::new();
    for _ in 0..3 {
        deliver(&mut ctx);
        if ctx.regs.rip == HANDLER {
            order.push(ctx.regs.rdi as u32);
            ctx.regs.rip = RIP;
        }
    }
    // The thread's 40 first, then the process's 12; 10 stays blocked.
    assert_eq!(order, [40, SIGUSR2]);
    assert!(ctx.process.signals.pending.has(SIGUSR1));
}

#[test]
fn the_frame_round_trip() {
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGUSR1, SA_SIGINFO, bit(SIGUSR2));
    ctx.regs.rsp = RSP;
    ctx.regs.rip = RIP;
    ctx.regs.rax = 77;
    ctx.regs.r12 = 0x1212;
    ctx.regs.rflags = 0x10546;
    let before = ctx.regs;
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGTERM), Ordering::SeqCst);
    let mut info = SigInfo::sent(SIGUSR1, SI_QUEUE, 7, 1000);
    info.value = 0xabcd;
    let _ = ctx.thread.signals.pending.push(info, u64::MAX, false);
    deliver(&mut ctx);
    let frame = ctx.regs.rsp;
    // The FPU image (512 + 4 bytes, 64-aligned) below the red zone, the frame below it.
    let fpstate = (RSP - 128 - 516) & !63;
    assert_eq!(frame, ((fpstate - 440) & !15) - 8);
    assert_eq!(ctx.regs.rip, HANDLER);
    assert_eq!(ctx.regs.rdi, u64::from(SIGUSR1));
    assert_eq!(ctx.regs.rsi, frame + 312);
    assert_eq!(ctx.regs.rdx, frame + 8);
    assert_eq!(ctx.regs.rax, 0);
    assert_eq!(ctx.regs.rflags & 0x10500, 0, "TF, DF and RF clear");
    assert_eq!(
        ctx.thread.signals.blocked.load(Ordering::SeqCst),
        bit(SIGTERM) | bit(SIGUSR2) | bit(SIGUSR1)
    );
    let b = peek(&ctx, frame, 440);
    assert_eq!(word(&b, 0), RESTORER);
    assert_eq!(word(&b, 8), 7);
    assert_eq!(word(&b, 48 + 4 * 8), 0x1212, "r12");
    assert_eq!(word(&b, 48 + 13 * 8), 77, "rax");
    assert_eq!(word(&b, 48 + 15 * 8), RSP, "rsp");
    assert_eq!(
        word(&b, 40 + 16 * 8 + 8),
        RIP,
        "rip at 40 + 16 x 8 of the context"
    );
    assert_eq!(word(&b, 192), 0x33 | 0x2b << 48);
    assert_eq!(word(&b, 216), bit(SIGTERM), "oldmask");
    assert_eq!(word(&b, 232), fpstate);
    assert_eq!(word(&b, 304), bit(SIGTERM), "uc_sigmask");
    assert_eq!(&b[312..316], &(SIGUSR1 as i32).to_ne_bytes());
    assert_eq!(&b[320..324], &SI_QUEUE.to_ne_bytes());
    assert_eq!(&b[328..332], &7i32.to_ne_bytes());
    assert_eq!(word(&b, 336), 0xabcd);
    // The software area of the image and the magic after it.
    let image = peek(&ctx, fpstate, 516);
    assert_eq!(&image[464..468], &0x4650_5853u32.to_ne_bytes());
    assert_eq!(&image[468..472], &516u32.to_ne_bytes());
    assert_eq!(&image[512..516], &0x4650_5845u32.to_ne_bytes());
    assert!(world.host.log().contains(&HostLog::FpuSet));
    // The handler returns through the restorer: `rsp` names the context.
    ctx.regs.rsp = frame + 8;
    ctx.regs.rip = RESTORER;
    let rax = sys(&mut ctx, nr::RT_SIGRETURN, &[]);
    assert_eq!(rax, 77);
    assert_eq!(ctx.regs.rip, RIP);
    assert_eq!(ctx.regs.rsp, RSP);
    assert_eq!(ctx.regs.r12, 0x1212);
    assert_eq!(ctx.regs.rflags, (before.rflags & 0x25_0dd5) | 0x202);
    assert_eq!(
        ctx.thread.signals.blocked.load(Ordering::SeqCst),
        bit(SIGTERM)
    );
}

#[test]
fn a_handler_without_a_restorer_and_a_stack_pointer_too_low_end_the_process() {
    let world = World::new();
    let mut ctx = world.context();
    let act = SigAction {
        handler: HANDLER,
        ..SigAction::default()
    };
    poke(&world, &ctx, BUF, &act.to_bytes());
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[u64::from(SIGUSR1), BUF, 0, 8]),
        0
    );
    queue_thread(&ctx, SIGUSR1);
    deliver(&mut ctx);
    assert!(ctx.result.ends);
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGUSR1, 0, 0);
    ctx.regs.rsp = 100;
    queue_thread(&ctx, SIGUSR1);
    deliver(&mut ctx);
    assert!(ctx.result.ends);
    let world = World::new();
    let mut ctx = world.context();
    ctx.regs.rsp = 4;
    sys(&mut ctx, nr::RT_SIGRETURN, &[]);
    assert!(ctx.result.ends);
}

#[test]
fn the_alternate_stack_its_overflow_and_its_disarm() {
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGUSR1, SA_ONSTACK, 0);
    ctx.regs.rsp = RSP;
    let base = 0x20_0000u64;
    let stack = AltStack {
        sp: base,
        flags: SS_AUTODISARM,
        size: 8192,
    };
    poke(&world, &ctx, BUF, &stack.to_bytes(SS_AUTODISARM));
    assert_eq!(sys(&mut ctx, nr::SIGALTSTACK, &[BUF, 0]), 0);
    queue_thread(&ctx, SIGUSR1);
    deliver(&mut ctx);
    let frame = ctx.regs.rsp;
    assert!(frame > base && frame < base + 8192);
    // The stack serves this handler alone.
    assert_eq!(*ctx.thread.signals.altstack.lock(), AltStack::default());
    ctx.regs.rsp = frame + 8;
    sys(&mut ctx, nr::RT_SIGRETURN, &[]);
    assert_eq!(*ctx.thread.signals.altstack.lock(), stack);
    // A stack too small for the frame ends the process.
    *ctx.thread.signals.altstack.lock() = AltStack {
        sp: base,
        flags: 0,
        size: 512,
    };
    ctx.regs.rsp = RSP;
    queue_thread(&ctx, SIGUSR1);
    deliver(&mut ctx);
    assert!(ctx.result.ends);
}

#[test]
fn sigaltstack_checks_and_a_refusal_writes_no_old_stack() {
    let world = World::new();
    let mut ctx = world.context();
    let small = AltStack {
        sp: 0x1000,
        flags: 0,
        size: 100,
    };
    poke(&world, &ctx, BUF, &small.to_bytes(0));
    poke(&world, &ctx, BUF + 64, &[0xee; 24]);
    assert_eq!(
        sys(&mut ctx, nr::SIGALTSTACK, &[BUF, BUF + 64]),
        err(Errno::ENOMEM)
    );
    assert_eq!(peek(&ctx, BUF + 64, 24), vec![0xee; 24]);
    let bad = AltStack {
        sp: 0x1000,
        flags: 5,
        size: 4096,
    };
    poke(&world, &ctx, BUF, &bad.to_bytes(5));
    assert_eq!(
        sys(&mut ctx, nr::SIGALTSTACK, &[BUF, 0]),
        err(Errno::EINVAL)
    );
    let good = AltStack {
        sp: 0x1000,
        flags: 0,
        size: 4096,
    };
    poke(&world, &ctx, BUF, &good.to_bytes(0));
    assert_eq!(sys(&mut ctx, nr::SIGALTSTACK, &[BUF, 0]), 0);
    // On the stack now: a change answers EPERM; the old stack reads SS_ONSTACK.
    ctx.regs.rsp = 0x1800;
    assert_eq!(sys(&mut ctx, nr::SIGALTSTACK, &[BUF, 0]), err(Errno::EPERM));
    ctx.regs.rsp = 0x1800;
    assert_eq!(sys(&mut ctx, nr::SIGALTSTACK, &[0, BUF + 64]), 0);
    let old = AltStack::from_bytes(&peek(&ctx, BUF + 64, 24));
    assert_eq!(old.flags, SS_ONSTACK);
    // A huge stack is in use above its base, without an overflow.
    let huge = AltStack {
        sp: 0x1000,
        flags: 0,
        size: u64::MAX - 0x1000,
    };
    assert!(on_stack(&huge, u64::MAX));
    assert!(!on_stack(&huge, 0x1000));
}

/// A table with a probe at 400 that answers the errno in its first argument.
fn probe_world() -> World {
    fn probe(ctx: &mut ThreadContext) -> SysResult<u64> {
        Err(Errno(ctx.arg_i32(0)))
    }
    let mut t = CallTable::build();
    t.handle(400, probe);
    World::with(TestHost::new(), t)
}

#[test]
fn restarts_with_and_without_a_handler() {
    let world = probe_world();
    let mut ctx = world.context();
    let run = |ctx: &mut ThreadContext, code: i32, signal: bool| {
        ctx.regs.rip = RIP;
        ctx.regs.rsp = RSP;
        sys(ctx, 400, &[code as u64]);
        if signal {
            queue_thread(ctx, SIGUSR1);
        }
        deliver(ctx);
        (ctx.regs.rip, ctx.regs.rax)
    };
    // No handler runs: 512, 513 and 514 restart; 516 resumes as restart_syscall.
    for code in [512, 513, 514] {
        assert_eq!(run(&mut ctx, code, false), (RIP - 2, 400));
    }
    assert_eq!(run(&mut ctx, 516, false), (RIP - 2, 219));
    // A handler without SA_RESTART: 512 answers EINTR; 513 restarts.
    handle(&world, &mut ctx, SIGUSR1, 0, 0);
    let (_, _) = run(&mut ctx, 512, true);
    let b = peek(&ctx, ctx.regs.rsp, 440);
    assert_eq!(
        word(&b, 48 + 13 * 8),
        Errno::EINTR.to_rax(),
        "rax in the frame"
    );
    assert_eq!(word(&b, 48 + 16 * 8), RIP);
    ctx.thread.signals.blocked.store(0, Ordering::SeqCst);
    run(&mut ctx, 513, true);
    let b = peek(&ctx, ctx.regs.rsp, 440);
    assert_eq!(word(&b, 48 + 13 * 8), 400);
    assert_eq!(word(&b, 48 + 16 * 8), RIP - 2);
    // With SA_RESTART 512 restarts, and 514 and 516 still answer EINTR.
    handle(&world, &mut ctx, SIGUSR1, SA_RESTART, 0);
    for (code, rax, rip) in [
        (512, 400, RIP - 2),
        (514, Errno::EINTR.to_rax(), RIP),
        (516, Errno::EINTR.to_rax(), RIP),
    ] {
        ctx.thread.signals.blocked.store(0, Ordering::SeqCst);
        run(&mut ctx, code, true);
        let b = peek(&ctx, ctx.regs.rsp, 440);
        assert_eq!((word(&b, 48 + 13 * 8), word(&b, 48 + 16 * 8)), (rax, rip));
    }
}

#[test]
fn rt_sigaction_reads_the_action_first_and_keeps_known_flags() {
    let world = World::new();
    let mut ctx = world.context();
    world.space_of(&ctx).fault_at(BUF);
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[0, BUF, 0, 8]),
        err(Errno::EFAULT)
    );
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[1, 0, 0, 4]),
        err(Errno::EINVAL)
    );
    let act = SigAction {
        handler: HANDLER,
        flags: 0xffff_ffff,
        restorer: RESTORER,
        mask: u64::MAX,
    };
    let at = BUF + 0x1000;
    poke(&world, &ctx, at, &act.to_bytes());
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[u64::from(SIGKILL), at, 0, 8]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[u64::from(SIGUSR1), at, 0, 8]),
        0
    );
    assert_eq!(
        sys(
            &mut ctx,
            nr::RT_SIGACTION,
            &[u64::from(SIGUSR1), 0, at + 64, 8]
        ),
        0
    );
    let back = SigAction::from_bytes(&peek(&ctx, at + 64, 32).try_into().unwrap());
    assert_eq!(back.flags, SA_KNOWN & 0xffff_ffff);
    assert_eq!(back.mask, !UNBLOCKABLE);
}

#[test]
fn an_ignoring_action_drops_the_signal_from_every_queue() {
    let world = World::new();
    let mut ctx = world.context();
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    queue_thread(&ctx, SIGUSR1);
    queue_process(&ctx, SIGUSR1);
    let act = SigAction {
        handler: SIG_IGN,
        ..SigAction::default()
    };
    poke(&world, &ctx, BUF, &act.to_bytes());
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGACTION, &[u64::from(SIGUSR1), BUF, 0, 8]),
        0
    );
    assert!(ctx.thread.signals.pending.is_empty());
    assert!(ctx.process.signals.pending.is_empty());
}

#[test]
fn procmask_and_pending() {
    let world = World::new();
    let mut ctx = world.context();
    poke(
        &world,
        &ctx,
        BUF,
        &(bit(SIGUSR1) | bit(SIGKILL)).to_ne_bytes(),
    );
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGPROCMASK, &[9, 0, BUF + 8, 8]),
        0,
        "how is not checked without a set"
    );
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGPROCMASK, &[9, BUF, 0, 8]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::RT_SIGPROCMASK, &[0, BUF, 0, 8]), 0);
    assert_eq!(
        ctx.thread.signals.blocked.load(Ordering::SeqCst),
        bit(SIGUSR1)
    );
    queue_process(&ctx, SIGUSR1);
    queue_thread(&ctx, SIGUSR2);
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGPENDING, &[BUF + 16, 9]),
        err(Errno::EINVAL)
    );
    poke(&world, &ctx, BUF + 16, &[0xff; 8]);
    assert_eq!(sys(&mut ctx, nr::RT_SIGPENDING, &[BUF + 16, 1]), 0);
    let b = peek(&ctx, BUF + 16, 8);
    assert_eq!(b[0], (bit(SIGUSR1) & 0xff) as u8);
    assert_eq!(&b[1..], &[0xff; 7], "only the size asked is written");
}

#[test]
fn rt_sigtimedwait_takes_a_waited_signal_and_a_zero_timeout_never_sleeps() {
    let world = World::new();
    let mut ctx = world.context();
    let set = bit(SIGUSR1);
    poke(&world, &ctx, BUF, &set.to_ne_bytes());
    poke(&world, &ctx, BUF + 8, &[0u8; 16]);
    let parks = world.host.parks.load(Ordering::SeqCst);
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGTIMEDWAIT, &[BUF, 0, BUF + 8, 8]),
        err(Errno::EAGAIN)
    );
    assert_eq!(world.host.parks.load(Ordering::SeqCst), parks);
    let mut info = SigInfo::sent(SIGUSR1, SI_QUEUE, 3, 0);
    info.value = 99;
    let _ = ctx.process.signals.pending.push(info, u64::MAX, false);
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGTIMEDWAIT, &[BUF, BUF + 64, 0, 8]),
        i64::from(SIGUSR1)
    );
    let b = peek(&ctx, BUF + 64, 128);
    assert_eq!(word(&b, 24), 99);
    // A wait that a signal outside the set ends answers ERESTARTNOHAND.
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGTIMEDWAIT, &[BUF, 0, 0, 8]),
        err(Errno::ERESTARTNOHAND)
    );
}

#[test]
fn rt_sigsuspend_saves_the_mask_for_the_frame_and_answers_erestartnohand() {
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGUSR1, 0, 0);
    ctx.regs.rsp = RSP;
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    queue_process(&ctx, SIGUSR1);
    poke(&world, &ctx, BUF, &0u64.to_ne_bytes());
    assert_eq!(
        sys(&mut ctx, nr::RT_SIGSUSPEND, &[BUF, 8]),
        err(Errno::ERESTARTNOHAND)
    );
    deliver(&mut ctx);
    let b = peek(&ctx, ctx.regs.rsp, 440);
    assert_eq!(word(&b, 304), bit(SIGUSR1), "the saved mask in the frame");
    assert_eq!(word(&b, 48 + 13 * 8), Errno::EINTR.to_rax());
    assert!(ctx.signals.saved_mask.is_none());
}

#[test]
fn kill_checks_its_target_before_its_number_and_its_permission() {
    let world = World::new();
    let mut root = world.context();
    let mut user = context_of(
        &world,
        &SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            uid: 1000,
            gid: 1000,
            ..SpawnRequest::default()
        },
    );
    let root_pid = u64::from(root.process.id() as u32);
    assert_eq!(sys(&mut root, nr::KILL, &[99_999, 99]), err(Errno::ESRCH));
    assert_eq!(
        sys(&mut root, nr::KILL, &[root_pid, 99]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut user, nr::KILL, &[root_pid, u64::from(SIGTERM)]),
        err(Errno::EPERM)
    );
    assert_eq!(sys(&mut user, nr::KILL, &[root_pid, 0]), err(Errno::EPERM));
    // Its own process, by its thread's ID.
    let own = u64::from(user.thread.id() as u32);
    assert_eq!(sys(&mut user, nr::KILL, &[own, u64::from(SIGUSR1)]), 0);
    assert!(user.process.signals.pending.has(SIGUSR1));
    // Root holds CAP_KILL; the info names the sender.
    let user_pid = u64::from(user.process.id() as u32);
    assert_eq!(sys(&mut root, nr::KILL, &[user_pid, u64::from(SIGUSR2)]), 0);
    let info = user.process.signals.pending.take_signal(SIGUSR2).unwrap();
    assert_eq!(
        (info.code, info.pid, info.uid),
        (SI_USER, root.process.id(), 0)
    );
    // kill(-1) skips the caller: every other target refused answers 0.
    assert_eq!(sys(&mut user, nr::KILL, &[u64::MAX, u64::from(SIGTERM)]), 0);
    assert!(!root.process.signals.pending.has(SIGTERM));
    // SIGCONT to a process of the caller's session passes.
    assert_eq!(sys(&mut user, nr::KILL, &[root_pid, u64::from(SIGCONT)]), 0);
}

#[test]
fn queued_infos_and_the_queue_limit() {
    let world = World::new();
    let mut ctx = context_of(
        &world,
        &SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            rlimits: vec![(11, 4, 4)],
            ..SpawnRequest::default()
        },
    );
    let mut other = world.context();
    let pid = u64::from(ctx.process.id() as u32);
    let mut b = [0u8; 128];
    b[8..12].copy_from_slice(&SI_QUEUE.to_ne_bytes());
    b[16..20].copy_from_slice(&4242i32.to_ne_bytes());
    b[24..32].copy_from_slice(&5u64.to_ne_bytes());
    poke(&world, &other, BUF, &b);
    for _ in 0..4 {
        assert_eq!(sys(&mut other, nr::RT_SIGQUEUEINFO, &[pid, 40, BUF]), 0);
    }
    assert_eq!(
        sys(&mut other, nr::RT_SIGQUEUEINFO, &[pid, 40, BUF]),
        err(Errno::EAGAIN)
    );
    // A real-time kill is bounded by 16,384 only.
    assert_eq!(sys(&mut other, nr::KILL, &[pid, 40]), 0);
    let info = ctx.process.signals.pending.take_signal(40).unwrap();
    assert_eq!(
        (info.pid, info.value),
        (4242, 5),
        "the IDs its sender wrote"
    );
    assert!(info.has(MARK_QUEUED) && !info.has(MARK_TIMER));
    // A code of 0 or more names only the calling thread's own ID.
    b[8..12].copy_from_slice(&SI_USER.to_ne_bytes());
    poke(&world, &other, BUF, &b);
    assert_eq!(
        sys(&mut other, nr::RT_SIGQUEUEINFO, &[pid, 40, BUF]),
        err(Errno::EPERM)
    );
    let own = u64::from(other.thread.id() as u32);
    assert_eq!(sys(&mut other, nr::RT_SIGQUEUEINFO, &[own, 40, BUF]), 0);
    let _ = &mut ctx;
}

#[test]
fn a_signal_that_every_thread_blocks_interrupts_none() {
    let world = World::new();
    let ctx = world.context();
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGUSR1), false).unwrap();
    assert!(!ctx.thread.interrupted());
    assert!(ctx.process.signals.pending.has(SIGUSR1));
    ctx.thread
        .signals
        .waitmask
        .store(bit(SIGUSR2), Ordering::SeqCst);
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1) | bit(SIGUSR2), Ordering::SeqCst);
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGUSR2), false).unwrap();
    assert!(ctx.thread.interrupted(), "a thread that waits for it");
}

#[test]
fn a_stop_holds_the_process_until_sigcont_and_the_parent_hears() {
    let world = World::new();
    let parent = world.context();
    let mut child = world.context();
    child.process.state.lock().parent = Arc::downgrade(&parent.process);
    parent
        .thread
        .signals
        .blocked
        .store(bit(SIGCHLD), Ordering::SeqCst);
    queue_process(&child, SIGSTOP);
    let kernel = Arc::clone(&world.kernel);
    let process = Arc::clone(&child.process);
    let sender = std::thread::spawn(move || {
        for _ in 0..5000 {
            if process.state.lock().signals.stop == (Stop::Stopped { signo: SIGSTOP }) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        send_process(&kernel, &process, SigInfo::kernel(SIGCONT), false).unwrap();
    });
    deliver(&mut child);
    sender.join().unwrap();
    assert!(!child.result.ends);
    let s = child.process.state.lock();
    assert_eq!(s.signals.stop, Stop::Continued);
    assert_eq!(s.signals.report, Some(WaitReport::Continued));
    drop(s);
    assert!(!child.process.attention());
    let stopped = parent.process.signals.pending.take_signal(SIGCHLD).unwrap();
    assert_eq!(
        (stopped.code, stopped.status),
        (CLD_STOPPED, SIGSTOP as i32)
    );
    // The continue's report coalesced into the pending SIGCHLD of the stop, or follows it.
    assert!(world.kernel.signals.any_stopped.load(Ordering::Relaxed));
}

#[test]
fn sigkill_ends_a_stopped_process_it_wakes() {
    let world = World::new();
    let mut child = world.context();
    queue_process(&child, SIGSTOP);
    let kernel = Arc::clone(&world.kernel);
    let process = Arc::clone(&child.process);
    let sender = std::thread::spawn(move || {
        for _ in 0..5000 {
            if process.state.lock().signals.stop == (Stop::Stopped { signo: SIGSTOP }) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        send_process(&kernel, &process, SigInfo::kernel(SIGKILL), false).unwrap();
    });
    deliver(&mut child);
    sender.join().unwrap();
    assert!(child.result.ends, "the woken thread finds the SIGKILL");
}

#[test]
fn a_stop_signal_discards_sigcont_and_sigcont_discards_stops() {
    let world = World::new();
    let ctx = world.context();
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGCONT) | bit(SIGTSTP), Ordering::SeqCst);
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGCONT), false).unwrap();
    assert!(ctx.process.signals.pending.has(SIGCONT));
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGTSTP), false).unwrap();
    assert!(!ctx.process.signals.pending.has(SIGCONT));
    assert!(ctx.process.signals.pending.has(SIGTSTP));
    send_process(&world.kernel, &ctx.process, SigInfo::kernel(SIGCONT), false).unwrap();
    assert!(!ctx.process.signals.pending.has(SIGTSTP));
}

#[test]
fn siginfo_forms() {
    let mut t = SigInfo::sent(SIGALRM, SI_TIMER, 0, 0);
    t.marks = MARK_TIMER;
    t.timer = 3;
    t.overrun = 2;
    t.value = 9;
    let b = t.to_bytes();
    assert_eq!(&b[16..20], &3i32.to_ne_bytes());
    assert_eq!(&b[20..24], &2i32.to_ne_bytes());
    assert_eq!(word(&b, 24), 9);
    let f = SigInfo::fault(SIGSEGV, 1, 14, 0xdead, 6);
    assert_eq!(word(&f.to_bytes(), 16), 0xdead);
    let c = SigInfo::child(SIGCHLD, CLD_EXITED, 5, 1000, 3);
    let b = c.to_bytes();
    assert_eq!(&b[16..28], &[5, 0, 0, 0, 232, 3, 0, 0, 3, 0, 0, 0]);
    // A tracer's info with the timer's code shows its words as written.
    let mut raw = [0u8; 128];
    raw[0..4].copy_from_slice(&(SIGALRM as i32).to_ne_bytes());
    raw[8..12].copy_from_slice(&SI_TIMER.to_ne_bytes());
    raw[16..20].copy_from_slice(&77i32.to_ne_bytes());
    let i = SigInfo::from_tracer(&raw);
    assert!(!i.has(MARK_TIMER));
    assert_eq!(&i.to_bytes()[16..20], &77i32.to_ne_bytes());
    let r = c.signalfd_record();
    assert_eq!(&r[12..16], &5i32.to_ne_bytes());
    assert_eq!(&r[40..44], &3i32.to_ne_bytes());
}

#[test]
fn a_namespace_init_ends_only_by_sigkill_of_the_default_actions() {
    let world = World::new();
    let mut ctx = context_of(
        &world,
        &SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            new_pid_ns: true,
            ..SpawnRequest::default()
        },
    );
    assert!(is_ns_init(&ctx.process));
    queue_process(&ctx, SIGTERM);
    deliver(&mut ctx);
    assert!(!ctx.result.ends);
    queue_process(&ctx, SIGKILL);
    deliver(&mut ctx);
    assert!(ctx.result.ends);
}

#[test]
fn a_signalfd_reads_one_record_and_mirrors_what_waits() {
    use crate::io::file::{BufSink, SentryFile, lookup, object_arc};
    use crate::platform::HostCore;
    let world = World::new();
    let mut ctx = world.context();
    poke(&world, &ctx, BUF, &bit(SIGUSR1).to_ne_bytes());
    assert_eq!(
        sys(&mut ctx, nr::SIGNALFD4, &[u64::MAX, BUF, 8, 1]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, nr::SIGNALFD4, &[u64::MAX, BUF, 4, 0]),
        err(Errno::EINVAL)
    );
    ctx.thread
        .signals
        .blocked
        .store(bit(SIGUSR1), Ordering::SeqCst);
    let fd = sys(
        &mut ctx,
        nr::SIGNALFD4,
        &[u64::MAX, BUF, 8, u64::from(SFD_NONBLOCK)],
    );
    assert!(fd >= 0, "{fd}");
    let file = lookup(&mut ctx, fd as i32).unwrap();
    let sfd = object_arc::<SignalFd>(&file).unwrap();
    let mirror = world
        .host
        .log()
        .iter()
        .rev()
        .find_map(|l| match l {
            HostLog::Eventfd(n) => Some(*n),
            _ => None,
        })
        .unwrap();
    // A send of the mask's signal sets the mirror.
    let mut info = SigInfo::sent(SIGUSR1, SI_QUEUE, 9, 0);
    info.value = 5;
    send_process(&world.kernel, &ctx.process, info, false).unwrap();
    let mut count = [0u8; 8];
    assert_eq!(world.host.read(mirror, &mut count), Ok(8));
    world.host.write(mirror, &1u64.to_ne_bytes()).unwrap();
    let mut buf = Vec::new();
    let mut short = BufSink {
        buf: &mut buf,
        limit: 64,
    };
    assert_eq!(
        sfd.read(&mut ctx, &file, &mut short, 64, None),
        Err(Errno::EINVAL)
    );
    let mut sink = BufSink {
        buf: &mut buf,
        limit: 128,
    };
    assert_eq!(sfd.read(&mut ctx, &file, &mut sink, 256, None), Ok(128));
    assert_eq!(&buf[0..4], &SIGUSR1.to_ne_bytes());
    assert_eq!(&buf[12..16], &9i32.to_ne_bytes());
    assert_eq!(word(&buf, 48), 5);
    // Nothing waits: the mirror drains and a non-blocking read answers EAGAIN.
    let mut more = Vec::new();
    let mut sink = BufSink {
        buf: &mut more,
        limit: 128,
    };
    assert_eq!(
        sfd.read(&mut ctx, &file, &mut sink, 128, None),
        Err(Errno::EAGAIN)
    );
    assert_eq!(world.host.read(mirror, &mut count), Err(Errno::EAGAIN));
    // A new mask over the same descriptor.
    poke(&world, &ctx, BUF, &bit(SIGUSR2).to_ne_bytes());
    assert_eq!(sys(&mut ctx, nr::SIGNALFD, &[fd as u64, BUF, 8]), fd);
    assert_eq!(sfd.mask(), bit(SIGUSR2));
}

#[test]
fn a_forced_fault_reaches_its_handler_with_no_queue_entry() {
    let world = World::new();
    let mut ctx = world.context();
    handle(&world, &mut ctx, SIGSEGV, SA_SIGINFO, 0);
    handle(&world, &mut ctx, SIGBUS, SA_SIGINFO, 0);
    ctx.regs.rsp = RSP;
    ctx.regs.rip = RIP;
    force_fault(&mut ctx, SIGSEGV, 1, 14, 0x10, 4);
    assert!(ctx.thread.signals.pending.is_empty());
    assert!(!ctx.thread.signals.pending.has(SIGSEGV));
    assert_eq!(ctx.signals.forced.map(|i| i.signo), Some(SIGSEGV));
    // A second forced signal waits in the thread's queue.
    force_fault(&mut ctx, SIGBUS, 2, 6, 0x20, 0);
    assert!(ctx.thread.signals.pending.has(SIGBUS));
    assert_eq!(ctx.thread.signals.pending.len(), 1);
    deliver(&mut ctx);
    assert!(!ctx.result.ends);
    assert_eq!(ctx.regs.rip, HANDLER);
    assert_eq!(ctx.regs.rdi, u64::from(SIGSEGV));
    assert!(ctx.signals.forced.is_none());
    // The handler's siginfo names the forced fault.
    let info = peek(&ctx, ctx.regs.rsi, 24);
    assert_eq!(
        i32::from_ne_bytes(info[0..4].try_into().unwrap()),
        SIGSEGV as i32
    );
    assert_eq!(i32::from_ne_bytes(info[8..12].try_into().unwrap()), 1);
    assert_eq!(word(&info, 16), 0x10);
    // The queued one is delivered next.
    deliver(&mut ctx);
    assert!(!ctx.result.ends);
    assert!(!ctx.thread.signals.pending.has(SIGBUS));
}

#[test]
fn a_stop_signal_after_a_continue_holds_the_process_again() {
    let world = World::new();
    let parent = world.context();
    let mut child = world.context();
    child.process.state.lock().parent = Arc::downgrade(&parent.process);
    // The parent blocks SIGCHLD, so the one the stop sends stays pending.
    parent
        .thread
        .signals
        .blocked
        .store(bit(SIGCHLD), Ordering::SeqCst);
    // A continue of a running process raises the sequence and asks for no attention.
    send_process(
        &world.kernel,
        &child.process,
        SigInfo::kernel(SIGCONT),
        false,
    )
    .unwrap();
    assert!(!child.process.attention());
    assert_eq!(child.process.signals.continue_seq.load(Ordering::SeqCst), 1);
    queue_process(&child, SIGSTOP);
    let kernel = Arc::clone(&world.kernel);
    let process = Arc::clone(&child.process);
    let sender = std::thread::spawn(move || {
        let mut held = false;
        for _ in 0..5000 {
            if process.state.lock().signals.stop == (Stop::Stopped { signo: SIGSTOP }) {
                held = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        send_process(&kernel, &process, SigInfo::kernel(SIGCONT), false).unwrap();
        held
    });
    deliver(&mut child);
    assert!(sender.join().unwrap(), "the stop held the process");
    assert!(!child.result.ends);
    assert_eq!(child.process.signals.continue_seq.load(Ordering::SeqCst), 2);
    // The parent heard the stop.
    let stopped = parent
        .process
        .signals
        .pending
        .take_signal(SIGCHLD)
        .unwrap_or_else(|| panic!("no SIGCHLD"));
    assert_eq!(
        (stopped.code, stopped.status),
        (CLD_STOPPED, SIGSTOP as i32)
    );
}

#[test]
fn signalfds_that_went_leave_a_process_that_no_signal_reaches() {
    let world = World::new();
    let mut ctx = world.context();
    poke(&world, &ctx, BUF, &bit(SIGUSR1).to_ne_bytes());
    let kept = sys(&mut ctx, nr::SIGNALFD4, &[u64::MAX, BUF, 8, 0]);
    assert!(kept >= 0, "{kept}");
    for _ in 0..5000 {
        let fd = sys(&mut ctx, nr::SIGNALFD4, &[u64::MAX, BUF, 8, 0]);
        assert!(fd >= 0, "{fd}");
        assert_eq!(sys(&mut ctx, nr::CLOSE, &[fd as u64]), 0);
    }
    let list = ctx.process.signals.signalfds.lock();
    assert!(list.len() <= 64, "{}", list.len());
    assert_eq!(list.iter().filter(|w| w.strong_count() > 0).count(), 1);
}

#[test]
fn a_continue_and_a_stop_that_land_while_the_taker_waits_for_the_lock_hold_the_process() {
    let world = World::new();
    let parent = world.context();
    let mut child = world.context();
    child.process.state.lock().parent = Arc::downgrade(&parent.process);
    parent
        .thread
        .signals
        .blocked
        .store(bit(SIGCHLD), Ordering::SeqCst);
    // The thread owes a stop, so its delivery takes the state lock after its first read of the
    // continue sequence.
    child.thread.stop_pending.store(true, Ordering::SeqCst);
    let kernel = Arc::clone(&world.kernel);
    let process = Arc::clone(&child.process);
    let (holding, held_now) = std::sync::mpsc::channel();
    let helper = std::thread::spawn(move || {
        let s = process.state.lock();
        holding.send(()).unwrap();
        // The taker reads the sequence and waits for the lock; under it a continue raises the
        // sequence, as a sent one does, and a stop comes after it.
        std::thread::sleep(std::time::Duration::from_millis(200));
        process.signals.continue_seq.fetch_add(1, Ordering::SeqCst);
        let _ = process
            .signals
            .pending
            .push(SigInfo::kernel(SIGSTOP), u64::MAX, false);
        drop(s);
        let mut held = false;
        for _ in 0..5000 {
            if process.state.lock().signals.stop == (Stop::Stopped { signo: SIGSTOP }) {
                held = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        send_process(&kernel, &process, SigInfo::kernel(SIGCONT), false).unwrap();
        held
    });
    held_now.recv().unwrap();
    // The sequence the taker holds is the one read under the lock: the stop after the continue
    // holds the process, as Linux's does.
    deliver(&mut child);
    assert!(helper.join().unwrap(), "the stop held the process");
    assert!(!child.result.ends);
    assert_eq!(child.process.signals.continue_seq.load(Ordering::SeqCst), 2);
}
