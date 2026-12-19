use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::platform::FileIdentity;
use crate::task::cred::ROOT_CAPS;
use crate::task::rlimit::{RLIMIT_NICE, RLIMIT_NOFILE, RLIMIT_RTPRIO};
use crate::testhost::{HostLog, SpawnMode, TestHost, World};

fn request(argv0: &str) -> SpawnRequest {
    SpawnRequest {
        argv: vec![argv0.as_bytes().to_vec()],
        ..SpawnRequest::default()
    }
}

/// Spawns on another thread and waits at most 10 s for the answer: the test's own guard
/// against the deadlock of a second lock.
fn spawn_within_10s(world: &World, req: SpawnRequest) -> SysResult<i32> {
    let kernel = Arc::clone(&world.kernel);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(kernel.spawn(req));
    });
    rx.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("the spawn did not answer in 10 s"))
}

#[test]
fn a_spawn_runs_its_checks_and_answers_eagain_when_its_job_is_dropped() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let kernel = Arc::clone(&world.kernel);
    let (seen_tx, seen_rx) = mpsc::channel();
    // At the spawn, the new thread is in the table and has not started.
    world.host.on_next_spawn(move || {
        let t = kernel.table.lock();
        let thread = t.thread(2).map(|t| (t.alive(), t.host_tid()));
        let _ = seen_tx.send((thread, t.process(2).is_some(), t.in_use()));
    });
    let got = spawn_within_10s(&world, request("/bin/sh"));
    assert_eq!(got, Err(Errno::EAGAIN));
    assert_eq!(seen_rx.try_recv().ok(), Some((Some((true, 0)), true, 1)));
    // The process ended with 127 and left the table; its ID can be given again.
    let t = world.kernel.table.lock();
    assert_eq!(t.in_use(), 0);
    assert_eq!(t.process_count(), 0);
    drop(t);
    assert!(world.kernel.init().state.lock().children.is_empty());
    assert!(
        world.events.all().is_empty(),
        "no process started, so none exited"
    );
    assert_eq!(
        world.kernel.stats.processes_started.load(Ordering::Relaxed),
        1
    );
    // The job was handed to a tenant thread once.
    assert_eq!(
        world
            .host
            .log()
            .iter()
            .filter(|l| **l == HostLog::Spawn)
            .count(),
        1
    );
    // Over an empty view the working directory opened no descriptor.
    assert!(
        !world
            .host
            .log()
            .iter()
            .any(|l| matches!(l, HostLog::Close(_)))
    );
}

#[test]
fn a_thread_that_cannot_start_answers_eagain() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(Errno::ENOMEM.0));
    assert_eq!(
        spawn_within_10s(&world, request("/bin/sh")),
        Err(Errno::EAGAIN)
    );
    assert_eq!(world.kernel.table.lock().in_use(), 0);
}

#[test]
fn a_job_that_fails_answers_its_error() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Threads);
    // No S3 path loads a program: the load answers ENOSYS, which the search answers at once.
    let got = spawn_within_10s(&world, request("sh"));
    world.host.join();
    assert_eq!(got, Err(Errno::ENOSYS));
    assert_eq!(world.kernel.table.lock().in_use(), 0);
    // The job wore the identity before the load.
    assert!(
        world
            .host
            .log()
            .iter()
            .any(|l| matches!(l, HostLog::Wear(Some(_))))
    );
}

#[test]
fn a_spawn_that_keeps_the_sentrys_session() {
    let world = World::new();
    let made = world.made();
    let s = made.process.state.lock();
    assert_eq!((s.pgid, s.sid), (1, 1));
    assert_eq!(s.parent.upgrade().map(|p| p.id()), Some(1));
    assert_eq!(s.comm(), b"true");
    drop(s);
    assert_eq!(made.process.parent_id(), 1);
    let own = world
        .made_with(&SpawnRequest {
            new_session: true,
            ..request("/bin/sh")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let s = own.process.state.lock();
    assert_eq!((s.pgid, s.sid), (own.process.id(), own.process.id()));
}

#[test]
fn the_program_search() {
    let mut tried = Vec::new();
    let env = vec![
        b"PATH=/first".to_vec(),
        b"HOME=/root".to_vec(),
        b"PATH=/a::/denied:/b/".to_vec(),
    ];
    let got = program_search(b"tool", &env, |p| {
        tried.push(String::from_utf8_lossy(p).into_owned());
        match p {
            b"/a/tool" => Err(Errno::ENOENT),
            b"./tool" => Err(Errno::ENOTDIR),
            b"/denied/tool" => Err(Errno::EACCES),
            _ => Err(Errno::ENOENT),
        }
    });
    // The last PATH= is used, an empty element is `.`, EACCES is remembered.
    assert_eq!(tried, ["/a/tool", "./tool", "/denied/tool", "/b/tool"]);
    assert_eq!(got, Err(Errno::EACCES));
    // Another error answers at once.
    let mut n = 0;
    let got = program_search(b"tool", &[b"PATH=/x:/y".to_vec()], |_| {
        n += 1;
        Err(Errno::EIO)
    });
    assert_eq!((got, n), (Err(Errno::EIO), 1));
    // No PATH= uses the default; none found is ENOENT.
    let mut dirs = 0;
    assert_eq!(
        program_search(b"tool", &[], |_| {
            dirs += 1;
            Err(Errno::ENOENT)
        }),
        Err(Errno::ENOENT)
    );
    assert_eq!(dirs, 6);
    // A name with `/`, or an empty one, loads directly.
    for direct in [&b"/bin/sh"[..], b"./run", b""] {
        let mut seen = Vec::new();
        let _ = program_search(direct, &[b"PATH=/x".to_vec()], |p| {
            seen.push(p.to_vec());
            Ok(())
        });
        assert_eq!(seen, [direct.to_vec()]);
    }
}

#[test]
fn a_sentry_of_one_user_starts_no_process_of_another() {
    let user = FileIdentity {
        fsuid: 1000,
        fsgid: 1000,
        groups: vec![27, 4],
        caps: 0,
    };
    let world = World::with(TestHost::of_one_user(user), crate::sys::CallTable::build());
    let other = SpawnRequest {
        uid: 0,
        gid: 0,
        ..request("/bin/sh")
    };
    assert_eq!(world.made_with(&other).map(|_| ()), Err(Errno::EPERM));
    let wrong_groups = SpawnRequest {
        uid: 1000,
        gid: 1000,
        groups: vec![27],
        ..request("/bin/sh")
    };
    assert_eq!(
        world.made_with(&wrong_groups).map(|_| ()),
        Err(Errno::EPERM)
    );
    let me = SpawnRequest {
        uid: 1000,
        gid: 1000,
        groups: vec![4, 27, 4],
        caps: Some(CapSets {
            effective: 1,
            permitted: 1,
            ..CapSets::default()
        }),
        ..request("/bin/sh")
    };
    let made = world.made_with(&me).unwrap_or_else(|e| panic!("{e}"));
    let creds = made.thread.creds.get();
    assert_eq!(creds.caps, CapSets::default());
    assert!(creds.no_new_privs);
    assert_eq!(&*creds.groups, &[4, 27]);
    // A refused spawn took no ID.
    assert_eq!(world.kernel.table.lock().in_use(), 1);
}

#[test]
fn a_sentry_that_wears_identities_starts_each_user() {
    let world = World::new();
    let root = world.made();
    let c = root.thread.creds.get();
    assert_eq!(
        (c.caps.effective, c.caps.permitted, c.caps.bounding),
        (ROOT_CAPS, ROOT_CAPS, ROOT_CAPS)
    );
    let user = world
        .made_with(&SpawnRequest {
            uid: 1000,
            gid: 100,
            ..request("/bin/sh")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let c = user.thread.creds.get();
    assert_eq!(
        (c.euid, c.fsgid, c.caps.effective, c.caps.bounding),
        (1000, 100, 0, ROOT_CAPS)
    );
}

#[test]
fn capability_sets_are_checked() {
    let world = World::new();
    let bad_effective = SpawnRequest {
        caps: Some(CapSets {
            effective: 1,
            permitted: 0,
            ..CapSets::default()
        }),
        ..request("/bin/sh")
    };
    assert_eq!(
        world.made_with(&bad_effective).map(|_| ()),
        Err(Errno::EINVAL)
    );
    let bad_ambient = SpawnRequest {
        caps: Some(CapSets {
            permitted: 3,
            inheritable: 1,
            ambient: 2,
            ..CapSets::default()
        }),
        ..request("/bin/sh")
    };
    assert_eq!(
        world.made_with(&bad_ambient).map(|_| ()),
        Err(Errno::EINVAL)
    );
    // A set outside the root set is masked first.
    let masked = SpawnRequest {
        caps: Some(CapSets {
            effective: 1 << 40,
            permitted: 0,
            ..CapSets::default()
        }),
        ..request("/bin/sh")
    };
    let made = world.made_with(&masked).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.thread.creds.get().caps.effective, 0);
}

#[test]
fn limits_come_from_the_launcher_and_the_request() {
    let mut launcher = [(1024, 4096); 16];
    launcher[RLIMIT_NICE as usize] = (20, 20);
    let world = World::with(
        TestHost::with_limits(launcher),
        crate::sys::CallTable::build(),
    );
    let made = world
        .made_with(&SpawnRequest {
            rlimits: vec![(RLIMIT_NOFILE, 10, 20)],
            ..request("/bin/sh")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let limits = made.process.state.lock().rlimits;
    assert_eq!(
        (
            limits.get(RLIMIT_NOFILE).soft,
            limits.get(RLIMIT_NOFILE).hard
        ),
        (10, 20)
    );
    assert_eq!(limits.get(RLIMIT_NICE).hard, 0);
    assert_eq!(limits.get(RLIMIT_RTPRIO).hard, 0);
    assert_eq!(limits.get(0).soft, 1024);
    assert_eq!(made.process.nofile_limit(), 10);
    for bad in [vec![(16, 1, 1)], vec![(RLIMIT_NOFILE, 30, 20)]] {
        let req = SpawnRequest {
            rlimits: bad,
            ..request("/bin/sh")
        };
        assert_eq!(world.made_with(&req).map(|_| ()), Err(Errno::EINVAL));
    }
}

#[test]
fn pid_namespaces_of_a_spawn() {
    let world = World::new();
    let req = SpawnRequest {
        pid_ns_of: Some(77),
        ..request("/bin/sh")
    };
    assert_eq!(world.made_with(&req).map(|_| ()), Err(Errno::ESRCH));
    let first = world
        .made_with(&SpawnRequest {
            new_pid_ns: true,
            ..request("/bin/sh")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let ns = Arc::clone(first.process.pidns());
    assert_eq!(ns.level(), 1);
    assert_eq!(ns.local_id(first.process.id()), Some(1));
    let second = world
        .made_with(&SpawnRequest {
            pid_ns_of: Some(first.process.id()),
            ..request("/bin/sh")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(Arc::ptr_eq(second.process.pidns(), &ns));
    assert_eq!(ns.local_id(second.process.id()), Some(2));
    assert_eq!(world.kernel.pidns_live().load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_first_process_ends_its_pid_namespace() {
    let world = World::new();
    world.host.set_spawn(SpawnMode::Answer(0));
    let got = spawn_within_10s(
        &world,
        SpawnRequest {
            new_pid_ns: true,
            ..request("/bin/sh")
        },
    );
    assert_eq!(got, Err(Errno::EAGAIN));
    // Nothing holds the namespace any more.
    assert_eq!(world.kernel.pidns_live().load(Ordering::SeqCst), 0);
}

#[test]
fn a_bad_filter_is_refused() {
    let world = World::new();
    // One instruction that is no return.
    let filter = SpawnRequest {
        seccomp: Some((vec![0; 8], false)),
        ..request("/bin/sh")
    };
    assert_eq!(world.made_with(&filter).map(|_| ()), Err(Errno::EINVAL));
    let empty = SpawnRequest {
        seccomp: Some((Vec::new(), false)),
        ..request("/bin/sh")
    };
    assert_eq!(world.made_with(&empty).map(|_| ()), Err(Errno::EINVAL));
    assert_eq!(
        world.kernel.table.lock().in_use(),
        0,
        "a refused spawn takes no ID"
    );
}

#[test]
fn the_umask_and_the_oom_score() {
    let world = World::new();
    let made = world
        .made_with(&SpawnRequest {
            umask: Some(0o7027),
            oom_score_adj: Some(-5000),
            ..request("/x")
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(made.thread.fs.context.get().umask(), 0o027);
    assert_eq!(made.process.state.lock().oom_score_adj, -1000);
    let plain = world.made();
    assert_eq!(plain.thread.fs.context.get().umask(), 0o022);
    assert_eq!(plain.thread.fs.context.get().cwd(), b"/");
}

#[test]
fn a_held_gate() {
    let world = World::new();
    assert_eq!(world.kernel.release(9), Err(Errno::ESRCH));
    let made = world.made();
    let gate = Arc::new(Gate::new(Arc::clone(&made.thread)));
    world.kernel.hold(made.process.id(), Arc::clone(&gate));
    let waiter = {
        let (gate, host, process) = (
            Arc::clone(&gate),
            Arc::clone(world.kernel.host()),
            Arc::clone(&made.process),
        );
        std::thread::spawn(move || gate.wait(&host, &process))
    };
    assert_eq!(world.kernel.release(made.process.id()), Ok(()));
    assert_eq!(waiter.join().ok(), Some(true));
    assert_eq!(world.kernel.release(made.process.id()), Err(Errno::ESRCH));
    // A dropped gate opens nothing.
    let gate = Arc::new(Gate::new(Arc::clone(&made.thread)));
    world.kernel.hold(made.process.id(), Arc::clone(&gate));
    assert!(world.kernel.drop_gate(made.process.id()));
    assert!(!gate.wait(world.kernel.host(), &made.process));
}

#[test]
fn a_good_filter_is_installed() {
    let world = World::new();
    // `RET ALLOW`: the thread takes filter mode with every "filter allows" flag.
    let allow = SpawnRequest {
        seccomp: Some((vec![0x06, 0, 0, 0, 0, 0, 0xff, 0x7f], false)),
        ..request("/bin/sh")
    };
    let made = world
        .made_with(&allow)
        .unwrap_or_else(|e| panic!("a spawn with a filter: {e}"));
    assert_eq!(
        made.thread.work() & crate::task::thread::WORK_SECCOMP_MASK,
        crate::task::thread::SECCOMP_FILTER
    );
    assert_eq!(made.thread.filter_allows(), (true, true, true));
    assert_eq!(
        made.thread.proc.filter.lock().as_ref().map(|f| f.count()),
        Some(1)
    );
}

#[test]
fn a_running_jobs_space_is_held_by_its_context_alone() {
    use crate::platform::{Exit, SpaceCore};
    use crate::signals::{SIGKILL, SigInfo, send_process};
    use crate::testhost::mm::{Image, static_program};
    let world = World::new();
    world.host.set_spawn(SpawnMode::Threads);
    world
        .host
        .add_image(b"/bin/prog", Image::of(static_program()));
    // The program parks in pause: its first call is scripted on the newest space before the job
    // runs.
    let host = Arc::clone(&world.host);
    world.host.on_next_spawn(move || {
        if let Some(space) = host.spaces().last() {
            space.script_exits([Ok(Exit::Syscall {
                nr: u64::from(crate::sys::nr::PAUSE),
            })]);
        }
    });
    let pid = spawn_within_10s(&world, request("/bin/prog"));
    assert_eq!(pid, Ok(2));
    assert_eq!(world.host.spaces().len(), 1);
    let pid = 2;
    let thread = world.kernel.table.lock().thread(pid).cloned();
    let thread = thread.unwrap_or_else(|| panic!("no thread {pid}"));
    let process = thread
        .process()
        .unwrap_or_else(|| panic!("no process {pid}"));
    // The run loop puts the space in the thread's slot.
    let mut id = None;
    for _ in 0..10_000 {
        id = thread.space().map(|s| s.id());
        if id.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let id = id.unwrap_or_else(|| panic!("the job never ran"));
    let space = world
        .host
        .spaces()
        .into_iter()
        .find(|s| s.id() == id)
        .unwrap_or_else(|| panic!("no test space {id}"));
    let mut lowest = usize::MAX;
    for _ in 0..16 {
        lowest = lowest.min(Arc::strong_count(&space));
        std::thread::sleep(Duration::from_millis(5));
    }
    // The host's record, this test's copy, the context and the thread's slot: no job's.
    assert_eq!(lowest, 4);
    let _ = send_process(&world.kernel, &process, SigInfo::kernel(SIGKILL), false);
    world.host.join();
}
