use super::*;

#[test]
fn cgroup_fields_are_read_by_name() {
    let stat = "usage_usec 1200\nuser_usec 800\nsystem_usec 400\n";
    assert_eq!(field(stat, "usage_usec"), Some(1200));
    assert_eq!(field(stat, "nr_periods"), None);
    let events = "low 0\nhigh 0\nmax 3\noom 1\noom_kill 2\n";
    assert_eq!(field(events, "oom_kill"), Some(2));
}

#[test]
fn the_ruleset_attribute_grows_with_the_abi() {
    assert_eq!(attr_size(3), 8);
    assert_eq!(attr_size(4), 16);
    assert_eq!(attr_size(5), 16);
    assert_eq!(attr_size(6), 24);
    assert_eq!(std::mem::size_of::<RulesetAttr>(), 24);
    assert_eq!(std::mem::size_of::<PathBeneathAttr>(), 12);
}

/// Recurses `depth` frames of 4 KiB each, so a callback needs far more than a small thread stack.
#[inline(never)]
fn deep(depth: usize) -> usize {
    let frame = std::hint::black_box([1_u8; 4096]);
    if depth == 0 {
        return usize::from(frame[0]);
    }
    deep(depth - 1) + usize::from(std::hint::black_box(frame)[4095])
}

#[test]
fn an_exit_runs_a_deep_callback_on_the_runtime() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_io()
        .build()
        .unwrap();
    let child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let pid = child.id();
    drop(child);
    let process = LinuxProcess::bind(pid, None, true, runtime.handle()).unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    process.exit().on_exit(move |status| {
        let _ = sender.send((status, deep(64)));
    });
    process.kill().unwrap();
    let (status, depth) = receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert_eq!(status, ExitStatus::KILLED);
    assert!(depth > 0);
    assert_eq!(process.exit().status(), Some(ExitStatus::KILLED));
}
