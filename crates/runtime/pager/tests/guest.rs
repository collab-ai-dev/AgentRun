#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The handler of page faults under a real guest: a Firecracker VM restored with its whole memory
//! missing, whose faults are answered by a process of its own from a chain of two generations, part of
//! it played back behind the guest. The guest checks and writes its memory each second and gives pages
//! back to a balloon that grows and shrinks, while its handler is killed and replaced again and again.
//!
//! Needs Linux, root (a descriptor that answers the faults of KVM, and the one a successor takes from
//! the VMM), `/dev/kvm`, the Firecracker binary (`AGENTRUN_FIRECRACKER_BINARY`) and a guest kernel
//! (`AGENTRUN_FIRECRACKER_KERNEL`). The guest's root is `AGENTRUN_FIRECRACKER_ROOTFS`, or where it is
//! unset the ext4 proof image that `scripts/guest/build-proof-image.sh` builds; its `/init`
//! (`scripts/guest/proof-init.c`) says each second `agentrun-guest: memory <n> ok`.
//! `AGENTRUN_FIRECRACKER_MMIO` starts the guest on virtio-mmio instead of PCI. The test is skipped,
//! saying why, where one of them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::fs;
    use std::os::unix::fs::FileExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use agentrun_artifact_format::{GenerationBitmap, ObjectName, PAGE_SIZE};
    use agentrun_error::BoxError;
    use agentrun_pager::{
        DataReader, FaultEnd, GenerationChain, GenerationPages, HandshakeSocket, METRICS,
        PageFetch, Pager, PagerParts, PagerSettings, PeerIdentity, PlaybackInstall, Records,
        VmRecord, VmmWatch, read_start_time, take_over, write_replacing,
    };
    use agentrun_remote_reads::{BoxFuture, ObjectRef, ReadKind};
    use agentrun_vmm_firecracker::api::model::{
        Balloon, BalloonUpdate, BootSource, Drive, DriveEngine, HugePages, InstanceInfo,
        MachineConfig, MemBackend, MemBackendType, SnapshotCreate, SnapshotLoad, SnapshotType,
        Topology, VmRunState, Vsock, VsockOverride,
    };
    use agentrun_vmm_firecracker::api::{ApiCall, ApiClient};
    use rustix::process::{Pid, Signal, WaitOptions};
    use serde::{Deserialize, Serialize};

    /// The guest's memory: the image the handler serves.
    const MEM_MIB: u64 = 256;
    const PAGES: u64 = (MEM_MIB << 20) / PAGE_SIZE;
    /// One API request.
    const BOUND: Duration = Duration::from_secs(10);
    /// How long the guest has to boot: generous, for nested virtualization.
    const BOOT_WAIT: Duration = Duration::from_secs(180);
    /// How long a check of the guest's memory may take to show.
    const CHECK_WAIT: Duration = Duration::from_secs(30);
    /// The bound on one fault: past it a handler ends, and the guest stands still.
    const FAULT_BOUND: Duration = Duration::from_secs(5);
    /// What a read of the chain takes, so that a kill meets reads on their way.
    const READ_TIME: Duration = Duration::from_millis(2);
    /// Names the directory of the run to the handler, which is this program run anew.
    const ROLE: &str = "AGENTRUN_PAGER_TEST_HANDLER";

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

    fn env_path(name: &str) -> Result<PathBuf, String> {
        let path = std::env::var_os(name)
            .map(PathBuf::from)
            .ok_or_else(|| format!("{name} is not set"))?;
        if path.exists() {
            Ok(path)
        } else {
            Err(format!(
                "{name} names {}, which is not there",
                path.display()
            ))
        }
    }

    fn host() -> Result<(), String> {
        if !rustix::process::geteuid().is_root() {
            return Err("the guest's faults and the takeover need root".into());
        }
        let kvm = fs::File::options().read(true).write(true).open("/dev/kvm");
        kvm.map(drop)
            .map_err(|error| format!("/dev/kvm cannot be opened: {error}"))
    }

    fn proof_root(dir: &Path) -> Result<PathBuf, String> {
        const VARIABLE: &str = "AGENTRUN_FIRECRACKER_ROOTFS";
        if std::env::var_os(VARIABLE).is_some() {
            return env_path(VARIABLE);
        }
        let image = dir.join("proof.ext4");
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../scripts/guest/build-proof-image.sh");
        let build = |check: &[&str]| {
            let mut command = Command::new("bash");
            command.arg(&script).args(check).arg("--ext4").arg(&image);
            command.stdin(Stdio::null()).output().unwrap()
        };
        let check = build(&["--check"]);
        if !check.status.success() {
            return Err(format!(
                "{VARIABLE} is not set, and this host cannot build the proof image: {}",
                String::from_utf8_lossy(&check.stderr).trim()
            ));
        }
        let built = build(&[]);
        let said = String::from_utf8_lossy(&built.stderr);
        assert!(built.status.success(), "no proof image:\n{said}");
        Ok(image)
    }

    // ------------------------------------------------------------ the handler's process

    /// A generation of the chain by its files in the run's directory.
    const GENERATIONS: [&str; 2] = ["base", "top"];

    fn object(generation: usize) -> ObjectName {
        ObjectName::parse(&format!(
            "sha256:{}",
            format!("{:02x}", generation + 1).repeat(32)
        ))
        .unwrap()
    }

    /// The objects of the chain, each a file, read as slowly as a near store answers.
    struct Files(HashMap<ObjectName, fs::File>);

    impl DataReader for Files {
        fn read<'a>(
            &'a self,
            object: &'a ObjectRef,
            offset: u64,
            buf: &'a mut [u8],
            _kind: ReadKind,
        ) -> BoxFuture<'a, Result<(), BoxError>> {
            Box::pin(async move {
                tokio::time::sleep(READ_TIME).await;
                self.0[&object.name].read_exact_at(buf, offset).unwrap();
                Ok(())
            })
        }
    }

    /// What a handler says of itself while it serves.
    #[derive(Debug, Default, Serialize, Deserialize)]
    struct Report {
        faults: u64,
        read: u64,
        played: u64,
        /// The pages given back of all handlers so far, and the discards that this one read.
        removed: u64,
        discards: u64,
    }

    /// The handler of a VMM, as the process that serves memory runs it: the first takes the VMM's
    /// handshake, a later one what the first left. It ends with the VMM.
    fn serve(dir: &Path) {
        let peer: PeerIdentity =
            serde_json::from_slice(&fs::read(dir.join("peer.json")).unwrap()).unwrap();
        let mut files = HashMap::new();
        let (mut generations, mut fetches) = (Vec::new(), Vec::new());
        for (at, name) in GENERATIONS.iter().enumerate() {
            let bitmap = |kind: &str| {
                let bytes = fs::read(dir.join(format!("{name}.{kind}"))).unwrap();
                GenerationBitmap::decode(&bytes, PAGES).unwrap()
            };
            generations.push(GenerationPages {
                owned: bitmap("owned"),
                zero: bitmap("zero"),
            });
            let data = fs::File::open(dir.join(format!("{name}.data"))).unwrap();
            fetches.push(PageFetch::Raw {
                object: ObjectRef::new(object(at), data.metadata().unwrap().len()),
            });
            files.insert(object(at), data);
        }
        let chain = GenerationChain::from_bitmaps(PAGES, generations).unwrap();
        let records = Records::in_dir(dir);
        let first = !dir.join("pager.vm.json").exists();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (uffd, regions, journal, mark, removed, _socket);
            if first {
                let socket = HandshakeSocket::bind(&dir.join("pager.sock"), peer).unwrap();
                let armed = socket.accept(PAGES * PAGE_SIZE).await.unwrap();
                let vm = VmRecord::new(peer, &armed.regions);
                (journal, mark) = records.begin(&vm).unwrap();
                (uffd, regions, removed) = (armed.uffd, armed.regions, None);
                _socket = Some(armed.socket);
            } else {
                let left = records.inherit(&peer, PAGES).unwrap();
                uffd = take_over(peer.pid, peer.start_time).unwrap();
                (journal, mark) = (left.journal, left.mark);
                (regions, removed) = (left.regions, Some(left.removed));
                _socket = None;
            }
            let pager = Pager::new(PagerParts {
                chain,
                fetches,
                data: Arc::new(Files(files)),
                regions,
                uffd,
                journal: Some(journal),
                mark: Some(mark),
                // The lower half of the memory; the guest's faults bring the rest.
                playback: PlaybackInstall {
                    plan: vec![0..PAGES / 4, PAGES / 4..PAGES / 2],
                    at_once: 4,
                },
                settings: PagerSettings {
                    deadline: FAULT_BOUND,
                    ..PagerSettings::default()
                },
                metrics: &METRICS,
            })
            .unwrap();
            if let Some(removed) = removed {
                pager.inherit(&removed).unwrap();
            }
            let report = {
                let (pager, path) = (Arc::clone(&pager), dir.join("report.json"));
                async move {
                    loop {
                        let report = Report {
                            faults: METRICS.faults(),
                            read: pager.read_record().reads() as u64,
                            played: METRICS.pages_played(),
                            removed: pager.removed().count(),
                            discards: METRICS.ranges_removed(),
                        };
                        write_replacing(&path, &serde_json::to_vec(&report).unwrap()).unwrap();
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
            };
            let receipt = dir.join("pager.armed.json");
            let armed = || write_replacing(&receipt, b"{}");
            let vmm = VmmWatch::of(&peer).unwrap();
            tokio::select! {
                end = pager.serve(Some(Box::new(armed)), !first, vmm.ended()) => {
                    assert_eq!(end.unwrap(), FaultEnd::VmmExited);
                }
                _ = report => {}
            }
        });
    }

    /// Serves where the test below started this program for it, and is nothing else.
    #[test]
    fn handler() {
        if let Some(dir) = std::env::var_os(ROLE) {
            serve(Path::new(&dir));
        }
    }

    // ------------------------------------------------------------ the run

    /// A process of the run, ended with it.
    struct Ended(Child);

    impl Drop for Ended {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Vmm {
        process: Ended,
        client: ApiClient,
        console: PathBuf,
    }

    impl Vmm {
        fn start(binary: &Path, dir: &Path, name: &str) -> Vmm {
            let socket = dir.join(format!("{name}.sock"));
            let console = dir.join(format!("{name}.console"));
            let mut command = Command::new(binary);
            command.arg("--api-sock").arg(&socket).args(["--id", name]);
            if std::env::var_os("AGENTRUN_FIRECRACKER_MMIO").is_none() {
                command.arg("--enable-pci");
            }
            let child = command
                .current_dir(dir)
                .stdin(Stdio::null())
                .stdout(fs::File::create(&console).unwrap())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let process = Ended(child);
            let deadline = Instant::now() + Duration::from_secs(5);
            while std::os::unix::net::UnixStream::connect(&socket).is_err() {
                assert!(Instant::now() < deadline, "the VMM did not listen");
                std::thread::sleep(Duration::from_millis(5));
            }
            Vmm {
                process,
                client: ApiClient::new(socket),
                console,
            }
        }

        fn call(&self, call: ApiCall) {
            if let Err(error) = self.client.call(&call, &[], BOUND) {
                panic!("{error}\n{}", self.account());
            }
        }

        fn said(&self) -> String {
            String::from_utf8_lossy(&fs::read(&self.console).unwrap_or_default()).into_owned()
        }

        /// What a failure is read from: the console, and what each handler so far said.
        fn account(&self) -> String {
            let logs = logs(self.console.parent().unwrap());
            format!("--- console ---\n{}\n--- handlers ---\n{logs}", self.said())
        }

        /// Waits for `checks` checks of the guest's memory that begin after now; each found what was
        /// written.
        fn await_checks(&self, checks: usize, within: Duration) {
            let before = self.said().matches("agentrun-guest: memory ").count();
            let deadline = Instant::now() + within;
            loop {
                let said = self.said();
                let whole = &said[..said.rfind('\n').map_or(0, |end| end + 1)];
                let lines = (whole.lines()).filter(|l| l.contains("agentrun-guest: memory "));
                let lines: Vec<_> = lines.collect();
                if let Some(bad) = lines.iter().find(|line| !line.contains(" ok")) {
                    panic!("the guest found other memory than it wrote: {bad}");
                }
                // The one that runs now may have begun before.
                if lines.len() > before + checks {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "{} checks, and {before} before\n{}",
                    lines.len(),
                    self.account()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Boots the guest, runs it until it checked its memory twice, and captures it into `vm.state`
    /// and `vm.memory`.
    fn capture(binary: &Path, kernel: &Path, root: &Path, dir: &Path) {
        let data = fs::File::create(dir.join("data.img")).unwrap();
        data.set_len(64 << 20).unwrap();
        let drive = |id: &str, path: &Path, root: bool| {
            ApiCall::Drive(Drive {
                drive_id: id.into(),
                path_on_host: path.display().to_string(),
                is_root_device: root,
                is_read_only: root,
                io_engine: DriveEngine::Sync,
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
            })
        };
        let vmm = Vmm::start(binary, dir, "boot");
        for call in [
            ApiCall::MachineConfig(MachineConfig {
                vcpu_count: 2,
                mem_size_mib: MEM_MIB,
                smt: false,
                track_dirty_pages: true,
            }),
            ApiCall::BootSource(BootSource {
                kernel_image_path: kernel.display().to_string(),
                boot_args: "console=ttyS0 reboot=k panic=1 quiet init=/init".into(),
            }),
            drive("root", root, true),
            drive("data", &dir.join("data.img"), false),
            ApiCall::Balloon(Balloon {
                amount_mib: 0,
                deflate_on_oom: true,
                stats_polling_interval_s: 0,
                free_page_reporting: true,
                free_page_hinting: false,
            }),
            ApiCall::Vsock(Vsock {
                guest_cid: 3,
                uds_path: "vsock.boot".into(),
            }),
            ApiCall::InstanceStart,
        ] {
            vmm.call(call);
        }
        vmm.await_checks(2, BOOT_WAIT);
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        // The VMM writes into a file of the memory's size and makes none.
        let memory = fs::File::create(dir.join("vm.memory")).unwrap();
        memory.set_len(PAGES * PAGE_SIZE).unwrap();
        vmm.call(ApiCall::SnapshotCreate(SnapshotCreate {
            snapshot_type: SnapshotType::Diff,
            snapshot_path: dir.join("vm.state").display().to_string(),
            mem_file_path: dir.join("vm.memory").display().to_string(),
            sync_snapshot_files: false,
            mem_file_offset: None,
            mem_file_direct: false,
            mem_file_skip_zero: true,
        }));
    }

    /// Lays the captured memory out as a chain: the base owns every page, one in seven of them with
    /// bytes that are not the guest's, and the top generation owns those as they are.
    fn lay_out(dir: &Path) {
        let memory = fs::read(dir.join("vm.memory")).unwrap();
        assert_eq!(memory.len() as u64, PAGES * PAGE_SIZE);
        for (at, name) in GENERATIONS.iter().enumerate() {
            let (mut owned, mut zero) =
                (GenerationBitmap::new(PAGES), GenerationBitmap::new(PAGES));
            let mut data = Vec::new();
            for (page, bytes) in memory.chunks_exact(PAGE_SIZE as usize).enumerate() {
                let (page, newer) = (page as u64, page % 7 == 3);
                if at == 1 && !newer {
                    continue;
                }
                owned.set(page);
                if at == 0 && newer {
                    data.extend([0xa5; PAGE_SIZE as usize]);
                } else if bytes.iter().all(|byte| *byte == 0) {
                    zero.set(page);
                } else {
                    data.extend_from_slice(bytes);
                }
            }
            let file = |kind: &str| dir.join(format!("{name}.{kind}"));
            fs::write(file("owned"), owned.encode()).unwrap();
            fs::write(file("zero"), zero.encode()).unwrap();
            fs::write(file("data"), data).unwrap();
        }
        fs::remove_file(dir.join("vm.memory")).unwrap();
    }

    fn start_handler(dir: &Path, number: usize) -> Ended {
        let _ = fs::remove_file(dir.join("report.json"));
        let _ = fs::remove_file(dir.join("pager.armed.json"));
        let log = fs::File::create(dir.join(format!("handler.{number}.log"))).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "linux::handler", "--nocapture"])
            .env(ROLE, dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        Ended(child)
    }

    fn await_file(dir: &Path, name: &str, handler: &mut Ended) {
        let deadline = Instant::now() + BOUND;
        while !dir.join(name).exists() {
            let ended = handler.0.try_wait().unwrap();
            assert!(
                ended.is_none() && Instant::now() < deadline,
                "no {name}: the handler {ended:?}\n{}",
                logs(dir)
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn logs(dir: &Path) -> String {
        let logs = (1..).map(|number| dir.join(format!("handler.{number}.log")));
        logs.map_while(|path| fs::read_to_string(path).ok())
            .collect()
    }

    fn report(dir: &Path) -> Report {
        serde_json::from_slice(&fs::read(dir.join("report.json")).unwrap()).unwrap()
    }

    /// Kills the handler between two reads of its descriptor: one killed within a read, before what it
    /// read is recorded, has no successor.
    fn kill(dir: &Path, handler: &mut Ended) {
        let pid = Pid::from_child(&handler.0);
        let records = Records::in_dir(dir);
        loop {
            rustix::process::kill_process(pid, Signal::STOP).unwrap();
            let stopped = rustix::process::waitpid(Some(pid), WaitOptions::UNTRACED).unwrap();
            assert!(
                stopped.unwrap().1.stopped(),
                "the handler ended:\n{}",
                logs(dir)
            );
            if records.is_whole() {
                break;
            }
            rustix::process::kill_process(pid, Signal::CONT).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        handler.0.kill().unwrap();
        handler.0.wait().unwrap();
    }

    #[test]
    fn a_guest_reads_writes_and_gives_pages_back_while_its_handler_is_replaced() {
        need!(host());
        let binary = need!(env_path("AGENTRUN_FIRECRACKER_BINARY"));
        let kernel = need!(env_path("AGENTRUN_FIRECRACKER_KERNEL"));
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let root = need!(proof_root(dir));
        capture(&binary, &kernel, &root, dir);
        lay_out(dir);

        // The restored VMM holds no page; no vCPU runs before the handler is armed.
        let mut vmm = Vmm::start(&binary, dir, "restored");
        let pid = vmm.process.0.id() as i32;
        let peer = PeerIdentity {
            pid,
            start_time: read_start_time(pid).unwrap(),
            uid: rustix::process::getuid().as_raw(),
        };
        fs::write(dir.join("peer.json"), serde_json::to_vec(&peer).unwrap()).unwrap();
        let mut handler = start_handler(dir, 1);
        await_file(dir, "pager.sock", &mut handler);
        vmm.call(ApiCall::SnapshotLoad(SnapshotLoad {
            snapshot_path: dir.join("vm.state").display().to_string(),
            mem_backend: MemBackend {
                backend_type: MemBackendType::Uffd,
                backend_path: dir.join("pager.sock").display().to_string(),
            },
            track_dirty_pages: false,
            resume_vm: false,
            huge_pages: HugePages::None,
            vsock_override: VsockOverride {
                uds_path: "vsock.restored".into(),
            },
            network_overrides: Vec::new(),
            mem_runs: None,
        }));
        await_file(dir, "pager.armed.json", &mut handler);
        vmm.call(ApiCall::PatchVm(VmRunState::Resumed));

        // Each handler in turn: the balloon moves, and the handler is killed a while after, the first
        // one while it still plays the plan back. Nobody answers the guest for 200 ms.
        let mut seen = Vec::new();
        let rounds = [(48, 30), (0, 400), (96, 1_200), (16, 2_100)];
        for (at, (balloon, after)) in rounds.into_iter().enumerate() {
            vmm.call(ApiCall::PatchBalloon(BalloonUpdate {
                amount_mib: balloon,
            }));
            await_file(dir, "report.json", &mut handler);
            std::thread::sleep(Duration::from_millis(after));
            seen.push(report(dir));
            kill(dir, &mut handler);
            std::thread::sleep(Duration::from_millis(200));
            handler = start_handler(dir, at + 2);
            await_file(dir, "pager.armed.json", &mut handler);
            vmm.await_checks(2, CHECK_WAIT);
        }
        // The last one has work too: the balloon takes more pages once it serves.
        vmm.call(ApiCall::PatchBalloon(BalloonUpdate { amount_mib: 96 }));
        let deadline = Instant::now() + CHECK_WAIT;
        while report(dir).discards == 0 {
            assert!(Instant::now() < deadline, "{}", logs(dir));
            std::thread::sleep(Duration::from_millis(20));
        }
        vmm.await_checks(1, CHECK_WAIT);
        seen.push(report(dir));
        eprintln!("the handlers: {seen:?}");
        assert!(seen[0].played > 0, "nothing was played back: {seen:?}");
        for successor in &seen[1..] {
            assert_eq!(successor.played, 0, "{seen:?}");
            assert!(successor.faults + successor.discards > 0, "{seen:?}");
        }
        assert!(seen.iter().any(|one| one.read > 0), "{seen:?}");

        // What a capture takes: the balloon's pages at least, and all that the last handler knows.
        vmm.call(ApiCall::PatchVm(VmRunState::Paused));
        let info: InstanceInfo = (vmm.client).get(&ApiCall::GetInstanceInfo, BOUND).unwrap();
        assert_ne!(info.state, InstanceInfo::RUNNING);
        std::thread::sleep(Duration::from_millis(100));
        let given_back = Records::in_dir(dir).captured(PAGES).unwrap().count_ones();
        assert_eq!(given_back, report(dir).removed);
        assert!(given_back >= (64 << 20) / PAGE_SIZE, "{given_back} pages");

        // The handler ends with its VMM, and not as a failure.
        vmm.process.0.kill().unwrap();
        vmm.process.0.wait().unwrap();
        let deadline = Instant::now() + BOUND;
        let ended = loop {
            if let Some(ended) = handler.0.try_wait().unwrap() {
                break ended;
            }
            assert!(Instant::now() < deadline, "the handler outlives its VMM");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(ended.success(), "{ended}\n{}", logs(dir));
    }
}
