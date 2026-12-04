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
    let mut pool: LeafPool<u32> = LeafPool::new(2);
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
    // A make in progress is not planned twice.
    assert!(!pool.pass(now).make);
    pool.made(Some(1));
    pool.removed(&10);
    // The killed leaf has 5 s to empty.
    assert_eq!(pool.pass(now).remove, None);
    pool.made(None);
    assert_eq!(pool.pass(now + KILLED_LEAF_EMPTY).remove, Some(11));
    pool.made(Some(2));
    assert_eq!(pool.ready(), 2);
    assert!(!pool.pass(now + KILLED_LEAF_EMPTY).make);
    assert_eq!(pool.take(), Some(1));
}

#[test]
fn a_removal_retries_every_200_ms_up_to_50_times() {
    let now = Instant::now();
    let mut pool: LeafPool<u32> = LeafPool::new(0);
    pool.retire(7, now, false);
    let mut at = now;
    for _ in 0..REMOVAL_ATTEMPTS - 1 {
        assert_eq!(pool.pass(at).remove, Some(7));
        pool.removal_failed(&7, at);
        assert_eq!(pool.pass(at).remove, None);
        at += REMOVAL_RETRY;
    }
    assert_eq!(pool.pass(at).remove, Some(7));
    pool.removal_failed(&7, at);
    assert_eq!(pool.retired(), 0);
    assert_eq!(pool.abandoned(), [7]);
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
