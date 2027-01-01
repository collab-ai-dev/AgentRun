//! Every command against a fake host whose sentry speaks the control channel on the socket that
//! `create` binds.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{IoSliceMut, Write as _};
use std::mem::MaybeUninit;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Duration;

use agentrun_sentry_control::{
    Event, ExitStatus, FrameBuffer, HealthItem, HealthReport, MetricKind, MetricSample,
    ProcessEntry, Reply, Request, Spawn, ThreadInfo, ThreadsReport, VERSION,
};
use parking_lot::Mutex;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};
use serde_json::{Value, json};

use super::*;
use crate::host::{
    Console, DirBind, EnterRequest, HelperStart, SentryStart, UserNs, View, ViewRequest,
};
use crate::spec::UserNamespace;

const OWN_PID: i32 = 4000;

/// How the fake sentry answers.
#[derive(Clone, Debug)]
struct Behavior {
    /// Never answer `Hello`: the sentry hangs.
    hang_hello: bool,
    /// Answer the first process's `Spawn` with this errno.
    spawn_errno: Option<i32>,
    /// The status of an exec's process, sent as events after `Spawned`.
    exec_exit: Option<ExitStatus>,
    /// The line a started helper reports, or none (its end).
    helper_line: Option<String>,
}

impl Default for Behavior {
    fn default() -> Behavior {
        Behavior {
            hang_hello: false,
            spawn_errno: None,
            exec_exit: Some(ExitStatus::Exited(7)),
            helper_line: Some("ok\n".to_owned()),
        }
    }
}

/// A fake process: its start time and whether it runs.
#[derive(Clone, Copy, Debug)]
struct Proc {
    start: u64,
    alive: bool,
}

/// The words before and after `--ready-fd`, and whether the standard I/O was null.
type HelperWords = (Vec<String>, Vec<String>, bool);

/// What the fake host and its sentries share.
#[derive(Default)]
struct Shared {
    procs: Mutex<HashMap<i32, Proc>>,
    next_pid: AtomicI32,
    behavior: Mutex<Behavior>,
    /// Requests every sentry got, with the count of descriptors that came with each.
    requests: Mutex<Vec<(Request, usize)>>,
    /// Signals sent: (pid, signal).
    signals: Mutex<Vec<(i32, i32)>>,
    /// The sentry's arguments of each start.
    sentry_args: Mutex<Vec<Vec<String>>>,
    /// The words of each helper start.
    helpers: Mutex<Vec<HelperWords>>,
    dumps: Mutex<Vec<Vec<String>>>,
    enters: Mutex<Vec<(bool, Option<i16>)>>,
    detached: Mutex<Vec<PathBuf>>,
    /// The connections of each live sentry, by its PID, to end at its kill.
    connections: Mutex<HashMap<i32, Vec<UnixStream>>>,
    dead: Mutex<HashMap<i32, Arc<AtomicBool>>>,
}

struct FakeHost {
    shared: Arc<Shared>,
}

impl FakeHost {
    fn new() -> FakeHost {
        let shared = Shared::default();
        shared.next_pid.store(100, Ordering::SeqCst);
        FakeHost {
            shared: Arc::new(shared),
        }
    }

    fn spawn_proc(&self) -> i32 {
        let pid = self.shared.next_pid.fetch_add(1, Ordering::SeqCst);
        self.shared.procs.lock().insert(
            pid,
            Proc {
                start: 1000 + pid as u64,
                alive: true,
            },
        );
        pid
    }

    fn requests(&self) -> Vec<Request> {
        self.shared
            .requests
            .lock()
            .iter()
            .map(|(r, _)| r.clone())
            .collect()
    }

    fn end(&self, pid: i32) {
        if let Some(p) = self.shared.procs.lock().get_mut(&pid) {
            p.alive = false;
        }
        if let Some(flag) = self.shared.dead.lock().get(&pid) {
            flag.store(true, Ordering::SeqCst);
        }
        for s in self
            .shared
            .connections
            .lock()
            .remove(&pid)
            .unwrap_or_default()
        {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}

impl Host for FakeHost {
    fn start_time(&self, pid: i32) -> Option<u64> {
        self.shared
            .procs
            .lock()
            .get(&pid)
            .filter(|p| p.alive)
            .map(|p| p.start)
    }

    fn signal(&self, pid: i32, signal: i32) -> std::io::Result<()> {
        self.shared.signals.lock().push((pid, signal));
        if !self.shared.procs.lock().get(&pid).is_some_and(|p| p.alive) {
            return Err(std::io::Error::from_raw_os_error(3));
        }
        if crate::names::ends_by_default(signal) {
            self.end(pid);
        }
        Ok(())
    }

    fn first_argument(&self, pid: i32) -> Option<Vec<u8>> {
        self.start_time(pid)
            .map(|_| b"/bin/agentrun-sentry".to_vec())
    }

    fn own_cgroup(&self) -> std::io::Result<String> {
        Ok("/runtime".to_owned())
    }

    fn own_pid(&self) -> i32 {
        OWN_PID
    }

    fn cgroup_read(&self, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn cgroup_write(&self, path: &Path, value: &str) -> std::io::Result<()> {
        if !path.parent().is_some_and(Path::is_dir) {
            return Err(std::io::Error::from_raw_os_error(2));
        }
        if path.file_name().is_some_and(|n| n == "cgroup.freeze") {
            std::fs::write(
                path.with_file_name("cgroup.events"),
                format!("populated 1\nfrozen {value}\n"),
            )?;
        }
        std::fs::write(path, value)
    }

    fn cgroup_make(&self, path: &Path) -> std::io::Result<()> {
        std::fs::create_dir(path)
    }

    fn cgroup_remove(&self, path: &Path) -> std::io::Result<()> {
        if !path.exists() {
            return Err(std::io::Error::from_raw_os_error(2));
        }
        std::fs::remove_dir_all(path)
    }

    fn user_namespace(&self, plan: &UserNamespace) -> Result<Option<UserNs>, Error> {
        Ok(match plan {
            UserNamespace::None => None,
            UserNamespace::New { uid, gid } => Some(UserNs {
                fd: File::open("/dev/null").unwrap().into(),
                uid: uid.clone(),
                gid: gid.clone(),
            }),
            UserNamespace::Join { expect, .. } => {
                let (uid, gid) = expect.clone().unwrap_or_default();
                Some(UserNs {
                    fd: File::open("/dev/null").unwrap().into(),
                    uid,
                    gid,
                })
            }
        })
    }

    fn prepare_view(&self, request: &ViewRequest<'_>) -> Result<View, Error> {
        std::fs::create_dir_all(request.dir.join(AREA)).unwrap();
        Ok(View {
            binds: vec![DirBind {
                letters: if request.view.readonly { "r" } else { "-" }.to_owned(),
                fd: File::open(&request.view.root).unwrap().into(),
                place: "/".to_owned(),
            }],
            files: Vec::new(),
            cwd: request.view.process.cwd.clone(),
        })
    }

    fn detach_area(&self, area: &Path) -> Result<(), Error> {
        self.shared.detached.lock().push(area.to_path_buf());
        Ok(())
    }

    fn enter(&self, request: &EnterRequest<'_>) -> Result<(), Error> {
        self.shared
            .enters
            .lock()
            .push((request.keeper, request.oom_score_adj));
        Ok(())
    }

    fn read_ahead(&self, _program: &Path) {}

    fn open_aspace(&self) -> Result<OwnedFd, Error> {
        Ok(File::open("/dev/null").unwrap().into())
    }

    fn command_line(&self) -> String {
        String::new()
    }

    fn open_console(
        &self,
        _size: Option<agentrun_sentry_control::TerminalSize>,
    ) -> Result<Console, Error> {
        let (a, b) = UnixStream::pair().unwrap();
        Ok(Console {
            master: a.into(),
            slave: b.into(),
        })
    }

    fn take_terminal(&self, _slave: BorrowedFd<'_>) -> Result<(), Error> {
        Ok(())
    }

    fn start_sentry(&self, start: &SentryStart<'_>) -> Result<i32, Error> {
        let pid = self.spawn_proc();
        self.shared.sentry_args.lock().push(start.args.clone());
        let listener = UnixListener::from(start.control.try_clone_to_owned().unwrap());
        let dead = Arc::new(AtomicBool::new(false));
        self.shared.dead.lock().insert(pid, dead.clone());
        let shared = self.shared.clone();
        std::thread::spawn(move || serve(listener, pid, shared, dead));
        Ok(pid)
    }

    fn start_helper(&self, start: &HelperStart<'_>) -> Result<(i32, File), Error> {
        let pid = self.spawn_proc();
        self.shared.helpers.lock().push((
            start.before.clone(),
            start.after.clone(),
            start.null_stdio,
        ));
        let (r, w) = crate::system::pipe_cloexec()?;
        if let Some(line) = self.shared.behavior.lock().helper_line.clone() {
            rustix::io::write(&w, line.as_bytes()).unwrap();
        } else {
            self.end(pid);
        }
        drop(w);
        Ok((pid, File::from(r)))
    }

    fn run_dump(&self, _program: &Path, args: &[String]) -> Result<i32, Error> {
        self.shared.dumps.lock().push(args.to_vec());
        Ok(0)
    }
}

/// The fake sentry's accept loop.
fn serve(listener: UnixListener, pid: i32, shared: Arc<Shared>, dead: Arc<AtomicBool>) {
    listener.set_nonblocking(true).unwrap();
    while !dead.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                shared
                    .connections
                    .lock()
                    .entry(pid)
                    .or_default()
                    .push(stream.try_clone().unwrap());
                if dead.load(Ordering::SeqCst) {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    return;
                }
                let shared = shared.clone();
                let dead = dead.clone();
                std::thread::spawn(move || connection(stream, shared, dead));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// Reads one request with the descriptors that came with it; `None` at the end.
fn read_request(
    stream: &UnixStream,
    buffer: &mut FrameBuffer,
    fds: &mut Vec<OwnedFd>,
) -> Option<(u32, Request)> {
    loop {
        if let Ok(Some(frame)) = buffer.next_frame() {
            return Some((
                frame.id,
                Request::decode(frame.kind, frame.payload).unwrap(),
            ));
        }
        let mut piece = [0u8; 4096];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(8))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let got = rustix::net::recvmsg(
            stream,
            &mut [IoSliceMut::new(&mut piece)],
            &mut control,
            RecvFlags::empty(),
        )
        .ok()?;
        for m in control.drain() {
            if let RecvAncillaryMessage::ScmRights(r) = m {
                fds.extend(r);
            }
        }
        if got.bytes == 0 {
            return None;
        }
        buffer.extend(&piece[..got.bytes]);
    }
}

fn connection(stream: UnixStream, shared: Arc<Shared>, dead: Arc<AtomicBool>) {
    let mut writer = stream.try_clone().unwrap();
    let mut buffer = FrameBuffer::new();
    let mut fds = Vec::new();
    let mut next_exec = 7;
    while let Some((id, request)) = read_request(&stream, &mut buffer, &mut fds) {
        let taken = std::mem::take(&mut fds).len();
        shared.requests.lock().push((request.clone(), taken));
        let behavior = shared.behavior.lock().clone();
        let mut events = Vec::new();
        let reply = match &request {
            Request::Hello { .. } if behavior.hang_hello => {
                while !dead.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                return;
            }
            Request::Hello { .. } => Reply::Hello { version: VERSION },
            Request::Spawn(s) if s.init => match behavior.spawn_errno {
                Some(errno) => Reply::Failed { errno },
                None => Reply::Spawned { pid: 1 },
            },
            Request::Spawn(_) => {
                let pid = next_exec;
                next_exec += 1;
                events.push(Event::Started { pid }.encode());
                if let Some(status) = behavior.exec_exit {
                    events.push(
                        Event::Exited {
                            pid,
                            status,
                            core: false,
                        }
                        .encode(),
                    );
                }
                Reply::Spawned { pid }
            }
            Request::List => Reply::List(vec![
                ProcessEntry {
                    pid: 1,
                    comm: "sh".into(),
                    ..ProcessEntry::default()
                },
                ProcessEntry {
                    pid: 2,
                    parent: 1,
                    comm: "sleep".into(),
                    ..ProcessEntry::default()
                },
                ProcessEntry {
                    pid: 3,
                    parent: 1,
                    comm: "cat".into(),
                    ..ProcessEntry::default()
                },
            ]),
            Request::Metrics => Reply::Metrics(vec![
                MetricSample {
                    name: "agentrun_sentry_descriptors".into(),
                    kind: MetricKind::Gauge,
                    labels: vec![],
                    value: 11,
                },
                MetricSample {
                    name: "agentrun_sentry_exits_total".into(),
                    kind: MetricKind::Counter,
                    labels: vec![("reason".into(), "syscall".into())],
                    value: 5,
                },
            ]),
            Request::Health => Reply::Health(HealthReport {
                bound_ms: 180_000,
                table_busy: false,
                async_stuck_ms: 0,
                items: vec![HealthItem {
                    thread: None,
                    request: "spawn".into(),
                    stuck_ms: 190_000,
                }],
            }),
            Request::Threads => Reply::Threads(ThreadsReport {
                table_busy: false,
                threads: vec![ThreadInfo {
                    pid: 1,
                    tid: 1,
                    host_tid: 4242,
                    comm: "sh".into(),
                    in_application: false,
                    waiting: true,
                    call: Some(61),
                    enters: 3,
                }],
            }),
            Request::Signal { pid: 404, .. } => Reply::Failed { errno: 3 },
            _ => Reply::Done,
        };
        if writer.write_all(&reply.encode(id)).is_err() {
            return;
        }
        for e in events {
            if writer.write_all(&e).is_err() {
                return;
            }
        }
    }
}

/// A container's world: a state root, a cgroup hierarchy, an index, a bundle and the binaries.
struct Env {
    dir: tempfile::TempDir,
    host: FakeHost,
}

#[derive(Debug)]
struct Out {
    code: i32,
    out: String,
    err: String,
}

impl Out {
    fn ok(self) -> String {
        assert_eq!(self.code, 0, "stderr: {}", self.err);
        self.out
    }

    fn failed(self) -> String {
        assert_eq!(self.code, 1, "stdout: {}", self.out);
        let line = self.err.trim_end();
        line.strip_prefix("agentrun-sentry-oci: ")
            .unwrap_or_else(|| panic!("error line {line}"))
            .to_owned()
    }
}

/// The application container's spec of the tests.
fn app_spec() -> Value {
    json!({
        "ociVersion": "1.2.0",
        "process": {
            "args": ["sh", "-c", "echo hi"],
            "env": ["PATH=/bin"],
            "cwd": "/work",
            "user": {"uid": 0, "gid": 0},
            "oomScoreAdj": 500
        },
        "root": {"path": "rootfs", "readonly": true},
        "hostname": "c1-host",
        "mounts": [{"destination": "/proc", "type": "proc", "source": "proc"}],
        "linux": {
            "cgroupsPath": "/pods/c1",
            "resources": {"memory": {"limit": 134217728}, "pids": {"limit": 64}},
            "namespaces": [{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "network"}],
            "maskedPaths": ["/proc/kcore"],
            "readonlyPaths": ["/proc/sys"],
            "seccomp": {"defaultAction": "SCMP_ACT_ALLOW", "flags": ["SECCOMP_FILTER_FLAG_LOG"],
                        "syscalls": [{"names": ["mkdir"], "action": "SCMP_ACT_ERRNO", "errnoRet": 1}]}
        },
        "annotations": {"note": "x"}
    })
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::Builder::new().prefix("o").tempdir().unwrap();
        for d in ["bin", "cg/runtime", "bundle/rootfs", "index"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        std::fs::write(dir.path().join("bin/agentrun-sentry"), b"").unwrap();
        let env = Env {
            dir,
            host: FakeHost::new(),
        };
        env.spec(&app_spec());
        env
    }

    fn path(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }

    fn root(&self) -> PathBuf {
        self.path("r")
    }

    fn spec(&self, spec: &Value) {
        std::fs::write(self.path("bundle/config.json"), spec.to_string()).unwrap();
    }

    fn paths(&self) -> Paths {
        Paths {
            cgroup_root: self.path("cg"),
            index_dir: self.path("index"),
            executable: self.path("bin/agentrun-sentry-oci"),
        }
    }

    fn run(&self, line: &str) -> Out {
        self.run_with(line, b"")
    }

    fn run_with(&self, line: &str, input: &[u8]) -> Out {
        let mut args: Vec<OsString> = vec![
            "--root".into(),
            self.root().into(),
            "--log".into(),
            self.path("log.json").into(),
            "--log-format".into(),
            "json".into(),
        ];
        let line = line
            .replace("{bundle}", &self.path("bundle").to_string_lossy())
            .replace("{dir}", &self.dir.path().to_string_lossy());
        args.extend(line.split_whitespace().map(OsString::from));
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = input;
        let code = run(
            &args,
            &self.host,
            self.paths(),
            Io {
                out: &mut out,
                err: &mut err,
                input: &mut input,
            },
            false,
        );
        Out {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn create(&self, id: &str) -> String {
        self.run(&format!(
            "create --bundle {{bundle}} --pid-file {{dir}}/{id}.pid {id}"
        ))
        .ok()
    }

    fn state(&self, id: &str) -> Value {
        serde_json::from_str(&self.run(&format!("state {id}")).ok()).unwrap()
    }

    fn status(&self, id: &str) -> String {
        self.state(id)["status"].as_str().unwrap().to_owned()
    }

    fn record(&self, id: &str) -> ContainerState {
        StateDir::new(&self.root(), id).load().unwrap()
    }

    fn log_lines(&self) -> Vec<Value> {
        std::fs::read_to_string(self.path("log.json"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

#[test]
fn create_start_kill_and_delete() {
    let env = Env::new();
    env.create("c1");
    let record = env.record("c1");
    assert_eq!(record.init, 1);
    assert!(record.pid >= 100);
    assert!(!record.keeper);
    assert!(record.own_cgroup);
    assert_eq!(
        record.rootfs,
        env.path("bundle/rootfs")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
    );
    let state = env.state("c1");
    assert_eq!(state["status"], "created");
    assert_eq!(state["pid"], record.pid);
    assert_eq!(state["ociVersion"], "1.2.0");
    assert_eq!(state["owner"], "");
    assert_eq!(state["annotations"]["note"], "x");
    // The PID file, the index entry, the cgroup files and the compiled filter.
    let pid_file = std::fs::read_to_string(env.path("c1.pid")).unwrap();
    assert_eq!(pid_file, record.pid.to_string());
    let entry = std::fs::read_to_string(env.path("index").join(record.pid.to_string())).unwrap();
    assert!(entry.contains("container=c1\n"));
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/memory.max")).unwrap(),
        "134217728"
    );
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/memory.high")).unwrap(),
        "125829120"
    );
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/pids.max")).unwrap(),
        "64"
    );
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/cgroup.procs")).unwrap(),
        OWN_PID.to_string()
    );
    let filter = std::fs::read(env.root().join("c1/seccomp.bpf")).unwrap();
    assert_eq!(filter.len() % 8, 1);
    assert_eq!(*filter.last().unwrap(), 1);
    // The sentry's command line.
    let args = env.host.shared.sentry_args.lock()[0].clone();
    assert_eq!(&args[..4], ["--log-fd", "2", "--watchdog", "180"]);
    let confine = args.iter().position(|a| a == "--confine").unwrap();
    assert_eq!(
        PathBuf::from(&args[confine + 1]),
        env.root().join("c1/root")
    );
    assert!(
        args.windows(2)
            .any(|w| w[0] == "--bind-flags" && w[1] == "r")
    );
    assert!(
        args.windows(2)
            .any(|w| w[0] == "--hostname" && w[1] == "c1-host")
    );
    assert_eq!(env.host.shared.enters.lock()[0], (false, Some(500)));
    // The first process: held, init, a new PID namespace, the filter, the paths, 3 descriptors.
    let spawn = env
        .host
        .shared
        .requests
        .lock()
        .iter()
        .find_map(|(r, n)| match r {
            Request::Spawn(s) => Some((s.clone(), *n)),
            _ => None,
        })
        .unwrap();
    let (s, descriptors): (Box<Spawn>, usize) = spawn;
    assert!(s.held && s.init && s.new_pid_ns && s.new_session && !s.tied);
    assert_eq!(s.cwd, "/work");
    assert_eq!(s.targets, vec![0, 1, 2]);
    assert_eq!(descriptors, 3);
    assert_eq!(s.oom_score_adj, Some(500));
    assert_eq!(s.masked_paths, vec![b"/proc/kcore".to_vec()]);
    assert!(s.seccomp.as_ref().unwrap().log);

    env.run("start c1").ok();
    assert!(env.host.requests().contains(&Request::Release { pid: 1 }));
    assert_eq!(env.status("c1"), "running");
    assert!(
        env.run("start c1")
            .failed()
            .contains("cannot start a container that is running")
    );

    env.run("kill c1").ok();
    assert!(env.host.requests().contains(&Request::Signal {
        pid: 1,
        signal: 15,
        group: false
    }));
    env.run("kill c1 KILL").ok();
    assert_eq!(env.status("c1"), "stopped");
    assert_eq!(env.state("c1")["pid"], 0);
    assert_eq!(env.run("kill c1 TERM").failed(), "container not running");

    env.run("delete c1").ok();
    assert!(!env.root().join("c1").exists());
    assert!(!env.path("cg/pods/c1").exists());
    assert!(!env.path("index").join(record.pid.to_string()).exists());
    assert_eq!(env.run("state c1").failed(), "container c1 does not exist");
    assert_eq!(env.host.shared.detached.lock().len(), 1);
}

#[test]
fn bad_ids_are_refused_by_every_command() {
    let env = Env::new();
    for command in [
        "create --bundle {bundle}",
        "start",
        "state",
        "kill",
        "delete",
        "exec --process /p",
        "ps",
        "pause",
        "resume",
        "update -r -",
        "metrics",
        "debug --threads",
    ] {
        let out = env.run(&format!("{command} ../x"));
        assert_eq!(out.failed(), "invalid container id \"../x\"", "{command}");
    }
    // A usage error never reaches --log.
    assert!(env.log_lines().is_empty());
}

#[test]
fn create_refusals_leave_nothing() {
    let env = Env::new();
    let mut spec = app_spec();
    spec["hooks"] = json!({"prestart": [{"path": "/bin/true"}]});
    env.spec(&spec);
    assert_eq!(
        env.run("create --bundle {bundle} c1").failed(),
        "hooks.prestart is not supported by the sentry"
    );
    assert!(!env.root().join("c1").exists());
    // The refusal reached --log as a JSON line.
    let lines = env.log_lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["level"], "error");
    assert_eq!(
        lines[0]["msg"],
        "hooks.prestart is not supported by the sentry"
    );

    env.spec(&app_spec());
    assert!(
        env.run("create --bundle {bundle} --preserve-fds 2 c1")
            .failed()
            .contains("--preserve-fds")
    );
    assert!(
        env.run("--systemd-cgroup create --bundle {bundle} c1")
            .failed()
            .starts_with("--systemd-cgroup")
    );
    let mut spec = app_spec();
    spec["process"]["terminal"] = json!(true);
    env.spec(&spec);
    assert_eq!(
        env.run("create --bundle {bundle} c1").failed(),
        "process.terminal needs --console-socket"
    );
    std::fs::write(env.path("bundle/config.json"), b"{not json").unwrap();
    assert!(
        env.run("create --bundle {bundle} c1")
            .failed()
            .starts_with("parse ")
    );
    assert!(
        env.run("create --bundle {dir}/nowhere c1")
            .failed()
            .starts_with("canonicalize the bundle")
    );
    std::fs::remove_file(env.path("bin/agentrun-sentry")).unwrap();
    env.spec(&app_spec());
    assert!(
        env.run("create --bundle {bundle} c1")
            .failed()
            .starts_with("no agentrun-sentry beside")
    );
    assert!(!env.root().join("c1").exists());
}

#[test]
fn an_existing_id_is_refused() {
    let env = Env::new();
    env.create("c1");
    assert_eq!(
        env.run("create --bundle {bundle} c1").failed(),
        "container with id exists: c1"
    );
}

#[test]
fn a_failed_spawn_unwinds_the_create() {
    let env = Env::new();
    env.host.shared.behavior.lock().spawn_errno = Some(2);
    let err = env.run("create --bundle {bundle} c1").failed();
    assert_eq!(
        err,
        "start the container's process \"sh\": the sentry: No such file or directory"
    );
    assert!(!env.root().join("c1").exists());
    assert!(!env.path("cg/pods/c1").exists());
    // The sentry was killed and the runtime went back to its own cgroup.
    let sentry = env.host.shared.signals.lock()[0];
    assert_eq!(sentry.1, 9);
    assert_eq!(env.host.start_time(sentry.0), None);
    assert_eq!(
        std::fs::read_to_string(env.path("cg/runtime/cgroup.procs")).unwrap(),
        OWN_PID.to_string()
    );
    assert_eq!(env.host.shared.detached.lock().len(), 1);
}

#[test]
fn the_console_master_goes_to_the_console_socket() {
    let env = Env::new();
    let mut spec = app_spec();
    spec["process"]["terminal"] = json!(true);
    spec["process"]["consoleSize"] = json!({"height": 40, "width": 120});
    env.spec(&spec);
    let socket = env.path("console.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let reader = std::thread::spawn(move || crate::console::tests::receive(&listener));
    env.run("create --bundle {bundle} --console-socket {dir}/console.sock c1")
        .ok();
    let (data, fds) = reader.join().unwrap();
    assert_eq!(data, b"/dev/ptmx");
    assert_eq!(fds.len(), 1);
    let (spawn, descriptors) = env
        .host
        .shared
        .requests
        .lock()
        .iter()
        .find_map(|(r, n)| match r {
            Request::Spawn(s) => Some((s.clone(), *n)),
            _ => None,
        })
        .unwrap();
    assert_eq!(descriptors, 2);
    assert_eq!(
        spawn.terminal,
        Some(agentrun_sentry_control::TerminalSize {
            rows: 40,
            columns: 120
        })
    );
    let args = env.host.shared.sentry_args.lock()[0].clone();
    assert!(args.contains(&"--console-fd".to_owned()));
}

#[test]
fn a_sandbox_container_runs_a_keeper() {
    let env = Env::new();
    let mut spec = app_spec();
    spec["annotations"] = json!({"io.kubernetes.cri.container-type": "sandbox"});
    env.spec(&spec);
    env.create("pod");
    let record = env.record("pod");
    assert!(record.keeper);
    assert_eq!(record.init, 0);
    let helpers = env.host.shared.helpers.lock().clone();
    assert_eq!(helpers, vec![(vec!["__keeper".to_owned()], vec![], true)]);
    assert!(env.host.shared.sentry_args.lock().is_empty());
    assert!(env.host.shared.enters.lock()[0].0);
    assert!(
        std::fs::read_dir(env.path("index"))
            .unwrap()
            .next()
            .is_none()
    );
    assert_eq!(env.status("pod"), "created");
    env.run("start pod").ok();
    assert_eq!(env.status("pod"), "running");
    assert!(env.host.requests().is_empty());
    assert_eq!(
        env.run("exec --process /p pod").failed(),
        "the sandbox container runs no process to exec in"
    );
    assert_eq!(
        env.run("metrics pod").failed(),
        "the sandbox container runs no sentry"
    );
    env.run("kill pod TERM").ok();
    assert_eq!(
        *env.host.shared.signals.lock().last().unwrap(),
        (record.pid, 15)
    );
    assert_eq!(env.status("pod"), "stopped");
    env.run("delete pod").ok();
    assert!(!env.root().join("pod").exists());
}

#[test]
fn a_keeper_that_ends_before_it_is_ready_fails_the_create() {
    let env = Env::new();
    let mut spec = app_spec();
    spec["annotations"] = json!({"io.kubernetes.cri-o.ContainerType": "sandbox"});
    env.spec(&spec);
    env.host.shared.behavior.lock().helper_line = None;
    assert_eq!(
        env.run("create --bundle {bundle} pod").failed(),
        "the keeper of the pod's namespaces ended before it was ready"
    );
    assert!(!env.root().join("pod").exists());
}

#[test]
fn pause_resume_and_the_signals_of_a_paused_container() {
    let env = Env::new();
    env.create("c1");
    env.run("start c1").ok();
    env.run("pause c1").ok();
    assert_eq!(env.status("c1"), "paused");
    assert_eq!(
        env.run("kill c1 TERM").failed(),
        "cannot signal container c1 that is paused: resume it first, or send SIGKILL"
    );
    assert!(
        env.run("pause c1")
            .failed()
            .contains("cannot pause a container that is paused")
    );
    assert!(env.run("metrics c1").failed().contains("paused"));
    env.run("resume c1").ok();
    assert_eq!(env.status("c1"), "running");
    assert!(
        env.run("resume c1")
            .failed()
            .contains("cannot resume a container that is running")
    );
    env.run("pause c1").ok();
    assert!(
        env.run("delete c1")
            .failed()
            .contains("that is not stopped: paused")
    );
    env.run("kill c1 KILL").ok();
    assert_eq!(env.status("c1"), "stopped");
    assert!(
        env.run("pause c1")
            .failed()
            .contains("cannot pause a container that is stopped")
    );
    env.run("delete c1").ok();
}

#[test]
fn kill_of_a_created_container_and_kill_all() {
    let env = Env::new();
    env.create("c1");
    env.run("kill c1 WINCH").ok();
    assert_eq!(env.status("c1"), "created");
    env.run("kill c1 9").ok();
    assert_eq!(env.status("c1"), "stopped");
    env.create("c2");
    env.run("start c2").ok();
    env.run("kill --all c2 USR1").ok();
    let signals: Vec<(i32, u32)> = env
        .host
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Signal { pid, signal, .. } => Some((pid, signal)),
            _ => None,
        })
        .collect();
    assert_eq!(signals, vec![(2, 10), (3, 10), (1, 10)]);
    assert_eq!(env.run("kill c2 0").failed(), "invalid signal \"0\"");
    assert_eq!(
        env.run("kill nope RTMIN+31").failed(),
        "invalid signal \"RTMIN+31\""
    );
}

#[test]
fn ps_update_and_list() {
    let env = Env::new();
    env.create("c1");
    std::fs::write(env.path("cg/pods/c1/cgroup.procs"), "101\n102\n").unwrap();
    assert_eq!(env.run("ps --format json c1").ok(), "[101,102]\n");
    assert_eq!(env.run("ps c1").ok(), "PID\n101\n102\n");
    env.run_with(
        "update --resources - c1",
        br#"{"memory":{"limit":268435456},"cpu":{"shares":1024}}"#,
    )
    .ok();
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/memory.max")).unwrap(),
        "268435456"
    );
    assert_eq!(
        std::fs::read_to_string(env.path("cg/pods/c1/cpu.weight")).unwrap(),
        "39"
    );
    std::fs::write(env.path("res.json"), br#"{"memory":{"swappiness":10}}"#).unwrap();
    assert!(
        env.run("update -r {dir}/res.json c1")
            .failed()
            .contains("swappiness")
    );
    assert!(
        env.run_with("update -r - c1", b"{")
            .failed()
            .starts_with("parse the resources")
    );

    env.create("c0");
    let table = env.run("list").ok();
    let lines: Vec<&str> = table.lines().collect();
    assert!(lines[0].starts_with("ID"));
    assert!(lines[0].contains("PID") && lines[0].ends_with("CREATED"));
    assert!(lines[1].starts_with("c0 "));
    assert!(lines[2].starts_with("c1 "));
    let json: Value = serde_json::from_str(&env.run("list --format json").ok()).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 2);
    assert_eq!(json[1]["id"], "c1");
    assert_eq!(json[1]["status"], "created");

    env.run("kill c1 KILL").ok();
    assert_eq!(env.run("ps --format json c1").ok(), "[]\n");
    assert_eq!(
        env.run("update -r - c1").failed(),
        "cannot update a container that is stopped"
    );
}

#[test]
fn metrics_and_debug() {
    let env = Env::new();
    env.create("c1");
    env.run("start c1").ok();
    let text = env.run("metrics c1").ok();
    assert!(text.contains("agentrun_sentry_descriptors{container=\"c1\"} 11\n"));
    assert!(text.contains("agentrun_sentry_exits_total{container=\"c1\",reason=\"syscall\"} 5\n"));

    let threads = env.run("debug --threads c1").ok();
    assert_eq!(
        threads,
        "PID TID HOST STATE CALL COMM\n1 1 4242 waiting 61 sh\n"
    );

    // A finding ends with status 1 and no error line.
    let health = env.run("debug --health c1");
    assert_eq!(health.code, 1);
    assert!(health.err.is_empty());
    assert!(health.out.starts_with("bound 180000 ms\n"));
    assert!(health.out.contains("request spawn stuck 190000 ms"));

    env.run("debug --call-metrics calls,latency c1").ok();
    assert!(
        env.host
            .requests()
            .contains(&Request::MetricsSet { switches: 3 })
    );

    let record = env.record("c1");
    env.run("debug --stacks --symbols /syms c1").ok();
    let dump = env.host.shared.dumps.lock()[0].clone();
    assert_eq!(dump[..2], ["--dump".to_owned(), record.pid.to_string()]);
    assert_eq!(dump[2], "--dump-control");
    assert_eq!(dump[4..], ["--dump-symbols".to_owned(), "/syms".to_owned()]);

    let log = env.root().join("c1/sentry.log");
    let mut lines = String::new();
    for i in 0..300 {
        lines.push_str(&format!("{{\"n\":{i}}}\n"));
    }
    std::fs::write(&log, lines).unwrap();
    let tail = env.run("debug --log --lines 2 c1").ok();
    assert_eq!(tail, "{\"n\":298}\n{\"n\":299}\n");
    assert_eq!(env.run("debug --log c1").ok().lines().count(), 200);
    env.run("kill c1 KILL").ok();
    // The log reads after the sentry ended; the other modes refuse a stopped container.
    env.run("debug --log --lines 1 c1").ok();
    assert!(env.run("debug --threads c1").failed().contains("stopped"));
    assert!(env.run("metrics c1").failed().contains("stopped"));
}

#[test]
fn exec_proxies_its_process_to_its_end() {
    let env = Env::new();
    env.create("c1");
    env.run("start c1").ok();
    std::fs::write(
        env.path("p.json"),
        json!({"args": ["sh", "-c", "exit 7"], "cwd": "/tmp", "env": ["A=1"], "user": {"uid": 5, "gid": 6}})
            .to_string(),
    )
    .unwrap();
    let out = env.run("exec --process {dir}/p.json c1");
    assert_eq!(out.code, 7, "{}", out.err);
    let spawn = env
        .host
        .requests()
        .into_iter()
        .filter_map(|r| match r {
            Request::Spawn(s) if !s.init => Some(s),
            _ => None,
        })
        .next()
        .unwrap();
    assert!(spawn.tied && spawn.new_session && !spawn.held);
    assert_eq!(spawn.pid_ns_of, Some(1));
    assert_eq!(spawn.cwd, "/tmp");
    assert_eq!((spawn.uid, spawn.gid), (5, 6));
    // The filter comes from seccomp.bpf, its last byte the log flag.
    let filter = spawn.seccomp.unwrap();
    assert!(filter.log);
    assert!(filter.is_whole());

    env.host.shared.behavior.lock().exec_exit = Some(ExitStatus::Signaled(9));
    assert_eq!(env.run("exec --process {dir}/p.json c1").code, 137);
    env.host.shared.behavior.lock().exec_exit = Some(ExitStatus::Signaled(200));
    assert_eq!(env.run("exec --process {dir}/p.json c1").code, 255);

    std::fs::write(env.path("bad.json"), json!({"args": []}).to_string()).unwrap();
    assert!(
        env.run("exec --process {dir}/bad.json c1")
            .failed()
            .contains("process.args")
    );
    assert!(
        env.run("exec c1 sh")
            .failed()
            .contains("no command as operands")
    );
    env.run("kill c1 KILL").ok();
    assert_eq!(
        env.run("exec --process {dir}/p.json c1").failed(),
        "cannot exec in a stopped container"
    );
}

#[test]
fn exec_detach_leaves_a_proxy() {
    let env = Env::new();
    env.create("c1");
    std::fs::write(
        env.path("p.json"),
        json!({"args": ["sleep", "9"]}).to_string(),
    )
    .unwrap();
    env.run("exec --detach --pid-file {dir}/e.pid --process {dir}/p.json c1")
        .ok();
    let (before, after, null) = env.host.shared.helpers.lock()[0].clone();
    assert_eq!(
        before,
        vec![
            "--root".to_owned(),
            env.root().to_string_lossy().into_owned(),
            "__exec-proxy".to_owned(),
            "--process".to_owned(),
            env.path("p.json").to_string_lossy().into_owned(),
        ]
    );
    assert_eq!(after, vec!["c1".to_owned()]);
    assert!(!null);
    let pid: i32 = std::fs::read_to_string(env.path("e.pid"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(pid > 0);

    env.host.shared.behavior.lock().helper_line = Some("err start \"sleep\": boom\n".to_owned());
    assert_eq!(
        env.run("exec -d --process {dir}/p.json c1").failed(),
        "start \"sleep\": boom"
    );
    env.host.shared.behavior.lock().helper_line = None;
    assert_eq!(
        env.run("exec -d --process {dir}/p.json c1").failed(),
        "the exec proxy ended before its process started"
    );
}

#[test]
fn delete_of_a_directory_with_no_record() {
    let env = Env::new();
    std::fs::create_dir_all(env.root().join("c9")).unwrap();
    assert_eq!(env.run("delete c9").failed(), "container c9 does not exist");
    assert!(!env.root().join("c9").exists());
    std::fs::create_dir_all(env.root().join("c9")).unwrap();
    env.run("delete --force c9").ok();
    assert!(!env.root().join("c9").exists());
    env.run("delete -f nothing").ok();
    assert_eq!(
        env.run("delete nothing").failed(),
        "container nothing does not exist"
    );
}

#[test]
fn delete_force_of_a_running_container() {
    let env = Env::new();
    env.create("c1");
    env.run("start c1").ok();
    assert_eq!(
        env.run("delete c1").failed(),
        "cannot delete container c1 that is not stopped: running"
    );
    env.run("delete --force c1").ok();
    assert!(!env.root().join("c1").exists());
}

#[test]
fn a_kill_and_a_delete_beside_a_create_that_waits_for_its_sentry() {
    let env = Arc::new(Env::new());
    env.host.shared.behavior.lock().hang_hello = true;
    let creating = {
        let env = env.clone();
        std::thread::spawn(move || env.run("create --bundle {bundle} c1"))
    };
    // Wait for the record that names the sentry's PID: the create holds the lock.
    let dir = StateDir::new(&env.root(), "c1");
    let started = std::time::Instant::now();
    loop {
        if dir.read().ok().flatten().is_some_and(|r| r.pid != 0) {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "no record");
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut probe = dir.open_lock().unwrap();
    assert!(!probe.try_take().unwrap(), "the create holds the lock");
    drop(probe);
    let kill_start = std::time::Instant::now();
    env.run("kill c1 KILL").ok();
    assert!(kill_start.elapsed() < Duration::from_secs(1));
    let out = creating.join().unwrap();
    assert!(out.failed().starts_with("the sentry: "));
    assert!(!env.root().join("c1").exists());

    // delete --force beside a second waiting create.
    let creating = {
        let env = env.clone();
        std::thread::spawn(move || env.run("create --bundle {bundle} c2"))
    };
    let dir = StateDir::new(&env.root(), "c2");
    let started = std::time::Instant::now();
    while !dir.read().ok().flatten().is_some_and(|r| r.pid != 0) {
        assert!(started.elapsed() < Duration::from_secs(10), "no record");
        std::thread::sleep(Duration::from_millis(2));
    }
    let delete_start = std::time::Instant::now();
    env.run("delete --force c2").ok();
    assert!(delete_start.elapsed() < Duration::from_secs(1));
    assert_eq!(creating.join().unwrap().code, 1);
    assert!(!env.root().join("c2").exists());
    assert!(!env.path("cg/pods/c1").exists());
}

#[test]
fn concurrent_starts_and_creates_on_one_container() {
    let env = Arc::new(Env::new());
    let creates: Vec<_> = (0..4)
        .map(|_| {
            let env = env.clone();
            std::thread::spawn(move || env.run("create --bundle {bundle} c1"))
        })
        .collect();
    let outs: Vec<Out> = creates.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(outs.iter().filter(|o| o.code == 0).count(), 1);
    for o in outs.into_iter().filter(|o| o.code != 0) {
        assert_eq!(o.failed(), "container with id exists: c1");
    }
    let starts: Vec<_> = (0..4)
        .map(|_| {
            let env = env.clone();
            std::thread::spawn(move || env.run("start c1"))
        })
        .collect();
    let outs: Vec<Out> = starts.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(outs.iter().filter(|o| o.code == 0).count(), 1);
    for o in outs.into_iter().filter(|o| o.code != 0) {
        assert_eq!(o.failed(), "cannot start a container that is running");
    }
    let releases = env
        .host
        .requests()
        .into_iter()
        .filter(|r| matches!(r, Request::Release { .. }))
        .count();
    assert_eq!(releases, 1);
}

#[test]
fn a_record_with_pid_zero_is_unfinished_and_stopped() {
    let env = Env::new();
    let dir = StateDir::new(&env.root(), "c3");
    crate::state::make_root(&env.root()).unwrap();
    dir.make().unwrap();
    let record = ContainerState {
        id: "c3".into(),
        cgroup: env.path("cg/c3").to_string_lossy().into_owned(),
        own_cgroup: true,
        ..ContainerState::default()
    };
    dir.write(&record).unwrap();
    assert_eq!(record.phase(), crate::state::Phase::Unfinished);
    assert_eq!(env.status("c3"), "stopped");
    // delete kills every PID of its own cgroup.
    std::fs::create_dir_all(env.path("cg/c3")).unwrap();
    let orphan = env.host.spawn_proc();
    std::fs::write(env.path("cg/c3/cgroup.procs"), format!("{orphan}\n")).unwrap();
    env.run("delete c3").ok();
    assert_eq!(env.host.start_time(orphan), None);
    assert!(!env.path("cg/c3").exists());
}

#[test]
fn help_version_and_unknown_commands_through_run() {
    let env = Env::new();
    assert!(env.run("--version").ok().contains("spec: 1.2.0"));
    assert!(env.run("help kill").ok().contains("--all"));
    assert!(
        env.run("features")
            .failed()
            .starts_with("unknown command \"features\"")
    );
    assert!(env.run("--criu x state c1").failed().contains("--criu"));
    assert!(env.log_lines().is_empty());
}

#[test]
fn the_debug_log_of_a_missing_container() {
    let env = Env::new();
    assert_eq!(
        env.run("debug --log c1").failed(),
        "container c1 does not exist"
    );
    let lines = env.log_lines();
    assert_eq!(lines.len(), 1);
}
