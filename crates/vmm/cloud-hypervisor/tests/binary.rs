#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The driver against a Cloud Hypervisor binary built with AgentRun's series: the feature list
//! the node qualifies, and the requests a stocked VMM takes before any guest exists.
//!
//! Needs Linux, `/dev/kvm` open for reading and writing, and the binary, named by
//! `AGENTRUN_CLOUD_HYPERVISOR_BINARY`. Skipped, saying why, where one of them is missing.

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::{self, OpenOptions};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use agentrun_vmm_cloud_hypervisor::ChError;
    use agentrun_vmm_cloud_hypervisor::ThreadsAhead;
    use agentrun_vmm_cloud_hypervisor::api::ApiClient;
    use agentrun_vmm_cloud_hypervisor::api::endpoint;
    use agentrun_vmm_cloud_hypervisor::api::model::{
        CreateVmAheadBody, MemoryReadAdviceBody, ReadAdvice,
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
