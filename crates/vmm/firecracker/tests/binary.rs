#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The driver against the Firecracker binary built with AgentRun's changes: its flags and state
//! format, the start-up proofs, and a booted guest that exercises the changes a node relies on.
//!
//! Needs Linux, the binary (`AGENTRUN_FIRECRACKER_BINARY`) and `/dev/kvm`; the boot also needs a
//! guest kernel (`AGENTRUN_FIRECRACKER_KERNEL`) and a root image (`AGENTRUN_FIRECRACKER_ROOTFS`),
//! and the direct I/O proof needs root (a loop device). Each test is skipped, saying why, where one
//! of them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    use agentrun_vmm_firecracker::api::model::{
        BootSource, DirtyBitmap, Drive, DriveEngine, DriveUpdate, InstanceInfo, MachineConfig,
        SnapshotCreate, SnapshotType, Topology, VmRunState,
    };
    use agentrun_vmm_firecracker::api::{ApiCall, ApiClient};
    use agentrun_vmm_firecracker::config::{BinaryFacts, DIRECT_IO_FLAG, STATE_FORMAT};
    use agentrun_vmm_firecracker::proofs::{self, MemoryRunsAnswer};

    const BOUND: Duration = Duration::from_secs(10);

    fn env_path(name: &str) -> Result<PathBuf, String> {
        let path = std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or_else(|| format!("{name} is not set"))?;
        if path.exists() {
            Ok(path)
        } else {
            Err(format!("{name} names {}, which does not exist", path.display()))
        }
    }

    fn binary() -> Result<PathBuf, String> {
        let binary = env_path("AGENTRUN_FIRECRACKER_BINARY")?;
        if fs::File::options().read(true).write(true).open("/dev/kvm").is_err() {
            return Err("/dev/kvm cannot be opened".into());
        }
        Ok(binary)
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

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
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
        let runtime = runtime();
        match proofs::memory_runs(&binary, dir.path(), runtime.handle()).unwrap() {
            MemoryRunsAnswer::RefusedTheFile(fault) => {
                assert!(fault.contains("snapshot"), "{fault}");
            }
            other => panic!("the binary does not take mem_runs: {other:?}"),
        }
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
        fs::File::create(&backing).unwrap().set_len(2 << 20).unwrap();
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
        let runtime = runtime();
        let direct = proofs::direct_io(&binary, dir.path(), &device, runtime.handle());
        let _ = Command::new("losetup").arg("-d").arg(&device).status();
        assert!(direct.unwrap(), "the loop drive is not open with O_DIRECT");
    }

    /// A running VMM of the test, killed when dropped.
    struct Vmm {
        child: Child,
        client: ApiClient,
        log: PathBuf,
    }

    impl Drop for Vmm {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Vmm {
        fn start(binary: &Path, dir: &Path, runtime: &tokio::runtime::Runtime) -> Vmm {
            let socket = dir.join("api.sock");
            let log = dir.join("vmm.log");
            fs::File::create(&log).unwrap();
            let child = Command::new(binary)
                .arg("--api-sock")
                .arg(&socket)
                .args(["--id", "binary-test", "--level", "Debug", "--log-path"])
                .arg(&log)
                .args(["--enable-pci", "--create-vm-ahead", "--threads-ahead"])
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while std::os::unix::net::UnixStream::connect(&socket).is_err() {
                assert!(Instant::now() < deadline, "the VMM did not listen");
                std::thread::sleep(Duration::from_millis(5));
            }
            Vmm {
                child,
                client: ApiClient::new(socket, runtime.handle().clone()),
                log,
            }
        }

        fn call(&self, call: ApiCall) {
            if let Err(error) = self.client.call(&call, &[], BOUND) {
                panic!(
                    "{error}\n--- VMM log ---\n{}",
                    fs::read_to_string(&self.log).unwrap_or_default()
                );
            }
        }

        fn state(&self) -> String {
            self.client
                .get::<InstanceInfo>(&ApiCall::GetInstanceInfo, BOUND)
                .unwrap()
                .state
        }
    }

    /// A local delta of `size` bytes over a raw base, in `dir`, and the drive's symlink to it.
    fn delta_drive(dir: &Path, size: u64) -> PathBuf {
        fs::File::create(dir.join("data.base"))
            .unwrap()
            .set_len(size)
            .unwrap();
        let header = DeltaHeader {
            size,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "data.base".into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&dir.join("data.cow"), &header).unwrap();
        let drive = dir.join("data.drive");
        std::os::unix::fs::symlink("data.cow", &drive).unwrap();
        drive
    }

    #[test]
    fn a_guest_boots_and_takes_the_changes_the_node_relies_on() {
        let binary = need!(binary());
        let kernel = need!(env_path("AGENTRUN_FIRECRACKER_KERNEL"));
        let rootfs = need!(env_path("AGENTRUN_FIRECRACKER_ROOTFS"));
        let dir = tempfile::tempdir().unwrap();
        let runtime = runtime();
        let vmm = Vmm::start(&binary, dir.path(), &runtime);
        let topology = Topology {
            physical_block_exp: 0,
            alignment_offset: 0,
            min_io_size: 0,
            opt_io_size: 128,
        };

        vmm.call(ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 2,
            mem_size_mib: 256,
            smt: false,
            track_dirty_pages: true,
        }));
        vmm.call(ApiCall::BootSource(BootSource {
            kernel_image_path: kernel.display().to_string(),
            boot_args: "console=ttyS0 reboot=k panic=1 ro".into(),
        }));
        vmm.call(ApiCall::Drive(Drive {
            drive_id: "root".into(),
            path_on_host: rootfs.display().to_string(),
            is_root_device: true,
            is_read_only: true,
            io_engine: DriveEngine::Async,
            rate_limiter: None,
            num_queues: None,
            discard: false,
            blk_size: 4096,
            topology,
        }));
        let drive = delta_drive(dir.path(), 64 << 20);
        vmm.call(ApiCall::Drive(Drive {
            drive_id: "data".into(),
            path_on_host: drive.file_name().unwrap().to_string_lossy().into_owned(),
            is_root_device: false,
            is_read_only: false,
            io_engine: DriveEngine::LocalCow,
            rate_limiter: None,
            num_queues: Some(2),
            discard: true,
            blk_size: 4096,
            topology,
        }));
        vmm.call(ApiCall::InstanceStart);
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
        // Let the guest boot and probe its drives.
        std::thread::sleep(Duration::from_secs(5));
        assert!(vmm.child.try_wait().unwrap().is_none(), "the VMM exited");

        // A round while the guest runs.
        let round = dir.path().join("round.set");
        fs::File::create(&round).unwrap();
        vmm.call(ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: round.display().to_string(),
        }));
        assert_eq!(&fs::read(&round).unwrap()[..8], b"ARDIRTY1");
        vmm.call(ApiCall::DirtyPagesRestore(DirtyBitmap {
            bitmap_path: round.display().to_string(),
        }));

        // A capture: pause, a diff into a layer at an offset with direct I/O, seal the drive.
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let layer = dir.path().join("memory.layer");
        let offset = 1 << 20;
        fs::File::create(&layer)
            .unwrap()
            .set_len(offset + (256 << 20))
            .unwrap();
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: dir.path().join("vm.state").display().to_string(),
            mem_file_path: layer.display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: Some(offset),
            mem_file_direct: true,
        }));
        assert_eq!(fs::metadata(&layer).unwrap().len(), offset + (256 << 20));
        vmm.call(ApiCall::PatchDrive(DriveUpdate {
            drive_id: "data".into(),
            path_on_host: Some(dir.path().join("data.cow").display().to_string()),
            rate_limiter: None,
        }));
        let header = fs::read(dir.path().join("data.cow")).unwrap();
        assert!(DeltaHeader::decode(&header[..4096]).unwrap().sealed);
        vmm.call(ApiCall::PatchVm(VmRunState::Resumed));
        assert_eq!(vmm.state(), InstanceInfo::RUNNING);
    }
}
