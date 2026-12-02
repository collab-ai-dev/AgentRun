#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The Linux host's spawn against a kernel: a VMM started through its jail hook into a cgroup
//! leaf, a network namespace, a Landlock ruleset and an account of its own; its leaf's controls;
//! its exit through its pidfd.
//!
//! Needs Linux (cgroup v2, Landlock, network namespaces), root (an account above the caller's, a
//! cgroup of its own, a namespace) and a static binary to run in the VMM's place (busybox from
//! `busybox-static`, or `AGENTRUN_TEST_STATIC_BINARY`): the ruleset grants the binary alone, so
//! a dynamic loader could not be read. Skipped, saying why, where one of them is missing.

#[cfg(target_os = "linux")]
#[test]
fn a_spawned_vmm_runs_jailed_in_its_leaf_and_its_exit_is_seen() {
    use std::ffi::OsString;
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_cloud_hypervisor::host::{ChHost, SpawnRequest};
    use agentrun_vmm_cloud_hypervisor::linux::{LinuxHost, landlock_abi};
    use agentrun_vmm_cloud_hypervisor::spawn::VmmCommand;
    use agentrun_vmm_driver::jail::account::{AccountConfig, DEFAULT_ACCOUNT_BASE};
    use agentrun_vmm_driver::jail::cgroup::{CGROUP_MOUNT, CgroupTree, CpuShare};
    use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, RulesetPlan, negotiate};
    use agentrun_vmm_driver::jail::run_dir::RunDir;

    fn is_static(path: &Path) -> bool {
        let mut bytes = Vec::new();
        if fs::File::open(path)
            .and_then(|mut f| f.read_to_end(&mut bytes))
            .is_err()
            || bytes.len() < 64
            || &bytes[..4] != b"\x7fELF"
        {
            return false;
        }
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let phoff = u64::from_le_bytes(bytes[0x20..0x28].try_into().unwrap()) as usize;
        let (size, count) = (u16_at(0x36), u16_at(0x38));
        // No PT_INTERP header.
        (0..count).all(|i| bytes.get(phoff + i * size..phoff + i * size + 4) != Some(&[3, 0, 0, 0]))
    }

    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: the spawn test needs root");
        return;
    }
    let binary = std::env::var_os("AGENTRUN_TEST_STATIC_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/busybox"));
    if !is_static(&binary) {
        eprintln!(
            "skipped: {} is not a static binary (install busybox-static or set \
             AGENTRUN_TEST_STATIC_BINARY)",
            binary.display()
        );
        return;
    }
    let mount = Path::new(CGROUP_MOUNT);
    if !mount.join("cgroup.subtree_control").exists() {
        eprintln!("skipped: cgroup v2 is not mounted at {CGROUP_MOUNT}");
        return;
    }

    struct Made {
        name: String,
        tree: CgroupTree,
    }
    impl Drop for Made {
        fn drop(&mut self) {
            let _ = fs::remove_dir(self.tree.vms());
            let _ = fs::remove_dir(self.tree.root());
            let _ = Command::new("ip")
                .args(["netns", "delete", &self.name])
                .status();
        }
    }
    let name = format!("archspawn-{}", std::process::id());
    let system = tempfile::Builder::new().prefix(&name).tempdir().unwrap();
    fs::set_permissions(system.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let tree = CgroupTree::new(mount, &name, system.path());
    let made = Made {
        name: name.clone(),
        tree: tree.clone(),
    };
    tree.make().unwrap();
    assert!(
        Command::new("ip")
            .args(["netns", "add", &name])
            .status()
            .unwrap()
            .success()
    );
    let netns = PathBuf::from("/run/netns").join(&name);

    let backend_id = BackendId::new(BackendKind::CloudHypervisor, 0x5eed, 1).unwrap();
    let run_dir = RunDir::new(system.path(), backend_id);
    run_dir.create(None).unwrap();
    let leaf = tree.leaf(backend_id);
    let abi = negotiate(landlock_abi().unwrap()).unwrap();
    let ruleset = RulesetPlan::new(
        abi,
        &RulesetInputs {
            vmm_binary: binary.clone(),
            run_dir: run_dir.path().to_path_buf(),
            ..RulesetInputs::default()
        },
    );
    let kvm_gid = fs::metadata("/dev/kvm").map_or(0, |m| m.gid());
    let account = AccountConfig {
        base: DEFAULT_ACCOUNT_BASE,
        group_gid: 65_534,
        kvm_gid,
        core_dumps: false,
    };
    let command = VmmCommand {
        binary: binary.clone(),
        args: vec![OsString::from("sleep"), OsString::from("60")],
        cwd: run_dir.path().to_path_buf(),
    };
    let host = LinuxHost::new(&netns).unwrap();
    let spawned = host
        .spawn(&SpawnRequest {
            backend_id,
            run_dir: &run_dir,
            leaf: &leaf,
            resizable: true,
            command: &command,
            ruleset: &ruleset,
            make_dirs: &[],
            account,
            nofile: 2048,
        })
        .unwrap();
    let pid = spawned.process.pid();
    let field = |name: &str| -> String {
        fs::read_to_string(format!("/proc/{pid}/status"))
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}:")))
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    // The hook runs before the exec: wait until the process is the binary.
    let comm: String = binary
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .chars()
        .take(15)
        .collect();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while fs::read_to_string(format!("/proc/{pid}/comm"))
        .unwrap_or_default()
        .trim()
        != comm
    {
        assert!(std::time::Instant::now() < until, "{pid} never executed");
        std::thread::sleep(Duration::from_millis(5));
    }

    let cgroup = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap();
    assert_eq!(
        cgroup.trim(),
        format!("0::/{}", leaf.path().strip_prefix(mount).unwrap().display())
    );
    assert_eq!(
        fs::metadata(format!("/proc/{pid}/ns/net")).unwrap().ino(),
        fs::metadata(&netns).unwrap().ino()
    );
    let id = DEFAULT_ACCOUNT_BASE + pid;
    assert_eq!(field("Uid"), format!("{id} {id} {id} {id}"));
    assert_eq!(field("Gid"), format!("{id} {id} {id} {id}"));
    for caps in ["CapInh", "CapPrm", "CapEff", "CapAmb"] {
        assert_eq!(field(caps), "0000000000000000", "{caps}");
    }
    assert_eq!(field("NoNewPrivs"), "1");
    assert_eq!(field("Umask"), "0077");
    let vmm = fs::metadata(run_dir.vmm_dir()).unwrap();
    assert_eq!((vmm.uid(), vmm.gid()), (id, id));
    let limits = fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
    let open_files = limits
        .lines()
        .find(|l| l.starts_with("Max open files"))
        .unwrap();
    assert!(open_files.contains("2048"), "{open_files}");
    // Only the standard descriptors cross the exec.
    let fds = fs::read_dir(format!("/proc/{pid}/fd")).unwrap().count();
    assert_eq!(fds, 3);

    // The leaf's controls.
    let control = &spawned.leaf;
    control.write_memory_max(256 << 20).unwrap();
    assert_eq!(
        fs::read_to_string(leaf.memory_max()).unwrap().trim(),
        (256u64 << 20).to_string()
    );
    control.write_vcpu_max(2).unwrap();
    control.write_share(CpuShare::Weight(200)).unwrap();
    assert!(control.memory_current().unwrap() > 0);
    control.usage().unwrap();
    assert_eq!(control.oom_kills().unwrap(), 0);
    assert!(control.vcpu_threads().is_some());
    spawned.process.set_oom_score_adj(500).unwrap();
    assert_eq!(
        fs::read_to_string(format!("/proc/{pid}/oom_score_adj"))
            .unwrap()
            .trim(),
        "500"
    );

    // The exit, seen through the pidfd; then the empty leaf goes.
    let exit = spawned.process.exit();
    assert!(exit.status().is_none());
    spawned.process.kill().unwrap();
    assert!(exit.wait(Duration::from_secs(10)).is_some());
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while control.remove().is_err() {
        assert!(std::time::Instant::now() < until, "the leaf never emptied");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!leaf.path().exists());
    drop(made);
}
