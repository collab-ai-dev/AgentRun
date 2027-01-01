#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn host() -> KernelHost {
    KernelHost {
        binary: PathBuf::from("/nonexistent/agentrun-sentry"),
        tree: PathBuf::from("/"),
    }
}

/// A group of two processes ends: its leader is reaped here, its other member by its parent
/// once the leader died, and the wait ends only when the group has no member left.
#[test]
fn an_ended_sentrys_group_is_killed_reaped_and_waited_for() {
    let host = host();
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "sleep 30 & exec sleep 30"])
        .stdin(Stdio::null())
        .process_group(0);
    let mut child = command.spawn().unwrap();
    let pid = i32::try_from(child.id()).unwrap();
    host.stop(pid);
    let group = Pid::from_raw(pid).unwrap();
    assert!(rustix::process::test_kill_process_group(group).is_err());
    // The stop reaped the sentry: a wait finds no child.
    assert!(child.wait().is_err());
}

/// The status is the one it ended with by itself, and it is still to be reaped; one that runs on
/// has none.
#[test]
fn a_sentry_that_ended_by_itself_has_its_status() {
    let host = host();
    for (script, status, most) in [
        ("exit 134", Some(134), 20_000),
        ("kill -SEGV $$", Some(139), 20_000),
        ("exec sleep 30", None, 20),
    ] {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdin(Stdio::null())
            .process_group(0);
        let mut child = command.spawn().unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        for _ in 0..2 {
            let ended = host.ended(pid, Duration::from_millis(most));
            assert_eq!(ended, status, "{script}");
        }
        host.stop(pid);
        assert!(child.wait().is_err(), "the stop reaped it: {script}");
    }
    assert_eq!(host.ended(1, Duration::from_secs(20)), None, "no child");
}

#[test]
fn a_cleared_directory_loses_what_is_empty_and_keeps_what_is_not() {
    let host = host();
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("1");
    for sub in ["stage", "root", "mounts"] {
        std::fs::create_dir_all(empty.join(sub)).unwrap();
    }
    std::fs::write(empty.join("control.sock"), "").unwrap();
    host.clear(&empty);
    assert!(!empty.exists());
    let kept = dir.path().join("2");
    std::fs::create_dir_all(kept.join("root/left")).unwrap();
    host.clear(&kept);
    // A directory is never emptied.
    assert!(kept.join("root/left").is_dir());
}

/// Runs `test` on a thread in a mount namespace of its own, every mount private, so nothing it
/// mounts reaches the host's namespace; with no root it is skipped.
fn in_a_mount_namespace(test: impl FnOnce() + Send + 'static) {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a mount namespace of its own needs root");
        return;
    }
    let joined = std::thread::spawn(move || {
        #[allow(unsafe_code)]
        // SAFETY: only the mount namespace is unshared, never the descriptor table, so no thread
        // observes descriptors of another table.
        unsafe { rustix::thread::unshare_unsafe(rustix::thread::UnshareFlags::NEWNS) }.unwrap();
        rustix::mount::mount_change(
            "/",
            MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
        )
        .unwrap();
        test();
    })
    .join();
    if let Err(panic) = joined {
        std::panic::resume_unwind(panic);
    }
}

fn tmpfs(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    rustix::mount::mount("tmpfs", path, "tmpfs", MountFlags::empty(), c"size=1m").unwrap();
}

/// The options of the mount at `point` in this thread's namespace.
fn options_at(point: &Path) -> Vec<String> {
    let table = std::fs::read_to_string("/proc/thread-self/mountinfo").unwrap();
    crate::mounts::parse_mountinfo(&table)
        .into_iter()
        .rev()
        .find(|line| Path::new(&line.point) == point)
        .map(|line| line.options)
        .unwrap_or_default()
}

// Binds, remounts and moves need root and a namespace of the test's own.
#[test]
fn a_bind_of_the_view_takes_its_flags_below_the_bind_point_in_a_mount_namespace() {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().to_path_buf();
    in_a_mount_namespace(move || {
        // The run directory's private tmpfs, the tree with a mount, and an agent's directory.
        tmpfs(&root);
        rustix::mount::mount_change(&root, MountPropagationFlags::PRIVATE).unwrap();
        let tree = root.join("tree");
        tmpfs(&tree);
        tmpfs(&tree.join("data"));
        std::fs::write(tree.join("data/file"), b"tenant's").unwrap();
        tmpfs(&root.join("outside"));
        std::fs::write(root.join("outside/file"), b"agent's").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), tree.join("escape")).unwrap();
        let dir = root.join("1");
        std::fs::create_dir_all(dir.join("stage")).unwrap();
        tmpfs(&dir.join("mounts"));
        rustix::mount::mount_change(dir.join("mounts"), MountPropagationFlags::SHARED).unwrap();
        let host = KernelHost {
            tree: tree.clone(),
            ..host()
        };

        let flags = BindFlags {
            read_only: true,
            noexec: true,
            ..BindFlags::default()
        };
        host.bind(&dir, "m1", "/data", flags).unwrap();
        let below = dir.join("mounts/m1");
        assert_eq!(std::fs::read(below.join("file")).unwrap(), b"tenant's");
        assert!(!dir.join("stage/m1").exists());
        let options = options_at(&below);
        for option in ["ro", "nodev", "nosuid", "noexec"] {
            assert!(options.iter().any(|held| held == option), "{options:?}");
        }
        assert!(std::fs::write(below.join("new"), b"").is_err(), "read-only");

        // A file held open keeps a strict unmount busy; once closed the bind goes.
        let held = std::fs::File::open(below.join("file")).unwrap();
        assert_eq!(host.unbind(&dir, "m1", true), Err(Unbound::Busy));
        assert!(below.join("file").exists());
        drop(held);
        host.unbind(&dir, "m1", true).unwrap();
        assert!(!below.exists());

        // A detached unbind does not mind a holder; a bind that is not mounted is unbound.
        host.bind(&dir, "m2", "/data", BindFlags::default())
            .unwrap();
        let held = std::fs::File::open(dir.join("mounts/m2/file")).unwrap();
        host.unbind(&dir, "m2", false).unwrap();
        drop(held);
        host.unbind(&dir, "m9", true).unwrap();

        // A link the tenant made does not lead the bind out of the tree.
        assert!(
            host.bind(&dir, "m3", "/escape", BindFlags::default())
                .is_err()
        );
        assert!(!dir.join("stage/m3").exists());
        assert!(!dir.join("mounts/m3").exists());
    });
}
