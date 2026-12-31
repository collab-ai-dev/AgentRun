//! `agentrund --setup-host`, run once as root: it makes the host fit the node file and never
//! lowers a limit. It sets the kernel limits the node needs and installs the files that keep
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
/// The setting of KVM's huge page recovery, where KVM is there.
const NX_HUGE_PAGES: &str = "/sys/module/kvm/parameters/nx_huge_pages";
/// Only a module that was loaded has a state: one built into the kernel has none.
const KVM_INITSTATE: &str = "/sys/module/kvm/initstate";
/// The value that builds no recovery thread. A kernel that took it keeps it until KVM is loaded
/// again.
const NX_NEVER: &str = "never";
/// The networkd file that leaves the uplink's root end alone.
pub const NETWORKD_FILE: &str = "/etc/systemd/network/10-agentrun-uplink.network";
/// The udev rules.
pub const UDEV_FILE: &str = "/etc/udev/rules.d/59-agentrun.rules";
/// The node's accounts.
pub const SYSUSERS_FILE: &str = "/etc/sysusers.d/agentrun.conf";
/// The modules loaded at boot, before the sysctl files are applied.
pub const MODULES_FILE: &str = "/etc/modules-load.d/agentrun.conf";

/// The modules loaded at boot: a setting of a module that is not loaded cannot be applied.
pub const MODULES: &str = "\
# Installed by agentrund --setup-host: connection tracking is loaded before the sysctl files are
# applied, or its table would keep the kernel's own size.
nf_conntrack
";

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
///
/// The list's one entry is a built-in that finds nothing on such a device and starts no process:
/// a list of an empty name has udev log an error for each event. The flag for the persistent
/// storage rules keeps their content probe, a read of each new disk, from running, and the watch
/// option is final because a later stock rule sets it again. The file sorts before those rules.
pub const UDEV_RULES: &str = r#"# Installed by agentrund --setup-host.
# The uplink's root end of each node on this host: no device unit, no NetworkManager, no program.
SUBSYSTEM=="net", KERNEL=="av???0000000000", TAG-="systemd", ENV{NM_UNMANAGED}="1", RUN{builtin}:="path_id"
# Every ublk disk: no device unit, no storage probe or watch, no program.
SUBSYSTEM=="block", KERNEL=="ublkb[0-9]*", TAG-="systemd", ENV{SYSTEMD_READY}="0", ENV{UDISKS_IGNORE}="1", ENV{UDEV_DISABLE_PERSISTENT_STORAGE_RULES_FLAG}="1", ENV{DM_UDEV_DISABLE_OTHER_RULES_FLAG}="1", RUN{builtin}:="path_id", OPTIONS:="nowatch"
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

/// How a value is compared with the one the node needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// It is this or more.
    AtLeast,
    /// It is this or more, or 0, which the kernel takes as no limit at all.
    AtLeastOrNone,
    /// It is this: the value is a mode and no amount.
    Exactly,
}

/// A kernel setting the node needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limit {
    /// The sysctl's key.
    pub key: &'static str,
    /// The value.
    pub wanted: u64,
    /// How the host's own is compared with it.
    pub rule: Rule,
}

impl Limit {
    /// Whether the host's value `found` is enough.
    pub fn is_met_by(&self, found: u64) -> bool {
        match self.rule {
            Rule::AtLeast => found >= self.wanted,
            Rule::AtLeastOrNone => found == 0 || found >= self.wanted,
            Rule::Exactly => found == self.wanted,
        }
    }

    /// The value the host has after setup: its own where that is enough.
    fn settled(&self, now: Option<u64>) -> u64 {
        now.filter(|now| self.is_met_by(*now))
            .unwrap_or(self.wanted)
    }
}

const fn limit(key: &'static str, wanted: u64) -> Limit {
    Limit {
        key,
        wanted,
        rule: Rule::AtLeast,
    }
}

/// The most connections one namespace's table tracks.
pub const CONNTRACK_MAX: &str = "net.netfilter.nf_conntrack_max";

/// The entries of the connection tracking table each network slot needs.
pub const CONNTRACK_PER_SLOT: u64 = 512;

/// The most entries setup asks for. Every namespace shares one hash of 262,144 buckets: past
/// this many in each of the hub's and the root's tables the kernel drops new connections for the
/// length of a bucket, whatever the maximum says.
pub const CONNTRACK_MOST: u64 = 2_097_152;

/// The mappings one process may hold: enough for a guest of 227 GiB on Firecracker, and for one of
/// 8 GiB that reports its free memory in blocks of 16 KiB with half of them to spare.
pub const MAP_COUNT: u64 = 1_048_576;

/// The kernel limits of every node: memory layers map many runs, the hub keeps one neighbour
/// entry per guest address, every listener asks for a backlog of 4,096, and a connection to an
/// origin for a receive buffer of 4 MiB, which the kernel cuts to its limit without an error. Past
/// the most connections it tracks the kernel drops the new ones of every guest. Without
/// `tcp_tw_reuse` a closed connection keeps its port a minute, and all guests of a host together
/// open about 470 a second to one address and port.
pub const LIMITS: &[Limit] = &[
    limit("vm.max_map_count", MAP_COUNT),
    limit("net.ipv4.neigh.default.gc_thresh1", 4_096),
    limit("net.ipv4.neigh.default.gc_thresh2", 16_384),
    limit("net.ipv4.neigh.default.gc_thresh3", 32_768),
    limit("net.ipv6.neigh.default.gc_thresh1", 4_096),
    limit("net.ipv6.neigh.default.gc_thresh2", 65_536),
    limit("net.ipv6.neigh.default.gc_thresh3", 131_072),
    limit("net.core.somaxconn", 4_096),
    limit("net.core.rmem_max", 4_194_304),
    Limit {
        key: CONNTRACK_MAX,
        wanted: CONNTRACK_MOST,
        rule: Rule::AtLeastOrNone,
    },
    Limit {
        key: "net.ipv4.tcp_tw_reuse",
        wanted: 1,
        rule: Rule::Exactly,
    },
];

/// The groups whose processes may open a ping socket, as "first last". The kernel's own, "1 0", is
/// none; an egress worker without one answers no guest's ping.
pub const PING_GROUPS: &str = "net.ipv4.ping_group_range";

/// Every group: what systemd sets on the hosts it configures.
pub const EVERY_GROUP: (u64, u64) = (0, 2_147_483_647);

/// The range of groups that a line of [`PING_GROUPS`] says, where it holds one.
fn groups(text: &str) -> Option<(u64, u64)> {
    let mut ends = text.split_whitespace().map(str::parse);
    let (first, last) = (ends.next()?.ok()?, ends.next()?.ok()?);
    (first <= last).then_some((first, last))
}

/// The neighbour entries the host keeps of its own, per family, beside the slot stock's.
pub const HOST_NEIGHBOURS: u64 = 1_024;

/// The limits `configuration` needs: [`LIMITS`] of the profile's families, each hard neighbour
/// limit raised to hold the host's own entries and the whole slot stock, and the connection
/// tracking table sized by the node's slots.
pub fn limits(configuration: &NodeConfiguration) -> Vec<Limit> {
    let profile = configuration.network.native.guest_profile;
    let stock = HOST_NEIGHBOURS + u64::from(configuration.pool.slot.high_watermark);
    let tracked = configuration
        .admission
        .max_network_slots
        .saturating_mul(CONNTRACK_PER_SLOT)
        .min(CONNTRACK_MOST);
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
                    wanted: limit.wanted.max(stock),
                    ..*limit
                }),
                None if limit.key == CONNTRACK_MAX => Some(Limit {
                    wanted: tracked,
                    ..*limit
                }),
                _ => Some(*limit),
            }
        })
        .collect()
}

/// What the host's settings lack of what `configuration` needs, a line for each: the node runs
/// on it, and `--setup-host` sets it.
pub fn unmet(configuration: &NodeConfiguration, host: &HostState) -> Vec<String> {
    let pings = host.ping_groups.is_none().then(|| {
        format!(
            "{PING_GROUPS} names no group: no guest's ping is answered (agentrund --setup-host \
             sets it)"
        )
    });
    limits(configuration)
        .into_iter()
        .filter_map(|limit| {
            let found = match host.value(limit.key) {
                Some(found) if limit.is_met_by(found) => return None,
                Some(found) => format!("is {found}"),
                None => "cannot be read".to_owned(),
            };
            let wanted = match limit.rule {
                Rule::Exactly => format!("{}", limit.wanted),
                Rule::AtLeast | Rule::AtLeastOrNone => format!("at least {}", limit.wanted),
            };
            Some(format!(
                "{} {found}; this node wants {wanted} (agentrund --setup-host sets it)",
                limit.key
            ))
        })
        .chain(pings)
        .collect()
}

/// The host as setup finds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostState {
    /// Each limit's value now; `None` where it cannot be read.
    pub sysctls: Vec<(&'static str, Option<u64>)>,
    /// The groups that may open a ping socket; `None` where none may, or none can be read.
    pub ping_groups: Option<(u64, u64)>,
    /// Whether networkd is installed.
    pub networkd: bool,
    /// Whether the host loads the modules files name at boot.
    pub modules_load: bool,
    /// What the CPU reports of iTLB multihit; `None` where the kernel does not say.
    pub itlb_multihit: Option<String>,
    /// What KVM holds now.
    pub kvm: KvmState,
}

/// KVM on this host, as far as its huge page recovery goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KvmState {
    /// Its `nx_huge_pages`; `None` where KVM is not there or has no such setting.
    pub nx_huge_pages: Option<String>,
    /// KVM is part of the kernel: no module file reaches it.
    pub built_in: bool,
    /// [`KVM_MODPROBE_FILE`] is there, as a setup wrote it.
    pub our_file: bool,
}

impl KvmState {
    fn read(root: &Path) -> KvmState {
        let text = |path: &str| std::fs::read_to_string(under(root, Path::new(path))).ok();
        let nx_huge_pages = text(NX_HUGE_PAGES).map(|text| text.trim().to_owned());
        KvmState {
            built_in: nx_huge_pages.is_some() && text(KVM_INITSTATE).is_none(),
            nx_huge_pages,
            our_file: text(KVM_MODPROBE_FILE).is_some_and(|text| text == KVM_MODPROBE),
        }
    }

    fn builds_no_recovery(&self) -> bool {
        self.nx_huge_pages.as_deref() == Some(NX_NEVER)
    }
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
            ping_groups: ping_groups(root),
            networkd,
            modules_load: under(root, Path::new("/etc/modules-load.d")).is_dir(),
            itlb_multihit,
            kvm: KvmState::read(root),
        }
    }

    /// Reads this host. Connection tracking is loaded first: the setting of a module that is not
    /// loaded reads as absent, and the file for the next boot would then lower what the module
    /// starts with.
    pub fn of_this_host() -> HostState {
        #[cfg(target_os = "linux")]
        if let Err(error) = agentrun_net::sys::load_conntrack() {
            tracing::warn!(%error, "connection tracking was not loaded: the size of its table cannot be read");
        }
        HostState::read(Path::new("/"))
    }
}

fn ping_groups(root: &Path) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string(under(root, &sysctl_path(PING_GROUPS)));
    groups(&text.ok()?)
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
    /// Set a kernel limit that is not enough.
    Set {
        /// The limit, and its value after.
        limit: Limit,
        /// Its value now; `None` where it could not be read.
        from: Option<u64>,
    },
    /// Let every group open ping sockets, where none may.
    OpenPings,
    /// Install a file (mode 0644).
    Install {
        /// Where.
        path: PathBuf,
        /// What.
        content: String,
    },
    /// Remove a file that a setup installed and that does not apply here.
    Remove {
        /// Where.
        path: PathBuf,
    },
    /// Have the KVM of this boot build no huge page recovery thread.
    StopNxRecovery,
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
            Change::Set { limit, from } => match from {
                Some(from) => write!(f, "set {} from {from} to {}", limit.key, limit.wanted),
                None => write!(f, "set {} to {}", limit.key, limit.wanted),
            },
            Change::OpenPings => {
                let (first, last) = EVERY_GROUP;
                write!(f, "set {PING_GROUPS} to {first} {last}")
            }
            Change::Install { path, .. } => write!(f, "install {}", path.display()),
            Change::Remove { path } => write!(f, "remove {}", path.display()),
            Change::StopNxRecovery => write!(f, "set kvm.nx_huge_pages to {NX_NEVER}"),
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

/// The sysctl file for the next boot: each limit at what the host holds now where that is enough
/// and at what the node needs where it is not, so a reboot never lowers one. With them the groups
/// that may open a ping socket.
pub fn sysctl_file(values: &[(&str, u64)], (first, last): (u64, u64)) -> String {
    let mut text = String::from(
        "# Installed by agentrund --setup-host: the kernel limits the node needs. A limit is never\n\
         # lower than what the host held when it was installed.\n",
    );
    for (key, value) in values {
        text.push_str(&format!("{key} = {value}\n"));
    }
    text.push_str(&format!("{PING_GROUPS} = {first} {last}\n"));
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
        file.push((limit.key, limit.settled(now)));
        match now {
            Some(now) if limit.is_met_by(now) => plan.kept.push(format!(
                "{} is {now}, enough for {}",
                limit.key, limit.wanted
            )),
            from => plan.changes.push(Change::Set { limit, from }),
        }
    }
    match host.ping_groups {
        Some((first, last)) => plan.kept.push(format!(
            "{PING_GROUPS} is {first} {last}: the group of agentrun-net has to be in it"
        )),
        None => plan.changes.push(Change::OpenPings),
    }
    let slots = configuration.admission.max_network_slots;
    if slots.saturating_mul(CONNTRACK_PER_SLOT) > CONNTRACK_MOST {
        plan.kept.push(format!(
            "{CONNTRACK_MAX} is asked for no more than {CONNTRACK_MOST}: {slots} network slots want {CONNTRACK_PER_SLOT} each, which takes more hash buckets than the kernel makes by itself (nf_conntrack.hashsize), to be measured first"
        ));
    }
    let install = |path: &str, content: &str| Change::Install {
        path: PathBuf::from(path),
        content: content.to_owned(),
    };
    let pings = host.ping_groups.unwrap_or(EVERY_GROUP);
    plan.changes
        .push(install(SYSCTL_FILE, &sysctl_file(&file, pings)));
    plan.changes
        .push(install(UBLK_MODPROBE_FILE, UBLK_MODPROBE));
    if host.modules_load {
        plan.changes.push(install(MODULES_FILE, MODULES));
    } else {
        plan.kept.push(format!(
            "this host has no /etc/modules-load.d: load nf_conntrack at boot, before {SYSCTL_FILE} is applied"
        ));
    }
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
        if host.kvm.nx_huge_pages.is_some() && !host.kvm.builds_no_recovery() {
            plan.changes.push(Change::StopNxRecovery);
        }
        if host.kvm.built_in {
            plan.kept.push(format!(
                "KVM is built into this kernel: only kvm.nx_huge_pages={NX_NEVER} on the kernel's command line keeps the setting over a boot"
            ));
        } else {
            plan.changes.push(install(KVM_MODPROBE_FILE, KVM_MODPROBE));
        }
    } else {
        // A guest can stop a host whose CPU has the erratum and whose KVM does not guard it.
        if host.kvm.our_file {
            plan.changes.push(Change::Remove {
                path: PathBuf::from(KVM_MODPROBE_FILE),
            });
        }
        let reported = host.itlb_multihit.as_deref().unwrap_or("unknown");
        plan.kept.push(match host.kvm.builds_no_recovery() {
            true => format!(
                "the CPU reports iTLB multihit as {reported:?} and the loaded KVM does not guard it: a guest can stop this host until KVM is loaded again, so boot it before it carries guests"
            ),
            false => format!(
                "KVM keeps its NX huge page recovery: the CPU reports iTLB multihit as {reported:?}"
            ),
        });
    }
    plan
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The changes made.
    pub made: Vec<String>,
    /// The changes left: a limit the host set meanwhile, a program not run under a test root.
    pub left: Vec<String>,
}

/// Carries `plan` out under `root`. A limit is written only where the host's value is still not
/// enough (none is lowered); a file is written whole and renamed into place; a program runs only where
/// `root` is `/`.
pub fn apply(plan: &Plan, root: &Path) -> Result<Applied> {
    let mut applied = Applied::default();
    let host = root == Path::new("/");
    for change in &plan.changes {
        match change {
            Change::Set { limit, .. } => {
                let Limit { key, wanted, .. } = limit;
                let path = under(root, &sysctl_path(key));
                let now = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| text.trim().parse::<u64>().ok());
                if let Some(now) = now.filter(|now| limit.is_met_by(*now)) {
                    applied.left.push(format!("{key} is already {now}"));
                    continue;
                }
                std::fs::write(&path, format!("{wanted}\n"))
                    .map_err(|error| DaemonError::io(format!("set {key} in"), &path, error))?;
            }
            Change::OpenPings => {
                if let Some((first, last)) = ping_groups(root) {
                    let left = format!("{PING_GROUPS} is already {first} {last}");
                    applied.left.push(left);
                    continue;
                }
                let path = under(root, &sysctl_path(PING_GROUPS));
                let (first, last) = EVERY_GROUP;
                std::fs::write(&path, format!("{first} {last}\n")).map_err(|error| {
                    DaemonError::io(format!("set {PING_GROUPS} in"), &path, error)
                })?;
            }
            Change::Install { path, content } => install(&under(root, path), content)?,
            Change::Remove { path } => {
                let path = under(root, path);
                std::fs::remove_file(&path)
                    .map_err(|error| DaemonError::io("remove", &path, error))?;
            }
            Change::StopNxRecovery => {
                if let Err(left) = stop_nx_recovery(&under(root, Path::new(NX_HUGE_PAGES))) {
                    applied.left.push(left);
                    continue;
                }
            }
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

/// Sets the KVM of this boot; answers why it holds another value still. None of them fails a
/// setup: a node runs with the thread, each of its VMs is made more slowly.
fn stop_nx_recovery(parameter: &Path) -> std::result::Result<(), String> {
    match std::fs::write(parameter, format!("{NX_NEVER}\n")) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ResourceBusy => {
            return Err(format!(
                "kvm.nx_huge_pages is left as it is while a VM runs: {NX_NEVER} waits for the next load of KVM"
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
            return Err(format!(
                "this kernel's KVM has no nx_huge_pages={NX_NEVER}: {error}"
            ));
        }
        Err(error) => return Err(format!("kvm.nx_huge_pages was not set: {error}")),
    }
    let now = std::fs::read_to_string(parameter).unwrap_or_default();
    match now.trim() {
        NX_NEVER => Ok(()),
        other => Err(format!(
            "this kernel's KVM took nx_huge_pages={NX_NEVER} as {other:?}: it builds the thread still"
        )),
    }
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
    let plan = plan(configuration, &HostState::of_this_host());
    for kept in &plan.kept {
        tracing::info!("{kept}");
    }
    apply(&plan, root)
}

#[cfg(test)]
#[path = "setup.test.rs"]
mod tests;
