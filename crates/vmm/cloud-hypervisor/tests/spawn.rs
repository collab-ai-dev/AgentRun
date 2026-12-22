#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The Linux host's spawn against a kernel: a VMM started through its jail hook into a cgroup
//! leaf, a network namespace, a Landlock ruleset and an account of its own; its leaf's controls;
//! its exit through its pidfd.
//!
//! The static binary runs the node's plan with a busybox applet's words for the VMM's arguments
//! (a multi-call binary picks its program by its first word, where the node's plan names the
//! VMM); the Cloud Hypervisor binary, where one is named, runs the node's plan unaltered.
//!
//! Needs Linux (cgroup v2, Landlock, network namespaces), root (an account above the caller's, a
//! cgroup of its own, a namespace) and a static binary to run in the VMM's place (busybox from
//! `busybox-static`, or `AGENTRUN_TEST_STATIC_BINARY`): the ruleset grants the binary alone, so
//! a dynamic loader could not be read. Skipped, saying why, where one of them is missing.

#[cfg(target_os = "linux")]
#[test]
fn a_spawned_vmm_runs_jailed_in_its_leaf_and_its_exit_is_seen() {
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_cloud_hypervisor::host::{ChHost, SpawnRequest};
    use agentrun_vmm_cloud_hypervisor::linux::{LinuxHost, landlock_abi};
    use agentrun_vmm_cloud_hypervisor::spawn::{VMM_DEVICES, VmmCommand, staged_api_socket};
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
    let binary = reachable_copy(&binary, system.path());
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
    let command = VmmCommand::new(&binary, &run_dir);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let host = LinuxHost::new(&netns, runtime.handle().clone()).unwrap();
    // The binary in the VMM's place is a multi-call busybox: it runs the applet its program
    // name (the first word of the argument list) names. Its spawn is the node's plan with the
    // applet's words for the VMM's arguments, run as the host runs its own plan.
    let spawn_applet = |request: &SpawnRequest<'_>, words: &[&str]| {
        let mut plan = host.plan(request).unwrap();
        plan.argv = words.iter().map(|word| (*word).to_owned()).collect();
        host.spawn_planned(request, &plan).unwrap()
    };
    let spawned = spawn_applet(
        &SpawnRequest {
            backend_id,
            run_dir: &run_dir,
            leaf: &leaf,
            resizable: true,
            ready: false,
            command: &command,
            ruleset: &ruleset,
            make_dirs: &[],
            account,
            nofile: 2048,
        },
        &["sleep", "60"],
    );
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

    // A VMM spawned before its VM is known (a stocked one) reaches its own directory of each
    // delta root and no other VM's: busybox's `cat`, under the ruleset the driver plans for it,
    // reads a file of its own directory and is refused one of another VM's directory, though
    // the mode lets every user read either.
    {
        use agentrun_vmm_cloud_hypervisor::spawn::{RulesetSettings, delta_dirs, plan_ruleset};
        use agentrun_vmm_driver::ExitStatus;
        let root = system.path().join("deltas");
        let settings = RulesetSettings {
            landlock_abi: landlock_abi().unwrap(),
            vmm_binary: binary.clone(),
            read_only_dirs: Vec::new(),
            delta_roots: vec![root.clone()],
            display_dir: None,
        };
        let open_dir = |dir: &Path| {
            fs::create_dir_all(dir).unwrap();
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let readable = |file: &Path| {
            fs::write(file, b"a delta").unwrap();
            fs::set_permissions(file, fs::Permissions::from_mode(0o444)).unwrap();
        };
        open_dir(&root);
        open_dir(&root.join("vms"));
        let other = root.join("vms").join("sandbox.g1");
        open_dir(&other);
        readable(&other.join("drive-0.cow"));
        let cat = |sequence: u64, of_other: bool| -> ExitStatus {
            let backend_id =
                BackendId::new(BackendKind::CloudHypervisor, 0x5eed, sequence).unwrap();
            let run_dir = RunDir::new(system.path(), backend_id);
            run_dir.create(None).unwrap();
            let own = delta_dirs(&settings, backend_id, None);
            for dir in &own {
                open_dir(dir);
                open_dir(&dir.join("capture"));
            }
            readable(&own[0].join("drive-0.cow"));
            let planned = plan_ruleset(&settings, &run_dir, &own, None).unwrap();
            let target = if of_other { &other } else { &own[0] };
            let command = VmmCommand::new(&binary, &run_dir);
            let leaf = tree.leaf(backend_id);
            let spawned = spawn_applet(
                &SpawnRequest {
                    backend_id,
                    run_dir: &run_dir,
                    leaf: &leaf,
                    resizable: false,
                    ready: false,
                    command: &command,
                    ruleset: &planned.plan,
                    make_dirs: &planned.make_dirs,
                    account,
                    nofile: 2048,
                },
                &["cat", target.join("drive-0.cow").to_str().unwrap()],
            );
            let status = spawned
                .process
                .exit()
                .wait(Duration::from_secs(10))
                .expect("cat exits");
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while spawned.leaf.remove().is_err() {
                assert!(std::time::Instant::now() < until, "the leaf never emptied");
                std::thread::sleep(Duration::from_millis(10));
            }
            status
        };
        assert_eq!(cat(3, false), ExitStatus::Exited(0), "its own delta");
        // Busybox's `cat` exits 1 for a file it cannot open: any other status is a fault of the
        // spawn or the applet, not the refusal.
        assert_eq!(cat(4, true), ExitStatus::Exited(1), "another VM's delta");
    }

    // The Cloud Hypervisor binary itself, where one is named: spawned as the node spawns it,
    // under its jail, it answers a ping on its API socket in `vmm/`.
    let Some(vmm) = std::env::var_os("AGENTRUN_CLOUD_HYPERVISOR_BINARY").map(PathBuf::from) else {
        eprintln!(
            "skipped: the Cloud Hypervisor binary is not spawned: AGENTRUN_CLOUD_HYPERVISOR_BINARY names none"
        );
        drop(made);
        return;
    };
    let vmm = reachable_copy(&vmm, system.path());
    let backend_id = BackendId::new(BackendKind::CloudHypervisor, 0x5eed, 2).unwrap();
    let run_dir = RunDir::new(system.path(), backend_id);
    run_dir.create(None).unwrap();
    let leaf = tree.leaf(backend_id);
    let ruleset = RulesetPlan::new(
        abi,
        &RulesetInputs {
            vmm_binary: vmm.clone(),
            devices: VMM_DEVICES.iter().map(PathBuf::from).collect(),
            run_dir: run_dir.path().to_path_buf(),
            ..RulesetInputs::default()
        },
    );
    let command = VmmCommand::new(&vmm, &run_dir);
    let spawned = host
        .spawn(&SpawnRequest {
            backend_id,
            run_dir: &run_dir,
            leaf: &leaf,
            resizable: false,
            ready: false,
            command: &command,
            ruleset: &ruleset,
            make_dirs: &[],
            account,
            nofile: 2048,
        })
        .unwrap();
    let pid = spawned.process.pid();
    let socket = staged_api_socket(&run_dir);
    let until = std::time::Instant::now() + Duration::from_secs(20);
    let mut stream = loop {
        match std::os::unix::net::UnixStream::connect(&socket) {
            Ok(stream) => break stream,
            Err(error) => {
                let log = fs::read_to_string(run_dir.vmm_dir().join("vmm.log")).unwrap_or_default();
                assert!(
                    std::time::Instant::now() < until && spawned.process.exit().status().is_none(),
                    "Cloud Hypervisor never answered at {}: {error}; its log: {log}",
                    socket.display()
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let answer = http_answer(
        &mut stream,
        b"GET /api/v1/vmm.ping HTTP/1.1\r\nHost: localhost\r\nAccept: application/json\r\n\r\n",
    );
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("\"version\""), "{answer}");
    let id = DEFAULT_ACCOUNT_BASE + pid;
    assert_eq!(field_of(pid, "Uid"), format!("{id} {id} {id} {id}"));
    assert_eq!(field_of(pid, "CapEff"), "0000000000000000");
    let exit = spawned.process.exit();
    spawned.process.kill().unwrap();
    assert!(exit.wait(Duration::from_secs(10)).is_some());
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while spawned.leaf.remove().is_err() {
        assert!(std::time::Instant::now() < until, "the leaf never emptied");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(made);
}

/// A copy of `binary` in `dir`, under its own name, which a VMM's account can reach and execute:
/// the named binary may sit under a home the account cannot search, where a node installs it in a
/// system directory.
#[cfg(target_os = "linux")]
fn reachable_copy(binary: &std::path::Path, dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let copy = dir.join(binary.file_name().unwrap());
    std::fs::copy(binary, &copy).unwrap();
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755)).unwrap();
    copy
}

/// A field of a process's status, its words joined by one space.
#[cfg(target_os = "linux")]
fn field_of(pid: u32, name: &str) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{name}:")))
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sends one HTTP request over `stream` and reads its answer: the head, then as many body bytes as
/// `Content-Length` names. A VMM's API server keeps the connection open after it answers.
#[cfg(target_os = "linux")]
fn http_answer(stream: &mut std::os::unix::net::UnixStream, request: &[u8]) -> String {
    use std::io::{Read, Write};
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    stream.write_all(request).unwrap();
    let mut answer = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&answer).into_owned();
        if let Some(head) = text.find("\r\n\r\n") {
            let length = text[..head]
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|n| n.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if answer.len() >= head + 4 + length {
                return text;
            }
        }
        match stream.read(&mut buf) {
            Ok(0) => return String::from_utf8_lossy(&answer).into_owned(),
            Ok(n) => answer.extend_from_slice(&buf[..n]),
            Err(error) => panic!(
                "the answer stopped after {:?}: {error}",
                String::from_utf8_lossy(&answer)
            ),
        }
    }
}
