#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! The start-up proofs against a mock Firecracker: the "binary" is a script that records its
//! arguments, marks that it started and sleeps; the test then serves the binary's API socket
//! itself, answering each request as the case needs, so what each proof asks and how it reads
//! each answer run on any platform.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_vmm_firecracker::proofs::{MemoryRunsAnswer, direct_io, discard, memory_runs};
use parking_lot::Mutex;

/// One request the mock read.
#[derive(Clone, Debug)]
struct Request {
    line: String,
    body: serde_json::Value,
}

/// How the mock answers a request: a status and, for an error, its `fault_message`.
type Answer = fn(&Request) -> (u16, Option<String>);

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
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("firecracker");
        let started = dir.path().join("started");
        let script = if listens {
            format!(
                "#!/bin/sh\necho \"$@\" > '{}'\n: > '{}'\nexec sleep 30\n",
                dir.path().join("args").display(),
                started.display()
            )
        } else {
            "#!/bin/sh\nexit 3\n".to_string()
        };
        std::fs::write(&binary, script).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let server = listens.then(|| {
            let socket = dir.path().join("proof.sock");
            let requests = Arc::clone(&requests);
            std::thread::spawn(move || serve(&started, &socket, answer, &requests))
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

/// Binds the API socket once the binary started (the proof removes a stale socket before it
/// spawns), then answers one request.
fn serve(started: &Path, socket: &Path, answer: Answer, requests: &Mutex<Vec<Request>>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !started.exists() {
        assert!(Instant::now() < deadline, "the binary never started");
        std::thread::sleep(Duration::from_millis(2));
    }
    let listener = UnixListener::bind(socket).unwrap();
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
