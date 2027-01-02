//! A fake Cloud Hypervisor: an API server on a Unix socket that records every request (its
//! method, endpoint, JSON body and the identities of the descriptors it lent) and answers as the
//! patched VMM would, or as a test scripts it; and a fake host whose VMMs are such servers.

#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use agentrun_vmm_cloud_hypervisor::host::{ChHost, LeafControl, SpawnRequest, Spawned, VmmProcess};
use agentrun_vmm_driver::discovery::HostView;
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CpuShare};
use agentrun_vmm_driver::{ExitSignal, ExitStatus, ExitWatch, FileIdentity, VmUsage};
use parking_lot::Mutex;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};
use serde_json::{Value, json};

/// One request the fake received.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub method: String,
    pub endpoint: String,
    pub body: Value,
    /// The device and inode of each descriptor lent, in order.
    pub fds: Vec<FileIdentity>,
}

/// A scripted answer.
#[derive(Clone, Debug)]
pub enum Reply {
    /// An answer of this status and body.
    Status(u16, String),
    /// The connection closed with no answer.
    Close,
    /// No answer for this long, then the connection closed.
    Hang(Duration),
    /// The default answer, after this long.
    Late(Duration),
}

/// The fake VMM's state.
#[derive(Debug, Default)]
pub struct FakeState {
    pub state: String,
    /// A capture installed a zero baseline.
    pub zero_base: bool,
    /// A capture into a new image left its zero pages holes.
    pub skipped_zero: bool,
    /// The VM was restored copy-on-write.
    pub copy_on_write: bool,
    pub config: Value,
    /// The writer each drive's engine serves, by drive ID.
    pub writers: HashMap<String, PathBuf>,
    pub devices: Vec<String>,
    pub boot_memory: u64,
    pub actual_memory: u64,
    pub requested_plugged: u64,
    /// The guest plugs what is asked.
    pub plugs: bool,
    /// The guest gives back at most this memory on a shrink.
    pub unplug_floor: Option<u64>,
    /// The runs a round's take writes into its set, and the ranges it answers.
    pub round_runs: Vec<(u64, u64)>,
    pub round_ranges: Value,
    /// The bytes of each set given back, in order.
    pub given_back: Vec<Vec<u8>>,
    /// A capture leaves a symbolic link (name, target) in place of one of its files, as a
    /// hostile VMM might.
    pub snapshot_link: Option<(String, PathBuf)>,
}

#[derive(Debug)]
struct Shared {
    requests: Mutex<Vec<Recorded>>,
    script: Mutex<HashMap<String, VecDeque<Reply>>>,
    state: Mutex<FakeState>,
    stop: AtomicBool,
}

/// A fake API server.
#[derive(Clone, Debug)]
pub struct FakeApi {
    path: PathBuf,
    shared: Arc<Shared>,
}

impl FakeApi {
    /// Binds a fake at `path` and serves it on a thread of its own.
    pub fn bind(path: &Path) -> FakeApi {
        let listener = UnixListener::bind(path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let shared = Arc::new(Shared {
            requests: Mutex::new(Vec::new()),
            script: Mutex::new(HashMap::new()),
            state: Mutex::new(FakeState {
                state: "Created".to_string(),
                plugs: true,
                ..FakeState::default()
            }),
            stop: AtomicBool::new(false),
        });
        let served = Arc::clone(&shared);
        std::thread::spawn(move || serve(listener, served));
        FakeApi {
            path: path.to_path_buf(),
            shared,
        }
    }

    /// Answers the next request to `endpoint` as scripted.
    pub fn script(&self, endpoint: &str, reply: Reply) {
        self.shared
            .script
            .lock()
            .entry(endpoint.to_string())
            .or_default()
            .push_back(reply);
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<Recorded> {
        self.shared.requests.lock().clone()
    }

    /// The endpoints called so far, in order.
    pub fn endpoints(&self) -> Vec<String> {
        self.requests().into_iter().map(|r| r.endpoint).collect()
    }

    /// The requests to one endpoint.
    pub fn calls(&self, endpoint: &str) -> Vec<Recorded> {
        self.requests()
            .into_iter()
            .filter(|r| r.endpoint == endpoint)
            .collect()
    }

    /// The fake's state.
    pub fn with_state<T>(&self, f: impl FnOnce(&mut FakeState) -> T) -> T {
        f(&mut self.shared.state.lock())
    }

    /// Stops answering: the socket closes.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
        let _ = fs::remove_file(&self.path);
    }
}

fn serve(listener: UnixListener, shared: Arc<Shared>) {
    while !shared.stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => handle(stream, &shared),
            Err(_) => std::thread::sleep(Duration::from_micros(200)),
        }
    }
}

fn identity(fd: &OwnedFd) -> FileIdentity {
    let file = File::from(fd.try_clone().unwrap());
    let metadata = file.metadata().unwrap();
    FileIdentity {
        dev: metadata.dev(),
        ino: metadata.ino(),
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn handle(mut stream: UnixStream, shared: &Shared) {
    // A connection that only probed the socket may be closed already.
    if stream.set_nonblocking(false).is_err()
        || stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .is_err()
    {
        return;
    }
    let mut buf = Vec::new();
    let mut fds: Vec<OwnedFd> = Vec::new();
    let mut first = true;
    let (head_end, length) = loop {
        let mut chunk = [0u8; 65536];
        let n = if first {
            first = false;
            let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(64))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let Ok(got) = rustix::net::recvmsg(
                &stream,
                &mut [IoSliceMut::new(&mut chunk)],
                &mut control,
                RecvFlags::empty(),
            ) else {
                return;
            };
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(rights) = message {
                    fds.extend(rights);
                }
            }
            got.bytes
        } else {
            match stream.read(&mut chunk) {
                Ok(n) => n,
                Err(_) => return,
            }
        };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_string();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("Content-Length: "))
                .map(|v| v.trim().parse::<usize>().unwrap())
                .unwrap_or(0);
            if buf.len() >= end + 4 + length {
                break (end, length);
            }
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let line = head.lines().next().unwrap_or_default().to_string();
    let mut parts = line.split(' ');
    let method = parts.next().unwrap_or_default().to_string();
    let endpoint = parts
        .next()
        .unwrap_or_default()
        .trim_start_matches("/api/v1/")
        .to_string();
    let body_bytes = &buf[head_end + 4..head_end + 4 + length];
    let body: Value = if body_bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body_bytes).unwrap()
    };
    shared.requests.lock().push(Recorded {
        method: method.clone(),
        endpoint: endpoint.clone(),
        body: body.clone(),
        fds: fds.iter().map(identity).collect(),
    });
    let scripted = shared
        .script
        .lock()
        .get_mut(&endpoint)
        .and_then(VecDeque::pop_front);
    let (status, text) = match scripted {
        Some(Reply::Status(status, text)) => (status, text),
        Some(Reply::Close) => return,
        Some(Reply::Hang(wait)) => {
            std::thread::sleep(wait);
            return;
        }
        Some(Reply::Late(wait)) => {
            std::thread::sleep(wait);
            answer(&endpoint, &body, &fds, shared)
        }
        None => answer(&endpoint, &body, &fds, shared),
    };
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let response = if status == 204 {
        format!("HTTP/1.1 {status} {reason}\r\nServer: Cloud Hypervisor API\r\n\r\n")
    } else {
        format!(
            "HTTP/1.1 {status} {reason}\r\nServer: Cloud Hypervisor API\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}",
            text.len()
        )
    };
    let _ = stream.write_all(response.as_bytes());
}

fn ok() -> (u16, String) {
    (204, String::new())
}

fn answer(endpoint: &str, body: &Value, fds: &[OwnedFd], shared: &Shared) -> (u16, String) {
    let mut state = shared.state.lock();
    match endpoint {
        "vmm.ping" => (
            200,
            json!({"build_version": "v55.0.0", "version": "55.0.0", "pid": 1, "features": []})
                .to_string(),
        ),
        "vm.create" => {
            state.state = "Created".to_string();
            state.config = body.clone();
            state.boot_memory = body["memory"]["size"].as_u64().unwrap_or(0);
            state.requested_plugged = body["memory"]["hotplugged_size"].as_u64().unwrap_or(0);
            state.actual_memory = state.boot_memory + state.requested_plugged;
            record_writers(&mut state, body);
            ok()
        }
        "vm.restore" => {
            let source = body["source_url"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches("file://")
                .to_string();
            let config: Value =
                serde_json::from_slice(&fs::read(Path::new(&source).join("config.json")).unwrap())
                    .unwrap();
            state.boot_memory = config["memory"]["size"].as_u64().unwrap_or(0);
            state.requested_plugged = config["memory"]["hotplugged_size"].as_u64().unwrap_or(0);
            state.actual_memory = state.boot_memory + state.requested_plugged;
            record_writers(&mut state, &config);
            state.config = config;
            state.copy_on_write = body["memory_restore_mode"] == "CopyOnWrite";
            state.state = "Paused".to_string();
            ok()
        }
        "vm.boot" | "vm.resume" => {
            state.state = "Running".to_string();
            ok()
        }
        "vm.pause" | "vm.pause-settled" => {
            state.state = "Paused".to_string();
            ok()
        }
        "vm.info" => {
            let mut config = state.config.clone();
            if config.is_null() {
                config = json!({});
            }
            config["memory"]["hotplugged_size"] = json!(state.requested_plugged);
            let tree: serde_json::Map<String, Value> = state
                .devices
                .iter()
                .map(|id| (id.clone(), json!({"id": id})))
                .collect();
            (
                200,
                json!({
                    "state": state.state,
                    "memory_actual_size": state.actual_memory,
                    "config": config,
                    "device_tree": tree,
                })
                .to_string(),
            )
        }
        "vm.snapshot" => {
            let dir = body["destination_url"]
                .as_str()
                .unwrap_or_default()
                .trim_start_matches("file://")
                .to_string();
            let dir = Path::new(&dir);
            fs::write(dir.join("config.json"), state.config.to_string()).unwrap();
            // The memory manager saved its boot memory and its whole hotplug region.
            let saved = state.config["memory"]["size"].as_u64().unwrap_or(0)
                + state.config["memory"]["hotplug_size"].as_u64().unwrap_or(0);
            let manager = json!({"memory_ranges": {"data": [{"gpa": 0, "length": saved}]}});
            let vm = json!({
                "snapshots": {"memory-manager": {"snapshots": {}, "snapshot_data": {"state": manager.to_string()}}},
                "snapshot_data": null,
            });
            fs::write(dir.join("state.json"), vm.to_string()).unwrap();
            let skip_zero = body["memory_skip_zero"] == true;
            match body["memory_layer_offset"].as_u64() {
                // A layer lent: one page written at the offset, no memory file of its own.
                Some(offset) => {
                    let zero_base = body["memory_zero_base"] == true;
                    if fds.len() != 1 + usize::from(zero_base) {
                        return (400, format!("{} descriptors lent", fds.len()));
                    }
                    if skip_zero && (!zero_base || offset != 0) {
                        return (400, "memory_skip_zero needs a zero baseline at 0".into());
                    }
                    state.skipped_zero |= skip_zero;
                    let layer = File::from(fds[0].try_clone().unwrap());
                    std::os::unix::fs::FileExt::write_all_at(&layer, &[0xA5; 4096], offset)
                        .unwrap();
                    state.zero_base |= zero_base;
                }
                None if skip_zero => return (400, "memory_skip_zero and no layer".into()),
                None if !fds.is_empty() => return (400, "a descriptor and no layer".into()),
                None => fs::write(dir.join("memory-ranges"), vec![0u8; 8192]).unwrap(),
            }
            if let Some((name, target)) = state.snapshot_link.take() {
                fs::remove_file(dir.join(&name)).unwrap();
                std::os::unix::fs::symlink(target, dir.join(name)).unwrap();
            }
            // A VMM makes its files as its own account, the user the node lent the directory to.
            let owner = fs::metadata(dir).unwrap().uid();
            for entry in fs::read_dir(dir).unwrap().flatten() {
                std::os::unix::fs::lchown(entry.path(), Some(owner), None).unwrap();
            }
            ok()
        }
        "vm.written-pages" => {
            if !state.zero_base && !state.copy_on_write {
                return (400, "no copy-on-write or zero source".into());
            }
            ok()
        }
        "vm.local-cow-update" => {
            let id = body["id"].as_str().unwrap_or_default().to_string();
            let Some(writer) = state.writers.get(&id).cloned() else {
                return (400, format!("no local COW drive {id}"));
            };
            if !agentrun_chains::writer::is_sealed(&writer).unwrap() {
                agentrun_chains::writer::seal(&writer).unwrap();
            }
            if body["switch"].as_bool() == Some(true) {
                let child = PathBuf::from(body["path"].as_str().unwrap());
                let child = fs::canonicalize(&child).unwrap_or(child);
                state.writers.insert(id, child);
            }
            ok()
        }
        "vm.memory-round" => {
            if body["verb"] == "take" {
                let mut set = File::from(fds[0].try_clone().unwrap());
                for (offset, length) in &state.round_runs {
                    set.write_all(&offset.to_le_bytes()).unwrap();
                    set.write_all(&length.to_le_bytes()).unwrap();
                }
                (200, state.round_ranges.to_string())
            } else {
                // A give back ORs the set's pages into the dirty log: what it lent is recorded.
                let mut set = File::from(fds[0].try_clone().unwrap());
                let mut bytes = Vec::new();
                std::io::Seek::rewind(&mut set).unwrap();
                set.read_to_end(&mut bytes).unwrap();
                state.given_back.push(bytes);
                ok()
            }
        }
        "vm.resize" => {
            if let Some(desired) = body["desired_ram"].as_u64() {
                state.requested_plugged = desired.saturating_sub(state.boot_memory);
                if desired >= state.actual_memory {
                    if state.plugs {
                        state.actual_memory = desired;
                    }
                } else {
                    let floor = state.unplug_floor.unwrap_or(0);
                    state.actual_memory = desired.max(floor).min(state.actual_memory);
                }
            }
            ok()
        }
        "vm.add-fs" => {
            let id = body["id"].as_str().unwrap_or_default().to_string();
            state.devices.push(id.clone());
            (200, json!({"id": id, "bdf": "0000:00:06.0"}).to_string())
        }
        "vm.remove-device" => {
            let id = body["id"].as_str().unwrap_or_default().to_string();
            if !state.devices.contains(&id) {
                return (404, "no such device".to_string());
            }
            state.devices.retain(|d| *d != id);
            ok()
        }
        _ => ok(),
    }
}

fn record_writers(state: &mut FakeState, config: &Value) {
    if let Some(disks) = config["disks"].as_array() {
        for disk in disks {
            if disk["image_type"] == "LocalCow" {
                let id = disk["id"].as_str().unwrap_or_default().to_string();
                let path = PathBuf::from(disk["path"].as_str().unwrap_or_default());
                if let Ok(target) = fs::canonicalize(&path) {
                    state.writers.insert(id, target);
                }
            }
        }
    }
}

// ---- the fake host

/// A fake VMM process: its API server.
#[derive(Debug)]
pub struct FakeProcess {
    pub pid: u32,
    pub api: FakeApi,
    exit: ExitSignal,
    watch: ExitWatch,
    /// A kill that does not end it.
    pub survives_kill: AtomicBool,
    pub killed: AtomicBool,
    /// Those it exits with: none of them exits before each was killed.
    pub exits_with: Mutex<Vec<Arc<FakeProcess>>>,
    pub oom_score: Mutex<Option<i32>>,
}

impl FakeProcess {
    /// The process exits by itself.
    pub fn crash(&self) {
        self.api.stop();
        self.exit.fire(ExitStatus::Exited(1));
    }
}

impl VmmProcess for FakeProcess {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn start_ticks(&self) -> u64 {
        u64::from(self.pid) * 10
    }

    fn kill(&self) -> std::io::Result<()> {
        self.killed.store(true, Ordering::Release);
        if self.survives_kill.load(Ordering::Acquire) {
            return Ok(());
        }
        let with = self.exits_with.lock().clone();
        if with
            .iter()
            .all(|other| other.killed.load(Ordering::Acquire))
        {
            for process in with.iter().map(Arc::as_ref).chain([self]) {
                process.api.stop();
                process.exit.fire(ExitStatus::KILLED);
            }
        }
        Ok(())
    }

    fn exit(&self) -> ExitWatch {
        self.watch.clone()
    }

    fn set_oom_score_adj(&self, value: i32) -> std::io::Result<()> {
        *self.oom_score.lock() = Some(value);
        Ok(())
    }
}

/// A fake leaf: its writes, recorded.
#[derive(Debug)]
pub struct FakeLeaf {
    pub writes: Mutex<Vec<String>>,
    pub threads: Option<File>,
    pub fail_memory_max: AtomicBool,
    pub removed: AtomicBool,
}

impl LeafControl for FakeLeaf {
    fn write_memory_max(&self, bytes: u64) -> std::io::Result<()> {
        if self.fail_memory_max.load(Ordering::Acquire) {
            return Err(std::io::Error::other("memory.max refused"));
        }
        self.writes.lock().push(format!("memory.max={bytes}"));
        Ok(())
    }

    fn write_vcpu_max(&self, vcpus: u32) -> std::io::Result<()> {
        self.writes.lock().push(format!("vcpus.cpu.max={vcpus}"));
        Ok(())
    }

    fn vcpu_threads(&self) -> Option<BorrowedFd<'_>> {
        self.threads.as_ref().map(AsFd::as_fd)
    }

    fn write_share(&self, share: CpuShare) -> std::io::Result<()> {
        self.writes.lock().push(format!("share={share:?}"));
        Ok(())
    }

    fn memory_current(&self) -> std::io::Result<u64> {
        Ok(64 << 20)
    }

    fn usage(&self) -> std::io::Result<VmUsage> {
        Ok(VmUsage {
            cpu_usec: 7,
            memory_bytes: 64 << 20,
            ..VmUsage::default()
        })
    }

    fn anon_bytes(&self) -> std::io::Result<u64> {
        Ok(48 << 20)
    }

    fn oom_kills(&self) -> std::io::Result<u64> {
        Ok(0)
    }

    fn remove(&self) -> std::io::Result<()> {
        self.removed.store(true, Ordering::Release);
        Ok(())
    }
}

/// What the fake host knows of a process.
#[derive(Clone, Debug)]
pub struct Known {
    pub process: Arc<FakeProcess>,
    pub leaf: Arc<FakeLeaf>,
    /// The leaf's path, as the spawn's request named it.
    pub leaf_path: PathBuf,
    /// Whether the spawn took a ready leaf.
    pub ready: bool,
}

/// The fake host.
#[derive(Clone, Debug)]
pub struct FakeHost {
    pub scratch: PathBuf,
    pub netns: PathBuf,
    pub uid_base: u32,
    next_pid: Arc<AtomicU32>,
    pub processes: Arc<Mutex<Vec<Known>>>,
    /// A spawn fails.
    pub fail_spawn: Arc<AtomicBool>,
    /// A spawned VMM never binds its socket.
    pub never_listens: Arc<AtomicBool>,
    /// The pattern a round's read of VMM memory answers.
    pub memory_byte: Arc<AtomicU32>,
    /// The ready leaves made, in order.
    pub made_leaves: Arc<Mutex<Vec<PathBuf>>>,
    /// The leaves removed, in order.
    pub removed_leaves: Arc<Mutex<Vec<PathBuf>>>,
}

impl FakeHost {
    pub fn new(scratch: &Path, netns: &Path, uid_base: u32) -> FakeHost {
        FakeHost {
            scratch: scratch.to_path_buf(),
            netns: netns.to_path_buf(),
            uid_base,
            next_pid: Arc::new(AtomicU32::new(4000)),
            processes: Arc::new(Mutex::new(Vec::new())),
            fail_spawn: Arc::new(AtomicBool::new(false)),
            never_listens: Arc::new(AtomicBool::new(false)),
            memory_byte: Arc::new(AtomicU32::new(0xA5)),
            made_leaves: Arc::new(Mutex::new(Vec::new())),
            removed_leaves: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// The process of a pid.
    pub fn process(&self, pid: u32) -> Known {
        self.processes
            .lock()
            .iter()
            .find(|k| k.process.pid == pid)
            .cloned()
            .unwrap()
    }

    /// The last process spawned.
    pub fn last(&self) -> Known {
        self.processes.lock().last().cloned().unwrap()
    }
}

impl ChHost for FakeHost {
    fn spawn(&self, request: &SpawnRequest<'_>) -> std::io::Result<Spawned> {
        if self.fail_spawn.load(Ordering::Acquire) {
            return Err(std::io::Error::other("the spawn failed"));
        }
        for dir in request.make_dirs {
            fs::create_dir_all(dir)?;
        }
        let vmm = request.run_dir.vmm_dir();
        let pid = self.next_pid.fetch_add(1, Ordering::AcqRel);
        let socket = vmm.join("api.sock");
        let api = if self.never_listens.load(Ordering::Acquire) {
            let other = self.scratch.join(format!("idle-{pid}.sock"));
            FakeApi::bind(&other)
        } else {
            FakeApi::bind(&socket)
        };
        // The vsock socket and the log the VMM makes in its own directory.
        let vsock = UnixListener::bind(vmm.join("vsock.sock"))?;
        std::mem::forget(vsock);
        fs::write(vmm.join("vmm.log"), b"cloud-hypervisor: started\n")?;
        let (exit, watch) = ExitSignal::new();
        let process = Arc::new(FakeProcess {
            pid,
            api,
            exit,
            watch,
            survives_kill: AtomicBool::new(false),
            killed: AtomicBool::new(false),
            exits_with: Mutex::default(),
            oom_score: Mutex::new(None),
        });
        let threads = if request.resizable {
            Some(File::create(self.scratch.join(format!("threads-{pid}")))?)
        } else {
            None
        };
        let leaf = Arc::new(FakeLeaf {
            writes: Mutex::new(Vec::new()),
            threads,
            fail_memory_max: AtomicBool::new(false),
            removed: AtomicBool::new(false),
        });
        self.processes.lock().push(Known {
            process: Arc::clone(&process),
            leaf: Arc::clone(&leaf),
            leaf_path: request.leaf.path().to_path_buf(),
            ready: request.ready,
        });
        Ok(Spawned { process, leaf })
    }

    fn make_leaf(&self, leaf: &CgroupLeaf) -> std::io::Result<()> {
        self.made_leaves.lock().push(leaf.path().to_path_buf());
        Ok(())
    }

    fn remove_leaf(&self, leaf: &CgroupLeaf) -> std::io::Result<()> {
        for known in self.processes.lock().iter() {
            if known.leaf_path == leaf.path() {
                known.leaf.removed.store(true, Ordering::Release);
            }
        }
        self.removed_leaves.lock().push(leaf.path().to_path_buf());
        Ok(())
    }

    fn write_share(&self, leaf: &CgroupLeaf, share: CpuShare) -> std::io::Result<()> {
        let of = (self.processes.lock().iter())
            .find(|known| known.leaf_path == leaf.path())
            .map(|known| Arc::clone(&known.leaf));
        of.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?
            .write_share(share)
    }

    fn adopt(&self, _leaf: &CgroupLeaf, pid: u32, start_ticks: u64) -> std::io::Result<Spawned> {
        let known = self
            .processes
            .lock()
            .iter()
            .find(|k| k.process.pid == pid)
            .cloned()
            .ok_or_else(|| std::io::Error::other("no such process"))?;
        if known.process.start_ticks() != start_ticks || known.process.exit().status().is_some() {
            return Err(std::io::Error::other("the process is gone"));
        }
        Ok(Spawned {
            process: known.process,
            leaf: known.leaf,
        })
    }

    fn view(&self) -> &dyn HostView {
        self
    }

    fn open_pagemap(&self, pid: u32) -> std::io::Result<OwnedFd> {
        let path = self.scratch.join(format!("pagemap-{pid}"));
        fs::write(&path, b"")?;
        Ok(File::open(path)?.into())
    }

    fn read_process_memory(&self, _pid: u32, address: u64, out: &mut [u8]) -> std::io::Result<()> {
        let byte = self.memory_byte.load(Ordering::Acquire) as u8;
        for (i, b) in out.iter_mut().enumerate() {
            *b = byte ^ ((address as usize + i) as u8 & 0x0f);
        }
        Ok(())
    }
}

impl HostView for FakeHost {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        self.processes
            .lock()
            .iter()
            .find(|k| k.process.pid == pid && k.process.exit().status().is_none())
            .map(|k| k.process.start_ticks())
    }

    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        self.start_ticks(pid)?;
        FileIdentity::of_path(&self.netns).ok()
    }

    fn process_uid(&self, pid: u32) -> Option<u32> {
        self.start_ticks(pid)?;
        Some(self.uid_base + pid)
    }
}

/// The identity of a file.
pub fn identity_of(path: &Path) -> FileIdentity {
    FileIdentity::of_path(path).unwrap()
}
