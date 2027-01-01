//! The typed node file: every section, parsed from TOML with unknown keys refused, every
//! default, every bound and every combination rule; the view each process reads; the tenants a
//! standalone node serves; and the development profile.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use agentrun_identity::TenantId;
use agentrun_network_policy::Cidr;
use serde::Deserialize;
use snafu::ResultExt;

use crate::capacity::{CapacitySettings, DiagnosticsSettings, MachineSettings};
use crate::cpu::CpuTemplateSettings;
use crate::error::{InvalidSnafu, ParseSnafu, Result};
use crate::lifecycle::{
    ClassesSettings, HydrationSettings, LifecycleSettings, LocalCowSettings, PublicationSettings,
    ReclaimSettings, SnapshotMode, SnapshotSettings, WarmSettings,
};
use crate::metrics::MetricsSettings;
use crate::network::{NetworkSettings, PoolSettings};
use crate::node::{
    AdmissionSettings, ApiSettings, AuthSettings, MAX_NETWORK_SLOTS_LIMIT, NodeSettings, TicketKey,
    TlsSettings, check_host_port,
};
use crate::remote::{
    RemoteBlockSettings, RemoteMemorySettings, RemoteReadSettings, RemoteSettings,
};
use crate::storage::{
    ArtifactStorageSettings, MigrationSettings, MountsSettings, ReplicaSettings, TemplateSettings,
};
use crate::values::{Check, Listen, Transport};
use crate::vmm::{Backend, VmmSettings};

/// The node file's default path.
pub const DEFAULT_PATH: &str = "/etc/agentrun/config.toml";

/// The conntrack zones the kernel tells apart, the uplink's included: each slot generation has
/// one of its own.
const CONNTRACK_ZONES: u128 = 1 << 16;

/// The `sun_path` limit of a Unix socket path, its terminating NUL included.
pub const SUN_PATH_MAX: usize = 108;

/// What a per-VM socket path adds to the system directory, at its longest: `/vms/`, a backend
/// ID (`fc-`, 16 hex digits, `-`, a sequence of up to 10 digits), `/`, and the longest socket
/// name (`vsock.sock_` and a 10-digit port).
pub const VM_SOCKET_SUFFIX_MAX: usize =
    "/vms/".len() + 3 + 16 + 1 + 10 + 1 + "vsock.sock_".len() + 10;

/// The node's configuration: one file for the control, remote and network processes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeConfiguration {
    /// `[node]`.
    pub node: NodeSettings,
    /// `[admission]`.
    pub admission: AdmissionSettings,
    /// `[api]`.
    pub api: ApiSettings,
    /// `[tls]`: the node's identity.
    pub tls: Option<TlsSettings>,
    /// `[auth]`.
    pub auth: AuthSettings,
    /// `[machine]`.
    pub machine: MachineSettings,
    /// `[diagnostics]`.
    pub diagnostics: DiagnosticsSettings,
    /// `[capacity]`.
    pub capacity: CapacitySettings,
    /// `[lifecycle]`.
    pub lifecycle: LifecycleSettings,
    /// `[classes]`.
    pub classes: ClassesSettings,
    /// `[warm]`.
    pub warm: WarmSettings,
    /// `[hydration]`.
    pub hydration: HydrationSettings,
    /// `[publication]`.
    pub publication: PublicationSettings,
    /// `[snapshot]`.
    pub snapshot: SnapshotSettings,
    /// `[reclaim]`.
    pub reclaim: ReclaimSettings,
    /// `[local_cow]`.
    pub local_cow: LocalCowSettings,
    /// `[vmm]`.
    pub vmm: VmmSettings,
    /// `[cpu]`: the CPU template catalog.
    pub cpu: CpuTemplateSettings,
    /// `[remote]`.
    pub remote: RemoteSettings,
    /// `[remote_block]`.
    pub remote_block: RemoteBlockSettings,
    /// `[remote_memory]`.
    pub remote_memory: RemoteMemorySettings,
    /// `[remote_read]`.
    pub remote_read: RemoteReadSettings,
    /// `[pool]`.
    pub pool: PoolSettings,
    /// `[network]`.
    pub network: NetworkSettings,
    /// `[mounts]`.
    pub mounts: MountsSettings,
    /// `[artifact_storage]`.
    pub artifact_storage: ArtifactStorageSettings,
    /// `[template]`.
    pub template: TemplateSettings,
    /// `[migration]`.
    pub migration: MigrationSettings,
    /// `[replica]`.
    pub replica: ReplicaSettings,
    /// `[metrics]`: the files the control process writes its metrics to.
    pub metrics: MetricsSettings,
}

impl Default for NodeConfiguration {
    /// Every default. Not valid alone: `api.listen` and `vmm.backend` have none, and a
    /// standalone node names its ticket seed.
    fn default() -> Self {
        NodeConfiguration {
            node: NodeSettings::default(),
            admission: AdmissionSettings::default(),
            api: ApiSettings::default(),
            tls: None,
            auth: AuthSettings::default(),
            machine: MachineSettings::default(),
            diagnostics: DiagnosticsSettings::default(),
            capacity: CapacitySettings::default(),
            lifecycle: LifecycleSettings::default(),
            classes: ClassesSettings::default(),
            warm: WarmSettings::default(),
            hydration: HydrationSettings::default(),
            publication: PublicationSettings::default(),
            snapshot: SnapshotSettings::default(),
            reclaim: ReclaimSettings::default(),
            local_cow: LocalCowSettings::default(),
            vmm: VmmSettings::default(),
            cpu: CpuTemplateSettings::default(),
            remote: RemoteSettings::default(),
            remote_block: RemoteBlockSettings::default(),
            remote_memory: RemoteMemorySettings::default(),
            remote_read: RemoteReadSettings::default(),
            pool: PoolSettings::default(),
            network: NetworkSettings::default(),
            mounts: MountsSettings::default(),
            artifact_storage: ArtifactStorageSettings::default(),
            template: TemplateSettings::default(),
            migration: MigrationSettings::default(),
            replica: ReplicaSettings::default(),
            metrics: MetricsSettings::default(),
        }
    }
}

/// Where a standalone tenant's bearer token comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenSource {
    /// A file that holds it.
    File(PathBuf),
    /// An environment variable that holds it.
    Env(String),
}

/// A tenant a standalone node serves on its tenant API.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StandaloneTenant {
    /// The tenant.
    pub id: TenantId,
    /// Its token's source.
    pub token: TokenSource,
}

impl NodeConfiguration {
    /// Parses and validates the node file's text: an unknown key, a value out of range and an
    /// incompatible combination each refuse it, and every violation is named.
    pub fn parse(text: &str) -> Result<Self> {
        let configuration: NodeConfiguration = toml::from_str(text).context(ParseSnafu)?;
        configuration.validate()?;
        Ok(configuration)
    }

    /// Checks every bound and combination rule that needs no host.
    pub fn validate(&self) -> Result<()> {
        let mut check = Check::default();
        self.node.check(&mut check);
        self.auth.check(&mut check);
        self.machine.check(&mut check);
        self.capacity.check(&mut check);
        self.diagnostics
            .check(&mut check, self.capacity.disk.node_reserve_mib);
        self.lifecycle.check(&mut check);
        self.classes
            .check(self.network.native.workers.flows_in_reach(), &mut check);
        self.warm.check(&mut check);
        self.hydration.check(&mut check);
        self.publication.check(&mut check);
        self.snapshot.check(&mut check);
        self.reclaim.check(&mut check);
        self.local_cow.check(&mut check);
        self.vmm.check(&mut check);
        self.vmm.check_machine(&self.machine, &mut check);
        self.cpu.check(&mut check);
        self.remote.check(&mut check);
        self.remote_block.check(&mut check);
        self.remote_memory.check(&mut check);
        self.remote_read.check(&mut check);
        self.pool.check(&mut check);
        self.network.check(&mut check);
        self.mounts.check(&mut check);
        self.artifact_storage.check(&mut check);
        self.template.check(&mut check);
        self.migration.check(&mut check);
        self.replica.check(&mut check);
        self.metrics.check(&self.node.run_dir, &mut check);
        self.check_mode(&mut check);
        self.check_listeners(&mut check);
        self.check_combinations(&mut check);
        self.check_soliciting_guests(&mut check);
        self.check_directories(&mut check);
        check
            .finish()
            .map_err(|violations| InvalidSnafu { violations }.build())
    }

    /// The mode's rules: a configuration that mixes standalone and managed is refused.
    fn check_mode(&self, check: &mut Check) {
        let node = &self.node;
        let auth = &self.auth;
        if node.managed {
            for (key, missing) in [
                ("node.control_plane_url", node.control_plane_url.is_none()),
                ("node.fact_listen", node.fact_listen.is_none()),
                ("node.node_token_file", node.node_token_file.is_none()),
            ] {
                if missing {
                    check.fail(key, "required on a managed node");
                }
            }
            if !auth.tenants.is_empty() {
                check.fail("auth.tenants", "a managed node serves no tenant API: empty");
            }
            if auth.ticket_keys.is_empty() {
                check.fail(
                    "auth.ticket_keys",
                    "a managed node lists the cell's ticket keys",
                );
            }
            if auth.ticket_seed_file.is_some() || auth.ticket_kid.is_some() {
                check.fail("auth.ticket_seed_file", "a managed node signs no ticket");
            }
            if !self.mounts.providers.is_empty() && !self.mounts.allow_shared_mount_server {
                check.fail(
                    "mounts.providers",
                    "one process of the node holds the credentials of all its tenants: a managed \
                     node takes it with mounts.allow_shared_mount_server = true",
                );
            }
            if !self.mounts.host_paths.is_empty() {
                check.fail(
                    "mounts.host_paths",
                    "a managed node mounts no path of its host: empty",
                );
            }
            if self.classes.sets_a_rate() {
                check.fail("classes", "a managed node refuses rates here");
            }
            if self.classes.names_flows() {
                check.fail("classes", "a managed node refuses ceilings of flows here");
            }
            if matches!(self.api.listen, Some(Listen::Unix(_))) {
                check.fail("api.listen", "a managed node's control listener is TCP");
            }
            if self.api.listen.as_ref().is_some_and(Listen::is_wildcard)
                && self.api.advertise.is_none()
            {
                check.fail(
                    "api.advertise",
                    "required on a managed node with a wildcard listen",
                );
            }
        } else {
            for (key, named) in [
                ("node.control_plane_url", node.control_plane_url.is_some()),
                ("node.node_token_file", node.node_token_file.is_some()),
            ] {
                if named {
                    check.fail(key, "a standalone node registers with no control plane");
                }
            }
            match (&auth.ticket_seed_file, &auth.ticket_kid) {
                (Some(_), Some(kid)) => {
                    if !auth.ticket_keys.iter().any(|key| &key.kid == kid) {
                        check.fail(
                            "auth.ticket_keys",
                            "a standalone node lists the public half of its own ticket key",
                        );
                    }
                }
                _ => check.fail(
                    "auth.ticket_seed_file",
                    "a standalone node signs tickets: name the seed and its kid",
                ),
            }
        }
        if let Some(url) = &node.control_plane_url {
            if let Some(rest) = url.strip_prefix("https://") {
                if self.tls.is_none() {
                    check.fail("tls", "an https control_plane_url needs [tls]");
                }
                check.not_empty("node.control_plane_url", rest);
            } else if let Some(rest) = url.strip_prefix("http://") {
                check.not_empty("node.control_plane_url", rest);
            } else {
                check.fail("node.control_plane_url", "an http or https URL");
            }
        }
        if let Some(file) = &node.node_token_file {
            check.absolute("node.node_token_file", file);
        }
    }

    fn check_listeners(&self, check: &mut Check) {
        match &self.api.listen {
            None => check.fail("api.listen", "required"),
            Some(listen) => {
                if self.api.transport == Transport::LoopbackCleartext && !listen.is_loopback() {
                    check.fail(
                        "api.transport",
                        "loopback-cleartext on a listener that is not loopback",
                    );
                }
            }
        }
        if let Some(advertise) = &self.api.advertise {
            check_host_port(check, "api.advertise", advertise);
        }
        if self.api.transport.needs_identity() && self.tls.is_none() {
            check.fail(
                "tls",
                "the control listener serves TLS: name the node's identity",
            );
        }
        if let Some(fact) = self.node.fact_listen {
            match self.node.fact_transport {
                Transport::LoopbackCleartext if !fact.ip().is_loopback() => check.fail(
                    "node.fact_transport",
                    "loopback-cleartext on a listener that is not loopback",
                ),
                transport if transport.needs_identity() && self.tls.is_none() => check.fail(
                    "tls",
                    "the fact listener serves TLS: name the node's identity",
                ),
                _ => {}
            }
        }
        if let Some(tls) = &self.tls {
            for (key, path) in [
                ("tls.cert_file", &tls.cert_file),
                ("tls.key_file", &tls.key_file),
                ("tls.ca_file", &tls.ca_file),
            ] {
                check.absolute(key, path);
            }
        }
    }

    fn check_combinations(&self, check: &mut Check) {
        // The node's own templates boot from its tools drive on a backend that boots one.
        let real = matches!(
            self.vmm.backend,
            Some(crate::vmm::Backend::Firecracker | crate::vmm::Backend::CloudHv)
        );
        if real && !self.template.artifacts.is_empty() && self.vmm.tools_drive.is_none() {
            check.fail(
                "vmm.tools_drive",
                "required where template.artifacts names a template",
            );
        }
        if self.capacity.memory.overcommit > 1.0 && !self.machine.balloon_free_page_reporting {
            check.fail(
                "capacity.memory.overcommit",
                "above 1 needs machine.balloon_free_page_reporting",
            );
        }
        let slots = self.admission.max_network_slots;
        check.at_most(
            "admission.max_network_slots",
            slots,
            MAX_NETWORK_SLOTS_LIMIT,
        );
        let native = &self.network.native;
        if native.enabled {
            check.at_least("admission.max_network_slots", slots, 1);
            if let Some(capacity) = native.transit_capacity() {
                // The native slots, the pooled processes', the stocked ones and the uplink share
                // the transit pools and the conntrack zones.
                let pooled = u64::from(self.pooled_slots());
                let needed = u128::from(slots) + u128::from(pooled) + 1;
                if needed > capacity.min(CONNTRACK_ZONES) {
                    check.fail(
                        "admission.max_network_slots",
                        format!(
                            "{slots} slots, {pooled} pooled ones and the uplink need {needed} \
                             transit generations; the pools hold {capacity}, and the kernel \
                             tells {CONNTRACK_ZONES} apart",
                        ),
                    );
                }
            }
        }
        match self.vmm.backend {
            Some(Backend::Firecracker) => {
                if !native.enabled {
                    check.fail("network.native.enabled", "required with Firecracker");
                }
                if self.snapshot.mode == SnapshotMode::Full {
                    check.fail("snapshot.mode", "full is refused on Firecracker");
                }
            }
            Some(Backend::CloudHv) => {
                if !matches!(self.snapshot.mode, SnapshotMode::Full | SnapshotMode::Anon) {
                    check.fail(
                        "snapshot.mode",
                        "Cloud Hypervisor runs only with full or anon",
                    );
                }
                if self.classes.sets_a_rate() {
                    check.fail(
                        "classes",
                        "Cloud Hypervisor applies no rate and refuses them",
                    );
                }
            }
            Some(Backend::Simulated | Backend::Auto) | None => {}
        }
        // A catalog needs a backend that applies it: Firecracker reads the host through its
        // CPU template helper.
        if self.cpu.has_catalog() {
            match self.vmm.backend {
                Some(Backend::Simulated) => check.fail(
                    "cpu.templates",
                    "the simulated backend applies no CPU template",
                ),
                Some(Backend::Firecracker)
                    if self.vmm.firecracker.cpu_template_helper.is_none() =>
                {
                    check.fail(
                        "vmm.firecracker.cpu_template_helper",
                        "required where cpu.templates names a catalog",
                    );
                }
                _ => {}
            }
        }
    }

    /// What Android needs of a network without IPv4, which it holds for up only with a global
    /// address and a resolver. With neither rule kept, no guest of the node is ever ready.
    fn check_soliciting_guests(&self, check: &mut Check) {
        if !self.guests_solicit() {
            return;
        }
        let native = &self.network.native;
        if let Ok(IpAddr::V6(link)) =
            Cidr::parse(&native.guest_ipv6_cidr).map(|cidr| cidr.network())
            && link.is_unique_local()
        {
            check.fail(
                "network.native.guest_ipv6_cidr",
                "a unique local address, which an Android guest without IPv4 does not take as \
                 global: give its guests a /126 of the operator's own global addresses",
            );
        }
        check.rule(
            native.dns_resolver.is_ipv6(),
            "network.native.dns_resolver",
            "an IPv6 address: an Android guest without IPv4 is told its resolver by a router's \
             advertisement, which names no other",
        );
    }

    fn check_directories(&self, check: &mut Check) {
        let node = &self.node;
        check.absolute("node.system_dir", &node.system_dir);
        check.absolute("node.run_dir", &node.run_dir);
        let data_dirs = node.data_dirs();
        for dir in &data_dirs {
            check.absolute("node.data_dirs", dir);
        }
        for (index, dir) in data_dirs.iter().enumerate() {
            for other in &data_dirs[index + 1..] {
                if dir.starts_with(other) || other.starts_with(dir) {
                    check.fail(
                        "node.data_dirs",
                        format!(
                            "{} and {} are one inside the other",
                            dir.display(),
                            other.display()
                        ),
                    );
                }
            }
        }
        let system = &node.system_dir;
        if !data_dirs.iter().any(|dir| dir == system) {
            if data_dirs.iter().any(|dir| system.starts_with(dir)) {
                check.fail(
                    "node.system_dir",
                    "inside a data directory it does not equal",
                );
            }
            if data_dirs.iter().any(|dir| dir.starts_with(system)) {
                check.fail(
                    "node.system_dir",
                    "holds a data directory it does not equal",
                );
            }
        }
        let longest = system.as_os_str().len() + VM_SOCKET_SUFFIX_MAX;
        if longest >= SUN_PATH_MAX {
            check.fail(
                "node.system_dir",
                format!(
                    "a per-VM socket path under it takes up to {longest} bytes; sun_path holds {}",
                    SUN_PATH_MAX - 1
                ),
            );
        }
        if node.managed
            && let Some(root) = &self.artifact_storage.root
        {
            let mut node_dirs = data_dirs.iter().chain([&node.system_dir, &node.run_dir]);
            if let Some(dir) = node_dirs.find(|dir| root.starts_with(dir)) {
                check.fail(
                    "artifact_storage.root",
                    format!("a managed node's artifact root is under {}", dir.display()),
                );
            }
        }
        // Which filesystem a directory or a volume is on, and so which volume holds a data
        // directory, only the host tells: the node checks them by device at start.
    }

    /// The tenants a standalone node serves; none on a managed node.
    pub fn tenants(&self) -> Vec<StandaloneTenant> {
        if self.node.managed {
            return Vec::new();
        }
        self.auth
            .tenants
            .iter()
            .filter_map(|tenant| {
                let id = TenantId::parse(&tenant.name).ok()?;
                let token = match (&tenant.token_file, &tenant.token_env) {
                    (Some(file), None) => TokenSource::File(file.clone()),
                    (None, Some(variable)) => TokenSource::Env(variable.clone()),
                    _ => return None,
                };
                Some(StandaloneTenant { id, token })
            })
            .collect()
    }

    /// Whether the node's guests solicit a router: Android's, where they have no IPv4. Over IPv6
    /// Android learns its resolver from a router's advertisement alone.
    pub fn guests_solicit(&self) -> bool {
        let native = &self.network.native;
        self.vmm.boots_android() && native.enabled && !native.guest_profile.ipv4()
    }

    /// The slots a full stock and a full process pool hold beside those of the sandboxes.
    pub fn pooled_slots(&self) -> u32 {
        let pool = &self.pool;
        pool.process
            .high_watermark
            .saturating_add(pool.slot.high_watermark)
    }

    /// The size of the node's guests, in MiB, where the node file tells it: a guest of another
    /// system than plain Linux is about as large as the default. Linux guests are of any size, and
    /// many are far below the default.
    pub fn guests_mem_mib(&self) -> Option<u64> {
        let uefi =
            self.vmm.backend == Some(Backend::CloudHv) && self.vmm.cloud_hv.runtime.is_uefi();
        (uefi || self.vmm.boots_android()).then_some(self.machine.default_mem_mib)
    }

    /// The artifact root: the configured one, or `artifacts` in the first data directory.
    pub fn artifact_root(&self) -> PathBuf {
        match &self.artifact_storage.root {
            Some(root) => root.clone(),
            None => self.node.data_dirs().first().map_or_else(
                || self.node.system_dir.join("artifacts"),
                |dir| dir.join("artifacts"),
            ),
        }
    }

    /// What the control process reads.
    pub fn control(&self) -> ControlSection<'_> {
        ControlSection {
            node: &self.node,
            admission: &self.admission,
            api: &self.api,
            tls: self.tls.as_ref(),
            auth: &self.auth,
            machine: &self.machine,
            diagnostics: &self.diagnostics,
            capacity: &self.capacity,
            lifecycle: &self.lifecycle,
            classes: &self.classes,
            warm: &self.warm,
            publication: &self.publication,
            snapshot: &self.snapshot,
            reclaim: &self.reclaim,
            local_cow: &self.local_cow,
            vmm: &self.vmm,
            cpu: &self.cpu,
            pool: &self.pool,
            network: &self.network,
            mounts: &self.mounts,
            artifact_storage: &self.artifact_storage,
            template: &self.template,
            migration: &self.migration,
            replica: &self.replica,
            remote_block: &self.remote_block,
        }
    }

    /// What the remote process reads.
    pub fn remote(&self) -> RemoteSection<'_> {
        RemoteSection {
            node: &self.node,
            capacity: &self.capacity,
            hydration: &self.hydration,
            publication: &self.publication,
            snapshot: &self.snapshot,
            remote: &self.remote,
            remote_block: &self.remote_block,
            remote_memory: &self.remote_memory,
            remote_read: &self.remote_read,
            pool: &self.pool,
            artifact_storage: &self.artifact_storage,
        }
    }

    /// What the network process reads: no secret, so it can sign no ticket.
    pub fn net(&self) -> NetSection<'_> {
        NetSection {
            node_id: &self.node.node_id,
            run_dir: &self.node.run_dir,
            system_dir: &self.node.system_dir,
            stop_drain_secs: self.node.stop_drain_secs,
            landlock: self.node.landlock,
            network: &self.network,
            ticket_keys: &self.auth.ticket_keys,
            ticket_clock_skew_secs: self.auth.ticket_clock_skew_secs,
        }
    }
}

/// The control process's view of the node file.
#[derive(Clone, Copy, Debug)]
pub struct ControlSection<'a> {
    /// `[node]`.
    pub node: &'a NodeSettings,
    /// `[admission]`.
    pub admission: &'a AdmissionSettings,
    /// `[api]`.
    pub api: &'a ApiSettings,
    /// `[tls]`.
    pub tls: Option<&'a TlsSettings>,
    /// `[auth]`.
    pub auth: &'a AuthSettings,
    /// `[machine]`.
    pub machine: &'a MachineSettings,
    /// `[diagnostics]`.
    pub diagnostics: &'a DiagnosticsSettings,
    /// `[capacity]`.
    pub capacity: &'a CapacitySettings,
    /// `[lifecycle]`.
    pub lifecycle: &'a LifecycleSettings,
    /// `[classes]`.
    pub classes: &'a ClassesSettings,
    /// `[warm]`.
    pub warm: &'a WarmSettings,
    /// `[publication]`.
    pub publication: &'a PublicationSettings,
    /// `[snapshot]`.
    pub snapshot: &'a SnapshotSettings,
    /// `[reclaim]`.
    pub reclaim: &'a ReclaimSettings,
    /// `[local_cow]`.
    pub local_cow: &'a LocalCowSettings,
    /// `[vmm]`.
    pub vmm: &'a VmmSettings,
    /// `[cpu]`: the CPU template catalog.
    pub cpu: &'a CpuTemplateSettings,
    /// `[pool]`.
    pub pool: &'a PoolSettings,
    /// `[network]`: native networking's policy and slots.
    pub network: &'a NetworkSettings,
    /// `[mounts]`.
    pub mounts: &'a MountsSettings,
    /// `[artifact_storage]`.
    pub artifact_storage: &'a ArtifactStorageSettings,
    /// `[template]`.
    pub template: &'a TemplateSettings,
    /// `[migration]`.
    pub migration: &'a MigrationSettings,
    /// `[replica]`.
    pub replica: &'a ReplicaSettings,
    /// `[remote_block]`: the bounds of a persistent root's cuts and the maintenance period.
    pub remote_block: &'a RemoteBlockSettings,
}

/// The remote process's view of the node file.
#[derive(Clone, Copy, Debug)]
pub struct RemoteSection<'a> {
    /// `[node]`: its directories.
    pub node: &'a NodeSettings,
    /// `[capacity]`: the disk watermarks.
    pub capacity: &'a CapacitySettings,
    /// `[hydration]`.
    pub hydration: &'a HydrationSettings,
    /// `[publication]`.
    pub publication: &'a PublicationSettings,
    /// `[snapshot]`.
    pub snapshot: &'a SnapshotSettings,
    /// `[remote]`.
    pub remote: &'a RemoteSettings,
    /// `[remote_block]`.
    pub remote_block: &'a RemoteBlockSettings,
    /// `[remote_memory]`.
    pub remote_memory: &'a RemoteMemorySettings,
    /// `[remote_read]`.
    pub remote_read: &'a RemoteReadSettings,
    /// `[pool]`: the ublk stock.
    pub pool: &'a PoolSettings,
    /// `[artifact_storage]`.
    pub artifact_storage: &'a ArtifactStorageSettings,
}

/// The network process's view of the node file. It holds no token and no ticket seed.
#[derive(Clone, Copy, Debug)]
pub struct NetSection<'a> {
    /// `node.node_id`.
    pub node_id: &'a str,
    /// `node.run_dir`.
    pub run_dir: &'a Path,
    /// `node.system_dir`: the VMs' sockets.
    pub system_dir: &'a Path,
    /// `node.stop_drain_secs`.
    pub stop_drain_secs: u64,
    /// `node.landlock`.
    pub landlock: crate::values::Choice,
    /// `[network]`.
    pub network: &'a NetworkSettings,
    /// `auth.ticket_keys`: the public keys tickets are verified with.
    pub ticket_keys: &'a [TicketKey],
    /// `auth.ticket_clock_skew_secs`.
    pub ticket_clock_skew_secs: u64,
}

/// The development profile (`agentrund --dev`): a standalone node on the simulated backend,
/// listening on loopback, with every directory under one root. Its processes request no CPU: the
/// simulated guests take none, and the default requests leave a host of 4 CPUs none to sell.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DevProfile {
    /// The root every directory of the profile is under.
    pub root: PathBuf,
    /// The control listener.
    pub listen: std::net::SocketAddr,
}

impl DevProfile {
    /// The profile's configuration: valid as it is.
    pub fn configuration(&self) -> NodeConfiguration {
        let mut configuration = NodeConfiguration::default();
        configuration.node.system_dir = self.root.join("system");
        configuration.node.run_dir = self.root.join("run");
        configuration.api.listen = Some(Listen::Tcp(self.listen));
        configuration.vmm.backend = Some(Backend::Simulated);
        let components = &mut configuration.capacity.components;
        components.control.cpu_millicores = 0;
        components.remote.cpu_millicores = 0;
        components.network.cpu_millicores = 0;
        configuration.auth.ticket_seed_file = Some(self.root.join("system/ticket.seed"));
        configuration.auth.ticket_kid = Some("dev".into());
        configuration.auth.ticket_keys = vec![TicketKey {
            kid: "dev".into(),
            public_key_file: self.root.join("system/ticket.pub"),
        }];
        configuration.network.ingress.forwarded_metadata_key_file =
            self.root.join("system/ingress-forwarding.key");
        configuration
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
