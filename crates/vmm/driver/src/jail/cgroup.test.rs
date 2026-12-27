use agentrun_identity::BackendKind;

use super::*;

#[test]
fn the_tree_is_named_by_the_node_and_its_system_directory() {
    let name = node_group_name("n1", Path::new("/var/lib/agentrun"));
    assert!(name.starts_with("agentrun-n1-"));
    assert_eq!(name.len(), "agentrun-n1-".len() + 8);
    assert_ne!(name, node_group_name("n1", Path::new("/var/lib/other")));
    let tree = CgroupTree::new(
        Path::new(CGROUP_MOUNT),
        "n1",
        Path::new("/var/lib/agentrun"),
    );
    let id = BackendId::new(BackendKind::Firecracker, 1, 2).unwrap();
    let leaf = tree.leaf(id);
    assert_eq!(leaf.path(), tree.vms().join("fc-0000000000000001-2"));
    assert_eq!(leaf.vcpus(), leaf.path().join("vcpus"));
    assert_eq!(
        leaf.vcpu_threads(),
        leaf.path().join("vcpus/cgroup.threads")
    );
    assert_eq!(leaf.memory_max(), leaf.path().join("memory.max"));
    assert!(tree.root().starts_with(CGROUP_MOUNT));
}

#[test]
fn shares_caps_and_limits() {
    assert_eq!(owed_weight(0), 1);
    assert_eq!(owed_weight(2), 200);
    assert_eq!(owed_weight(100), 10_000);
    assert_eq!(owed_weight(u32::MAX), 10_000);
    assert_eq!(cpu_max(3), "300000 100000");
    assert_eq!(
        owed_share(SandboxClass::LatencySensitive, 4),
        CpuShare::Weight(400)
    );
    assert_eq!(owed_share(SandboxClass::BestEffort, 4), CpuShare::Idle);
    let overhead = MemoryOverhead::default();
    // 2048 + 48 + 16 * 2 + 4 * 2 + 128 MiB.
    assert_eq!(
        overhead.memory_max_bytes(2048, 2),
        (2048 + 48 + 32 + 8 + 128) << 20
    );
    // A part of a GiB counts as a whole one.
    assert_eq!(
        overhead.memory_max_bytes(1025, 1),
        (1025 + 48 + 32 + 4 + 128) << 20
    );
}

#[test]
fn a_share_is_due_at_the_answer_or_the_deadline() {
    let now = Instant::now();
    let mut schedule = ShareSchedule::default();
    schedule.claim("a", CpuShare::Weight(200), now);
    schedule.claim("b", CpuShare::Idle, now);
    schedule.claim("c", CpuShare::Weight(100), now);
    assert!(schedule.take_due(now).is_empty());
    schedule.answered(&"a");
    schedule.ended(&"c");
    assert_eq!(schedule.take_due(now), [("a", CpuShare::Weight(200))]);
    assert!(
        schedule
            .take_due(now + Duration::from_millis(1999))
            .is_empty()
    );
    assert_eq!(
        schedule.take_due(now + SHARE_DEADLINE),
        [("b", CpuShare::Idle)]
    );
    assert_eq!(schedule.pending(), 0);
    schedule.adopted("d", CpuShare::Weight(300));
    assert_eq!(schedule.take_due(now), [("d", CpuShare::Weight(300))]);
}

#[test]
fn a_pass_makes_one_leaf_and_removes_one_retired_leaf() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(2);
    pool.retire(10, now, false);
    pool.retire(11, now, true);
    let pass = pool.pass(now);
    assert_eq!(
        pass,
        LeafPass {
            remove: Some(10),
            make: true
        }
    );
    // A make in progress is not planned twice, and the leaf being removed is not tried again.
    assert_eq!(
        pool.pass(now),
        LeafPass {
            remove: None,
            make: false
        }
    );
    pool.made(Some(1), now);
    pool.removed(&10);
    // The killed leaf has 5 s to empty.
    assert_eq!(pool.pass(now).remove, None);
    pool.made(Some(2), now);
    assert_eq!(pool.pass(now + KILLED_LEAF_EMPTY).remove, Some(11));
    assert_eq!(pool.ready(), 2);
    assert!(!pool.pass(now + KILLED_LEAF_EMPTY).make);
    // The oldest ready leaf goes first.
    assert_eq!(pool.take(), Some(1));
}

#[test]
fn a_removal_retries_every_200_ms_up_to_50_times() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(0);
    pool.retire(7, now, false);
    let mut at = now;
    for _ in 0..REMOVAL_ATTEMPTS - 1 {
        assert_eq!(pool.pass(at).remove, Some(7));
        pool.removal_failed(&7, at);
        assert_eq!(pool.pass(at).remove, None);
        at += REMOVAL_RETRY;
    }
    assert_eq!(pool.pass(at).remove, Some(7));
    assert!(pool.removal_failed(&7, at), "the last attempt gives up");
    assert_eq!(pool.retired(), 0);
    assert_eq!(pool.abandoned(), 1);
}

#[test]
fn a_stock_of_none_never_makes_a_leaf() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(0);
    assert!(!pool.pass(now).make);
    assert_eq!(pool.take(), None);
    assert_eq!(pool.next_work(now), None);
}

#[test]
fn a_failed_make_holds_the_next_back_doubling_to_five_seconds() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(1);
    assert!(pool.pass(now).make);
    pool.made(None, now);
    assert!(!pool.pass(now).make);
    assert!(!pool.pass(now + MAKE_HOLD - Duration::from_millis(1)).make);
    let mut at = now + MAKE_HOLD;
    let mut hold = MAKE_HOLD;
    for _ in 0..12 {
        assert!(pool.pass(at).make, "{hold:?}");
        pool.made(None, at);
        hold = (hold * 2).min(MAKE_HOLD_MAX);
        assert_eq!(pool.next_work(at), Some(at + hold));
        at += hold;
    }
    assert_eq!(hold, MAKE_HOLD_MAX);
    // A make that succeeds ends the hold.
    assert!(pool.pass(at).make);
    pool.made(Some(1), at);
    pool.take();
    assert!(pool.pass(at).make);
}

#[test]
fn the_next_work_is_the_next_removal_or_make_and_none_when_full() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(1);
    assert_eq!(pool.next_work(now), Some(now), "a make is due");
    assert!(pool.pass(now).make);
    // A make in flight is not more work.
    assert_eq!(pool.next_work(now), None);
    pool.made(Some(1), now);
    assert_eq!(pool.next_work(now), None);
    pool.retire(9, now, true);
    assert_eq!(pool.next_work(now), Some(now + KILLED_LEAF_EMPTY));
    assert_eq!(pool.pass(now + KILLED_LEAF_EMPTY).remove, Some(9));
    pool.removal_failed(&9, now + KILLED_LEAF_EMPTY);
    assert_eq!(
        pool.next_work(now + KILLED_LEAF_EMPTY),
        Some(now + KILLED_LEAF_EMPTY + REMOVAL_RETRY)
    );
    // A take leaves the stock short: a make is due at once.
    assert_eq!(pool.take(), Some(1));
    assert_eq!(pool.next_work(now), Some(now));
}

#[test]
fn a_drain_hands_back_every_ready_and_retired_leaf_and_makes_no_more() {
    let now = Instant::now();
    let mut pool: LeafPool<u32, u32> = LeafPool::new(2);
    assert!(pool.pass(now).make);
    pool.made(Some(1), now);
    pool.retire(5, now, false);
    pool.retire(6, now, true);
    assert_eq!(pool.pass(now).remove, Some(5));
    let (ready, retired) = pool.drain();
    assert_eq!(ready, [1]);
    assert_eq!(retired, [6, 5]);
    assert_eq!(pool.retired(), 0);
    assert!(!pool.pass(now).make);
    assert_eq!(pool.next_work(now), None);
}

#[test]
fn the_leaves_another_start_left_without_a_run_directory_are_picked() {
    let ours = BackendId::new(BackendKind::Firecracker, 7, 1).unwrap();
    let theirs = BackendId::new(BackendKind::Firecracker, 8, 1).unwrap();
    let adopted = BackendId::new(BackendKind::Firecracker, 8, 2).unwrap();
    let other_kind = BackendId::new(BackendKind::CloudHypervisor, 8, 3).unwrap();
    let names: Vec<String> = [ours, theirs, adopted, other_kind]
        .iter()
        .map(ToString::to_string)
        .chain(["not-a-leaf".to_owned()])
        .collect();
    let left = left_by_others(&names, BackendKind::Firecracker, 7, |id| id == adopted);
    assert_eq!(left, [theirs]);
}

/// A keeper over leaves that are numbers: its makes and removals recorded.
fn keeper(target: usize, fail_removals: bool) -> (Arc<LeafKeeper<u64>>, Arc<Mutex<Vec<u64>>>) {
    let made = Arc::new(std::sync::atomic::AtomicU64::new(1));
    let removed = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&removed);
    let keeper = LeafKeeper::new(
        target,
        Box::new(move || {
            let n = made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok((BackendId::new(BackendKind::Firecracker, 7, n).unwrap(), n))
        }),
        Box::new(move |leaf: &u64| {
            if fail_removals {
                return Err(io::Error::other("busy"));
            }
            log.lock().push(*leaf);
            Ok(())
        }),
    );
    (keeper, removed)
}

#[test]
fn a_keeper_takes_the_oldest_ready_leaf_by_its_backend_id_and_removes_what_retires() {
    let (keeper, removed) = keeper(2, false);
    assert!(keeper.run_pass());
    assert!(keeper.run_pass());
    assert!(!keeper.run_pass(), "the stock is full");
    assert_eq!(keeper.ready(), 2);
    let (id, leaf) = keeper.take().unwrap();
    assert_eq!((id.sequence(), leaf), (1, 1));
    keeper.retire(leaf, false);
    // One pass removes the retired leaf and makes one more.
    assert!(keeper.run_pass());
    assert_eq!(*removed.lock(), [1]);
    assert_eq!(keeper.ready(), 2);
    assert_eq!(keeper.retire_left(vec![40, 41]), 2);
    keeper.run_pass();
    keeper.run_pass();
    assert_eq!(*removed.lock(), [1, 40, 41]);
    keeper.drain();
    assert_eq!(keeper.ready(), 0);
    assert_eq!(removed.lock().len(), 5);
}

#[test]
fn a_keepers_thread_fills_the_stock_and_wakes_on_a_take_and_a_retirement() {
    let (keeper, removed) = keeper(4, false);
    keeper.start("test-leaves").unwrap();
    let until = |what: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < deadline, "the keeper never got there");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    until(&|| keeper.ready() == 4);
    let (_, leaf) = keeper.take().unwrap();
    until(&|| keeper.ready() == 4);
    keeper.retire(leaf, false);
    until(&|| removed.lock().as_slice() == [leaf]);
    keeper.stop();
    keeper.drain();
    assert_eq!(removed.lock().len(), 5);
}

#[test]
fn a_keeper_whose_makes_fail_leaves_the_creates_to_make_their_own() {
    let refuse = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let refused = Arc::clone(&refuse);
    let keeper = LeafKeeper::new(
        1,
        Box::new(move || {
            if refused.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(io::Error::other("cpu.weight refused"));
            }
            Ok((
                BackendId::new(BackendKind::Firecracker, 7, 1).unwrap(),
                1u64,
            ))
        }),
        Box::new(|_: &u64| Ok(())),
    );
    assert!(keeper.run_pass());
    assert_eq!(keeper.take(), None);
    assert_eq!(keeper.failed_makes(), 1);
    // Held back: the next pass does not ask again at once.
    assert!(!keeper.run_pass());
    refuse.store(false, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(MAKE_HOLD + Duration::from_millis(5));
    assert!(keeper.run_pass());
    assert_eq!(keeper.failed_makes(), 0);
    assert!(keeper.take().is_some());
}

#[test]
fn a_removal_of_a_leaf_already_gone_counts_it_removed() {
    let keeper = LeafKeeper::new(
        0,
        Box::new(|| Err(io::Error::other("no make is planned"))),
        Box::new(|_: &u64| Err(io::Error::from(io::ErrorKind::NotFound))),
    );
    keeper.retire(3, false);
    assert!(keeper.run_pass());
    assert_eq!((keeper.retired(), keeper.abandoned()), (0, 0));
}

#[test]
fn a_removal_that_gives_up_is_counted() {
    let mut pool: LeafPool<u32, u32> = LeafPool::new(0);
    let now = Instant::now();
    pool.retire(4, now, false);
    let mut at = now;
    let mut gave_up = 0;
    for _ in 0..REMOVAL_ATTEMPTS {
        assert_eq!(pool.pass(at).remove, Some(4));
        gave_up += usize::from(pool.removal_failed(&4, at));
        at += REMOVAL_RETRY;
    }
    assert_eq!(gave_up, 1, "it gives up once");
    assert_eq!((pool.abandoned(), pool.retired()), (1, 0));
    assert_eq!(pool.pass(at).remove, None);
}

#[test]
fn a_keeper_tries_a_failed_removal_again_only_after_its_retry_interval() {
    let (keeper, _) = keeper(0, true);
    keeper.retire(3, false);
    assert!(keeper.run_pass());
    assert_eq!(keeper.retired(), 1);
    assert_eq!(keeper.abandoned(), 0);
    // Not again within 200 ms.
    assert!(!keeper.run_pass());
}

/// A cgroup v2 mount stood in for by a directory: interface files are plain files the test
/// makes where the kernel would, and a removal first takes away the files the kernel drops with
/// a group's directory.
struct FakeCgroupFs {
    mount: tempfile::TempDir,
}

impl FakeCgroupFs {
    fn new() -> Self {
        FakeCgroupFs {
            mount: tempfile::tempdir().unwrap(),
        }
    }

    fn tree(&self) -> CgroupTree {
        CgroupTree::new(self.mount.path(), "n1", Path::new("/var/lib/agentrun"))
    }

    fn read(&self, path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// The interface files the kernel puts in a new group.
    fn populate(&self, group: &Path) {
        for name in ["memory.max", "memory.current", "cgroup.threads", "cpu.max"] {
            let path = group.join(name);
            if !path.exists() {
                std::fs::write(path, "").unwrap();
            }
        }
    }

    /// Drops a group's interface files, as the kernel's `rmdir` does.
    fn forget_files(&self, group: &Path) {
        for entry in std::fs::read_dir(group).unwrap().flatten() {
            if entry.file_type().unwrap().is_file() {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
    }
}

#[test]
fn the_tree_is_made_with_cpu_and_memory_delegated_down_to_the_leaves() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    let delegated = "+cpu +memory";
    assert_eq!(
        fs.read(&fs.mount.path().join("cgroup.subtree_control")),
        delegated
    );
    assert_eq!(
        fs.read(&tree.root().join("cgroup.subtree_control")),
        delegated
    );
    assert_eq!(
        fs.read(&tree.vms().join("cgroup.subtree_control")),
        delegated
    );
    // A later start keeps what is there.
    tree.make().unwrap();
    tree.write_vms_memory_max(4 << 30).unwrap();
    assert_eq!(fs.read(&tree.vms().join("memory.max")), "4294967296");
    // A process that is no VMM gets a group beside theirs, with a limit of its own.
    for bytes in [1 << 30, 1 << 29] {
        let group = tree.make_beside("mount-server", bytes).unwrap();
        assert_eq!(group, tree.root().join("mount-server"));
        assert_eq!(fs.read(&group.join("memory.max")), bytes.to_string());
    }
    assert!(tree.leaf_names().unwrap().is_empty());
}

#[test]
fn one_more_controller_is_enabled_at_every_level_of_the_tree() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    tree.enable("io").unwrap();
    for group in [fs.mount.path(), tree.root(), &tree.vms()] {
        assert_eq!(fs.read(&group.join("cgroup.subtree_control")), "+io");
    }
}

#[test]
fn a_tree_whose_parent_is_missing_is_refused() {
    let fs = FakeCgroupFs::new();
    let tree = CgroupTree::new(
        &fs.mount.path().join("absent"),
        "n1",
        Path::new("/var/lib/agentrun"),
    );
    assert_eq!(
        tree.make().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

#[test]
fn a_leaf_starts_at_the_start_weight_and_a_resizable_one_has_a_threaded_child() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    let plain = tree.leaf(BackendId::new(BackendKind::Firecracker, 1, 1).unwrap());
    plain.make(false).unwrap();
    assert_eq!(
        fs.read(&plain.path().join("cpu.weight")),
        START_CPU_WEIGHT.to_string()
    );
    assert!(!plain.vcpus().exists());
    assert!(!plain.path().join("cgroup.subtree_control").exists());
    // A leaf is never reused.
    assert_eq!(
        plain.make(false).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );

    let resizable = tree.leaf(BackendId::new(BackendKind::CloudHypervisor, 1, 2).unwrap());
    resizable.make(true).unwrap();
    assert_eq!(
        fs.read(&resizable.path().join("cgroup.subtree_control")),
        "+cpu"
    );
    assert_eq!(fs.read(&resizable.vcpus().join("cgroup.type")), "threaded");
    resizable.write_cpu_max(3).unwrap();
    assert_eq!(fs.read(&resizable.vcpus().join("cpu.max")), "300000 100000");
}

#[test]
fn shares_and_limits_are_written_to_their_files() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    let leaf = tree.leaf(BackendId::new(BackendKind::CloudHypervisor, 1, 3).unwrap());
    leaf.make(true).unwrap();
    fs.populate(leaf.path());
    fs.populate(&leaf.vcpus());

    leaf.write_share(CpuShare::Weight(400)).unwrap();
    assert_eq!(fs.read(&leaf.path().join("cpu.weight")), "400");
    leaf.write_share(CpuShare::Idle).unwrap();
    assert_eq!(fs.read(&leaf.path().join("cpu.idle")), "1");

    // A claim writes through the descriptor opened when the process was made, at offset 0.
    let memory_max = leaf.open_memory_max().unwrap();
    write_memory_max(&memory_max, 512 << 20).unwrap();
    assert_eq!(fs.read(&leaf.memory_max()), "536870912");
    write_memory_max(&memory_max, 256 << 20).unwrap();
    assert_eq!(fs.read(&leaf.memory_max()), "268435456");

    let mut threads = leaf.open_vcpu_threads().unwrap();
    std::io::Write::write_all(&mut threads, b"4242").unwrap();
    assert_eq!(fs.read(&leaf.vcpu_threads()), "4242");
}

#[test]
fn a_leaf_with_no_interface_files_cannot_be_opened_for_a_claim() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    let leaf = tree.leaf(BackendId::new(BackendKind::Firecracker, 1, 4).unwrap());
    leaf.make(false).unwrap();
    // `memory.max` is the kernel's to make; opening for a write never creates it.
    assert_eq!(
        leaf.open_memory_max().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    assert!(leaf.open_vcpu_threads().is_err());
}

#[test]
fn a_removal_takes_the_vcpu_child_first_and_keeps_a_busy_leaf() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    tree.make().unwrap();
    let leaf = tree.leaf(BackendId::new(BackendKind::CloudHypervisor, 1, 5).unwrap());
    leaf.make(true).unwrap();
    fs.populate(leaf.path());
    fs.populate(&leaf.vcpus());

    // A child that still holds something: the error comes back and the leaf stays.
    std::fs::create_dir(leaf.vcpus().join("busy")).unwrap();
    fs.forget_files(&leaf.vcpus());
    assert!(leaf.remove().is_err());
    assert!(leaf.path().exists());
    std::fs::remove_dir(leaf.vcpus().join("busy")).unwrap();

    fs.forget_files(leaf.path());
    leaf.remove().unwrap();
    assert!(!leaf.path().exists());
    assert!(tree.vms().exists());

    // A leaf with no vCPU child is removed alone.
    let plain = tree.leaf(BackendId::new(BackendKind::Firecracker, 1, 6).unwrap());
    plain.make(false).unwrap();
    fs.forget_files(plain.path());
    plain.remove().unwrap();
    assert!(!plain.path().exists());
    assert_eq!(
        plain.remove().unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
}

#[test]
fn a_ready_leaf_is_plain_and_a_resizable_spawn_adds_its_vcpu_child_and_the_tree_names_its_leaves() {
    let fs = FakeCgroupFs::new();
    let tree = fs.tree();
    assert!(tree.leaf_names().unwrap().is_empty(), "no vms/ yet");
    tree.make().unwrap();
    let first = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    let second = BackendId::new(BackendKind::Firecracker, 1, 2).unwrap();
    let ready = tree.leaf(first);
    ready.make(false).unwrap();
    assert!(!ready.vcpus().exists());
    ready.make_vcpus().unwrap();
    assert_eq!(
        fs.read(&ready.path().join("cgroup.subtree_control")),
        "+cpu"
    );
    assert_eq!(fs.read(&ready.vcpus().join("cgroup.type")), "threaded");
    tree.leaf(second).make(false).unwrap();
    assert_eq!(
        tree.leaf_names().unwrap(),
        [first.to_string(), second.to_string()]
    );
}

/// Needs Linux's path bound: a leaf whose path leaves no room for `cpu.weight` under the
/// kernel's longest path is made as a directory, then refused its weight. The make removes the
/// directory it made.
#[cfg(target_os = "linux")]
#[test]
fn a_half_made_leaf_is_removed() {
    // Linux refuses a path of this many bytes or more, its end included.
    const PATH_MAX: usize = 4096;
    let fs = FakeCgroupFs::new();
    let id = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    // The mount is deep enough that the leaf's path fits and its `cpu.weight` does not.
    let probe = CgroupTree::new(fs.mount.path(), "n1", Path::new("/var/lib/agentrun"));
    let fixed = probe.leaf(id).path().as_os_str().len() - fs.mount.path().as_os_str().len();
    let mut pad = PATH_MAX - 6 - fs.mount.path().as_os_str().len() - fixed;
    let mut mount = fs.mount.path().to_path_buf();
    while pad > 0 {
        let take = pad.saturating_sub(1).min(200);
        if take == 0 {
            break;
        }
        mount.push("d".repeat(take));
        pad -= take + 1;
    }
    let tree = CgroupTree::new(&mount, "n1", Path::new("/var/lib/agentrun"));
    std::fs::create_dir_all(tree.vms()).unwrap();
    let leaf = tree.leaf(id);
    let length = leaf.path().as_os_str().len();
    assert!(
        length < PATH_MAX && length + "/cpu.weight".len() >= PATH_MAX,
        "{length}"
    );
    assert!(leaf.make(false).is_err());
    assert!(!leaf.path().exists(), "the half-made leaf was removed");
}
