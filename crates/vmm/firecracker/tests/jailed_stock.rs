#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The node host's jailed partitions: each process is born holding a ready slot's TAP queue, so
//! with no slot ready a build backs its partition off with no failure, and a build that fails
//! gives its slot back to the network's stock.
//!
//! One test function: the host reserves the spawn block's fixed descriptor numbers, which a
//! second test running beside it in the same binary would also want.

// The host's spawn block, landlock negotiation and leaves are Linux's.
#[cfg(target_os = "linux")]
#[test]
fn a_jailed_build_waits_for_a_slot_and_a_failed_one_gives_its_slot_back() {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_vmm_driver::jail::account::{AccountConfig, DEFAULT_ACCOUNT_BASE};
    use agentrun_vmm_driver::jail::cgroup::CgroupTree;
    use agentrun_vmm_driver::jail::ruleset::RulesetInputs;
    use agentrun_vmm_driver::pool::{DEFERRED_BACKOFF, PoolConfig};
    use agentrun_vmm_driver::{PooledSlot, SlotSource};
    use agentrun_vmm_firecracker::host::{NodeHost, NodeHostConfig};
    use agentrun_vmm_firecracker::process::VmmHost;
    use agentrun_vmm_ir::{JailNetwork, JailShape};
    use parking_lot::Mutex;

    #[derive(Debug, Default)]
    struct Slots {
        ready: Mutex<Vec<u64>>,
        returned: Mutex<Vec<u64>>,
    }

    impl SlotSource for Slots {
        fn take_ready(&self) -> Option<PooledSlot> {
            let token = self.ready.lock().pop()?;
            let queue = std::fs::File::open("/dev/null").unwrap().into();
            Some(PooledSlot { token, queue })
        }

        fn returned(&self, token: u64) {
            self.returned.lock().push(token);
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let cgroups = CgroupTree::new(&dir.path().join("cgroup"), "n1", Path::new("/srv/sys"));
    std::fs::create_dir_all(cgroups.vms()).unwrap();
    let system_dir = dir.path().join("sys");
    std::fs::create_dir_all(&system_dir).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let host = NodeHost::new(
        NodeHostConfig {
            system_dir,
            // No binary: every spawn fails.
            binary: dir.path().join("firecracker"),
            cgroups,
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
                low_watermark: 1,
                high_watermark: 2,
                ..PoolConfig::default()
            },
            stock: vec![JailShape::new(JailNetwork::Jailed, false)],
            spawn_threads: 1,
            ready_leaves: 0,
            api_ready: Duration::from_millis(200),
            change_owners: false,
        },
        runtime.handle().clone(),
    )
    .unwrap();

    // No source is named: the build waits, and its partition backs off.
    assert!(host.refill_one());
    assert!(!host.refill_one(), "the partition backs off");
    std::thread::sleep(DEFERRED_BACKOFF + Duration::from_millis(20));

    // A source with no slot ready defers the same way.
    let slots = Arc::new(Slots::default());
    host.set_slot_source(slots.clone());
    assert!(host.refill_one());
    assert!(!host.refill_one());
    assert!(slots.returned.lock().is_empty());
    std::thread::sleep(DEFERRED_BACKOFF + Duration::from_millis(20));

    // A slot is ready: the build takes it, its spawn fails, and the slot goes back.
    slots.ready.lock().push(42);
    assert!(host.refill_one());
    assert_eq!(*slots.returned.lock(), [42]);
    assert!(
        host.claim_jailed(JailShape::new(JailNetwork::Jailed, false))
            .is_none()
    );
    host.shutdown();
}
