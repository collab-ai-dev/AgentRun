//! The `node`, `admission`, `api`, `tls` and `auth` sections: identity, directories, mode,
//! bounds, the control listener and the node's credentials.

use std::net::SocketAddr;
use std::path::PathBuf;

use agentrun_identity::{InstanceId, NodeId, TenantId};
use serde::Deserialize;

use crate::values::{Check, Choice, Listen, Transport, optional_socket_address};

/// The fewest places of the starts lane and placement workers a CPU-sized count takes.
pub const CPU_SIZED_MIN: u32 = 32;
/// The most places of the starts lane and placement workers a CPU-sized count takes.
pub const CPU_SIZED_MAX: u32 = 256;

/// The `[node]` section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NodeSettings {
    /// The node's ID; distinct per host.
    pub node_id: String,
    /// Managed (`true`) or standalone (`false`).
    pub managed: bool,
    /// The system directory.
    pub system_dir: PathBuf,
    /// The data directories, one on each disk; empty means the system directory.
    pub data_dirs: Vec<PathBuf>,
    /// The run directory: channel sockets and small files only.
    pub run_dir: PathBuf,
    /// The host incarnation, where it is not derived from the host's boot.
    pub instance_uid: Option<String>,
    /// The control plane a managed node registers with.
    pub control_plane_url: Option<String>,
    /// The token of a managed node's calls to the API servers.
    pub node_token_file: Option<PathBuf>,
    /// The fact and placement listener; required on a managed node.
    #[serde(deserialize_with = "optional_socket_address")]
    pub fact_listen: Option<SocketAddr>,
    /// The address consumers dial for facts; the listener by default.
    pub fact_advertise: Option<String>,
    /// The fact listener's transport.
    pub fact_transport: Transport,
    /// The placement domain the node serves.
    pub placement_domain: String,
    /// The most sandboxes the node holds.
    pub max_sandboxes: u64,
    /// The most restores the node holds, running or waiting for a place of the starts lane.
    pub max_concurrent_restores: u64,
    /// How long a stopping process drains, in seconds.
    pub stop_drain_secs: u64,
    /// The node's beat: its state is published at least this often, in seconds.
    pub heartbeat_interval_secs: u64,
    /// How long a start step, a settling check or the backing keeper may stand before the process
    /// counts as hung, in seconds: `/livez` fails, and the service manager restarts it.
    pub progress_stall_secs: u64,
    /// A start of a sandbox that takes this long, in milliseconds, is told in the log with its
    /// stages.
    pub slow_start_ms: u64,
    /// API server replicas that may stream facts at once.
    pub consumer_replicas: u64,
    /// A Landlock ruleset for the network and remote processes and egress workers.
    pub landlock: Choice,
    /// The whole of one exchange with an API server, in seconds.
    pub control_request_timeout_secs: u64,
    /// Workers of the control process's runtime.
    pub runtime_threads: u32,
    /// Placement workers; 0 takes as many as the starts lane.
    pub placement_workers: u32,
    /// The lanes' bounds.
    pub lanes: LaneSettings,
    /// The placement actor's bounds.
    pub placement: PlacementSettings,
}

impl Default for NodeSettings {
    fn default() -> Self {
        NodeSettings {
            node_id: "node1".into(),
            managed: false,
            system_dir: PathBuf::from("/var/lib/agentrun"),
            data_dirs: Vec::new(),
            run_dir: PathBuf::from("/run/agentrun"),
            instance_uid: None,
            control_plane_url: None,
            node_token_file: None,
            fact_listen: None,
            fact_advertise: None,
            fact_transport: Transport::Tls,
            placement_domain: "default".into(),
            max_sandboxes: 4_096,
            max_concurrent_restores: 1_024,
            stop_drain_secs: 10,
            heartbeat_interval_secs: agentrun_domain::NODE_BEAT.as_secs(),
            progress_stall_secs: 300,
            slow_start_ms: 1_000,
            consumer_replicas: 3,
            landlock: Choice::Off,
            control_request_timeout_secs: 5,
            runtime_threads: 8,
            placement_workers: 0,
            lanes: LaneSettings::default(),
            placement: PlacementSettings::default(),
        }
    }
}

impl NodeSettings {
    /// The data directories, the system directory where none is named.
    pub fn data_dirs(&self) -> Vec<PathBuf> {
        if self.data_dirs.is_empty() {
            vec![self.system_dir.clone()]
        } else {
            self.data_dirs.clone()
        }
    }

    /// The places of the starts lane on a host of `cpus` CPUs.
    pub fn starts_lane(&self, cpus: u32) -> u32 {
        match self.lanes.starts {
            0 => cpus.clamp(CPU_SIZED_MIN, CPU_SIZED_MAX),
            places => places,
        }
    }

    /// The placement workers on a host of `cpus` CPUs.
    pub fn placement_workers(&self, cpus: u32) -> u32 {
        match self.placement_workers {
            0 => self.starts_lane(cpus),
            workers => workers,
        }
    }

    pub(crate) fn check(&self, check: &mut Check) {
        if NodeId::parse(&self.node_id).is_err() {
            check.fail(
                "node.node_id",
                "1 to 63 characters of [a-z0-9-], first and last alphanumeric",
            );
        }
        check.not_empty("node.placement_domain", &self.placement_domain);
        check.range("node.max_sandboxes", self.max_sandboxes, 1, 1 << 20);
        check.at_least(
            "node.max_concurrent_restores",
            self.max_concurrent_restores,
            1,
        );
        check.range("node.stop_drain_secs", self.stop_drain_secs, 1, 300);
        check.range(
            "node.heartbeat_interval_secs",
            self.heartbeat_interval_secs,
            1,
            300,
        );
        check.range(
            "node.progress_stall_secs",
            self.progress_stall_secs,
            60,
            3_600,
        );
        check.range("node.slow_start_ms", self.slow_start_ms, 10, 3_600_000);
        check.range("node.consumer_replicas", self.consumer_replicas, 1, 64);
        check.range(
            "node.control_request_timeout_secs",
            self.control_request_timeout_secs,
            1,
            60,
        );
        check.at_least("node.runtime_threads", self.runtime_threads, 1);
        check.at_least("node.lanes.reads", self.lanes.reads, 1);
        check.at_least("node.lanes.ends", self.lanes.ends, 1);
        check.at_least("node.lanes.mutations", self.lanes.mutations, 1);
        check.at_least("node.lanes.captures", self.lanes.captures, 1);
        check.at_least("node.lanes.background", self.lanes.background, 1);
        check.at_least("node.lanes.versions", self.lanes.versions, 1);
        let p = &self.placement;
        if self.placement_workers > 0 {
            check.rule(
                p.worker_queue_capacity >= u64::from(self.placement_workers),
                "node.placement.worker_queue_capacity",
                "at least node.placement_workers",
            );
        } else {
            // The workers follow the CPUs, at most 256.
            check.rule(
                p.worker_queue_capacity >= u64::from(self.starts_lane(CPU_SIZED_MAX)),
                "node.placement.worker_queue_capacity",
                "at least the placement workers (as many as the starts lane, up to 256)",
            );
        }
        for (key, value) in [
            ("node.placement.event_capacity", p.event_capacity),
            ("node.placement.tickets", p.tickets),
            (
                "node.placement.tickets_per_scheduler",
                p.tickets_per_scheduler,
            ),
            ("node.placement.tickets_per_tenant", p.tickets_per_tenant),
            ("node.placement.live_offers", p.live_offers),
            ("node.placement.scheduling_classes", p.scheduling_classes),
        ] {
            check.at_least(key, value, 1);
        }
        check.rule(
            p.tickets_per_scheduler <= p.tickets && p.tickets_per_tenant <= p.tickets,
            "node.placement.tickets",
            "at least tickets_per_scheduler and tickets_per_tenant",
        );
        if let Some(instance) = &self.instance_uid
            && InstanceId::parse(instance).is_err()
        {
            check.fail(
                "node.instance_uid",
                "not an instance ID: 32 lowercase hex digits of a UUIDv7",
            );
        }
        if let Some(advertise) = &self.fact_advertise {
            check_host_port(check, "node.fact_advertise", advertise);
        }
    }
}

/// `[node.lanes]`: the bounds of the engine's lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaneSettings {
    /// Places of the starts lane; 0 is one for each CPU, from 32 to 256.
    pub starts: u32,
    /// Places of the reads lane.
    pub reads: u32,
    /// Places of the lane of kills, cancels and fences.
    pub ends: u32,
    /// Places of the mutations lane.
    pub mutations: u32,
    /// Places of the lane of captures: each waits for its guest's hook in one. One tenant has a
    /// quarter of them at the most.
    pub captures: u32,
    /// Places of the background lane.
    pub background: u32,
    /// Places of the lane of disk versions: each take waits for its guest in one.
    pub versions: u32,
}

impl Default for LaneSettings {
    fn default() -> Self {
        LaneSettings {
            starts: 0,
            reads: 16,
            ends: 32,
            mutations: 64,
            captures: 64,
            background: 8,
            versions: 64,
        }
    }
}

/// `[node.placement]`: the placement actor's bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlacementSettings {
    /// Creates queued for a placement worker; at least the workers.
    pub worker_queue_capacity: u64,
    /// Events a channel holds unread.
    pub event_capacity: u64,
    /// Wait tickets in all.
    pub tickets: u64,
    /// Wait tickets of one scheduler.
    pub tickets_per_scheduler: u64,
    /// Wait tickets of one tenant.
    pub tickets_per_tenant: u64,
    /// Live ready offers.
    pub live_offers: u64,
    /// Scheduling classes queued at once.
    pub scheduling_classes: u64,
}

impl Default for PlacementSettings {
    fn default() -> Self {
        let of = agentrun_domain::TicketBounds::DEFAULT;
        PlacementSettings {
            worker_queue_capacity: 256,
            event_capacity: 1_024,
            tickets: of.tickets.into(),
            tickets_per_scheduler: of.tickets_per_scheduler.into(),
            tickets_per_tenant: of.tickets_per_tenant.into(),
            live_offers: of.live_offers.into(),
            scheduling_classes: of.scheduling_classes.into(),
        }
    }
}

/// The most native network slots a node may be set to.
pub const MAX_NETWORK_SLOTS_LIMIT: u64 = 1 << 20;

/// The `[admission]` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdmissionSettings {
    /// Concurrent native network slots.
    pub max_network_slots: u64,
}

impl Default for AdmissionSettings {
    fn default() -> Self {
        AdmissionSettings {
            max_network_slots: 4_096,
        }
    }
}

/// The `[api]` section: the control listener.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ApiSettings {
    /// The control listener: TCP, or a Unix socket on a standalone node. Required.
    pub listen: Option<Listen>,
    /// The host and port the control plane dials and the certificate names; the listen address
    /// by default.
    pub advertise: Option<String>,
    /// The listener's transport.
    pub transport: Transport,
}

/// The `[tls]` section: the node's identity.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsSettings {
    /// The node's certificate chain (PEM).
    pub cert_file: PathBuf,
    /// The certificate's key (PEM).
    pub key_file: PathBuf,
    /// The CA a peer's certificate must chain to (PEM).
    pub ca_file: PathBuf,
}

/// The longest a data-plane ticket may live, in seconds.
pub const TICKET_TTL_MAX_SECS: u64 = 86_400;

/// The `[auth]` section: tokens, ticket keys and seed, and a standalone node's tenants.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthSettings {
    /// The admin token: node administration.
    pub admin_token_file: Option<PathBuf>,
    /// The node-control token: the owner API, the fact and placement listener.
    pub control_token_file: Option<PathBuf>,
    /// The seed a standalone node signs tickets with.
    pub ticket_seed_file: Option<PathBuf>,
    /// The key ID a standalone node signs under.
    pub ticket_kid: Option<String>,
    /// The public keys tickets are verified with.
    pub ticket_keys: Vec<TicketKey>,
    /// A ticket's lifetime, in seconds.
    pub ticket_ttl_secs: u64,
    /// The clock skew a ticket's times allow, in seconds.
    pub ticket_clock_skew_secs: u64,
    /// A standalone node's tenants.
    pub tenants: Vec<TenantEntry>,
}

impl Default for AuthSettings {
    fn default() -> Self {
        AuthSettings {
            admin_token_file: None,
            control_token_file: None,
            ticket_seed_file: None,
            ticket_kid: None,
            ticket_keys: Vec::new(),
            ticket_ttl_secs: 300,
            ticket_clock_skew_secs: 30,
            tenants: Vec::new(),
        }
    }
}

/// A ticket key: its ID and the file of its public half.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TicketKey {
    /// The key ID.
    pub kid: String,
    /// The file of the 32-byte Ed25519 public key, as unpadded base64url.
    pub public_key_file: PathBuf,
}

/// A standalone node's tenant: its name and exactly one token source.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantEntry {
    /// The tenant: 8 lowercase letters and digits.
    pub name: String,
    /// A file that holds the tenant's bearer token.
    pub token_file: Option<PathBuf>,
    /// An environment variable that holds the tenant's bearer token.
    pub token_env: Option<String>,
}

impl AuthSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.range(
            "auth.ticket_ttl_secs",
            self.ticket_ttl_secs,
            1,
            TICKET_TTL_MAX_SECS,
        );
        let mut kids: Vec<&str> = Vec::new();
        for key in &self.ticket_keys {
            check.not_empty("auth.ticket_keys.kid", &key.kid);
            check.absolute("auth.ticket_keys.public_key_file", &key.public_key_file);
            if kids.contains(&key.kid.as_str()) {
                check.fail(
                    "auth.ticket_keys",
                    format!("kid {} is named twice", key.kid),
                );
            }
            kids.push(&key.kid);
        }
        let mut names: Vec<&str> = Vec::new();
        for tenant in &self.tenants {
            if TenantId::parse(&tenant.name).is_err() {
                check.fail(
                    "auth.tenants.name",
                    format!("{:?} is not 8 lowercase letters and digits", tenant.name),
                );
            }
            if names.contains(&tenant.name.as_str()) {
                check.fail(
                    "auth.tenants",
                    format!("tenant {} is named twice", tenant.name),
                );
            }
            names.push(&tenant.name);
            let sources =
                usize::from(tenant.token_file.is_some()) + usize::from(tenant.token_env.is_some());
            if sources != 1 {
                check.fail(
                    "auth.tenants",
                    format!(
                        "tenant {} names {sources} token sources, not exactly one",
                        tenant.name
                    ),
                );
            }
            if let Some(file) = &tenant.token_file {
                check.absolute("auth.tenants.token_file", file);
            }
            if let Some(variable) = &tenant.token_env {
                check.not_empty("auth.tenants.token_env", variable);
            }
        }
        for (key, file) in [
            ("auth.admin_token_file", &self.admin_token_file),
            ("auth.control_token_file", &self.control_token_file),
            ("auth.ticket_seed_file", &self.ticket_seed_file),
        ] {
            if let Some(file) = file {
                check.absolute(key, file);
            }
        }
    }
}

/// Checks `host:port` text: a non-empty host and a port.
pub(crate) fn check_host_port(check: &mut Check, key: &str, text: &str) {
    let valid = text
        .rsplit_once(':')
        .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0));
    if !valid {
        check.fail(key, format!("{text:?} is not host:port"));
    }
}

#[cfg(test)]
#[path = "node.test.rs"]
mod tests;
