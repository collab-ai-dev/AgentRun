//! The start-up proofs of a resize on Cloud Hypervisor: the memory resize proof against a fake
//! Cloud Hypervisor API, the facts of a vCPU resize, and, on a real host, a guest that plugs and
//! unplugs the proof's step and a node tree that takes a threaded `vcpus` child.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_vmm_cloud_hypervisor::features::{BUILD_FEATURES, BinaryVersion, REQUIRED_FEATURES};
use agentrun_vmm_cloud_hypervisor::host::VmmProcess;
use agentrun_vmm_cloud_hypervisor::resize_proof::MemoryAnswer;
use agentrun_vmm_cloud_hypervisor::{CloudHypervisorConfig, CloudHypervisorDriver};
use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::CgroupTree;
use agentrun_vmm_driver::proofs::cloud_hypervisor_proofs;
use agentrun_vmm_driver::timeouts::Timeouts;
use agentrun_vmm_ir::{HostProofs, KvmAbiClass, OwnerKey};
use support::FakeHost;

struct Node {
    dir: tempfile::TempDir,
    host: FakeHost,
    driver: CloudHypervisorDriver,
}

/// A node over the fake host: a binary that lists every build and required feature, a Linux 6.8
/// host, a cgroup tree under the test's directory (not made), and short request bounds.
fn node() -> Node {
    let dir = tempfile::Builder::new()
        .prefix("p")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path();
    fs::write(path.join("netns"), b"").unwrap();
    let system = path.join("sys");
    let host = FakeHost::new(path, &path.join("netns"), 1_000_000);
    let mut config = CloudHypervisorConfig::new(
        &system,
        "/opt/ch/cloud-hypervisor",
        BinaryVersion {
            line: 55,
            build: "55.0.0".to_string(),
            features: BUILD_FEATURES
                .iter()
                .chain(REQUIRED_FEATURES.iter())
                .map(|f| f.to_string())
                .collect(),
        },
        OwnerKey::from_bytes([9; 32]),
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        CgroupTree::new(&path.join("cg"), "n1", &system),
        AccountConfig {
            base: 1_000_000,
            group_gid: 5,
            kvm_gid: 6,
            core_dumps: false,
        },
    );
    config.kernel = Some(path.join("vmlinux"));
    config.netns_path = path.join("netns");
    config.host_cpu_identity = b"test-cpu".to_vec();
    config.timeouts = Timeouts {
        control: Duration::from_millis(400),
        boot: Duration::from_millis(400),
        snapshot_floor: Duration::from_secs(2),
        pause_resume: Duration::from_millis(400),
        api_ready: Duration::from_millis(400),
        kill_exit: Duration::from_millis(100),
    };
    let driver = CloudHypervisorDriver::new(config, Arc::new(host.clone())).unwrap();
    Node { dir, host, driver }
}

#[test]
fn the_memory_proof_plugs_a_step_unplugs_it_and_ends_its_vmm() {
    let node = node();
    let answer = node
        .driver
        .prove_memory_resize(&node.dir.path().join("vmlinux"));
    assert!(
        answer.grow && answer.shrink && answer.is_final,
        "{answer:?}"
    );
    assert_eq!(answer.hint(), None);
    let known = node.host.last();
    let api = known.process.api.clone();
    let endpoints = api.endpoints();
    assert_eq!(&endpoints[..3], ["vm.create", "vm.boot", "vm.resize"]);
    let resizes: Vec<u64> = api
        .calls("vm.resize")
        .iter()
        .map(|call| call.body["desired_ram"].as_u64().unwrap())
        .collect();
    assert_eq!(resizes, [256 << 20, 128 << 20]);
    let create = &api.calls("vm.create")[0].body;
    assert!(create.get("disks").is_none(), "{create}");
    assert_eq!(create["cpus"]["boot_vcpus"], 1);
    assert_eq!(create["memory"]["size"], 128u64 << 20);
    assert_eq!(create["memory"]["hotplug_size"], 128u64 << 20);
    let cmdline = create["payload"]["cmdline"].as_str().unwrap();
    assert!(cmdline.contains("rootwait"), "{cmdline}");
    // A fixed VM's VMM: no vCPU cgroup is lent.
    assert!(api.calls("vm.vcpu-cgroup").is_empty());
    // The proof's VMM is ended, its leaf held to the proof's memory, its directory gone.
    assert!(known.process.exit().status().is_some());
    assert!(
        known
            .leaf
            .writes
            .lock()
            .iter()
            .any(|write| write.starts_with("memory.max=")),
        "{:?}",
        known.leaf.writes.lock()
    );
    node.driver.leaf_pass();
    assert!(known.leaf.removed.load(Ordering::Acquire));
    let vms = node.dir.path().join("sys").join("vms");
    assert_eq!(fs::read_dir(&vms).unwrap().count(), 0);
}

#[test]
fn a_memory_proof_whose_vmm_does_not_start_proves_nothing() {
    let node = node();
    node.host.fail_spawn.store(true, Ordering::Release);
    let answer = node
        .driver
        .prove_memory_resize(&node.dir.path().join("vmlinux"));
    assert!(!answer.grow && !answer.shrink, "{answer:?}");
    // Proved again at the next start: nothing of the guest kernel is known.
    assert!(!answer.is_final, "{answer:?}");
    assert!(
        answer.found.starts_with("the proof's VMM did not start: "),
        "{}",
        answer.found
    );
    assert!(answer.hint().is_some());
    assert!(node.host.processes.lock().is_empty());
    let vms = node.dir.path().join("sys").join("vms");
    let left = fs::read_dir(&vms).map_or(0, Iterator::count);
    assert_eq!(left, 0);
}

#[test]
fn the_proofs_take_the_binary_the_kernel_the_tree_and_the_memory_answer() {
    let node = node();
    assert_eq!(node.driver.proofs(), HostProofs::default());
    let both = MemoryAnswer {
        grow: true,
        shrink: true,
        found: String::new(),
        is_final: true,
    };
    // The node's tree has no `vms/` group yet: no leaf takes a threaded child.
    let facts = node.driver.resize_facts(&both);
    assert!(facts.vcpu_cgroup_feature);
    assert!(facts.threaded_cpu.is_err(), "{facts:?}");
    let proofs = cloud_hypervisor_proofs(&facts);
    assert!(!proofs.vcpu_cgroup && proofs.memory_grow && proofs.memory_shrink);

    fs::create_dir_all(node.dir.path().join("cg")).unwrap();
    node.driver.config().cgroups.make().unwrap();
    let grow_only = MemoryAnswer {
        grow: true,
        shrink: false,
        found: String::new(),
        is_final: true,
    };
    let facts = node.driver.resize_facts(&grow_only);
    assert_eq!(facts.threaded_cpu, Ok(()));
    node.driver.set_proofs(cloud_hypervisor_proofs(&facts));
    let proofs = node.driver.proofs();
    assert!(proofs.vcpu_cgroup && proofs.memory_grow && !proofs.memory_shrink);
}

/// On a real host. Each test skips, saying why, where what it needs is missing.
#[cfg(target_os = "linux")]
mod real {
    use std::cell::RefCell;
    use std::fs::OpenOptions;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use agentrun_vmm_cloud_hypervisor::api::ApiClient;
    use agentrun_vmm_cloud_hypervisor::resize_proof::{
        SCRATCH_LEAF, proof_vm_config, prove_memory_resize_on, threaded_cpu,
    };
    use agentrun_vmm_driver::jail::cgroup::CgroupTree;

    fn env_file(name: &str) -> Option<PathBuf> {
        let Some(path) = std::env::var_os(name) else {
            eprintln!("skipped: {name} names no file");
            return None;
        };
        let path = PathBuf::from(path);
        if !path.is_file() {
            eprintln!("skipped: {} is not a file", path.display());
            return None;
        }
        Some(path)
    }

    /// A VMM started for the test, killed when dropped.
    struct Vmm(RefCell<Child>);

    impl Vmm {
        fn exited(&self) -> bool {
            self.0.borrow_mut().try_wait().ok().flatten().is_some()
        }
    }

    impl Drop for Vmm {
        fn drop(&mut self) {
            let child = self.0.get_mut();
            child.kill().ok();
            child.wait().ok();
        }
    }

    /// Needs Linux, `/dev/kvm` open for reading and writing, the binary
    /// (`AGENTRUN_CLOUD_HYPERVISOR_BINARY`) and a guest kernel built with virtio-mem and memory
    /// hot-remove (`AGENTRUN_CLOUD_HYPERVISOR_KERNEL`): it boots a guest.
    #[test]
    fn a_real_guest_plugs_and_unplugs_the_proofs_step() {
        let (Some(binary), Some(kernel)) = (
            env_file("AGENTRUN_CLOUD_HYPERVISOR_BINARY"),
            env_file("AGENTRUN_CLOUD_HYPERVISOR_KERNEL"),
        ) else {
            return;
        };
        if let Err(error) = OpenOptions::new().read(true).write(true).open("/dev/kvm") {
            eprintln!("skipped: /dev/kvm does not open: {error}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("api.sock");
        let child = Command::new(&binary)
            .arg("--api-socket")
            .arg(&socket)
            .arg("--log-file")
            .arg(dir.path().join("vmm.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let vmm = Vmm(RefCell::new(child));
        let listening = Instant::now() + Duration::from_secs(5);
        while !socket.exists() && Instant::now() < listening {
            std::thread::sleep(Duration::from_millis(10));
        }
        let api = ApiClient::new(&socket);
        let config = proof_vm_config(&kernel, dir.path().join("vsock.sock"), None);
        let started = Instant::now();
        let answer =
            prove_memory_resize_on(&api, &config, Duration::from_secs(5), &|| vmm.exited());
        let log = std::fs::read_to_string(dir.path().join("vmm.log")).unwrap_or_default();
        assert!(answer.grow && answer.shrink, "{answer:?}\n{log}");
        eprintln!("proved in {:?}: {}", started.elapsed(), answer.found);
    }

    /// Needs Linux, root and a cgroup v2 mount at `/sys/fs/cgroup` that delegates `cpu`: it
    /// makes a node tree there and removes it.
    #[test]
    fn a_node_tree_takes_a_threaded_vcpus_child() {
        if !rustix::process::geteuid().is_root() {
            eprintln!("skipped: not root");
            return;
        }
        let mount = Path::new("/sys/fs/cgroup");
        if !mount.join("cgroup.controllers").exists() {
            eprintln!("skipped: no cgroup v2 at {}", mount.display());
            return;
        }
        let system = tempfile::tempdir().unwrap();
        let tree = CgroupTree::new(mount, "resize-proof-test", system.path());
        tree.make().unwrap();
        let found = threaded_cpu(&tree);
        let leftover = tree.vms().join(SCRATCH_LEAF).exists();
        std::fs::remove_dir(tree.vms()).ok();
        std::fs::remove_dir(tree.root()).ok();
        assert_eq!(found, Ok(()));
        assert!(!leftover, "the scratch leaf stayed");
    }
}
