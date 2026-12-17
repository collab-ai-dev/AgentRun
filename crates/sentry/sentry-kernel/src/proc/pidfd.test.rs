use std::sync::Arc;

use super::*;
use crate::platform::{HostCore, POLLHUP, POLLIN, PollEntry, SpaceCore};
use crate::proc::exit::end_thread;
use crate::proc::wait::{P_PIDFD, WEXITED, WNOHANG, waitid};
use crate::signals::SIGUSR1;
use crate::sys::Handler;
use crate::task::ExitStatus;
use crate::testhost::{SpawnMode, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

/// A child of `parent` with one thread, made by hand.
fn child_of(world: &World, parent: &Arc<Process>) -> (Arc<Process>, Arc<Thread>) {
    let made = world.made();
    made.process.state.lock().parent = Arc::downgrade(parent);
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

/// The events the pidfd at `fd` polls now.
fn polled(world: &World, ctx: &mut ThreadContext, fd: i32) -> i16 {
    let file = lookup(ctx, fd).unwrap_or_else(|e| panic!("{e}"));
    let PollSource::Fd(raw) = object_as::<PidFd>(&file)
        .map(SentryFile::poll_source)
        .unwrap_or_else(|| panic!("no pidfd"))
    else {
        panic!("a pidfd polls a descriptor");
    };
    let mut set = [PollEntry {
        fd: raw,
        events: POLLIN,
        revents: 0,
    }];
    world
        .host
        .poll(&mut set, Some(0))
        .unwrap_or_else(|e| panic!("{e}"));
    set[0].revents
}

#[test]
fn pidfd_open_checks_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, _) = child_of(&world, &ctx.process);
    let pid = child.id() as u64;
    assert_eq!(
        sys(&mut ctx, pidfd_open, [pid, 1, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, pidfd_open, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, pidfd_open, [999_999, 0, 0, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    let fd = sys(&mut ctx, pidfd_open, [pid, 0, 0, 0, 0, 0]).unwrap_or_else(|e| panic!("{e}"));
    let file = lookup(&mut ctx, fd as i32).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(file.kind, FileKind::PidFd);
    assert!(matches!(target_of(&file), Some(PidfdTarget::Process(p)) if Arc::ptr_eq(&p, &child)));
    // Close-on-exec, read-write.
    assert_eq!(crate::fs::fd::table(&mut ctx).cloexec(fd as i32), Ok(true));
    assert_eq!(file.status() & 3, O_RDWR);
    // A thread that leads no process opens only with PIDFD_THREAD.
    let other = crate::task::Thread::new(crate::task::ThreadInit {
        id: 777_001,
        process: Arc::downgrade(&child),
        start_ns: 0,
        creds: child.credentials(),
        fs: child.threads()[0].fs.for_clone(true, true),
    });
    child.state.lock().threads.push(Arc::clone(&other));
    world.kernel.table.lock().insert_thread(Arc::clone(&other));
    assert_eq!(
        sys(&mut ctx, pidfd_open, [777_001, 0, 0, 0, 0, 0]),
        Err(Errno::ENOENT)
    );
    let t = sys(
        &mut ctx,
        pidfd_open,
        [777_001, u64::from(PIDFD_THREAD), 0, 0, 0, 0],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let file = lookup(&mut ctx, t as i32).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(target_of(&file), Some(PidfdTarget::Thread(x, _)) if Arc::ptr_eq(&x, &other)));
}

#[test]
fn a_pidfd_reads_at_the_end_and_hangs_up_at_the_reap() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, thread) = child_of(&world, &ctx.process);
    let fd = sys(&mut ctx, pidfd_open, [child.id() as u64, 0, 0, 0, 0, 0])
        .unwrap_or_else(|e| panic!("{e}")) as i32;
    assert_eq!(polled(&world, &mut ctx, fd), 0);
    // A signal through the pidfd reaches the process.
    assert_eq!(
        crate::testhost::io::call(
            &mut ctx,
            nr::PIDFD_SEND_SIGNAL,
            &[fd as u64, u64::from(SIGUSR1), 0, 0]
        ),
        Ok(0)
    );
    assert!(child.signals.pending.has(SIGUSR1));
    // The end: readable, not hung up.
    child.state.lock().exiting = Some(ExitStatus::Exited(5));
    end_thread(&world.kernel, &child, &thread);
    assert_eq!(polled(&world, &mut ctx, fd) & (POLLIN | POLLHUP), POLLIN);
    // waitid(P_PIDFD) takes it; the reap hangs the pidfd up.
    let space = world.space_of(&ctx);
    let opts = u64::from(WEXITED);
    assert_eq!(
        sys(
            &mut ctx,
            waitid,
            [u64::from(P_PIDFD), fd as u64, 0x6000, opts, 0, 0]
        ),
        Ok(0)
    );
    let mut info = [0u8; 128];
    space
        .read(0x6000, &mut info)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        i32::from_le_bytes([info[16], info[17], info[18], info[19]]),
        child.id()
    );
    assert_eq!(
        i32::from_le_bytes([info[24], info[25], info[26], info[27]]),
        5
    );
    assert_ne!(polled(&world, &mut ctx, fd) & POLLHUP, 0);
    // A gone process: ECHILD.
    assert_eq!(
        sys(
            &mut ctx,
            waitid,
            [u64::from(P_PIDFD), fd as u64, 0, opts, 0, 0]
        ),
        Err(Errno::ECHILD)
    );
    // Not a pidfd: EBADF.
    assert_eq!(
        sys(&mut ctx, waitid, [u64::from(P_PIDFD), 9999, 0, opts, 0, 0]),
        Err(Errno::EBADF)
    );
}

#[test]
fn a_nonblocking_pidfd_waits_as_wnohang_and_answers_eagain() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, _) = child_of(&world, &ctx.process);
    let fd = sys(
        &mut ctx,
        pidfd_open,
        [child.id() as u64, u64::from(PIDFD_NONBLOCK), 0, 0, 0, 0],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let opts = u64::from(WEXITED);
    assert_eq!(
        sys(&mut ctx, waitid, [u64::from(P_PIDFD), fd, 0, opts, 0, 0]),
        Err(Errno::EAGAIN)
    );
    // A blocking one with WNOHANG answers 0.
    let fd = sys(&mut ctx, pidfd_open, [child.id() as u64, 0, 0, 0, 0, 0])
        .unwrap_or_else(|e| panic!("{e}"));
    let opts = u64::from(WEXITED | WNOHANG);
    assert_eq!(
        sys(&mut ctx, waitid, [u64::from(P_PIDFD), fd, 0, opts, 0, 0]),
        Ok(0)
    );
}

#[test]
fn clone_pidfd_writes_the_number_and_a_fault_takes_the_clone_back() {
    use crate::proc::clone::{CLONE_PIDFD, clone};
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let flags = CLONE_PIDFD | u64::from(crate::signals::SIGCHLD);
    let pid = sys(&mut ctx, clone, [flags, 0, 0x5000, 0, 0, 0]).unwrap_or_else(|e| panic!("{e}"));
    let mut b = [0u8; 4];
    space.read(0x5000, &mut b).unwrap_or_else(|e| panic!("{e}"));
    let fd = i32::from_le_bytes(b);
    let file = lookup(&mut ctx, fd).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(target_of(&file), Some(PidfdTarget::Process(p)) if p.id() == pid as i32));
    // A fault of the word: EFAULT, and no child stays.
    space.fault_at(0x9000);
    assert_eq!(
        sys(&mut ctx, clone, [flags, 0, 0x9000, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
    assert_eq!(ctx.process.state.lock().children.len(), 1);
}

#[test]
fn pidfd_getfd_copies_a_number_of_the_named_process() {
    let world = World::new();
    let mut ctx = world.context();
    let (child, thread) = child_of(&world, &ctx.process);
    let file = crate::io::file::sentry_file(
        FileKind::Pseudo,
        0,
        Arc::new(crate::proc::ns::NsFile::new(
            &world.kernel,
            crate::proc::ns::NsRef::User(None),
        )),
        None,
    );
    thread
        .fs
        .files
        .get()
        .insert(Arc::clone(&file), 7, false, 1024)
        .unwrap_or_else(|e| panic!("{e}"));
    let fd = sys(&mut ctx, pidfd_open, [child.id() as u64, 0, 0, 0, 0, 0])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        sys(&mut ctx, pidfd_getfd, [fd, 7, 1, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, pidfd_getfd, [fd, 8, 0, 0, 0, 0]),
        Err(Errno::EBADF)
    );
    let n = sys(&mut ctx, pidfd_getfd, [fd, 7, 0, 0, 0, 0]).unwrap_or_else(|e| panic!("{e}"));
    let got = lookup(&mut ctx, n as i32).unwrap_or_else(|e| panic!("{e}"));
    assert!(Arc::ptr_eq(&got, &file));
    assert_eq!(crate::fs::fd::table(&mut ctx).cloexec(n as i32), Ok(true));
}

#[test]
fn a_process_directory_of_proc_takes_a_signal_as_a_pidfd() {
    use crate::fs::trees::Tree;
    use crate::fs::types::O_DIRECTORY;
    use crate::io::file::O_RDONLY;
    let world = World::new();
    let mut ctx = world.context();
    let (child, thread) = child_of(&world, &ctx.process);
    let send = |ctx: &mut ThreadContext, fd: i32| {
        crate::testhost::io::call(
            ctx,
            nr::PIDFD_SEND_SIGNAL,
            &[fd as u64, u64::from(SIGUSR1), 0, 0],
        )
    };
    let open = |ctx: &mut ThreadContext, inner: String| {
        crate::testhost::io::open_tree(ctx, Tree::Proc, inner.as_bytes(), O_RDONLY | O_DIRECTORY)
            .unwrap_or_else(|e| panic!("{inner}: {e}"))
    };
    let dir = open(&mut ctx, format!("/{}", child.id()));
    assert_eq!(send(&mut ctx, dir), Ok(0));
    assert!(child.signals.pending.has(SIGUSR1));
    // A thread's directory below `task` and another directory of the process are no pidfd.
    let task = open(&mut ctx, format!("/{}/task/{}", child.id(), thread.id()));
    assert_eq!(send(&mut ctx, task), Err(Errno::EBADF));
    let fds = open(&mut ctx, format!("/{}/fd", child.id()));
    assert_eq!(send(&mut ctx, fds), Err(Errno::EBADF));
}
