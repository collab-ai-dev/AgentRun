#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The start-up proofs against a mock Firecracker: the test binds a listener beside the API
//! socket before the proof spawns the binary, and the "binary" is a script that records its
//! arguments, links that listener onto the API socket the proof names (`--api-sock`), and
//! sleeps. The test serves the socket itself, answering each request as the case needs, so what
//! each proof asks and how it reads each answer run on any platform.
//!
//! The scripts are written once under the target's temporary directory and run once before any
//! proof: macOS takes up to a second to run an executable the first time, far more on a loaded
//! machine, which a proof's listen bound would count against the mock.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_vmm_firecracker::proofs::{
    MemoryRunsAnswer, direct_io, discard, memory_runs, pmem_device, read_advice,
};
use agentrun_vmm_firecracker::rounds_proof::{pagemap, rounds};
use parking_lot::Mutex;

/// One request the mock read.
#[derive(Clone, Debug)]
struct Request {
    line: String,
    body: serde_json::Value,
}

/// How the mock answers a request: a status and, for an error, its `fault_message`.
type Answer = fn(&Request) -> (u16, Option<String>);

/// The mock that listens: `$2` is the API socket, whose directory holds the test's listener.
const LISTENING: &str = "#!/bin/sh\n\
[ \"$1\" = --warm ] && exit 0\n\
dir=\"${2%/*}\"\n\
echo \"$@\" > \"$dir/args\"\n\
/bin/ln -s \"$dir/mock.sock\" \"$2\"\n\
exec /bin/sleep 30\n";

/// The mock that exits at once and never listens.
const SILENT: &str = "#!/bin/sh\nexit 3\n";

/// The mock binary that listens, or the one that never does: written where its content
/// changed, then run once, so a proof never waits on the system's first run of it.
fn mock_binary(listens: bool) -> &'static Path {
    static BINARIES: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    let (listening, silent) = BINARIES.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("firecracker-proof-mocks");
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, script: &str| {
            let path = dir.join(name);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(script) {
                // Another test process may run it: the new script replaces it in one rename.
                let staged = dir.join(format!(".{name}.{}", std::process::id()));
                std::fs::write(&staged, script).unwrap();
                std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755)).unwrap();
                std::fs::rename(&staged, &path).unwrap();
            }
            let _ = Command::new(&path)
                .arg("--warm")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap();
            path
        };
        (write("listening", LISTENING), write("silent", SILENT))
    });
    if listens { listening } else { silent }
}

/// A mock Firecracker in `dir`: a script as its binary, and the API it would serve.
struct MockVmm {
    dir: tempfile::TempDir,
    binary: PathBuf,
    requests: Arc<Mutex<Vec<Request>>>,
    server: Option<JoinHandle<()>>,
}

impl MockVmm {
    /// A mock whose API answers each request with `answer`; `listens` false makes a binary
    /// that exits at once and never listens.
    fn start(answer: Answer, listens: bool) -> MockVmm {
        let binary = mock_binary(listens).to_path_buf();
        let dir = tempfile::tempdir().unwrap();
        // The proof removes a stale socket at its path before it spawns, so the listener is
        // bound beside it and the binary links it there.
        let listener = listens.then(|| UnixListener::bind(dir.path().join("mock.sock")).unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server = listener.map(|listener| {
            let requests = Arc::clone(&requests);
            std::thread::spawn(move || serve(&listener, answer, &requests))
        });
        MockVmm {
            dir,
            binary,
            requests,
            server,
        }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().clone()
    }

    fn args(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("args")).unwrap_or_default()
    }

    fn join(&mut self) {
        if let Some(server) = self.server.take() {
            server.join().unwrap();
        }
    }
}

/// Answers one request on the mock's listener.
fn serve(listener: &UnixListener, answer: Answer, requests: &Mutex<Vec<Request>>) {
    // The proof's listen check connects once and drops it; its request comes on another.
    loop {
        let (stream, _) = listener.accept().unwrap();
        let Some(request) = read_request(&stream) else {
            continue;
        };
        let (status, fault) = answer(&request);
        requests.lock().push(request);
        respond(&stream, status, fault);
        return;
    }
}

fn read_request(mut stream: &UnixStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    let head_end = loop {
        let read = stream.read(&mut buf).ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..read]);
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
    let length = head
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("content-length:")
                .map(|v| v.trim().parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    while bytes.len() < head_end + length {
        let read = stream.read(&mut buf).ok()?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..read]);
    }
    let mut first = head.lines().next()?.split_whitespace();
    let line = format!("{} {}", first.next()?, first.next()?);
    let body = serde_json::from_slice(&bytes[head_end..]).unwrap_or(serde_json::Value::Null);
    Some(Request { line, body })
}

fn respond(mut stream: &UnixStream, status: u16, fault: Option<String>) {
    let body = fault
        .map(|message| serde_json::json!({ "fault_message": message }).to_string())
        .unwrap_or_default();
    let reason = if status < 300 { "OK" } else { "Bad Request" };
    let text = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(text.as_bytes()).unwrap();
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_vmm_that_knows_mem_runs_refuses_the_missing_file() {
    let runtime = runtime();
    let mut vmm = MockVmm::start(
        |_| {
            (
                400,
                Some("Load snapshot error: cannot open the state file".into()),
            )
        },
        true,
    );
    let answer = memory_runs(&vmm.binary, vmm.dir.path(), runtime.handle()).unwrap();
    assert!(
        matches!(answer, MemoryRunsAnswer::RefusedTheFile(_)),
        "{answer:?}"
    );
    vmm.join();
    let requests = vmm.requests();
    assert_eq!(requests[0].line, "PUT /snapshot/load");
    let body = &requests[0].body;
    assert_eq!(body["mem_runs"], serde_json::json!([]));
    assert_eq!(
        body["snapshot_path"],
        vmm.dir.path().join("missing.vmstate").display().to_string()
    );
    assert_eq!(body["resume_vm"], false);
    let args = vmm.args();
    assert!(args.contains("--api-sock"), "{args}");
    assert!(args.contains("--id proof"), "{args}");
    assert!(args.contains("--enable-pci"), "{args}");
}

#[test]
fn a_vmm_without_mem_runs_refuses_the_field() {
    let runtime = runtime();
    let vmm = MockVmm::start(
        |_| {
            (
                400,
                Some("unknown field `mem_runs`, expected one of ...".into()),
            )
        },
        true,
    );
    let answer = memory_runs(&vmm.binary, vmm.dir.path(), runtime.handle()).unwrap();
    assert!(
        matches!(answer, MemoryRunsAnswer::RefusedTheField(_)),
        "{answer:?}"
    );
}

#[test]
fn a_load_of_a_missing_file_that_succeeds_is_refused() {
    let runtime = runtime();
    let vmm = MockVmm::start(|_| (204, None), true);
    assert!(memory_runs(&vmm.binary, vmm.dir.path(), runtime.handle()).is_err());
}

#[test]
fn a_binary_that_never_listens_fails_the_proof() {
    let runtime = runtime();
    let vmm = MockVmm::start(|_| (204, None), false);
    let started = Instant::now();
    let error = memory_runs(&vmm.binary, vmm.dir.path(), runtime.handle()).unwrap_err();
    assert!(error.to_string().contains("did not listen"), "{error}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "an exit ends the wait"
    );
}

#[test]
fn the_discard_proof_offers_an_async_drive_with_discard() {
    let runtime = runtime();
    let mut vmm = MockVmm::start(|_| (204, None), true);
    assert!(discard(&vmm.binary, vmm.dir.path(), runtime.handle()).unwrap());
    vmm.join();
    let request = &vmm.requests()[0];
    assert_eq!(request.line, "PUT /drives/proof");
    assert_eq!(request.body["io_engine"], "Async");
    assert_eq!(request.body["discard"], true);
    assert_eq!(request.body["is_read_only"], false);
    // The backing it made is gone after.
    assert!(!vmm.dir.path().join("discard.img").exists());

    let refused = MockVmm::start(|_| (400, Some("discard is not supported".into())), true);
    assert!(!discard(&refused.binary, refused.dir.path(), runtime.handle()).unwrap());
}

#[test]
fn the_direct_io_proof_asks_for_a_read_only_sync_drive() {
    let runtime = runtime();
    let mut vmm = MockVmm::start(|_| (204, None), true);
    let device = vmm.dir.path().join("loop0");
    std::fs::write(&device, b"").unwrap();
    // The script holds no descriptor of the device: no `O_DIRECT` is found.
    assert!(!direct_io(&vmm.binary, vmm.dir.path(), &device, runtime.handle()).unwrap());
    vmm.join();
    let request = &vmm.requests()[0];
    assert_eq!(request.line, "PUT /drives/proof");
    assert_eq!(request.body["io_engine"], "Sync");
    assert_eq!(request.body["is_read_only"], true);
    assert!(vmm.args().contains("--direct-io-block-devices"));

    // A refused drive fails the proof.
    let refused = MockVmm::start(|_| (400, Some("no such device".into())), true);
    let device = refused.dir.path().join("loop0");
    std::fs::write(&device, b"").unwrap();
    assert!(
        direct_io(
            &refused.binary,
            refused.dir.path(),
            &device,
            runtime.handle()
        )
        .is_err()
    );
}

// ---- the proofs that ask a VMM more than once

/// What a fake Firecracker that serves every request answers: each harvest writes a set of a
/// 128 MiB guest with pages 1 and 2 written (`written` false: none), a snapshot makes its files, a
/// load of a missing state file is refused for its file, and `GET /` reads a running VM.
fn fake_answer(request: &Request, dir: &Path, written: bool) -> (u16, serde_json::Value) {
    use agentrun_cow::{DirtySet, DirtySlot};
    let text = |key: &str| request.body[key].as_str().unwrap_or_default().to_owned();
    let resolve = |path: String| {
        if path.starts_with('/') {
            PathBuf::from(path)
        } else {
            dir.join(path)
        }
    };
    match request.line.as_str() {
        "GET /" => (
            200,
            serde_json::json!({ "state": "Running", "id": "proof" }),
        ),
        "PUT /snapshot/load" if !resolve(text("snapshot_path")).exists() => (
            400,
            serde_json::json!({ "fault_message": "Load snapshot error: cannot open the state file" }),
        ),
        "PUT /snapshot/create" => {
            std::fs::write(resolve(text("snapshot_path")), b"state").unwrap();
            std::fs::File::create(resolve(text("mem_file_path")))
                .unwrap()
                .set_len(128 << 20)
                .unwrap();
            (204, serde_json::Value::Null)
        }
        "PUT /dirty-pages/harvest" => {
            let mut slot = DirtySlot::new(0, 0, 128 << 20, 0x7f00_0000_0000, 4096).unwrap();
            if written {
                slot.mark(1).unwrap();
                slot.mark(2).unwrap();
            }
            let set = DirtySet {
                page_size: 4096,
                slots: vec![slot],
            };
            std::fs::write(resolve(text("bitmap_path")), set.encode().unwrap()).unwrap();
            (204, serde_json::Value::Null)
        }
        _ => (204, serde_json::Value::Null),
    }
}

/// A fake Firecracker listening at `dir/mock.sock` that serves every request, each answered by
/// [`fake_answer`]; the requests it read, in order.
fn serve_fake(dir: &Path, written: bool) -> Arc<Mutex<Vec<Request>>> {
    std::fs::create_dir_all(dir).unwrap();
    let listener = UnixListener::bind(dir.join("mock.sock")).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let dir = dir.to_path_buf();
    // The thread serves until the test process ends.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let Some(request) = read_request(&stream) else {
                continue;
            };
            let (status, body) = fake_answer(&request, &dir, written);
            seen.lock().push(request);
            respond_json(&stream, status, &body);
        }
    });
    requests
}

fn respond_json(mut stream: &UnixStream, status: u16, body: &serde_json::Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let reason = if status < 300 { "OK" } else { "Bad Request" };
    let text = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(text.as_bytes());
}

fn lines(requests: &Mutex<Vec<Request>>) -> Vec<String> {
    requests.lock().iter().map(|r| r.line.clone()).collect()
}

#[test]
fn the_rounds_proof_harvests_a_running_then_a_paused_tracked_guest() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let requests = serve_fake(dir.path(), true);
    let kernel = dir.path().join("vmlinux");
    let tools = dir.path().join("tools.erofs");
    let found = rounds(
        mock_binary(true),
        &kernel,
        Some(&tools),
        dir.path(),
        runtime.handle(),
    )
    .unwrap();
    assert!(found.contains("2 pages written while it ran"), "{found}");
    assert_eq!(
        lines(&requests),
        [
            "PUT /machine-config",
            "PUT /boot-source",
            "PUT /drives/tools",
            "PUT /actions",
            "PUT /dirty-pages/harvest",
            "PATCH /vm",
            "PUT /dirty-pages/harvest",
        ]
    );
    let requests = requests.lock().clone();
    assert_eq!(requests[0].body["track_dirty_pages"], true);
    assert_eq!(requests[0].body["mem_size_mib"], 128);
    assert_eq!(requests[2].body["is_read_only"], true);
    // Each harvest names the lent set beside the VMM, as a round names it in a run directory.
    assert_eq!(requests[4].body["bitmap_path"], "round-set/set");
    assert_eq!(requests[5].body["state"], "Paused");
    // The lent directory is gone after.
    assert!(!dir.path().join("round-set").exists());
}

#[test]
fn a_rounds_proof_whose_harvests_find_no_written_page_fails() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let requests = serve_fake(dir.path(), false);
    let kernel = dir.path().join("vmlinux");
    let why = rounds(
        mock_binary(true),
        &kernel,
        None,
        dir.path(),
        runtime.handle(),
    )
    .unwrap_err();
    assert!(why.contains("holds no written page"), "{why}");
    // Without a tools drive the guest boots the bare kernel.
    let requests = requests.lock().clone();
    assert!(!requests.iter().any(|r| r.line == "PUT /drives/tools"));
    assert_eq!(requests[1].body["boot_args"], "console=off panic=0");
}

#[test]
fn the_pagemap_proof_restores_on_pagemap_and_starts_the_dirty_log_paused() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let requests = serve_fake(dir.path(), true);
    let kernel = dir.path().join("vmlinux");
    let answer = pagemap(
        mock_binary(true),
        &kernel,
        None,
        dir.path(),
        runtime.handle(),
    );
    let lines = lines(&requests);
    // The first VMM boots a tracked guest with a vsock, pauses it and snapshots it.
    assert_eq!(
        lines[..6],
        [
            "PUT /machine-config",
            "PUT /boot-source",
            "PUT /vsock",
            "PUT /actions",
            "PATCH /vm",
            "PUT /snapshot/create",
        ]
    );
    // A pagemap is opened only on Linux.
    #[cfg(not(target_os = "linux"))]
    {
        let why = answer.unwrap_err();
        assert!(why.contains("pagemap"), "{why}");
    }
    #[cfg(target_os = "linux")]
    {
        let found = answer.unwrap();
        assert!(found.contains("starts the dirty log"), "{found}");
        assert_eq!(
            lines[6..],
            [
                "PUT /written-pages",
                "PUT /snapshot/load",
                "PUT /dirty-pages/harvest",
                "PATCH /vm",
                "PUT /dirty-pages/harvest",
                "PUT /written-pages",
                "PUT /snapshot/load",
                "PUT /written-pages",
            ]
        );
        let requests = requests.lock().clone();
        assert_eq!(requests[6].body["source"], "pagemap");
        assert_eq!(requests[7].body["track_dirty_pages"], true);
        assert_eq!(requests[7].body["resume_vm"], true);
        assert_eq!(requests[12].body["resume_vm"], false);
        assert_eq!(requests[13].body["source"], "dirty_log");
    }
    // The snapshot's files are gone after.
    assert!(!dir.path().join("proof.vmstate").exists());
    assert!(!dir.path().join("proof.memory").exists());
}

#[test]
fn the_read_advice_proof_arms_random_advice_before_any_load() {
    let runtime = runtime();
    let mut vmm = MockVmm::start(|_| (204, None), true);
    assert!(read_advice(&vmm.binary, vmm.dir.path(), runtime.handle()).unwrap());
    vmm.join();
    let request = &vmm.requests()[0];
    assert_eq!(request.line, "PUT /memory-read-advice");
    assert_eq!(request.body["advice"], "random");

    let refused = MockVmm::start(|_| (400, Some("Invalid request method".into())), true);
    assert!(!read_advice(&refused.binary, refused.dir.path(), runtime.handle()).unwrap());
}

/// The pmem proof boots its guest from the tools drive: without one it does not run, and without
/// a loop device over the drive (off Linux, or without `losetup`) it fails before any VMM.
#[test]
fn a_pmem_proof_without_a_tools_drive_or_a_loop_device_fails_before_any_vmm() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let kernel = dir.path().join("vmlinux");
    let missing = dir.path().join("no-such-binary");
    let why = pmem_device(&missing, &kernel, None, dir.path(), runtime.handle()).unwrap_err();
    assert!(why.starts_with("no proof ran:"), "{why}");
    let tools = dir.path().join("tools.erofs");
    std::fs::write(&tools, vec![0; 4096]).unwrap();
    let why = pmem_device(
        &missing,
        &kernel,
        Some(&tools),
        dir.path(),
        runtime.handle(),
    )
    .unwrap_err();
    assert!(
        why.contains("loop device") || why.contains("losetup") || why.contains("did not start"),
        "{why}"
    );
}

#[test]
fn the_tap_queue_proof_starts_a_vm_with_a_nic_on_the_queue_it_inherits() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let requests = serve_fake(dir.path(), true);
    let kernel = dir.path().join("vmlinux");
    let queue = std::fs::File::create(dir.path().join("queue")).unwrap();
    let found = agentrun_vmm_firecracker::proofs::tap_queue(
        mock_binary(true),
        Some(&kernel),
        None,
        dir.path(),
        std::os::fd::AsFd::as_fd(&queue),
        runtime.handle(),
    )
    .unwrap();
    assert!(found.contains("TAP queue it inherited"), "{found}");
    assert_eq!(
        lines(&requests),
        [
            "PUT /machine-config",
            "PUT /boot-source",
            "PUT /network-interfaces/eth0",
            "PUT /actions",
            "GET /",
        ]
    );
    let requests = requests.lock().clone();
    let named = requests[2].body["host_dev_name"]
        .as_str()
        .unwrap()
        .to_owned();
    let number: i32 = named.strip_prefix("fd:").unwrap().parse().unwrap();
    assert!(number > 2, "{named}");
    assert_eq!(
        found,
        format!("a VM runs with a NIC on the TAP queue it inherited at descriptor {number}")
    );
}

#[test]
fn without_a_kernel_the_tap_queue_proof_stops_at_the_nic() {
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let requests = serve_fake(dir.path(), true);
    let queue = std::fs::File::create(dir.path().join("queue")).unwrap();
    let found = agentrun_vmm_firecracker::proofs::tap_queue(
        mock_binary(true),
        None,
        None,
        dir.path(),
        std::os::fd::AsFd::as_fd(&queue),
        runtime.handle(),
    )
    .unwrap();
    assert!(found.contains("no VM starts"), "{found}");
    assert_eq!(lines(&requests), ["PUT /network-interfaces/eth0"]);
}

#[test]
fn the_start_proofs_run_together_and_keep_what_held() {
    use agentrun_capability::{HostCapability as C, ProbeOutcome};
    use agentrun_vmm_firecracker::start_proofs::{ProofInputs, prove};
    let runtime = runtime();
    let dir = tempfile::tempdir().unwrap();
    let proofs = dir.path().join("p");
    // Each proof works in a directory of its own, where its VMM's socket is linked.
    let served: Vec<_> = ["memory-runs", "discard", "read-advice", "rounds"]
        .iter()
        .map(|name| serve_fake(&proofs.join(name), true))
        .collect();
    let kernel = dir.path().join("vmlinux");
    std::fs::write(&kernel, b"kernel").unwrap();
    let inputs = ProofInputs {
        binary: mock_binary(true),
        kernel: Some(&kernel),
        tools: None,
        dir: &proofs,
        runtime: runtime.handle(),
        tap_queue: None,
    };
    let wanted = [
        (C::FirecrackerMemoryRuns, None),
        (C::FirecrackerDiscard, None),
        (C::FirecrackerReadAdvice, None),
        (C::FirecrackerRounds, None),
    ];
    let present = |_| ProbeOutcome::present("no kernel precondition");
    let answers = prove(&inputs, &wanted, &present);
    assert_eq!(answers.len(), 4);
    for (capability, found) in &answers {
        assert!(found.present, "{capability:?}: {found}");
    }
    for requests in &served {
        assert!(!requests.lock().is_empty());
    }
    // A restart takes each kept answer without asking a VMM.
    for name in ["memory-runs", "discard", "read-advice", "rounds"] {
        assert!(proofs.join(format!("{name}.json")).exists(), "{name}");
    }
    let answers = prove(&inputs, &wanted, &present);
    for (capability, found) in &answers {
        assert!(found.present, "{capability:?}: {found}");
        assert!(found.found.starts_with("kept: "), "{capability:?}: {found}");
    }
}

/// A restore's memory device node names the same device as the node it was made from. Linux
/// only, and as root: making a block device node needs `CAP_MKNOD`.
#[cfg(target_os = "linux")]
#[test]
fn a_memory_device_node_names_the_same_device() {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: making a device node needs root");
        return;
    }
    let Some(device) = std::fs::read_dir("/sys/class/block")
        .unwrap()
        .flatten()
        .map(|entry| Path::new("/dev").join(entry.file_name()))
        .find(|path| path.exists())
    else {
        eprintln!("skipped: no block device");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let node = dir.path().join("restore.memory-device");
    agentrun_vmm_firecracker::make_device_node(&device, &node).unwrap();
    // A second make replaces the first.
    agentrun_vmm_firecracker::make_device_node(&device, &node).unwrap();
    let made = std::fs::metadata(&node).unwrap();
    assert!(made.file_type().is_block_device());
    assert_eq!(made.rdev(), std::fs::metadata(&device).unwrap().rdev());
    assert_eq!(made.mode() & 0o777, 0o400);
}
