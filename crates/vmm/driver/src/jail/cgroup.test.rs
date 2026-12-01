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
