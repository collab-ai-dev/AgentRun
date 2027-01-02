//! A node of the harness: the daemon's control process over the simulated backend and its
//! network process, both in this process, on localhost ports of their own, with the guests'
//! workload behind every VM's agent port. A crash halts the control process where it stands
//! and leaves its VMs running in the simulated host, which outlives it as a host outlives a
//! `SIGKILL`ed control process; a restart starts a new control process over the same files and
//! host, which takes inventory and adopts them.
//!
//! Over a real backend ([`crate::real`]) the node's processes are the daemon's binary run as
//! child processes, its guests real guests, and a crash a `SIGKILL`.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_daemon::control::{self, ControlProcess};
use agentrun_daemon::start::RunMode;
use agentrun_daemon::systemd::Manager;
use agentrun_node::subsystems::TemplateRecord;
use agentrun_node_config::NodeConfiguration;
use agentrun_vmm_simulated::{SimBackend, SimHost};
use tokio_util::sync::CancellationToken;

use crate::guest::HostWorkload;
use crate::real::{KillPoint, Notify, Proc, RealHost, SIM_ONLY, VmmHold};
use crate::runner::Outcome;

/// The tenant every scenario's sandboxes belong to.
pub const TENANT: &str = "t0a1b2c3";
/// Another tenant.
pub const OTHER_TENANT: &str = "t9z8y7x6";
/// The template every scenario boots: a node-local template, by its local name.
pub const TEMPLATE: &str = "base";
/// The tenant's bearer.
pub const TENANT_TOKEN: &str = "acme-tenant-token-0123456789";
/// The other tenant's bearer.
pub const OTHER_TOKEN: &str = "globex-tenant-token-0123456789";
/// The operator's bearer.
pub const ADMIN_TOKEN: &str = "operator-admin-token-0123456789";
/// The cell's bearer on the node control API.
pub const CONTROL_TOKEN: &str = "cell-control-token-0123456789";
/// A node's directory of the files its network process reads again: the node file, the ticket key
/// and the forwarding key, apart from the node's secrets, which its ruleset keeps from it.
const OWN_FILES: &str = "etc";
/// The forwarded metadata key: 32 bytes as unpadded base64url.
pub const FORWARDING_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

/// The runtime every guest's agent serves on: guests outlive the control processes.
pub fn guest_runtime() -> tokio::runtime::Handle {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("acceptance-guests")
                .enable_all()
                .build()
                .unwrap_or_else(|error| panic!("the guests' runtime: {error}"))
        })
        .handle()
        .clone()
}

/// Every directory a node or a cell of this run made: removed when the run ends, even where a
/// scenario that never answered still holds its node.
static MADE: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(Vec::new());

/// A short directory under `/tmp` (the sockets under it fit `sun_path`), removed at the run's
/// end; over a real backend under the kit's directory, a disk.
pub fn short_dir(prefix: &str) -> Result<tempfile::TempDir, String> {
    let base = if crate::real::is_real() {
        crate::real::kit()?.dir.clone()
    } else {
        PathBuf::from("/tmp")
    };
    dir_under(&base, prefix)
}

/// A new directory under `base`, removed at the run's end even when the scenario that made it
/// never answers.
pub fn dir_under(base: &std::path::Path, prefix: &str) -> Result<tempfile::TempDir, String> {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .disable_cleanup(std::env::var_os("AGENTRUN_ACCEPTANCE_KEEP").is_some())
        .tempdir_in(base)
        .map_err(|e| format!("a directory under {}: {e}", base.display()))?;
    MADE.lock().push(dir.path().to_path_buf());
    Ok(dir)
}

/// A real node that runs: its name, its cgroup and its directory.
type LiveNode = (String, PathBuf, PathBuf);

/// Every real node not dropped yet: a scenario that never answered still holds its nodes.
static LIVE: parking_lot::Mutex<Vec<LiveNode>> = parking_lot::Mutex::new(Vec::new());

/// Stops the real nodes named `names` that a scenario that never answered still holds: their
/// processes, VMMs, egress workers and network names, as the run's end would, so the slot's next
/// scenario can take the names. Answers how many it stopped, or names those that still run.
pub fn stop_slot_nodes(names: &[String]) -> Result<usize, String> {
    let stopped: Vec<LiveNode> = {
        let mut live = LIVE.lock();
        let (stopped, kept) = live
            .drain(..)
            .partition(|(name, _, _)| names.contains(name));
        *live = kept;
        stopped
    };
    let mut left = Vec::new();
    for (name, cgroup, root) in &stopped {
        // The node's own processes first, so none starts a VMM again.
        crate::real::kill_children_of(root);
        crate::real::remove_group(cgroup);
        crate::real::stop_worker_units(root);
        crate::real::remove_network_names(name);
        if cgroup.exists() || crate::real::children_of(root) > 0 {
            left.push(name.as_str());
        }
    }
    if left.is_empty() {
        Ok(stopped.len())
    } else {
        Err(format!(
            "the nodes {left:?} of a scenario that never answered do not stop"
        ))
    }
}

/// Removes what the run left: over a real backend the processes, VMMs, egress workers and
/// network names of the nodes a scenario that never answered still holds, which would hold their
/// slot's names past the run; then every directory of the run that is still there.
pub fn remove_leftovers() {
    if crate::real::is_real() {
        crate::real::kill_children();
        for (name, cgroup, root) in LIVE.lock().drain(..) {
            crate::real::remove_group(&cgroup);
            crate::real::stop_worker_units(&root);
            crate::real::remove_network_names(&name);
        }
        crate::isolation::remove_witness();
        crate::fixtures::remove_leftovers();
    }
    if std::env::var_os("AGENTRUN_ACCEPTANCE_KEEP").is_some() {
        return;
    }
    for dir in MADE.lock().drain(..) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The ports [`free_port`] hands out: below every platform's ephemeral range (Linux's starts at
/// 32,768, macOS's at 49,152), so no outgoing connection's source port takes one between its
/// pick and the bind of the process it is written for.
const PICKED_PORTS: std::ops::Range<u16> = 20_000..32_000;

/// The next port [`free_port`] tries, an offset into [`PICKED_PORTS`]; it only advances, so
/// two scenarios on two threads are never handed one port.
static NEXT_PORT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// A free localhost port: one no other pick of this process was handed, and that binds now.
pub fn free_port() -> Result<u16, String> {
    use std::sync::atomic::Ordering;
    let span = u32::from(PICKED_PORTS.end - PICKED_PORTS.start);
    // Each harness process starts at a place of its own, so two harnesses on one host rarely
    // walk the same ports.
    let start = (std::process::id().wrapping_mul(7_919)) % span;
    let _ = NEXT_PORT.compare_exchange(u32::MAX, start, Ordering::Relaxed, Ordering::Relaxed);
    for _ in 0..span {
        let offset = NEXT_PORT.fetch_add(1, Ordering::Relaxed) % span;
        let port = PICKED_PORTS.start + u16::try_from(offset).map_err(|e| e.to_string())?;
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return Ok(port);
        }
    }
    Err(format!("no free localhost port in {PICKED_PORTS:?}"))
}

/// Writes a secret file (mode 0600).
pub fn secret(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("restrict {}: {e}", path.display()))
}

/// A runtime that, dropped, waits for nothing: a thread held at a breakpoint never returns, as
/// a killed process's never does.
pub struct Runtime(Option<tokio::runtime::Runtime>);

impl Runtime {
    /// A runtime of `threads` workers named `name`.
    pub fn new(name: &str, threads: usize) -> Result<Runtime, String> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(threads)
            .thread_name(name)
            .enable_all()
            .build()
            .map(|runtime| Runtime(Some(runtime)))
            .map_err(|e| format!("the runtime {name}: {e}"))
    }
}

impl std::ops::Deref for Runtime {
    type Target = tokio::runtime::Runtime;

    fn deref(&self) -> &tokio::runtime::Runtime {
        self.0.as_ref().expect("a runtime is held until its drop")
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// Polls `check` every 20 ms until it holds or `bound` passes.
pub fn until(what: &str, bound: Duration, mut check: impl FnMut() -> bool) -> Outcome {
    let deadline = Instant::now() + bound;
    while !check() {
        if Instant::now() > deadline {
            return Err(format!("{what}: not within {} ms", bound.as_millis()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// How a node is set up.
#[derive(Clone, Debug)]
pub struct NodeSetup {
    /// Its node ID.
    pub name: String,
    /// The cell it registers with, where it is managed: the API server's address.
    pub cell: Option<String>,
    /// Lines merged over the node file: a table of them sets keys of the harness's table of the
    /// same name, and adds the table where the harness writes none.
    pub extra: String,
    /// The CA that its control process trusts for what it fetches, instead of the host's.
    pub trusts: Option<PathBuf>,
    /// Whether it is given a durable origin.
    pub origin: bool,
    /// Its remote process finds no device driver on the host.
    pub no_devices: bool,
}

/// What a managed node holds of its cell.
#[derive(Clone, Debug)]
pub struct Managed {
    /// Its incarnation, as the cell admits it.
    pub instance: String,
    /// The fact listener's port.
    pub fact_port: u16,
    /// The cell's ticket key.
    pub ticket_key: PathBuf,
    /// The node's bearer to the cell.
    pub identity_token: String,
    /// The cell's bearer to the node.
    pub control_token: String,
    /// The cell's durable origin: a directory every node of the cell shares.
    pub origin: PathBuf,
    /// The control and fact addresses the node states to the cell, where links stand in front
    /// of its listeners.
    pub advertise: Option<(SocketAddr, SocketAddr)>,
}

impl NodeSetup {
    /// A standalone node: `name` (`node-a` to `node-c`) of the scenario's slot.
    pub fn standalone(name: &str) -> NodeSetup {
        NodeSetup {
            name: crate::slot::node_name(name),
            cell: None,
            extra: String::new(),
            trusts: None,
            origin: true,
            no_devices: false,
        }
    }

    /// A standalone node without a durable origin whose boots stand on the devices that serve the
    /// chain of a template it holds: with an origin they never do.
    pub fn serving_held(name: &str) -> NodeSetup {
        NodeSetup {
            extra: "\n[remote_block]\nserve_held_images = true\n".to_owned(),
            origin: false,
            ..NodeSetup::standalone(name)
        }
    }
}

/// A node's host: the simulated host its VMMs run in, or the real host's VMMs of the node.
#[derive(Debug)]
pub enum Host {
    Sim(SimHost),
    Real(RealHost),
}

/// Where an operation is stopped: the simulated host's breakpoint at a driver call, a kill point
/// armed in a real control process, or a real restart's adoption held by its VMMs stopped.
#[derive(Debug)]
pub enum Breakpoint {
    Sim(agentrun_vmm_simulated::Breakpoint),
    Real(KillPoint),
    /// A restart's adoption held: the node's VMMs stopped until the release.
    Stopped(VmmHold),
    /// A kill point that could not be armed, and why.
    Missing(&'static str, String),
}

impl Breakpoint {
    /// The driver call or kill point it stops at.
    pub fn call(&self) -> &'static str {
        match self {
            Breakpoint::Sim(breakpoint) => breakpoint.call(),
            Breakpoint::Real(point) => point.name(),
            Breakpoint::Stopped(_) => "adopt",
            Breakpoint::Missing(call, _) => call,
        }
    }

    /// Waits until an operation stands there (over a real backend: died there; for a held
    /// adoption: the restarted control process listens, in its inventory).
    pub fn wait_held(&self, timeout: Duration) -> bool {
        match self {
            Breakpoint::Sim(breakpoint) => breakpoint.wait_held(timeout),
            Breakpoint::Real(point) => point.wait_held(timeout),
            Breakpoint::Stopped(hold) => hold.wait_held(timeout),
            Breakpoint::Missing(call, why) => {
                eprintln!("the kill point at {call} is not armed: {why}");
                false
            }
        }
    }

    /// Takes a real kill point out unreached, answering whether its process runs on clean.
    pub fn disarm(&self) -> Result<(), String> {
        match self {
            Breakpoint::Real(point) => point.disarm(),
            Breakpoint::Missing(call, why) => {
                Err(format!("the kill point at {call} is not armed: {why}"))
            }
            Breakpoint::Sim(_) | Breakpoint::Stopped(_) => Ok(()),
        }
    }

    /// Lets a held operation go on.
    pub fn release(&self) {
        match self {
            Breakpoint::Sim(breakpoint) => breakpoint.release(),
            Breakpoint::Stopped(hold) => hold.release(),
            Breakpoint::Real(_) | Breakpoint::Missing(..) => {}
        }
    }
}

impl Host {
    /// The simulated host, which a scenario that injects its faults needs.
    pub fn sim(&self) -> Result<&SimHost, String> {
        match self {
            Host::Sim(host) => Ok(host),
            Host::Real(_) => Err(format!(
                "{SIM_ONLY}the scenario injects a fault of the simulated host"
            )),
        }
    }

    /// The VMMs that run.
    pub fn live(&self) -> Vec<agentrun_identity::BackendId> {
        match self {
            Host::Sim(host) => host.live(),
            Host::Real(host) => host.live(),
        }
    }

    /// Stops operations at `call`'s `edge`; over a real backend, at the kill point there: armed
    /// in the running control process, or, for a point a control process reaches while it starts
    /// (the adoption), in the next one this host starts.
    pub fn break_at(
        &self,
        call: &'static str,
        edge: agentrun_vmm_simulated::Edge,
        vm: Option<agentrun_identity::BackendId>,
    ) -> Breakpoint {
        match self {
            Host::Sim(host) => Breakpoint::Sim(host.break_at(call, edge, vm)),
            Host::Real(host) => {
                let entry = edge == agentrun_vmm_simulated::Edge::Entry;
                match crate::real::kill_point_of(call, entry) {
                    Some(name) if crate::real::kill_points_unarmable().is_some() => {
                        Breakpoint::Missing(
                            name,
                            crate::real::kill_points_unarmable().unwrap_or_default(),
                        )
                    }
                    Some(name) if crate::real::reached_at_start(name) => {
                        Breakpoint::Real(host.kill_point_at_start(name))
                    }
                    Some(name) => self.kill_point(name),
                    None => Breakpoint::Missing(call, format!("no kill point at {call}")),
                }
            }
        }
    }

    /// Stops operations at `call`'s `edge` to let them go on later: the simulated host's
    /// breakpoint. Over a real backend a hold is a signal, never a debugger's: the next restart's
    /// adoption (`adopt` at its entry) is held by the node's VMMs stopped; any other hold is
    /// refused there.
    pub fn hold_at(
        &self,
        call: &'static str,
        edge: agentrun_vmm_simulated::Edge,
        vm: Option<agentrun_identity::BackendId>,
    ) -> Result<Breakpoint, String> {
        match self {
            Host::Sim(host) => Ok(Breakpoint::Sim(host.break_at(call, edge, vm))),
            Host::Real(host) if call == "adopt" && edge == agentrun_vmm_simulated::Edge::Entry => {
                Ok(Breakpoint::Stopped(host.hold_vmms()))
            }
            Host::Real(_) => Err(format!(
                "{SIM_ONLY}the scenario holds an operation at {call} and lets it go on; a real backend holds only a restart's adoption, by its VMMs stopped"
            )),
        }
    }

    /// Kill point `name` armed in the running control process (over a real backend only).
    pub fn kill_point(&self, name: &'static str) -> Breakpoint {
        match self {
            Host::Sim(_) => {
                Breakpoint::Missing(name, "the simulated host breaks at driver calls".to_owned())
            }
            Host::Real(host) => match host.kill_point(name) {
                Ok(point) => Breakpoint::Real(point),
                Err(why) => Breakpoint::Missing(name, why),
            },
        }
    }

    /// Stops a VMM (`SIGSTOP`).
    pub fn stop_vmm(&self, vmm: agentrun_identity::BackendId) -> bool {
        match self {
            Host::Sim(host) => host.stop_vmm(vmm),
            Host::Real(host) => host.stop_vmm(vmm),
        }
    }

    /// Continues a stopped VMM.
    pub fn continue_vmm(&self, vmm: agentrun_identity::BackendId) -> bool {
        match self {
            Host::Sim(host) => host.continue_vmm(vmm),
            Host::Real(host) => host.continue_vmm(vmm),
        }
    }

    /// Kills a VMM as a crash would.
    pub fn crash(&self, vmm: agentrun_identity::BackendId) -> bool {
        match self {
            Host::Sim(host) => host.crash(vmm),
            Host::Real(host) => host.crash(vmm),
        }
    }
}

/// A node's control process: in this process over the simulated backend, else the daemon's.
enum Control {
    Sim(InProcess),
    Real(Proc),
}

/// A control process within this one, on a runtime of its own. The runtime ends with it: every
/// connection it held closes then, as the kernel closes a dead process's. A connection left open
/// would stay up and say nothing, and a scheduler holds on to the silent channel of a node.
struct InProcess {
    process: Box<ControlProcess<SimBackend>>,
    runtime: Runtime,
}

impl InProcess {
    fn start(name: &str, configuration: NodeConfiguration) -> Result<InProcess, String> {
        let runtime = Runtime::new(&format!("control-{name}"), 2)?;
        let process = runtime
            .block_on(async move {
                ControlProcess::<SimBackend>::start(configuration, Arc::new(Manager::none())).await
            })
            .map_err(|e| format!("the control process did not start: {e}"))?;
        Ok(InProcess {
            process: Box::new(process),
            runtime,
        })
    }

    /// Stops the process, for at most ten seconds, and closes what connections it has left.
    fn stop(self) {
        let InProcess { process, runtime } = self;
        // On a task: what holds a thread at a breakpoint stays held, and nothing waits for it.
        let stopping = runtime.spawn(process.stop());
        let _ = runtime
            .block_on(async { tokio::time::timeout(Duration::from_secs(10), stopping).await });
    }
}

/// A node's network or remote process: a thread of this process, or the daemon's.
enum Side {
    Thread(CancellationToken, std::thread::JoinHandle<()>),
    Real(Proc),
}

impl Side {
    fn stop(self) {
        match self {
            Side::Thread(stop, thread) => {
                stop.cancel();
                let _ = thread.join();
            }
            Side::Real(process) => process.stop(Duration::from_secs(10)),
        }
    }
}

/// One node.
pub struct Node {
    pub setup: NodeSetup,
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub configuration: NodeConfiguration,
    pub host: Host,
    pub workload: Arc<HostWorkload>,
    pub runtime: Runtime,
    pub api: SocketAddr,
    pub data: SocketAddr,
    /// The remote process's metrics listener: each node has a port of its own.
    pub remote_metrics: SocketAddr,
    control: Option<Control>,
    net: Option<Side>,
    remote: Option<Side>,
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Node")
            .field("name", &self.setup.name)
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

fn node_file(
    setup: &NodeSetup,
    managed: Option<&Managed>,
    root: &Path,
    api: u16,
    data: u16,
    remote_metrics: u16,
) -> Result<String, String> {
    let ticket_key = managed.map_or_else(
        || format!("{}/{OWN_FILES}/ticket.pub", root.display()),
        |managed| managed.ticket_key.display().to_string(),
    );
    let kid = if managed.is_some() { "k1" } else { "dev" };
    let origin = managed.map_or_else(
        || format!("{}/origin", root.display()),
        |managed| managed.origin.display().to_string(),
    );
    let origin = if setup.origin {
        format!(
            "[artifact_storage.origin]\nkind = \"filesystem\"\nid = \"origin-a\"\nroot = \"{origin}\"\n"
        )
    } else {
        String::new()
    };
    // The default port is one that the shell drills on this host give a node of theirs.
    let network_metrics = free_port()?;
    let root_path = root;
    let root = root.display();
    let advertise = managed
        .and_then(|managed| managed.advertise)
        .map_or_else(String::new, |(control, _)| {
            format!("advertise = \"{control}\"\n")
        });
    let managed = match (&setup.cell, managed) {
        (Some(cell), Some(managed)) => {
            let mut text = format!(
                "managed = true\ninstance_uid = \"{}\"\ncontrol_plane_url = \"{cell}\"\nnode_token_file = \"{root}/node.token\"\nheartbeat_interval_secs = 1\nfact_listen = \"127.0.0.1:{}\"\nfact_transport = \"tls\"\n",
                managed.instance, managed.fact_port
            );
            if let Some((_, fact)) = managed.advertise {
                text.push_str(&format!("fact_advertise = \"{fact}\"\n"));
            }
            text
        }
        _ => String::new(),
    };
    let tenants = if setup.cell.is_none() {
        format!(
            "\n[[auth.tenants]]\nname = \"{TENANT}\"\ntoken_file = \"{root}/tenant.token\"\n\n[[auth.tenants]]\nname = \"{OTHER_TENANT}\"\ntoken_file = \"{root}/other.token\"\n"
        )
    } else {
        String::new()
    };
    let seed = if setup.cell.is_none() {
        format!("ticket_seed_file = \"{root}/system/ticket.seed\"\nticket_kid = \"dev\"\n")
    } else {
        String::new()
    };
    let vmm = if crate::real::is_real() {
        crate::real::node_file_sections(TEMPLATE, root_path, &setup.name)?
    } else {
        "[vmm]\nbackend = \"simulated\"\n".to_owned()
    };
    // A real node's processes hold themselves to their rulesets, or do not start.
    let landlock = if crate::real::is_real() {
        "landlock = \"on\"\n"
    } else {
        ""
    };
    let _ = root_path;
    Ok(format!(
        r#"[node]
node_id = "{name}"
system_dir = "{root}/system"
run_dir = "{root}/run"
stop_drain_secs = 1
{landlock}{managed}
[api]
listen = "127.0.0.1:{api}"
{advertise}
{vmm}

[auth]
{seed}ticket_keys = [{{ kid = "{kid}", public_key_file = "{ticket_key}" }}]
admin_token_file = "{root}/admin.token"
control_token_file = "{root}/control.token"
{tenants}
[remote]
metrics_listen = "127.0.0.1:{remote_metrics}"

[network]
metrics_listen = "127.0.0.1:{network_metrics}"

[network.ingress]
listen = "127.0.0.1:{data}"
forwarded_metadata_key_file = "{root}/{OWN_FILES}/forwarding.key"

{origin}"#,
        name = setup.name,
    ))
    .and_then(|base| {
        if crate::real::is_real() {
            Ok(base)
        } else {
            merge_node_file(&base, SIM_COMPONENTS)
        }
    })
    .and_then(|base| merge_node_file(&base, &setup.extra))
}

/// The requests of a simulated node's own processes: the default memory and no CPU, since the
/// default keeps four CPUs from what the node sells and a host of four would sell none.
const SIM_COMPONENTS: &str = "[capacity.components]
control = { memory_mib = 256, cpu_millicores = 0 }
remote = { memory_mib = 4096, cpu_millicores = 0 }
network = { memory_mib = 256, cpu_millicores = 0 }
";

/// The node file `base` with the lines `extra` merged over it: a table of `extra` is merged into
/// `base`'s table of the same name, key by key and recursively; any other value, arrays
/// included, replaces `base`'s, and so does a table that names another `kind` than `base`'s (an
/// S3 origin takes no key of a directory's).
pub fn merge_node_file(base: &str, extra: &str) -> Result<String, String> {
    let mut merged: toml::Table = base
        .parse()
        .map_err(|error| format!("the harness's node file does not parse: {error}"))?;
    let extra: toml::Table = extra
        .parse()
        .map_err(|error| format!("a scenario's node file lines do not parse: {error}"))?;
    merge_table(&mut merged, extra);
    toml::to_string(&merged).map_err(|error| format!("the merged node file: {error}"))
}

/// Node-file lines with which a node over the simulated backend admits the sandboxes a scenario
/// starts on it whatever the host: the most CPU and disk factors, and no CPU kept for the host.
/// The simulated backend's guests take no CPU and their disks are sparse placeholders, so these
/// bound only how many sandboxes the ledger admits; a host of few CPUs (the node keeps one
/// from what it sells) or whose `/tmp`, where the nodes' directories
/// are, is a small tmpfs would otherwise refuse them for capacity the scenario does not test.
/// Over a real backend the node's own factors stand: its guests take what the node sells.
pub fn sim_room() -> String {
    if crate::real::is_real() {
        String::new()
    } else {
        format!(
            "\n[capacity.cpu]\novercommit = {SIM_CPU_FACTOR}\nreserved = 0\n[capacity.disk]\novercommit = 16\n"
        )
    }
}

/// How many vCPUs a node with [`sim_room`] sells for each CPU of the host: the most there may be.
const SIM_CPU_FACTOR: usize = 32;

/// The vCPUs that a node with [`sim_room`] sells on this host. A scenario that fills one node asks
/// it: a host of three or four CPUs sells about a hundred.
pub fn sim_vcpus() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) * SIM_CPU_FACTOR
}

/// The lines with which one node of any backend has the disk of a cell's nine default sandboxes
/// on a small volume: the most the disk factor may be. Guests that write little fill none of it.
pub fn disk_room() -> String {
    if crate::real::is_real() {
        "\n[capacity.disk]\novercommit = 16\n".to_owned()
    } else {
        sim_room()
    }
}

fn merge_table(base: &mut toml::Table, extra: toml::Table) {
    for (key, value) in extra {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(held)), toml::Value::Table(table))
                if table
                    .get("kind")
                    .is_none_or(|kind| held.get("kind") == Some(kind)) =>
            {
                merge_table(held, table);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// A scrape of a node's metrics.
#[derive(Clone, Debug, Default)]
pub struct Metrics(pub String);

impl Metrics {
    /// The value of `series`: a name, or a name with its labels, as the exposition writes them.
    pub fn value(&self, series: &str) -> Option<f64> {
        self.0.lines().find_map(|line| {
            let rest = line.strip_prefix(series)?;
            let value = rest.strip_prefix([' ', '\t'])?;
            value.split_whitespace().next()?.parse().ok()
        })
    }

    /// The sum of every series of family `name`, whatever its labels.
    pub fn sum(&self, name: &str) -> f64 {
        self.0
            .lines()
            .filter(|line| {
                line.strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with(['{', ' ', '\t']))
            })
            .filter_map(|line| line.rsplit_once(' ')?.1.parse::<f64>().ok())
            .sum()
    }

    /// The mean, in milliseconds, of the phase `name` over what ended between `before` and this
    /// scrape; none where none did.
    pub fn phase_since(&self, before: &Metrics, name: &str) -> Option<f64> {
        let grown = |part: &str| {
            let series = format!("agentrun_phase_duration_seconds_{part}{{phase=\"{name}\"}}");
            Some(self.value(&series)? - before.value(&series).unwrap_or(0.0))
        };
        let count = grown("count").filter(|count| *count >= 1.0)?;
        Some(grown("sum")? * 1_000.0 / count)
    }

    /// The phases that ended between `before` and this scrape, each with its mean in
    /// milliseconds, in the order of the families.
    pub fn phases_since(&self, before: &Metrics) -> String {
        const SUM: &str = "agentrun_phase_duration_seconds_sum";
        let grown = |series: &str| Some(self.value(series)? - before.value(series).unwrap_or(0.0));
        let mut said = Vec::new();
        for line in self.0.lines() {
            let Some((labels, _)) = line.strip_prefix(SUM).and_then(|l| l.rsplit_once(' ')) else {
                continue;
            };
            let count = grown(&format!("agentrun_phase_duration_seconds_count{labels}"));
            let (Some(spent), Some(count)) = (grown(&format!("{SUM}{labels}")), count) else {
                continue;
            };
            if count >= 1.0 {
                let name = labels.split('"').nth(1).unwrap_or(labels);
                said.push(format!("{name} {:.1}", spent * 1_000.0 / count));
            }
        }
        said.join(", ")
    }
}

/// The template disk's size.
const TEMPLATE_DISK_MIB: u64 = 1_024;

/// The record of the template every scenario boots, as the template's registration leaves it:
/// the test VM description of the simulated backend, its disk an ext4 filesystem.
pub fn template_record(dir: &Path, reference: &str) -> Result<TemplateRecord, String> {
    let spec = agentrun_vmm_ir::test_support::linux_spec(&dir.display().to_string())
        .map_err(|e| e.to_string())?;
    Ok(TemplateRecord {
        reference: reference.to_owned(),
        identity: Some(serde_json::json!({ "root": "sha256:acceptance" })),
        spec,
        disk_mib: TEMPLATE_DISK_MIB,
        disk_base: Some(template_disk(dir)?),
        kernel: None,
        boot_args: "console=off".to_owned(),
        before_checkpoint: true,
        after_restore: true,
        agent_wire: 1,
        network_adapter_profile_version: 1,
        chains: None,
    })
}

/// The template's disk base in `dir`, written once: a sparse file of the disk's size holding
/// an ext4 superblock (4 KiB blocks) and holes past it, as an empty filesystem a guest formats
/// reads to the node; a handoff then moves the disk as a chain of what the guest wrote.
fn template_disk(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join("template-disk.ext4");
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() == TEMPLATE_DISK_MIB << 20) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let staged = dir.join(format!(".template-disk.{}.tmp", std::process::id()));
    let file = std::fs::File::create(&staged).map_err(|e| e.to_string())?;
    file.set_len(TEMPLATE_DISK_MIB << 20)
        .map_err(|e| e.to_string())?;
    let mut superblock = [0u8; 1024];
    // s_log_block_size 2 (4 KiB blocks), then the magic.
    superblock[0x18] = 2;
    superblock[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    std::os::unix::fs::FileExt::write_all_at(&file, &superblock, 1024)
        .map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&staged, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The file name of a template record.
fn record_name(reference: &str) -> String {
    let mut name = String::new();
    for byte in reference.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_' {
            name.push(char::from(byte));
        } else {
            name.push_str(&format!("%{byte:02x}"));
        }
    }
    name.push_str(".json");
    name
}

impl Node {
    /// A standalone node set up as `setup` says, not yet started.
    pub fn new(setup: NodeSetup) -> Result<Node, String> {
        Node::build(setup, None)
    }

    /// A managed node of a cell, not yet started.
    pub fn managed(setup: NodeSetup, managed: Managed) -> Result<Node, String> {
        Node::build(setup, Some(managed))
    }

    fn build(setup: NodeSetup, managed: Option<Managed>) -> Result<Node, String> {
        let dir = short_dir("ar")?;
        let root = dir.path().to_path_buf();
        let api = free_port()?;
        let data = free_port()?;
        let remote_metrics = free_port()?;
        let text = node_file(&setup, managed.as_ref(), &root, api, data, remote_metrics)?;
        let own = root.join(OWN_FILES);
        std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
        std::fs::write(own.join("node.toml"), &text).map_err(|e| e.to_string())?;
        let configuration = NodeConfiguration::parse(&text).map_err(|e| e.to_string())?;
        configuration
            .validate()
            .map_err(|e| format!("the node file: {e}"))?;
        secret(&root.join("tenant.token"), TENANT_TOKEN)?;
        secret(&root.join("other.token"), OTHER_TOKEN)?;
        secret(&root.join("admin.token"), ADMIN_TOKEN)?;
        match &managed {
            Some(managed) => {
                secret(&root.join("control.token"), &managed.control_token)?;
                secret(&root.join("node.token"), &managed.identity_token)?;
            }
            None => {
                secret(&root.join("control.token"), CONTROL_TOKEN)?;
                secret(
                    &root.join("node.token"),
                    &format!("{}-identity-token-0123456789", setup.name),
                )?;
            }
        }
        secret(&own.join("forwarding.key"), FORWARDING_KEY)?;
        std::fs::create_dir_all(root.join("system")).map_err(|e| e.to_string())?;
        if setup.cell.is_none() {
            control::mint_dev_ticket_key(&configuration).map_err(|e| e.to_string())?;
        }
        let workload = Arc::new(HostWorkload::new(&root.join("guests"), guest_runtime()));
        let host = if crate::real::is_real() {
            let host = RealHost::new(
                &setup.name,
                &configuration.node.system_dir,
                &log_path(&root, "debugger"),
                SocketAddr::from(([127, 0, 0, 1], api)),
            );
            LIVE.lock()
                .push((setup.name.clone(), host.cgroup.clone(), root.clone()));
            Host::Real(host)
        } else {
            let host = SimHost::shared(&configuration.node.system_dir);
            host.run_workload(Arc::clone(&workload) as _);
            Host::Sim(host)
        };
        // A real node's processes run apart: its runtime hosts the harness's clients, a burst's
        // thousand among them, so it has a worker a host CPU (at least 2, at most 64).
        let threads = if crate::real::is_real() {
            std::thread::available_parallelism()
                .map_or(2, std::num::NonZeroUsize::get)
                .clamp(2, 64)
        } else {
            2
        };
        let runtime = Runtime::new(&format!("node-{}", setup.name), threads)?;
        let node = Node {
            setup,
            _dir: dir,
            root,
            configuration,
            host,
            workload,
            runtime,
            api: SocketAddr::from(([127, 0, 0, 1], api)),
            data: SocketAddr::from(([127, 0, 0, 1], data)),
            remote_metrics: SocketAddr::from(([127, 0, 0, 1], remote_metrics)),
            control: None,
            net: None,
            remote: None,
        };
        if !crate::real::is_real() {
            node.install_template(TEMPLATE)?;
        }
        Ok(node)
    }

    /// A standalone node, started.
    pub fn standalone(name: &str) -> Result<Node, String> {
        let mut node = Node::new(NodeSetup::standalone(name))?;
        node.start()?;
        Ok(node)
    }

    /// Writes the record of template `reference` where the node's assembly reads it.
    pub fn install_template(&self, reference: &str) -> Result<(), String> {
        crate::real::needs_sim("the scenario installs a template record of the simulated backend")?;
        let dir = self.configuration.node.system_dir.join("templates");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let record = template_record(&self.root.join("images"), reference)?;
        let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(record_name(reference)), bytes).map_err(|e| e.to_string())
    }

    /// Starts the network and remote processes (each on a thread of its own) and the control
    /// process.
    pub fn start(&mut self) -> Outcome {
        if self.net.is_none() {
            self.start_net()?;
        }
        if self.remote.is_none() {
            self.start_remote()?;
        }
        self.start_control()
    }

    /// The process ID of the node's remote process, where it is a process of its own.
    pub fn remote_pid(&self) -> Option<u32> {
        match &self.remote {
            Some(Side::Real(process)) => Some(process.pid()),
            _ => None,
        }
    }

    /// Forgets a remote process of its own that ended, so [`Node::start_remote`] starts another.
    pub fn forget_remote(&mut self) {
        if let Some(Side::Real(process)) = &mut self.remote
            && process.ended().is_some()
        {
            self.remote = None;
        }
    }

    /// Starts the remote process.
    pub fn start_remote(&mut self) -> Outcome {
        let socket = self.configuration.node.run_dir.join("remote.sock");
        if crate::real::is_real() {
            let arguments = &["remote", "--config", &self.node_file()];
            let log = log_path(&self.root, "remote");
            let mut process = if self.setup.no_devices {
                Proc::spawn_without_devices(arguments, &log)?
            } else {
                Proc::spawn(arguments, &log, None, None)?
            };
            let waited = until(
                "the remote process listens",
                Duration::from_secs(60),
                || {
                    std::os::unix::net::UnixStream::connect(&socket).is_ok()
                        || process.ended().is_some()
                },
            );
            if let Some(ended) = process.ended() {
                return Err(ended);
            }
            self.remote = Some(Side::Real(process));
            return waited;
        }
        let stop = CancellationToken::new();
        let configuration = self.configuration.clone();
        let token = stop.clone();
        let thread = std::thread::Builder::new()
            .name(format!("remote-{}", self.setup.name))
            .spawn(move || {
                if let Err(error) = agentrun_daemon::remote::run(
                    &configuration,
                    Arc::new(Manager::none()),
                    token,
                    RunMode::EMBEDDED,
                ) {
                    eprintln!("the remote process ended: {error}");
                }
            })
            .map_err(|e| e.to_string())?;
        self.remote = Some(Side::Thread(stop, thread));
        until(
            "the remote process listens",
            Duration::from_secs(20),
            || std::os::unix::net::UnixStream::connect(&socket).is_ok(),
        )
    }

    /// Stops the remote process.
    pub fn stop_remote(&mut self) {
        if let Some(side) = self.remote.take() {
            side.stop();
        }
    }

    /// Starts the network process.
    pub fn start_net(&mut self) -> Outcome {
        if crate::real::is_real() {
            let data = self.data;
            let mut process = Proc::spawn_net(
                &["net", "--config", &self.node_file()],
                &log_path(&self.root, "net"),
                crate::real::net_uid(&self.setup.name)?,
            )?;
            let waited = until(
                "the network process listens",
                Duration::from_secs(60),
                || std::net::TcpStream::connect(data).is_ok() || process.ended().is_some(),
            );
            if let Some(ended) = process.ended() {
                return Err(ended);
            }
            self.net = Some(Side::Real(process));
            return waited;
        }
        let stop = CancellationToken::new();
        let configuration = self.configuration.clone();
        let token = stop.clone();
        let thread = std::thread::Builder::new()
            .name(format!("net-{}", self.setup.name))
            .spawn(move || {
                if let Err(error) = agentrun_daemon::net::run(
                    &configuration,
                    None,
                    Arc::new(Manager::none()),
                    token,
                    RunMode::EMBEDDED,
                    None,
                ) {
                    eprintln!("the network process ended: {error}");
                }
            })
            .map_err(|e| e.to_string())?;
        self.net = Some(Side::Thread(stop, thread));
        let data = self.data;
        until(
            "the network process listens",
            Duration::from_secs(20),
            || std::net::TcpStream::connect(data).is_ok(),
        )
    }

    /// Has the network process of a real node read its keys again: these ticket keys, by their IDs
    /// and public halves, each in a file beside the first one's, and the keys of the forwarded
    /// metadata, the newest first. Waits until it says that it took them.
    pub fn take_keys(&self, tickets: &[(&str, &str)], forwarding: &[&str]) -> Outcome {
        let Some(Side::Real(process)) = &self.net else {
            return Err("the node runs no network process of its own".to_owned());
        };
        let first = &self.configuration.auth.ticket_keys;
        let directory = first
            .first()
            .and_then(|key| key.public_key_file.parent())
            .ok_or("the node names no ticket key")?;
        let mut keys = toml::value::Array::new();
        for (kid, public) in tickets {
            let file = directory.join(format!("{kid}.pub"));
            std::fs::write(&file, public).map_err(|e| format!("{}: {e}", file.display()))?;
            keys.push(toml::Value::Table(toml::Table::from_iter([
                ("kid".to_owned(), toml::Value::from(*kid)),
                (
                    "public_key_file".to_owned(),
                    toml::Value::from(file.display().to_string()),
                ),
            ])));
        }
        let path = self.node_file();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        let mut node: toml::Table = toml::from_str(&text).map_err(|e| e.to_string())?;
        node.get_mut("auth")
            .and_then(toml::Value::as_table_mut)
            .ok_or("the node file has no [auth]")?
            .insert("ticket_keys".to_owned(), toml::Value::Array(keys));
        let text = toml::to_string(&node).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
        let own = self.root.join(OWN_FILES);
        secret(&own.join("forwarding.key"), &forwarding.join("\n"))?;

        let taken = || {
            self.log_lines("net", "the ticket and forwarded metadata keys are reloaded")
                .len()
        };
        let before = taken();
        process.signal(rustix::process::Signal::HUP)?;
        until(
            "the network process takes its keys",
            Duration::from_secs(20),
            || taken() > before,
        )
    }

    /// Stops the network process.
    pub fn stop_net(&mut self) {
        if let Some(side) = self.net.take() {
            side.stop();
        }
    }

    /// The network process, where it is a process of its own.
    pub fn net_process(&self) -> Result<&Proc, String> {
        match &self.net {
            Some(Side::Real(process)) => Ok(process),
            _ => Err("the network process is none of its own, or does not run".to_owned()),
        }
    }

    /// Starts a control process over the node's files and host, and waits until it served its
    /// inventory.
    pub fn start_control(&mut self) -> Outcome {
        if let Host::Real(host) = &self.host {
            let notify = Notify::bind(&self.root.join("notify.sock"))?;
            let file = self.node_file();
            let args = ["--config", file.as_str()];
            let log = log_path(&self.root, "control");
            // A kill point the process reaches while it starts is armed before it runs.
            let at_start = host.take_kill_point_at_start();
            let mut process = match &at_start {
                Some(_) => Proc::spawn_stopped(&args, &log, Some(&notify.path))?,
                None => {
                    let trusts = self.setup.trusts.as_deref();
                    Proc::spawn(&args, &log, Some(&notify.path), trusts)?
                }
            };
            host.control
                .store(process.pid(), std::sync::atomic::Ordering::SeqCst);
            if let Some(point) = &at_start
                && let Err(why) = host.arm_at_start(point, process.pid())
            {
                process.kill();
                host.control.store(0, std::sync::atomic::Ordering::SeqCst);
                return Err(format!("the control process did not start: {why}"));
            }
            let served = notify.wait("STATUS=serving", &mut process, Duration::from_secs(180));
            self.control = Some(Control::Real(process));
            return served.map_err(|e| format!("the control process did not serve: {e}"));
        }
        let configuration = self.configuration.clone();
        let mut control = InProcess::start(&self.setup.name, configuration)?;
        let InProcess { process, runtime } = &mut control;
        runtime
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(60), process.recovered()).await
            })
            .map_err(|_| "the control process's recovery did not end within 60 s".to_owned())?;
        self.control = Some(Control::Sim(control));
        Ok(())
    }

    /// Starts a control process that dies at `point` while it starts (a kill point or a
    /// breakpoint of its inventory), as a `SIGKILL` there ends it; answers once it died there.
    /// Over the simulated backend the process's start stays held at the breakpoint and never
    /// runs again, as a killed process's thread; its engine halts and its listeners close.
    pub fn start_killed_at(&mut self, point: &Breakpoint) -> Outcome {
        if matches!(self.host, Host::Real(_)) {
            let started = self.start_control();
            // The start has ended either way: a process the debugger killed said so first.
            let held = point.wait_held(Duration::from_secs(5));
            self.crash();
            return match (held, started) {
                (true, _) => Ok(()),
                (false, Ok(())) => Err(format!(
                    "the restart served without reaching {}",
                    point.call()
                )),
                (false, Err(why)) => Err(why),
            };
        }
        let configuration = self.configuration.clone();
        let InProcess { process, runtime } = InProcess::start(&self.setup.name, configuration)?;
        let held = point.wait_held(Duration::from_secs(30));
        process.engine().halt();
        let api = process.control_addr();
        // The stop closes the listeners, then waits for the start, which a held breakpoint
        // never lets end: the listeners' close is what is waited for.
        let stopping = runtime.spawn(process.stop());
        until(
            "the dead control process's listener closes",
            Duration::from_secs(10),
            || stopping.is_finished() || std::net::TcpStream::connect(api).is_err(),
        )?;
        if held {
            Ok(())
        } else {
            Err(format!("the restart never reached {}", point.call()))
        }
    }

    /// A real node's control process's log so far; empty where it has none.
    pub fn control_log(&self) -> String {
        std::fs::read_to_string(log_path(&self.root, "control")).unwrap_or_default()
    }

    /// Whether a real node's control process logged `what`.
    pub fn control_log_holds(&self, what: &str) -> bool {
        std::fs::read_to_string(log_path(&self.root, "control"))
            .is_ok_and(|text| text.contains(what))
    }

    /// The lines of a real node's `process` log (`control`, `remote` or `net`) that hold `what`,
    /// with their colour codes taken out.
    pub fn log_lines(&self, process: &str, what: &str) -> Vec<String> {
        std::fs::read_to_string(log_path(&self.root, process))
            .unwrap_or_default()
            .lines()
            .map(plain)
            .filter(|line| line.contains(what))
            .collect()
    }

    /// The node file's path.
    pub fn node_file(&self) -> String {
        self.root
            .join(OWN_FILES)
            .join("node.toml")
            .display()
            .to_string()
    }

    /// The running control process, in this process.
    pub fn control(&self) -> Result<&ControlProcess<SimBackend>, String> {
        match &self.control {
            Some(Control::Sim(control)) => Ok(&control.process),
            Some(Control::Real(_)) => Err(format!(
                "{SIM_ONLY}the scenario reaches into the control process's engine in process"
            )),
            None => Err("the control process is not running".to_owned()),
        }
    }

    /// The control process dies where it stands: its engine runs and writes nothing again, its
    /// listeners close, and the VMs run on.
    pub fn crash(&mut self) {
        match self.control.take() {
            Some(Control::Real(process)) => {
                process.kill();
                if let Host::Real(host) = &self.host {
                    host.control.store(0, std::sync::atomic::Ordering::SeqCst);
                }
            }
            Some(Control::Sim(control)) => {
                control.process.engine().halt();
                control.stop();
            }
            None => {}
        }
    }

    /// A `SIGKILL` of the control process and its restart.
    pub fn restart(&mut self) -> Outcome {
        self.crash();
        self.start_control()
    }

    /// A graceful stop of the control process (15 s) and its start; the network and remote
    /// processes and the VMs run on. A `SIGKILL` leaves its guests' slots for the next process
    /// to restate, which a graceful stop records first.
    pub fn restart_gracefully(&mut self) -> Outcome {
        match self.control.take() {
            Some(Control::Sim(control)) => control.stop(),
            Some(Control::Real(process)) => process.stop(Duration::from_secs(15)),
            None => {}
        }
        self.start_control()
    }

    /// A graceful stop of every process of the node; its VMs run on.
    pub fn stop(&mut self) {
        self.stop_control();
        self.stop_net();
        self.stop_remote();
    }

    /// Stops the control process, leaving the network and remote processes up.
    pub fn stop_control(&mut self) {
        match self.control.take() {
            Some(Control::Sim(control)) => control.stop(),
            Some(Control::Real(process)) => process.stop(Duration::from_secs(15)),
            None => {}
        }
    }

    /// Closes every backing of the remote process, then releases its stock, as
    /// `agentrund remote-ask close-backings` does: a node torn down for good leaves no device on
    /// the host for a next process that never comes.
    fn close_backings(&self) {
        if self.remote.is_none() {
            return;
        }
        let socket = self.configuration.node.run_dir.join("remote.sock");
        if let Err(reason) = agentrun_daemon::remote::close_backings(&socket) {
            eprintln!("{}: closing the backings: {reason}", self.setup.name);
        }
    }

    /// The tenant's client of the node's public API.
    pub fn client(&self) -> Result<agentrun_sdk::Client, String> {
        self.client_with(TENANT_TOKEN)
    }

    /// A client of the node's public API under `token`.
    pub fn client_with(&self, token: &str) -> Result<agentrun_sdk::Client, String> {
        agentrun_sdk::Client::builder(format!("http://{}", self.api))
            .token(token)
            // A nested host's guests start slower: a burst waits longer there.
            .request_timeout(Duration::from_secs(if crate::real::is_real() {
                180
            } else {
                30
            }))
            .build()
            .map_err(|e| e.to_string())
    }

    /// The tenant's client of the node that sends each call once, each bounded by `timeout`: no
    /// retry turns a retryable refusal into a later answer, so a burst counts every refusal it
    /// met.
    pub fn client_once(&self, timeout: Duration) -> Result<agentrun_sdk::Client, String> {
        agentrun_sdk::Client::builder(format!("http://{}", self.api))
            .token(TENANT_TOKEN)
            .request_timeout(timeout)
            .retry_policy(agentrun_sdk::RetryPolicy::NONE)
            .build()
            .map_err(|e| e.to_string())
    }

    /// Runs `future` on the node's runtime.
    pub fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }

    /// The bearer of the node's internal routes and of its metrics.
    pub fn control_token(&self) -> Result<String, String> {
        std::fs::read_to_string(self.root.join("control.token"))
            .map(|token| token.trim().to_owned())
            .map_err(|error| format!("the node's control token: {error}"))
    }

    /// A call of the node's internal route `path` (`/internal/v1/...`).
    pub fn internal(
        &self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<crate::raw::Answer, String> {
        let token = self.control_token()?;
        crate::raw::call(self.api, method, path, &token, &[], body)
    }

    /// The node's record of sandbox `id` of tenant `tenant`; none where it answers no record.
    pub fn sandbox_record(
        &self,
        id: &str,
        tenant: &str,
    ) -> Result<Option<serde_json::Value>, String> {
        let answer = self.internal(
            "GET",
            &format!("/internal/v1/sandboxes/{id}?tenant_id={tenant}"),
            None,
        )?;
        match answer.status {
            200 => Ok(Some(answer.body)),
            404 => Ok(None),
            status => Err(format!(
                "the node's record of {id}: {status} {}",
                answer.body
            )),
        }
    }

    /// A scrape of the node's metrics.
    pub fn metrics(&self) -> Result<Metrics, String> {
        let answer = self.internal("GET", "/metrics", None)?;
        if answer.status != 200 {
            return Err(format!("the node's metrics: {}", answer.status));
        }
        Ok(Metrics(answer.body.as_str().unwrap_or_default().to_owned()))
    }

    /// The remote process's scrape, from its own metrics listener.
    pub fn remote_metrics(&self) -> Result<Metrics, String> {
        let answer = crate::raw::call_within(
            self.remote_metrics,
            "GET",
            "/metrics",
            "",
            &[],
            None,
            Duration::from_secs(10),
        )?;
        if answer.status != 200 {
            return Err(format!("the remote process's metrics: {}", answer.status));
        }
        Ok(Metrics(answer.body.as_str().unwrap_or_default().to_owned()))
    }

    /// The control process's scrape and the remote process's, merged: the two processes update
    /// disjoint families, so the merge is their concatenation. A remote process that serves no
    /// scrape adds nothing.
    pub fn merged_metrics(&self) -> Result<Metrics, String> {
        let mut merged = self.metrics()?;
        if let Ok(remote) = self.remote_metrics() {
            if !merged.0.ends_with('\n') {
                merged.0.push('\n');
            }
            merged.0.push_str(&remote.0);
        }
        Ok(merged)
    }

    pub fn live_vmms(&self) -> usize {
        self.host.live().len()
    }

    /// Lets the stand-in guests of ended VMs go: a run of many lives would keep each of them.
    pub fn forget_ended_guests(&self) {
        if let Host::Sim(host) = &self.host {
            self.workload.forget_ended(|| host.live());
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // A real node's VMMs end first, while its remote process still serves their devices: a
        // VMM whose memory or disk device lost its server cannot finish its exit.
        if let Host::Real(host) = &self.host {
            host.end_vmms(Duration::from_secs(10));
        }
        // Torn down for good: the control process stops, the remote process's backings close
        // and its stock is released, then the network and remote processes stop. A node stopped
        // to be started again (`stop`) leaves its devices for its next process.
        self.stop_control();
        self.close_backings();
        self.stop_net();
        self.stop_remote();
        match &self.host {
            Host::Sim(host) => {
                for backend in host.live() {
                    host.crash(backend);
                }
            }
            Host::Real(host) => {
                // A node no longer live was stopped with its slot, whose names another scenario
                // may hold by now: only a live one's are its own to remove.
                let live = {
                    let mut live = LIVE.lock();
                    let before = live.len();
                    live.retain(|(_, _, root)| *root != self.root);
                    live.len() != before
                };
                if live {
                    host.remove();
                    crate::real::stop_worker_units(&self.root);
                    crate::real::remove_network_names(&self.setup.name);
                }
            }
        }
    }
}

/// `line` with its terminal escape sequences (an escape, `[`, then bytes up to a final one from
/// `@` to `~`) taken out.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Where a real node's process `what` logs: the kit's log directory, under the node directory's
/// name.
pub fn log_path(root: &Path, what: &str) -> PathBuf {
    let name = root.file_name().map_or_else(
        || "node".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let dir = crate::real::kit().map_or_else(|_| root.to_path_buf(), |kit| kit.logs.clone());
    dir.join(format!("{name}-{what}.log"))
}
