#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The spawn executor against a kernel: a plan replayed by `clone3` into a cgroup leaf, a
//! network namespace, a Landlock ruleset and an account of its own, then `execve`.
//!
//! Needs Linux (`clone3` into a cgroup, Landlock, network namespaces), root (an account above
//! the caller's, a cgroup of its own, a namespace) and a static binary to run in the VMM's
//! place (busybox from `busybox-static`, or `AGENTRUN_TEST_STATIC_BINARY`): the ruleset grants
//! the binary alone, so a dynamic loader could not be read. Each test is skipped, saying why,
//! where one of them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io::Read;
    use std::os::fd::{AsFd, AsRawFd};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{Duration, Instant};

    use agentrun_identity::{BackendId, BackendKind};
    use agentrun_vmm_driver::jail::account::{AccountConfig, DEFAULT_ACCOUNT_BASE};
    use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CgroupTree};
    use agentrun_vmm_driver::jail::descriptors::SHARED_DEVNULL_FD;
    use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, RulesetPlan, negotiate};
    use agentrun_vmm_driver::jail::run_dir::RunDir;
    use agentrun_vmm_firecracker::spawn::{SpawnBlock, SpawnInputs, SpawnPlan, Spawned, execute};

    const CGROUP_MOUNT: &str = "/sys/fs/cgroup";

    /// Whether an ELF file names no program interpreter.
    fn is_static(path: &Path) -> bool {
        let Ok(mut file) = fs::File::open(path) else {
            return false;
        };
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() || bytes.len() < 64 || &bytes[..4] != b"\x7fELF" {
            return false;
        }
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        let phoff = u64::from_le_bytes(bytes[0x20..0x28].try_into().unwrap()) as usize;
        let (size, count) = (u16_at(0x36), u16_at(0x38));
        (0..count).all(|i| {
            let at = phoff + i * size;
            bytes.get(at..at + 4) != Some(&3u32.to_le_bytes()[..])
        })
    }

    /// The static binary run in the VMM's place, or why the test cannot run.
    fn static_binary() -> Result<PathBuf, String> {
        let path = std::env::var_os("AGENTRUN_TEST_STATIC_BINARY")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/bin/busybox"));
        if is_static(&path) {
            Ok(path)
        } else {
            Err(format!(
                "{} is not a static binary (install busybox-static or set \
                 AGENTRUN_TEST_STATIC_BINARY)",
                path.display()
            ))
        }
    }

    fn skip_reason() -> Option<String> {
        if !rustix::process::geteuid().is_root() {
            return Some("the spawn test needs root".into());
        }
        if !Path::new(CGROUP_MOUNT)
            .join("cgroup.subtree_control")
            .exists()
        {
            return Some("cgroup v2 is not mounted at /sys/fs/cgroup".into());
        }
        static_binary().err()
    }

    /// Everything one test made, removed when it ends however it ends.
    struct Made {
        name: String,
        tree: CgroupTree,
        leaves: Vec<CgroupLeaf>,
        spawned: Vec<Spawned>,
        system: tempfile::TempDir,
    }

    impl Drop for Made {
        fn drop(&mut self) {
            for spawned in self.spawned.drain(..) {
                let _ = rustix::process::pidfd_send_signal(
                    spawned.pidfd.as_fd(),
                    rustix::process::Signal::KILL,
                );
                let _ = rustix::process::waitid(
                    rustix::process::WaitId::PidFd(spawned.pidfd.as_fd()),
                    rustix::process::WaitIdOptions::EXITED,
                );
            }
            // A reaped process leaves its group a moment later.
            for leaf in &self.leaves {
                for _ in 0..100 {
                    if leaf.remove().is_ok() || !leaf.path().exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            let _ = fs::remove_dir(self.tree.vms());
            let _ = fs::remove_dir(self.tree.root());
            let _ = Command::new("ip")
                .args(["netns", "delete", &self.name])
                .status();
        }
    }

    /// A node's cgroup tree with `cpu` and `memory` delegated to its leaves, an empty network
    /// namespace and a system directory, all named after `label` and this process.
    fn node(label: &str) -> Made {
        let name = format!("arspawn-{label}-{}", std::process::id());
        let system = tempfile::Builder::new().prefix(&name).tempdir().unwrap();
        fs::set_permissions(system.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let tree = CgroupTree::new(Path::new(CGROUP_MOUNT), &name, system.path());
        let made = Made {
            name: name.clone(),
            tree: tree.clone(),
            leaves: Vec::new(),
            spawned: Vec::new(),
            system,
        };
        tree.make().unwrap();
        let status = Command::new("ip")
            .args(["netns", "add", &name])
            .status()
            .unwrap();
        assert!(status.success(), "ip netns add {name}");
        made
    }

    /// A copy of `binary` in `dir`, under its own name, which a VMM's account can reach and
    /// execute: the named binary may sit under a home the account cannot search, where a node
    /// installs it in a system directory.
    fn reachable_copy(binary: &Path, dir: &Path) -> PathBuf {
        let copy = dir.join(binary.file_name().unwrap());
        fs::copy(binary, &copy).unwrap();
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o755)).unwrap();
        copy
    }

    fn account() -> AccountConfig {
        let kvm_gid = fs::metadata("/dev/kvm").map_or(0, |m| m.gid());
        AccountConfig {
            base: DEFAULT_ACCOUNT_BASE,
            group_gid: 65_534,
            kvm_gid,
            core_dumps: false,
        }
    }

    /// The highest Landlock ABI the ruleset uses that the running kernel offers, from its
    /// release: ABI 4 came with 6.7, 5 with 6.10, 6 with 6.12. The executor checks the kernel's
    /// own number against the plan's.
    fn landlock_abi() -> u32 {
        let release = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap();
        let mut parts = release
            .split(['.', '-'])
            .map(|p| p.parse::<u32>().unwrap_or(0));
        let version = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        let offered = match version {
            v if v >= (6, 12) => 6,
            v if v >= (6, 10) => 5,
            _ => 4,
        };
        negotiate(offered).unwrap()
    }

    struct Planned {
        plan: SpawnPlan,
        run_dir: RunDir,
    }

    fn planned(made: &mut Made, binary: &Path, ruleset_binary: &Path, slots: Vec<i32>) -> Planned {
        let mut planned = planned_vmm(made, binary, ruleset_binary, slots, Vec::new());
        // The binary in the VMM's place is a multi-call busybox: it runs the applet its
        // program name (the first word of the argument list) names.
        planned.plan.argv = vec!["sleep".into(), "60".into()];
        planned
    }

    /// The plan of a VMM as the node spawns it: the binary's own arguments, and `devices`
    /// granted by the ruleset.
    fn planned_vmm(
        made: &mut Made,
        binary: &Path,
        ruleset_binary: &Path,
        slots: Vec<i32>,
        devices: Vec<PathBuf>,
    ) -> Planned {
        let backend_id = BackendId::new(
            BackendKind::Firecracker,
            0x5eed,
            made.leaves.len() as u64 + 1,
        )
        .unwrap();
        let run_dir = RunDir::new(made.system.path(), backend_id);
        run_dir.create(None).unwrap();
        let leaf = made.tree.leaf(backend_id);
        leaf.make(false).unwrap();
        made.leaves.push(leaf.clone());
        let ruleset = RulesetPlan::new(
            landlock_abi(),
            &RulesetInputs {
                vmm_binary: ruleset_binary.to_path_buf(),
                run_dir: run_dir.path().to_path_buf(),
                devices,
                ..RulesetInputs::default()
            },
        );
        let taps = slots.len();
        let plan = SpawnInputs {
            binary: binary.to_path_buf(),
            backend_id,
            run_dir: &run_dir,
            leaf: &leaf,
            netns: PathBuf::from("/run/netns").join(&made.name),
            ruleset,
            account: account(),
            max_sandbox_connections: 1024,
            slots,
            tap_queues: taps,
            vcpu_cgroup: false,
            direct_io: false,
            given_back_huge_pages: false,
        }
        .plan()
        .unwrap();
        Planned { plan, run_dir }
    }

    fn status_field(pid: u32, name: &str) -> String {
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        status
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}:")))
            .unwrap_or_else(|| panic!("no {name} in the status of {pid}"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The executor answers once the child executed the binary: its command name is the
    /// binary's file name already.
    fn executed(pid: u32, binary: &Path) {
        let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap();
        let name = binary.file_name().unwrap().to_str().unwrap();
        assert_eq!(comm.trim(), &name[..name.len().min(15)]);
    }

    // One test function: the spawn block reserves fixed descriptor numbers of the process,
    // which a second test running beside it in the same binary would also want.
    #[test]
    fn a_spawn_runs_in_its_leaf_namespace_ruleset_and_account() {
        if let Some(reason) = skip_reason() {
            eprintln!("skipped: {reason}");
            return;
        }
        let block = SpawnBlock::reserve(1).unwrap();
        let mut made = node("ok");
        let binary = reachable_copy(&static_binary().unwrap(), made.system.path());

        // A spawn given one descriptor (in a TAP queue's place): a pipe's read end.
        let (reader, _writer) = rustix::pipe::pipe().unwrap();
        let given = block
            .give(&[reader.as_fd()], Instant::now() + Duration::from_secs(1))
            .unwrap();
        let Planned { plan, run_dir } =
            planned(&mut made, &binary, &binary, given.slots().to_vec());
        assert_eq!(plan.stdio_from, SHARED_DEVNULL_FD);
        let spawned = execute(&plan).unwrap();
        let pid = spawned.pid;
        made.spawned.push(spawned);
        drop(given);
        executed(pid, &binary);

        // The leaf.
        let cgroup = fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap();
        let leaf = made.leaves[0].path().strip_prefix(CGROUP_MOUNT).unwrap();
        assert_eq!(cgroup.trim(), format!("0::/{}", leaf.display()));
        // The namespace.
        let ns = fs::metadata(format!("/proc/{pid}/ns/net")).unwrap().ino();
        let bound = fs::metadata(PathBuf::from("/run/netns").join(&made.name))
            .unwrap()
            .ino();
        assert_eq!(ns, bound);
        // The account: base plus pid, its groups, no capability, no new privileges.
        let id = DEFAULT_ACCOUNT_BASE + pid;
        assert_eq!(status_field(pid, "Uid"), format!("{id} {id} {id} {id}"));
        assert_eq!(status_field(pid, "Gid"), format!("{id} {id} {id} {id}"));
        let account = account();
        let mut groups: Vec<u32> = status_field(pid, "Groups")
            .split(' ')
            .map(|g| g.parse().unwrap())
            .collect();
        groups.sort_unstable();
        let mut wanted = vec![account.group_gid, account.kvm_gid];
        wanted.sort_unstable();
        wanted.dedup();
        assert_eq!(groups, wanted);
        for caps in ["CapInh", "CapPrm", "CapEff", "CapAmb"] {
            assert_eq!(status_field(pid, caps), "0000000000000000", "{caps}");
        }
        assert_eq!(status_field(pid, "NoNewPrivs"), "1");
        assert_eq!(status_field(pid, "Umask"), "0077");
        // `vmm/` and the log are the account's.
        let vmm = fs::metadata(run_dir.vmm_dir()).unwrap();
        assert_eq!((vmm.uid(), vmm.gid()), (id, id));
        let log = fs::metadata(run_dir.path().join(&plan.log)).unwrap();
        assert_eq!((log.uid(), log.gid(), log.mode() & 0o777), (id, id, 0o600));
        // Its working directory and its descriptors: the three standard ones on /dev/null and
        // the pipe at 3, nothing else.
        assert_eq!(
            fs::read_link(format!("/proc/{pid}/cwd")).unwrap(),
            run_dir.path()
        );
        let mut fds: Vec<i32> = fs::read_dir(format!("/proc/{pid}/fd"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_str().unwrap().parse().unwrap())
            .collect();
        fds.sort_unstable();
        assert_eq!(fds, [0, 1, 2, 3]);
        for fd in 0..3 {
            assert_eq!(
                fs::read_link(format!("/proc/{pid}/fd/{fd}")).unwrap(),
                Path::new("/dev/null")
            );
        }
        let pipe = fs::read_link(format!("/proc/self/fd/{}", reader.as_raw_fd())).unwrap();
        assert_eq!(fs::read_link(format!("/proc/{pid}/fd/3")).unwrap(), pipe);
        // Its limits.
        let limits = fs::read_to_string(format!("/proc/{pid}/limits")).unwrap();
        let limit = |name: &str| -> Vec<String> {
            limits
                .lines()
                .find(|l| l.starts_with(name))
                .unwrap()
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        };
        let nofile = plan.descriptors.nofile.to_string();
        assert!(limit("Max open files").contains(&nofile), "{limits}");
        assert_eq!(limit("Max core file size")[4..6], ["1", "1"], "{limits}");

        // A binary the ruleset does not grant is refused at the exec, the child reaped.
        let Planned { plan: refused, .. } =
            planned(&mut made, Path::new("/bin/sh"), &binary, Vec::new());
        let error = execute(&refused).unwrap_err();
        assert!(error.to_string().contains("execute the VMM"), "{error}");
        assert_eq!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied,
            "{error}"
        );

        // A namespace that is not one is refused at its step.
        let Planned {
            plan: mut no_netns, ..
        } = planned(&mut made, &binary, &binary, Vec::new());
        no_netns.netns = PathBuf::from("/dev/null");
        let error = execute(&no_netns).unwrap_err();
        assert!(
            error.to_string().contains("enter the network namespace"),
            "{error}"
        );
        // Each refused child left its leaf empty.
        for leaf in &made.leaves[1..] {
            let procs = fs::read_to_string(leaf.path().join("cgroup.procs")).unwrap();
            assert!(procs.trim().is_empty(), "{procs}");
        }

        // The Firecracker binary itself, where one is named: under its jail it makes its VM
        // ahead (through `/dev/kvm`, which the ruleset grants) and answers on its API socket in
        // `vmm/`, the one place it may make one.
        let Some(vmm) = std::env::var_os("AGENTRUN_FIRECRACKER_BINARY").map(PathBuf::from) else {
            eprintln!(
                "skipped: the Firecracker binary is not spawned: AGENTRUN_FIRECRACKER_BINARY names none"
            );
            return;
        };
        let vmm = reachable_copy(&vmm, made.system.path());
        let Planned { plan, run_dir } = planned_vmm(
            &mut made,
            &vmm,
            &vmm,
            Vec::new(),
            vec![PathBuf::from("/dev/kvm")],
        );
        let spawned = execute(&plan).unwrap();
        let pid = spawned.pid;
        made.spawned.push(spawned);
        let socket = run_dir.vmm_dir().join("api.sock");
        let until = Instant::now() + Duration::from_secs(20);
        let mut stream = loop {
            match std::os::unix::net::UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(error) => {
                    let log =
                        fs::read_to_string(run_dir.path().join(&plan.log)).unwrap_or_default();
                    assert!(
                        Instant::now() < until && fs::metadata(format!("/proc/{pid}")).is_ok(),
                        "Firecracker never answered at {}: {error}; its log: {log}",
                        socket.display()
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let answer = super::http_answer(
            &mut stream,
            b"GET / HTTP/1.1\r\nHost: localhost\r\nAccept: application/json\r\n\r\n",
        );
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.contains("Not started"), "{answer}");
        let id = DEFAULT_ACCOUNT_BASE + pid;
        assert_eq!(status_field(pid, "Uid"), format!("{id} {id} {id} {id}"));
        assert_eq!(status_field(pid, "CapEff"), "0000000000000000");
        let socket_owner = fs::metadata(&socket).unwrap();
        assert_eq!((socket_owner.uid(), socket_owner.gid()), (id, id));
    }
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
