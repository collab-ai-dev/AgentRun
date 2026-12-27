//! `agentrund --setup-host`, run once as root: it makes the host fit the node file and never
//! lowers a limit. It raises the kernel limits the node needs and installs the files that keep
//! them after a reboot, the ublk device limit, the files that keep networkd and udev's programs
//! off the node's links and disks, the VMMs' group on `/dev/userfaultfd`, the node's accounts,
//! and KVM's `nx_huge_pages=never` only where the CPU reports that iTLB multihit cannot occur.
//!
//! It does not raise the thread and descriptor limits: a node that needs more than the host
//! allows refuses to start and names the limit.
//!
//! [`plan`] is pure: the host's state in, the changes out. [`apply`] carries a plan out under a
//! root directory (`/` on a host; a temporary tree in a test, where no program runs).

use std::fmt;
use std::path::{Path, PathBuf};

use agentrun_node_config::{GuestProfile, NodeConfiguration};

use crate::error::{DaemonError, Result};

/// The sysctl file installed for the next boot.
pub const SYSCTL_FILE: &str = "/etc/sysctl.d/90-agentrun.conf";
/// The ublk module's options.
pub const UBLK_MODPROBE_FILE: &str = "/etc/modprobe.d/agentrun-ublk.conf";
/// KVM's options, installed only on a CPU iTLB multihit does not reach.
pub const KVM_MODPROBE_FILE: &str = "/etc/modprobe.d/agentrun-kvm.conf";
/// The networkd file that leaves the uplink's root end alone.
pub const NETWORKD_FILE: &str = "/etc/systemd/network/10-agentrun-uplink.network";
/// The udev rules.
pub const UDEV_FILE: &str = "/etc/udev/rules.d/59-agentrun.rules";
/// The node's accounts.
pub const SYSUSERS_FILE: &str = "/etc/sysusers.d/agentrun.conf";

/// The ublk module's options: the device limit.
pub const UBLK_MODPROBE: &str = "\
# Installed by agentrund --setup-host: the ublk device limit. It takes effect the next time the
# module loads.
options ublk_drv ublks_max=8192
";

/// KVM's options: no per-VM NX huge page recovery thread.
pub const KVM_MODPROBE: &str = "\
# Installed by agentrund --setup-host on a CPU that reports iTLB multihit as not affected: KVM
# builds no NX huge page recovery thread for each VM. Never install it on another CPU.
options kvm nx_huge_pages=never
";

/// The networkd file: networkd leaves every node's uplink root end alone.
pub const NETWORKD: &str = "\
# Installed by agentrund --setup-host: the uplink's root end of each node on this host belongs
# to the node.
[Match]
Name=av???0000000000

[Link]
Unmanaged=yes
";

/// The udev rules: for the uplink's root end of each node and every ublk disk, udev's program
/// list is final (no device unit, no NetworkManager, no storage probe or watch, the
/// device-mapper flag set); `/dev/userfaultfd` belongs to the VMMs' group.
pub const UDEV_RULES: &str = r#"# Installed by agentrund --setup-host.
# The uplink's root end of each node on this host: no device unit, no NetworkManager, no program.
SUBSYSTEM=="net", KERNEL=="av???0000000000", TAG-="systemd", ENV{NM_UNMANAGED}="1", RUN:="", OPTIONS+="nowatch"
# Every ublk disk: no device unit, no storage probe or watch, no program.
SUBSYSTEM=="block", KERNEL=="ublkb[0-9]*", TAG-="systemd", ENV{SYSTEMD_READY}="0", ENV{UDISKS_IGNORE}="1", ENV{DM_UDEV_DISABLE_OTHER_RULES_FLAG}="1", RUN:="", OPTIONS+="nowatch"
# The VMMs open userfaultfd through their group.
KERNEL=="userfaultfd", GROUP="agentrun-vmm", MODE="0660"
"#;

/// The node's accounts: the network account, the build's account and the VMMs' group.
pub const SYSUSERS: &str = "\
# Installed by agentrund --setup-host: the network process and the egress workers run as
# agentrun-net; the children that read a tenant's archive or a guest's disk run as agentrun-build;
# every VMM account is a member of agentrun-vmm.
g agentrun-vmm -
u agentrun-net - \"AgentRun network process\" - -
u agentrun-build - \"AgentRun builds\" - -
";

/// A kernel limit the node needs, and its least value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// The sysctl's key.
    pub key: &'static str,
    /// The least value.
    pub least: u64,
}

const fn limit(key: &'static str, least: u64) -> Limit {
    Limit { key, least }
}

/// The kernel limits of every node: memory layers map many runs, the hub keeps one neighbour
/// entry per guest address, every listener asks for a backlog of 4,096, and a connection to an
/// origin for a receive buffer of 4 MiB, which the kernel cuts to its limit without an error.
pub const LIMITS: &[Limit] = &[
    limit("vm.max_map_count", 1_048_576),
    limit("net.ipv4.neigh.default.gc_thresh1", 4_096),
    limit("net.ipv4.neigh.default.gc_thresh2", 16_384),
    limit("net.ipv4.neigh.default.gc_thresh3", 32_768),
    limit("net.ipv6.neigh.default.gc_thresh1", 4_096),
    limit("net.ipv6.neigh.default.gc_thresh2", 65_536),
    limit("net.ipv6.neigh.default.gc_thresh3", 131_072),
    limit("net.core.somaxconn", 4_096),
    limit("net.core.rmem_max", 4_194_304),
];

/// The neighbour entries the host keeps of its own, per family, beside the slot stock's.
pub const HOST_NEIGHBOURS: u64 = 1_024;

/// The limits `configuration` needs: [`LIMITS`] of the profile's families, each hard neighbour
/// limit raised to hold the host's own entries and the whole slot stock.
pub fn limits(configuration: &NodeConfiguration) -> Vec<Limit> {
    let profile = configuration.network.native.guest_profile;
    let stock = HOST_NEIGHBOURS + u64::from(configuration.pool.slot.high_watermark);
    LIMITS
        .iter()
        .filter_map(|limit| {
            let family = if limit.key.starts_with("net.ipv4.neigh") {
                Some(profile != GuestProfile::Ipv6Only)
            } else if limit.key.starts_with("net.ipv6.neigh") {
                Some(profile != GuestProfile::Ipv4Only)
            } else {
                None
            };
            match family {
                // A family the profile does not carry needs nothing.
                Some(false) => None,
                Some(true) if limit.key.ends_with("gc_thresh3") => Some(Limit {
                    least: limit.least.max(stock),
                    ..*limit
                }),
                _ => Some(*limit),
            }
        })
        .collect()
}

/// The host as setup finds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostState {
    /// Each limit's value now; `None` where it cannot be read.
    pub sysctls: Vec<(&'static str, Option<u64>)>,
    /// Whether networkd is installed.
    pub networkd: bool,
    /// What the CPU reports of iTLB multihit; `None` where the kernel does not say.
    pub itlb_multihit: Option<String>,
}

impl HostState {
    /// A limit's value now.
    pub fn value(&self, key: &str) -> Option<u64> {
        self.sysctls
            .iter()
            .find(|(held, _)| *held == key)
            .and_then(|(_, value)| *value)
    }

    /// Reads the host under `root`.
    pub fn read(root: &Path) -> HostState {
        let sysctls = LIMITS
            .iter()
            .map(|limit| {
                let value = std::fs::read_to_string(under(root, &sysctl_path(limit.key)))
                    .ok()
                    .and_then(|text| text.trim().parse().ok());
                (limit.key, value)
            })
            .collect();
        let networkd = [
            "/usr/lib/systemd/systemd-networkd",
            "/lib/systemd/systemd-networkd",
        ]
        .iter()
        .any(|path| under(root, Path::new(path)).exists());
        let itlb_multihit = std::fs::read_to_string(under(
            root,
            Path::new("/sys/devices/system/cpu/vulnerabilities/itlb_multihit"),
        ))
        .ok()
        .map(|text| text.trim().to_owned());
        HostState {
            sysctls,
            networkd,
            itlb_multihit,
        }
    }
}

/// The file of a sysctl under `/proc/sys`.
pub fn sysctl_path(key: &str) -> PathBuf {
    Path::new("/proc/sys").join(key.replace('.', "/"))
}

fn under(root: &Path, path: &Path) -> PathBuf {
    root.join(path.strip_prefix("/").unwrap_or(path))
}

/// One change setup makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Raise a kernel limit from `from` to `to`.
    Raise {
        /// The sysctl.
        key: &'static str,
        /// Its value now; `None` where it could not be read.
        from: Option<u64>,
        /// Its value after.
        to: u64,
    },
    /// Install a file (mode 0644).
    Install {
        /// Where.
        path: PathBuf,
        /// What.
        content: String,
    },
    /// Run a program.
    Run {
        /// The program.
        program: &'static str,
        /// Its arguments.
        args: Vec<String>,
    },
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Change::Raise { key, from, to } => match from {
                Some(from) => write!(f, "raise {key} from {from} to {to}"),
                None => write!(f, "set {key} to {to}"),
            },
            Change::Install { path, .. } => write!(f, "install {}", path.display()),
            Change::Run { program, args } => write!(f, "run {program} {}", args.join(" ")),
        }
    }
}

/// What setup will do, and what it leaves and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The changes, in order.
    pub changes: Vec<Change>,
    /// What it leaves as it is, and why.
    pub kept: Vec<String>,
}

/// The sysctl file for the next boot: each limit at the larger of what the host holds now and
/// what the node needs, so a reboot never lowers one.
pub fn sysctl_file(values: &[(&str, u64)]) -> String {
    let mut text = String::from(
        "# Installed by agentrund --setup-host: the kernel limits the node needs. A value is never\n\
         # lower than what the host held when it was installed.\n",
    );
    for (key, value) in values {
        text.push_str(&format!("{key} = {value}\n"));
    }
    text
}

/// Whether the CPU's report says iTLB multihit cannot occur.
pub fn itlb_multihit_impossible(report: Option<&str>) -> bool {
    report.is_some_and(|text| text.trim() == "Not affected")
}

/// The changes `configuration` needs of `host`.
pub fn plan(configuration: &NodeConfiguration, host: &HostState) -> Plan {
    let mut plan = Plan::default();
    let mut file = Vec::new();
    for limit in limits(configuration) {
        let now = host.value(limit.key);
        file.push((
            limit.key,
            now.map_or(limit.least, |now| now.max(limit.least)),
        ));
        match now {
            Some(now) if now >= limit.least => plan
                .kept
                .push(format!("{} is {now}, at least {}", limit.key, limit.least)),
            from => plan.changes.push(Change::Raise {
                key: limit.key,
                from,
                to: limit.least,
            }),
        }
    }
    let install = |path: &str, content: &str| Change::Install {
        path: PathBuf::from(path),
        content: content.to_owned(),
    };
    plan.changes.push(install(SYSCTL_FILE, &sysctl_file(&file)));
    plan.changes
        .push(install(UBLK_MODPROBE_FILE, UBLK_MODPROBE));
    if host.networkd {
        plan.changes.push(install(NETWORKD_FILE, NETWORKD));
    } else {
        plan.kept.push("networkd is not installed".to_owned());
    }
    plan.changes.push(install(SYSUSERS_FILE, SYSUSERS));
    plan.changes.push(Change::Run {
        program: "systemd-sysusers",
        args: vec![SYSUSERS_FILE.to_owned()],
    });
    plan.changes.push(install(UDEV_FILE, UDEV_RULES));
    plan.changes.push(Change::Run {
        program: "udevadm",
        args: vec!["control".to_owned(), "--reload".to_owned()],
    });
    plan.changes.push(Change::Run {
        program: "udevadm",
        args: vec![
            "trigger".to_owned(),
            "--action=change".to_owned(),
            "/dev/userfaultfd".to_owned(),
        ],
    });
    if itlb_multihit_impossible(host.itlb_multihit.as_deref()) {
        plan.changes.push(install(KVM_MODPROBE_FILE, KVM_MODPROBE));
    } else {
        plan.kept.push(format!(
            "KVM keeps its NX huge page recovery: the CPU reports iTLB multihit as {:?}",
            host.itlb_multihit.as_deref().unwrap_or("unknown")
        ));
    }
    plan
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The changes made.
    pub made: Vec<String>,
    /// The changes left: a limit the host raised meanwhile, a program not run under a test root.
    pub left: Vec<String>,
}

/// Carries `plan` out under `root`. A limit is written only where it is still below its value
/// (never lowered); a file is written whole and renamed into place; a program runs only where
/// `root` is `/`.
pub fn apply(plan: &Plan, root: &Path) -> Result<Applied> {
    let mut applied = Applied::default();
    let host = root == Path::new("/");
    for change in &plan.changes {
        match change {
            Change::Raise { key, to, .. } => {
                let path = under(root, &sysctl_path(key));
                let now = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.trim().parse::<u64>().ok());
                if now.is_some_and(|now| now >= *to) {
                    applied
                        .left
                        .push(format!("{key} is already {}", now.unwrap_or(*to)));
                    continue;
                }
                std::fs::write(&path, format!("{to}\n"))
                    .map_err(|error| DaemonError::io(format!("raise {key} in"), &path, error))?;
            }
            Change::Install { path, content } => install(&under(root, path), content)?,
            Change::Run { program, args } => {
                if !host {
                    applied.left.push(change.to_string());
                    continue;
                }
                let mut command = std::process::Command::new(program);
                command.args(args);
                let status = crate::systemd::without_inherited(&mut command)
                    .status()
                    .map_err(|error| DaemonError::io("run", *program, error))?;
                if !status.success() {
                    return Err(DaemonError::refused(format!("{change} answered {status}")));
                }
            }
        }
        applied.made.push(change.to_string());
    }
    Ok(applied)
}

fn install(path: &Path, content: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = path
        .parent()
        .ok_or_else(|| DaemonError::refused(format!("{} has no directory", path.display())))?;
    std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    let staged = dir.join(format!(
        ".{}.agentrun",
        path.file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    ));
    std::fs::write(&staged, content).map_err(|error| DaemonError::io("write", &staged, error))?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o644))
        .map_err(|error| DaemonError::io("set the mode of", &staged, error))?;
    std::fs::rename(&staged, path).map_err(|error| DaemonError::io("install", path, error))
}

/// `agentrund --setup-host` on this host: Linux only, as root.
pub fn setup_host(configuration: &NodeConfiguration) -> Result<Applied> {
    if !cfg!(target_os = "linux") {
        return Err(crate::error::UnsupportedSnafu {
            what: "--setup-host",
        }
        .build());
    }
    if !rustix::process::geteuid().is_root() {
        return Err(DaemonError::refused("--setup-host runs as root"));
    }
    let root = Path::new("/");
    let plan = plan(configuration, &HostState::read(root));
    for kept in &plan.kept {
        tracing::info!("{kept}");
    }
    apply(&plan, root)
}

#[cfg(test)]
#[path = "setup.test.rs"]
mod tests;
