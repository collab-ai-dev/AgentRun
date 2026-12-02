//! A node of the harness: the daemon's control process over the simulated backend and its
//! network process, both in this process, on localhost ports of their own, with the guests'
//! workload behind every VM's agent port. A crash halts the control process where it stands
//! and leaves its VMs running in the simulated host, which outlives it as a host outlives a
//! `SIGKILL`ed control process; a restart starts a new control process over the same files and
//! host, which takes inventory and adopts them.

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
/// end.
pub fn short_dir(prefix: &str) -> Result<tempfile::TempDir, String> {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("/tmp")
        .map_err(|e| format!("a directory under /tmp: {e}"))?;
    MADE.lock().push(dir.path().to_path_buf());
    Ok(dir)
}

/// Removes every directory of the run that is still there.
pub fn remove_leftovers() {
    for dir in MADE.lock().drain(..) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A free localhost port.
pub fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|e| e.to_string())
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
    /// Text appended to the node file.
    pub extra: String,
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
    /// A standalone node.
    pub fn standalone(name: &str) -> NodeSetup {
        NodeSetup {
            name: name.to_owned(),
            cell: None,
            extra: String::new(),
        }
    }
}

/// One node.
pub struct Node {
    pub setup: NodeSetup,
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub configuration: NodeConfiguration,
    pub host: SimHost,
    pub workload: Arc<HostWorkload>,
    pub runtime: Runtime,
    pub api: SocketAddr,
    pub data: SocketAddr,
    control: Option<ControlProcess<SimBackend>>,
    net: Option<(CancellationToken, std::thread::JoinHandle<()>)>,
    remote: Option<(CancellationToken, std::thread::JoinHandle<()>)>,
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
) -> String {
    let ticket_key = managed.map_or_else(
        || format!("{}/system/ticket.pub", root.display()),
        |managed| managed.ticket_key.display().to_string(),
    );
    let kid = if managed.is_some() { "k1" } else { "dev" };
    let origin = managed.map_or_else(
        || format!("{}/origin", root.display()),
        |managed| managed.origin.display().to_string(),
    );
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
    format!(
        r#"[node]
node_id = "{name}"
system_dir = "{root}/system"
run_dir = "{root}/run"
stop_drain_secs = 1
{managed}
[api]
listen = "127.0.0.1:{api}"
{advertise}
[vmm]
backend = "simulated"

[auth]
{seed}ticket_keys = [{{ kid = "{kid}", public_key_file = "{ticket_key}" }}]
admin_token_file = "{root}/admin.token"
control_token_file = "{root}/control.token"
{tenants}
[network.ingress]
listen = "127.0.0.1:{data}"
forwarded_metadata_key_file = "{root}/forwarding.key"

[artifact_storage.origin]
kind = "filesystem"
id = "origin-a"
root = "{origin}"
{extra}"#,
        name = setup.name,
        extra = setup.extra,
    )
}

/// The record of the template every scenario boots, as the template's registration leaves it:
/// the test VM description of the simulated backend.
pub fn template_record(dir: &Path, reference: &str) -> Result<TemplateRecord, String> {
    let spec = agentrun_vmm_ir::test_support::linux_spec(&dir.display().to_string())
        .map_err(|e| e.to_string())?;
    Ok(TemplateRecord {
        reference: reference.to_owned(),
        identity: Some(serde_json::json!({ "root": "sha256:acceptance" })),
        spec,
        disk_mib: 1_024,
        disk_base: None,
        kernel: None,
        boot_args: "console=off".to_owned(),
        before_checkpoint: true,
        after_restore: true,
        agent_wire: 1,
        network_adapter_profile_version: 1,
    })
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
        let text = node_file(&setup, managed.as_ref(), &root, api, data);
        std::fs::write(root.join("node.toml"), &text).map_err(|e| e.to_string())?;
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
        secret(&root.join("forwarding.key"), FORWARDING_KEY)?;
        std::fs::create_dir_all(root.join("system")).map_err(|e| e.to_string())?;
        if setup.cell.is_none() {
            control::mint_dev_ticket_key(&configuration).map_err(|e| e.to_string())?;
        }
        let host = SimHost::shared(&configuration.node.system_dir);
        let workload = Arc::new(HostWorkload::new(&root.join("guests"), guest_runtime()));
        host.run_workload(Arc::clone(&workload) as _);
        let runtime = Runtime::new(&format!("node-{}", setup.name), 2)?;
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
            control: None,
            net: None,
            remote: None,
        };
        node.install_template(TEMPLATE)?;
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

    /// Starts the remote process.
    pub fn start_remote(&mut self) -> Outcome {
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
        self.remote = Some((stop, thread));
        let socket = self.configuration.node.run_dir.join("remote.sock");
        until(
            "the remote process listens",
            Duration::from_secs(20),
            || std::os::unix::net::UnixStream::connect(&socket).is_ok(),
        )
    }

    /// Stops the remote process.
    pub fn stop_remote(&mut self) {
        if let Some((stop, thread)) = self.remote.take() {
            stop.cancel();
            let _ = thread.join();
        }
    }

    /// Starts the network process.
    pub fn start_net(&mut self) -> Outcome {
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
                ) {
                    eprintln!("the network process ended: {error}");
                }
            })
            .map_err(|e| e.to_string())?;
        self.net = Some((stop, thread));
        let data = self.data;
        until(
            "the network process listens",
            Duration::from_secs(20),
            || std::net::TcpStream::connect(data).is_ok(),
        )
    }

    /// Stops the network process.
    pub fn stop_net(&mut self) {
        if let Some((stop, thread)) = self.net.take() {
            stop.cancel();
            let _ = thread.join();
        }
    }

    /// Starts a control process over the node's files and host, and waits until it served its
    /// inventory.
    pub fn start_control(&mut self) -> Outcome {
        let configuration = self.configuration.clone();
        let mut process = self
            .runtime
            .block_on(async move {
                ControlProcess::<SimBackend>::start(configuration, Arc::new(Manager::none())).await
            })
            .map_err(|e| format!("the control process did not start: {e}"))?;
        self.runtime
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(60), process.recovered()).await
            })
            .map_err(|_| "the control process's recovery did not end within 60 s".to_owned())?;
        self.control = Some(process);
        Ok(())
    }

    /// The running control process.
    pub fn control(&self) -> Result<&ControlProcess<SimBackend>, String> {
        self.control
            .as_ref()
            .ok_or_else(|| "the control process is not running".to_owned())
    }

    /// The control process dies where it stands: its engine runs and writes nothing again, its
    /// listeners close, and the VMs run on.
    pub fn crash(&mut self) {
        if let Some(process) = self.control.take() {
            process.engine().halt();
            // The listeners stop accepting; what holds a thread at a breakpoint stays held.
            let stopping = self.runtime.spawn(process.stop());
            let _ = self
                .runtime
                .block_on(async { tokio::time::timeout(Duration::from_secs(10), stopping).await });
        }
    }

    /// A `SIGKILL` of the control process and its restart.
    pub fn restart(&mut self) -> Outcome {
        self.crash();
        self.start_control()
    }

    /// A graceful stop of every process of the node; its VMs run on.
    pub fn stop(&mut self) {
        if let Some(process) = self.control.take() {
            let _ = self.runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(10), process.stop()).await
            });
        }
        self.stop_net();
        self.stop_remote();
    }

    /// The tenant's client of the node's public API.
    pub fn client(&self) -> Result<agentrun_sdk::Client, String> {
        self.client_with(TENANT_TOKEN)
    }

    /// A client of the node's public API under `token`.
    pub fn client_with(&self, token: &str) -> Result<agentrun_sdk::Client, String> {
        agentrun_sdk::Client::builder(format!("http://{}", self.api))
            .token(token)
            .request_timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())
    }

    /// Runs `future` on the node's runtime.
    pub fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }

    /// The VMMs the host runs.
    pub fn live_vmms(&self) -> usize {
        self.host.live().len()
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop();
        for backend in self.host.live() {
            self.host.crash(backend);
        }
    }
}
