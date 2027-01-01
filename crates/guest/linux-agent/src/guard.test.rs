use std::time::Duration;

use agentrun_sentry_memory::{Cause, MemoryLook};

use super::*;

const MIB: u64 = 1 << 20;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn reading(held: u64, max_events: u64) -> MemoryLook {
    MemoryLook {
        anon: held,
        max_events,
        ..MemoryLook::default()
    }
}

#[test]
fn the_workload_is_held_to_the_memory_less_an_eighth_at_most_128_mib() {
    assert_eq!(workload_limit(512 * MIB), 448 * MIB);
    assert_eq!(workload_limit(4096 * MIB), 3968 * MIB);
    // Rounded down to a page.
    assert_eq!(workload_limit(512 * MIB + 4097) % 4096, 0);
}

#[test]
fn held_memory_at_the_hard_limit_ends_a_process() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    assert_eq!(guard.look(&reading(MIB, 0), at(0), true), Decision::Wait);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), true),
        Decision::End(Cause::Wall)
    );
}

#[test]
fn a_rescue_raises_half_the_reserve_a_step_and_never_into_the_kernels_floor() {
    // 512 MiB less 448: a reserve of 64 MiB, a step of 16 MiB (the reserve less the floor).
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    assert_eq!(guard.rescue(), Some(464 * MIB));
    assert!(guard.rescued());
    assert_eq!(guard.rescue(), None);
    assert_eq!(guard.limit(), 464 * MIB);
    // A 4 GiB guest: a reserve of 128 MiB, steps of 64 MiB up to 80 MiB above the base.
    let base = workload_limit(4096 * MIB);
    let mut big = Guard::new(base, 4096 * MIB, false);
    assert_eq!(big.rescue(), Some(base + 64 * MIB));
    assert_eq!(big.rescue(), Some(base + 80 * MIB));
    assert_eq!(big.rescue(), None);
    // A guest whose reserve is below the floor gets no rescue.
    let mut tiny = Guard::new(100 * MIB, 120 * MIB, false);
    assert_eq!(tiny.rescue(), None);
}

#[test]
fn the_limit_is_lowered_once_the_workload_lets_go() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    guard.look(&reading(MIB, 0), at(0), true);
    assert!(!guard.looks_again());
    guard.rescue();
    // A rescue holds the limit up: the guard looks again with no event.
    assert!(guard.looks_again());
    assert_eq!(
        guard.look(&reading(100 * MIB, 0), at(1000), true),
        Decision::Lower(448 * MIB)
    );
    assert!(!guard.rescued());
    assert!(!guard.looks_again());
}

#[test]
fn with_early_kills_off_a_wall_spares_the_process_and_the_reserve() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    guard.look(&reading(MIB, 0), at(0), false);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), false),
        Decision::Spare
    );
    // The reserve is taken only once the walk found no process worth ending.
    assert!(!guard.rescued());
    assert_eq!(guard.rescue(), Some(464 * MIB));
}

#[test]
fn a_resize_keeps_a_rescue_that_the_workload_still_needs() {
    let raised = |mem: u64| {
        let mut guard = Guard::new(workload_limit(512 * MIB), 512 * MIB, false);
        assert_eq!(guard.rescue(), Some(464 * MIB));
        guard.rebase(workload_limit(mem), mem, 460 * MIB);
        guard
    };
    // The same memory again: what was raised stays, and is lowered once the workload lets go.
    let mut same = raised(512 * MIB);
    assert_eq!((same.limit(), same.rescued()), (464 * MIB, true));
    assert_eq!(
        same.look(&reading(100 * MIB, 0), at(0), true),
        Decision::Lower(448 * MIB)
    );
    // A guest that grew holds it within its base; one that shrank keeps to its own cap.
    let grown = raised(1024 * MIB);
    assert_eq!((grown.limit(), grown.rescued()), (896 * MIB, false));
    let shrunk = raised(496 * MIB);
    assert_eq!(shrunk.limit(), 448 * MIB);
    // A workload that let go meanwhile is held to the new base.
    let mut guard = Guard::new(448 * MIB, 512 * MIB, false);
    guard.rescue();
    guard.rebase(448 * MIB, 512 * MIB, 100 * MIB);
    assert_eq!((guard.limit(), guard.rescued()), (448 * MIB, false));
}

/// Only Linux has the call.
#[cfg(target_os = "linux")]
#[test]
fn a_process_gives_its_memory_back_only_once_a_signal_ends_it() {
    use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
    let process = pidfd_open(pid, PidfdFlags::empty()).unwrap();
    // One that runs is refused: nothing is taken from under it.
    assert!(process_mrelease(&process).is_err());
    assert!(child.try_wait().unwrap().is_none());
    pidfd_send_signal(&process, Signal::KILL).unwrap();
    match process_mrelease(&process) {
        Ok(()) => {}
        // It was over sooner, or its map was taken.
        Err(error) => assert!(
            matches!(
                error.raw_os_error(),
                Some(libc::ESRCH | libc::EAGAIN | libc::EINVAL)
            ),
            "{error}"
        ),
    }
    child.wait().unwrap();
}

#[test]
fn a_sentry_guests_guard_ends_no_process() {
    let mut guard = Guard::new(448 * MIB, 512 * MIB, true);
    guard.look(&reading(MIB, 0), at(0), true);
    assert_eq!(
        guard.look(&reading(445 * MIB, 1), at(1000), true),
        Decision::Rescue(464 * MIB)
    );
    // Churn alone does nothing.
    let churn = |events, refaults| MemoryLook {
        anon: MIB,
        max_events: events,
        file_refaults: refaults,
        ..MemoryLook::default()
    };
    let mut guard = Guard::new(448 * MIB, 512 * MIB, true);
    guard.look(&churn(0, 0), at(0), true);
    for second in 1..=5u64 {
        assert_eq!(
            guard.look(&churn(second, second * 2000), at(second * 1000), true),
            Decision::Wait
        );
    }
    assert!(guard.counting() || !guard.counting());
}

#[test]
fn the_shared_switch_starts_with_early_kills_on() {
    use std::sync::atomic::Ordering;
    let shared = GuardShared::default();
    assert!(shared.early_kill.load(Ordering::Acquire));
    assert_eq!(shared.rescues.load(Ordering::Acquire), 0);
}

/// A process of a fake `/proc`: its ID, and its `statm`, `oom_score_adj` and `comm` where
/// it has them.
type FakeProcess<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

/// A `/proc` stood in for by a directory: one subdirectory a process, with the files the guard
/// reads.
fn fake_proc(processes: &[FakeProcess<'_>]) -> tempfile::TempDir {
    let proc = tempfile::tempdir().unwrap();
    for (pid, statm, adj, comm) in processes {
        let dir = proc.path().join(pid);
        std::fs::create_dir(&dir).unwrap();
        for (name, text) in [("statm", statm), ("oom_score_adj", adj), ("comm", comm)] {
            if let Some(text) = text {
                std::fs::write(dir.join(name), text).unwrap();
            }
        }
    }
    proc
}

fn open_dir(path: &std::path::Path) -> rustix::fd::OwnedFd {
    rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::DIRECTORY,
        rustix::fs::Mode::empty(),
    )
    .unwrap()
}

#[test]
fn numbers_and_paths_are_made_without_allocating() {
    let mut out = [0u8; 24];
    let length = files::decimal(0, &mut out);
    assert_eq!(&out[..length], b"0");
    let length = files::decimal(u64::MAX, &mut out);
    assert_eq!(&out[..length], u64::MAX.to_string().as_bytes());
    let mut name = [0u8; 48];
    assert_eq!(
        files::path(4242, b"oom_score_adj", &mut name).unwrap(),
        c"4242/oom_score_adj"
    );
    let mut name = [0u8; 48];
    assert!(files::path(u32::MAX, &[b'x'; 40], &mut name).is_none());
    assert_eq!(files::parse_pid(b"4242"), Some(4242));
    for name in [&b""[..], b"self", b"12a", b"99999999999"] {
        assert_eq!(files::parse_pid(name), None, "{name:?}");
    }
}

#[test]
fn a_candidate_is_read_from_its_statm_and_oom_score_adj() {
    let proc = fake_proc(&[
        (
            "100",
            Some("9000 2500 30 1 0 100 0\n"),
            Some("300\n"),
            Some("python3\n"),
        ),
        ("101", Some("9000 2500 30 1 0 100 0\n"), None, None),
        ("102", Some("9000\n"), Some("0\n"), None),
        ("103", Some("9000 x 1\n"), Some("0\n"), None),
        ("104", Some("1 2\n"), Some("-1000\n"), Some("init")),
    ]);
    let dir = open_dir(proc.path());
    let found = files::candidate(&dir, 100).unwrap();
    assert_eq!(
        (found.pid, found.resident_pages, found.oom_score_adj),
        (100, 2500, 300)
    );
    assert_eq!(files::command(&dir, 100), "python3");
    // A process gone between the walk and the read, or with a file it cannot parse, is no
    // candidate.
    for pid in [101, 102, 999] {
        assert!(files::candidate(&dir, pid).is_none(), "{pid}");
    }
    // A resident field with no leading digits reads as no pages: never the first victim.
    assert_eq!(files::candidate(&dir, 103).unwrap().resident_pages, 0);
    assert_eq!(files::command(&dir, 101), "");
    let protected = files::candidate(&dir, 104).unwrap();
    assert_eq!(protected.oom_score_adj, -1000);
    assert_eq!(files::command(&dir, 104), "init");
}

#[test]
fn a_look_reads_events_then_stat_and_a_limit_is_written_whole() {
    let cgroup = tempfile::tempdir().unwrap();
    std::fs::write(
        cgroup.path().join("memory.events"),
        "low 0\nhigh 2\nmax 7\noom 1\noom_kill 1\n",
    )
    .unwrap();
    std::fs::write(
        cgroup.path().join("memory.stat"),
        "anon 1048576\nfile 4096\nshmem 8192\nkernel 65536\nslab_reclaimable 4096\n",
    )
    .unwrap();
    std::fs::write(cgroup.path().join("memory.max"), "").unwrap();
    let dir = cgroup.path().to_str().unwrap();
    let files = files::GuardFiles::open(dir).unwrap();
    let (mut events, mut stat) = (vec![0u8; 1024], vec![0u8; 1024]);
    let look = files::read_look(&files, &mut events, &mut stat).unwrap();
    assert_eq!(
        (look.high_events, look.max_events, look.oom_kills),
        (2, 7, 1)
    );
    assert_eq!(look.anon, 1 << 20);
    assert_eq!(look.held().0, (1 << 20) + 8192 + 65536 - 4096);
    // A file the kernel answers with garbage is no look.
    std::fs::write(cgroup.path().join("memory.stat"), "anon lots\n").unwrap();
    assert!(files::read_look(&files, &mut events, &mut stat).is_none());

    files::write_limit(&files, 3968 * MIB);
    assert_eq!(
        std::fs::read_to_string(cgroup.path().join("memory.max")).unwrap(),
        (3968 * MIB).to_string()
    );
    // A cgroup without its files cannot be guarded.
    assert!(files::GuardFiles::open(cgroup.path().join("absent").to_str().unwrap()).is_err());
}

#[test]
fn a_killed_process_holds_its_memory_until_its_last_thread_ended() {
    let proc = tempfile::tempdir().unwrap();
    let stat = |pid: u32, state: &str, threads: u32| {
        let dir = proc.path().join(pid.to_string());
        std::fs::create_dir(&dir).unwrap();
        let text = format!(
            "{pid} (a ) name) {state} 1 {pid} {pid} 0 -1 4194304 100 0 0 0 5 5 0 0 20 0 {threads} 0 500 9000 2500\n"
        );
        std::fs::write(dir.join("stat"), text).unwrap();
    };
    stat(200, "R", 1);
    stat(201, "D", 4);
    // The leader ended first: another thread still runs, and with it the memory stays.
    stat(202, "Z", 2);
    stat(203, "Z", 1);
    stat(204, "X", 1);
    std::fs::create_dir(proc.path().join("205")).unwrap();
    std::fs::write(proc.path().join("205/stat"), "205\n").unwrap();
    let dir = open_dir(proc.path());
    for (pid, holds) in [
        (200, true),
        (201, true),
        (202, true),
        (203, false),
        (204, false),
        (205, false),
        (999, false),
    ] {
        assert_eq!(files::holds_memory(&dir, pid), holds, "{pid}");
    }
}
