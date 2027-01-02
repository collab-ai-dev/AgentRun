#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The driver against a Cloud Hypervisor binary built with AgentRun's series: the feature list
//! the node qualifies, and the requests a stocked VMM takes before any guest exists.
//!
//! Needs Linux, `/dev/kvm` open for reading and writing, and the binary, named by
//! `AGENTRUN_CLOUD_HYPERVISOR_BINARY`. The booted guest also needs a guest kernel
//! (`AGENTRUN_CLOUD_HYPERVISOR_KERNEL`) and a squashfs root image:
//! `AGENTRUN_CLOUD_HYPERVISOR_ROOTFS`, or where it is unset the proof image
//! `scripts/guest/build-proof-image.sh` builds into the test's directory (where this host has the
//! builder's tools). The proof image's `/init` (`scripts/guest/proof-init.c`) reports on the
//! console, among its other lines: `agentrun-guest: <disk> readback ok` after a
//! write of its writable drive `vdb` read back, then each second `agentrun-guest: tick <n>
//! prev=<n-1 as 8 digits>` after writing `<n>` as 8 digits into block 1024+n of `vdb` and reading
//! block 1024+n-1 back past the page cache. `AGENTRUN_CLOUD_HYPERVISOR_CMDLINE` adds to the
//! guest's command line (`pci=nomsi` on a nested host whose KVM delivers no MSI to a guest).
//! Skipped, saying why, where one of them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::{self, OpenOptions};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};
    use agentrun_vmm_cloud_hypervisor::ChError;
    use agentrun_vmm_cloud_hypervisor::ThreadsAhead;
    use agentrun_vmm_cloud_hypervisor::api::ApiClient;
    use agentrun_vmm_cloud_hypervisor::api::endpoint;
    use agentrun_vmm_cloud_hypervisor::api::model::{
        CreateVmAheadBody, LocalCowUpdate, MemoryReadAdviceBody, ReadAdvice,
    };
    use agentrun_vmm_cloud_hypervisor::features::{BinaryVersion, REQUIRED_FEATURES};

    fn binary() -> Option<PathBuf> {
        let Some(path) = std::env::var_os("AGENTRUN_CLOUD_HYPERVISOR_BINARY") else {
            eprintln!("skipped: AGENTRUN_CLOUD_HYPERVISOR_BINARY names no binary");
            return None;
        };
        let path = PathBuf::from(path);
        if !path.is_file() {
            eprintln!("skipped: {} is not a file", path.display());
            return None;
        }
        Some(path)
    }

    fn kvm() -> bool {
        let open = OpenOptions::new().read(true).write(true).open("/dev/kvm");
        if let Err(error) = &open {
            eprintln!("skipped: /dev/kvm does not open: {error}");
        }
        open.is_ok()
    }

    struct Vmm {
        child: Child,
        dir: tempfile::TempDir,
        client: ApiClient,
    }

    impl Drop for Vmm {
        fn drop(&mut self) {
            self.child.kill().ok();
            self.child.wait().ok();
        }
    }

    fn start(binary: &Path) -> Vmm {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("api.sock");
        let child = Command::new(binary)
            .arg("--api-socket")
            .arg(&socket)
            .arg("--log-file")
            .arg(dir.path().join("vmm.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !socket.exists() {
            assert!(Instant::now() < deadline, "the API socket never appeared");
            thread::sleep(Duration::from_millis(10));
        }
        Vmm {
            child,
            dir,
            client: ApiClient::new(socket),
        }
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    fn thread_names(pid: u32) -> Vec<String> {
        fs::read_dir(format!("/proc/{pid}/task"))
            .unwrap()
            .filter_map(|task| fs::read_to_string(task.ok()?.path().join("comm")).ok())
            .map(|name| name.trim().to_string())
            .collect()
    }

    #[test]
    fn the_binary_lists_every_feature_the_node_requires() {
        let Some(binary) = binary() else { return };
        let version = BinaryVersion::read(&binary).unwrap();
        assert_eq!(version.missing(REQUIRED_FEATURES), Vec::<&str>::new());
        version.check(false).unwrap();
        eprintln!(
            "cloud-hypervisor v{}: {:?}",
            version.build, version.features
        );
    }

    #[test]
    fn a_stocked_vmm_makes_its_vm_and_threads_ahead() {
        let Some(binary) = binary() else { return };
        if !kvm() {
            return;
        }
        let vmm = start(&binary);
        let ahead = CreateVmAheadBody {
            nested: false,
            smt: false,
        };
        vmm.client
            .put(endpoint::CREATE_VM_AHEAD, &ahead, &[], soon())
            .unwrap();
        let threads = ThreadsAhead::every_guest(true, true);
        vmm.client
            .put(endpoint::THREADS_AHEAD, &threads, &[], soon())
            .unwrap();
        let names = thread_names(vmm.child.id());
        for name in [
            "vcpu-ahead",
            "blk-ahead",
            "net-ahead",
            "vsock-ahead",
            "rng-ahead",
        ] {
            assert!(
                names.iter().any(|n| n == name),
                "{name} missing from {names:?}"
            );
        }
        assert_eq!(
            names.iter().filter(|n| n.as_str() == "blk-ahead").count(),
            2,
            "a tools drive's worker and the root's"
        );

        // With no VM, a read advice is kept for the next restore.
        let advice = MemoryReadAdviceBody {
            advice: ReadAdvice::Random,
        };
        vmm.client
            .put(endpoint::MEMORY_READ_ADVICE, &advice, &[], soon())
            .unwrap();
        assert!(vmm.dir.path().join("vmm.log").exists());
    }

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

    /// The guest's root image: `AGENTRUN_CLOUD_HYPERVISOR_ROOTFS` where it is set, else the
    /// squashfs proof image built into `dir`; none, saying why, where this host lacks the
    /// builder's tools.
    fn proof_root(dir: &Path) -> Option<PathBuf> {
        const VARIABLE: &str = "AGENTRUN_CLOUD_HYPERVISOR_ROOTFS";
        if std::env::var_os(VARIABLE).is_some() {
            return env_file(VARIABLE);
        }
        let image = dir.join("proof.squashfs");
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../scripts/guest/build-proof-image.sh");
        let build = |check: bool| {
            let mut command = Command::new("bash");
            command.arg(&script);
            if check {
                command.arg("--check");
            }
            command
                .arg("--squashfs")
                .arg(&image)
                .stdin(Stdio::null())
                .output()
        };
        let check = match build(true) {
            Ok(check) => check,
            Err(error) => {
                eprintln!("skipped: {VARIABLE} is not set, and bash does not run: {error}");
                return None;
            }
        };
        if !check.status.success() {
            eprintln!(
                "skipped: {VARIABLE} is not set, and this host cannot build the proof image: {}",
                String::from_utf8_lossy(&check.stderr).trim()
            );
            return None;
        }
        let built = build(false).unwrap();
        assert!(
            built.status.success(),
            "the proof image did not build:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
        Some(image)
    }

    /// The size of the local COW data drive.
    const DATA_SIZE: u64 = 64 << 20;
    /// How long a guest has to boot and report: generous, for nested virtualization.
    const BOOT_WAIT: Duration = Duration::from_secs(180);
    /// How long a tick may take to show.
    const TICK_WAIT: Duration = Duration::from_secs(30);

    /// A VMM whose guest console writes to a file.
    struct Guest {
        vmm: Vmm,
        console: PathBuf,
    }

    impl Guest {
        fn start(binary: &Path, dir: &Path, name: &str) -> Guest {
            let vmm = start(binary);
            Guest {
                vmm,
                console: dir.join(format!("{name}.console")),
            }
        }

        fn put(&self, endpoint: &str, body: &serde_json::Value) {
            if let Err(error) = self.vmm.client.put(endpoint, body, &[], soon()) {
                panic!(
                    "{endpoint}: {error:?}\n--- VMM log ---\n{}\n--- console ---\n{}",
                    fs::read_to_string(self.vmm.dir.path().join("vmm.log")).unwrap_or_default(),
                    self.console_text()
                );
            }
        }

        fn put_empty(&self, endpoint: &str) {
            self.vmm
                .client
                .put_empty(endpoint, &[], soon())
                .unwrap_or_else(|error| panic!("{endpoint}: {error:?}"));
        }

        fn console_text(&self) -> String {
            String::from_utf8_lossy(&fs::read(&self.console).unwrap_or_default()).into_owned()
        }

        /// Waits for a whole console line holding `text` after the console's first `from` bytes.
        fn await_console(&self, from: usize, text: &str, within: Duration) -> String {
            let deadline = Instant::now() + within;
            loop {
                let console = self.console_text();
                let done = console.rfind('\n').map_or(0, |end| end + 1);
                if let Some(line) = console
                    .get(from.min(done)..done)
                    .unwrap_or_default()
                    .lines()
                    .find(|line| line.contains(text))
                {
                    return line.to_owned();
                }
                assert!(
                    Instant::now() < deadline,
                    "no console line holds {text:?}\n--- console ---\n{console}\n--- VMM log ---\n{}",
                    fs::read_to_string(self.vmm.dir.path().join("vmm.log")).unwrap_or_default()
                );
                thread::sleep(Duration::from_millis(50));
            }
        }

        /// Waits for a tick line after the console's first `from` bytes, checks that it read the
        /// tick before it back from the disk, and answers its number.
        fn await_tick(&self, from: usize) -> u64 {
            let line = self.await_console(from, "agentrun-guest: tick ", TICK_WAIT);
            let words: Vec<&str> = line.split_whitespace().collect();
            let at = words.iter().position(|word| *word == "tick").unwrap();
            let tick: u64 = words[at + 1].parse().unwrap();
            let prev = words[at + 2].strip_prefix("prev=").unwrap();
            assert_eq!(prev, format!("{:08}", tick - 1), "{line}");
            tick
        }
    }

    fn writer(dir: &Path, name: &str, parent_kind: ParentKind, parent: &str) {
        let header = DeltaHeader {
            size: DATA_SIZE,
            sealed: false,
            parent_kind,
            parent_name: parent.into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&dir.join(name), &header).unwrap();
    }

    fn sealed(path: &Path) -> bool {
        let file = fs::File::open(path).unwrap();
        agentrun_cow::file::read_header(&agentrun_cow::PositionalIo::new(file))
            .unwrap()
            .sealed
    }

    /// The tick the guest wrote into block 1024+`tick` of the chain `head` heads in `dir`.
    fn tick_in(dir: &Path, head: &str, tick: u64) -> String {
        let chain = agentrun_chains::DiskChain::from_head(dir, head).unwrap();
        let reader = agentrun_chains::ChainReader::open(&chain, &dir.join("data.base")).unwrap();
        let mut block = vec![0u8; 4096];
        reader.read((1024 + tick) * 4096, &mut block).unwrap();
        String::from_utf8_lossy(&block[..8]).into_owned()
    }

    /// A guest on a local COW data drive of two queues: it writes, its memory is captured and
    /// the drive cut to a child while it is paused, it writes into the child, which is sealed;
    /// then a new VMM restores the capture over a new writer of the sealed drive, and the guest
    /// reads back from the disk what it wrote before the capture, not what it wrote after.
    #[test]
    fn a_guest_writes_is_sealed_cut_and_restored_over_its_chain() {
        let Some(binary) = binary() else { return };
        if !kvm() {
            return;
        }
        let Some(kernel) = env_file("AGENTRUN_CLOUD_HYPERVISOR_KERNEL") else {
            return;
        };
        let extra = std::env::var("AGENTRUN_CLOUD_HYPERVISOR_CMDLINE").unwrap_or_default();
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let Some(rootfs) = proof_root(dir) else {
            return;
        };
        fs::File::create(dir.join("data.base"))
            .unwrap()
            .set_len(DATA_SIZE)
            .unwrap();
        writer(dir, "data.cow", ParentKind::RawFile, "data.base");
        std::os::unix::fs::symlink("data.cow", dir.join("data.drive")).unwrap();
        fs::File::create(dir.join("scratch.img"))
            .unwrap()
            .set_len(16 << 20)
            .unwrap();

        // Boot.
        let guest = Guest::start(&binary, dir, "boot");
        let config = serde_json::json!({
            "cpus": { "boot_vcpus": 2, "max_vcpus": 2 },
            "memory": { "size": 256u64 << 20 },
            "payload": {
                "kernel": kernel,
                "cmdline": format!(
                    "console=hvc0 reboot=k panic=1 quiet root=/dev/vda ro rootfstype=squashfs init=/init {extra}"
                ),
            },
            "disks": [
                {
                    "id": "root",
                    "path": rootfs,
                    "readonly": true,
                    "image_type": "Raw",
                    "guest_block_size": 4096,
                },
                {
                    "id": "data",
                    "path": dir.join("data.drive"),
                    "num_queues": 2,
                    "queue_size": 128,
                    "image_type": "LocalCow",
                    "backing_files": true,
                    "guest_block_size": 4096,
                },
                {
                    "id": "scratch",
                    "path": dir.join("scratch.img"),
                    "image_type": "Raw",
                    "guest_block_size": 4096,
                },
            ],
            "rng": { "src": "/dev/urandom" },
            "serial": { "mode": "Off" },
            "console": { "mode": "File", "file": guest.console },
        });
        guest.put(endpoint::CREATE, &config);
        guest.put_empty(endpoint::BOOT);
        guest.await_console(0, "vdb readback ok", BOOT_WAIT);
        guest.await_console(0, "tick 2 prev=00000001", BOOT_WAIT);
        let mark = guest.console_text().len();
        guest.await_tick(mark);

        // The capture: paused, the memory written, the drive cut to a child.
        guest.put_empty(endpoint::PAUSE);
        let mark = guest.console_text().len();
        let snapshot = dir.join("snapshot");
        fs::create_dir(&snapshot).unwrap();
        guest.put(
            endpoint::SNAPSHOT,
            &serde_json::json!({ "destination_url": format!("file://{}", snapshot.display()) }),
        );
        writer(dir, "data.1.cow", ParentKind::SealedDelta, "data.cow");
        guest.put(
            endpoint::LOCAL_COW_UPDATE,
            &serde_json::to_value(LocalCowUpdate::switch("data", dir.join("data.1.cow"))).unwrap(),
        );
        assert!(sealed(&dir.join("data.cow")));
        assert!(!sealed(&dir.join("data.1.cow")));
        // The last tick the capture holds.
        let console = guest.console_text();
        let captured: u64 = console[..mark]
            .lines()
            .filter_map(|line| line.split("tick ").nth(1))
            .filter_map(|rest| rest.split_whitespace().next()?.parse().ok())
            .max()
            .unwrap();

        // The guest writes into the child; then the child is sealed where it is.
        guest.put_empty(endpoint::RESUME);
        let mark = guest.console_text().len();
        let after = guest.await_tick(mark);
        let mark = guest.console_text().len();
        let after = guest.await_tick(mark).max(after);
        // This pause has the drives end their requests while the guest still writes. A second one
        // is refused, and wakes no drive of the paused guest: the seal below finds them parked.
        let settled = serde_json::json!({ "settle_ms": 10_000 });
        guest.put(endpoint::PAUSE_SETTLED, &settled);
        let again = (guest.vmm.client).put(endpoint::PAUSE_SETTLED, &settled, &[], soon());
        assert!(format!("{again:?}").contains("Paused"), "{again:?}");
        guest.put(
            endpoint::LOCAL_COW_UPDATE,
            &serde_json::to_value(LocalCowUpdate::seal("data")).unwrap(),
        );
        assert!(sealed(&dir.join("data.1.cow")));
        drop(guest);
        assert_eq!(tick_in(dir, "data.cow", captured), format!("{captured:08}"));
        assert_eq!(tick_in(dir, "data.1.cow", after), format!("{after:08}"));
        assert_ne!(tick_in(dir, "data.cow", after), format!("{after:08}"));

        // A restore of the capture over a new writer of the sealed drive.
        writer(dir, "data.2.cow", ParentKind::SealedDelta, "data.cow");
        fs::remove_file(dir.join("data.drive")).unwrap();
        std::os::unix::fs::symlink("data.2.cow", dir.join("data.drive")).unwrap();
        let drive = agentrun_chains::Drive::new(
            agentrun_chains::root::VmDir::at(dir),
            0,
            &dir.join("data.drive"),
        );
        agentrun_chains::ensure_parent_index(&drive).unwrap();
        // The restored console writes where the capture's did, the boot's console file: the
        // boot's lines are kept apart, so only the restored guest's are read.
        fs::rename(dir.join("boot.console"), dir.join("boot.console.before")).unwrap();
        let guest = Guest::start(&binary, dir, "restore");
        let guest = Guest {
            console: dir.join("boot.console"),
            ..guest
        };
        let mark = 0;
        guest.put(
            endpoint::RESTORE,
            &serde_json::json!({
                "source_url": format!("file://{}", snapshot.display()),
                "memory_restore_mode": "CopyOnWrite",
                "resume": false,
                "irq_routes_at_once": true,
            }),
        );
        guest.put_empty(endpoint::RESUME);
        // The restored guest reads back from the disk the tick it wrote before the capture.
        let line = guest.await_console(mark, &format!("tick {} ", captured + 1), TICK_WAIT);
        assert!(line.ends_with(&format!("prev={captured:08}")), "{line}");
        let mark = guest.console_text().len();
        guest.await_tick(mark);
        guest.put_empty(endpoint::PAUSE);
        drop(guest);
        assert!(!sealed(&dir.join("data.2.cow")));
        let restored = agentrun_chains::DiskChain::from_writer(dir, "data.2.cow").unwrap();
        assert_eq!(restored.sealed().len(), 1);
    }

    #[test]
    fn the_series_refuses_what_it_does_not_take() {
        let Some(binary) = binary() else { return };
        let vmm = start(&binary);
        let status = |endpoint: &str, body: &[u8]| match vmm.client.call(
            agentrun_vmm_cloud_hypervisor::api::http::Method::Put,
            endpoint,
            Some(body),
            &[],
            soon(),
        ) {
            Ok(response) => response.status,
            Err(ChError::Status { status, .. }) => status,
            Err(error) => panic!("{endpoint}: {error:?}"),
        };
        assert_eq!(
            status(endpoint::CREATE_VM_AHEAD, br#"{"nested": false}"#),
            400
        );
        assert_eq!(
            status(endpoint::THREADS_AHEAD, br#"{"vcpus": 1, "threads": 2}"#),
            400
        );
        // An option of the series takes `resume: false`; the HTTP thread refuses before any
        // file is read.
        assert_eq!(
            status(
                endpoint::RESTORE,
                br#"{"source_url": "file:///nowhere", "resume": true, "clock_continues": true}"#
            ),
            400
        );
        assert_eq!(
            status(
                endpoint::RESTORE,
                br#"{"source_url": "file:///nowhere", "resume": false, "memory_runs": []}"#
            ),
            400,
            "memory runs take a copy-on-write restore"
        );
        assert_eq!(
            status(endpoint::MEMORY_READ_ADVICE, br#"{"advice": "sequential"}"#),
            400
        );
    }
}
