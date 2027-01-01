//! The `network` and `pool` sections: native networking, owner ingress, the audit, probes, and
//! the stocks of slots, VMM processes and ublk devices.

use std::net::SocketAddr;
use std::path::PathBuf;

use agentrun_network_policy::{Cidr, DirectSelector, Family, Nat64Prefix, PolicyError};
use agentrun_vmm_ir::VSOCK_SESSIONS;
use serde::Deserialize;

use crate::values::{Check, Choice, Listen, Transport, socket_address};

/// The `[network]` section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NetworkSettings {
    /// Native networking.
    pub native: NativeSettings,
    /// The inline policy document of the network a standalone create that names none runs
    /// under (`[network.default_policy]`), kept as written; none is an empty selection. The
    /// node refuses to start where it is no policy document.
    pub default_policy: Option<toml::Table>,
    /// The always-denied destinations.
    pub deny_always_file: Option<PathBuf>,
    /// Internal destinations allowed.
    pub internal_allow_file: Option<PathBuf>,
    /// The NAT64 prefixes of the node's networks: a destination under one, as one under the
    /// well-known prefix, is judged by the IPv4 address it embeds too.
    pub nat64: Vec<Cidr>,
    /// Workers of the network process's runtime.
    pub serving_threads: u32,
    /// The network process's metrics.
    #[serde(deserialize_with = "socket_address")]
    pub metrics_listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens for them, one a line. A listener that other
    /// hosts reach needs one, or `metrics_open`.
    pub metrics_token_file: Option<PathBuf>,
    /// Whether they are for whoever reaches the listener, where other hosts do.
    pub metrics_open: bool,
    /// Owner ingress.
    pub ingress: IngressSettings,
    /// The egress audit.
    pub audit: AuditSettings,
    /// The endpoints the probes dial.
    pub probes: ProbeSettings,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        NetworkSettings {
            native: NativeSettings::default(),
            default_policy: None,
            deny_always_file: None,
            internal_allow_file: None,
            nat64: Vec::new(),
            serving_threads: 16,
            metrics_listen: SocketAddr::from(([127, 0, 0, 1], 2_676)),
            metrics_token_file: None,
            metrics_open: false,
            ingress: IngressSettings::default(),
            audit: AuditSettings::default(),
            probes: ProbeSettings::default(),
        }
    }
}

/// The address families a guest's link carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GuestProfile {
    /// IPv4 and IPv6.
    #[default]
    DualStack,
    /// IPv4 only.
    Ipv4Only,
    /// IPv6 only.
    Ipv6Only,
}

impl GuestProfile {
    /// Whether the profile carries IPv4.
    pub const fn ipv4(self) -> bool {
        matches!(self, GuestProfile::DualStack | GuestProfile::Ipv4Only)
    }

    /// Whether the profile carries IPv6.
    pub const fn ipv6(self) -> bool {
        matches!(self, GuestProfile::DualStack | GuestProfile::Ipv6Only)
    }
}

/// `[network.native]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NativeSettings {
    /// Native networking: required with Firecracker.
    pub enabled: bool,
    /// The guest's address families.
    pub guest_profile: GuestProfile,
    /// The IPv4 transit pool.
    pub ipv4_cidr: String,
    /// The IPv6 transit pool.
    pub ipv6_cidr: String,
    /// The fixed IPv4 guest link.
    pub guest_ipv4_cidr: String,
    /// The fixed IPv6 guest link.
    pub guest_ipv6_cidr: String,
    /// The upstream resolver of a network that names no DNS servers.
    #[serde(deserialize_with = "socket_address")]
    pub dns_resolver: SocketAddr,
    /// The network process's account.
    pub net_uid: Option<u32>,
    /// The control process's account.
    pub control_uid: Option<u32>,
    /// The node's packet mark range, `first-last`.
    pub marks: Option<String>,
    /// The host lock directory of mark claims.
    pub claim_directory: Option<PathBuf>,
    /// The guest link and TAP MTU.
    pub mtu: u32,
    /// The directory of compiled policy objects; `<system_dir>/network-policies` where unset.
    pub policy_directory: Option<PathBuf>,
    /// TCP that the kernel forwards past the egress workers, each a network with its ports
    /// (`10.20.0.0/16:443,9000-9003`, `[fd12::/48]:443`), for a sandbox whose policy allows all of
    /// it: none where empty.
    pub trusted_direct: Vec<String>,
    /// The hub's limits of each guest.
    pub hub: HubSettings,
    /// Egress workers.
    pub workers: WorkerSettings,
}

impl NativeSettings {
    /// The selectors that `trusted_direct` names. Whether a node may have them is judged with its
    /// deny set.
    pub fn direct_selectors(&self) -> Result<Vec<DirectSelector>, PolicyError> {
        let named = self.trusted_direct.iter();
        named.map(|selector| selector.parse()).collect()
    }
}

impl Default for NativeSettings {
    fn default() -> Self {
        NativeSettings {
            enabled: false,
            guest_profile: GuestProfile::DualStack,
            ipv4_cidr: "10.240.0.0/16".into(),
            ipv6_cidr: "fd42:7362:6e61::/48".into(),
            guest_ipv4_cidr: "169.254.0.20/30".into(),
            guest_ipv6_cidr: "fd42:7362:6e62:ffff::/126".into(),
            dns_resolver: SocketAddr::from(([1, 1, 1, 1], 53)),
            net_uid: None,
            control_uid: None,
            marks: None,
            claim_directory: None,
            mtu: 1_500,
            policy_directory: None,
            trusted_direct: Vec::new(),
            hub: HubSettings::default(),
            workers: WorkerSettings::default(),
        }
    }
}

/// `[network.native.hub]`: what one guest may take of what all guests of the node share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HubSettings {
    /// New TCP connections a second one guest may open, and as many new flows of every other
    /// protocol beside them.
    pub flows_per_second: u64,
    /// The burst of each of the two.
    pub flow_burst: u32,
}

impl Default for HubSettings {
    fn default() -> Self {
        HubSettings {
            flows_per_second: 500,
            flow_burst: 2_000,
        }
    }
}

/// The connections a worker's listener holds that it did not accept yet.
const LISTENER_BACKLOG: u64 = 4_096;

/// The seconds of a guest's rate a listener holds beside its burst: how long a worker may be slow.
const BACKLOG_SECONDS: u64 = 4;

/// `[network.native.workers]`: egress workers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkerSettings {
    /// The executable a worker runs from: retained by digest, so replacing the installed file
    /// makes a new version. Absent, the control process's `argv[0]` as given, which must then
    /// be absolute.
    pub binary: Option<PathBuf>,
    /// Executions a worker group serves.
    pub max_executions: u32,
    /// Worker processes.
    pub max_processes: u32,
    /// Flows of a worker: half of them in equal parts, one for each of its executions, the rest
    /// for whichever asks first. An inspected HTTP connection counts twice.
    pub max_flows: u32,
    /// Flows of one execution.
    pub max_flows_per_sandbox: u32,
    /// A worker's memory limit, in MiB. It holds every flow at its worst.
    pub memory_max_mib: u64,
    /// Empty groups of the active version kept prepared; 0 keeps as many as
    /// `node.max_concurrent_restores` executions fill.
    pub spare_groups: u32,
}

impl Default for WorkerSettings {
    fn default() -> Self {
        WorkerSettings {
            binary: None,
            max_executions: 50,
            max_processes: 256,
            max_flows: 12_800,
            max_flows_per_sandbox: 1_024,
            memory_max_mib: 2_560,
            spare_groups: 0,
        }
    }
}

/// What one flow of an egress worker takes of its memory at the worst, in KiB: a relayed
/// connection whose ends both write little by little and neither reads.
pub const WORKER_FLOW_KIB: u64 = 184;

/// What an egress worker takes beside its flows, in MiB: 64 of them are the policies of its
/// sandboxes.
const WORKER_BASE_MIB: u64 = 230;

impl WorkerSettings {
    /// The flows one execution can have at once at most, whatever it is allowed: its part, and
    /// the half of the worker's flows that is nobody's.
    pub fn flows_in_reach(&self) -> u32 {
        let part = self.max_flows / 2 / self.max_executions.max(1);
        self.max_flows - part * self.max_executions.saturating_sub(1)
    }

    fn check(&self, check: &mut Check) {
        check.at_least(
            "network.native.workers.max_flows",
            u64::from(self.max_flows),
            2 * u64::from(self.max_executions),
        );
        check.at_least(
            "network.native.workers.max_flows_per_sandbox",
            self.max_flows_per_sandbox,
            1,
        );
        check.at_most(
            "network.native.workers.max_flows_per_sandbox",
            self.max_flows_per_sandbox,
            self.max_flows,
        );
        let needed =
            (u64::from(self.max_flows) * WORKER_FLOW_KIB).div_ceil(1_024) + WORKER_BASE_MIB;
        if self.memory_max_mib < needed {
            check.fail(
                "network.native.workers.memory_max_mib",
                format!(
                    "is at least {needed} for network.native.workers.max_flows = {}: one flow \
                     takes up to {WORKER_FLOW_KIB} KiB, and the worker {WORKER_BASE_MIB} MiB beside them",
                    self.max_flows
                ),
            );
        }
    }

    /// The empty groups kept prepared on a node that admits `max_concurrent_restores`
    /// restores at once: the configured count, else one for every `max_executions` restores.
    pub fn spares(&self, max_concurrent_restores: u64) -> u32 {
        if self.spare_groups > 0 {
            return self.spare_groups;
        }
        let per = u64::from(self.max_executions.max(1));
        u32::try_from(max_concurrent_restores.div_ceil(per)).unwrap_or(u32::MAX)
    }
}

/// The smallest MTU the guest link takes: IPv6's minimum.
pub const MTU_MIN: u32 = 1_280;
/// The largest MTU the guest link takes.
pub const MTU_MAX: u32 = 9_216;

impl NativeSettings {
    /// The generations the transit pools hold: one IPv4 /31 and one IPv6 /126 each, of the
    /// families the guest profile carries.
    pub fn transit_capacity(&self) -> Option<u128> {
        let v4 = Cidr::parse(&self.ipv4_cidr).ok()?;
        let v6 = Cidr::parse(&self.ipv6_cidr).ok()?;
        let of = |cidr: Cidr, width: u32, per: u32| -> u128 {
            let free = width.saturating_sub(u32::from(cidr.prefix()));
            if free < per {
                0
            } else {
                1u128.checked_shl(free - per).unwrap_or(u128::MAX)
            }
        };
        let mut capacity = u128::MAX;
        if self.guest_profile.ipv4() {
            capacity = capacity.min(of(v4, 32, 1));
        }
        if self.guest_profile.ipv6() {
            capacity = capacity.min(of(v6, 128, 2));
        }
        Some(capacity)
    }

    pub(crate) fn check(&self, check: &mut Check) {
        for (key, text, family, prefix) in [
            (
                "network.native.ipv4_cidr",
                &self.ipv4_cidr,
                Family::V4,
                None,
            ),
            (
                "network.native.ipv6_cidr",
                &self.ipv6_cidr,
                Family::V6,
                None,
            ),
            (
                "network.native.guest_ipv4_cidr",
                &self.guest_ipv4_cidr,
                Family::V4,
                Some(30),
            ),
            (
                "network.native.guest_ipv6_cidr",
                &self.guest_ipv6_cidr,
                Family::V6,
                Some(126),
            ),
        ] {
            match Cidr::parse(text) {
                Err(_) => check.fail(key, format!("{text:?} is not a CIDR")),
                Ok(cidr) if cidr.family() != family => {
                    check.fail(key, format!("{text} is of the other family"))
                }
                Ok(cidr) if prefix.is_some_and(|prefix| cidr.prefix() != prefix) => check.fail(
                    key,
                    format!("{text} is not a /{}", prefix.unwrap_or_default()),
                ),
                Ok(_) => {}
            }
        }
        check.range("network.native.mtu", self.mtu, MTU_MIN, MTU_MAX);
        // The kernel refuses a rate of 0, and the hub's whole table with it.
        check.at_least(
            "network.native.hub.flows_per_second",
            self.hub.flows_per_second,
            1,
        );
        check.at_least("network.native.hub.flow_burst", self.hub.flow_burst, 1);
        let waiting = self
            .hub
            .flows_per_second
            .saturating_mul(BACKLOG_SECONDS)
            .saturating_add(u64::from(self.hub.flow_burst));
        if waiting > LISTENER_BACKLOG {
            check.fail(
                "network.native.hub.flow_burst",
                format!(
                    "with {BACKLOG_SECONDS} seconds of network.native.hub.flows_per_second it is \
                     {waiting}, and a worker's listener holds {LISTENER_BACKLOG} connections that wait"
                ),
            );
        }
        check.at_least(
            "network.native.workers.max_executions",
            self.workers.max_executions,
            1,
        );
        check.at_least(
            "network.native.workers.max_processes",
            self.workers.max_processes,
            1,
        );
        self.workers.check(check);
        check.at_most(
            "network.native.workers.spare_groups",
            self.workers.spare_groups,
            self.workers.max_processes,
        );
        if let Some(marks) = &self.marks {
            let valid = marks.split_once('-').is_some_and(|(first, last)| {
                match (parse_mark(first), parse_mark(last)) {
                    (Some(first), Some(last)) => first <= last,
                    _ => false,
                }
            });
            if !valid {
                check.fail("network.native.marks", "first-last, two marks in order");
            }
        }
        for (key, path) in [
            ("network.native.claim_directory", &self.claim_directory),
            ("network.native.policy_directory", &self.policy_directory),
            ("network.native.workers.binary", &self.workers.binary),
        ] {
            if let Some(path) = path {
                check.absolute(key, path);
            }
        }
        if let Err(reason) = self.direct_selectors() {
            check.fail("network.native.trusted_direct", reason.to_string());
        }
        if self.enabled {
            if self.net_uid.is_none() {
                check.fail("network.native.net_uid", "required with native networking");
            }
            if self.net_uid == Some(0) {
                // Every packet of the account that no admission sends is dropped: root's are the
                // host's own.
                check.fail("network.native.net_uid", "the network account is not root");
            }
            if self.control_uid.is_none() {
                check.fail(
                    "network.native.control_uid",
                    "required with native networking",
                );
            }
            if self.marks.is_none() {
                check.fail("network.native.marks", "required with native networking");
            }
            if self.claim_directory.is_none() {
                check.fail(
                    "network.native.claim_directory",
                    "required with native networking",
                );
            }
            if self.net_uid.is_some() && self.net_uid == self.control_uid {
                check.fail(
                    "network.native.net_uid",
                    "the network and control accounts are distinct",
                );
            }
        }
    }
}

impl NativeSettings {
    /// The admission marks `marks` names, as `(prefix, mask)`: the smallest aligned block of
    /// marks that holds `first-last`, with the admission bit (`0x80000000`) set in both; none where
    /// the node file names no range.
    pub fn mark_range(&self) -> Option<(u32, u32)> {
        const ADMISSION_BIT: u32 = 0x8000_0000;
        let (first, last) = self.marks.as_deref()?.split_once('-')?;
        let (first, last) = (parse_mark(first)?, parse_mark(last)?);
        let differ = (first ^ last) & !ADMISSION_BIT;
        let free_bits = (u32::BITS - differ.leading_zeros()).max(1);
        let block = u32::MAX.checked_shl(free_bits).unwrap_or(0);
        Some((ADMISSION_BIT | (first & block), ADMISSION_BIT | block))
    }
}

fn parse_mark(text: &str) -> Option<u32> {
    let text = text.trim();
    match text.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// `[network.ingress]`: the data-plane listener.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IngressSettings {
    /// The listener.
    pub listen: Listen,
    /// The address the public ingress dials; the listener by default.
    pub advertise: Option<String>,
    /// The listener's transport.
    pub transport: Transport,
    /// The network process's own TLS identity.
    pub tls: Option<IngressTls>,
    /// Connections of the node.
    pub max_node_connections: u32,
    /// Connections of one sandbox: at most those that its VM's vsock device has beside the node's.
    pub max_sandbox_connections: u32,
    /// The handshake bound, which also bounds a wait for a route on its way to running.
    pub handshake_timeout_ms: u64,
    /// The bound of a response's header.
    pub response_header_timeout_ms: u64,
    /// An idle stream's bound, in seconds.
    pub stream_idle_timeout_secs: u64,
    /// The most that the caller of a port stream may ask for instead, in seconds.
    pub port_stream_idle_max_secs: u64,
    /// How long a silent agent is trusted, in seconds; at least twice the keepalive.
    pub agent_silence_secs: u64,
    /// The key of forwarded metadata.
    pub forwarded_metadata_key_file: PathBuf,
    /// How old forwarded metadata may be, in seconds.
    pub forwarded_metadata_max_age_secs: u64,
}

/// The agent connection's keepalive interval, in seconds.
pub const AGENT_KEEPALIVE_SECS: u64 = 15;

impl Default for IngressSettings {
    fn default() -> Self {
        IngressSettings {
            listen: Listen::Tcp(SocketAddr::from(([127, 0, 0, 1], 8_443))),
            advertise: None,
            transport: Transport::LoopbackCleartext,
            tls: None,
            max_node_connections: 65_536,
            max_sandbox_connections: VSOCK_SESSIONS,
            handshake_timeout_ms: 5_000,
            response_header_timeout_ms: 30_000,
            stream_idle_timeout_secs: 610,
            port_stream_idle_max_secs: 86_400,
            agent_silence_secs: 45,
            forwarded_metadata_key_file: PathBuf::from("/etc/agentrun/ingress-forwarding.key"),
            forwarded_metadata_max_age_secs: 30,
        }
    }
}

/// `[network.ingress.tls]`: the network process's identity.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngressTls {
    /// The certificate chain (PEM).
    pub cert_file: PathBuf,
    /// The key (PEM).
    pub key_file: PathBuf,
    /// The CA presented certificates are checked against (PEM).
    pub ca_file: PathBuf,
}

impl IngressSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if self.transport == Transport::LoopbackCleartext && !self.listen.is_loopback() {
            check.fail(
                "network.ingress.transport",
                "loopback-cleartext on a listener that is not loopback",
            );
        }
        if self.transport.needs_identity() && self.tls.is_none() {
            check.fail(
                "network.ingress.tls",
                "the transport serves TLS: name an identity",
            );
        }
        if let Some(advertise) = &self.advertise {
            crate::node::check_host_port(check, "network.ingress.advertise", advertise);
        }
        check.at_least(
            "network.ingress.max_sandbox_connections",
            self.max_sandbox_connections,
            1,
        );
        check.rule(
            self.max_sandbox_connections <= VSOCK_SESSIONS,
            "network.ingress.max_sandbox_connections",
            "at most 959: a VM's vsock device has 1023 connections, and 64 of them are the node's",
        );
        check.rule(
            self.max_sandbox_connections <= self.max_node_connections,
            "network.ingress.max_node_connections",
            "at least max_sandbox_connections",
        );
        check.at_least(
            "network.ingress.handshake_timeout_ms",
            self.handshake_timeout_ms,
            1,
        );
        check.at_least(
            "network.ingress.response_header_timeout_ms",
            self.response_header_timeout_ms,
            1,
        );
        check.at_least(
            "network.ingress.stream_idle_timeout_secs",
            self.stream_idle_timeout_secs,
            1,
        );
        check.at_least(
            "network.ingress.port_stream_idle_max_secs",
            self.port_stream_idle_max_secs,
            self.stream_idle_timeout_secs,
        );
        check.at_least(
            "network.ingress.agent_silence_secs",
            self.agent_silence_secs,
            2 * AGENT_KEEPALIVE_SECS,
        );
        check.absolute(
            "network.ingress.forwarded_metadata_key_file",
            &self.forwarded_metadata_key_file,
        );
        check.at_least(
            "network.ingress.forwarded_metadata_max_age_secs",
            self.forwarded_metadata_max_age_secs,
            1,
        );
    }
}

/// `[network.audit]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuditSettings {
    /// The audit file; absent, no audit is written.
    pub file: Option<PathBuf>,
    /// The size at which the file rotates, in MiB.
    pub rotate_mib: u64,
    /// Records queued for the writer.
    pub queue_records: u32,
    /// What the files of ended workers may take together, in MiB.
    pub keep_mib: u64,
    /// How long after its last record the file of an ended worker is kept, in days.
    pub keep_days: u64,
}

impl Default for AuditSettings {
    fn default() -> Self {
        AuditSettings {
            file: None,
            rotate_mib: 64,
            queue_records: 8_192,
            keep_mib: 4_096,
            keep_days: 7,
        }
    }
}

impl AuditSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if let Some(file) = &self.file {
            check.absolute("network.audit.file", file);
        }
        check.at_least("network.audit.rotate_mib", self.rotate_mib, 1);
        check.at_least("network.audit.queue_records", self.queue_records, 1);
        check.at_least("network.audit.keep_mib", self.keep_mib, 1);
        check.at_least("network.audit.keep_days", self.keep_days, 1);
    }
}

/// `[network.probes]`: the TCP endpoints whose answer says that an address family is reached. A
/// family with none is reached while the host has a route out over it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProbeSettings {
    /// The IPv4 endpoint.
    #[serde(deserialize_with = "crate::values::optional_socket_address")]
    pub ipv4_endpoint: Option<SocketAddr>,
    /// The IPv6 endpoint.
    #[serde(deserialize_with = "crate::values::optional_socket_address")]
    pub ipv6_endpoint: Option<SocketAddr>,
}

impl NetworkSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        self.native.check(check);
        self.ingress.check(check);
        self.audit.check(check);
        let audits = |policy: &toml::Table| {
            let audit = policy.get("audit").and_then(toml::Value::as_str);
            audit.is_some_and(|audit| audit != "none")
        };
        if self.audit.file.is_none() && self.default_policy.as_ref().is_some_and(audits) {
            check.fail(
                "network.default_policy.audit",
                "needs a file for its records: network.audit.file",
            );
        }
        crate::metrics::check_listener(
            check,
            "network",
            self.metrics_listen,
            self.metrics_token_file.as_deref(),
            self.metrics_open,
        );
        check.at_least("network.serving_threads", self.serving_threads, 1);
        for (key, path) in [
            ("network.deny_always_file", &self.deny_always_file),
            ("network.internal_allow_file", &self.internal_allow_file),
        ] {
            if let Some(path) = path {
                check.absolute(key, path);
            }
        }
        if let Err(error) = Nat64Prefix::with_well_known(&self.nat64) {
            check.fail("network.nat64", error.to_string());
        }
        if let Some(endpoint) = self.probes.ipv4_endpoint
            && !endpoint.is_ipv4()
        {
            check.fail("network.probes.ipv4_endpoint", "not an IPv4 address");
        }
        if let Some(endpoint) = self.probes.ipv6_endpoint
            && !endpoint.is_ipv6()
        {
            check.fail("network.probes.ipv6_endpoint", "not an IPv6 address");
        }
    }
}

/// The `[pool]` section: the stocks a node keeps ready.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PoolSettings {
    /// Refills of the stocks at once.
    pub refill_concurrency: u32,
    /// ublk devices.
    pub ublk: UblkPoolSettings,
    /// Network slots.
    pub slot: SlotPoolSettings,
    /// VMM processes.
    pub process: ProcessPoolSettings,
}

impl Default for PoolSettings {
    fn default() -> Self {
        PoolSettings {
            refill_concurrency: 16,
            ublk: UblkPoolSettings::default(),
            slot: SlotPoolSettings::default(),
            process: ProcessPoolSettings::default(),
        }
    }
}

/// The default directory of the remote processes' device marks: one tmpfs directory for every
/// node of the host.
pub const UBLK_MARK_DIRECTORY: &str = "/run/agentrun-ublk-marks";

/// `[pool.ublk]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UblkPoolSettings {
    /// The most devices the stock holds.
    pub high_watermark: u32,
    /// Where each remote process mints its device mark.
    pub mark_directory: PathBuf,
    /// Devices started ahead of demand and resized at a start (`UPDATE_SIZE`); off starts none
    /// ahead.
    pub update_size: Choice,
    /// Disk devices are kept started: only where `cachestat` proves that one holds no page of
    /// the disk before.
    pub cachestat: Choice,
    /// Disk devices.
    pub disk: UblkDiskPool,
    /// Memory devices.
    pub memory: UblkMemoryPool,
}

impl Default for UblkPoolSettings {
    fn default() -> Self {
        UblkPoolSettings {
            high_watermark: 4_096,
            mark_directory: PathBuf::from(UBLK_MARK_DIRECTORY),
            update_size: Choice::Auto,
            cachestat: Choice::Auto,
            disk: UblkDiskPool::default(),
            memory: UblkMemoryPool::default(),
        }
    }
}

/// `[pool.ublk.disk]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UblkDiskPool {
    /// Disk devices kept ready.
    pub low_watermark: u32,
    /// Disk devices kept started.
    pub started_high_watermark: u32,
    /// How long an unused started device is kept, in seconds.
    pub started_idle_secs: u64,
}

impl Default for UblkDiskPool {
    fn default() -> Self {
        UblkDiskPool {
            low_watermark: 128,
            started_high_watermark: 1_024,
            started_idle_secs: 600,
        }
    }
}

/// `[pool.ublk.memory]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UblkMemoryPool {
    /// Memory devices kept ready.
    pub low_watermark: u32,
}

impl Default for UblkMemoryPool {
    fn default() -> Self {
        UblkMemoryPool { low_watermark: 128 }
    }
}

/// `[pool.slot]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SlotPoolSettings {
    /// Slots kept ready.
    pub low_watermark: u32,
    /// The most the stock grows to.
    pub high_watermark: u32,
    /// Workers that build, attach, recycle and destroy slots; 1 to 64.
    pub refill_workers: u32,
    /// Creates that may build their own slot at once; 1 to 64.
    pub inline_builds: u32,
}

impl Default for SlotPoolSettings {
    fn default() -> Self {
        SlotPoolSettings {
            low_watermark: 1_024,
            high_watermark: 2_048,
            refill_workers: 8,
            inline_builds: 8,
        }
    }
}

/// `[pool.process]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProcessPoolSettings {
    /// The floor each non-resizable partition is guaranteed.
    pub low_watermark: u32,
    /// The node's total depth.
    pub high_watermark: u32,
    /// Cgroup leaves kept ready.
    pub ready_leaves: u32,
    /// A resizable partition's floor, in percent of the low watermark.
    pub resizable_percent: u32,
}

impl ProcessPoolSettings {
    /// The stock of a node that holds at most `guests`: a VMM or a leaf beyond them serves none.
    pub fn at_most(self, guests: u32) -> Self {
        let guests = guests.max(1);
        ProcessPoolSettings {
            low_watermark: self.low_watermark.min(guests),
            high_watermark: self.high_watermark.min(guests),
            ready_leaves: self.ready_leaves.min(guests),
            resizable_percent: self.resizable_percent,
        }
    }
}

impl Default for ProcessPoolSettings {
    fn default() -> Self {
        ProcessPoolSettings {
            low_watermark: 1_024,
            high_watermark: 2_048,
            ready_leaves: 1_024,
            resizable_percent: 10,
        }
    }
}

impl PoolSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.range("pool.refill_concurrency", self.refill_concurrency, 1, 256);
        check.absolute("pool.ublk.mark_directory", &self.ublk.mark_directory);
        check.rule(
            self.ublk.disk.low_watermark <= self.ublk.high_watermark,
            "pool.ublk.disk.low_watermark",
            "at most pool.ublk.high_watermark",
        );
        check.rule(
            self.ublk.memory.low_watermark <= self.ublk.high_watermark,
            "pool.ublk.memory.low_watermark",
            "at most pool.ublk.high_watermark",
        );
        check.rule(
            self.slot.low_watermark <= self.slot.high_watermark,
            "pool.slot.low_watermark",
            "at most pool.slot.high_watermark",
        );
        check.rule(
            self.process.low_watermark <= self.process.high_watermark,
            "pool.process.low_watermark",
            "at most pool.process.high_watermark",
        );
        check.at_most(
            "pool.process.resizable_percent",
            self.process.resizable_percent,
            100,
        );
        check.range("pool.slot.refill_workers", self.slot.refill_workers, 1, 64);
        check.range("pool.slot.inline_builds", self.slot.inline_builds, 1, 64);
    }
}

#[cfg(test)]
#[path = "network.test.rs"]
mod tests;
