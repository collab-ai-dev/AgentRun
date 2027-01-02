//! Boot arguments: the kernel arguments a node renders for a Linux guest, how the init and the
//! agent read them, the base command line's rules, and the names the boot contract fixes.
//!
//! Each argument is one visible ASCII token; there is no quoting or escaping anywhere. A reader
//! splits `/proc/cmdline` on whitespace and takes the last occurrence of a repeated tools
//! argument (the node renders none twice); a network argument given twice fails the boot. The
//! network arguments are given on a fresh boot only: a restore keeps what the guest configured.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use snafu::ensure;

use crate::error::{BootArgumentSnafu, Error};

/// The init the kernel runs from the tools drive.
pub const INIT_PATH: &str = "/agentrun/init";
/// Where the tools drive is bound in the guest's root.
pub const TOOLS_MOUNT: &str = "/run/agentrun-tools";
/// The agent's binary on the tools drive, as the guest's root sees it.
pub const AGENT_PATH: &str = "/run/agentrun-tools/bin/agentrun-agent";
/// What stands before a command that runs in the Android of an Android guest: without it, a command
/// runs beside Android, in the agent's own namespaces.
pub const IN_ANDROID: [&str; 3] = [AGENT_PATH, "--android-exec", "--"];
/// The agent's own runtime directory.
pub const AGENT_RUN_DIR: &str = "/run/agentrun-agent";
/// The machine ID the agent writes; `/etc/machine-id` links to it.
pub const MACHINE_ID_PATH: &str = "/run/agentrun-agent/machine-id";
/// The guest's disk, moved aside for the agent's own use.
pub const STORAGE_ROOT: &str = "/run/agentrun-storage/root";
/// The guest's EROFS lower, moved aside for the agent's own use.
pub const STORAGE_LOWER: &str = "/run/agentrun-storage/lower";
/// The environment file every process's launcher reads.
pub const ENVIRONMENT_FILE: &str = "/run/agentrun/environment.env";
/// Its directory, which holds nothing else.
pub const ENVIRONMENT_DIR: &str = "/run/agentrun";
/// The cgroup of the SDK daemon and of what it starts, inside the workload's. The agent makes it at
/// its start, and the daemon's own start moves in. No controller is on in it, so what runs there
/// counts to the workload's limit like everything else.
pub const SDK_CGROUP: &str = "/sys/fs/cgroup/user/sdk";
/// The SDK daemon's program on the tools drive that holds one, as the guest's root sees it.
pub const ENVD_PATH: &str = "/run/agentrun-tools/bin/envd";
/// The name the SDK daemon runs under: the daemon of a restored guest is found by it, and the
/// agent lets the process of this name rest while nobody talks to it.
pub const ENVD_NAME: &str = "e2b-envd";
/// The SDK daemon's port in the guest.
pub const SDK_PORT: u16 = 49_983;
/// The host name of every Linux guest on a cold boot.
pub const HOST_NAME: &str = "sandbox";
/// The status every checked failure of the init exits PID 1 with, which panics the guest.
pub const INIT_FAILURE_STATUS: i32 = 111;
/// The most images of an overlay root's lower stack besides the mounted one.
pub const MAX_LOWER_LAYERS: usize = 4;
/// The longest command line Firecracker holds, its NUL included.
pub const MAX_COMMAND_LINE_BYTES: usize = 2048;

/// The arguments the sentry owns, which the template's start decides: an entry that ends with
/// `=` matches each value; any other matches itself and itself with `=` and a value.
pub const SENTRY_OWNED: [&str; 34] = [
    "aspace=",
    "randomize_kstack_offset=",
    "init_on_alloc=",
    "agentrun_sentry_branch_barrier=",
    "agentrun_sentry_userns=",
    "agentrun_sentry_file_rules=",
    "agentrun_sentry_tenant_root=",
    "agentrun_sentry_closed=",
    "agentrun_sentry_network_namespaces=",
    "ia32_emulation=",
    "oops=",
    "transparent_hugepage=",
    "transparent_hugepage_shmem=",
    "transparent_hugepage_tmpfs=",
    "mitigations=",
    "nospectre_v1",
    "nospectre_v2",
    "spectre_v2=",
    "spectre_v2_user=",
    "spectre_bhi=",
    "nopti",
    "pti=",
    "mds=",
    "tsx_async_abort=",
    "mmio_stale_data=",
    "retbleed=",
    "spec_store_bypass_disable=",
    "nospec_store_bypass_disable",
    "l1tf=",
    "srbds=",
    "gather_data_sampling=",
    "reg_file_data_sampling=",
    "spec_rstack_overflow=",
    "nosmt",
];

/// No transparent huge pages in a sentry guest: their collapse and split is kernel code that a
/// tenant reaches by plain memory use, and that kernel is the guest's second wall. `never` and not
/// `deny` for shared memory: Linux 6.18 replaces a boot-time `deny` as it sets shared memory up.
const NO_HUGE_PAGES: [&str; 3] = [
    "transparent_hugepage=never",
    "transparent_hugepage_shmem=never",
    "transparent_hugepage_tmpfs=never",
];

/// Arguments the driver renders or decides, which a base command line must not name.
const RENDERED_PREFIXES: [&str; 7] = [
    "init=",
    "maxcpus=",
    "nr_cpus=",
    "possible_cpus=",
    "memhp_default_state=",
    "memory_hotplug.",
    "pci=",
];

/// Whether `word` is an argument of the entry `entry` of [`SENTRY_OWNED`].
fn owned_by(entry: &str, word: &str) -> bool {
    if entry.ends_with('=') {
        word.starts_with(entry)
    } else {
        word == entry
            || word
                .strip_prefix(entry)
                .is_some_and(|rest| rest.starts_with('='))
    }
}

/// Whether the sentry owns `word`.
pub fn sentry_owns(word: &str) -> bool {
    SENTRY_OWNED.iter().any(|entry| owned_by(entry, word))
}

/// Checks a node's configured base command line and answers the words a guest keeps: a base
/// that names an argument the driver renders (any `agentrun_` argument but the sentry's,
/// `init=`, `maxcpus=`, `nr_cpus=`, `possible_cpus=`, `memhp_default_state=`, `memory_hotplug.*`,
/// `pci=`) or `aspace=` is refused; a sentry guest drops the other arguments the sentry owns,
/// and any other guest keeps them as written.
pub fn base_command_line(base: &str, sentry_guest: bool) -> Result<Vec<&str>, Error> {
    let mut kept = Vec::new();
    for word in base.split_ascii_whitespace() {
        let owned = sentry_owns(word);
        let refused = owned_by("aspace=", word)
            || (word.starts_with("agentrun_") && !owned)
            || RENDERED_PREFIXES.iter().any(|p| word.starts_with(p));
        ensure!(
            !refused,
            BootArgumentSnafu {
                argument: word,
                reason: "a base command line must not name an argument the node renders",
            }
        );
        if !(sentry_guest && owned) {
            kept.push(word);
        }
    }
    Ok(kept)
}

/// Access times of the guest's disk and scratch disks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiskAtime {
    /// The node's default: a read writes no inode.
    #[default]
    Noatime,
    /// The kernel's default, and what an absent argument means.
    Relatime,
}

impl DiskAtime {
    /// The argument's value.
    pub const fn as_str(self) -> &'static str {
        match self {
            DiskAtime::Noatime => "noatime",
            DiskAtime::Relatime => "relatime",
        }
    }
}

/// What a start closes to the tenants of the sockets in the sentry. Each is open by default, and
/// one that is closed answers as a kernel that was built without it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClosedSockets {
    /// Multicast groups: no join of one, no send and no connect to one.
    pub multicast: bool,
    /// The urgent data of a TCP stream.
    pub urgent_data: bool,
    /// Another congestion control than the one a TCP socket has.
    pub congestion_control: bool,
    /// The receive time of a socket's packets.
    pub socket_timestamps: bool,
}

impl ClosedSockets {
    /// Each with the name that the argument and the sentry's `--close` give it.
    fn named(&mut self) -> [(&'static str, &mut bool); 4] {
        [
            ("multicast", &mut self.multicast),
            ("urgent_data", &mut self.urgent_data),
            ("congestion_control", &mut self.congestion_control),
            ("socket_timestamps", &mut self.socket_timestamps),
        ]
    }

    /// The names of what is closed, a comma between two; `None` where all is open.
    pub fn list(mut self) -> Option<String> {
        let closed = self.named().into_iter().filter(|(_, closed)| **closed);
        let names: Vec<&str> = closed.map(|(name, _)| name).collect();
        (!names.is_empty()).then(|| names.join(","))
    }

    /// What `list` names; `None` where it holds a name that is none of them.
    pub fn of(list: &str) -> Option<ClosedSockets> {
        let mut out = ClosedSockets::default();
        for name in list.split(',') {
            let (_, closed) = out.named().into_iter().find(|(n, _)| *n == name)?;
            *closed = true;
        }
        Some(out)
    }
}

/// The most network namespaces at once that a start may allow beside the guest's first.
pub const SENTRY_NETWORK_NAMESPACES: u32 = 64;

/// What a sentry guest's start asks of its kernel and its agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SentryArguments {
    /// Keeps CPU mitigations on; otherwise `mitigations=off`.
    pub cpu_mitigations: bool,
    /// `agentrun_sentry_branch_barrier=on`.
    pub indirect_branch_barrier: bool,
    /// `agentrun_sentry_userns=on`.
    pub user_namespace: bool,
    /// Keeps Landlock's file rules; otherwise `agentrun_sentry_file_rules=off`.
    pub landlock_file_rules: bool,
    /// Gives the tenant root; otherwise `agentrun_sentry_tenant_root=off`.
    pub tenant_root: bool,
    /// `randomize_kstack_offset=on`.
    pub randomize_kstack_offset: bool,
    /// `init_on_alloc=1`.
    pub init_on_alloc: bool,
    /// `agentrun_sentry_closed=`, the names of what is closed.
    pub closed: ClosedSockets,
    /// `agentrun_sentry_network_namespaces=`: the most network namespaces at once beside the
    /// first; `None` leaves it at [`SENTRY_NETWORK_NAMESPACES`].
    pub network_namespaces: Option<u32>,
}

impl SentryArguments {
    /// The kernel arguments of a sentry guest, in the node's order: `aspace=on`,
    /// `ia32_emulation=off`, `oops=panic`, no transparent huge pages, `mitigations=off` unless the
    /// start keeps mitigations, then each option the start asks for.
    pub fn words(&self) -> Vec<String> {
        let mut out = vec!["aspace=on", "ia32_emulation=off", "oops=panic"];
        out.extend(NO_HUGE_PAGES);
        if !self.cpu_mitigations {
            out.push("mitigations=off");
        }
        for (on, word) in [
            (
                self.indirect_branch_barrier,
                "agentrun_sentry_branch_barrier=on",
            ),
            (self.user_namespace, "agentrun_sentry_userns=on"),
            (!self.landlock_file_rules, "agentrun_sentry_file_rules=off"),
            (!self.tenant_root, "agentrun_sentry_tenant_root=off"),
            (self.randomize_kstack_offset, "randomize_kstack_offset=on"),
            (self.init_on_alloc, "init_on_alloc=1"),
        ] {
            if on {
                out.push(word);
            }
        }
        let mut out: Vec<String> = out.into_iter().map(String::from).collect();
        if let Some(closed) = self.closed.list() {
            out.push(format!("agentrun_sentry_closed={closed}"));
        }
        if let Some(most) = self.network_namespaces {
            out.push(format!("agentrun_sentry_network_namespaces={most}"));
        }
        out
    }
}

/// One address family of the native network: the guest's address and prefix, and the gateway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NetworkAddress {
    pub address: IpAddr,
    pub prefix: u8,
    pub gateway: IpAddr,
}

impl NetworkAddress {
    fn render(&self) -> String {
        format!("{}/{},{}", self.address, self.prefix, self.gateway)
    }

    fn parse(argument: &str, value: &str, v6: bool) -> Result<NetworkAddress, Error> {
        let refuse = |reason: &str| boot_error_of(argument, reason);
        let (cidr, gateway) = value
            .split_once(',')
            .ok_or_else(|| refuse("an address is <guest>/<prefix>,<gateway>"))?;
        let (address, prefix) = cidr
            .split_once('/')
            .ok_or_else(|| refuse("an address is <guest>/<prefix>,<gateway>"))?;
        let parse_ip = |text: &str| -> Result<IpAddr, Error> {
            if v6 {
                text.parse::<Ipv6Addr>().map(IpAddr::V6)
            } else {
                text.parse::<Ipv4Addr>().map(IpAddr::V4)
            }
            .map_err(|_| refuse("an address of another family or no address"))
        };
        let prefix: u8 = decimal(prefix).ok_or_else(|| refuse("the prefix is decimal"))?;
        let max = if v6 { 128 } else { 32 };
        ensure!(
            prefix <= max,
            BootArgumentSnafu {
                argument,
                reason: "the prefix is past the family's width",
            }
        );
        Ok(NetworkAddress {
            address: parse_ip(address)?,
            prefix,
            gateway: parse_ip(gateway)?,
        })
    }
}

/// The native network of a fresh boot, `agentrun_net_v1_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NetworkArguments {
    /// The link MTU: 576 to 65,535, and at least 1,280 with IPv6.
    pub mtu: u32,
    /// The gateway's MAC, held as a permanent neighbour before the default route.
    pub gateway_mac: [u8; 6],
    pub ipv4: Option<NetworkAddress>,
    pub ipv6: Option<NetworkAddress>,
    /// The resolver, of a family the profile carries.
    pub dns: Option<IpAddr>,
}

impl NetworkArguments {
    /// Checks the profile as the network init does: an MTU in its range, one family at least, a
    /// resolver of a family the profile carries.
    pub fn check(&self) -> Result<(), Error> {
        let min = if self.ipv6.is_some() { 1280 } else { 576 };
        ensure!(
            (min..=65_535).contains(&self.mtu),
            BootArgumentSnafu {
                argument: "agentrun_net_v1_mtu",
                reason: "the MTU is 576 to 65,535, and at least 1,280 with IPv6",
            }
        );
        ensure!(
            self.ipv4.is_some() || self.ipv6.is_some(),
            BootArgumentSnafu {
                argument: "agentrun_net_v1_ipv4",
                reason: "a native profile carries a family",
            }
        );
        if let Some(dns) = self.dns {
            let carried = match dns {
                IpAddr::V4(_) => self.ipv4.is_some(),
                IpAddr::V6(_) => self.ipv6.is_some(),
            };
            ensure!(
                carried,
                BootArgumentSnafu {
                    argument: "agentrun_net_v1_dns",
                    reason: "the resolver is of a family the profile carries",
                }
            );
        }
        Ok(())
    }
}

/// The argument that has the init and the agent mount the root's overlay without `volatile`.
pub const ROOT_SYNCS: &str = "agentrun_root_syncs";

/// The options of the root's overlay after its directories: with `volatile` a sync of the root
/// writes nothing, which is right as long as nothing reads the root's disk after a crash.
pub const fn overlay_tail(root_syncs: bool) -> &'static str {
    if root_syncs {
        "index=on,redirect_dir=on,xino=auto,metacopy=on"
    } else {
        "index=on,redirect_dir=on,xino=auto,metacopy=on,volatile"
    }
}

/// The kernel arguments of a Linux guest that the node renders and the init and agent read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootArguments {
    /// `agentrun_root`: the root's transport and device.
    pub root: String,
    /// `agentrun_disk_atime`; the node always renders it.
    pub disk_atime: DiskAtime,
    /// `agentrun_dev_shm`: the size of `/dev/shm` in MiB; absent, a quarter of the memory.
    pub dev_shm_mib: Option<u32>,
    /// The sentry group, for a sentry guest.
    pub sentry: Option<SentryArguments>,
    /// `agentrun_lower`: image 0 of the stack, the mounted one.
    pub lower: String,
    /// `agentrun_lower_devices`: images 1..n-1, at most 4, joined by `,`.
    pub lower_devices: Vec<String>,
    /// `agentrun_lower_dax=1`: the lower images are pmem, mounted `dax=always`.
    pub lower_dax: bool,
    /// `agentrun_direct`: subtrees bound directly from the disk, joined by `:`.
    pub direct: Vec<String>,
    /// `agentrun_android=1`.
    pub android: bool,
    /// `agentrun_root_syncs=1`: the root's overlay keeps its syncs (it is mounted without
    /// `volatile`), for a guest whose root disk is cut while it runs.
    pub root_syncs: bool,
    /// `agentrun_reclaim_min_age_ms`: the age after which the agent's DAMON context pages out
    /// untouched file pages, for a guest whose memory grows.
    pub reclaim_min_age_ms: Option<u64>,
    /// The native network, on a fresh boot only.
    pub network: Option<NetworkArguments>,
}

impl BootArguments {
    /// The arguments in the node's order: `init=`, the root, the access times, `/dev/shm`; the
    /// sentry group; the lower stack, direct subtrees and Android; then the reclaim age and the
    /// network.
    pub fn render(&self) -> Result<Vec<String>, Error> {
        self.check()?;
        let mut out = vec![
            format!("init={INIT_PATH}"),
            format!("agentrun_root={}", self.root),
            format!("agentrun_disk_atime={}", self.disk_atime.as_str()),
        ];
        if let Some(mib) = self.dev_shm_mib {
            out.push(format!("agentrun_dev_shm={mib}"));
        }
        if let Some(sentry) = &self.sentry {
            out.extend(sentry.words());
        }
        out.push(format!("agentrun_lower={}", self.lower));
        if !self.lower_devices.is_empty() {
            out.push(format!(
                "agentrun_lower_devices={}",
                self.lower_devices.join(",")
            ));
        }
        if self.lower_dax {
            out.push("agentrun_lower_dax=1".to_string());
        }
        if !self.direct.is_empty() {
            out.push(format!("agentrun_direct={}", self.direct.join(":")));
        }
        if self.android {
            out.push("agentrun_android=1".to_string());
        }
        if self.root_syncs {
            out.push(format!("{ROOT_SYNCS}=1"));
        }
        if let Some(age) = self.reclaim_min_age_ms {
            out.push(format!("agentrun_reclaim_min_age_ms={age}"));
        }
        if let Some(net) = &self.network {
            out.push(format!("agentrun_net_v1_mtu={}", net.mtu));
            let mac = net.gateway_mac.map(|b| format!("{b:02x}")).join(":");
            out.push(format!("agentrun_net_v1_gateway_mac={mac}"));
            if let Some(v4) = &net.ipv4 {
                out.push(format!("agentrun_net_v1_ipv4={}", v4.render()));
            }
            if let Some(v6) = &net.ipv6 {
                out.push(format!("agentrun_net_v1_ipv6={}", v6.render()));
            }
            if let Some(dns) = net.dns {
                out.push(format!("agentrun_net_v1_dns={dns}"));
            }
        }
        Ok(out)
    }

    /// Checks what the init and the network init would refuse.
    pub fn check(&self) -> Result<(), Error> {
        let token = |argument: &str, value: &str| -> Result<(), Error> {
            ensure!(
                !value.is_empty() && value.bytes().all(|b| b.is_ascii_graphic()),
                BootArgumentSnafu {
                    argument,
                    reason: "a value is one visible ASCII token",
                }
            );
            Ok(())
        };
        token("agentrun_root", &self.root)?;
        token("agentrun_lower", &self.lower)?;
        ensure!(
            self.lower_devices.len() <= MAX_LOWER_LAYERS,
            BootArgumentSnafu {
                argument: "agentrun_lower_devices",
                reason: "at most 4 layers",
            }
        );
        for device in &self.lower_devices {
            token("agentrun_lower_devices", device)?;
            ensure!(
                !device.contains(','),
                BootArgumentSnafu {
                    argument: "agentrun_lower_devices",
                    reason: "a device names no `,`",
                }
            );
        }
        for path in &self.direct {
            check_direct(path)?;
        }
        if self.dev_shm_mib == Some(0) {
            return boot_error("agentrun_dev_shm", "a size is at least 1 MiB");
        }
        if let Some(net) = &self.network {
            net.check()?;
        }
        Ok(())
    }

    /// Reads a command line as the init and the agent do.
    pub fn parse(cmdline: &str) -> Result<BootArguments, Error> {
        let mut out = BootArguments {
            disk_atime: DiskAtime::Relatime,
            ..BootArguments::default()
        };
        let mut root = None;
        let mut lower = None;
        let mut aspace = false;
        let mut sentry = SentryArguments {
            cpu_mitigations: true,
            landlock_file_rules: true,
            tenant_root: true,
            ..SentryArguments::default()
        };
        let mut net: Vec<(&str, &str)> = Vec::new();
        for word in cmdline.split_ascii_whitespace() {
            let (key, value) = word.split_once('=').unwrap_or((word, ""));
            match key {
                "agentrun_root" => root = Some(value.to_string()),
                "agentrun_lower" => lower = Some(value.to_string()),
                "agentrun_lower_devices" => {
                    out.lower_devices = value.split(',').map(String::from).collect();
                }
                "agentrun_lower_dax" => {
                    ensure!(
                        value == "1",
                        BootArgumentSnafu {
                            argument: word,
                            reason: "exactly 1",
                        }
                    );
                    out.lower_dax = true;
                }
                "agentrun_direct" => out.direct = value.split(':').map(String::from).collect(),
                "agentrun_disk_atime" => {
                    out.disk_atime = match value {
                        "noatime" => DiskAtime::Noatime,
                        "relatime" => DiskAtime::Relatime,
                        _ => return boot_error(word, "noatime or relatime"),
                    }
                }
                "agentrun_dev_shm" => {
                    let mib = (!value.starts_with('0'))
                        .then(|| decimal::<u32>(value))
                        .flatten();
                    out.dev_shm_mib =
                        Some(mib.ok_or_else(|| boot_error_of(word, "decimal MiB above zero"))?);
                }
                "agentrun_reclaim_min_age_ms" => {
                    out.reclaim_min_age_ms =
                        Some(decimal(value).ok_or_else(|| boot_error_of(word, "decimal ms"))?);
                }
                "agentrun_android" => out.android = value == "1",
                ROOT_SYNCS => {
                    // Any other value is no setting: a guest that guessed would run a root
                    // whose syncs do nothing under a node that cuts it.
                    ensure!(
                        value == "1",
                        BootArgumentSnafu {
                            argument: word,
                            reason: "exactly 1",
                        }
                    );
                    out.root_syncs = true;
                }
                "aspace" => aspace = value == "on",
                "mitigations" => sentry.cpu_mitigations = value != "off",
                "agentrun_sentry_branch_barrier" => sentry.indirect_branch_barrier = value == "on",
                "agentrun_sentry_userns" => sentry.user_namespace = value == "on",
                "agentrun_sentry_file_rules" => sentry.landlock_file_rules = value != "off",
                "agentrun_sentry_tenant_root" => sentry.tenant_root = value != "off",
                // A guest that guessed would leave open what its template closed.
                "agentrun_sentry_closed" => {
                    sentry.closed = ClosedSockets::of(value).ok_or_else(|| {
                        boot_error_of(word, "a list of what the sentry can close")
                    })?;
                }
                "agentrun_sentry_network_namespaces" => {
                    let most = decimal::<u32>(value).filter(|n| *n <= SENTRY_NETWORK_NAMESPACES);
                    sentry.network_namespaces =
                        Some(most.ok_or_else(|| boot_error_of(word, "decimal, 0 to 64"))?);
                }
                "randomize_kstack_offset" => sentry.randomize_kstack_offset = value == "on",
                "init_on_alloc" => sentry.init_on_alloc = value == "1",
                _ if key.starts_with("agentrun_net_v1_") => {
                    ensure!(
                        !value.is_empty(),
                        BootArgumentSnafu {
                            argument: word,
                            reason: "an empty network value",
                        }
                    );
                    ensure!(
                        net.iter().all(|(k, _)| *k != key),
                        BootArgumentSnafu {
                            argument: word,
                            reason: "a network argument given twice",
                        }
                    );
                    net.push((key, value));
                }
                _ => {}
            }
        }
        ensure!(
            !sentry.user_namespace || aspace,
            BootArgumentSnafu {
                argument: "agentrun_sentry_userns",
                reason: "a user namespace needs aspace=on",
            }
        );
        out.root = root.ok_or_else(|| boot_error_of("agentrun_root", "required"))?;
        out.lower = lower.ok_or_else(|| boot_error_of("agentrun_lower", "required"))?;
        out.sentry = aspace.then_some(sentry);
        out.network = parse_network(&net)?;
        out.check()?;
        Ok(out)
    }
}

/// A direct subtree's path: absolute, its components of `[A-Za-z0-9._-]`, none empty, `.` or
/// `..`.
fn check_direct(path: &str) -> Result<(), Error> {
    let fine = path.strip_prefix('/').is_some_and(|rest| {
        rest.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
    });
    ensure!(
        fine,
        BootArgumentSnafu {
            argument: format!("agentrun_direct={path}"),
            reason: "a direct path is absolute with components of [A-Za-z0-9._-]",
        }
    );
    Ok(())
}

fn parse_network(args: &[(&str, &str)]) -> Result<Option<NetworkArguments>, Error> {
    if args.is_empty() {
        return Ok(None);
    }
    let get = |key: &str| args.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    let mtu = get("agentrun_net_v1_mtu")
        .and_then(decimal)
        .ok_or_else(|| boot_error_of("agentrun_net_v1_mtu", "a decimal MTU is required"))?;
    let mac_text = get("agentrun_net_v1_gateway_mac")
        .ok_or_else(|| boot_error_of("agentrun_net_v1_gateway_mac", "required"))?;
    let mut gateway_mac = [0u8; 6];
    let octets: Vec<&str> = mac_text.split(':').collect();
    ensure!(
        octets.len() == 6
            && octets
                .iter()
                .all(|o| o.len() == 2 && o.bytes().all(|b| b.is_ascii_hexdigit())),
        BootArgumentSnafu {
            argument: "agentrun_net_v1_gateway_mac",
            reason: "six octets of two hex digits joined by `:`",
        }
    );
    for (slot, octet) in gateway_mac.iter_mut().zip(&octets) {
        *slot = u8::from_str_radix(octet, 16)
            .map_err(|_| boot_error_of("agentrun_net_v1_gateway_mac", "hex octets"))?;
    }
    let ipv4 = get("agentrun_net_v1_ipv4")
        .map(|v| NetworkAddress::parse("agentrun_net_v1_ipv4", v, false))
        .transpose()?;
    let ipv6 = get("agentrun_net_v1_ipv6")
        .map(|v| NetworkAddress::parse("agentrun_net_v1_ipv6", v, true))
        .transpose()?;
    let dns = get("agentrun_net_v1_dns")
        .map(|v| {
            v.parse::<IpAddr>()
                .map_err(|_| boot_error_of("agentrun_net_v1_dns", "one address"))
        })
        .transpose()?;
    for (key, _) in args {
        ensure!(
            matches!(
                *key,
                "agentrun_net_v1_mtu"
                    | "agentrun_net_v1_gateway_mac"
                    | "agentrun_net_v1_ipv4"
                    | "agentrun_net_v1_ipv6"
                    | "agentrun_net_v1_dns"
            ),
            BootArgumentSnafu {
                argument: *key,
                reason: "not a network argument of version 1",
            }
        );
    }
    let network = NetworkArguments {
        mtu,
        gateway_mac,
        ipv4,
        ipv6,
        dns,
    };
    network.check()?;
    Ok(Some(network))
}

/// Decimal digits only: no sign, no space.
fn decimal<T: std::str::FromStr>(text: &str) -> Option<T> {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn boot_error_of(argument: &str, reason: &str) -> Error {
    BootArgumentSnafu { argument, reason }.build()
}

fn boot_error<T>(argument: &str, reason: &str) -> Result<T, Error> {
    Err(boot_error_of(argument, reason))
}

#[cfg(test)]
#[path = "boot.test.rs"]
mod tests;
