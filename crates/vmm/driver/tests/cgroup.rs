#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The node's cgroup tree and a VMM's leaf against the kernel's cgroup v2: the tree made, a
//! leaf made, weighted, limited, given a process and a vCPU thread, and removed.
//!
//! Needs Linux (cgroup v2 at `/sys/fs/cgroup` with the `cpu` and `memory` controllers) and root
//! (a group of its own under the root group). Skipped, saying why, where either is missing.

#[cfg(target_os = "linux")]
#[test]
fn a_resizable_leaf_takes_its_shares_limits_and_vcpu_threads() {
    use std::fs;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_driver::jail::cgroup::{
        CGROUP_MOUNT, CgroupTree, CpuShare, START_CPU_WEIGHT, cpu_max, write_memory_max,
    };

    let mount = Path::new(CGROUP_MOUNT);
    let euid = fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(str::to_owned))
        .unwrap();
    if euid != "0" {
        eprintln!("skipped: the cgroup test needs root");
        return;
    }
    let controllers = fs::read_to_string(mount.join("cgroup.controllers")).unwrap_or_default();
    if !controllers.contains("cpu") || !controllers.contains("memory") {
        eprintln!("skipped: cgroup v2 with cpu and memory is not mounted at {CGROUP_MOUNT}");
        return;
    }

    struct Cleanup(Vec<std::path::PathBuf>, Option<std::process::Child>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Some(mut child) = self.1.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            for dir in self.0.iter().rev() {
                let _ = fs::remove_dir(dir);
            }
        }
    }

    let system = tempfile::tempdir().unwrap();
    let name = format!("arcgroup-{}", std::process::id());
    let tree = CgroupTree::new(mount, &name, system.path());
    let mut cleanup = Cleanup(Vec::new(), None);
    // The node's tree, made at its start; a second start keeps it.
    cleanup.0.push(tree.root().to_path_buf());
    cleanup.0.push(tree.vms());
    tree.make().unwrap();
    tree.make().unwrap();
    for group in [tree.root().to_path_buf(), tree.vms()] {
        let enabled = fs::read_to_string(group.join("cgroup.subtree_control")).unwrap();
        assert_eq!(enabled.trim(), "cpu memory", "{}", group.display());
    }
    tree.write_vms_memory_max(4 << 30).unwrap();
    assert_eq!(
        fs::read_to_string(tree.vms().join("memory.max"))
            .unwrap()
            .trim(),
        (4u64 << 30).to_string()
    );

    let backend_id = BackendId::new(BackendKind::CloudHypervisor, 0xc6, 1).unwrap();
    let leaf = tree.leaf(backend_id);
    leaf.make(true).unwrap();
    cleanup.0.push(leaf.path().to_path_buf());
    cleanup.0.push(leaf.vcpus());
    let read = |path: &Path| fs::read_to_string(path).unwrap().trim().to_owned();
    // The kernel makes a process in it, which leaves nothing behind; none is made in a group that
    // hands its controllers on, nor where there is no group.
    agentrun_vmm_driver::jail::spawn::prove_leaf(leaf.path()).unwrap();
    let (made, born) = CgroupTree::prove(mount);
    made.unwrap();
    born.unwrap();
    let left = fs::read_dir(mount).unwrap().flatten();
    let own = format!("agentrun-proof-{}-", std::process::id());
    assert!(
        !left
            .into_iter()
            .any(|entry| entry.file_name().to_string_lossy().starts_with(&own))
    );
    assert_eq!(read(&leaf.path().join("cgroup.procs")), "");
    agentrun_vmm_driver::jail::spawn::prove_leaf(&tree.vms()).unwrap_err();
    agentrun_vmm_driver::jail::spawn::prove_leaf(&tree.vms().join("none")).unwrap_err();

    // Made: the start weight, the vCPU child threaded with `cpu`.
    assert_eq!(
        read(&leaf.path().join("cpu.weight")),
        START_CPU_WEIGHT.to_string()
    );
    assert_eq!(read(&leaf.vcpus().join("cgroup.type")), "threaded");
    assert_eq!(read(&leaf.path().join("cgroup.subtree_control")), "cpu");

    // The owed share, then a best-effort VM's.
    leaf.write_share(CpuShare::Weight(400)).unwrap();
    assert_eq!(read(&leaf.path().join("cpu.weight")), "400");
    leaf.write_share(CpuShare::Idle).unwrap();
    assert_eq!(read(&leaf.path().join("cpu.idle")), "1");

    // The vCPU child's bandwidth.
    leaf.write_cpu_max(3).unwrap();
    assert_eq!(read(&leaf.vcpus().join("cpu.max")), cpu_max(3));
    assert_eq!(cpu_max(3), "300000 100000");

    // `memory.max` through the descriptor opened at the start, written twice in place.
    let memory_max = leaf.open_memory_max().unwrap();
    write_memory_max(&memory_max, 512 << 20).unwrap();
    assert_eq!(read(&leaf.memory_max()), (512u64 << 20).to_string());
    write_memory_max(&memory_max, 256 << 20).unwrap();
    assert_eq!(read(&leaf.memory_max()), (256u64 << 20).to_string());

    // A process in the leaf, and its thread moved into the vCPU child through the descriptor a
    // resizable VM's VMM inherits.
    let child = Command::new("sleep")
        .arg("60")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    cleanup.1 = Some(child);
    fs::write(leaf.path().join("cgroup.procs"), pid.to_string()).unwrap();
    let mut threads = leaf.open_vcpu_threads().unwrap();
    threads.write_all(pid.to_string().as_bytes()).unwrap();
    assert_eq!(read(&leaf.vcpu_threads()), pid.to_string());
    let membership = read(Path::new(&format!("/proc/{pid}/cgroup")));
    let vcpus = leaf.vcpus();
    assert_eq!(
        membership,
        format!("0::/{}", vcpus.strip_prefix(mount).unwrap().display())
    );

    // A leaf with a process in it is not removed; once empty it is, child and all.
    assert!(leaf.remove().is_err());
    assert!(leaf.path().exists());
    if let Some(mut child) = cleanup.1.take() {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    // The kernel empties the group a moment after the reap.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !read(&leaf.path().join("cgroup.procs")).is_empty()
        || fs::read_to_string(leaf.path().join("cgroup.events"))
            .unwrap()
            .contains("populated 1")
    {
        assert!(std::time::Instant::now() < until, "the leaf never emptied");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    leaf.remove().unwrap();
    assert!(!leaf.path().exists());
}
