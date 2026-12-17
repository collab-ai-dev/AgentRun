use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

use super::*;

/// A scratch directory of the test's own.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sentry-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn root() -> bool {
    plain(libc::SYS_geteuid, [0; 6]).unwrap() == 0
}

#[test]
fn split_cpu_counts_from_the_base_and_divides_by_the_clocks() {
    // 10 ms of run time, of which the clocks say a quarter was user time.
    assert_eq!(
        split_cpu([10_000_000, 8_000_000, 2_000_000], [0; 3]),
        (2_500_000, 7_500_000)
    );
    // The base takes the time of the thread's earlier tenant away.
    assert_eq!(
        split_cpu(
            [15_000_000, 12_000_000, 4_000_000],
            [5_000_000, 4_000_000, 2_000_000]
        ),
        (2_500_000, 7_500_000)
    );
    // No profiling time: all of it is system time; a clock below its base reads 0.
    assert_eq!(split_cpu([3, 0, 0], [0; 3]), (0, 3));
    assert_eq!(split_cpu([1, 1, 1], [5, 5, 5]), (0, 0));
}

#[test]
fn a_reused_thread_reads_its_clocks_from_its_base() {
    let tid = sys::gettid();
    take_usage_base();
    let base = CLOCK_BASES
        .lock()
        .as_ref()
        .and_then(|m| m.get(&tid).copied())
        .unwrap();
    // Burn a little CPU time past the base.
    let mut x = 0u64;
    for i in 0..2_000_000u64 {
        x = x.wrapping_mul(31).wrapping_add(i);
    }
    std::hint::black_box(x);
    let now = thread_clocks(tid).unwrap();
    let (user, sys) = split_cpu(now, base);
    assert!(now[0] >= base[0]);
    assert_eq!(user + sys, now[0] - base[0]);
    drop_clock_base();
    assert!(
        CLOCK_BASES
            .lock()
            .as_ref()
            .is_none_or(|m| !m.contains_key(&tid))
    );
}

#[test]
fn an_execute_only_program_is_checked_through_its_path_descriptor_and_reopened() {
    if let Some(call) = sys::unserved_call() {
        eprintln!(
            "skipped: this host answers ENOSYS to `{call}`, a call of every kernel the sentry runs on; a translator of x86-64 code (Rosetta) answers so"
        );
        return;
    }
    let dir = scratch("exec-only");
    let prog = dir.join("prog");
    std::fs::write(&prog, b"\x7fELF-not-really").unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o111)).unwrap();
    // The path descriptor: no right to read needed.
    let path_only = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&prog)
        .unwrap();
    let checked = exec_file(path_only.as_raw_fd(), true, true).unwrap();
    assert_eq!(checked.mode & libc::S_IFMT, libc::S_IFREG);
    assert_eq!(checked.size, 15);
    // Root reads every file; another user may only execute this one.
    assert_eq!(checked.unreadable, !root());
    match exec_reopen(path_only.as_raw_fd()) {
        Ok(again) => {
            assert!(root(), "only root reads an execute-only file");
            assert_eq!((again.dev, again.ino), (checked.dev, checked.ino));
            assert!(!again.unreadable);
            let mut head = [0u8; 4];
            assert_eq!(sys::pread(again.fd, &mut head, 0).unwrap(), 4);
            assert_eq!(&head, b"\x7fELF");
            let _ = sys::close(again.fd);
        }
        Err(e) => {
            assert!(!root());
            assert_eq!(e, Errno::EACCES);
        }
    }
    drop(path_only);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_with_no_execute_right_answers_the_guests_error() {
    if let Some(call) = sys::unserved_call() {
        eprintln!(
            "skipped: this host answers ENOSYS to `{call}`, a call of every kernel the sentry runs on; a translator of x86-64 code (Rosetta) answers so"
        );
        return;
    }
    let dir = scratch("no-exec");
    let prog = dir.join("prog");
    std::fs::write(&prog, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o644)).unwrap();
    let f = std::fs::File::open(&prog).unwrap();
    // Even root needs one execute bit to execute a file.
    assert_eq!(
        exec_file(f.as_raw_fd(), true, true).unwrap_err(),
        Errno::EACCES
    );
    // Without the execute check the attributes answer.
    let file = exec_file(f.as_raw_fd(), false, true).unwrap();
    assert!(!file.unreadable);
    assert!(!file.noexec);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_absolute_time_of_a_thread_clock_timer_moves_by_the_clocks_base() {
    // 1.5 s on a clock whose base is 0.75 s reads 2.25 s of the sentry thread's clock.
    assert_eq!(
        shift_value([0, 10, 1, 500_000_000], 750_000_000),
        [0, 10, 2, 250_000_000]
    );
    // A disarm, and a clock with no base, stay as they are.
    assert_eq!(shift_value([0, 0, 0, 0], 750_000_000), [0, 0, 0, 0]);
    assert_eq!(shift_value([0, 0, 3, 7], 0), [0, 0, 3, 7]);
}

#[test]
fn a_thread_clock_names_the_base_of_its_kind() {
    let tid = sys::gettid();
    take_usage_base();
    let base = CLOCK_BASES
        .lock()
        .as_ref()
        .and_then(|m| m.get(&tid).copied())
        .unwrap();
    // Scheduling (2), profiling (0) and virtual (1) clocks of the thread.
    assert_eq!(thread_clock_base(thread_clock(tid, 2)), Some(base[0]));
    assert_eq!(thread_clock_base(thread_clock(tid, 0)), Some(base[1]));
    assert_eq!(thread_clock_base(thread_clock(tid, 1)), Some(base[2]));
    // A process clock and the plain clocks have none.
    assert_eq!(thread_clock_base((!tid << 3) | 2), None);
    assert_eq!(thread_clock_base(1), None);
    drop_clock_base();
}

// `O_ASYNC` through the watcher's signalfd: arm, the record the guest queues, disarm. The test
// runs in a child of one thread, which blocks the watcher's signal for its whole process as the
// sentry does; a test thread of the harness could not.

/// Runs `f` in a child of one thread; answers its exit status.
#[allow(unsafe_code)]
fn in_child(f: fn() -> i32) -> i32 {
    // SAFETY: the child calls only raw system calls and `_exit`, with the allocator's state
    // as the fork left it on the one thread that runs.
    let pid = unsafe { libc::fork() };
    assert!(pid >= 0);
    if pid == 0 {
        super::super::waiter::exit(f());
    }
    let mut status = 0i32;
    // SAFETY: the status is one `int` on this stack, borrowed for the call.
    let r = unsafe { libc::waitpid(pid, &mut status, 0) };
    assert_eq!(r, pid);
    status
}

/// The child: 0 on success, else the step that failed.
#[allow(unsafe_code)]
fn async_child() -> i32 {
    let mask: u64 = 1 << (SIG_IO - 1);
    // SAFETY: the mask is one 64-bit word on this stack, borrowed for both calls.
    let blocked = unsafe {
        call(
            libc::SYS_rt_sigprocmask,
            args(&[libc::SIG_BLOCK as u64, &mask as *const u64 as u64, 0, 8]),
        )
    };
    if blocked.is_err() {
        return 10;
    }
    // SAFETY: as above.
    let Ok(sfd) = (unsafe {
        call(
            libc::SYS_signalfd4,
            args(&[
                u64::MAX,
                &mask as *const u64 as u64,
                8,
                (libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) as u64,
            ]),
        )
    }) else {
        return 11;
    };
    let sfd = sfd as i32;
    let mut pair = [0i32; 2];
    // SAFETY: the call writes two descriptors into `pair`, borrowed mutably for the call.
    let made = unsafe {
        call(
            libc::SYS_socketpair,
            args(&[
                libc::AF_UNIX as u64,
                (libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC) as u64,
                0,
                pair.as_mut_ptr() as u64,
            ]),
        )
    };
    if made.is_err() {
        return 12;
    }
    let pid = plain(libc::SYS_getpid, [0; 6]).unwrap_or(0) as i32;
    if arm_async(pair[0], pid, true).is_err() {
        return 13;
    }
    let fl = sys::fcntl(pair[0], libc::F_GETFL, 0).unwrap_or(0);
    if fl & libc::O_ASYNC as u64 == 0 {
        return 14;
    }
    if sys::write(pair[1], b"x").is_err() {
        return 15;
    }
    let mut events = HostEvents::new();
    if read_async(sfd, &mut events).is_err() {
        return 16;
    }
    let ok = events.iter().any(|e| match e {
        AsyncEvent::Io { fd, band } => *fd == pair[0] && band & i64::from(libc::POLLIN) != 0,
        _ => false,
    });
    if !ok {
        return 17;
    }
    // Disarmed: a write queues nothing.
    if arm_async(pair[0], pid, false).is_err() {
        return 18;
    }
    let mut b = [0u8; 8];
    let _ = sys::read(pair[0], &mut b);
    if sys::write(pair[1], b"y").is_err() {
        return 19;
    }
    let mut later = HostEvents::new();
    if read_async(sfd, &mut later).is_err() || !later.is_empty() {
        return 20;
    }
    0
}

#[test]
fn an_armed_descriptor_signals_the_watcher_and_a_disarmed_one_does_not() {
    let status = in_child(async_child);
    assert!(
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
        "child status {status:#x}"
    );
}

#[test]
fn an_open_passes_a_mode_only_when_it_creates() {
    assert_eq!(open_mode(libc::O_RDONLY as u32, 0o644), 0);
    assert_eq!(open_mode(libc::O_WRONLY as u32, 0o644), 0);
    assert_eq!(open_mode(libc::O_CREAT as u32, 0o644), 0o644);
    assert_eq!(
        open_mode((libc::O_TMPFILE | libc::O_RDWR) as u32, 0o600),
        0o600
    );
}
