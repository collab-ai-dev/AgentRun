#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The node host's ready leaves: kept by a thread of their own, named by the backend ID minted
//! when each was made, taken oldest first by an inline spawn; the leaves another start left
//! without a run directory are retired when the refill starts.
//!
//! One test function: the host reserves the spawn block's fixed descriptor numbers, which a
//! second test running beside it in the same binary would also want.

#[cfg(target_os = "linux")]
#[test]
fn ready_leaves_are_kept_taken_oldest_first_and_leftovers_retired() {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_driver::jail::account::{AccountConfig, DEFAULT_ACCOUNT_BASE};
    use agentrun_vmm_driver::jail::cgroup::CgroupTree;
    use agentrun_vmm_driver::jail::ruleset::RulesetInputs;
    use agentrun_vmm_driver::jail::run_dir::RunDir;
    use agentrun_vmm_driver::pool::PoolConfig;
    use agentrun_vmm_firecracker::host::{NodeHost, NodeHostConfig};
    use agentrun_vmm_firecracker::process::VmmHost;

    // The kernel drops a group's interface files with its directory; a plain directory keeps
    // them, so a test drops them before it expects a removal.
    let forget = |group: &Path| {
        for entry in std::fs::read_dir(group).unwrap().flatten() {
            if entry.file_type().unwrap().is_file() {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
    };
    let dir = tempfile::tempdir().unwrap();
    // A directory stands in for the cgroup mount: a leaf's interface files are plain files.
    let cgroups = CgroupTree::new(&dir.path().join("cgroup"), "n1", Path::new("/srv/sys"));
    std::fs::create_dir_all(cgroups.vms()).unwrap();
    let system_dir = dir.path().join("sys");
    std::fs::create_dir_all(&system_dir).unwrap();
    // Another start's leaves: one with no run directory, one a run directory names.
    let left = BackendId::new(BackendKind::Firecracker, 0x55, 1).unwrap();
    let adopted = BackendId::new(BackendKind::Firecracker, 0x55, 2).unwrap();
    for id in [left, adopted] {
        std::fs::create_dir(cgroups.leaf(id).path()).unwrap();
    }
    RunDir::new(&system_dir, adopted).create(None).unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let host = NodeHost::new(
        NodeHostConfig {
            system_dir: system_dir.clone(),
            binary: dir.path().join("firecracker"),
            cgroups: cgroups.clone(),
            account: AccountConfig {
                base: DEFAULT_ACCOUNT_BASE,
                group_gid: 0,
                kvm_gid: 0,
                core_dumps: false,
            },
            landlock_abi: 6,
            ruleset: RulesetInputs::default(),
            delta_roots: Vec::new(),
            netns: dir.path().join("netns"),
            max_sandbox_connections: 16,
            direct_io: false,
            pool: PoolConfig {
                low_watermark: 0,
                high_watermark: 0,
                ..PoolConfig::default()
            },
            stock: Vec::new(),
            spawn_threads: 1,
            ready_leaves: 3,
            api_ready: Duration::from_secs(1),
            change_owners: false,
        },
        runtime.handle().clone(),
    )
    .unwrap();

    // Passes on the calling thread fill the stock, one leaf a pass.
    for _ in 0..3 {
        assert!(host.leaf_pass());
    }
    assert!(!host.leaf_pass());
    assert_eq!(host.ready_leaves(), 3);
    let (first, leaf) = host.ready_leaf().unwrap();
    assert_eq!(first.sequence(), 1, "the oldest ready leaf goes first");
    assert_eq!(leaf, cgroups.leaf(first));
    assert!(leaf.path().is_dir());
    assert!(!leaf.vcpus().exists(), "a ready leaf is plain");

    // The refill's start retires what another start left with no run directory, and its
    // keeper thread refills the stock and removes what retires.
    host.start_refill().unwrap();
    forget(leaf.path());
    host.retire(leaf.clone(), false);
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.ready_leaves() < 3 || host.retired_leaves() > 0 || leaf.path().exists() {
        assert!(Instant::now() < deadline, "the keeper never caught up");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!cgroups.leaf(left).path().exists());
    assert!(cgroups.leaf(adopted).path().exists(), "discovery adopts it");

    // The stop removes the ready leaves.
    for name in cgroups.leaf_names().unwrap() {
        forget(&cgroups.vms().join(name));
    }
    host.shutdown();
    let mut names = cgroups.leaf_names().unwrap();
    names.retain(|name| name != &adopted.to_string());
    assert!(names.is_empty(), "{names:?}");
}
