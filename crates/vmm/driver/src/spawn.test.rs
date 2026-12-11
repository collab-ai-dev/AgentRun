use std::os::unix::net::UnixListener;

use super::*;

#[test]
fn the_poll_schedule_doubles_from_50_us_to_2_ms() {
    let schedule: Vec<Duration> = PollSchedule::default().take(8).collect();
    assert_eq!(schedule[0], Duration::from_micros(50));
    assert_eq!(schedule[1], Duration::from_micros(100));
    assert_eq!(schedule[5], Duration::from_micros(1600));
    assert_eq!(schedule[6], Duration::from_millis(2));
    assert_eq!(schedule[7], Duration::from_millis(2));
}

#[test]
fn a_listening_socket_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let binder = {
        let path = path.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            let listener = UnixListener::bind(&path).unwrap();
            listener.accept().unwrap();
        })
    };
    let stream = wait_for_api_socket(&path, Instant::now(), Duration::from_secs(5), None, || None);
    assert!(stream.is_ok());
    binder.join().unwrap();
}

#[test]
fn an_exit_fails_the_wait_at_once_and_a_timeout_after_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let started = Instant::now();
    let error = wait_for_api_socket(&path, started, Duration::from_secs(30), None, || {
        Some(ExitStatus::Exited(1))
    })
    .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(error.to_string().contains("exited with 1"), "{error}");
    assert_eq!(error.disposition(), agentrun_error::Disposition::NotApplied);

    let started = Instant::now();
    let error =
        wait_for_api_socket(&path, started, Duration::from_millis(30), None, || None).unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(30));
    assert!(
        error.to_string().contains("did not listen within 30 ms"),
        "{error}"
    );
    let waited = agentrun_error::ErrorExt::retry_after(&error).unwrap();
    assert!(waited >= Duration::from_millis(30));
}

/// Linux only: the exit descriptor and the inotify watch the wait sleeps on exist only there.
#[cfg(target_os = "linux")]
#[test]
fn the_exit_descriptor_and_the_bind_wake_the_wait() {
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixStream as Pair;

    // Part 1: a descriptor that turns readable stands in for the pidfd of a process that exits.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.sock");
    let (exit, peer) = Pair::pair().unwrap();
    let dropper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        drop(peer);
    });
    let started = Instant::now();
    let error = wait_for_api_socket(
        &path,
        started,
        Duration::from_secs(30),
        Some(exit.as_fd()),
        || None,
    )
    .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        error
            .to_string()
            .contains("exited before its socket listened"),
        "{error}"
    );
    dropper.join().unwrap();

    // Part 2: with a quiet exit descriptor, a bind wakes the wait.
    let path = dir.path().join("api-2.sock");
    let (quiet, _held) = Pair::pair().unwrap();
    let binder = {
        let path = path.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            let listener = UnixListener::bind(&path).unwrap();
            listener.accept().unwrap();
        })
    };
    let started = Instant::now();
    let stream = wait_for_api_socket(
        &path,
        started,
        Duration::from_secs(30),
        Some(quiet.as_fd()),
        || None,
    );
    assert!(stream.is_ok());
    assert!(started.elapsed() < Duration::from_secs(5));
    binder.join().unwrap();
}

#[test]
fn diagnostics_render_on_one_line_and_join_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("vmm.log");
    std::fs::write(&log, "booting\npanic: no kvm\n").unwrap();
    // An empty `/proc`: the host's own pressure files would come before the log.
    let proc = tempfile::tempdir().unwrap();
    let diagnostics = SpawnDiagnostics::collect_under(proc.path(), u32::MAX, None, Some(&log));
    let rendered = diagnostics.render();
    assert!(
        rendered.contains("vmm.log=booting panic: no kvm"),
        "{rendered}"
    );
    let error = spawn_wait_error(
        crate::pool::spawn_wait_failed(Duration::from_millis(5), "no socket"),
        &diagnostics,
    );
    assert!(error.to_string().contains("no socket [vmm.log="), "{error}");
    assert!(agentrun_error::ErrorExt::retry_after(&error).is_some());
}

/// A failed wait reads a fake `/proc` and cgroup leaf: each process file, at most 8 threads
/// with their stacks, the leaf's counters, the host's pressure and the log's end, each bounded.
#[test]
fn diagnostics_read_a_process_its_threads_its_leaf_and_the_pressure() {
    let proc = tempfile::tempdir().unwrap();
    let pid = 4242u32;
    let dir = proc.path().join(pid.to_string());
    std::fs::create_dir_all(dir.join("task")).unwrap();
    std::fs::write(dir.join("stat"), "4242 (firecracker) S 1\n").unwrap();
    std::fs::write(dir.join("wchan"), "do_epoll_wait").unwrap();
    std::fs::write(dir.join("status"), "x".repeat(4096)).unwrap();
    for tid in 0..12u32 {
        let task = dir.join("task").join((pid + tid).to_string());
        std::fs::create_dir(&task).unwrap();
        std::fs::write(
            task.join("stat"),
            format!("{} (fc_vcpu {tid}) R\n", pid + tid),
        )
        .unwrap();
        std::fs::write(task.join("stack"), "[<0>] kvm_vcpu_block\n").unwrap();
    }
    std::fs::create_dir(proc.path().join("pressure")).unwrap();
    std::fs::write(
        proc.path().join("pressure/memory"),
        "some avg10=1.00 avg60=0.50 avg300=0.10 total=10\n",
    )
    .unwrap();
    let leaf = tempfile::tempdir().unwrap();
    std::fs::write(leaf.path().join("memory.events"), "oom 0\noom_kill 1\n").unwrap();
    let log = leaf.path().join("vmm.log");
    std::fs::write(&log, "y".repeat(8 << 10)).unwrap();

    let found = SpawnDiagnostics::collect_under(proc.path(), pid, Some(leaf.path()), Some(&log));
    let sources: Vec<&str> = found.entries.iter().map(|(s, _)| s.as_str()).collect();
    for source in [
        "proc.stat",
        "proc.wchan",
        "proc.status",
        "leaf.memory.events",
    ] {
        assert!(
            sources.contains(&source),
            "{source} missing from {sources:?}"
        );
    }
    // A file that is not there, or a pressure the host does not keep, records nothing.
    assert!(!sources.contains(&"proc.schedstat"));
    assert!(!sources.contains(&"leaf.cpu.stat"));
    assert!(!sources.contains(&"pressure.cpu"));
    assert!(sources.contains(&"pressure.memory"));
    let threads = sources.iter().filter(|s| s.ends_with(".stack")).count();
    assert_eq!(threads, DIAGNOSTIC_THREADS);
    let text = |source: &str| {
        found
            .entries
            .iter()
            .find(|(s, _)| s == source)
            .map(|(_, t)| t.clone())
            .unwrap()
    };
    assert_eq!(text("proc.status").len() as u64, DIAGNOSTIC_READ_BYTES);
    assert_eq!(text("vmm.log").len() as u64, DIAGNOSTIC_LOG_BYTES);
    assert!(
        found
            .render()
            .contains("leaf.memory.events=oom 0 oom_kill 1")
    );
}

/// The Linux collection reads this process's own `/proc` entries.
#[cfg(target_os = "linux")]
#[test]
fn diagnostics_read_the_process_on_linux() {
    let diagnostics = SpawnDiagnostics::collect(std::process::id(), None, None);
    assert!(
        diagnostics
            .entries
            .iter()
            .any(|(source, _)| source == "proc.stat")
    );
    assert!(
        diagnostics
            .entries
            .iter()
            .any(|(source, _)| source.starts_with("task."))
    );
}
