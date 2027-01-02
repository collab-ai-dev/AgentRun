use super::*;

#[test]
fn a_cgroup_that_holds_no_process_goes_with_its_command_and_with_what_was_made_below_it() {
    let workload = tempfile::tempdir().unwrap();
    let trees = RunTrees::under(workload.path());
    let place = workload.path().join("run-7");
    std::fs::create_dir_all(place.join("made/below")).unwrap();
    let tree = RunTree {
        dir: place.clone(),
        trees: Arc::clone(&trees),
    };
    assert!(!tree.holds_a_process());
    drop(tree);
    assert!(!place.exists());
    assert!(trees.left.lock().is_empty());
}

#[test]
fn a_cgroup_that_still_holds_a_process_goes_once_it_emptied() {
    let workload = tempfile::tempdir().unwrap();
    let trees = RunTrees::under(workload.path());
    let place = workload.path().join("run-0");
    std::fs::create_dir(&place).unwrap();
    let events = place.join("cgroup.events");
    std::fs::write(&events, "populated 1\nfrozen 0\n").unwrap();
    let tree = RunTree {
        dir: place.clone(),
        trees: Arc::clone(&trees),
    };
    assert!(tree.holds_a_process());
    drop(tree);
    assert!(place.exists());
    assert_eq!(*trees.left.lock(), std::slice::from_ref(&place));
    // The kernel's files go with their directory; here they are files.
    std::fs::remove_file(&events).unwrap();
    // No cgroup hierarchy is here, so the new one has no file to enter by: it leaves nothing.
    assert!(trees.make().is_err());
    assert!(!place.exists());
    assert!(trees.left.lock().is_empty());
    assert_eq!(std::fs::read_dir(workload.path()).unwrap().count(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_wait_for_an_empty_cgroup_ends_with_its_last_process_or_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path().to_path_buf();
    let most = Duration::from_secs(2);
    let began = tokio::time::Instant::now();
    emptied(place.clone(), most).await;
    assert_eq!(began.elapsed(), Duration::ZERO, "nothing is there");
    let events = place.join("cgroup.events");
    std::fs::write(&events, "populated 1\n").unwrap();
    emptied(place.clone(), most).await;
    assert!(began.elapsed() >= most, "the time is over");
    let began = tokio::time::Instant::now();
    let ends = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        std::fs::write(&events, "populated 0\n").unwrap();
    };
    tokio::join!(emptied(place, most), ends);
    assert!(began.elapsed() < Duration::from_millis(400));
}

#[test]
fn a_cgroup_tells_the_time_its_processes_used() {
    let workload = tempfile::tempdir().unwrap();
    let place = workload.path().join("run-0");
    std::fs::create_dir(&place).unwrap();
    let tree = RunTree {
        dir: place.clone(),
        trees: RunTrees::under(workload.path()),
    };
    assert_eq!(tree.cpu_time(), None, "nothing is there");
    let stat = place.join("cpu.stat");
    std::fs::write(&stat, "usage_usec 1250\nuser_usec 1000\nsystem_usec 250\n").unwrap();
    assert_eq!(tree.cpu_time(), Some(Duration::from_micros(1250)));
    std::fs::remove_file(stat).unwrap();
}

/// A cgroup of the kernel's own hierarchy, removed with this.
#[cfg(target_os = "linux")]
struct Workload(PathBuf);

#[cfg(target_os = "linux")]
impl Workload {
    /// None, saying why, where this process may make none.
    fn make() -> Option<Workload> {
        let root = Path::new(crate::cgroup::ROOT);
        if !rustix::process::geteuid().is_root() {
            eprintln!("skipped: a cgroup of its own needs root");
            return None;
        }
        if !root.join("cgroup.controllers").exists() {
            eprintln!("skipped: no cgroup v2 is mounted at {}", root.display());
            return None;
        }
        let place = root.join(format!("agentrun-runs-{}", std::process::id()));
        std::fs::create_dir(&place).unwrap();
        Some(Workload(place))
    }
}

#[cfg(target_os = "linux")]
impl Drop for Workload {
    fn drop(&mut self) {
        let _ = std::fs::write(self.0.join("cgroup.kill"), "1");
        for _ in 0..200 {
            if remove(&self.0) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Only the kernel's hierarchy holds a process and ends it with its group.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn in_a_cgroup_of_its_own_a_command_ends_with_what_began_a_session() {
    use agentrun_agent_core::{LaunchKind, LaunchSpec, Signal, WholeTree};
    use tokio::io::AsyncReadExt as _;

    let Some(workload) = Workload::make() else {
        return;
    };
    let launcher = crate::spawn::Launcher {
        users: Arc::new(crate::users::UserFiles::of_guest()),
        privileged: true,
        oom: Arc::default(),
        trees: Some(RunTrees::under(&workload.0)),
        bubblewrap: std::path::PathBuf::new(),
        workspaces: None,
    };
    let births = crate::spawn::Births::start().unwrap();
    // The shell waits for its input, or ends at once; the daemon is of no group and no session of
    // it. A wait for the daemon's line keeps the shell from ending before the daemon left, and the
    // shell waits for no more: the daemon is no member of the pipeline.
    let daemon =
        "{ setsid sh -c 'echo $$; exec sleep 300 < /dev/null > /dev/null 2>&1' & } | head -n 1";
    for (then, asked, leader_first) in [
        ("read line", WholeTree::Preferred, false),
        ("read line", WholeTree::Required, false),
        (":", WholeTree::Required, true),
        (":", WholeTree::Unasked, true),
    ] {
        let whole_tree = asked != WholeTree::Unasked;
        let spec = LaunchSpec {
            kind: LaunchKind::Pipes,
            argv: ["/bin/sh", "-c", &format!("{daemon}; {then}")]
                .map(str::to_owned)
                .to_vec(),
            env: Vec::new(),
            cwd: Some("/".to_owned()),
            run_as: None,
            confinement: None,
            oom_score_adj: None,
            whole_tree: asked,
        };
        let case = format!("`{then}`, {asked:?}");
        let mut process = crate::spawn::start(&births, &launcher, None, spec)
            .await
            .unwrap();
        let mut line = Vec::new();
        let (_, stdout) = &mut process.outputs[0];
        while line.last() != Some(&b'\n') {
            let byte = tokio::time::timeout(Duration::from_secs(10), stdout.read_u8());
            line.push(byte.await.unwrap().unwrap());
        }
        let daemon = String::from_utf8(line).unwrap().trim().to_owned();
        let runs = || {
            std::fs::read_to_string(format!("/proc/{daemon}/stat"))
                .is_ok_and(|stat| !stat.rsplit_once(')').unwrap().1.starts_with(" Z"))
        };
        assert!(runs(), "{case}");
        let trees = || {
            let entries = std::fs::read_dir(&workload.0).unwrap().flatten();
            entries
                .filter(|entry| entry.path().is_dir())
                .collect::<Vec<_>>()
                .len()
        };
        assert_eq!(trees(), usize::from(whole_tree), "{case}");
        if !leader_first {
            process.control.signal(Signal::Kill).unwrap();
        }
        tokio::time::timeout(Duration::from_secs(10), process.control.exited())
            .await
            .unwrap();
        let used = process.control.cpu_time();
        assert_eq!(used.is_some(), whole_tree, "{case}: {used:?}");
        process.control.reap();
        if leader_first {
            assert!(runs(), "{case}: nothing ends because its parent ended");
            assert_eq!(process.control.end_left(), whole_tree, "{case}");
        }
        process.control.emptied(Duration::from_secs(10)).await;
        if whole_tree {
            assert!(!runs(), "{case}");
        } else {
            assert!(runs(), "{case}: no kill of its command reaches it");
            let pid = rustix::process::Pid::from_raw(daemon.parse().unwrap()).unwrap();
            rustix::process::kill_process(pid, rustix::process::Signal::KILL).unwrap();
        }
        drop(process);
        assert_eq!(trees(), 0, "{case}");
    }
}

/// What its processes used is counted by the kernel's hierarchy alone.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn in_a_cgroup_of_its_own_a_command_s_time_holds_what_its_children_used() {
    use agentrun_agent_core::{LaunchKind, LaunchSpec, WholeTree};

    let Some(workload) = Workload::make() else {
        return;
    };
    let launcher = crate::spawn::Launcher {
        users: Arc::new(crate::users::UserFiles::of_guest()),
        privileged: true,
        oom: Arc::default(),
        trees: Some(RunTrees::under(&workload.0)),
        bubblewrap: std::path::PathBuf::new(),
        workspaces: None,
    };
    let births = crate::spawn::Births::start().unwrap();
    // The child counts, and the shell that started it does nothing but wait for it.
    let counts = "sh -c 'i=0; while [ $i -lt 200000 ]; do i=$((i+1)); done'; times";
    let spec = LaunchSpec {
        kind: LaunchKind::Pipes,
        argv: ["/bin/sh", "-c", counts].map(str::to_owned).to_vec(),
        env: Vec::new(),
        cwd: Some("/".to_owned()),
        run_as: None,
        confinement: None,
        oom_score_adj: None,
        whole_tree: WholeTree::Required,
    };
    let process = crate::spawn::start(&births, &launcher, None, spec)
        .await
        .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(60), process.control.exited());
    assert_eq!(ended.await.unwrap().code, 0);
    let used = process.control.cpu_time().unwrap();
    assert!(
        (Duration::from_millis(10)..Duration::from_secs(60)).contains(&used),
        "{used:?}"
    );
    process.control.reap();
    assert_eq!(process.control.cpu_time(), None, "its cgroup went with it");
}

/// A command that must be held together does not start where it cannot be, and one that would
/// rather be starts all the same.
#[tokio::test]
async fn where_no_cgroup_can_be_made_or_entered_only_a_command_that_needs_one_is_refused() {
    use agentrun_agent_core::{LaunchKind, LaunchSpec, WholeTree};

    let workload = tempfile::tempdir().unwrap();
    let births = crate::spawn::Births::start().unwrap();
    for trees in [None, Some(RunTrees::under(workload.path()))] {
        let case = trees.is_some();
        let launcher = crate::spawn::Launcher {
            users: Arc::new(crate::users::UserFiles::of_guest()),
            privileged: false,
            oom: Arc::default(),
            trees,
            bubblewrap: std::path::PathBuf::new(),
            workspaces: None,
        };
        let start = |whole_tree| {
            let spec = LaunchSpec {
                kind: LaunchKind::Pipes,
                argv: vec!["/bin/sh".to_owned(), "-c".to_owned(), ":".to_owned()],
                env: Vec::new(),
                cwd: Some("/".to_owned()),
                run_as: None,
                confinement: None,
                oom_score_adj: None,
                whole_tree,
            };
            crate::spawn::start(&births, &launcher, None, spec)
        };
        let refused = start(WholeTree::Required).await.unwrap_err().error;
        assert_eq!(
            refused.code,
            agentrun_guest_wire::AgentErrorCode::Unsupported,
            "{case}: {refused:?}"
        );
        assert!(refused.message.contains("together"), "{}", refused.message);
        let process = start(WholeTree::Preferred).await.unwrap();
        assert_eq!(process.control.exited().await.code, 0, "{case}");
        assert_eq!(process.control.cpu_time(), None, "{case}");
        process.control.reap();
    }
}
