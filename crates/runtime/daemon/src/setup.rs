//! `agentrund --setup-host`, run as root: it makes the host fit the node file and never
//! lowers a limit. It sets the kernel limits the node needs and installs the files that keep
//! them after a reboot, the ublk device limit, the files that keep networkd and udev's programs
//! off the node's links and disks, the VMMs' group on `/dev/userfaultfd`, the node's accounts,
//! and KVM's `nx_huge_pages=never` only where the CPU reports that iTLB multihit cannot occur.
//! On a host that has all of it, it changes nothing and says so.
//!
//! It does not raise the thread and descriptor limits: a node that needs more than the host
//! allows refuses to start and names the limit. Nor does it turn forwarding on, which is the
//! operator's decision: it says what is missing, and how to set it.
//!
//! [`plan`] is pure: the host's state in, the changes out. [`apply`] carries a plan out under a
//! root directory (`/` on a host; a temporary tree in a test, where no program runs); a change
//! that fails keeps none of the others from being made.

use std::collections::BTreeMap;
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
/// networkd takes the first file, by name, that matches a link: it sorts before the ones a host
/// has for every link.
pub const NETWORKD_FILE: &str = "/etc/systemd/network/05-agentrun-uplink.network";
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

/// The most ublk devices of a host, each served disk and memory device of a restore burst being
/// one. The driver's own is 64.
pub const UBLK_DEVICES: u64 = 8_192;

/// The driver's limit now, where it is loaded.
const UBLK_LIMIT: &str = "/sys/module/ublk_drv/parameters/ublks_max";

/// The ublk module's options: the device limit, [`UBLK_DEVICES`].
pub const UBLK_MODPROBE: &str = "\
# Installed by agentrund --setup-host: the ublk device limit, which the module takes when it loads.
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
    fn settled(&self, now: &Held) -> u64 {
        now.value()
            .filter(|now| self.is_met_by(*now))
            .unwrap_or(self.wanted)
    }

    /// Whether the setting is a module's: absent now, and there once the module is loaded.
    fn of_a_module(&self) -> bool {
        self.key == CONNTRACK_MAX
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

/// The kernel limits of every node: memory layers map many runs, the neighbour tables are the
/// whole host's, whatever namespaces and links others make, every listener asks for a backlog of 4,096, and a connection to an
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

/// The limits `configuration` needs: [`LIMITS`] of the profile's families, and the connection
/// tracking table sized by the node's slots.
pub fn limits(configuration: &NodeConfiguration) -> Vec<Limit> {
    let profile = configuration.network.native.guest_profile;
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
                None if limit.key == CONNTRACK_MAX => Some(Limit {
                    wanted: tracked,
                    ..*limit
                }),
                _ => Some(*limit),
            }
        })
        .collect()
}

/// What the host's settings and files lack of what `configuration` needs, a line for each: the
/// node runs on it, and `--setup-host` sets it.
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
            let found = match host.held(limit.key) {
                Held::Value(found) if limit.is_met_by(*found) => return None,
                Held::Value(found) => format!("is {found}"),
                Held::Absent if limit.of_a_module() => "is not there yet".to_owned(),
                // What the kernel does not have, it does not bound.
                Held::Absent => return None,
                Held::Unread(why) => format!("cannot be read ({why})"),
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
        .chain(unmet_files(host))
        .collect()
}

/// What of the setup's files a running program of the host needs and does not have as this
/// release writes it, and what the kernel took of a file that does not apply.
fn unmet_files(host: &HostState) -> Vec<String> {
    let mut lines = Vec::new();
    for (runs, program, path, content) in [
        (host.udevd_runs, "udevd", UDEV_FILE, UDEV_RULES),
        (host.networkd.runs, "networkd", NETWORKD_FILE, NETWORKD),
    ] {
        if runs && !host.has(path, content) {
            lines.push(format!(
                "{program} runs and {path} is not this release's: it works on the node's links and \
                 disks (agentrund --setup-host installs it)"
            ));
        }
    }
    for link in &host.networkd.manages {
        lines.push(format!(
            "networkd manages the uplink {link}: it may take its addresses and routes away \
             (networkctl reconfigure {link}, once {NETWORKD_FILE} is there)"
        ));
    }
    if let Some(devices) = host.ublk_devices.filter(|devices| *devices < UBLK_DEVICES) {
        lines.push(format!(
            "ublk_drv makes no more than {devices} devices, and a burst of restores wants \
             {UBLK_DEVICES} (agentrund --setup-host sets it)"
        ));
    }
    if host.kvm.our_file && !itlb_multihit_impossible(host.itlb_multihit.as_deref()) {
        lines.push(format!(
            "{KVM_MODPROBE_FILE} is of another CPU: a guest can stop this host, whose CPU has the \
             iTLB multihit erratum (agentrund --setup-host removes it)"
        ));
    }
    lines
}

/// What a host holds of a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// This value.
    Value(u64),
    /// No such setting: the kernel was built or booted without it, or its module is not loaded.
    Absent,
    /// It is there and cannot be read, for this reason.
    Unread(String),
}

impl Held {
    fn read(path: &Path) -> Held {
        match std::fs::read_to_string(path) {
            Ok(text) => match text.trim().parse() {
                Ok(value) => Held::Value(value),
                Err(_) => Held::Unread(format!("it holds {:?}", text.trim())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Held::Absent,
            Err(error) => Held::Unread(error.to_string()),
        }
    }

    /// The value, where there is one.
    pub fn value(&self) -> Option<u64> {
        match self {
            Held::Value(value) => Some(*value),
            Held::Absent | Held::Unread(_) => None,
        }
    }
}

/// systemd's networkd on this host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Networkd {
    /// It is installed.
    pub installed: bool,
    /// It runs.
    pub runs: bool,
    /// The uplinks of this host's nodes that it does not leave alone.
    pub manages: Vec<String>,
}

/// The host as setup finds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostState {
    /// Each limit's value now.
    pub sysctls: Vec<(&'static str, Held)>,
    /// The groups that may open a ping socket; `None` where none may, or none can be read.
    pub ping_groups: Option<(u64, u64)>,
    /// networkd.
    pub networkd: Networkd,
    /// Whether udevd runs.
    pub udevd_runs: bool,
    /// Whether every account and group of [`SYSUSERS`] exists.
    pub accounts: bool,
    /// `/dev/userfaultfd` is there and its group cannot open it.
    pub userfaultfd_shut: bool,
    /// The devices ublk's driver makes at most, where it is loaded.
    pub ublk_devices: Option<u64>,
    /// The setup's files as they are on this host, each that is there.
    pub files: BTreeMap<&'static str, String>,
    /// The forwarding settings that are off, or cannot be read.
    pub forwards_not: Vec<&'static str>,
    /// The links whose IPv6 default route the kernel took from a router's advertisement: with
    /// forwarding on, it takes none there unless it is told to.
    pub advertised: Vec<String>,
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
    /// What it holds of a limit.
    pub fn held(&self, key: &str) -> &Held {
        let found = self.sysctls.iter().find(|(held, _)| *held == key);
        found.map_or(&Held::Absent, |(_, held)| held)
    }

    /// Whether the setup's file `path` is there and says `content`.
    fn has(&self, path: &str, content: &str) -> bool {
        self.files.get(path).is_some_and(|held| held == content)
    }

    /// Reads the host under `root`.
    pub fn read(root: &Path) -> HostState {
        let sysctls = LIMITS
            .iter()
            .map(|limit| (limit.key, Held::read(&under(root, &sysctl_path(limit.key)))))
            .collect();
        let programs = programs(root);
        // The kernel cuts a program's name to 15 bytes.
        let runs = |name: &str| programs.iter().any(|program| program == name);
        let installed = [
            "/usr/lib/systemd/systemd-networkd",
            "/lib/systemd/systemd-networkd",
        ]
        .iter()
        .any(|path| under(root, Path::new(path)).exists());
        let networkd = Networkd {
            installed,
            runs: runs("systemd-network"),
            manages: managed_uplinks(root),
        };
        let text = |path: &str| std::fs::read_to_string(under(root, Path::new(path))).ok();
        let files = [
            SYSCTL_FILE,
            UBLK_MODPROBE_FILE,
            KVM_MODPROBE_FILE,
            MODULES_FILE,
            NETWORKD_FILE,
            SYSUSERS_FILE,
            UDEV_FILE,
        ];
        let files = files
            .into_iter()
            .filter_map(|path| Some((path, text(path)?)));
        let forwards_not = FORWARDING
            .into_iter()
            .filter(|key| Held::read(&under(root, &sysctl_path(key))) != Held::Value(1));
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
            udevd_runs: runs("systemd-udevd"),
            accounts: has_accounts(root),
            userfaultfd_shut: userfaultfd_shut(root),
            ublk_devices: Held::read(&under(root, Path::new(UBLK_LIMIT))).value(),
            files: files.collect(),
            forwards_not: forwards_not.collect(),
            advertised: text("/proc/net/ipv6_route")
                .map(|routes| advertised(&routes))
                .unwrap_or_default(),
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

/// The forwarding settings of a node with a network of its own, by family.
const FORWARDING: [&str; 2] = ["net.ipv4.ip_forward", "net.ipv6.conf.all.forwarding"];

/// The names of the host's running programs, as the kernel cuts them.
fn programs(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join("proc")) else {
        return Vec::new();
    };
    let of_a_process = entries.flatten().filter(|entry| {
        let name = entry.file_name();
        name.to_str()
            .is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()))
    });
    of_a_process
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("comm")).ok())
        .map(|name| name.trim().to_owned())
        .collect()
}

/// The root ends of nodes' uplinks that networkd says it does not leave alone.
fn managed_uplinks(root: &Path) -> Vec<String> {
    let Ok(links) = std::fs::read_dir(root.join("sys/class/net")) else {
        return Vec::new();
    };
    let names = links
        .flatten()
        .filter_map(|link| link.file_name().into_string().ok());
    let mut managed: Vec<String> = names
        .filter(|name| is_uplink(name))
        .filter(|name| {
            let index =
                std::fs::read_to_string(root.join("sys/class/net").join(name).join("ifindex"));
            let state = index.ok().and_then(|index| {
                let of = root.join("run/systemd/netif/links").join(index.trim());
                std::fs::read_to_string(of).ok()
            });
            state.is_some_and(|state| {
                state
                    .lines()
                    .filter_map(|line| line.strip_prefix("ADMIN_STATE="))
                    // One it has not looked at yet says so.
                    .any(|state| !matches!(state, "unmanaged" | "initialized" | "pending"))
            })
        })
        .collect();
    managed.sort();
    managed
}

/// Whether `name` is of a node's uplink in the host's own namespace: what the files' pattern says.
fn is_uplink(name: &str) -> bool {
    name.len() == 15 && name.starts_with("av") && name.ends_with("0000000000")
}

/// Whether every account and group that [`SYSUSERS`] names is among the host's own.
fn has_accounts(root: &Path) -> bool {
    let of = |file: &str| std::fs::read_to_string(root.join("etc").join(file)).unwrap_or_default();
    let (passwd, group) = (of("passwd"), of("group"));
    let named = |list: &str, name: &str| {
        let mut names = list.lines().filter_map(|line| line.split(':').next());
        names.any(|held| held == name)
    };
    SYSUSERS.lines().all(|line| {
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some("u"), Some(name)) => named(&passwd, name),
            (Some("g"), Some(name)) => named(&group, name),
            _ => true,
        }
    })
}

/// Whether the host has `/dev/userfaultfd` and the rule of [`UDEV_RULES`] did not reach it.
fn userfaultfd_shut(root: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let device = std::fs::metadata(root.join("dev/userfaultfd"));
    device.is_ok_and(|device| device.mode() & 0o777 != 0o660 || device.gid() == 0)
}

/// The links of `routes`, a `/proc/net/ipv6_route`, with a default route out of a router's
/// advertisement.
fn advertised(routes: &str) -> Vec<String> {
    /// `RTF_ADDRCONF`: the kernel made the route from an advertisement.
    const FROM_ADVERTISEMENT: u32 = 0x0004_0000;
    let mut links: Vec<String> = routes
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [_, length, _, _, _, _, _, _, flags, link] = fields[..] else {
                return None;
            };
            let flags = u32::from_str_radix(flags, 16).ok()?;
            (length == "00" && flags & FROM_ADVERTISEMENT != 0).then(|| link.to_owned())
        })
        .collect();
    links.sort();
    links.dedup();
    links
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
    /// Have ublk's driver of this boot make as many devices as the node may want.
    LiftUblkLimit {
        /// What it makes at most now.
        from: u64,
    },
    /// Run a program.
    Run {
        /// The program.
        program: &'static str,
        /// Its arguments.
        args: Vec<String>,
        /// The file of the setup it has the host take.
        of: &'static str,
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
            Change::LiftUblkLimit { from } => {
                write!(f, "set ublk_drv.ublks_max from {from} to {UBLK_DEVICES}")
            }
            Change::Run { program, args, .. } => write!(f, "run {program} {}", args.join(" ")),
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
    /// What the node needs and the operator decides, with how to set it.
    pub wants: Vec<String>,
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

/// The changes `configuration` needs of `host`: none where the host has it all.
pub fn plan(configuration: &NodeConfiguration, host: &HostState) -> Plan {
    let mut plan = Plan {
        wants: forwarding(configuration, host),
        ..Plan::default()
    };
    let mut file = Vec::new();
    for limit in limits(configuration) {
        let now = host.held(limit.key);
        match now {
            Held::Value(now) if limit.is_met_by(*now) => plan.kept.push(format!(
                "{} is {now}, enough for {}",
                limit.key, limit.wanted
            )),
            Held::Absent if limit.of_a_module() => plan.kept.push(format!(
                "{} is not there yet: it is {} once its module is loaded, at the next boot at the latest",
                limit.key, limit.wanted
            )),
            Held::Absent => {
                plan.kept
                    .push(format!("this kernel has no {}: nothing to set", limit.key));
                continue;
            }
            Held::Value(_) | Held::Unread(_) => plan.changes.push(Change::Set {
                limit,
                from: now.value(),
            }),
        }
        file.push((limit.key, limit.settled(now)));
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
    let pings = host.ping_groups.unwrap_or(EVERY_GROUP);
    plan.install(host, SYSCTL_FILE, &sysctl_file(&file, pings));
    plan.install(host, UBLK_MODPROBE_FILE, UBLK_MODPROBE);
    if let Some(from) = host.ublk_devices.filter(|now| *now < UBLK_DEVICES) {
        plan.changes.push(Change::LiftUblkLimit { from });
    }
    if host.modules_load {
        plan.install(host, MODULES_FILE, MODULES);
    } else {
        plan.kept.push(format!(
            "this host has no /etc/modules-load.d: load nf_conntrack at boot, before {SYSCTL_FILE} is applied"
        ));
    }
    if host.networkd.installed {
        let new = plan.install(host, NETWORKD_FILE, NETWORKD);
        if new && host.networkd.runs {
            plan.run(NETWORKD_FILE, "networkctl", &["reload"]);
        }
        for link in &host.networkd.manages {
            plan.kept.push(format!(
                "networkd manages the uplink {link} and keeps to it: once the node is drained, networkctl reconfigure {link}"
            ));
        }
    } else {
        plan.kept.push("networkd is not installed".to_owned());
    }
    if plan.install(host, SYSUSERS_FILE, SYSUSERS) || !host.accounts {
        plan.run(SYSUSERS_FILE, "systemd-sysusers", &[SYSUSERS_FILE]);
    }
    let new = plan.install(host, UDEV_FILE, UDEV_RULES);
    if !host.udevd_runs {
        plan.kept.push(format!(
            "udevd does not run: it takes {UDEV_FILE} when it starts"
        ));
    } else {
        if new {
            plan.run(UDEV_FILE, "udevadm", &["control", "--reload"]);
        }
        if host.userfaultfd_shut {
            let device = ["trigger", "--action=change", "/dev/userfaultfd"];
            plan.run(UDEV_FILE, "udevadm", &device);
        }
    }
    plan.of_kvm(host);
    plan
}

/// What `configuration` needs of the host's forwarding that is off, with the lines that turn it
/// on. A link whose default route the kernel took from a router's advertisement takes no more of
/// them with forwarding on, and loses the route once its time is over, unless it is told first.
fn forwarding(configuration: &NodeConfiguration, host: &HostState) -> Vec<String> {
    let network = &configuration.network.native;
    if !network.enabled {
        return Vec::new();
    }
    let off = |key: &str| host.forwards_not.contains(&key);
    let [v4, v6] = FORWARDING;
    let mut wants = Vec::new();
    if network.guest_profile != GuestProfile::Ipv6Only && off(v4) {
        wants.push(format!("forwarding is off: sysctl -w {v4}=1"));
    }
    if network.guest_profile != GuestProfile::Ipv4Only && off(v6) {
        let first: String = (host.advertised.iter())
            .map(|link| {
                format!(
                    "sysctl -w net.ipv6.conf.{}.accept_ra=2, then ",
                    link.replace('.', "/")
                )
            })
            .collect();
        let routes = match first.is_empty() {
            true => "",
            false => " (without the first, the host's own IPv6 default route runs out)",
        };
        wants.push(format!(
            "forwarding is off: {first}sysctl -w {v6}=1{routes}"
        ));
    }
    if !wants.is_empty() {
        wants.push(
            "forwarding is the operator's to turn on, and the node does not start without it: a \
             file of /etc/sysctl.d with these lines keeps them"
                .to_owned(),
        );
    }
    wants
}

impl Plan {
    /// Whether the host has it all: there is nothing to change.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Installs a file that is not there as it is wanted; answers whether it is new.
    fn install(&mut self, host: &HostState, path: &'static str, content: &str) -> bool {
        let new = !host.has(path, content);
        if new {
            self.changes.push(Change::Install {
                path: PathBuf::from(path),
                content: content.to_owned(),
            });
        }
        new
    }

    fn run(&mut self, of: &'static str, program: &'static str, args: &[&str]) {
        self.changes.push(Change::Run {
            program,
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            of,
        });
    }

    fn of_kvm(&mut self, host: &HostState) {
        if itlb_multihit_impossible(host.itlb_multihit.as_deref()) {
            if host.kvm.nx_huge_pages.is_some() && !host.kvm.builds_no_recovery() {
                self.changes.push(Change::StopNxRecovery);
            }
            if host.kvm.built_in {
                self.kept.push(format!(
                    "KVM is built into this kernel: only kvm.nx_huge_pages={NX_NEVER} on the kernel's command line keeps the setting over a boot"
                ));
            } else {
                self.install(host, KVM_MODPROBE_FILE, KVM_MODPROBE);
            }
            return;
        }
        // A guest can stop a host whose CPU has the erratum and whose KVM does not guard it.
        if host.kvm.our_file {
            self.changes.push(Change::Remove {
                path: PathBuf::from(KVM_MODPROBE_FILE),
            });
        }
        let reported = host.itlb_multihit.as_deref().unwrap_or("unknown");
        self.kept.push(match host.kvm.builds_no_recovery() {
            true => format!(
                "the CPU reports iTLB multihit as {reported:?} and the loaded KVM does not guard it: a guest can stop this host until KVM is loaded again, so boot it before it carries guests"
            ),
            false => format!(
                "KVM keeps its NX huge page recovery: the CPU reports iTLB multihit as {reported:?}"
            ),
        });
    }
}

/// What [`apply`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The changes made.
    pub made: Vec<String>,
    /// The changes left: a limit the host set meanwhile, a program not run under a test root.
    pub left: Vec<String>,
    /// The changes that were not made, and why. The others were.
    pub failed: Vec<String>,
}

/// What became of one change.
enum Outcome {
    Made,
    Left(String),
}

/// Carries `plan` out under `root`. A limit is written only where the host's value is still not
/// enough (none is lowered) and read back; a file is written whole and renamed into place; a
/// program runs only where `root` is `/`, and not where the file it has the host take was not
/// installed.
pub fn apply(plan: &Plan, root: &Path) -> Applied {
    let mut applied = Applied::default();
    let mut missing: Vec<PathBuf> = Vec::new();
    for change in &plan.changes {
        let outcome = match change {
            Change::Run { of, .. } if missing.iter().any(|path| path == Path::new(of)) => {
                Ok(Outcome::Left(format!("{change}: {of} was not installed")))
            }
            _ => carry_out(change, root),
        };
        match outcome {
            Ok(Outcome::Made) => applied.made.push(change.to_string()),
            Ok(Outcome::Left(why)) => applied.left.push(why),
            Err(error) => {
                if let Change::Install { path, .. } = change {
                    missing.push(path.clone());
                }
                let why = crate::guest_firmware::with_causes(&error);
                applied.failed.push(format!("{change}: {why}"));
            }
        }
    }
    applied
}

fn carry_out(change: &Change, root: &Path) -> Result<Outcome> {
    match change {
        Change::Set { limit, .. } => {
            let path = under(root, &sysctl_path(limit.key));
            if let Some(now) = Held::read(&path)
                .value()
                .filter(|now| limit.is_met_by(*now))
            {
                return Ok(Outcome::Left(format!("{} is already {now}", limit.key)));
            }
            set(&path, limit.key, limit.wanted, |now| limit.is_met_by(now))?;
        }
        Change::OpenPings => {
            if let Some((first, last)) = ping_groups(root) {
                let left = format!("{PING_GROUPS} is already {first} {last}");
                return Ok(Outcome::Left(left));
            }
            let path = under(root, &sysctl_path(PING_GROUPS));
            let (first, last) = EVERY_GROUP;
            std::fs::write(&path, format!("{first} {last}\n"))
                .map_err(|error| DaemonError::io(format!("set {PING_GROUPS} in"), &path, error))?;
        }
        Change::Install { path, content } => install(&under(root, path), content)?,
        Change::Remove { path } => {
            let path = under(root, path);
            std::fs::remove_file(&path).map_err(|error| DaemonError::io("remove", &path, error))?;
        }
        Change::StopNxRecovery => {
            if let Err(left) = stop_nx_recovery(&under(root, Path::new(NX_HUGE_PAGES))) {
                return Ok(Outcome::Left(left));
            }
        }
        Change::LiftUblkLimit { .. } => {
            let path = under(root, Path::new(UBLK_LIMIT));
            set(&path, "ublks_max", UBLK_DEVICES, |now| now >= UBLK_DEVICES)?;
        }
        Change::Run { program, args, .. } => {
            if root != Path::new("/") {
                return Ok(Outcome::Left(change.to_string()));
            }
            let mut command = std::process::Command::new(program);
            command.args(args);
            let status = crate::systemd::without_inherited(&mut command)
                .status()
                .map_err(|error| DaemonError::io("run", *program, error))?;
            if !status.success() {
                return Err(DaemonError::refused(format!("it answered {status}")));
            }
        }
    }
    Ok(Outcome::Made)
}

/// Writes a setting of the kernel and reads it back: some are cut to a bound of the kernel's own
/// without an error.
fn set(path: &Path, key: &str, wanted: u64, holds: impl Fn(u64) -> bool) -> Result<()> {
    std::fs::write(path, format!("{wanted}\n"))
        .map_err(|error| DaemonError::io(format!("set {key} in"), path, error))?;
    match Held::read(path) {
        Held::Value(now) if holds(now) => Ok(()),
        Held::Value(now) => Err(DaemonError::refused(format!("the kernel holds {now}"))),
        Held::Absent => Err(DaemonError::refused("it is gone".to_owned())),
        Held::Unread(why) => Err(DaemonError::refused(format!("it was not read back: {why}"))),
    }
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

/// `agentrund --setup-host` on this host, or with `dry` only what it would change: Linux only,
/// as root.
pub fn setup_host(configuration: &NodeConfiguration, dry: bool) -> Result<(Plan, Applied)> {
    if !cfg!(target_os = "linux") {
        return Err(crate::error::UnsupportedSnafu {
            what: "--setup-host",
        }
        .build());
    }
    if !rustix::process::geteuid().is_root() {
        return Err(DaemonError::refused("--setup-host runs as root"));
    }
    let plan = plan(configuration, &HostState::of_this_host());
    let applied = match dry {
        true => Applied::default(),
        false => apply(&plan, Path::new("/")),
    };
    Ok((plan, applied))
}

/// What a setup tells its operator, a line for each change, and whether it all went well.
pub fn told(plan: &Plan, applied: &Applied, dry: bool) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    if dry {
        lines.extend(plan.changes.iter().map(|change| format!("would {change}")));
    }
    lines.extend(applied.made.iter().cloned());
    lines.extend(applied.left.iter().map(|left| format!("left: {left}")));
    lines.extend(plan.kept.iter().map(|kept| format!("kept: {kept}")));
    lines.extend(
        applied
            .failed
            .iter()
            .map(|failed| format!("failed: {failed}")),
    );
    if plan.is_empty() {
        lines.push("the host already has every setting".to_owned());
    }
    lines.extend(plan.wants.iter().map(|wants| format!("needed: {wants}")));
    (lines, applied.failed.is_empty())
}

#[cfg(test)]
#[path = "setup.test.rs"]
mod tests;
