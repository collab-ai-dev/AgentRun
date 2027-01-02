#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The driver against the Firecracker binary built with AgentRun's changes: its flags and state
//! format, the start-up proofs, and a booted guest that exercises the changes a node relies on.
//!
//! Needs Linux, the binary (`AGENTRUN_FIRECRACKER_BINARY`) and `/dev/kvm`; the boot also needs a
//! guest kernel (`AGENTRUN_FIRECRACKER_KERNEL`) and a root image: `AGENTRUN_FIRECRACKER_ROOTFS`,
//! or where it is unset the ext4 proof image `scripts/guest/build-proof-image.sh` builds into the
//! test's directory (where this host has the builder's tools). The proof image's `/init`
//! (`scripts/guest/proof-init.c`) reports on the console: a line `agentrun-guest: <disk>
//! size=<sectors> ... discard_max=<n> write_zeroes_max=<n> ... nr_queues=<n>` for each of its
//! writable drives `vdb` and `vdc`; `agentrun-guest: <disk> readback ok`, `<disk> zeroout ok`,
//! `<disk> discard ok ...`
//! and `<disk> untouched MiB ok` after a write of the drive's first 4 MiB, a zero-out of the
//! second MiB and a discard of the third; then, each second, `agentrun-guest: tick <n> prev=<n-1 as
//! 8 digits>` after writing `<n>` as 8 digits into block 1024+n of `vdb` and reading block 1024+n-1
//! back past the page cache. `AGENTRUN_FIRECRACKER_MMIO` boots the guest on virtio-mmio instead of
//! PCI, for a host whose nested KVM does not deliver a PCI device's MSI-X interrupts to a guest. The
//! direct I/O proof and the vCPU cgroup need root. Each test is skipped, saying why, where one of
//! them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    use agentrun_cow::{DirtySet, DirtySlot};
    use agentrun_vmm_firecracker::api::model::{
        BootSource, DirtyBitmap, Drive, DriveEngine, DriveUpdate, HugePages, InstanceInfo,
        MachineConfig, MemBackend, MemBackendType, MemoryReadAdvice, Pmem, ReadAdvice,
        SnapshotCreate, SnapshotLoad, SnapshotType, Topology, VcpuCgroup as VcpuCgroupBody,
        VmRunState, Vsock, VsockOverride, WrittenPages, WrittenPagesSource,
    };
    use agentrun_vmm_firecracker::api::{ApiCall, ApiClient};
    use agentrun_vmm_firecracker::config::{BinaryFacts, DIRECT_IO_FLAG, STATE_FORMAT};
    use agentrun_vmm_firecracker::memory_layout::MemoryLayout;
    use agentrun_vmm_firecracker::proofs::{self, MemoryRunsAnswer};
    use agentrun_vmm_firecracker::rounds::{self, LentSet, ProcessMemory};
    use agentrun_vmm_ir::GuestArch;

    const BOUND: Duration = Duration::from_secs(10);
    /// How long a guest has to boot and report its drives: generous, for nested virtualization.
    const BOOT_WAIT: Duration = Duration::from_secs(180);
    /// How long a tick may take to show.
    const TICK_WAIT: Duration = Duration::from_secs(30);

    fn env_path(name: &str) -> Result<PathBuf, String> {
        let path = std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or_else(|| format!("{name} is not set"))?;
        if path.exists() {
            Ok(path)
        } else {
            Err(format!(
                "{name} names {}, which does not exist",
                path.display()
            ))
        }
    }

    fn binary() -> Result<PathBuf, String> {
        let binary = env_path("AGENTRUN_FIRECRACKER_BINARY")?;
        if fs::File::options()
            .read(true)
            .write(true)
            .open("/dev/kvm")
            .is_err()
        {
            return Err("/dev/kvm cannot be opened".into());
        }
        Ok(binary)
    }

    /// The guest's root image: `AGENTRUN_FIRECRACKER_ROOTFS` where it is set, else the ext4 proof
    /// image built into `dir`; why neither, where this host lacks the builder's tools.
    fn proof_root(dir: &Path) -> Result<PathBuf, String> {
        const VARIABLE: &str = "AGENTRUN_FIRECRACKER_ROOTFS";
        if std::env::var_os(VARIABLE).is_some() {
            return env_path(VARIABLE);
        }
        let image = dir.join("proof.ext4");
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../scripts/guest/build-proof-image.sh");
        let build = |check: bool| {
            let mut command = Command::new("bash");
            command.arg(&script);
            if check {
                command.arg("--check");
            }
            command
                .arg("--ext4")
                .arg(&image)
                .stdin(Stdio::null())
                .output()
                .map_err(|error| format!("{VARIABLE} is not set, and bash does not run: {error}"))
        };
        let check = build(true)?;
        if !check.status.success() {
            return Err(format!(
                "{VARIABLE} is not set, and this host cannot build the proof image: {}",
                String::from_utf8_lossy(&check.stderr).trim()
            ));
        }
        let built = build(false)?;
        assert!(
            built.status.success(),
            "the proof image did not build:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
        Ok(image)
    }

    macro_rules! need {
        ($what:expr) => {
            match $what {
                Ok(value) => value,
                Err(why) => {
                    eprintln!("skipped: {why}");
                    return;
                }
            }
        };
    }

    fn is_root() -> bool {
        fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find(|l| l.starts_with("Uid:"))
            .is_some_and(|l| l.split_whitespace().nth(1) == Some("0"))
    }

    #[test]
    fn the_binary_names_every_flag_and_writes_state_14_0() {
        let binary = need!(binary());
        let facts = BinaryFacts::probe(&binary).unwrap();
        assert!(facts.version.starts_with("1.18"), "{}", facts.version);
        assert_eq!(facts.state_format, STATE_FORMAT);
        assert_eq!(facts.missing_flags(), Vec::<&str>::new());
        for flag in [
            DIRECT_IO_FLAG,
            "--direct-io-file",
            "--vcpu-cgroup-fd",
            "--create-vm-ahead",
            "--threads-ahead",
        ] {
            assert!(facts.names(flag), "--help does not name {flag}");
        }
    }

    #[test]
    fn a_load_with_runs_refuses_the_missing_file_not_the_field() {
        let binary = need!(binary());
        let dir = tempfile::tempdir().unwrap();
        match proofs::memory_runs(&binary, dir.path()).unwrap() {
            MemoryRunsAnswer::RefusedTheFile(fault) => {
                assert!(fault.contains("snapshot"), "{fault}");
            }
            other => panic!("the binary does not take mem_runs: {other:?}"),
        }
    }

    #[test]
    fn an_async_drive_takes_discard() {
        let binary = need!(binary());
        let dir = tempfile::tempdir().unwrap();
        assert!(proofs::discard(&binary, dir.path()).unwrap());
    }

    #[test]
    fn a_loop_drive_opens_with_direct_io() {
        let binary = need!(binary());
        if !is_root() {
            eprintln!("skipped: attaching a loop device needs root");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let backing = dir.path().join("loop.img");
        fs::File::create(&backing)
            .unwrap()
            .set_len(2 << 20)
            .unwrap();
        let out = Command::new("losetup")
            .args(["--find", "--show", "--sector-size", "4096"])
            .arg(&backing)
            .output()
            .unwrap();
        if !out.status.success() {
            eprintln!("skipped: losetup: {}", String::from_utf8_lossy(&out.stderr));
            return;
        }
        let device = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
        let direct = proofs::direct_io(&binary, dir.path(), &device);
        let _ = Command::new("losetup").arg("-d").arg(&device).status();
        assert!(direct.unwrap(), "the loop drive is not open with O_DIRECT");
    }

    /// A running VMM of the test, killed when dropped. Its console is a file.
    struct Vmm {
        child: Child,
        client: ApiClient,
        log: PathBuf,
        console: PathBuf,
    }

    impl Drop for Vmm {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Vmm {
        /// Starts the binary with the flags a node starts it with, in `dir`; `cgroup_threads`, a
        /// threaded cgroup's `cgroup.threads`, is lent as descriptor 3 for the vCPU threads.
        fn start(binary: &Path, dir: &Path, name: &str, cgroup_threads: Option<&Path>) -> Vmm {
            Self::start_under(Command::new("/bin/sh"), binary, dir, name, cgroup_threads)
        }

        /// The same, its `ioctl` calls written to `<name>.ioctls` in `dir` by `strace`, which runs
        /// beside the VMM: the child is the VMM itself.
        fn start_traced(binary: &Path, dir: &Path, name: &str) -> Vmm {
            let mut shell = Command::new("strace");
            // With no signal shown, the trace does not tell of a process that was killed either.
            shell.args(["-D", "-f", "-q", "-e", "trace=ioctl", "-e", "signal=kill"]);
            shell.arg("-o").arg(dir.join(format!("{name}.ioctls")));
            shell.arg("/bin/sh");
            Self::start_under(shell, binary, dir, name, None)
        }

        /// The same, by `shell`.
        fn start_under(
            mut shell: Command,
            binary: &Path,
            dir: &Path,
            name: &str,
            cgroup_threads: Option<&Path>,
        ) -> Vmm {
            let socket = dir.join(format!("{name}.sock"));
            let log = dir.join(format!("{name}.log"));
            let console = dir.join(format!("{name}.console"));
            fs::File::create(&log).unwrap();
            // The shell opens the cgroup file as descriptor 3 of the VMM it becomes.
            let mut script = String::from("exec \"$0\" \"$@\"");
            let mut args: Vec<String> = vec![
                "--api-sock".into(),
                socket.display().to_string(),
                "--id".into(),
                name.into(),
                "--level".into(),
                "Debug".into(),
                "--log-path".into(),
                log.display().to_string(),
                "--create-vm-ahead".into(),
                "--threads-ahead".into(),
            ];
            if std::env::var_os("AGENTRUN_FIRECRACKER_MMIO").is_none() {
                args.push("--enable-pci".into());
            }
            if let Some(threads) = cgroup_threads {
                script.push_str(&format!(" 3>'{}'", threads.display()));
                args.extend(["--vcpu-cgroup-fd".into(), "3".into()]);
            }
            let child = shell
                .arg("-c")
                .arg(script)
                .arg(binary)
                .args(args)
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(fs::File::create(&console).unwrap())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while std::os::unix::net::UnixStream::connect(&socket).is_err() {
                assert!(Instant::now() < deadline, "the VMM did not listen");
                std::thread::sleep(Duration::from_millis(5));
            }
            Vmm {
                child,
                client: ApiClient::new(socket),
                log,
                console,
            }
        }

        fn call_lending(&self, call: ApiCall, fds: &[std::os::fd::BorrowedFd<'_>]) {
            if let Err(error) = self.client.call(&call, fds, BOUND) {
                panic!(
                    "{error}\n--- VMM log ---\n{}\n--- console ---\n{}",
                    fs::read_to_string(&self.log).unwrap_or_default(),
                    self.console_text()
                );
            }
        }

        fn call(&self, call: ApiCall) {
            self.call_lending(call, &[]);
        }

        fn state(&self) -> String {
            self.client
                .get::<InstanceInfo>(&ApiCall::GetInstanceInfo, BOUND)
                .unwrap()
                .state
        }

        fn console_text(&self) -> String {
            String::from_utf8_lossy(&fs::read(&self.console).unwrap_or_default()).into_owned()
        }

        /// Waits for a whole console line that holds `text`, after the console's first `from`
        /// bytes.
        fn await_console(&self, from: usize, text: &str, within: Duration) -> String {
            let deadline = Instant::now() + within;
            loop {
                let console = self.console_text();
                // Only whole lines: the last one may still be written.
                let done = console.rfind('\n').map_or(0, |end| end + 1);
                if let Some(line) = console
                    .get(from.min(done)..done)
                    .unwrap_or_default()
                    .lines()
                    .find(|line| line.contains(text))
                {
                    return line.to_string();
                }
                assert!(
                    Instant::now() < deadline,
                    "no console line holds {text:?}\n--- console ---\n{console}\n--- VMM log ---\n{}",
                    fs::read_to_string(&self.log).unwrap_or_default()
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        }

        fn pid(&self) -> u32 {
            self.child.id()
        }

        /// Waits for a whole tick line after the console's first `from` bytes and checks that the
        /// guest read the previous tick's number back from its data drive: the tick's number.
        fn await_tick(&self, from: usize) -> u64 {
            let line = self.await_console(from, "agentrun-guest: tick ", TICK_WAIT);
            let mut words = line
                .trim_start_matches(|c| c != 'a')
                .trim_start_matches("agentrun-guest: tick ")
                .split(" prev=");
            let tick: u64 = words.next().unwrap().parse().unwrap();
            if tick > 1 {
                assert_eq!(
                    words.next(),
                    Some(format!("{:08}", tick - 1).as_str()),
                    "{line}"
                );
            }
            tick
        }
    }

    fn delta_header(size: u64, parent_kind: ParentKind, parent_name: &str) -> DeltaHeader {
        DeltaHeader {
            size,
            sealed: false,
            parent_kind,
            parent_name: parent_name.into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        }
    }

    /// A writer `name` over the delta or raw file `parent`, in `dir`.
    fn writer(dir: &Path, name: &str, parent_kind: ParentKind, parent: &str, size: u64) {
        agentrun_cow::file::create_delta(&dir.join(name), &delta_header(size, parent_kind, parent))
            .unwrap();
    }

    fn sealed(path: &Path) -> bool {
        DeltaHeader::decode(&fs::read(path).unwrap()[..4096])
            .unwrap()
            .sealed
    }

    /// A threaded cgroup for the vCPU threads under a domain cgroup the VMM is started in, when the
    /// test runs as root on a cgroup v2 host: (the domain, the threaded child).
    struct VcpuCgroup {
        domain: PathBuf,
        threads: PathBuf,
    }

    impl VcpuCgroup {
        fn make(name: &str) -> Option<VcpuCgroup> {
            let root = Path::new("/sys/fs/cgroup");
            if !is_root() || !root.join("cgroup.controllers").exists() {
                return None;
            }
            let domain = root.join(name);
            let threads = domain.join("vcpus");
            fs::create_dir_all(&threads).ok()?;
            fs::write(threads.join("cgroup.type"), "threaded").ok()?;
            Some(VcpuCgroup { domain, threads })
        }

        /// The thread names of the threaded child.
        fn thread_names(&self) -> Vec<String> {
            fs::read_to_string(self.threads.join("cgroup.threads"))
                .unwrap()
                .lines()
                .map(|tid| {
                    fs::read_to_string(format!("/proc/{tid}/comm"))
                        .unwrap_or_default()
                        .trim()
                        .to_string()
                })
                .collect()
        }
    }

    impl Drop for VcpuCgroup {
        fn drop(&mut self) {
            let _ = fs::remove_dir(&self.threads);
            let _ = fs::remove_dir(&self.domain);
        }
    }

    /// What a traced VMM asked of KVM, in order, once it ended: its memory slots, its vCPUs and
    /// its I/O events.
    fn registrations(vmm: Vmm, dir: &Path, name: &str) -> Vec<&'static str> {
        // The VMM's first thread is the last whose end the tracer tells.
        let last = format!("{} +++", vmm.pid());
        drop(vmm);
        let trace = dir.join(format!("{name}.ioctls"));
        let deadline = Instant::now() + BOUND;
        loop {
            let text = fs::read_to_string(&trace).unwrap_or_default();
            if text.lines().any(|line| line.starts_with(&last)) {
                return text
                    .lines()
                    .filter_map(|line| {
                        [
                            "KVM_SET_USER_MEMORY_REGION",
                            "KVM_CREATE_VCPU",
                            "KVM_IOEVENTFD",
                        ]
                        .into_iter()
                        .find(|asked| line.contains("ioctl(") && line.contains(asked))
                    })
                    .collect();
            }
            assert!(Instant::now() < deadline, "the trace never ended:\n{text}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The memory slots and vCPUs that were asked for after the first I/O event.
    fn behind_an_io_event<'a>(asked: &[&'a str]) -> Vec<&'a str> {
        let events = asked.iter().skip_while(|asked| **asked != "KVM_IOEVENTFD");
        let behind = events.filter(|asked| **asked != "KVM_IOEVENTFD");
        behind.copied().collect()
    }

    /// Each change of a VM's memory slots waits for the kernel once the VM has an I/O event, so a
    /// restore keeps its events until the last slot is set. What KVM is asked for is read from
    /// outside the VMM. A boot keeps none back: its own order shows that the check would see it.
    #[test]
    fn a_restore_sets_every_memory_slot_before_its_first_io_event() {
        let binary = need!(binary());
        let kernel = need!(env_path("AGENTRUN_FIRECRACKER_KERNEL"));
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let rootfs = need!(proof_root(dir));
        if std::env::var_os("AGENTRUN_FIRECRACKER_MMIO").is_some() {
            eprintln!("skipped: only the devices of a PCI guest have their events kept back");
            return;
        }
        if Command::new("strace").arg("-V").output().is_err() {
            eprintln!("skipped: strace is not installed");
            return;
        }
        let vmm = Vmm::start_traced(&binary, dir, "boot");
        vmm.call(ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 1,
            mem_size_mib: MEM_MIB,
            smt: false,
            track_dirty_pages: true,
        }));
        vmm.call(ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: "console=ttyS0 reboot=k panic=1 quiet init=/init".into(),
        }));
        // The guest ticks on its second drive.
        let data = dir.join("data.img");
        fs::File::create(&data).unwrap().set_len(DATA_SIZE).unwrap();
        for (id, path) in [("root", &rootfs), ("data", &data)] {
            vmm.call(ApiCall::Drive(Drive {
                drive_id: id.into(),
                path_on_host: path.display().to_string(),
                is_root_device: id == "root",
                is_read_only: id == "root",
                io_engine: DriveEngine::Async,
                rate_limiter: None,
                num_queues: None,
                discard: false,
                blk_size: 4096,
                topology: Topology {
                    physical_block_exp: 0,
                    alignment_offset: 0,
                    min_io_size: 0,
                    opt_io_size: 128,
                },
            }));
        }
        vmm.call(ApiCall::Vsock(Vsock {
            guest_cid: 3,
            uds_path: "vsock".into(),
        }));
        // Each has a memory slot of its own, set when its device is made.
        for lower in ["lower_0", "lower_1"] {
            let image = dir.join(lower);
            fs::File::create(&image).unwrap().set_len(2 << 20).unwrap();
            vmm.call(ApiCall::Pmem(Pmem {
                id: lower.into(),
                path_on_host: image.display().to_string(),
                root_device: false,
                read_only: true,
            }));
        }
        vmm.call(ApiCall::InstanceStart);
        vmm.await_console(0, "memory 1 ok", BOOT_WAIT);
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let (state, memory) = (dir.join("vm.state"), dir.join("memory"));
        fs::File::create(&memory)
            .unwrap()
            .set_len(MEM_MIB << 20)
            .unwrap();
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: state.display().to_string(),
            mem_file_path: memory.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: false,
            mem_file_skip_zero: false,
        }));
        let booted = registrations(vmm, dir, "boot");
        assert!(!behind_an_io_event(&booted).is_empty(), "{booted:?}");

        let vmm = Vmm::start_traced(&binary, dir, "restore");
        vmm.call(ApiCall::SnapshotLoad(SnapshotLoad {
            snapshot_path: state.display().to_string(),
            mem_backend: MemBackend {
                backend_type: MemBackendType::File,
                backend_path: memory.display().to_string(),
            },
            track_dirty_pages: false,
            resume_vm: true,
            huge_pages: HugePages::None,
            vsock_override: VsockOverride {
                uds_path: "vsock.restored".into(),
            },
            network_overrides: Vec::new(),
            mem_runs: None,
        }));
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        vmm.await_console(0, "memory ", TICK_WAIT);
        let restored = registrations(vmm, dir, "restore");
        let count = |what: &str| restored.iter().filter(|asked| **asked == what).count();
        assert!(
            count("KVM_SET_USER_MEMORY_REGION") > 2 && count("KVM_IOEVENTFD") > 2,
            "{restored:?}"
        );
        assert!(behind_an_io_event(&restored).is_empty(), "{restored:?}");
    }

    const MEM_MIB: u64 = 256;
    const DATA_SIZE: u64 = 64 << 20;
    const SCRATCH_SIZE: u64 = 16 << 20;

    /// Boots the test's guest in `dir` (its kernel, its root read-only, a data drive on the local
    /// COW engine over two queues, a scratch drive on the async engine, a vsock) with dirty page
    /// tracking on; its vCPU threads go into `cgroup` where one is given.
    fn boot(
        binary: &Path,
        kernel: &Path,
        rootfs: &Path,
        dir: &Path,
        cgroup: Option<&VcpuCgroup>,
    ) -> Vmm {
        let topology = Topology {
            physical_block_exp: 0,
            alignment_offset: 0,
            min_io_size: 0,
            opt_io_size: 128,
        };
        let drives = |root: &Path| {
            [
                ApiCall::Drive(Drive {
                    drive_id: "root".into(),
                    path_on_host: root.display().to_string(),
                    is_root_device: true,
                    is_read_only: true,
                    io_engine: DriveEngine::Async,
                    rate_limiter: None,
                    num_queues: None,
                    discard: false,
                    blk_size: 4096,
                    topology,
                }),
                ApiCall::Drive(Drive {
                    drive_id: "data".into(),
                    path_on_host: "data.drive".into(),
                    is_root_device: false,
                    is_read_only: false,
                    io_engine: DriveEngine::LocalCow,
                    rate_limiter: None,
                    num_queues: Some(2),
                    discard: true,
                    blk_size: 4096,
                    topology,
                }),
                ApiCall::Drive(Drive {
                    drive_id: "scratch".into(),
                    path_on_host: "scratch.img".into(),
                    is_root_device: false,
                    is_read_only: false,
                    io_engine: DriveEngine::Async,
                    rate_limiter: None,
                    num_queues: None,
                    discard: true,
                    blk_size: 4096,
                    topology,
                }),
            ]
        };

        // Boot.
        fs::File::create(dir.join("data.base"))
            .unwrap()
            .set_len(DATA_SIZE)
            .unwrap();
        writer(dir, "data.cow", ParentKind::RawFile, "data.base", DATA_SIZE);
        std::os::unix::fs::symlink("data.cow", dir.join("data.drive")).unwrap();
        fs::File::create(dir.join("scratch.img"))
            .unwrap()
            .set_len(SCRATCH_SIZE)
            .unwrap();
        let vmm = {
            let threads = cgroup.map(|c| c.threads.join("cgroup.threads"));
            let vmm = Vmm::start(binary, dir, "boot", threads.as_deref());
            if let Some(cgroup) = cgroup {
                fs::write(cgroup.domain.join("cgroup.procs"), vmm.pid().to_string()).unwrap();
            }
            vmm
        };
        vmm.call(ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 2,
            mem_size_mib: MEM_MIB,
            smt: false,
            track_dirty_pages: true,
        }));
        if cgroup.is_some() {
            vmm.call(ApiCall::VcpuCgroup(VcpuCgroupBody { confine: true }));
        }
        vmm.call(ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: "console=ttyS0 reboot=k panic=1 quiet init=/init".into(),
        }));
        for drive in drives(rootfs) {
            vmm.call(drive);
        }
        vmm.call(ApiCall::Vsock(Vsock {
            guest_cid: 3,
            uds_path: "vsock".into(),
        }));
        vmm.call(ApiCall::InstanceStart);
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        vmm
    }

    /// A guest on a root image whose init exercises its drives and ticks on the console (the proof
    /// image: its init writes `agentrun-guest: ...` lines), captured, cut and restored with the
    /// changes a node relies on: a VM and threads created ahead, vCPU threads confined, a local COW
    /// data drive of two queues and a raw `Async` drive, both with discard and zero-out, a vsock
    /// device, rounds, diff snapshots into a layer at an offset with direct I/O, a cut of the drive
    /// to a child, and a restore with data runs, read advice and the pagemap as its source of
    /// written pages.
    #[test]
    fn a_guest_boots_is_captured_cut_and_restored() {
        let binary = need!(binary());
        let kernel = need!(env_path("AGENTRUN_FIRECRACKER_KERNEL"));
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let rootfs = need!(proof_root(dir));
        let cgroup = VcpuCgroup::make(&format!("agentrun-binary-test-{}", std::process::id()));
        if cgroup.is_none() {
            eprintln!("the vCPU cgroup is not exercised: it needs root and cgroup v2");
        }
        let vmm = boot(&binary, &kernel, &rootfs, dir, cgroup.as_ref());
        let info = vmm.await_console(0, "vdb size=", BOOT_WAIT);
        assert!(
            info.contains(&format!("size={}", DATA_SIZE / 512)),
            "{info}"
        );
        assert!(info.contains("nr_queues=2"), "{info}");
        assert!(!info.contains("discard_max=0 "), "{info}");
        assert!(!info.contains("write_zeroes_max=0 "), "{info}");
        let info = vmm.await_console(0, "vdc size=", BOOT_WAIT);
        assert!(
            info.contains(&format!("size={}", SCRATCH_SIZE / 512)),
            "{info}"
        );
        assert!(!info.contains("write_zeroes_max=0 "), "{info}");
        for drive in ["vdb", "vdc"] {
            for step in [
                "readback ok",
                "zeroout ok",
                "discard ok",
                "untouched MiB ok",
            ] {
                vmm.await_console(0, &format!("{drive} {step}"), BOOT_WAIT);
            }
        }
        vmm.await_console(0, "tick 2 prev=00000001", BOOT_WAIT);
        let mark = vmm.console_text().len();
        vmm.await_tick(mark);
        if let Some(cgroup) = &cgroup {
            let mut names = cgroup.thread_names();
            // A newer kernel runs its worker for large pages as a thread of the VMM, which it
            // starts from a vCPU, and so in that one's cgroup.
            names.retain(|name| !name.starts_with("kvm-nx-lpage"));
            assert_eq!(names.len(), 2, "{names:?}");
            assert!(names.iter().all(|n| n.starts_with("fc_vcpu")), "{names:?}");
        }

        // A round while the guest runs.
        let round = dir.join("round.set");
        fs::File::create(&round).unwrap();
        vmm.call(ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: round.display().to_string(),
        }));
        assert_eq!(&fs::read(&round).unwrap()[..8], b"ARDIRTY1");
        vmm.call(ApiCall::DirtyPagesRestore(DirtyBitmap {
            bitmap_path: round.display().to_string(),
        }));

        // A capture: pause, a diff (the first holds every page written since the boot) with direct
        // I/O, a cut of the data drive to a child, resume.
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let memory = dir.join("memory.1");
        // The VMM writes into a memory file the node made at its size, and never creates one.
        fs::File::create(&memory)
            .unwrap()
            .set_len(MEM_MIB << 20)
            .unwrap();
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: dir.join("vm.1").display().to_string(),
            mem_file_path: memory.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: true,
            mem_file_skip_zero: false,
        }));
        assert_eq!(fs::metadata(&memory).unwrap().len(), MEM_MIB << 20);
        writer(
            dir,
            "data.1.cow",
            ParentKind::SealedDelta,
            "data.cow",
            DATA_SIZE,
        );
        vmm.call(ApiCall::PatchDrive(DriveUpdate {
            drive_id: "data".into(),
            path_on_host: Some(dir.join("data.1.cow").display().to_string()),
            rate_limiter: None,
        }));
        assert!(sealed(&dir.join("data.cow")));
        assert!(!sealed(&dir.join("data.1.cow")));
        let mark = vmm.console_text().len();
        vmm.call(ApiCall::PatchVm(VmRunState::Resumed));
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        let tick = vmm.await_tick(mark);
        let mark = vmm.console_text().len();
        assert!(vmm.await_tick(mark) > tick);

        // A second diff, of the pages written since the first, into a layer at an offset.
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let layer = dir.join("memory.2");
        let offset: u64 = 2 << 20;
        fs::File::create(&layer)
            .unwrap()
            .set_len(offset + (MEM_MIB << 20))
            .unwrap();
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: dir.join("vm.2").display().to_string(),
            mem_file_path: layer.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: Some(offset),
            mem_file_direct: true,
            mem_file_skip_zero: false,
        }));
        assert_eq!(
            fs::metadata(&layer).unwrap().len(),
            offset + (MEM_MIB << 20)
        );
        let head = fs::read(&layer).unwrap();
        assert!(head[..offset as usize].iter().all(|b| *b == 0));

        // Updates back to back on the two-queue drive while the guest is paused: a seal in
        // place, a cut to a child, then the guest's writes into the child and the child's seal.
        // Every update reaches each queue, the idle ones included.
        let patch = |name: &str| {
            vmm.call(ApiCall::PatchDrive(DriveUpdate {
                drive_id: "data".into(),
                path_on_host: Some(dir.join(name).display().to_string()),
                rate_limiter: None,
            }));
        };
        patch("data.1.cow");
        assert!(sealed(&dir.join("data.1.cow")));
        writer(
            dir,
            "data.3.cow",
            ParentKind::SealedDelta,
            "data.1.cow",
            DATA_SIZE,
        );
        patch("data.3.cow");
        assert!(!sealed(&dir.join("data.3.cow")));
        let mark = vmm.console_text().len();
        vmm.call(ApiCall::PatchVm(VmRunState::Resumed));
        let tick = vmm.await_tick(mark);
        let mark = vmm.console_text().len();
        assert!(vmm.await_tick(mark) > tick);
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        patch("data.3.cow");
        assert!(sealed(&dir.join("data.3.cow")));
        let child = fs::File::open(dir.join("data.3.cow")).unwrap();
        let io = agentrun_cow::PositionalIo::new(child.try_clone().unwrap());
        let header = agentrun_cow::file::read_header(&io).unwrap();
        let map = agentrun_cow::file::load_sealed_map(&child, &io, &header).unwrap();
        assert!(
            map.owned().next().is_some(),
            "the guest's writes after the cut are in the child"
        );
        drop(vmm);

        // A restore of the first capture over a new writer of the sealed drive.
        writer(
            dir,
            "data.2.cow",
            ParentKind::SealedDelta,
            "data.cow",
            DATA_SIZE,
        );
        fs::remove_file(dir.join("data.drive")).unwrap();
        std::os::unix::fs::symlink("data.2.cow", dir.join("data.drive")).unwrap();
        // The node indexes the sealed parent of a writer before a VMM opens it.
        let drive = agentrun_chains::Drive::new(
            agentrun_chains::root::VmDir::at(dir),
            0,
            &dir.join("data.drive"),
        );
        agentrun_chains::ensure_parent_index(&drive).unwrap();
        let vmm = Vmm::start(&binary, dir, "restore", None);
        let pagemap = fs::File::open(format!("/proc/{}/pagemap", vmm.pid())).unwrap();
        vmm.call_lending(
            ApiCall::WrittenPages(WrittenPages {
                source: WrittenPagesSource::Pagemap,
            }),
            &[std::os::fd::AsFd::as_fd(&pagemap)],
        );
        drop(pagemap);
        vmm.call(ApiCall::MemoryReadAdvice(MemoryReadAdvice {
            advice: ReadAdvice::Random,
        }));
        vmm.call(ApiCall::SnapshotLoad(SnapshotLoad {
            snapshot_path: dir.join("vm.1").display().to_string(),
            mem_backend: MemBackend {
                backend_type: MemBackendType::File,
                backend_path: memory.display().to_string(),
            },
            track_dirty_pages: true,
            resume_vm: true,
            huge_pages: HugePages::None,
            vsock_override: VsockOverride {
                uds_path: "vsock.restored".into(),
            },
            network_overrides: Vec::new(),
            mem_runs: Some(vec![[0, MEM_MIB << 20]]),
        }));
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        let tick = vmm.await_tick(0);
        let mark = vmm.console_text().len();
        assert!(vmm.await_tick(mark) > tick);
        // The restored guest's pages are found from the pagemap.
        let round = dir.join("restored.set");
        fs::File::create(&round).unwrap();
        vmm.call(ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: round.display().to_string(),
        }));
        assert_eq!(&fs::read(&round).unwrap()[..8], b"ARDIRTY1");
        assert!(!sealed(&dir.join("data.2.cow")));
    }

    /// The guest's memory layout on this host.
    fn layout() -> MemoryLayout {
        let arch = if cfg!(target_arch = "aarch64") {
            GuestArch::Aarch64
        } else {
            GuestArch::X86_64
        };
        MemoryLayout::derive(arch, MEM_MIB, 0, 4096).unwrap()
    }

    /// One harvest on `vmm`, whose working directory is `dir`, through the directory a round
    /// lends: the set read back.
    fn harvest(vmm: &Vmm, dir: &Path) -> DirtySet {
        let lent = LentSet::prepare(dir, None, &[]).unwrap();
        vmm.call(ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: rounds::bitmap_path(),
        }));
        let set = lent.read().unwrap();
        lent.remove().unwrap();
        set
    }

    /// Copies the pages of `set` from the memory of `vmm` into `out` at their image offsets, as a
    /// round does; answers the pages copied.
    fn copy_set(vmm: &Vmm, set: &DirtySet, out: &fs::File) -> u64 {
        let runs = rounds::page_runs(set, &layout()).unwrap();
        let report =
            rounds::copy_runs(&ProcessMemory { pid: vmm.pid() }, &runs, set.page_size, out)
                .unwrap();
        assert_eq!(report.unreadable, 0, "pages of a set could not be read");
        report.pages
    }

    /// The guest addresses of the pages of the paused guest of `vmm` that `image` does not hold.
    fn pages_not_held(vmm: &Vmm, set: &DirtySet, image: &Path) -> Vec<u64> {
        let layout = layout();
        let file = fs::read(image).unwrap();
        let mut differ = Vec::new();
        let mut page = vec![0u8; 4096];
        for slot in &set.slots {
            for index in 0..slot.size / 4096 {
                let guest = slot.guest_address + index * 4096;
                let read = rounds::RemoteMemory::read(
                    &ProcessMemory { pid: vmm.pid() },
                    &[(slot.host_address + index * 4096, 4096)],
                    &mut page,
                )
                .unwrap();
                assert_eq!(read, 4096);
                let at = usize::try_from(layout.file_offset(guest).unwrap()).unwrap();
                if file[at..at + 4096] != page[..] {
                    differ.push(guest);
                }
            }
        }
        differ
    }

    /// A booted guest that ticks and writes its data drive, moved as a running handoff moves it:
    /// rounds harvested and copied while it runs, then paused, the last set copied and a diff
    /// snapshot merged into the same file. The file then holds every page of the paused guest,
    /// and a VMM restored from it runs the guest on: its vsock device resets its transport and the
    /// guest ticks.
    #[test]
    fn a_guest_moved_with_rounds_runs_on_from_its_rounds_and_stop() {
        let binary = need!(binary());
        let kernel = need!(env_path("AGENTRUN_FIRECRACKER_KERNEL"));
        if !is_root() {
            eprintln!("skipped: reading the VMM's memory needs root");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let rootfs = need!(proof_root(dir));
        let vmm = boot(&binary, &kernel, &rootfs, dir, None);
        vmm.await_console(0, "tick 2 prev=00000001", BOOT_WAIT);

        // The rounds, while the guest runs; the first holds every page written since the boot.
        let memory = dir.join("moved.memory");
        let out = fs::File::create(&memory).unwrap();
        out.set_len(MEM_MIB << 20).unwrap();
        let mut copied = Vec::new();
        for _ in 0..3 {
            let set = harvest(&vmm, dir);
            copied.push(copy_set(&vmm, &set, &out));
            std::thread::sleep(Duration::from_millis(300));
        }
        assert!(copied[0] > 0, "the first round copied nothing");

        // The stop: paused, the last set copied, the VMM's own diff merged into the same file.
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let last = harvest(&vmm, dir);
        copy_set(&vmm, &last, &out);
        drop(out);
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: dir.join("moved.vmstate").display().to_string(),
            mem_file_path: memory.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: true,
            mem_file_skip_zero: false,
        }));
        let missing = pages_not_held(&vmm, &last, &memory);
        assert!(
            missing.is_empty(),
            "the rounds and the stop lost {} pages of the guest (rounds copied {copied:?} pages, the stop {}): {:#x?}",
            missing.len(),
            last.slots.iter().map(DirtySlot::written_count).sum::<u64>(),
            &missing[..missing.len().min(16)]
        );
        writer(
            dir,
            "data.1.cow",
            ParentKind::SealedDelta,
            "data.cow",
            DATA_SIZE,
        );
        vmm.call(ApiCall::PatchDrive(DriveUpdate {
            drive_id: "data".into(),
            path_on_host: Some(dir.join("data.1.cow").display().to_string()),
            rate_limiter: None,
        }));
        assert!(sealed(&dir.join("data.cow")));
        drop(vmm);

        // The restore, over a new writer of the sealed drive.
        writer(
            dir,
            "data.2.cow",
            ParentKind::SealedDelta,
            "data.cow",
            DATA_SIZE,
        );
        fs::remove_file(dir.join("data.drive")).unwrap();
        std::os::unix::fs::symlink("data.2.cow", dir.join("data.drive")).unwrap();
        let drive = agentrun_chains::Drive::new(
            agentrun_chains::root::VmDir::at(dir),
            0,
            &dir.join("data.drive"),
        );
        agentrun_chains::ensure_parent_index(&drive).unwrap();
        let vmm = Vmm::start(&binary, dir, "moved", None);
        vmm.call(ApiCall::SnapshotLoad(SnapshotLoad {
            snapshot_path: dir.join("moved.vmstate").display().to_string(),
            mem_backend: MemBackend {
                backend_type: MemBackendType::File,
                backend_path: memory.display().to_string(),
            },
            track_dirty_pages: true,
            resume_vm: true,
            huge_pages: HugePages::None,
            vsock_override: VsockOverride {
                uds_path: "vsock.moved".into(),
            },
            network_overrides: Vec::new(),
            mem_runs: None,
        }));
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        let tick = vmm.await_tick(0);
        let mark = vmm.console_text().len();
        assert!(vmm.await_tick(mark) > tick);
        let log = fs::read_to_string(&vmm.log).unwrap();
        assert!(
            !log.contains("Failed to send the transport reset"),
            "the restored vsock device found no event buffer:\n{log}"
        );
    }
}
