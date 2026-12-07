//! Nodes over a real VMM backend. The run names the backend (`--backend firecracker` or
//! `--backend cloud-hypervisor`, or `AGENTRUN_ACCEPTANCE_BACKEND`); the node's processes are then
//! the node daemon's binary (`agentrund`, its control, network and remote processes) run as child
//! processes of this one over a node file that names the VMM binary, the guest kernel, the tools
//! drive and a node-configured template whose root is an encoded overlay root. The guests are
//! real guests behind the VMMs' vsock: their agent is the tools drive's.
//!
//! What a scenario reaches of a process in process on the simulated backend it reaches here from
//! outside: a crash is a `SIGKILL`; a kill point is a debugger's breakpoint on the kill point's
//! function, at which the debugger kills the process; the VMMs are the processes of the node's
//! cgroup tree. A scenario that needs the simulated host itself (its faults, the guests' test
//! double, the engine in process) answers that it runs on the simulated backend only.
//!
//! The run's inputs, each an environment variable:
//!
//! - `AGENTRUN_ACCEPTANCE_AGENTRUND`: the daemon's binary (default: `agentrund` beside the test
//!   binary's directory);
//! - `AGENTRUN_ACCEPTANCE_VMM`, `AGENTRUN_ACCEPTANCE_KERNEL`: the VMM binary and guest kernel;
//! - `AGENTRUN_ACCEPTANCE_TOOLS_DRIVE`: the tools drive (its attestation beside it);
//! - `AGENTRUN_ACCEPTANCE_ROOT_MANIFEST`: the template root's manifest, as `agentrun-remote-image
//!   encode-overlay` writes it;
//! - `AGENTRUN_ACCEPTANCE_BOOT_ARGS`: the base command line, where the backend's default does not
//!   fit the host;
//! - `AGENTRUN_ACCEPTANCE_DIR`: where node directories are made (default
//!   `/var/lib/agentrun-acceptance`: a disk, outside the temporary directories a unit makes
//!   private);
//! - `AGENTRUN_ACCEPTANCE_LOGS`: where each process's log is kept (default `<dir>/acceptance-logs`);
//! - `AGENTRUN_ACCEPTANCE_DAEMON_LOG`: the processes' log filter (default `info`);
//! - `AGENTRUN_ACCEPTANCE_POOL`: the VMM process pool's depth (default 0: every VMM hosts a VM);
//! - `AGENTRUN_ACCEPTANCE_MEM_MIB`: the machine's default guest memory (default 512);
//! - `AGENTRUN_ACCEPTANCE_SNAPSHOT_MODE`: the node file's `snapshot.mode` (default: the backend's).

use std::io::{BufRead as _, BufReader};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_identity::BackendId;
use parking_lot::{Condvar, Mutex};

/// The prefix of the answer of a scenario that runs on the simulated backend only.
pub const SIM_ONLY: &str = "simulated backend only: ";

/// The prefix of the answer of a scenario that runs on a real backend only: the simulated
/// backend's guests hold no bytes.
pub const REAL_ONLY: &str = "a real backend only: ";

/// The prefix of the answer of a scenario a real backend runs only on a host of more logical
/// CPUs than this one has.
pub const NEEDS_HOST: &str = "a larger host only: ";

/// The backend a run's nodes run over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Simulated,
    Firecracker,
    CloudHypervisor,
}

impl Backend {
    fn parse(text: &str) -> Option<Backend> {
        match text {
            "simulated" | "sim" => Some(Backend::Simulated),
            "firecracker" | "fc" => Some(Backend::Firecracker),
            "cloud-hypervisor" | "cloud-hv" | "ch" => Some(Backend::CloudHypervisor),
            _ => None,
        }
    }

    /// The backend's name in a node file.
    pub fn node_file_name(self) -> &'static str {
        match self {
            Backend::Simulated => "simulated",
            Backend::Firecracker => "firecracker",
            Backend::CloudHypervisor => "cloud-hv",
        }
    }
}

static BACKEND: OnceLock<Backend> = OnceLock::new();

/// Decides the run's backend from its arguments (`--backend NAME`) or the environment.
pub fn choose() -> Result<Backend, String> {
    let mut words = std::env::args().skip(1);
    let mut named = std::env::var("AGENTRUN_ACCEPTANCE_BACKEND").ok();
    while let Some(word) = words.next() {
        if word == "--backend" {
            named = words.next();
        } else if let Some(name) = word.strip_prefix("--backend=") {
            named = Some(name.to_owned());
        }
    }
    let backend = match named {
        None => Backend::Simulated,
        Some(name) => Backend::parse(&name).ok_or_else(|| format!("no backend {name}"))?,
    };
    let _ = BACKEND.set(backend);
    Ok(backend)
}

/// The run's backend.
pub fn backend() -> Backend {
    *BACKEND.get_or_init(|| Backend::Simulated)
}

/// Whether the run's nodes run over a real backend.
pub fn is_real() -> bool {
    backend() != Backend::Simulated
}

/// Fails a scenario that needs the simulated host on a real backend, saying why.
pub fn needs_sim(why: &str) -> Result<(), String> {
    if is_real() {
        Err(format!("{SIM_ONLY}{why}"))
    } else {
        Ok(())
    }
}

/// Answers a scenario that needs a real backend's guest on the simulated backend, saying why.
pub fn needs_real(why: &str) -> Result<(), String> {
    if is_real() {
        Ok(())
    } else {
        Err(format!("{REAL_ONLY}{why}"))
    }
}

/// Answers a scenario that starts `guests` guests of one vCPU at once, on a real backend, as not
/// runnable where the host has fewer logical CPUs than that: each start's VMM and guest keep a CPU
/// busy while they load and wake, so on fewer CPUs the starts slow past their budgets and the
/// result says nothing about the code. The simulated backend's guests take no CPU.
pub fn needs_cpus(guests: usize) -> Result<(), String> {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    if !is_real() || cpus >= guests {
        return Ok(());
    }
    Err(format!(
        "{NEEDS_HOST}{guests} guests start at once and the host has {cpus} logical CPUs"
    ))
}

/// What a real backend's nodes are made of.
#[derive(Clone, Debug)]
pub struct Kit {
    pub agentrund: PathBuf,
    pub vmm: PathBuf,
    pub kernel: PathBuf,
    pub tools: PathBuf,
    pub root_manifest: PathBuf,
    pub boot_args: Option<String>,
    pub dir: PathBuf,
    pub logs: PathBuf,
    pub daemon_log: String,
    pub pool: u32,
    pub mem_mib: u32,
}

fn path_var(name: &str) -> Result<PathBuf, String> {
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

fn read_kit() -> Result<Kit, String> {
    let agentrund = match std::env::var_os("AGENTRUN_ACCEPTANCE_AGENTRUND") {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .and_then(Path::parent)
            .map(|dir| dir.join("agentrund"))
            .ok_or("no directory holds the test binary")?,
    };
    if !agentrund.exists() {
        return Err(format!(
            "no daemon binary at {} (AGENTRUN_ACCEPTANCE_AGENTRUND)",
            agentrund.display()
        ));
    }
    // Not under /tmp or /var/tmp: an egress worker's unit has private temporary directories.
    let dir = std::env::var_os("AGENTRUN_ACCEPTANCE_DIR").map_or_else(
        || PathBuf::from("/var/lib/agentrun-acceptance"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let logs = std::env::var_os("AGENTRUN_ACCEPTANCE_LOGS")
        .map_or_else(|| dir.join("acceptance-logs"), PathBuf::from);
    std::fs::create_dir_all(&logs).map_err(|e| format!("{}: {e}", logs.display()))?;
    let number = |name: &str, default: u32| {
        std::env::var(name)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(default)
    };
    Ok(Kit {
        agentrund,
        vmm: path_var("AGENTRUN_ACCEPTANCE_VMM")?,
        kernel: path_var("AGENTRUN_ACCEPTANCE_KERNEL")?,
        tools: path_var("AGENTRUN_ACCEPTANCE_TOOLS_DRIVE")?,
        root_manifest: path_var("AGENTRUN_ACCEPTANCE_ROOT_MANIFEST")?,
        boot_args: std::env::var("AGENTRUN_ACCEPTANCE_BOOT_ARGS").ok(),
        dir,
        logs,
        daemon_log: std::env::var("AGENTRUN_ACCEPTANCE_DAEMON_LOG")
            .unwrap_or_else(|_| "info".to_owned()),
        pool: number("AGENTRUN_ACCEPTANCE_POOL", 0),
        mem_mib: number("AGENTRUN_ACCEPTANCE_MEM_MIB", 512),
    })
}

/// The run's kit; read once.
pub fn kit() -> Result<&'static Kit, String> {
    static KIT: OnceLock<Result<Kit, String>> = OnceLock::new();
    KIT.get_or_init(read_kit).as_ref().map_err(Clone::clone)
}

/// The node file's sections a real backend adds: the backend, its binary, kernel and tools drive,
/// small stocks, native networking (each node its own transit pool and mark range, by its name),
/// and the template every scenario boots.
pub fn node_file_sections(template: &str, root: &Path, node: &str) -> Result<String, String> {
    // A node's mark range and transit pool follow its name: a host keeps a node's mark claim
    // across its restarts, so another node must never be given the same range.
    let index = node.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    }) % 200;
    let kit = kit()?;
    let backend = backend();
    let section = match backend {
        Backend::CloudHypervisor => "cloud_hv",
        _ => "firecracker",
    };
    let boot_args = kit
        .boot_args
        .as_ref()
        .map_or_else(String::new, |line| format!("boot_args = {line:?}\n"));
    // Lines a run adds to the backend's table, such as a feature turned off.
    let boot_args = match std::env::var("AGENTRUN_ACCEPTANCE_VMM_EXTRA") {
        Ok(extra) if !extra.is_empty() => format!("{boot_args}{}\n", extra.replace(';', "\n")),
        _ => boot_args,
    };
    let pool = kit.pool;
    Ok(format!(
        r#"
[vmm]
backend = "{backend}"
tools_drive = "{tools}"

[vmm.{section}]
binary = "{binary}"
kernel = "{kernel}"
{boot_args}
[machine]
default_vcpus = 1
default_mem_mib = {mem}

[pool.process]
low_watermark = {pool}
high_watermark = {pool}
ready_leaves = 8

[pool.ublk]
high_watermark = 32

[pool.ublk.disk]
low_watermark = 0
started_high_watermark = 8

[pool.ublk.memory]
low_watermark = 0

[pool.slot]
low_watermark = 0
high_watermark = 16

[admission]
max_network_slots = 64

[network.native]
enabled = true
guest_profile = "ipv4-only"
ipv4_cidr = "10.{octet}.0.0/24"
net_uid = {net_uid}
control_uid = 0
marks = "0x{first:x}-0x{last:x}"
claim_directory = "/run/agentrun-host"
policy_directory = "{root}/egress-policies"
{snapshot}
[template.artifacts.{template}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}
"#,
        backend = backend.node_file_name(),
        tools = kit.tools.display(),
        binary = kit.vmm.display(),
        kernel = kit.kernel.display(),
        mem = kit.mem_mib,
        manifest = kit.root_manifest.display(),
        net_uid = net_uid(node)?,
        octet = 40 + index,
        first = 0x10000 + index * 0x1000,
        last = 0x10fff + index * 0x1000,
        root = root.display(),
        snapshot = match (backend, std::env::var("AGENTRUN_ACCEPTANCE_SNAPSHOT_MODE")) {
            (_, Ok(mode)) => format!("\n[snapshot]\nmode = {mode:?}\n"),
            (Backend::CloudHypervisor, _) => "\n[snapshot]\nmode = \"full\"\n".to_owned(),
            _ => String::new(),
        },
    ))
}

/// The network process's account of node `node`: `agentrun-net-<node>` where the host has one
/// (each node of a host claims an account of its own), else `agentrun-net` as the host's setup
/// made it.
pub fn net_uid(node: &str) -> Result<u32, String> {
    let passwd = std::fs::read_to_string("/etc/passwd").map_err(|e| e.to_string())?;
    let uid_of = |name: &str| {
        passwd.lines().find_map(|line| {
            let mut fields = line.split(':');
            (fields.next() == Some(name))
                .then(|| fields.nth(1).and_then(|uid| uid.parse().ok()))
                .flatten()
        })
    };
    uid_of(&format!("agentrun-net-{node}"))
        .or_else(|| uid_of("agentrun-net"))
        .ok_or_else(|| {
            "the host has no account agentrun-net: run agentrund --setup-host".to_owned()
        })
}

/// One process of a node: the daemon's binary in one of its modes, its output in a log of its
/// own.
#[derive(Debug)]
pub struct Proc {
    child: Child,
    what: String,
    log: PathBuf,
}

impl Proc {
    /// Starts `agentrund` with `args`, its log appended to `log`, the service manager's socket at
    /// `notify` where one is given.
    pub fn spawn(args: &[&str], log: &Path, notify: Option<&Path>) -> Result<Proc, String> {
        Proc::spawn_as(args, log, notify, None)
    }

    /// The network process, run as its unit runs it: the network account, with
    /// `CAP_NET_BIND_SERVICE` and `CAP_DAC_OVERRIDE` its only capabilities.
    pub fn spawn_net(args: &[&str], log: &Path, uid: u32) -> Result<Proc, String> {
        Proc::spawn_as(args, log, None, Some(uid))
    }

    fn spawn_as(
        args: &[&str],
        log: &Path,
        notify: Option<&Path>,
        net_account: Option<u32>,
    ) -> Result<Proc, String> {
        let kit = kit()?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let err = file.try_clone().map_err(|e| e.to_string())?;
        let mut command = if let Some(uid) = net_account {
            let uid = uid.to_string();
            let mut command = Command::new("setpriv");
            command.args([
                &format!("--reuid={uid}"),
                &format!("--regid={uid}"),
                "--clear-groups",
                "--inh-caps=-all,+net_bind_service,+dac_override",
                "--ambient-caps=-all,+net_bind_service,+dac_override",
                "--bounding-set=-all,+net_bind_service,+dac_override",
                "--",
            ]);
            command.arg(&kit.agentrund);
            command
        } else {
            Command::new(&kit.agentrund)
        };
        command
            .args(args)
            .env("RUST_LOG", &kit.daemon_log)
            .env_remove("NOTIFY_SOCKET")
            .env_remove("LISTEN_FDS")
            .env_remove("LISTEN_PID")
            .stdin(Stdio::null())
            .stdout(file)
            .stderr(err);
        if let Some(socket) = notify {
            command.env("NOTIFY_SOCKET", socket);
        }
        let child = command
            .spawn()
            .map_err(|e| format!("start {}: {e}", kit.agentrund.display()))?;
        Ok(Proc {
            child,
            what: args.join(" "),
            log: log.to_path_buf(),
        })
    }

    /// Its process ID.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Whether it still runs; else how it ended.
    pub fn ended(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(format!(
                "`agentrund {}` ended ({status}); its log ends:\n{}",
                self.what,
                tail(&self.log, 40)
            )),
            _ => None,
        }
    }

    /// A `SIGKILL`.
    pub fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// A `SIGTERM`, then a `SIGKILL` past `bound`.
    pub fn stop(mut self, bound: Duration) {
        if let Some(pid) = rustix::process::Pid::from_raw(self.pid() as i32) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
        let deadline = Instant::now() + bound;
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.kill();
    }

    /// Its log's last lines.
    pub fn log_tail(&self, lines: usize) -> String {
        tail(&self.log, lines)
    }
}

/// The last `lines` lines of the file at `path`.
pub fn tail(path: &Path, lines: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The service manager's socket a control process tells its state on.
#[derive(Debug)]
pub struct Notify {
    socket: UnixDatagram,
    pub path: PathBuf,
}

impl Notify {
    /// A socket at `path`.
    pub fn bind(path: &Path) -> Result<Notify, String> {
        let _ = std::fs::remove_file(path);
        let socket = UnixDatagram::bind(path).map_err(|e| format!("{}: {e}", path.display()))?;
        socket
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| e.to_string())?;
        Ok(Notify {
            socket,
            path: path.to_path_buf(),
        })
    }

    /// Waits until a notice holds `wanted`, `process` ends, or `bound` passes.
    pub fn wait(&self, wanted: &str, process: &mut Proc, bound: Duration) -> Result<(), String> {
        let deadline = Instant::now() + bound;
        let mut buffer = vec![0u8; 4096];
        let mut last = String::new();
        loop {
            if let Ok(read) = self.socket.recv(&mut buffer) {
                let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
                if text.lines().any(|line| line.contains(wanted)) {
                    return Ok(());
                }
                last = text;
            }
            if let Some(ended) = process.ended() {
                return Err(ended);
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "no `{wanted}` within {} s (last notice {last:?}); the log ends:\n{}",
                    bound.as_secs(),
                    process.log_tail(30)
                ));
            }
        }
    }
}

/// The function of a kill point, as its symbol names it.
pub fn kill_point_symbol(name: &str) -> String {
    format!("agentrun_node::kp::kp_{}", name.to_ascii_lowercase())
}

/// The kill point at a driver call's edge, where the simulated backend breaks at the call.
pub fn kill_point_of(call: &str, entry: bool) -> Option<&'static str> {
    Some(match (call, entry) {
        ("create", true) => "CR2",
        ("create", false) => "CR3",
        ("checkpoint", true) => "P2",
        ("checkpoint", false) => "P3",
        // A held capture (a running handoff's) passes the pause's return point too.
        ("checkpoint_held", false) => "P3",
        ("snapshot", true) => "S1",
        ("snapshot", false) => "S2",
        ("kill", true) => "K1",
        ("restore", true) => "RS2",
        _ => return None,
    })
}

#[derive(Debug, Default)]
struct Held {
    armed: bool,
    held: bool,
    ended: bool,
}

/// A kill point armed in a running control process: a debugger attached to it, a breakpoint on
/// the kill point's function; when a thread reaches it the debugger kills the process there, as a
/// `SIGKILL` at that boundary would.
#[derive(Debug)]
pub struct KillPoint {
    name: &'static str,
    state: Arc<(Mutex<Held>, Condvar)>,
    gdb: Mutex<Option<Child>>,
}

impl KillPoint {
    /// Arms kill point `name` in process `pid`; answers once the breakpoint is set and the
    /// process runs again.
    pub fn arm(pid: u32, name: &'static str, log: &Path) -> Result<KillPoint, String> {
        let symbol = kill_point_symbol(name);
        let mut child = Command::new("gdb")
            .args(["-nx", "-batch", "-p", &pid.to_string()])
            .args(["-ex", "set pagination off"])
            .args(["-ex", "set confirm off"])
            .args(["-ex", "handle all nostop noprint pass"])
            .args(["-ex", &format!("break {symbol}")])
            .args(["-ex", "continue"])
            .args(["-ex", "kill"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("start gdb: {e}"))?;
        let state: Arc<(Mutex<Held>, Condvar)> = Arc::default();
        let log = log.to_path_buf();
        for stream in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let state = Arc::clone(&state);
            let log = log.clone();
            std::thread::spawn(move || {
                let mut out = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log)
                    .ok();
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if let Some(out) = out.as_mut() {
                        use std::io::Write as _;
                        let _ = writeln!(out, "gdb: {line}");
                    }
                    let (held, changed) = &*state;
                    let mut held = held.lock();
                    // gdb prints the breakpoint's address once it is set, then continues the
                    // process (a batch run does not say `Continuing.`).
                    if line.starts_with("Breakpoint 1 at") || line.starts_with("Continuing.") {
                        held.armed = true;
                    }
                    if line.contains("Breakpoint 1,") || line.contains("hit Breakpoint 1") {
                        held.held = true;
                    }
                    changed.notify_all();
                }
                let (held, changed) = &*state;
                held.lock().ended = true;
                changed.notify_all();
            });
        }
        let point = KillPoint {
            name,
            state,
            gdb: Mutex::new(Some(child)),
        };
        let armed = {
            let (held, changed) = &*point.state;
            let deadline = Instant::now() + Duration::from_secs(120);
            let mut guard = held.lock();
            while !guard.armed && !guard.ended {
                if changed.wait_until(&mut guard, deadline).timed_out() {
                    break;
                }
            }
            guard.armed
        };
        if armed {
            // The `continue` follows the set at once.
            std::thread::sleep(Duration::from_millis(300));
            Ok(point)
        } else {
            Err(format!(
                "the debugger did not arm {name} ({symbol}) in process {pid}"
            ))
        }
    }

    /// Waits until a thread reached the kill point and the process died there.
    pub fn wait_held(&self, timeout: Duration) -> bool {
        let (held, changed) = &*self.state;
        let deadline = Instant::now() + timeout;
        let mut guard = held.lock();
        while !guard.held {
            if changed.wait_until(&mut guard, deadline).timed_out() {
                return false;
            }
        }
        // The debugger's next command kills the process.
        while !guard.ended {
            if changed.wait_until(&mut guard, deadline).timed_out() {
                break;
            }
        }
        true
    }

    /// The kill point's name.
    pub fn name(&self) -> &'static str {
        self.name
    }
}

impl Drop for KillPoint {
    fn drop(&mut self) {
        if let Some(mut gdb) = self.gdb.lock().take() {
            let _ = gdb.kill();
            let _ = gdb.wait();
        }
    }
}

/// A real node's host: its cgroup tree, whose leaves hold its VMMs, and its control process.
#[derive(Debug)]
pub struct RealHost {
    /// The node's group under the cgroup mount.
    pub cgroup: PathBuf,
    /// The running control process's ID (0 while none runs).
    pub control: AtomicU32,
    /// Where the debugger's output goes.
    pub log: PathBuf,
}

fn procs(dir: &Path) -> Vec<i32> {
    std::fs::read_to_string(dir.join("cgroup.procs"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn signal(pids: &[i32], signal: rustix::process::Signal) {
    for pid in pids {
        if let Some(pid) = rustix::process::Pid::from_raw(*pid) {
            let _ = rustix::process::kill_process(pid, signal);
        }
    }
}

impl RealHost {
    /// The host of a node of `node_id` over `system_dir`.
    pub fn new(node_id: &str, system_dir: &Path, log: &Path) -> RealHost {
        RealHost {
            cgroup: Path::new("/sys/fs/cgroup").join(
                agentrun_vmm_driver::jail::cgroup::node_group_name(node_id, system_dir),
            ),
            control: AtomicU32::new(0),
            log: log.to_path_buf(),
        }
    }

    fn leaves(&self) -> Vec<(String, PathBuf)> {
        let Ok(entries) = std::fs::read_dir(self.cgroup.join("vms")) else {
            return Vec::new();
        };
        let mut leaves: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
            .collect();
        leaves.sort();
        leaves
    }

    /// The VMMs that run: the leaves that hold a process.
    pub fn live(&self) -> Vec<BackendId> {
        self.leaves()
            .into_iter()
            .filter(|(_, path)| !procs(path).is_empty())
            .filter_map(|(name, _)| BackendId::parse(&name).ok())
            .collect()
    }

    fn leaf_procs(&self, vmm: BackendId) -> Vec<i32> {
        procs(&self.cgroup.join("vms").join(vmm.to_string()))
    }

    /// `SIGSTOP`s the VMM.
    pub fn stop_vmm(&self, vmm: BackendId) -> bool {
        let pids = self.leaf_procs(vmm);
        signal(&pids, rustix::process::Signal::STOP);
        !pids.is_empty()
    }

    /// `SIGCONT`s the VMM.
    pub fn continue_vmm(&self, vmm: BackendId) -> bool {
        let pids = self.leaf_procs(vmm);
        signal(&pids, rustix::process::Signal::CONT);
        !pids.is_empty()
    }

    /// `SIGKILL`s the VMM.
    pub fn crash(&self, vmm: BackendId) -> bool {
        let pids = self.leaf_procs(vmm);
        signal(&pids, rustix::process::Signal::KILL);
        !pids.is_empty()
    }

    /// `SIGKILL`s every VMM and waits at most `bound` for their leaves to empty.
    pub fn end_vmms(&self, bound: Duration) {
        for vmm in self.live() {
            self.crash(vmm);
        }
        let deadline = Instant::now() + bound;
        while Instant::now() < deadline && !self.live().is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Arms kill point `name` in the running control process.
    pub fn kill_point(&self, name: &'static str) -> Result<KillPoint, String> {
        match self.control.load(Ordering::SeqCst) {
            0 => Err("no control process runs".to_owned()),
            pid => KillPoint::arm(pid, name, &self.log),
        }
    }

    /// Kills every process of the node's tree and removes the tree.
    pub fn remove(&self) {
        if !self.cgroup.exists() {
            return;
        }
        let _ = std::fs::write(self.cgroup.join("cgroup.kill"), "1");
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && !self.live().is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
        remove_tree(&self.cgroup);
    }
}

/// Removes a cgroup directory and every group under it, deepest first.
fn remove_tree(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                remove_tree(&entry.path());
            }
        }
    }
    for _ in 0..50 {
        if std::fs::remove_dir(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stops the egress worker units of the node whose directory is `root`: transient units that
/// outlive the node's processes, as on a host, and that nothing else stops once the node is gone.
pub fn stop_worker_units(root: &Path) {
    let Ok(listed) = Command::new("systemctl")
        .args([
            "list-units",
            "agentrun-egress-*",
            "--all",
            "--plain",
            "--no-legend",
        ])
        .output()
    else {
        return;
    };
    let root = root.display().to_string();
    for unit in String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        let shown = Command::new("systemctl")
            .args(["show", "--property=ExecStart", unit])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
            .unwrap_or_default();
        if shown.contains(&root) {
            let _ = Command::new("systemctl").args(["stop", unit]).status();
        }
    }
}
