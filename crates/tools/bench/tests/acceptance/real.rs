//! Nodes over a real VMM backend. The run names the backend (`--backend firecracker` or
//! `--backend cloud-hypervisor`, or `AGENTRUN_ACCEPTANCE_BACKEND`); the node's processes are then
//! the node daemon's binary (`agentrund`, its control, network and remote processes) run as child
//! processes of this one over a node file that names the VMM binary, the guest kernel, the tools
//! drive and a node-configured template whose root is an encoded overlay root. The guests are
//! real guests behind the VMMs' vsock: their agent is the tools drive's.
//!
//! What a scenario reaches of a process in process on the simulated backend it reaches here from
//! outside: a crash is a `SIGKILL`; a kill point is a debugger's breakpoint on the kill point's
//! function, at which the debugger kills the process (a point the process reaches while it
//! starts, its adoption, is armed before it runs: the process is started stopped, before its
//! `exec`); the VMMs are the processes of the node's cgroup tree. A hold that lets an operation
//! go on is a signal, never a debugger's: a restart's adoption is held by the node's VMMs stopped
//! (`SIGSTOP`) and continued (`SIGCONT`). A scenario that needs the simulated host itself (its
//! faults, the guests' test double, the engine in process) answers that it runs on the simulated
//! backend only.
//!
//! A real run runs as root on a host that runs systemd. Before its first scenario it takes its
//! workers' slots of the host ([`crate::slot`]): each node of a slot has a plane of its own (its
//! mark range, its guest /24) and its own network account, `agentrun-net-<node>`, never the
//! shared `agentrun-net` the host's setup makes, since a node's start refuses a host where
//! another node's claim names its account or overlaps its range. The run makes the accounts its
//! slots lack, and the shared `agentrun-build` of the nodes' children, with `systemd-sysusers`
//! (system accounts with no login, which stay on the host), and
//! fails once, before any scenario, where it cannot. A node's network names (its namespaces, its
//! uplink, its policy and claim tables) are removed when its scenario ends.
//!
//! The run's inputs, each an environment variable:
//!
//! - `AGENTRUN_ACCEPTANCE_AGENTRUND`: the daemon's binary (default: `agentrund` beside the test
//!   binary's directory);
//! - `AGENTRUN_ACCEPTANCE_VMM`, `AGENTRUN_ACCEPTANCE_KERNEL`: the VMM binary and guest kernel;
//! - `AGENTRUN_ACCEPTANCE_TOOLS_DRIVE`: the tools drive with the SDK daemon, and
//!   `AGENTRUN_ACCEPTANCE_PLAIN_TOOLS_DRIVE`: the one without it (each its attestation beside it);
//! - `AGENTRUN_ACCEPTANCE_ROOT_MANIFEST`: the template root's manifest, as `agentrun-remote-image
//!   encode-overlay` writes it;
//! - `AGENTRUN_ACCEPTANCE_SDK_ROOT_MANIFEST`: the manifest of a root that the E2B SDK's commands run
//!   in: it has `/bin/bash`, `/usr/bin/nice`, `/usr/bin/ionice` and the account `user` (default: the
//!   template root's, for one that has them);
//! - `AGENTRUN_ACCEPTANCE_BOOT_ARGS`: the base command line, where the backend's default does not
//!   fit the host;
//! - `AGENTRUN_ACCEPTANCE_DIR`: where node directories are made (default
//!   `/var/lib/agentrun-acceptance`: a disk, outside the temporary directories a unit makes
//!   private);
//! - `AGENTRUN_ACCEPTANCE_LOGS`: where each process's log is kept (default `<dir>/acceptance-logs`);
//! - `AGENTRUN_ACCEPTANCE_DAEMON_LOG`: the processes' log filter (default [`DAEMON_LOG`]: the
//!   local storage's debug lines, which name each restore's memory run plan);
//! - `AGENTRUN_ACCEPTANCE_POOL`: the VMM process pool's depth (default 0: every VMM hosts a VM);
//! - `AGENTRUN_ACCEPTANCE_READY_LEAVES`, `AGENTRUN_ACCEPTANCE_SLOT_POOL`: the node's ready cgroup
//!   leaves and slot stock, raised toward a production node's (defaults 8 and 16);
//! - `AGENTRUN_ACCEPTANCE_MEM_MIB`: the machine's default guest memory (default 512);
//! - `AGENTRUN_ACCEPTANCE_SNAPSHOT_MODE`: the node file's `snapshot.mode` (default: the backend's);
//! - `AGENTRUN_ACCEPTANCE_CPU_TEMPLATES`: `<file>[,<file>...]`, the CPU template catalog every
//!   node file names in `[cpu] templates` (default: none, each node derives its template from its
//!   host); a Firecracker run also names its helper, as
//!   `AGENTRUN_ACCEPTANCE_VMM_EXTRA="cpu_template_helper = \"<path>\""`;
//! - `AGENTRUN_ACCEPTANCE_SLOT_DIR`: the host-wide directory of the slots' locks (default
//!   `/run/agentrun-acceptance`);
//! - `AGENTRUN_ACCEPTANCE_SLOT_WAIT`: the seconds a run waits for a free slot (default 600).

use std::io::{BufRead as _, BufReader};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use agentrun_bench::density::sample::hosts_a_vm;
use agentrun_identity::BackendId;
use parking_lot::{Condvar, Mutex};

/// The processes' default log filter: the local storage's debug lines name each restore's memory
/// run plan, which a scenario reads.
pub const DAEMON_LOG: &str = "info,agentrun_node::subsystems::local=debug";

/// The prefix of the answer of a scenario that runs on the simulated backend only.
pub const SIM_ONLY: &str = "simulated backend only: ";

/// The prefix of the answer of a scenario that runs on a real backend only: the simulated
/// backend's guests hold no bytes.
pub const REAL_ONLY: &str = "a real backend only: ";

/// The prefix of the answer of a scenario a real backend runs only on a host of more logical
/// CPUs than this one has.
pub const NEEDS_HOST: &str = "a larger host only: ";

/// The prefix of the answer of a scenario another backend runs: this one has no means for it.
pub const OTHER_BACKEND: &str = "another backend only: ";

/// The prefix of the answer of a scenario that needs a node built with its kill points' symbols
/// (a debug or symbol-carrying build): a stripped node has no function to break at.
pub const NEEDS_KILL_POINTS: &str = "a node whose symbols are kept only: ";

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

/// Answers a scenario on a backend of `refused` as one another backend runs, saying why.
pub fn refused_on(refused: &[Backend], why: &str) -> Result<(), String> {
    if refused.contains(&backend()) {
        Err(format!("{OTHER_BACKEND}{why}"))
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
    /// The tools drive with the SDK daemon.
    pub tools: PathBuf,
    /// The tools drive without it.
    pub plain_tools: PathBuf,
    pub root_manifest: PathBuf,
    pub sdk_root_manifest: PathBuf,
    pub boot_args: Option<String>,
    pub dir: PathBuf,
    pub logs: PathBuf,
    pub daemon_log: String,
    pub pool: u32,
    pub mem_mib: u32,
    /// The node's ready cgroup leaves.
    pub ready_leaves: u32,
    /// The node's slot stock.
    pub slot_pool: u32,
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
        plain_tools: path_var("AGENTRUN_ACCEPTANCE_PLAIN_TOOLS_DRIVE")?,
        root_manifest: path_var("AGENTRUN_ACCEPTANCE_ROOT_MANIFEST")?,
        sdk_root_manifest: match std::env::var_os("AGENTRUN_ACCEPTANCE_SDK_ROOT_MANIFEST") {
            Some(_) => path_var("AGENTRUN_ACCEPTANCE_SDK_ROOT_MANIFEST")?,
            None => path_var("AGENTRUN_ACCEPTANCE_ROOT_MANIFEST")?,
        },
        boot_args: std::env::var("AGENTRUN_ACCEPTANCE_BOOT_ARGS").ok(),
        dir,
        logs,
        daemon_log: std::env::var("AGENTRUN_ACCEPTANCE_DAEMON_LOG")
            .unwrap_or_else(|_| DAEMON_LOG.to_owned()),
        pool: number("AGENTRUN_ACCEPTANCE_POOL", 0),
        mem_mib: number("AGENTRUN_ACCEPTANCE_MEM_MIB", 512),
        ready_leaves: number("AGENTRUN_ACCEPTANCE_READY_LEAVES", 8),
        slot_pool: number("AGENTRUN_ACCEPTANCE_SLOT_POOL", 16),
    })
}

/// The run's kit; read once.
pub fn kit() -> Result<&'static Kit, String> {
    static KIT: OnceLock<Result<Kit, String>> = OnceLock::new();
    KIT.get_or_init(read_kit).as_ref().map_err(Clone::clone)
}

/// The transit pool of plane `plane`: a /18 of `10.128.0.0/12`, four to a /16, which holds 8,192
/// /31 generations, so a pool and its slots never wait on a released generation's reuse delay.
pub fn plane_transit(plane: u32) -> String {
    format!("10.{}.{}.0/18", 128 + plane / 4, (plane % 4) * 64)
}

/// The marks of plane `plane`, as a node file names them: 4,096 marks of its own.
fn plane_marks(plane: u32) -> String {
    let first = 0x10000 + plane * 0x1000;
    format!("0x{first:x}-0x{:x}", first + 0xfff)
}

/// The node file's sections a real backend adds: the backend, its binary, kernel and tools drive,
/// small stocks, native networking (each node its slot's plane: its own transit pool, mark range
/// and network account), and the template every scenario boots.
pub fn node_file_sections(template: &str, root: &Path, node: &str) -> Result<String, String> {
    // A node's mark range and transit pool are its plane's, fixed by its slot and its letter: a
    // host keeps a node's mark claim across its restarts, so another node must never be given
    // the same range.
    let index = crate::slot::plane(node)?;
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
tools_drive = "{plain}"
tools_drive_envd = "{tools}"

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
ready_leaves = {ready_leaves}

[pool.ublk]
high_watermark = 32

[pool.ublk.disk]
low_watermark = 0
started_high_watermark = 8
started_idle_secs = 0

[pool.ublk.memory]
low_watermark = 0

[pool.slot]
low_watermark = 0
high_watermark = {slot_pool}

[admission]
max_network_slots = 64

[network.native]
enabled = true
guest_profile = "ipv4-only"
ipv4_cidr = "{transit}"
net_uid = {net_uid}
control_uid = 0
marks = "{marks}"
claim_directory = "/run/agentrun-host"
policy_directory = "{root}/egress-policies"
{snapshot}{cpu}
[template.artifacts.{template}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}
"#,
        backend = backend.node_file_name(),
        plain = kit.plain_tools.display(),
        tools = kit.tools.display(),
        binary = kit.vmm.display(),
        kernel = kit.kernel.display(),
        mem = kit.mem_mib,
        manifest = kit.root_manifest.display(),
        net_uid = net_uid(node)?,
        transit = plane_transit(index),
        ready_leaves = kit.ready_leaves,
        slot_pool = kit.slot_pool,
        marks = plane_marks(index),
        root = root.display(),
        snapshot = match (backend, std::env::var("AGENTRUN_ACCEPTANCE_SNAPSHOT_MODE")) {
            (_, Ok(mode)) => format!("\n[snapshot]\nmode = {mode:?}\n"),
            (Backend::CloudHypervisor, _) => "\n[snapshot]\nmode = \"full\"\n".to_owned(),
            _ => String::new(),
        },
        cpu = cpu_section(),
    ))
}

/// The node lines a scenario that measures against sandbox-lab's bench runs its nodes with,
/// merged over the harness's own (`NodeSetup::extra`): the node's default stocks of VMM processes
/// and cgroup leaves, network slots and unstarted ublk devices, as sandbox-lab's bench keeps
/// them, and a placement queue that holds the whole burst of `restores`, so no placed create of
/// it meets the queue's bound. The started disks stay at the harness's 8.
pub fn own_node_lines(restores: u64) -> String {
    format!(
        r#"
[pool.process]
low_watermark = 1024
high_watermark = 2048
ready_leaves = 1024

[pool.slot]
low_watermark = 1024
high_watermark = 2048

[pool.ublk]
high_watermark = 4096

[pool.ublk.disk]
low_watermark = 128

[pool.ublk.memory]
low_watermark = 128

[admission]
max_network_slots = 2048

[node.placement]
worker_queue_capacity = {queue}
"#,
        queue = restores.max(256),
    )
}

/// The node file's `[cpu]` section of a run that gives every node a CPU template catalog
/// (`AGENTRUN_ACCEPTANCE_CPU_TEMPLATES`); none otherwise.
fn cpu_section() -> String {
    match std::env::var("AGENTRUN_ACCEPTANCE_CPU_TEMPLATES") {
        Ok(files) if !files.trim().is_empty() => {
            let files: Vec<String> = files
                .split(',')
                .map(str::trim)
                .filter(|file| !file.is_empty())
                .map(|file| format!("{file:?}"))
                .collect();
            format!("\n[cpu]\ntemplates = [{}]\n", files.join(", "))
        }
        _ => String::new(),
    }
}

/// The network process's account of node `node`: each node of a host claims an account of its
/// own.
fn account(node: &str) -> String {
    format!("agentrun-net-{node}")
}

/// The account of the node's children that read a tenant's archive or a guest's disk, one for all
/// the nodes of a host.
const BUILD_ACCOUNT: &str = "agentrun-build";

/// The UID of account `name` on this host, where it has one.
fn uid_of(name: &str) -> Option<u32> {
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next() == Some(name))
            .then(|| fields.nth(1).and_then(|uid| uid.parse().ok()))
            .flatten()
    })
}

/// The UID of node `node`'s network account, which the run made for its slot.
pub fn net_uid(node: &str) -> Result<u32, String> {
    let name = account(node);
    uid_of(&name).ok_or_else(|| {
        format!("the host has no account {name}: the run makes it for the slot it takes")
    })
}

/// Makes the network accounts of the nodes of `slots`, and [`BUILD_ACCOUNT`], where the host
/// lacks them, with `systemd-sysusers` over an entry file in `dir`: system accounts with no login,
/// as the host's setup makes them. They stay on the host after the run.
pub fn make_accounts(slots: &[u32], dir: &Path) -> Result<(), String> {
    let missing: Vec<String> = slots
        .iter()
        .flat_map(|slot| crate::slot::names(*slot))
        .map(|node| account(&node))
        .chain([BUILD_ACCOUNT.to_owned()])
        .filter(|name| uid_of(name).is_none())
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let named = missing.join(", ");
    let entries: String = missing
        .iter()
        .map(|name| format!("u {name} - \"AgentRun acceptance\" - -\n"))
        .collect();
    let file = dir.join(format!("accounts-{}.conf", std::process::id()));
    std::fs::write(&file, entries).map_err(|e| format!("write {}: {e}", file.display()))?;
    let made = Command::new("systemd-sysusers")
        .arg(&file)
        .stdin(Stdio::null())
        .output();
    let _ = std::fs::remove_file(&file);
    let refused = match made {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(format!(
            "systemd-sysusers answered {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Err(error) => Some(format!("systemd-sysusers does not run: {error}")),
    };
    if let Some(why) = refused {
        return Err(format!(
            "the run's nodes need the accounts {named} (system accounts with no login): {why}"
        ));
    }
    match missing.iter().find(|name| uid_of(name).is_none()) {
        Some(name) => Err(format!(
            "systemd-sysusers made no account {name}: make it as a system account with no login"
        )),
        None => Ok(()),
    }
}

/// Every `inet` table on the host with its comment, as a node's start reads them.
pub fn host_tables() -> Result<Vec<(String, Option<String>)>, String> {
    agentrun_net::sys::host_tables().map_err(|e| format!("list the host's tables: {e}"))
}

/// The claim node `node` makes at its start: its plane's range and its account (an account the
/// host lacks yet names no UID any claim may hold).
fn plane_claim(node: &str) -> Result<agentrun_net::Claim, String> {
    let marks = agentrun_node_config::NativeSettings {
        marks: Some(plane_marks(crate::slot::plane(node)?)),
        ..agentrun_node_config::NativeSettings::default()
    };
    let (prefix, mask) = marks
        .mark_range()
        .ok_or_else(|| format!("the marks of {node} do not read"))?;
    Ok(agentrun_net::Claim {
        node: agentrun_identity::NodeId::parse(node).map_err(|e| e.to_string())?,
        range: agentrun_net::MarkRange::new(prefix, mask).map_err(|e| e.to_string())?,
        net_uid: uid_of(&account(node)).unwrap_or(u32::MAX),
    })
}

/// Why slot `slot` cannot be run where the host's `tables` stand, as each node's own start would
/// refuse it: a claim of one of its nodes that names another account or range (a table left by a
/// node of the name under another account), or another node's claim on its ranges or accounts.
pub fn slot_refusal(slot: u32, tables: &[(String, Option<String>)]) -> Option<String> {
    let names = |slot: u32| -> Vec<agentrun_net::HostNames> {
        crate::slot::names(slot)
            .iter()
            .filter_map(|node| agentrun_identity::NodeId::parse(node).ok())
            .map(agentrun_net::HostNames::new)
            .collect()
    };
    let ours = names(slot);
    let before: Vec<agentrun_net::HostNames> = (0..slot).flat_map(names).collect();
    // Two nodes whose hub tags agree cannot share a host: a slot whose node's tag is another
    // node's of its own slot or of a slot before it is never taken.
    for (at, node) in ours.iter().enumerate() {
        if let Some(other) = ours[..at]
            .iter()
            .chain(&before)
            .find(|other| other.tag() == node.tag())
        {
            return Some(format!("{}'s hub tag is {}'s", node.node(), other.node()));
        }
        let names = tables.iter().map(|(name, _)| name.as_str());
        if let Some(table) = node.tag_conflict(names) {
            return Some(format!(
                "the table {table} of another node derives {}'s hub tag",
                node.node()
            ));
        }
    }
    crate::slot::names(slot).into_iter().find_map(|node| {
        let claim = match plane_claim(&node) {
            Ok(claim) => claim,
            Err(why) => return Some(why),
        };
        let error = claim
            .decide(
                tables
                    .iter()
                    .map(|(name, comment)| (name.as_str(), comment.as_deref())),
            )
            .err()?;
        // A table of the node's own name that refuses it was left by an earlier node of the name
        // under another account or range.
        let own = agentrun_net::HostNames::new(claim.node.clone()).claim_table();
        let left = claim
            .decide(
                tables
                    .iter()
                    .filter(|(name, _)| *name == own)
                    .map(|(name, comment)| (name.as_str(), comment.as_deref())),
            )
            .is_err();
        let hint = if left {
            format!("; where no node {node} runs, delete it: nft delete table inet {own}")
        } else {
            String::new()
        };
        Some(format!("{node} cannot claim its marks: {error}{hint}"))
    })
}

/// Removes what node `node`'s native network left on the host once its processes ended: its hub
/// and VMM namespaces, its uplink, its policy table and its claim table. A node keeps them across
/// its restarts; a scenario's node ends with its scenario, and the next node of its name starts
/// clean. A name still there after its removal is said on the standard error.
pub fn remove_network_names(node: &str) {
    let Ok(id) = agentrun_identity::NodeId::parse(node) else {
        return;
    };
    let names = agentrun_net::HostNames::new(id);
    let quiet = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let (hub, isolated) = (names.hub(), names.isolated_namespace());
    let uplink = names.uplink_root().to_string();
    let (policy, claim) = (names.policy_table(), names.claim_table());
    let _ = quiet("ip", &["netns", "delete", &hub]);
    let _ = quiet("ip", &["netns", "delete", &isolated]);
    let _ = quiet("ip", &["link", "delete", &uplink]);
    let _ = quiet("nft", &["delete", "table", "inet", &policy]);
    let _ = quiet("nft", &["delete", "table", "inet", &claim]);
    let mut left = Vec::new();
    for namespace in [&hub, &isolated] {
        if Path::new("/run/netns").join(namespace).exists() {
            left.push(format!("namespace {namespace}"));
        }
    }
    if Path::new("/sys/class/net").join(&uplink).exists() {
        left.push(format!("link {uplink}"));
    }
    for table in [&policy, &claim] {
        if quiet("nft", &["list", "table", "inet", table]) {
            left.push(format!("table inet {table}"));
        }
    }
    if !left.is_empty() {
        eprintln!(
            "the native network of {node} is still on the host after its removal: {}",
            left.join(", ")
        );
    }
}

/// The unit that runs the remote process.
const REMOTE_UNIT: &str = include_str!("../../../../../deploy/systemd/agentrund-remote.service");

/// The bounding set that `unit` leaves its process, as `setpriv` takes it.
fn bounding_set(unit: &str) -> String {
    let named = unit
        .lines()
        .filter_map(|line| line.strip_prefix("CapabilityBoundingSet="));
    let rights = named
        .flat_map(str::split_whitespace)
        .map(|right| format!(",+{}", right.trim_start_matches("CAP_").to_lowercase()));
    format!("-all{}", rights.collect::<String>())
}

/// How a node's process is started.
#[derive(Clone, Copy, Debug)]
enum Launch<'a> {
    /// As root, as the control and remote processes' units start them, trusting the CA of this
    /// file where one is given.
    Root(Option<&'a Path>),
    /// As root, stopped before its `exec` until a debugger continues it.
    Stopped,
    /// As root with the rights of the remote process's unit, in a mount namespace whose
    /// `/dev/ublk-control` takes no command.
    NoDevices,
    /// As the network account of this UID.
    Net(u32),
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
    /// `notify` where one is given. It trusts the CA of the file `trusts` instead of the host's.
    pub fn spawn(
        args: &[&str],
        log: &Path,
        notify: Option<&Path>,
        trusts: Option<&Path>,
    ) -> Result<Proc, String> {
        Proc::spawn_as(args, log, notify, Launch::Root(trusts))
    }

    /// Starts `agentrund` with `args` as [`Proc::spawn`] does, through a shell that stops itself
    /// (`SIGSTOP`) before it replaces itself with the daemon: a debugger attaches to the stopped
    /// process before the daemon runs, and continues it.
    pub fn spawn_stopped(args: &[&str], log: &Path, notify: Option<&Path>) -> Result<Proc, String> {
        Proc::spawn_as(args, log, notify, Launch::Stopped)
    }

    /// Starts the remote process with `args` as its unit does on a host without the driver of devices
    /// in user space: in a mount namespace of its own, where the driver's control file is one that
    /// takes no command.
    pub fn spawn_without_devices(args: &[&str], log: &Path) -> Result<Proc, String> {
        Proc::spawn_as(args, log, None, Launch::NoDevices)
    }

    /// The network process, run as its unit runs it: the network account, with
    /// `CAP_NET_BIND_SERVICE` and `CAP_DAC_OVERRIDE` its only capabilities.
    pub fn spawn_net(args: &[&str], log: &Path, uid: u32) -> Result<Proc, String> {
        Proc::spawn_as(args, log, None, Launch::Net(uid))
    }

    fn spawn_as(
        args: &[&str],
        log: &Path,
        notify: Option<&Path>,
        launch: Launch<'_>,
    ) -> Result<Proc, String> {
        // A worker that takes the slot back stops the slot's nodes next: a process this start
        // makes is one that stop finds, and none starts after it.
        crate::slot::unless_abandoned(|| Proc::start(args, log, notify, launch))
    }

    fn start(
        args: &[&str],
        log: &Path,
        notify: Option<&Path>,
        launch: Launch<'_>,
    ) -> Result<Proc, String> {
        let kit = kit()?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .map_err(|e| format!("{}: {e}", log.display()))?;
        let err = file.try_clone().map_err(|e| e.to_string())?;
        let mut command = match launch {
            Launch::Net(uid) => {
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
            }
            Launch::Stopped => {
                let mut command = Command::new("bash");
                command.args(["-c", r#"kill -STOP "$$"; exec "$@""#, "_"]);
                command.arg(&kit.agentrund);
                command
            }
            Launch::NoDevices => {
                let mut command = Command::new("unshare");
                command.args(["--mount", "--propagation", "private", "bash", "-c"]);
                // A host without the driver has no such file to lay another over.
                command.arg(
                    r#"f=/dev/ublk-control; [ ! -e $f ] || mount --bind /dev/zero $f || exit; exec "$@""#,
                );
                // With no right that its unit does not leave it.
                command.args(["_", "setpriv", "--no-new-privs", "--bounding-set"]);
                command.arg(bounding_set(REMOTE_UNIT)).arg("--");
                command.arg(&kit.agentrund);
                command
            }
            Launch::Root(trusts) => {
                let mut command = Command::new(&kit.agentrund);
                command.envs(trusts.map(|ca| ("SSL_CERT_FILE", ca)));
                command
            }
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

    /// Sends it a signal.
    pub fn signal(&self, signal: rustix::process::Signal) -> Result<(), String> {
        let pid = i32::try_from(self.pid()).map_err(|e| e.to_string())?;
        rustix::process::Pid::from_raw(pid)
            .ok_or("no process")
            .and_then(|pid| {
                rustix::process::kill_process(pid, signal).map_err(|_| "it takes no signal")
            })
            .map_err(|why| format!("signal `agentrund {}`: {why}", self.what))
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
        // A pause of the disks alone passes the same points.
        ("checkpoint" | "checkpoint_disks", true) => "P2",
        ("checkpoint" | "checkpoint_disks", false) => "P3",
        // A held capture (a running handoff's) passes the pause's return point too.
        ("checkpoint_held", false) => "P3",
        ("snapshot", true) => "S1",
        ("snapshot", false) => "S2",
        ("kill", true) => "K1",
        ("restore", true) => "RS2",
        // A restart's adoption of a discovered VMM, in its inventory.
        ("adopt", true) => "AD1",
        _ => return None,
    })
}

/// Whether a control process reaches kill point `name` while it starts: it is armed before the
/// process runs.
pub fn reached_at_start(name: &str) -> bool {
    name == "AD1"
}

fn readelf(what: &str, file: &Path) -> Result<String, String> {
    let output = Command::new("readelf")
        .args([what, "-W"])
        .arg(file)
        .output()
        .map_err(|e| format!("readelf {}: {e}", file.display()))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The ID that the linker gave the build of `file`, which both parts of a split program have.
fn build_id(file: &Path) -> Result<String, String> {
    readelf("-n", file)?
        .lines()
        .find_map(|line| line.split_once("Build ID:"))
        .map(|(_, id)| id.trim().to_owned())
        .ok_or_else(|| format!("{} has no build ID", file.display()))
}

/// The file that names the functions of `binary`: itself, or `<binary>.debug` beside it, which
/// holds the symbols that were taken off a release program. A debugger takes them from there too.
pub(crate) fn symbols_of(binary: &Path) -> Result<PathBuf, String> {
    if readelf("-S", binary)?.contains(" .symtab ") {
        return Ok(binary.to_path_buf());
    }
    let mut kept = binary.as_os_str().to_owned();
    kept.push(".debug");
    let kept = PathBuf::from(kept);
    if !kept.is_file() {
        return Err(format!(
            "{} was stripped of its symbols, and no {} holds them (scripts/keep-symbols.sh)",
            binary.display(),
            kept.display()
        ));
    }
    let (of_binary, of_kept) = (build_id(binary)?, build_id(&kept)?);
    if of_binary != of_kept {
        return Err(format!(
            "{} holds the symbols of another build than {}",
            kept.display(),
            binary.display()
        ));
    }
    Ok(kept)
}

/// Why no kill point can be armed in the run's nodes, probed once: a debugger finds the function
/// of one by its symbol, which the node's binary carries or the file beside it. None where one of
/// them does, and on the simulated backend.
pub fn kill_points_unarmable() -> Option<String> {
    static PROBED: OnceLock<Option<String>> = OnceLock::new();
    PROBED
        .get_or_init(|| {
            if !is_real() {
                return None;
            }
            let binary = match kit() {
                Ok(kit) => kit.agentrund.clone(),
                Err(error) => return Some(format!("{NEEDS_KILL_POINTS}{error}")),
            };
            // The mangled path of the kill points' module.
            const MARK: &[u8] = b"13agentrun_node2kp";
            let symbols = match symbols_of(&binary) {
                Ok(symbols) => symbols,
                Err(why) => return Some(format!("{NEEDS_KILL_POINTS}{why}")),
            };
            match std::fs::read(&symbols) {
                Ok(bytes) if bytes.windows(MARK.len()).any(|w| w == MARK) => None,
                Ok(_) => Some(format!(
                    "{NEEDS_KILL_POINTS}{} names no kill point",
                    symbols.display()
                )),
                Err(error) => Some(format!(
                    "{NEEDS_KILL_POINTS}{} is not readable: {error}",
                    symbols.display()
                )),
            }
        })
        .clone()
}

#[derive(Debug, Default)]
struct Held {
    armed: bool,
    held: bool,
    ended: bool,
    /// The breakpoint's address, as gdb printed it.
    address: Option<u64>,
}

/// A kill point's debugger, ended with the last handle of its kill point: `SIGTERM`, on which
/// gdb detaches and takes its breakpoint out, and a `SIGKILL` only after 10 s.
#[derive(Debug, Default)]
struct Debugger {
    gdb: Mutex<Option<Child>>,
    /// The process debugged and the breakpoint's address there.
    target: Mutex<Option<(u32, Arc<HeldSignal>)>>,
}

/// How long a debugger may take to set its breakpoint: a scenario that arms two still has the time
/// to say which did not.
const ARMED_WITHIN: Duration = Duration::from_secs(60);

/// A kill point's held state and the condition its waiters sleep on.
type HeldSignal = (Mutex<Held>, Condvar);

impl Debugger {
    /// Ends the debugger and checks the process it leaves: one that still runs is traced by no
    /// one and holds no trap at the breakpoint's address.
    fn end(&self) -> Result<(), String> {
        let Some(mut gdb) = self.gdb.lock().take() else {
            return Ok(());
        };
        if gdb.try_wait().ok().flatten().is_none() {
            if let Some(pid) = rustix::process::Pid::from_raw(gdb.id() as i32) {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while gdb.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if gdb.try_wait().ok().flatten().is_none() {
                let _ = gdb.kill();
            }
        }
        let _ = gdb.wait();
        let Some((pid, state)) = self.target.lock().take() else {
            return Ok(());
        };
        let address = state.0.lock().address;
        left_clean(pid, address)
    }
}

impl Drop for Debugger {
    fn drop(&mut self) {
        if let Err(error) = self.end() {
            eprintln!("a kill point's debugger left its process unclean: {error}");
        }
    }
}

/// The threads of process `pid` by their state and, where one sleeps in the kernel, by where: a
/// debugger waits for a thread in state `D` before it says anything.
fn threads_of(pid: u32) -> String {
    let mut counted = std::collections::BTreeMap::<String, usize>::new();
    for task in std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let read = |name: &str| std::fs::read_to_string(task.path().join(name)).unwrap_or_default();
        let status = read("status");
        let state = status.lines().find_map(|line| line.strip_prefix("State:"));
        let at = format!("{} at {}", state.unwrap_or("gone").trim(), read("wchan"));
        *counted.entry(at).or_default() += 1;
    }
    let said = counted.iter().map(|(at, n)| format!("{n} {at}"));
    said.collect::<Vec<_>>().join(", ")
}

/// Whether process `pid`, where it still runs, is traced by no one and holds no trap (`int3`)
/// at `address`. A zombie or a process gone has no memory to read and passes.
fn left_clean(pid: u32, address: Option<u64>) -> Result<(), String> {
    let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/status")) else {
        return Ok(());
    };
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    if field("State:").starts_with('Z') || field("State:").starts_with('X') {
        return Ok(());
    }
    let tracer = field("TracerPid:");
    if tracer != "0" {
        return Err(format!("process {pid} is still traced by {tracer}"));
    }
    let Some(address) = address else {
        return Ok(());
    };
    let Ok(memory) = std::fs::File::open(format!("/proc/{pid}/mem")) else {
        return Ok(());
    };
    let mut byte = [0u8; 1];
    match std::os::unix::fs::FileExt::read_at(&memory, &mut byte, address) {
        Ok(1) if byte[0] == 0xcc => Err(format!(
            "process {pid} still holds a trap at 0x{address:x}: it dies of SIGTRAP when a thread reaches it"
        )),
        _ => Ok(()),
    }
}

/// A kill point armed in a control process: a debugger attached to it, a breakpoint on the kill
/// point's function; when a thread reaches it the debugger kills the process there, as a
/// `SIGKILL` at that boundary would. Its clones watch one debugger.
#[derive(Clone, Debug)]
pub struct KillPoint {
    name: &'static str,
    /// The function the breakpoint is set on.
    symbol: String,
    /// What the debugger does once a thread reaches it.
    there: There,
    state: Arc<HeldSignal>,
    gdb: Arc<Debugger>,
}

/// What a debugger does to the process whose thread reached its breakpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum There {
    /// It kills it.
    Kill,
    /// It stops it, as a `SIGSTOP` does, and lets go of it.
    Hold,
}

impl KillPoint {
    /// Kill point `name`, armed in no process yet.
    fn new(name: &'static str) -> KillPoint {
        KillPoint {
            name,
            symbol: kill_point_symbol(name),
            there: There::Kill,
            state: Arc::default(),
            gdb: Arc::default(),
        }
    }

    /// Arms kill point `name` in running process `pid`; answers once the breakpoint is set and
    /// the process runs again.
    pub fn arm(pid: u32, name: &'static str, log: &Path) -> Result<KillPoint, String> {
        if let Some(why) = kill_points_unarmable() {
            return Err(why);
        }
        let point = KillPoint::new(name);
        point.attach(pid, log, false)?;
        Ok(point)
    }

    /// Arms a breakpoint named `name` at any function `symbol` of running process `pid` (a
    /// VMM's or a remote process's, which have no kill point of their own): the process dies
    /// when a thread reaches it.
    pub fn arm_at(
        pid: u32,
        name: &'static str,
        symbol: &str,
        log: &Path,
    ) -> Result<KillPoint, String> {
        let mut point = KillPoint::new(name);
        point.symbol = symbol.to_owned();
        point.attach(pid, log, false)?;
        Ok(point)
    }

    /// Takes the breakpoint out and ends the debugger, answering whether the process it leaves
    /// runs clean: traced by no one, with no trap left at the point.
    pub fn disarm(&self) -> Result<(), String> {
        self.gdb.end()
    }

    /// Attaches the debugger to process `pid` with the breakpoint set, and lets the process go
    /// on: a running process with `continue`; a process its launcher stopped before its `exec`
    /// (`stopped`) with `SIGCONT`, the breakpoint pending until the `exec` loads the daemon.
    fn attach(&self, pid: u32, log: &Path, stopped: bool) -> Result<(), String> {
        let name = self.name;
        let symbol = self.symbol.clone();
        let mut command = Command::new("gdb");
        command
            .args(["-nx", "-batch", "-p", &pid.to_string()])
            .args(["-ex", "set pagination off"])
            .args(["-ex", "set confirm off"])
            .args(["-ex", "handle all nostop noprint pass"]);
        if stopped {
            // The launcher's own stop is not passed on: the process would stop again.
            command
                .args(["-ex", "handle SIGSTOP nostop noprint nopass"])
                .args(["-ex", "set breakpoint pending on"]);
        }
        command.args(["-ex", &format!("break {symbol}")]).args([
            "-ex",
            if stopped {
                "signal SIGCONT"
            } else {
                "continue"
            },
        ]);
        match self.there {
            There::Kill => command.args(["-ex", "kill"]),
            // The signal waits for the debugger, and stops the process once it is let go.
            There::Hold => command
                .args(["-ex", &format!("shell kill -STOP {pid}")])
                .args(["-ex", "detach"]),
        };
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("start gdb: {e}"))?;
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
            let state = Arc::clone(&self.state);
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
                    // gdb prints the breakpoint's address once it is set (or that it is pending
                    // until the daemon's binary loads), then continues the process (a batch run
                    // does not always say `Continuing.`).
                    if let Some(rest) = line.strip_prefix("Breakpoint 1 at 0x") {
                        let hex: String =
                            rest.chars().take_while(char::is_ascii_hexdigit).collect();
                        held.address = u64::from_str_radix(&hex, 16).ok();
                    }
                    if line.starts_with("Breakpoint 1 at")
                        || (line.starts_with("Breakpoint 1 (") && line.contains("pending"))
                        || line.starts_with("Continuing")
                    {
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
        *self.gdb.gdb.lock() = Some(child);
        *self.gdb.target.lock() = Some((pid, Arc::clone(&self.state)));
        let armed = {
            let (held, changed) = &*self.state;
            let deadline = Instant::now() + ARMED_WITHIN;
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
            Ok(())
        } else {
            Err(format!(
                "the debugger did not arm {name} ({symbol}) in process {pid}, whose threads are {}",
                threads_of(pid)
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

/// A process held at a function (`SIGSTOP`), so that others go on while it stands there. It goes on
/// once this is released or dropped.
#[derive(Debug)]
pub struct Hold {
    point: KillPoint,
    pid: u32,
}

impl Hold {
    /// Arms the hold of running process `pid` at its function `symbol`.
    pub fn arm(pid: u32, name: &'static str, symbol: &str, log: &Path) -> Result<Hold, String> {
        if let Some(why) = kill_points_unarmable() {
            return Err(why);
        }
        let mut point = KillPoint::new(name);
        point.symbol = symbol.to_owned();
        point.there = There::Hold;
        point.attach(pid, log, false)?;
        Ok(Hold { point, pid })
    }

    /// Waits until a thread reached the function, and the process stands still.
    pub fn wait_held(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        if !self.point.wait_held(timeout) {
            return false;
        }
        let status = format!("/proc/{}/status", self.pid);
        loop {
            let stopped = std::fs::read_to_string(&status)
                .is_ok_and(|text| text.contains("\nState:\tT (stopped)"));
            if stopped || Instant::now() > deadline {
                return stopped;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Lets the process go on.
    pub fn release(&self) {
        if let Some(pid) = rustix::process::Pid::from_raw(self.pid.cast_signed()) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::CONT);
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.release();
    }
}

/// A restart's adoption held: the node's VMMs stopped (`SIGSTOP`), so a restarted control
/// process's adoption waits on each one's API socket until the release continues them
/// (`SIGCONT`). An adoption waits one control request (2 s on Firecracker, 10 s on Cloud
/// Hypervisor) before it refuses the VMM, so a hold is released at once once its probe answered.
#[derive(Debug)]
pub struct VmmHold {
    leaves: Vec<PathBuf>,
    api: std::net::SocketAddr,
    released: AtomicBool,
}

impl VmmHold {
    /// Waits until the restarted control process listens: it takes inventory, which ends only
    /// once its adoption of the held VMMs answered.
    pub fn wait_held(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if std::net::TcpStream::connect_timeout(&self.api, Duration::from_millis(200)).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Continues the held VMMs.
    pub fn release(&self) {
        if !self.released.swap(true, Ordering::SeqCst) {
            for leaf in &self.leaves {
                signal(&procs(leaf), rustix::process::Signal::CONT);
            }
        }
    }
}

impl Drop for VmmHold {
    fn drop(&mut self) {
        self.release();
    }
}

/// A real node's host: its cgroup tree, whose leaves hold its VMMs, and its control process.
#[derive(Debug)]
pub struct RealHost {
    /// The node's group under the cgroup mount.
    pub cgroup: PathBuf,
    /// The node's system directory, under which each VMM's run directory lies.
    pub system_dir: PathBuf,
    /// The running control process's ID (0 while none runs).
    pub control: AtomicU32,
    /// Where the debugger's output goes.
    pub log: PathBuf,
    /// The node's control API.
    pub api: std::net::SocketAddr,
    /// The kill point the next control process this host starts arms before it runs.
    at_start: Mutex<Option<KillPoint>>,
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

/// `SIGKILL`s every process this one started that still runs: at the run's end, the processes
/// of a scenario that never answered, which would hold their slot's names past the run.
#[cfg(target_os = "linux")]
pub fn kill_children() {
    let me = std::process::id();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<i32>().ok())
        else {
            continue;
        };
        let stat = std::fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        // The fields after the command's closing parenthesis: the state, then the parent.
        let parent = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|field| field.parse::<u32>().ok());
        if parent == Some(me) {
            signal(&[pid], rustix::process::Signal::KILL);
        }
    }
}

/// `SIGKILL`s every process this one started that still runs: a real backend runs on Linux
/// only, so elsewhere there is none to find.
#[cfg(not(target_os = "linux"))]
pub fn kill_children() {}

/// The processes this one started that still run with `root` in their command line: a node's
/// own, each started with its node file under its directory.
#[cfg(target_os = "linux")]
fn children_naming(root: &Path) -> Vec<i32> {
    let me = std::process::id();
    // Its node file, under the directory: no other node's directory has this one as a prefix.
    let root = format!("{}/", root.display());
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse::<i32>().ok()?;
            let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
            // The fields after the command's closing parenthesis: the state, then the parent.
            let parent = stat
                .rsplit_once(')')
                .and_then(|(_, rest)| rest.split_whitespace().nth(1))
                .and_then(|field| field.parse::<u32>().ok())?;
            // A zombie's command line is empty: it runs no more.
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            (parent == me && String::from_utf8_lossy(&line).contains(&root)).then_some(pid)
        })
        .collect()
}

/// `SIGKILL`s the processes of the node whose directory is `root`, and waits up to 10 s until none
/// runs.
#[cfg(target_os = "linux")]
pub fn kill_children_of(root: &Path) {
    let pids = children_naming(root);
    signal(&pids, rustix::process::Signal::KILL);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !children_naming(root).is_empty() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A real backend runs on Linux only: elsewhere a node has no process to kill.
#[cfg(not(target_os = "linux"))]
pub fn kill_children_of(_root: &Path) {}

/// How many processes of the node whose directory is `root` still run.
#[cfg(target_os = "linux")]
pub fn children_of(root: &Path) -> usize {
    children_naming(root).len()
}

/// A real backend runs on Linux only: elsewhere a node has no process.
#[cfg(not(target_os = "linux"))]
pub fn children_of(_root: &Path) -> usize {
    0
}

/// The cgroup of the node of `node_id` over `system_dir`.
pub fn group_of(node_id: &str, system_dir: &Path) -> PathBuf {
    Path::new("/sys/fs/cgroup").join(agentrun_vmm_driver::jail::cgroup::node_group_name(
        node_id, system_dir,
    ))
}

/// Kills every process of a node's cgroup tree and removes the tree.
pub fn remove_group(cgroup: &Path) {
    if !cgroup.exists() {
        return;
    }
    let _ = std::fs::write(cgroup.join("cgroup.kill"), "1");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && holds_procs(cgroup) {
        std::thread::sleep(Duration::from_millis(50));
    }
    remove_tree(cgroup);
}

/// Whether a group or any group under it holds a process.
fn holds_procs(dir: &Path) -> bool {
    !procs(dir).is_empty()
        || std::fs::read_dir(dir).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().is_dir() && holds_procs(&entry.path()))
        })
}

impl RealHost {
    /// The host of a node of `node_id` over `system_dir`, its control API at `api`.
    pub fn new(
        node_id: &str,
        system_dir: &Path,
        log: &Path,
        api: std::net::SocketAddr,
    ) -> RealHost {
        RealHost {
            cgroup: group_of(node_id, system_dir),
            system_dir: system_dir.to_path_buf(),
            control: AtomicU32::new(0),
            log: log.to_path_buf(),
            api,
            at_start: Mutex::new(None),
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

    /// Every VMM process of the node, stocked ones too: the leaves that hold a process.
    pub fn vmm_processes(&self) -> Vec<BackendId> {
        self.leaves()
            .into_iter()
            .filter(|(_, path)| !procs(path).is_empty())
            .filter_map(|(name, _)| BackendId::parse(&name).ok())
            .collect()
    }

    /// The VMMs that run a VM: the leaves that hold a process, less the stock's. A stocked VMM's
    /// run directory keeps its pool marker until a start claims it; a VMM the stock is still
    /// building has neither the marker nor an owner manifest, and its directory changed within
    /// two seconds (a VMM a failed start left behind ages past them and is counted).
    pub fn live(&self) -> Vec<BackendId> {
        self.vmm_processes()
            .into_iter()
            .filter(|backend| hosts_a_vm(&self.system_dir, *backend, SystemTime::now()))
            .collect()
    }

    /// The stock of empty VMMs: how many VMM processes run no VM, and the memory their cgroup
    /// leaves are charged, in bytes.
    pub fn stock(&self) -> (usize, u64) {
        let now = SystemTime::now();
        let stocked: Vec<BackendId> = self
            .vmm_processes()
            .into_iter()
            .filter(|backend| !hosts_a_vm(&self.system_dir, *backend, now))
            .collect();
        let bytes = stocked
            .iter()
            .filter_map(|vmm| {
                std::fs::read_to_string(self.leaf(*vmm).join("memory.current"))
                    .ok()?
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .sum();
        (stocked.len(), bytes)
    }

    /// The VMM's cgroup leaf: `<cgroup>/vms/<backend_id>`.
    pub fn leaf(&self, vmm: BackendId) -> PathBuf {
        self.cgroup.join("vms").join(vmm.to_string())
    }

    /// The processes of the VMM's leaf.
    pub fn leaf_procs(&self, vmm: BackendId) -> Vec<i32> {
        procs(&self.leaf(vmm))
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

    /// `SIGKILL`s every VMM, stocked ones too so none outlives its node, and waits at most
    /// `bound` for their leaves to empty.
    pub fn end_vmms(&self, bound: Duration) {
        for vmm in self.vmm_processes() {
            self.crash(vmm);
        }
        let deadline = Instant::now() + bound;
        while Instant::now() < deadline && !self.vmm_processes().is_empty() {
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

    /// Kill point `name`, to be armed in the next control process this host starts, before it
    /// runs: a point the process reaches while it starts.
    pub fn kill_point_at_start(&self, name: &'static str) -> KillPoint {
        let point = KillPoint::new(name);
        *self.at_start.lock() = Some(point.clone());
        point
    }

    /// The kill point the next start arms, taken by that start.
    pub fn take_kill_point_at_start(&self) -> Option<KillPoint> {
        self.at_start.lock().take()
    }

    /// Arms `point` in control process `pid`, which its launcher stopped before its `exec`, and
    /// lets it run.
    pub fn arm_at_start(&self, point: &KillPoint, pid: u32) -> Result<(), String> {
        let status = Path::new("/proc").join(pid.to_string()).join("status");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !std::fs::read_to_string(&status).is_ok_and(|text| text.contains("\nState:\tT")) {
            if Instant::now() > deadline {
                return Err(format!("the launcher {pid} did not stop before its exec"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        point.attach(pid, &self.log, true)
    }

    /// Holds a restart's adoption: every VMM of the node stopped until the hold's release.
    pub fn hold_vmms(&self) -> VmmHold {
        let leaves: Vec<PathBuf> = self
            .leaves()
            .into_iter()
            .map(|(_, path)| path)
            .filter(|path| !procs(path).is_empty())
            .collect();
        for leaf in &leaves {
            signal(&procs(leaf), rustix::process::Signal::STOP);
        }
        VmmHold {
            leaves,
            api: self.api,
            released: AtomicBool::new(false),
        }
    }

    /// Kills every process of the node's tree and removes the tree.
    pub fn remove(&self) {
        remove_group(&self.cgroup);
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
