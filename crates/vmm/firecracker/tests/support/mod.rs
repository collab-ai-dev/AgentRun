//! A fake Firecracker API server on a Unix socket, and a fake host that runs one per VMM, so the
//! driver's every request is checked on any platform.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{IoSliceMut, Write};
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_cow::{CowEngine, DirtySet, DirtySlot, EngineOptions};
use agentrun_identity::{BackendId, BackendKind};
use agentrun_vmm_driver::discovery::{HostView, PoolLeftover};
use agentrun_vmm_driver::jail::account::VmmAccount;
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CgroupTree, CpuShare, LeafKeeper, LeafWork};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{DriverError, ExitSignal, ExitStatus, ExitWatch, FileIdentity, VmUsage};
use agentrun_vmm_firecracker::process::{Adopted, LaunchRequest, Launched, VmmHost, VmmProcess};
use agentrun_vmm_ir::OwnerManifest;
use parking_lot::Mutex;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

/// One request the fake server read.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: serde_json::Value,
    pub fds: usize,
    /// The number of the accepted connection it came over, from 1.
    pub connection: u64,
}

impl Request {
    /// `METHOD /path`.
    pub fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

/// How the fake answers a request a test picked.
#[derive(Clone, Debug)]
pub enum Behavior {
    /// An error answer with this status and `fault_message`.
    Fail(u16, String),
    /// The answer comes after this wait.
    Hang(Duration),
}

#[derive(Clone, Debug)]
struct Fault {
    line: String,
    behavior: Behavior,
    /// Matching requests answered normally first.
    skip: usize,
    times: usize,
}

#[derive(Debug)]
struct State {
    requests: Vec<Request>,
    vm_state: String,
    faults: Vec<Fault>,
    plugged: u64,
    requested: u64,
    mem_mib: u64,
    stall_plug: bool,
    /// How long the guest takes to empty what a shrink asks back.
    unplug_takes: Duration,
    unplugged_at: Option<Instant>,
    restored_sets: Vec<DirtySet>,
    /// The status reads a hinting run answers in progress before the guest's stop.
    hint_reads: u32,
    /// The reads the current run still answers in progress.
    hint_left: u32,
    /// The hinting run's `host_cmd`.
    hint_cmd: u32,
}

/// A fake Firecracker: one request answered at a time, each connection kept until its client
/// closes it, as the real one keeps it.
#[derive(Debug)]
pub struct FakeVmm {
    pub run_dir: PathBuf,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl FakeVmm {
    /// Starts a fake listening at `run_dir/vmm/api.sock`, with its log made.
    pub fn start(run_dir: &Path) -> Arc<Self> {
        let vmm = run_dir.join("vmm");
        fs::create_dir_all(&vmm).unwrap();
        fs::write(vmm.join("vmm.log"), b"fake vmm log\n").unwrap();
        let listener = UnixListener::bind(vmm.join("api.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let state = Arc::new(Mutex::new(State {
            requests: Vec::new(),
            vm_state: "Not started".into(),
            faults: Vec::new(),
            plugged: 0,
            requested: 0,
            mem_mib: 2048,
            stall_plug: false,
            unplug_takes: Duration::ZERO,
            unplugged_at: None,
            restored_sets: Vec::new(),
            hint_reads: 2,
            hint_left: 0,
            hint_cmd: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let state = Arc::clone(&state);
            let stop = Arc::clone(&stop);
            let run_dir = run_dir.to_path_buf();
            std::thread::spawn(move || serve(listener, run_dir, state, stop))
        };
        Arc::new(FakeVmm {
            run_dir: run_dir.to_path_buf(),
            state,
            stop,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<Request> {
        self.state.lock().requests.clone()
    }

    /// `METHOD /path` of every request so far.
    pub fn lines(&self) -> Vec<String> {
        self.requests().iter().map(Request::line).collect()
    }

    /// Forgets the requests so far.
    pub fn clear(&self) {
        self.state.lock().requests.clear();
    }

    /// Answers the next `times` requests of `line` (`METHOD /path`) with `behavior`.
    pub fn on(&self, line: &str, behavior: Behavior, times: usize) {
        self.on_after(line, 0, behavior, times);
    }

    /// Answers `times` requests of `line` with `behavior` once `skip` were answered normally.
    pub fn on_after(&self, line: &str, skip: usize, behavior: Behavior, times: usize) {
        self.state.lock().faults.push(Fault {
            line: line.into(),
            behavior,
            skip,
            times,
        });
    }

    /// The VM state `GET /` reports.
    pub fn vm_state(&self) -> String {
        self.state.lock().vm_state.clone()
    }

    /// Sets the VM state `GET /` reports.
    pub fn set_vm_state(&self, state: &str) {
        self.state.lock().vm_state = state.into();
    }

    /// Plugs nothing a resize asks.
    pub fn stall_plug(&self) {
        self.state.lock().stall_plug = true;
    }

    /// A shrink's memory is counted unplugged only once the guest moved its pages, after `takes`.
    pub fn unplug_takes(&self, takes: Duration) {
        self.state.lock().unplug_takes = takes;
    }

    /// A hinting run's guest never stops.
    pub fn stall_hinting(&self) {
        self.state.lock().hint_reads = u32::MAX;
    }

    /// The sets given back so far.
    pub fn restored_sets(&self) -> Vec<DirtySet> {
        self.state.lock().restored_sets.clone()
    }

    /// Stops the API thread.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.lock().take() {
            let _ = thread.join();
        }
    }
}

/// What the API thread holds across requests.
#[derive(Default)]
struct Devices {
    engines: HashMap<String, CowEngine>,
    vsock: Option<UnixListener>,
}

fn serve(
    listener: UnixListener,
    run_dir: PathBuf,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
) {
    // One request at a time over every connection, as the VMM's one API thread answers them.
    let devices = Arc::new(Mutex::new(Devices::default()));
    let mut accepted = 0;
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                accepted += 1;
                let connection = accepted;
                stream.set_nonblocking(false).unwrap();
                // A client that already closed (a discovery's probe) may have the timeout
                // refused (`EINVAL` on macOS); its next read answers the close at once.
                if let Err(error) = stream.set_read_timeout(Some(Duration::from_millis(20))) {
                    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput, "{error}");
                }
                let (run_dir, state, stop, devices) = (
                    run_dir.clone(),
                    Arc::clone(&state),
                    Arc::clone(&stop),
                    Arc::clone(&devices),
                );
                std::thread::spawn(move || {
                    while let Some(mut request) = read_request(&stream, &stop) {
                        request.connection = connection;
                        // A stopped VMM answers nothing more.
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let mut devices = devices.lock();
                        let Devices { engines, vsock } = &mut *devices;
                        handle(&stream, request, &run_dir, &state, engines, vsock);
                    }
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => break,
        }
    }
}

/// Reads the next request: `None` once the client closed the connection or the VMM stopped.
fn read_request(stream: &UnixStream, stop: &AtomicBool) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut fds = 0;
    loop {
        let mut buf = [0u8; 8192];
        let mut space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(40))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let got = match rustix::net::recvmsg(
            stream,
            &mut [IoSliceMut::new(&mut buf)],
            &mut control,
            RecvFlags::empty(),
        ) {
            Ok(got) => got,
            Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                continue;
            }
            Err(_) => return None,
        };
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(rights) = message {
                let owned: Vec<OwnedFd> = rights.collect();
                fds += owned.len();
            }
        }
        if got.bytes == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..got.bytes]);
        let Some(end) = find(&bytes, b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        let length = head
            .lines()
            .find_map(|line| {
                let lower = line.to_ascii_lowercase();
                lower
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
            })
            .unwrap_or(0);
        if bytes.len() < end + 4 + length {
            continue;
        }
        let mut words = head.lines().next()?.split(' ');
        let method = words.next()?.to_string();
        let path = words.next()?.to_string();
        let body = &bytes[end + 4..end + 4 + length];
        let body = if body.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(body).unwrap_or(serde_json::Value::Null)
        };
        return Some(Request {
            method,
            path,
            body,
            fds,
            connection: 0,
        });
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn answer(mut stream: &UnixStream, status: u16, body: Option<serde_json::Value>) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        _ => "Bad Request",
    };
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let text = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(text.as_bytes());
}

fn fail(stream: &UnixStream, message: &str) {
    answer(
        stream,
        400,
        Some(serde_json::json!({ "fault_message": message })),
    );
}

fn resolve(run_dir: &Path, path: &str) -> PathBuf {
    if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        run_dir.join(path)
    }
}

fn handle(
    stream: &UnixStream,
    request: Request,
    run_dir: &Path,
    state: &Mutex<State>,
    engines: &mut HashMap<String, CowEngine>,
    vsock: &mut Option<UnixListener>,
) {
    let line = request.line();
    let fault = {
        let mut state = state.lock();
        state.requests.push(request.clone());
        let found = state
            .faults
            .iter_mut()
            .find(|f| f.line == line && f.times > 0);
        found.and_then(|f| {
            if f.skip > 0 {
                f.skip -= 1;
                return None;
            }
            f.times -= 1;
            Some(f.behavior.clone())
        })
    };
    match fault {
        Some(Behavior::Fail(status, message)) => {
            answer(
                stream,
                status,
                Some(serde_json::json!({ "fault_message": message })),
            );
            return;
        }
        Some(Behavior::Hang(wait)) => std::thread::sleep(wait),
        None => {}
    }
    let body = &request.body;
    let text = |key: &str| {
        body.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => {
            let state = state.lock().vm_state.clone();
            answer(
                stream,
                200,
                Some(serde_json::json!({ "state": state, "id": "fake" })),
            );
        }
        ("PUT", "/machine-config") => {
            state.lock().mem_mib = body["mem_size_mib"].as_u64().unwrap_or(0);
            answer(stream, 204, None);
        }
        ("PUT", path) if path.starts_with("/drives/") => {
            if text("io_engine") == "LocalCow" {
                match CowEngine::open(
                    &resolve(run_dir, &text("path_on_host")),
                    EngineOptions::default(),
                ) {
                    Ok(engine) => {
                        engines.insert(text("drive_id"), engine);
                    }
                    Err(error) => return fail(stream, &error.to_string()),
                }
            }
            answer(stream, 204, None);
        }
        ("PATCH", path) if path.starts_with("/drives/") => {
            let id = text("drive_id");
            if let Some(target) = body.get("path_on_host").and_then(|v| v.as_str()) {
                let Some(engine) = engines.get_mut(&id) else {
                    return fail(stream, "no engine serves the drive");
                };
                let target = resolve(run_dir, target);
                let same =
                    fs::canonicalize(&target).ok() == fs::canonicalize(engine.writer_path()).ok();
                let result = if same {
                    engine.seal()
                } else {
                    engine.switch_to(&target)
                };
                if let Err(error) = result {
                    return fail(stream, &error.to_string());
                }
            }
            answer(stream, 204, None);
        }
        ("PUT", "/vsock") => {
            *vsock = UnixListener::bind(resolve(run_dir, &text("uds_path"))).ok();
            answer(stream, 204, None);
        }
        ("PUT", "/actions") => {
            state.lock().vm_state = "Running".into();
            answer(stream, 204, None);
        }
        ("PATCH", "/vm") => {
            let next = if text("state") == "Paused" {
                "Paused"
            } else {
                "Running"
            };
            state.lock().vm_state = next.into();
            answer(stream, 204, None);
        }
        ("PUT", "/snapshot/load") => {
            if !resolve(run_dir, &text("snapshot_path")).exists() {
                return fail(stream, "the state file is missing");
            }
            let override_path = body["vsock_override"]["uds_path"]
                .as_str()
                .unwrap_or_default();
            *vsock = UnixListener::bind(resolve(run_dir, override_path)).ok();
            for entry in fs::read_dir(run_dir).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('d')
                    && name[1..].chars().all(|c| c.is_ascii_digit())
                    && let Ok(engine) = CowEngine::open(&entry.path(), EngineOptions::default())
                {
                    engines.insert(name, engine);
                }
            }
            state.lock().vm_state = "Paused".into();
            answer(stream, 204, None);
        }
        ("PUT", "/snapshot/create") => {
            if state.lock().vm_state != "Paused" {
                return fail(stream, "the VM is not paused");
            }
            let written = (|| -> std::io::Result<()> {
                let snapshot = OpenOptions::new()
                    .write(true)
                    .open(resolve(run_dir, &text("snapshot_path")))?;
                snapshot.write_all_at(b"fake vm state", 0)?;
                let memory = OpenOptions::new()
                    .write(true)
                    .open(resolve(run_dir, &text("mem_file_path")))?;
                let offset = body["mem_file_offset"].as_u64().unwrap_or(0);
                memory.write_all_at(&[0xAB; 4096], offset + 4096)?;
                Ok(())
            })();
            match written {
                Ok(()) => answer(stream, 204, None),
                Err(error) => fail(stream, &error.to_string()),
            }
        }
        ("PUT", "/dirty-pages/harvest") => {
            let mem = state.lock().mem_mib;
            let mut slot = DirtySlot::new(0, 0, mem << 20, 0x7f00_0000_0000, 4096).unwrap();
            slot.mark(1).unwrap();
            slot.mark(2).unwrap();
            let set = DirtySet {
                page_size: 4096,
                slots: vec![slot],
            };
            let written = OpenOptions::new()
                .write(true)
                .open(resolve(run_dir, &text("bitmap_path")))
                .and_then(|file| file.write_all_at(&set.encode().unwrap(), 0));
            match written {
                Ok(()) => answer(stream, 204, None),
                Err(error) => fail(stream, &error.to_string()),
            }
        }
        ("PUT", "/dirty-pages/restore") => {
            match fs::read(resolve(run_dir, &text("bitmap_path")))
                .ok()
                .and_then(|bytes| DirtySet::decode(&bytes).ok())
            {
                Some(set) => {
                    state.lock().restored_sets.push(set);
                    answer(stream, 204, None);
                }
                None => fail(stream, "the set does not decode"),
            }
        }
        ("PATCH", "/hotplug/memory") => {
            let mut state = state.lock();
            state.requested = body["requested_size_mib"].as_u64().unwrap_or(0);
            if state.requested < state.plugged && !state.unplug_takes.is_zero() {
                state.unplugged_at = Some(Instant::now() + state.unplug_takes);
            } else if !state.stall_plug {
                state.plugged = state.requested;
            }
            drop(state);
            answer(stream, 204, None);
        }
        ("PATCH", "/balloon/hinting/start") => {
            if body["acknowledge_on_stop"] != serde_json::json!(true) {
                fail(stream, "the run is acknowledged by hand");
                return;
            }
            let mut state = state.lock();
            state.hint_cmd = 2;
            state.hint_left = state.hint_reads;
            drop(state);
            answer(stream, 204, None);
        }
        ("GET", "/balloon/hinting/status") => {
            let mut state = state.lock();
            if state.hint_left == 0 {
                state.hint_cmd = 1;
            } else {
                state.hint_left -= 1;
            }
            let host_cmd = state.hint_cmd;
            drop(state);
            answer(
                stream,
                200,
                Some(serde_json::json!({ "host_cmd": host_cmd, "guest_cmd": 2 })),
            );
        }
        ("PATCH", "/balloon/hinting/stop") => {
            state.lock().hint_cmd = 1;
            answer(stream, 204, None);
        }
        ("GET", "/hotplug/memory") => {
            let mut state = state.lock();
            if state.unplugged_at.is_some_and(|at| Instant::now() >= at) {
                state.unplugged_at = None;
                state.plugged = state.requested;
            }
            answer(
                stream,
                200,
                Some(serde_json::json!({
                    "total_size_mib": 2048,
                    "plugged_size_mib": state.plugged,
                    "requested_size_mib": state.requested,
                })),
            );
        }
        _ => answer(stream, 204, None),
    }
}

/// A fake VMM process: its exit fires when the host kills it.
#[derive(Debug)]
pub struct FakeProcess {
    pub pid: u32,
    pub vmm: Arc<FakeVmm>,
    signal: ExitSignal,
    survives: Arc<AtomicBool>,
    pub taken: Mutex<Vec<i32>>,
}

impl VmmProcess for FakeProcess {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn start_ticks(&self) -> u64 {
        u64::from(self.pid) * 10
    }

    fn kill(&self) -> std::io::Result<()> {
        if !self.survives.load(Ordering::Relaxed) {
            self.vmm.stop();
            self.signal.fire(ExitStatus::KILLED);
        }
        Ok(())
    }

    fn exit(&self) -> ExitWatch {
        self.signal.watch()
    }

    fn exit_fd(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    fn take_fd(&self, number: i32) -> std::io::Result<OwnedFd> {
        self.taken.lock().push(number);
        File::open("/dev/null").map(OwnedFd::from)
    }

    fn set_oom_score_adj(&self, _score: i32) -> std::io::Result<()> {
        Ok(())
    }
}

/// One thing the fake host was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCall {
    Launch {
        taps: usize,
        resizable: bool,
    },
    MemoryMax(u64),
    /// A file, by its inode, whose dirty pages were written to the disk, and whether every guest
    /// ran then.
    WriteBack {
        inode: u64,
        running: bool,
    },
    VcpuCap(u32),
    Share(CpuShare),
    Retire,
}

/// The fake host: a fake VMM per launch, and a record of what the driver asked.
#[derive(Debug)]
pub struct FakeHost {
    pub system_dir: PathBuf,
    pub netns: PathBuf,
    cgroups: CgroupTree,
    sequence: AtomicU64,
    pub calls: Arc<Mutex<Vec<HostCall>>>,
    /// Writes the shares claims are owed, in the test's own passes.
    leaves: Arc<LeafKeeper<CgroupLeaf>>,
    pub processes: Mutex<HashMap<u32, Arc<FakeProcess>>>,
    pub survive_kill: Arc<AtomicBool>,
    pub fail_launch: AtomicBool,
    pub fail_memory_max: AtomicBool,
    pub fail_write_back: AtomicBool,
    pub fail_vcpu_cap: AtomicBool,
    /// Faults each next launched VMM starts with.
    pub armed: Mutex<Vec<(String, Behavior, usize)>>,
    /// The files the driver gave to a VMM's account.
    pub given: Mutex<Vec<PathBuf>>,
    /// The chain directory each launch asked its VMM to reach.
    pub chain_dirs: Mutex<Vec<Option<PathBuf>>>,
    /// The files the driver shared with every VMM's group.
    pub shared: Mutex<Vec<PathBuf>>,
    /// The slot tokens of the jailed processes the stock holds, oldest first.
    pub jailed: Mutex<Vec<u64>>,
    /// The slot tokens given back to the network's stock.
    pub returned: Mutex<Vec<u64>>,
    view: FakeView,
}

#[derive(Debug, Default)]
struct FakeView {
    live: Mutex<HashMap<u32, u64>>,
    netns: Mutex<Option<FileIdentity>>,
}

impl HostView for FakeView {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        self.live.lock().get(&pid).copied()
    }

    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        self.live
            .lock()
            .contains_key(&pid)
            .then(|| *self.netns.lock())
            .flatten()
    }

    fn process_uid(&self, _pid: u32) -> Option<u32> {
        None
    }
}

/// A keeper that makes no leaf and records each share it writes among `calls`.
fn keeper(calls: &Arc<Mutex<Vec<HostCall>>>) -> Arc<LeafKeeper<CgroupLeaf>> {
    let calls = Arc::clone(calls);
    let work = LeafWork {
        make: Box::new(|| Err(std::io::Error::other("no make is planned"))),
        remove: Box::new(|_| Ok(())),
        share: Box::new(move |_, share| {
            calls.lock().push(HostCall::Share(share));
            Ok(())
        }),
    };
    LeafKeeper::new(0, work)
}

impl FakeHost {
    pub fn new(system_dir: &Path) -> Arc<Self> {
        let netns = system_dir.join("netns-ariso");
        fs::write(&netns, b"").unwrap();
        let view = FakeView::default();
        *view.netns.lock() = Some(FileIdentity::of_path(&netns).unwrap());
        let calls = Arc::new(Mutex::new(Vec::new()));
        Arc::new(FakeHost {
            system_dir: system_dir.to_path_buf(),
            netns,
            cgroups: CgroupTree::new(&system_dir.join("cgroup"), "n1", system_dir),
            sequence: AtomicU64::new(1),
            leaves: keeper(&calls),
            calls,
            processes: Mutex::new(HashMap::new()),
            survive_kill: Arc::new(AtomicBool::new(false)),
            fail_launch: AtomicBool::new(false),
            fail_memory_max: AtomicBool::new(false),
            fail_write_back: AtomicBool::new(false),
            fail_vcpu_cap: AtomicBool::new(false),
            armed: Mutex::new(Vec::new()),
            given: Mutex::new(Vec::new()),
            chain_dirs: Mutex::new(Vec::new()),
            shared: Mutex::new(Vec::new()),
            jailed: Mutex::new(Vec::new()),
            returned: Mutex::new(Vec::new()),
            view,
        })
    }

    /// The fake VMM of a pid.
    pub fn vmm(&self, pid: u32) -> Arc<FakeVmm> {
        Arc::clone(&self.processes.lock()[&pid].vmm)
    }

    /// The fake process of a pid.
    pub fn process(&self, pid: u32) -> Arc<FakeProcess> {
        Arc::clone(&self.processes.lock()[&pid])
    }

    /// Arms a fault on every VMM launched from now.
    pub fn arm(&self, line: &str, behavior: Behavior, times: usize) {
        self.armed.lock().push((line.into(), behavior, times));
    }

    pub fn calls(&self) -> Vec<HostCall> {
        self.calls.lock().clone()
    }

    /// A host that shares the processes of `other`, as a restarted node's would.
    pub fn restarted(other: &FakeHost) -> Arc<Self> {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let host = Arc::new(FakeHost {
            system_dir: other.system_dir.clone(),
            netns: other.netns.clone(),
            cgroups: other.cgroups.clone(),
            sequence: AtomicU64::new(1000),
            leaves: keeper(&calls),
            calls,
            processes: Mutex::new(other.processes.lock().clone()),
            survive_kill: Arc::clone(&other.survive_kill),
            fail_launch: AtomicBool::new(false),
            fail_memory_max: AtomicBool::new(false),
            fail_write_back: AtomicBool::new(false),
            fail_vcpu_cap: AtomicBool::new(false),
            armed: Mutex::new(Vec::new()),
            given: Mutex::new(Vec::new()),
            chain_dirs: Mutex::new(Vec::new()),
            shared: Mutex::new(Vec::new()),
            jailed: Mutex::new(Vec::new()),
            returned: Mutex::new(Vec::new()),
            view: FakeView::default(),
        });
        *host.view.live.lock() = other.view.live.lock().clone();
        *host.view.netns.lock() = *other.view.netns.lock();
        host
    }
}

impl VmmHost for FakeHost {
    fn launch(&self, request: LaunchRequest<'_>) -> Result<Launched, DriverError> {
        self.calls.lock().push(HostCall::Launch {
            taps: request.tap_queues.len(),
            resizable: request.shape.resizable,
        });
        self.chain_dirs.lock().push(request.chain_dir.clone());
        if self.fail_launch.load(Ordering::Relaxed) {
            return Err(DriverError::retry_after(
                "the VMM's spawn",
                Duration::from_millis(1),
                "no slot",
            ));
        }
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst);
        let backend_id = BackendId::new(BackendKind::Firecracker, 0xfeed, sequence).unwrap();
        let run_dir = RunDir::new(&self.system_dir, backend_id);
        run_dir.create(None).unwrap();
        let vmm = FakeVmm::start(run_dir.path());
        for (line, behavior, times) in self.armed.lock().iter() {
            vmm.on(line, behavior.clone(), *times);
        }
        let pid = 4_000_000 + u32::try_from(sequence).unwrap();
        let (signal, _) = ExitSignal::new();
        let process = Arc::new(FakeProcess {
            pid,
            vmm,
            signal,
            survives: Arc::clone(&self.survive_kill),
            taken: Mutex::new(Vec::new()),
        });
        self.processes.lock().insert(pid, Arc::clone(&process));
        self.view.live.lock().insert(pid, process.start_ticks());
        Ok(Launched {
            backend_id,
            run_dir,
            leaf: self.cgroups.leaf(backend_id),
            process,
            memory_max: None,
            account: None,
            pooled: false,
            oom_score_adj: 0,
            own_dirs: Vec::new(),
            awaited: Duration::ZERO,
            slot: None,
        })
    }

    fn adopt(&self, manifest: &OwnerManifest, _run_dir: &RunDir) -> Result<Adopted, DriverError> {
        let process = self
            .processes
            .lock()
            .get(&manifest.pid)
            .cloned()
            .ok_or_else(|| DriverError::AdoptionRefused {
                backend_id: manifest.backend_id.to_string(),
                reason: "no such process".into(),
                location: snafu::location!(),
            })?;
        Ok(Adopted {
            process,
            leaf: self.cgroups.leaf(manifest.backend_id),
            memory_max: None,
            account: None,
        })
    }

    fn view(&self) -> &dyn HostView {
        &self.view
    }

    fn set_memory_max(
        &self,
        _leaf: &CgroupLeaf,
        _file: Option<&File>,
        bytes: u64,
    ) -> std::io::Result<()> {
        if self.fail_memory_max.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("memory.max refused"));
        }
        self.calls.lock().push(HostCall::MemoryMax(bytes));
        Ok(())
    }

    fn write_back(&self, file: &File) -> std::io::Result<()> {
        let inode = file.metadata()?.ino();
        let vmms: Vec<_> = self.processes.lock().values().cloned().collect();
        let running = vmms
            .iter()
            .all(|process| process.vmm.vm_state() == "Running");
        self.calls
            .lock()
            .push(HostCall::WriteBack { inode, running });
        if self.fail_write_back.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("the disk refused a write"));
        }
        Ok(())
    }

    fn memory_current(&self, _leaf: &CgroupLeaf) -> std::io::Result<u64> {
        Ok(0)
    }

    fn set_vcpu_cap(&self, _leaf: &CgroupLeaf, vcpus: u32) -> std::io::Result<()> {
        if self.fail_vcpu_cap.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("cpu.max refused"));
        }
        self.calls.lock().push(HostCall::VcpuCap(vcpus));
        Ok(())
    }

    fn write_share(&self, _leaf: &CgroupLeaf, share: CpuShare) -> std::io::Result<()> {
        self.calls.lock().push(HostCall::Share(share));
        Ok(())
    }

    fn leaves(&self) -> &LeafKeeper<CgroupLeaf> {
        &self.leaves
    }

    fn usage(&self, _leaf: &CgroupLeaf) -> Option<VmUsage> {
        None
    }

    fn oom_kills(&self, _leaf: &CgroupLeaf) -> Option<u64> {
        None
    }

    fn give(&self, path: &Path, _account: Option<&VmmAccount>) -> std::io::Result<()> {
        self.given.lock().push(path.to_path_buf());
        Ok(())
    }

    fn share(&self, path: &Path) -> std::io::Result<()> {
        self.shared.lock().push(path.to_path_buf());
        Ok(())
    }

    fn claim_jailed(&self, shape: agentrun_vmm_ir::JailShape) -> Option<Launched> {
        if shape.network != agentrun_vmm_ir::JailNetwork::Jailed {
            return None;
        }
        let token = {
            let mut jailed = self.jailed.lock();
            if jailed.is_empty() {
                return None;
            }
            jailed.remove(0)
        };
        let mut unit = self
            .launch(LaunchRequest {
                shape,
                tap_queues: Vec::new(),
                chain_dir: None,
                deadline: std::time::Instant::now() + Duration::from_secs(5),
            })
            .ok()?;
        let own = self
            .system_dir
            .join("vms")
            .join(unit.backend_id.to_string());
        fs::create_dir_all(&own).ok()?;
        unit.own_dirs = vec![own];
        unit.slot = Some(token);
        unit.pooled = true;
        Some(unit)
    }

    fn slot_returned(&self, token: u64) {
        self.returned.lock().push(token);
    }

    fn retire(&self, _leaf: CgroupLeaf, _killed: bool) {
        self.calls.lock().push(HostCall::Retire);
    }

    fn reclaim(&self, leftovers: &[PoolLeftover]) -> Result<usize, DriverError> {
        Ok(leftovers.len())
    }

    fn start_refill(&self) -> Result<(), DriverError> {
        Ok(())
    }
}
