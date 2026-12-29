//! The API server's configuration file (TOML): its sections, their defaults and the rules that
//! refuse a start or a reload. `agentrun-api-server --check` runs [`ServerConfig::parse`] alone.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_cp_placement::planner::PlannerSettings;
use agentrun_domain::{NEW_FLOWS_PER_SEC_MAX, OPEN_FLOWS_CEILING};
use agentrun_http_server::TrustedProxies;
use agentrun_internal_api::models::{
    ArchiveTarget, ArtifactSharing, NetworkPolicyReference, QuotaMode, RedisDegradeMode,
    RemoteMemoryBackend, RootfsRealization, SandboxClass, TenantVirt,
};
use agentrun_scheduling::PlacementSettings;
use agentrun_telemetry::ExportSection;
use agentrun_ticket::{IssuerKey, KeySet};
use agentrun_tls::{AddressRule, ConnectorSettings, DialMode, ListenerMode};
use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::addresses::NodeAddresses;
use crate::error::{ApiError, Result};

/// The largest replica count a budget is divided by.
pub const REPLICAS_MAX: u32 = 1_024;

/// The longest period of a rate budget, in seconds.
pub const RATE_PERIOD_MAX_SECS: u64 = 3_600;

/// The whole configuration of one replica.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// The listener.
    pub api: ApiSection,
    /// The replica's transport identity.
    #[serde(default)]
    pub tls: Option<TlsSection>,
    /// Each class's disk and egress limits.
    #[serde(default)]
    pub classes: BTreeMap<String, ClassSection>,
    /// The replica's own settings.
    pub api_server: ApiServerSection,
    /// The placement settings.
    pub placement: PlacementSection,
    /// The control store.
    pub store: StoreSection,
    /// The derived state; absent, it lives in the replica's memory.
    #[serde(default)]
    pub redis: Option<RedisSection>,
    /// The ticket signing key.
    pub ticket: TicketSection,
    /// The public ingress's service tokens.
    #[serde(default)]
    pub data_plane: Option<ServiceSection>,
    /// The warm controller's service tokens.
    #[serde(default)]
    pub warm_controller: Option<ServiceSection>,
    /// The migrator's service tokens and the migration settings; absent, the server admits no
    /// migration.
    #[serde(default)]
    pub migration: Option<MigrationSection>,
    /// The metrics scraper's tokens; absent, nobody reaches the metrics route.
    #[serde(default)]
    pub metrics_scraper: Option<ServiceSection>,
    /// The files the metrics are written to: once at exit, and every interval.
    #[serde(default)]
    pub metrics: ExportSection,
    /// The operator's tokens (evacuations).
    #[serde(default)]
    pub operator: Option<ServiceSection>,
    /// The E2B facade; absent, it is not mounted.
    #[serde(default)]
    pub e2b: Option<E2bSection>,
    /// The toolkit seal keys; absent, a toolkit build's operation keeps no source and only the
    /// caller's retry sends a build whose send failed.
    #[serde(default)]
    pub toolkits: Option<ToolkitsSection>,
    /// The tenants this cell serves.
    pub tenants: Vec<TenantSection>,
    /// The admitted node incarnations.
    pub nodes: Vec<NodeSection>,
    /// Which addresses those nodes may state.
    #[serde(default)]
    pub node_addresses: NodeAddressesSection,
    /// The audit file.
    #[serde(default)]
    pub audit: AuditSection,
}

/// `[audit]`: who changed what.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuditSection {
    /// The file of this process alone; absent, nothing is audited. One that cannot be opened
    /// refuses the start.
    pub file: Option<PathBuf>,
    /// The networks of the proxies in front, whose `X-Forwarded-For` names the client.
    pub trusted_proxies: Vec<String>,
}

/// `[node_addresses]`: what is asked of the addresses that nodes state at their registration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct NodeAddressesSection {
    /// Whether an `http://` address off this host is refused. Absent, it is where this server's
    /// own internal routes are served over TLS alone.
    pub require_tls: Option<bool>,
    /// The networks the nodes are in; without any, every address but loopback, link-local,
    /// multicast and unspecified ones.
    pub allowed_cidrs: Vec<String>,
    /// Whether the certificate of a node must carry the URI name `agentrun-node:<node_id>`.
    pub require_name: bool,
}

/// `[api]`: the listener.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApiSection {
    /// The address the listener binds.
    pub listen: SocketAddr,
    /// `loopback-cleartext`, `trusted-proxy`, `permissive` or `tls`.
    pub transport: String,
    /// The address of a listener of its own for the routes of nodes and platform services. The
    /// public one serves none of them then.
    #[serde(default)]
    pub internal_listen: Option<SocketAddr>,
    /// The transport of that listener; `transport` where unset.
    #[serde(default)]
    pub internal_transport: Option<String>,
    /// Whether a platform caller on a TLS connection needs a certificate of the cell; `required`
    /// where the transport of its routes is `tls` and nothing is said.
    #[serde(default)]
    pub platform_certificates: Option<PlatformCertificates>,
    /// The memory request bodies are read into, all of them together; one tenant has at most a
    /// quarter of it, and so have the nodes together.
    #[serde(default = "d_body_memory_mib")]
    pub body_memory_mib: usize,
    /// How long a replica that stops answers `/readyz` with 503 and serves on, before it accepts no
    /// more connections: longer than its balancer takes to see it.
    #[serde(default = "d_lame_duck_secs")]
    pub lame_duck_secs: u64,
    /// How long a replica that stops then waits for the requests that are open, before it drops
    /// them: a create may wait for `placement.create_wait_timeout_secs`.
    #[serde(default = "d_stop_drain_secs")]
    pub stop_drain_secs: u64,
    /// Connections open at once; the next ones wait in the listener's backlog.
    #[serde(default = "d_max_connections")]
    pub max_connections: usize,
    /// Connections of one client address open at once, 0 for no bound. A peer with a certificate
    /// of the cell, and every peer behind a trusted proxy, is no client address.
    #[serde(default = "d_max_connections_per_address")]
    pub max_connections_per_address: usize,
    /// Requests of all tenants open at once.
    #[serde(default = "d_max_in_flight")]
    pub max_in_flight: usize,
}

/// What a platform caller on a TLS connection shows beside its token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformCertificates {
    /// A certificate of the cell: without one its token is refused.
    Required,
    /// Its token is enough; a metric counts the calls without a certificate.
    Optional,
}

/// A listener that serves the routes of nodes and platform services apart from the public ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InternalListener {
    /// Its address.
    pub listen: SocketAddr,
    /// Its transport.
    pub transport: ListenerMode,
}

fn mode_of(what: &str, text: &str) -> Result<ListenerMode> {
    text.parse()
        .map_err(|_| ApiError::config(format!("{what} {text:?} is not a transport")))
}

fn d_stop_drain_secs() -> u64 {
    75
}

fn d_max_connections() -> usize {
    8_192
}

fn d_max_connections_per_address() -> usize {
    2_048
}

fn d_max_in_flight() -> usize {
    16_384
}

fn d_lame_duck_secs() -> u64 {
    5
}

fn d_body_memory_mib() -> usize {
    256
}

/// `[tls]`: the replica's certificate, key and CA.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TlsSection {
    /// The certificate chain, PEM.
    pub certificate_file: PathBuf,
    /// The private key, PEM: a secret file.
    pub key_file: PathBuf,
    /// The CA the peers chain to, PEM.
    pub ca_file: PathBuf,
}

/// `[classes.<class>]`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClassSection {
    /// The class's limits.
    #[serde(default)]
    pub limits: ClassLimits,
}

/// A class's limits: its rates are for each vCPU, and an absent one is unlimited. Those of flows
/// are for a whole sandbox, however many vCPUs it has: a flow costs an entry of a table that all
/// guests of a host share.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClassLimits {
    /// Disk bandwidth.
    pub disk_mib_per_sec: Option<u64>,
    /// Disk operations.
    pub disk_iops: Option<u64>,
    /// Egress bandwidth.
    pub egress_mbit_per_sec: Option<u64>,
    /// Egress packets.
    pub egress_packets_per_sec: Option<u64>,
    /// The burst, in seconds.
    #[serde(default = "default_burst_secs")]
    pub burst_secs: u32,
    /// The most new flows a second that a create may ask for.
    #[serde(default = "default_new_flows_per_sec")]
    pub new_flows_per_sec: u32,
    /// The most flows open at once that a create may ask for.
    #[serde(default = "default_open_flows")]
    pub open_flows: u32,
}

impl Default for ClassLimits {
    fn default() -> Self {
        ClassLimits {
            disk_mib_per_sec: None,
            disk_iops: None,
            egress_mbit_per_sec: None,
            egress_packets_per_sec: None,
            burst_secs: default_burst_secs(),
            new_flows_per_sec: default_new_flows_per_sec(),
            open_flows: default_open_flows(),
        }
    }
}

fn default_burst_secs() -> u32 {
    30
}

fn default_new_flows_per_sec() -> u32 {
    NEW_FLOWS_PER_SEC_MAX
}

fn default_open_flows() -> u32 {
    OPEN_FLOWS_CEILING
}

/// One of a class's rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassRate {
    /// `disk_mib_per_sec`, in bytes.
    DiskBytes,
    /// `disk_iops`.
    DiskOperations,
    /// `egress_mbit_per_sec`, in bytes.
    EgressBytes,
    /// `egress_packets_per_sec`.
    EgressPackets,
}

impl ClassLimits {
    /// The class's ceiling of `rate` for a sandbox of `vcpus`, a second; `None` where it does not
    /// fit 64 bits.
    #[allow(clippy::option_option)]
    pub fn for_vcpus(&self, rate: ClassRate, vcpus: u32) -> Option<Option<u64>> {
        let (per_vcpu, unit) = match rate {
            ClassRate::DiskBytes => (self.disk_mib_per_sec, 1 << 20),
            ClassRate::DiskOperations => (self.disk_iops, 1),
            // Bytes a second of one Mbit/s.
            ClassRate::EgressBytes => (self.egress_mbit_per_sec, 125_000),
            ClassRate::EgressPackets => (self.egress_packets_per_sec, 1),
        };
        match per_vcpu {
            None => Some(None),
            Some(rate) => rate
                .checked_mul(unit)?
                .checked_mul(u64::from(vcpus))
                .map(Some),
        }
    }

    /// Refuses a ceiling of nothing, and one whose bucket does not fit 64 bits for the largest
    /// sandbox: saturated it would read as no limit.
    fn check(&self, class: &str, vcpus_max: u32) -> Result<()> {
        if !(1..=3_600).contains(&self.burst_secs) {
            return Err(ApiError::config(format!(
                "classes.{class}.limits.burst_secs is not 1 to 3600"
            )));
        }
        if !(1..=NEW_FLOWS_PER_SEC_MAX).contains(&self.new_flows_per_sec) {
            return Err(ApiError::config(format!(
                "classes.{class}.limits.new_flows_per_sec is not 1 to {NEW_FLOWS_PER_SEC_MAX}"
            )));
        }
        if self.open_flows == 0 {
            return Err(ApiError::config(format!(
                "classes.{class}.limits.open_flows is 0"
            )));
        }
        for (name, given, rate) in [
            (
                "disk_mib_per_sec",
                self.disk_mib_per_sec,
                ClassRate::DiskBytes,
            ),
            ("disk_iops", self.disk_iops, ClassRate::DiskOperations),
            (
                "egress_mbit_per_sec",
                self.egress_mbit_per_sec,
                ClassRate::EgressBytes,
            ),
            (
                "egress_packets_per_sec",
                self.egress_packets_per_sec,
                ClassRate::EgressPackets,
            ),
        ] {
            if given == Some(0) {
                return Err(ApiError::config(format!(
                    "classes.{class}.limits.{name} is 0; leave it out for no limit"
                )));
            }
            let bucket = self
                .for_vcpus(rate, vcpus_max)
                .and_then(|ceiling| ceiling.unwrap_or(0).checked_mul(u64::from(self.burst_secs)));
            if bucket.is_none() {
                return Err(ApiError::config(format!(
                    "classes.{class}.limits.{name} is too large for {vcpus_max} vCPUs and its burst"
                )));
            }
        }
        Ok(())
    }
}

/// The bounds of archived pauses and resumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveSettings {
    /// How long the operation of an archived pause stays open.
    pub pause_operation_ttl: Duration,
    /// How long a caller waits for an archived resume, which goes on without it.
    pub resume_timeout: Duration,
    /// How long the target of an archived resume may still start it.
    pub restore_lease: Duration,
    /// How old a restore is that its target must refuse, where it never heard of it.
    pub fence_after: Duration,
    /// How long a target that nobody hears from may leave every question unanswered.
    pub silent_target_after: Duration,
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        ArchiveSettings {
            pause_operation_ttl: Duration::from_secs(d_pause_operation_ttl_secs()),
            resume_timeout: Duration::from_secs(d_archived_resume_timeout_secs()),
            restore_lease: Duration::from_secs(d_restore_lease_secs()),
            fence_after: Duration::from_millis(d_restore_fence_after_ms()),
            silent_target_after: Duration::from_millis(d_silent_target_after_ms()),
        }
    }
}

impl ApiServerSection {
    /// The bounds of archived pauses and resumes.
    pub fn archive(&self) -> ArchiveSettings {
        ArchiveSettings {
            pause_operation_ttl: Duration::from_secs(self.pause_operation_ttl_secs),
            resume_timeout: Duration::from_secs(self.archived_resume_timeout_secs),
            restore_lease: Duration::from_secs(self.restore_lease_secs),
            fence_after: Duration::from_millis(self.restore_fence_after_ms),
            silent_target_after: Duration::from_millis(self.silent_target_after_ms),
        }
    }
}

/// `[api_server]`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApiServerSection {
    /// The replica's ID; `AGENTRUN_API_SERVER_REPLICA_ID` overrides it.
    pub replica_id: String,
    /// The origin tenants reach the API at.
    pub public_endpoint: String,
    /// The origin of the public ingress.
    pub ingress_endpoint: String,
    /// The public ingress's `browser_domain`: an ingress URL then names a host below it, one for
    /// each port of each sandbox. Without it the URL is a path of `ingress_endpoint`.
    #[serde(default)]
    pub browser_domain: Option<String>,
    /// A create's vCPUs when it names none.
    #[serde(default = "d_default_vcpus")]
    pub default_vcpus: u32,
    /// A create's memory when it names none.
    #[serde(default = "d_default_mem_mib")]
    pub default_mem_mib: u64,
    /// The disk of a create from a node-configured template.
    #[serde(default = "d_default_disk_mib")]
    pub default_disk_mib: u64,
    /// The runtime profile of a create.
    #[serde(default = "d_default_runtime_profile")]
    pub default_runtime_profile: String,
    /// A create's TTL when it names none.
    #[serde(default = "d_default_ttl_secs")]
    pub default_ttl_secs: u64,
    /// The network of a create that names none, and that no warm profile of its tenant gives one:
    /// a create's own `network`, without policy versions, which belong to one tenant.
    #[serde(default)]
    pub default_network: Option<public::NetworkInput>,
    /// Nodes a list asks at once.
    #[serde(default = "d_list_concurrency")]
    pub list_concurrency: usize,
    /// How long a page of a list may take.
    #[serde(default = "d_list_deadline_ms")]
    pub list_deadline_ms: u64,
    /// The boot snapshot.
    pub boot_snapshot_file: PathBuf,
    /// How often the boot snapshot is brought up to date.
    #[serde(default = "d_boot_snapshot_interval_secs")]
    pub boot_snapshot_interval_secs: u64,
    /// How long a boot waits for the store before it reads the boot snapshot.
    #[serde(default = "d_boot_store_deadline_ms")]
    pub boot_store_deadline_ms: u64,
    /// How old a boot snapshot file may be for the replica to create sandboxes and sign tickets
    /// by it. From an older one it answers reads and kills until the store answers.
    #[serde(default = "d_boot_snapshot_max_age_secs")]
    pub boot_snapshot_max_age_secs: u64,
    /// How long owner resolution waits for the node a tag names.
    #[serde(default = "d_tag_question_timeout_ms")]
    pub tag_question_timeout_ms: u64,
    /// How long the operation of an archived pause stays open: past it nothing says whether its
    /// node archived.
    #[serde(default = "d_pause_operation_ttl_secs")]
    pub pause_operation_ttl_secs: u64,
    /// How long the caller of an archived resume waits: past it the resume goes on, and the
    /// caller hears that the sandbox is on its way.
    #[serde(default = "d_archived_resume_timeout_secs")]
    pub archived_resume_timeout_secs: u64,
    /// How long after its assignment the target of an archived resume may start it.
    #[serde(default = "d_restore_lease_secs")]
    pub restore_lease_secs: u64,
    /// How old a pending restore is that a resume has its target refuse, where the target never
    /// heard of it: whoever wrote it sends it within milliseconds.
    #[serde(default = "d_restore_fence_after_ms")]
    pub restore_fence_after_ms: u64,
    /// How long a target from which this replica has no frame may leave every question about its
    /// restore unanswered before the sandbox goes to another node.
    #[serde(default = "d_silent_target_after_ms")]
    pub silent_target_after_ms: u64,
    /// The lifetime of a `connect` ticket.
    #[serde(default = "d_ticket_ttl_secs")]
    pub ticket_ttl_secs: u32,
    /// A node's silence after which its sandboxes read as lost.
    #[serde(default = "d_lost_declare_after_secs")]
    pub lost_declare_after_secs: u64,
    /// A node's silence after which it is evicted.
    #[serde(default = "d_evict_after_secs")]
    pub evict_after_secs: u64,
    /// Directory changes one batch sends at most.
    #[serde(default = "d_directory_batch_max")]
    pub directory_batch_max: usize,
    /// Directory changes waiting for Redis at most.
    #[serde(default = "d_directory_pending_max")]
    pub directory_pending_max: usize,
    /// Event streams of operations one tenant holds open here at most.
    #[serde(default = "d_event_streams_per_tenant")]
    pub event_streams_per_tenant: usize,
    /// Event streams of operations open here at most.
    #[serde(default = "d_event_streams_max")]
    pub event_streams_max: usize,
    /// The largest resizable vCPU count a create may declare.
    #[serde(default = "d_resizable_vcpus_max")]
    pub resizable_vcpus_max: u32,
    /// The starts under way at which a node is given no restore of a checkpoint: those it
    /// reports and those the replica sent it since.
    #[serde(default = "d_max_starting_per_node")]
    pub max_starting_per_node: u32,
    /// The least disk each of a node's two trees has free to be given a restore.
    #[serde(default = "d_min_free_disk_mib")]
    pub min_free_disk_mib: u64,
}

fn d_default_vcpus() -> u32 {
    2
}
fn d_default_mem_mib() -> u64 {
    2_048
}
fn d_default_disk_mib() -> u64 {
    4_096
}
fn d_default_runtime_profile() -> String {
    "default".to_owned()
}
fn d_default_ttl_secs() -> u64 {
    3_600
}
fn d_list_concurrency() -> usize {
    64
}
fn d_list_deadline_ms() -> u64 {
    2_000
}
fn d_boot_snapshot_interval_secs() -> u64 {
    60
}
fn d_boot_snapshot_max_age_secs() -> u64 {
    86_400
}
fn d_boot_store_deadline_ms() -> u64 {
    10_000
}
fn d_tag_question_timeout_ms() -> u64 {
    200
}
fn d_pause_operation_ttl_secs() -> u64 {
    3_600
}
fn d_archived_resume_timeout_secs() -> u64 {
    180
}
fn d_restore_lease_secs() -> u64 {
    900
}
fn d_restore_fence_after_ms() -> u64 {
    2_000
}
fn d_silent_target_after_ms() -> u64 {
    10_000
}
fn d_ticket_ttl_secs() -> u32 {
    300
}
fn d_lost_declare_after_secs() -> u64 {
    600
}
fn d_evict_after_secs() -> u64 {
    3_600
}
fn d_directory_batch_max() -> usize {
    512
}
fn d_directory_pending_max() -> usize {
    16_384
}
fn d_resizable_vcpus_max() -> u32 {
    32
}
fn d_event_streams_per_tenant() -> usize {
    64
}

fn d_event_streams_max() -> usize {
    4_096
}

fn d_max_starting_per_node() -> u32 {
    PlannerSettings::default().max_starting_per_node
}
fn d_min_free_disk_mib() -> u64 {
    PlannerSettings::default().min_free_disk_mib
}

/// `[placement]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementSection {
    /// The placement domain.
    pub domain: String,
    /// The replicas a tenant's rate budget is divided by.
    #[serde(default = "d_replicas")]
    pub replicas: u32,
    /// How long a caller waits for a create, at most, and by default.
    #[serde(default = "d_create_wait_timeout_secs")]
    pub create_wait_timeout_secs: u64,
    /// The time a create keeps back from its node to answer in.
    #[serde(default = "d_create_return_margin_ms")]
    pub create_return_margin_ms: u64,
    /// The timeout from which the return margin applies.
    #[serde(default = "d_create_return_margin_from_ms")]
    pub create_return_margin_from_ms: u64,
    /// The longest time between two admission rounds.
    #[serde(default = "d_round_interval_ms")]
    pub round_interval_ms: u64,
    /// How long a node connection may take.
    #[serde(default = "d_node_timeout_ms")]
    pub node_connect_timeout_ms: u64,
    /// How long a node request may take.
    #[serde(default = "d_node_timeout_ms")]
    pub node_request_timeout_ms: u64,
    /// How often a node connection is pinged, an idle one too.
    #[serde(default = "d_node_keep_alive_interval_ms")]
    pub node_keep_alive_interval_ms: u64,
    /// How long a ping may go unanswered before its connection is closed.
    #[serde(default = "d_node_keep_alive_timeout_ms")]
    pub node_keep_alive_timeout_ms: u64,
    /// How many times a host fault is retried.
    #[serde(default = "d_create_retries")]
    pub create_retries: u32,
    /// How long past its deadline an unknown attempt waits for its node.
    #[serde(default = "d_clock_skew_allowance_ms")]
    pub clock_skew_allowance_ms: u64,
    /// Below this use of a node, in percent, creates spread; equal to the other level they
    /// spread at any use.
    #[serde(default = "d_fill_low_percent")]
    pub fill_low_percent: u8,
    /// Between the two levels creates fill the fuller node first; above this one they spread.
    #[serde(default = "d_fill_high_percent")]
    pub fill_high_percent: u8,
    /// Wait tickets a create sends where the cell has little room.
    #[serde(default = "d_ticket_fanout")]
    pub ticket_fanout: u32,
    /// Wait tickets a large create sends.
    #[serde(default = "d_large_ticket_fanout")]
    pub large_ticket_fanout: u32,
    /// A create above this many vCPUs is large.
    #[serde(default = "d_large_above_vcpus")]
    pub large_above_vcpus: u32,
    /// A create above this much memory is large.
    #[serde(default = "d_large_above_memory_mib")]
    pub large_above_memory_mib: u64,
    /// How long tickets may bring no offer before their create is placed again.
    #[serde(default = "d_ticket_reprobe_ms")]
    pub ticket_reprobe_ms: u64,
    /// Whether creates wait at nodes with tickets, and nodes offer them room.
    #[serde(default = "d_offers_enabled")]
    pub offers_enabled: bool,
    /// How many beats a node may be silent before its attempts go elsewhere.
    #[serde(default = "d_node_silent_beats")]
    pub node_silent_beats: u32,
}

fn d_replicas() -> u32 {
    1
}
fn d_create_wait_timeout_secs() -> u64 {
    PlacementSettings::default().create_wait_timeout_secs
}
fn d_create_return_margin_ms() -> u64 {
    1_000
}
fn d_create_return_margin_from_ms() -> u64 {
    3_000
}
fn d_round_interval_ms() -> u64 {
    PlacementSettings::default().round_interval_ms
}
fn d_node_timeout_ms() -> u64 {
    5_000
}
fn d_node_keep_alive_interval_ms() -> u64 {
    10_000
}
fn d_node_keep_alive_timeout_ms() -> u64 {
    5_000
}
fn d_create_retries() -> u32 {
    PlacementSettings::default().create_retries
}
fn d_clock_skew_allowance_ms() -> u64 {
    PlacementSettings::default().clock_skew_allowance_ms
}
fn d_fill_low_percent() -> u8 {
    PlacementSettings::default().fill_low_percent
}
fn d_fill_high_percent() -> u8 {
    PlacementSettings::default().fill_high_percent
}
fn d_ticket_fanout() -> u32 {
    PlacementSettings::default().ticket_fanout
}
fn d_large_ticket_fanout() -> u32 {
    PlacementSettings::default().large_ticket_fanout
}
fn d_large_above_vcpus() -> u32 {
    PlacementSettings::default().large_above_vcpus
}
fn d_large_above_memory_mib() -> u64 {
    PlacementSettings::default().large_above_memory_mib
}
fn d_ticket_reprobe_ms() -> u64 {
    PlacementSettings::default().ticket_reprobe_ms
}
fn d_offers_enabled() -> bool {
    PlacementSettings::default().offers_enabled
}
fn d_node_silent_beats() -> u32 {
    PlacementSettings::default().node_silent_beats
}

impl PlacementSection {
    /// What the scheduler decides by, within its bounds. Each field is named: a setting the
    /// scheduler gains is one the section states.
    pub fn settings(&self) -> agentrun_scheduling::Result<PlacementSettings> {
        PlacementSettings {
            fill_low_percent: self.fill_low_percent,
            fill_high_percent: self.fill_high_percent,
            ticket_fanout: self.ticket_fanout,
            large_ticket_fanout: self.large_ticket_fanout,
            large_above_vcpus: self.large_above_vcpus,
            large_above_memory_mib: self.large_above_memory_mib,
            ticket_reprobe_ms: self.ticket_reprobe_ms,
            offers_enabled: self.offers_enabled,
            clock_skew_allowance_ms: self.clock_skew_allowance_ms,
            create_retries: self.create_retries,
            node_silent_beats: self.node_silent_beats,
            round_interval_ms: self.round_interval_ms,
            node_connect_timeout_ms: self.node_connect_timeout_ms,
            node_request_timeout_ms: self.node_request_timeout_ms,
            create_wait_timeout_secs: self.create_wait_timeout_secs,
        }
        .validate()
    }

    /// The bounds of the connections to the nodes' placement service: a node whose network was
    /// cut is noticed sooner than a peer of an ordinary call is.
    pub fn connector(&self) -> ConnectorSettings {
        ConnectorSettings {
            ping_interval: Duration::from_millis(self.node_keep_alive_interval_ms),
            ping_timeout: Duration::from_millis(self.node_keep_alive_timeout_ms),
            ..ConnectorSettings::default()
        }
    }
}

/// `[store]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StoreSection {
    /// The store API's origin, `http://` or `https://`.
    pub url: String,
    /// `tls`, `loopback-cleartext` or `trusted-proxy`; the URL's scheme says which where this is
    /// absent, and cleartext off the host needs `trusted-proxy`.
    #[serde(default)]
    pub transport: Option<String>,
    /// The API server role's token.
    pub token_file: PathBuf,
}

/// `[redis]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RedisSection {
    /// The Redis URL.
    pub url: String,
    /// The prefix of every key.
    pub key_prefix: String,
    /// Every call's deadline.
    #[serde(default = "d_redis_deadline_ms")]
    pub deadline_ms: u64,
    /// A directory key's life after its last publish.
    #[serde(default = "d_directory_ttl_secs")]
    pub directory_ttl_secs: u64,
}

fn d_redis_deadline_ms() -> u64 {
    50
}
fn d_directory_ttl_secs() -> u64 {
    3_600
}

/// `[ticket]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TicketSection {
    /// The signing key's ID.
    pub signing_key_id: String,
    /// The 32-byte seed as unpadded base64url: a secret file.
    pub signing_seed_file: PathBuf,
    /// The public halves every verifier holds, as the public ingress lists them. Where there are
    /// any, a signing key that is not among them is refused.
    #[serde(default)]
    pub verifier_keys: Vec<VerifierKey>,
    /// Whether the cell issues tickets for one port. A node whose build does not know them refuses
    /// each: true once every node of the cell does.
    #[serde(default)]
    pub port_tickets: bool,
}

/// The public half of one ticket key.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VerifierKey {
    /// The key ID.
    pub kid: String,
    /// The Ed25519 public key, 32 bytes as unpadded base64url.
    pub public_key: String,
}

impl TicketSection {
    /// The keys the verifiers hold; none where the configuration does not say.
    pub fn verifiers(&self) -> Result<Option<KeySet>> {
        if self.verifier_keys.is_empty() {
            return Ok(None);
        }
        let keys: std::result::Result<Vec<IssuerKey>, _> = self
            .verifier_keys
            .iter()
            .map(|key| IssuerKey::parse(&key.kid, &key.public_key))
            .collect();
        keys.and_then(KeySet::new)
            .map(Some)
            .map_err(|source| ApiError::TicketKey {
                source,
                location: snafu::location!(),
            })
    }
}

/// `[toolkits]`: the cell's toolkit seal keys, which the admin worker holds too.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolkitsSection {
    /// The seal keys, each 32 bytes as unpadded base64url, separated by whitespace, the sealing
    /// one first: a secret file. A build's operation keeps its source sealed under the first, so
    /// the admin worker can send the build again.
    pub seal_key_file: PathBuf,
}

/// A service role's tokens: one per line of the file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceSection {
    /// The token file.
    pub token_file: PathBuf,
}

/// `[migration]`: the migrator's tokens and the cell's migration settings. None of the
/// settings has a built-in default: a cell that states none admits the migrator's calls and
/// refuses every move, and one that states some states them all.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationSection {
    /// The token file.
    pub token_file: PathBuf,
    /// How long a migration is observed before the admin worker looks at it.
    #[serde(default)]
    pub deadline_secs: Option<u64>,
    /// How long after the source stops its commit may still be sent.
    #[serde(default)]
    pub stop_timeout_secs: Option<u64>,
    /// How long a restore stays admissible at its target.
    #[serde(default)]
    pub restore_lease_secs: Option<u64>,
    /// Attempts in all, the source's own included.
    #[serde(default)]
    pub retry_attempts: Option<u32>,
    /// How long after the commit a recovery may go on giving attempts.
    #[serde(default)]
    pub retry_window_secs: Option<u64>,
    /// The most memory rounds before the stop, 0 to 32.
    #[serde(default)]
    pub rounds: Option<u32>,
    /// A round of at most this many MiB ...
    #[serde(default)]
    pub round_residual_mib: Option<u32>,
    /// ... that took at most this long is the last.
    #[serde(default)]
    pub round_residual_ms: Option<u32>,
    /// How long the rounds may run in all.
    #[serde(default)]
    pub rounds_secs: Option<u64>,
    /// How much longer than the deadline the target's hold of room lives.
    #[serde(default)]
    pub hold_margin_secs: Option<u64>,
}

/// The migration settings a cell states, checked against each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MigrationSettings {
    pub deadline_secs: u64,
    pub stop_timeout_secs: u64,
    pub restore_lease_secs: u64,
    pub retry_attempts: u32,
    pub retry_window_secs: u64,
    pub rounds: u32,
    pub round_residual_mib: u32,
    pub round_residual_ms: u32,
    pub rounds_secs: u64,
    pub hold_margin_secs: u64,
}

/// The longest a target holds room for a guest that does not come.
const MOST_HELD_SECS: u64 = 86_400;

impl MigrationSection {
    /// The section's service tokens.
    pub fn service(&self) -> ServiceSection {
        ServiceSection {
            token_file: self.token_file.clone(),
        }
    }

    /// The settings, where the section states them; a section that states some and not all,
    /// or values that contradict each other, is refused.
    pub fn settings(&self) -> Result<Option<MigrationSettings>> {
        let stated = [
            self.deadline_secs.is_some(),
            self.stop_timeout_secs.is_some(),
            self.restore_lease_secs.is_some(),
            self.retry_attempts.is_some(),
            self.retry_window_secs.is_some(),
            self.rounds.is_some(),
            self.round_residual_mib.is_some(),
            self.round_residual_ms.is_some(),
            self.rounds_secs.is_some(),
            self.hold_margin_secs.is_some(),
        ];
        if stated.iter().all(|s| !s) {
            return Ok(None);
        }
        let missing = || ApiError::config("[migration] states some settings and not all");
        let settings = MigrationSettings {
            deadline_secs: self.deadline_secs.ok_or_else(missing)?,
            stop_timeout_secs: self.stop_timeout_secs.ok_or_else(missing)?,
            restore_lease_secs: self.restore_lease_secs.ok_or_else(missing)?,
            retry_attempts: self.retry_attempts.ok_or_else(missing)?,
            retry_window_secs: self.retry_window_secs.ok_or_else(missing)?,
            rounds: self.rounds.ok_or_else(missing)?,
            round_residual_mib: self.round_residual_mib.ok_or_else(missing)?,
            round_residual_ms: self.round_residual_ms.ok_or_else(missing)?,
            rounds_secs: self.rounds_secs.ok_or_else(missing)?,
            hold_margin_secs: self.hold_margin_secs.ok_or_else(missing)?,
        };
        let refuse = |reason: &str| Err(ApiError::config(format!("[migration]: {reason}")));
        if settings.rounds > 32 {
            return refuse("rounds is at most 32");
        }
        let stopped = settings
            .rounds_secs
            .saturating_add(settings.stop_timeout_secs);
        if stopped >= settings.deadline_secs {
            return refuse("rounds_secs + stop_timeout_secs is below deadline_secs");
        }
        if settings.hold_margin_secs < settings.restore_lease_secs {
            return refuse("hold_margin_secs is at least restore_lease_secs");
        }
        if !(2..=16).contains(&settings.retry_attempts) {
            return refuse("retry_attempts is 2 to 16");
        }
        if !(60..=3_600).contains(&settings.restore_lease_secs) {
            return refuse("restore_lease_secs is 60 to 3,600");
        }
        if !(1..=3_600).contains(&settings.stop_timeout_secs) {
            return refuse("stop_timeout_secs is 1 to 3,600");
        }
        if !(1..=86_400).contains(&settings.retry_window_secs) {
            return refuse("retry_window_secs is 1 to 86,400");
        }
        if settings.retry_window_secs <= settings.restore_lease_secs {
            return refuse("retry_window_secs is above restore_lease_secs");
        }
        if settings.rounds > 0 {
            // A round is the last once it copied this little in this little time: with 0 none is,
            // and a guest that writes next to nothing "does not converge".
            if !(1..=65_536).contains(&settings.round_residual_mib) {
                return refuse("round_residual_mib is 1 to 65,536");
            }
            if !(1..=60_000).contains(&settings.round_residual_ms) {
                return refuse("round_residual_ms is 1 to 60,000");
            }
            if !(1..=600).contains(&settings.rounds_secs) {
                return refuse("rounds_secs is 1 to 600");
            }
        }
        let held = settings
            .deadline_secs
            .saturating_add(settings.hold_margin_secs);
        if held > MOST_HELD_SECS {
            return refuse("deadline_secs + hold_margin_secs is at most 86,400");
        }
        Ok(Some(settings))
    }
}

/// `[e2b]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct E2bSection {
    /// The path the facade is mounted under.
    pub path_prefix: String,
    /// The SDK domain; absent, the public ingress endpoint's host.
    #[serde(default)]
    pub sdk_domain: Option<String>,
}

/// Whether a tenant's limiter refuses or only counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RateMode {
    /// A request past its budget answers `429`.
    #[default]
    Enforced,
    /// Counted and admitted; no `RateLimit-*` header, never `Retry-After`.
    Shadow,
}

/// A group's budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RateBudget {
    /// Requests a period.
    pub rate: u64,
    /// The burst; the rate by default.
    #[serde(default)]
    pub burst: Option<u64>,
    /// The period; 1 s by default.
    #[serde(default = "d_period_secs")]
    pub period_secs: u64,
}

fn d_period_secs() -> u64 {
    1
}

/// The budget of pauses of one sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PauseBudget {
    /// Pauses a period, which is also the burst.
    pub limit: u64,
    /// The period.
    pub period_secs: u64,
}

/// A tenant's rate limits: each group it names has a budget; a group it does not name is
/// unlimited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimits {
    /// Enforced or shadow.
    #[serde(default)]
    pub mode: RateMode,
    /// The list `GET`s.
    pub list: Option<RateBudget>,
    /// Every other `GET`.
    pub read: Option<RateBudget>,
    /// Create and `:fork`.
    pub create: Option<RateBudget>,
    /// Every `DELETE`.
    pub delete: Option<RateBudget>,
    /// `:connect` and `:ingress`.
    pub ticket: Option<RateBudget>,
    /// Every other mutation.
    pub mutate: Option<RateBudget>,
    /// `:pause`, a budget per sandbox.
    pub pause_per_sandbox: Option<PauseBudget>,
    /// The requests that may be open at once. Enforced in shadow mode too.
    #[serde(default)]
    pub max_in_flight: MaxInFlight,
}

/// The requests of a tenant that one replica holds open at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaxInFlight {
    /// Creates and forks, which wait for a node and a guest.
    pub create: u32,
    /// Every other request.
    pub other: u32,
}

impl Default for MaxInFlight {
    fn default() -> Self {
        MaxInFlight {
            create: 1_024,
            other: 1_024,
        }
    }
}

/// `[[tenants]]`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TenantSection {
    /// The tenant's unique name; the store draws its ID.
    pub name: String,
    /// The tenant's bearer tokens, one per line.
    pub token_file: PathBuf,
    /// The credential epoch the tokens belong to; above 0.
    pub auth_epoch: u64,
    /// The operator's version of the tenant's settings: the store refuses a lower one, and other
    /// settings under the same one. Absent, the last write wins within one epoch.
    #[serde(default)]
    pub config_revision: Option<u64>,
    /// A revoked tenant is refused at once.
    #[serde(default)]
    pub revoked: bool,
    /// The tenant's E2B key; only with `[e2b]`.
    #[serde(default)]
    pub e2b_key_file: Option<PathBuf>,
    /// The tenant's rate limits.
    #[serde(default)]
    pub rate_limits: Option<RateLimits>,
    /// Fairness: the weight.
    #[serde(default = "d_weight")]
    pub scheduling_weight: u32,
    /// Fairness: the most operations queued.
    #[serde(default = "d_max_queued")]
    pub max_queued_operations: u32,
    /// Fairness: the most operations admitted, or accepted by a node, that no report shows yet.
    #[serde(default = "d_max_admitted")]
    pub max_admitted_operations: u32,
    /// Fairness: the most running sandboxes.
    #[serde(default = "d_max_running")]
    pub max_running_sandboxes: u32,
    /// The policy the store keeps.
    #[serde(default)]
    pub quota_mode: QuotaModeSetting,
    #[serde(default)]
    pub quota_limit: u64,
    #[serde(default)]
    pub quota_margin: u64,
    #[serde(default)]
    pub redis_degrade: RedisDegradeSetting,
    #[serde(default = "d_local_bucket_capacity")]
    pub local_bucket_capacity: u64,
    #[serde(default = "d_local_refill_per_second")]
    pub local_refill_per_second: f64,
    #[serde(default)]
    pub archive_target: ArchiveTargetSetting,
    #[serde(default)]
    pub archive_after_secs: u64,
    #[serde(default)]
    pub artifact_sharing: ArtifactSharingSetting,
    #[serde(default = "d_fork_max")]
    pub fork_max: u32,
    #[serde(default = "d_sandbox_vcpus_max")]
    pub sandbox_vcpus_max: u32,
    #[serde(default = "d_sandbox_mem_mib_max")]
    pub sandbox_mem_mib_max: u64,
    #[serde(default)]
    pub default_class: ClassSetting,
    #[serde(default)]
    pub max_class: ClassSetting,
    #[serde(default = "d_remote_memory")]
    pub remote_memory: Vec<RemoteMemoryBackend>,
    #[serde(default = "d_rootfs")]
    pub rootfs: Vec<RootfsRealization>,
    #[serde(default)]
    pub virt: VirtSetting,
    #[serde(default)]
    pub network_ceiling: Option<PolicyReferenceSetting>,
    #[serde(default)]
    pub replica_period_secs: Option<u64>,
    /// The most GiB that a sandbox's data disk and the space of its disk versions take
    /// together; 0 lets the tenant have neither. None: 64.
    #[serde(default)]
    pub data_disk_gib_max: Option<u64>,
    /// The newest this many disk versions stay where a create's rules name neither a count nor
    /// a time; 0 fills in none. None: 100.
    #[serde(default)]
    pub disk_version_keep_last_count: Option<u64>,
    /// The most GiB that the distinct objects of the tenant's durable disk versions take at the
    /// origin; 0 lets it have none. None: 1024.
    #[serde(default)]
    pub durable_disk_version_gib_max: Option<u64>,
    /// The most durable disk versions of the tenant; 0 lets it have none. None: 10000.
    #[serde(default)]
    pub durable_disk_version_max: Option<u64>,
}

fn d_weight() -> u32 {
    1
}
fn d_max_queued() -> u32 {
    1_000
}
fn d_max_admitted() -> u32 {
    1_024
}
fn d_max_running() -> u32 {
    10_000
}
fn d_local_bucket_capacity() -> u64 {
    10
}
fn d_local_refill_per_second() -> f64 {
    1.0
}
fn d_fork_max() -> u32 {
    100
}
fn d_sandbox_vcpus_max() -> u32 {
    32
}
fn d_sandbox_mem_mib_max() -> u64 {
    65_536
}
fn d_remote_memory() -> Vec<RemoteMemoryBackend> {
    vec![RemoteMemoryBackend::Device]
}
fn d_rootfs() -> Vec<RootfsRealization> {
    vec![RootfsRealization::Served, RootfsRealization::Assembled]
}

macro_rules! setting {
    ($(#[$doc:meta])* $name:ident => $model:ty, $default:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
        #[serde(transparent)]
        pub struct $name(pub $model);

        impl Default for $name {
            fn default() -> Self {
                $name($default)
            }
        }
    };
}

setting!(
    /// `quota_mode`, `off` by default.
    QuotaModeSetting => QuotaMode, QuotaMode::Off
);
setting!(
    /// `redis_degrade`, `local_rate_limit` by default.
    RedisDegradeSetting => RedisDegradeMode, RedisDegradeMode::LocalRateLimit
);
setting!(
    /// `archive_target`, `object_storage` by default.
    ArchiveTargetSetting => ArchiveTarget, ArchiveTarget::ObjectStorage
);
setting!(
    /// `artifact_sharing`, `grants` by default.
    ArtifactSharingSetting => ArtifactSharing, ArtifactSharing::Grants
);
setting!(
    /// A class, `latency_sensitive` by default.
    ClassSetting => SandboxClass, SandboxClass::LatencySensitive
);
setting!(
    /// `virt`, `any` by default.
    VirtSetting => TenantVirt, TenantVirt::Any
);

/// A network policy version the configuration names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyReferenceSetting {
    pub policy_id: String,
    pub version: String,
}

impl PolicyReferenceSetting {
    /// The reference as the store's model.
    pub fn model(&self) -> NetworkPolicyReference {
        NetworkPolicyReference {
            policy_id: self.policy_id.clone(),
            version: self.version.clone(),
        }
    }
}

/// `[[nodes]]`: one admitted incarnation.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSection {
    /// The node's ID.
    pub node_id: String,
    /// The admitted incarnation, UUID text.
    pub instance_uid: String,
    /// The token the node presents to the cell.
    pub identity_token_file: PathBuf,
    /// The token the cell presents to the node.
    pub control_token_file: PathBuf,
}

impl ServerConfig {
    /// Parses and checks a configuration's text.
    pub fn parse(text: &str) -> Result<Self> {
        let config: ServerConfig = toml::from_str(text)
            .map_err(|error| ApiError::config(format!("the file does not parse: {error}")))?;
        config.check()?;
        Ok(config)
    }

    /// Reads and checks a configuration file.
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|error| ApiError::File {
            what: path.display().to_string(),
            error,
            location: snafu::location!(),
        })?;
        Self::parse(&text)
    }

    /// The replica's ID, after the environment's override.
    pub fn replica_id(&self) -> String {
        std::env::var("AGENTRUN_API_SERVER_REPLICA_ID")
            .ok()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| self.api_server.replica_id.clone())
    }

    /// The listener's transport.
    pub fn transport(&self) -> Result<ListenerMode> {
        mode_of("api.transport", &self.api.transport)
    }

    /// The listener of the internal routes, where they have one of their own.
    pub fn internal_listener(&self) -> Result<Option<InternalListener>> {
        let Some(listen) = self.api.internal_listen else {
            return match self.api.internal_transport {
                Some(_) => Err(ApiError::config(
                    "api.internal_transport needs api.internal_listen",
                )),
                None => Ok(None),
            };
        };
        let transport = match &self.api.internal_transport {
            Some(text) => mode_of("api.internal_transport", text)?,
            None => self.transport()?,
        };
        Ok(Some(InternalListener { listen, transport }))
    }

    /// What is asked of the addresses that nodes state.
    pub fn node_addresses(&self) -> Result<NodeAddresses> {
        let (listen, transport) = match self.internal_listener()? {
            Some(internal) => (internal.listen, internal.transport),
            None => (self.api.listen, self.transport()?),
        };
        let section = &self.node_addresses;
        let allowed = networks("node_addresses.allowed_cidrs", &section.allowed_cidrs)?;
        Ok(NodeAddresses {
            rule: Arc::new(AddressRule {
                require_tls: section
                    .require_tls
                    .unwrap_or(transport == ListenerMode::Tls),
                allowed,
                // Nodes that reach this server on its own host are there too.
                own_host: listen.ip().is_loopback(),
            }),
            names: section.require_name,
        })
    }

    /// Whether a platform caller on a TLS connection needs a certificate of the cell.
    pub fn platform_certificates(&self) -> Result<bool> {
        let transport = match self.internal_listener()? {
            Some(internal) => internal.transport,
            None => self.transport()?,
        };
        match self.api.platform_certificates {
            Some(PlatformCertificates::Optional) => Ok(false),
            // Behind a proxy the server sees no certificate of its callers.
            Some(PlatformCertificates::Required) if !transport.serves_tls() => {
                Err(ApiError::config(format!(
                    "api.platform_certificates required needs a transport with TLS, and the \
                     internal routes have {transport}"
                )))
            }
            Some(PlatformCertificates::Required) => Ok(true),
            None => Ok(transport == ListenerMode::Tls),
        }
    }

    /// Refuses a listener whose transport its address or this configuration does not suit.
    fn check_listener(&self, key: &str, listen: SocketAddr, transport: ListenerMode) -> Result<()> {
        if transport == ListenerMode::LoopbackCleartext && !listen.ip().is_loopback() {
            return Err(ApiError::config(format!(
                "{key} is not a loopback address, which the transport loopback-cleartext needs"
            )));
        }
        if transport.serves_tls() && self.tls.is_none() {
            return Err(ApiError::config(format!(
                "the transport {transport} of {key} needs [tls]"
            )));
        }
        Ok(())
    }

    /// The descriptors a replica of this configuration may need: one for each connection it
    /// accepts, its connections to each node, and what else it opens.
    pub fn descriptors(&self) -> u64 {
        const OF_A_NODE: usize = 4;
        const BESIDE: usize = 1_024;
        let listeners = 1 + usize::from(self.api.internal_listen.is_some());
        let need = self.api.max_connections * listeners + self.nodes.len() * OF_A_NODE + BESIDE;
        u64::try_from(need).unwrap_or(u64::MAX)
    }

    /// Checks every rule a start refuses.
    pub fn check(&self) -> Result<()> {
        let refuse = |reason: String| Err(ApiError::config(reason));
        self.check_listener("api.listen", self.api.listen, self.transport()?)?;
        if let Some(internal) = self.internal_listener()? {
            self.check_listener("api.internal_listen", internal.listen, internal.transport)?;
            if internal.listen == self.api.listen {
                return refuse("api.internal_listen is api.listen".into());
            }
        }
        self.platform_certificates()?;
        self.node_addresses()?;
        self.trusted_proxies()?;
        let dial = self.store.transport.as_deref();
        dial.map(str::parse)
            .transpose()
            .and_then(|stated| DialMode::of(&self.store.url, stated, self.tls.is_some()))
            .map_err(|error| ApiError::config(format!("[store]: {error}")))?;
        if let Some(migration) = &self.migration {
            migration.settings()?;
        }
        let s = &self.api_server;
        if s.replica_id.is_empty() {
            return refuse("api_server.replica_id is empty".into());
        }
        for (what, origin) in [
            ("public_endpoint", &s.public_endpoint),
            ("ingress_endpoint", &s.ingress_endpoint),
        ] {
            if !(origin.starts_with("http://") || origin.starts_with("https://")) {
                return refuse(format!("api_server.{what} is not an HTTP origin"));
            }
        }
        if let Some(domain) = &s.browser_domain
            && agentrun_cp_e2b::SdkDomain::parse(domain).is_err()
        {
            return refuse("api_server.browser_domain is not a DNS name".into());
        }
        let bounded = |what: &str, value: u64, low: u64, high: u64| -> Result<()> {
            if (low..=high).contains(&value) {
                Ok(())
            } else {
                Err(ApiError::config(format!(
                    "{what} {value} is outside {low} to {high}"
                )))
            }
        };
        bounded(
            "api_server.list_concurrency",
            s.list_concurrency as u64,
            1,
            1_024,
        )?;
        // A quarter of it holds the largest commit of a node.
        bounded(
            "api.body_memory_mib",
            self.api.body_memory_mib as u64,
            32,
            65_536,
        )?;
        bounded("api.lame_duck_secs", self.api.lame_duck_secs, 0, 60)?;
        bounded("api.stop_drain_secs", self.api.stop_drain_secs, 0, 3_600)?;
        for (name, value, least) in [
            ("api.max_connections", self.api.max_connections, 16),
            (
                "api.max_connections_per_address",
                self.api.max_connections_per_address,
                0,
            ),
            ("api.max_in_flight", self.api.max_in_flight, 1),
        ] {
            bounded(name, value as u64, least, 1_048_576)?;
        }
        bounded("api_server.list_deadline_ms", s.list_deadline_ms, 1, 60_000)?;
        bounded(
            "api_server.boot_snapshot_interval_secs",
            s.boot_snapshot_interval_secs,
            1,
            86_400,
        )?;
        bounded(
            "api_server.boot_store_deadline_ms",
            s.boot_store_deadline_ms,
            1,
            600_000,
        )?;
        bounded(
            "api_server.boot_snapshot_max_age_secs",
            s.boot_snapshot_max_age_secs,
            60,
            31_536_000,
        )?;
        bounded(
            "api_server.tag_question_timeout_ms",
            s.tag_question_timeout_ms,
            1,
            14_999,
        )?;
        bounded(
            "api_server.pause_operation_ttl_secs",
            s.pause_operation_ttl_secs,
            1,
            86_400,
        )?;
        bounded(
            "api_server.archived_resume_timeout_secs",
            s.archived_resume_timeout_secs,
            1,
            3_600,
        )?;
        // A node takes no restore whose lease is longer than this.
        bounded(
            "api_server.restore_lease_secs",
            s.restore_lease_secs,
            1,
            3_600,
        )?;
        bounded(
            "api_server.restore_fence_after_ms",
            s.restore_fence_after_ms,
            500,
            (s.restore_lease_secs * 1_000 - 1).min(60_000),
        )?;
        bounded(
            "api_server.silent_target_after_ms",
            s.silent_target_after_ms,
            1_000,
            600_000,
        )?;
        bounded(
            "api_server.ticket_ttl_secs",
            u64::from(s.ticket_ttl_secs),
            1,
            86_400,
        )?;
        bounded(
            "api_server.directory_batch_max",
            s.directory_batch_max as u64,
            1,
            65_536,
        )?;
        bounded(
            "api_server.directory_pending_max",
            s.directory_pending_max as u64,
            1,
            1_048_576,
        )?;
        bounded(
            "api_server.event_streams_per_tenant",
            s.event_streams_per_tenant as u64,
            1,
            65_536,
        )?;
        bounded(
            "api_server.event_streams_max",
            s.event_streams_max as u64,
            1,
            65_536,
        )?;
        bounded(
            "api_server.resizable_vcpus_max",
            u64::from(s.resizable_vcpus_max),
            1,
            32,
        )?;
        bounded(
            "api_server.max_starting_per_node",
            u64::from(s.max_starting_per_node),
            1,
            65_536,
        )?;
        bounded(
            "api_server.min_free_disk_mib",
            s.min_free_disk_mib,
            1,
            1 << 30,
        )?;
        bounded(
            "api_server.default_ttl_secs",
            s.default_ttl_secs,
            1,
            604_800,
        )?;
        if let Some(network) = &s.default_network {
            crate::create::check_default_network(network)?;
        }
        if s.default_vcpus == 0 || s.default_mem_mib == 0 || s.default_disk_mib == 0 {
            return refuse("a create's default shape is zero".into());
        }
        let least = s
            .lost_declare_after_secs
            .max(agentrun_domain::DEADLINE_BUCKET_SECS);
        if s.evict_after_secs < least {
            return refuse(format!(
                "api_server.evict_after_secs must be at least lost_declare_after_secs and {}",
                agentrun_domain::DEADLINE_BUCKET_SECS
            ));
        }
        let p = &self.placement;
        if p.domain.is_empty() {
            return refuse("placement.domain is empty".into());
        }
        if let Err(error) = p.settings() {
            return refuse(format!("[placement]: {error}"));
        }
        bounded(
            "placement.replicas",
            u64::from(p.replicas),
            1,
            u64::from(REPLICAS_MAX),
        )?;
        if p.create_wait_timeout_secs == 0
            || p.round_interval_ms == 0
            || p.node_keep_alive_interval_ms == 0
            || p.node_keep_alive_timeout_ms == 0
        {
            return refuse("a placement interval or timeout is zero".into());
        }
        // With the longest readiness a template declares it stays within what a node takes.
        bounded(
            "placement.create_wait_timeout_secs",
            p.create_wait_timeout_secs,
            1,
            1_800,
        )?;
        if p.create_return_margin_ms >= p.create_return_margin_from_ms {
            return refuse(
                "placement.create_return_margin_ms must be below create_return_margin_from_ms"
                    .into(),
            );
        }
        if p.node_request_timeout_ms > p.create_wait_timeout_secs.saturating_mul(1_000) {
            return refuse("placement.node_request_timeout_ms is above the create wait".into());
        }
        if let Some(redis) = &self.redis {
            bounded("redis.deadline_ms", redis.deadline_ms, 1, 1_000)?;
            bounded(
                "redis.directory_ttl_secs",
                redis.directory_ttl_secs,
                1,
                86_400,
            )?;
            let prefix = redis.key_prefix.as_bytes();
            let safe = prefix
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'));
            if prefix.is_empty() || prefix.len() > 128 || !safe {
                return refuse("redis.key_prefix is not 1 to 128 of [A-Za-z0-9:_-]".into());
            }
        }
        if self.ticket.signing_key_id.is_empty() {
            return refuse("ticket.signing_key_id is empty".into());
        }
        self.ticket.verifiers()?;
        if let Some(e2b) = &self.e2b {
            agentrun_cp_e2b::PathPrefix::parse(&e2b.path_prefix)
                .map_err(|error| ApiError::config(error.to_string()))?;
            if let Some(domain) = &e2b.sdk_domain {
                agentrun_cp_e2b::SdkDomain::parse(domain)
                    .map_err(|error| ApiError::config(error.to_string()))?;
            }
        }
        self.metrics
            .settings()
            .map_err(|error| ApiError::config(format!("[metrics]: {error:?}")))?;
        let vcpus_max = self
            .tenants
            .iter()
            .map(|tenant| tenant.sandbox_vcpus_max)
            .fold(s.resizable_vcpus_max, u32::max);
        for (class, section) in &self.classes {
            if class != "latency_sensitive" && class != "best_effort" {
                return refuse(format!("classes.{class} names no class"));
            }
            section.limits.check(class, vcpus_max)?;
        }
        self.check_tenants()?;
        self.check_nodes()
    }

    fn check_tenants(&self) -> Result<()> {
        if self.tenants.is_empty() {
            return Err(ApiError::config("no tenant is configured"));
        }
        let mut names = BTreeSet::new();
        for t in &self.tenants {
            let what = format!("tenant {}", t.name);
            agentrun_identity::TenantName::parse(&t.name)
                .map_err(|error| ApiError::config(format!("{what}: {error}")))?;
            if !names.insert(t.name.as_str()) {
                return Err(ApiError::config(format!("{what} is named twice")));
            }
            if t.auth_epoch == 0 {
                return Err(ApiError::config(format!("{what}: auth_epoch is 0")));
            }
            if t.config_revision == Some(0) {
                return Err(ApiError::config(format!("{what}: config_revision is 0")));
            }
            if t.quota_mode.0 == QuotaMode::Approx && (t.quota_limit == 0 || self.redis.is_none()) {
                return Err(ApiError::config(format!(
                    "{what}: an approx quota needs a quota_limit above 0 and [redis]"
                )));
            }
            if t.e2b_key_file.is_some() && self.e2b.is_none() {
                return Err(ApiError::config(format!(
                    "{what}: e2b_key_file needs [e2b]"
                )));
            }
            for (list, empty) in [
                ("remote_memory", t.remote_memory.is_empty()),
                ("rootfs", t.rootfs.is_empty()),
            ] {
                if empty {
                    return Err(ApiError::config(format!("{what}: {list} is empty")));
                }
            }
            if t.remote_memory.iter().collect::<BTreeSet<_>>().len() != t.remote_memory.len()
                || t.rootfs.iter().collect::<BTreeSet<_>>().len() != t.rootfs.len()
            {
                return Err(ApiError::config(format!(
                    "{what}: a backend is named twice"
                )));
            }
            if class_rank(t.default_class.0) > class_rank(t.max_class.0) {
                return Err(ApiError::config(format!(
                    "{what}: default_class is above max_class"
                )));
            }
            if t.scheduling_weight == 0
                || t.max_queued_operations == 0
                || t.max_admitted_operations == 0
                || t.max_running_sandboxes == 0
            {
                return Err(ApiError::config(format!("{what}: a fairness term is zero")));
            }
            if !t.local_refill_per_second.is_finite() || t.local_refill_per_second <= 0.0 {
                return Err(ApiError::config(format!(
                    "{what}: local_refill_per_second is not above 0"
                )));
            }
            if let Some(limits) = &t.rate_limits {
                check_limits(&what, limits)?;
            }
        }
        Ok(())
    }

    fn check_nodes(&self) -> Result<()> {
        if self.nodes.is_empty() {
            return Err(ApiError::config("no node is configured"));
        }
        let mut ids = BTreeSet::new();
        for node in &self.nodes {
            agentrun_identity::NodeId::parse(&node.node_id)
                .map_err(|error| ApiError::config(format!("node {}: {error}", node.node_id)))?;
            agentrun_identity::Uuid::parse(&node.instance_uid).map_err(|_| {
                ApiError::config(format!("node {}: instance_uid is not a UUID", node.node_id))
            })?;
            if !ids.insert(node.node_id.as_str()) {
                return Err(ApiError::config(format!(
                    "node {} has two incarnations",
                    node.node_id
                )));
            }
        }
        Ok(())
    }

    /// The proxies whose word on a client's address is taken.
    pub fn trusted_proxies(&self) -> Result<TrustedProxies> {
        let nets = networks("audit.trusted_proxies", &self.audit.trusted_proxies)?;
        Ok(TrustedProxies::new(nets))
    }

    /// The top-level sections that differ from those of `running`.
    pub fn changed_from(&self, running: &ServerConfig) -> Vec<String> {
        let sections = |config: &ServerConfig| match serde_json::to_value(config) {
            Ok(Value::Object(sections)) => sections,
            _ => serde_json::Map::new(),
        };
        let running = sections(running);
        let changed = sections(self)
            .into_iter()
            .filter(|(name, section)| running.get(name) != Some(section));
        changed.map(|(name, _)| name).collect()
    }

    /// Refuses a reload that changes what only a start applies, and names it. [`RELOADED`] lists
    /// what a reload applies; everything else, a setting added later included, is fixed. No tenant
    /// is removed: `revoked` ends one.
    pub fn reloadable_from(&self, running: &ServerConfig) -> Result<()> {
        let values = |config: &ServerConfig| {
            serde_json::to_value(config)
                .map_err(|error| ApiError::config(format!("the settings do not compare: {error}")))
        };
        if let Some(changed) = first_change(&values(running)?, &values(self)?, "") {
            return Err(ApiError::config(format!(
                "a reload changes {changed}, which only a restart applies"
            )));
        }
        let names: BTreeSet<&str> = self.tenants.iter().map(|t| t.name.as_str()).collect();
        match running
            .tenants
            .iter()
            .find(|tenant| !names.contains(tenant.name.as_str()))
        {
            Some(gone) => Err(ApiError::config(format!(
                "a reload removes tenant {}",
                gone.name
            ))),
            None => Ok(()),
        }
    }
}

/// The networks a setting names.
fn networks(setting: &str, texts: &[String]) -> Result<Vec<IpNet>> {
    let read = texts.iter().map(|text| {
        text.parse::<IpNet>().map_err(|_| {
            ApiError::config(format!(
                "{setting}: {text:?} is no network (address/prefix)"
            ))
        })
    });
    read.collect()
}

/// The settings a reload applies.
const RELOADED: [&str; 11] = [
    "tenants",
    "nodes",
    "ticket",
    "placement.replicas",
    "store.token_file",
    "data_plane.token_file",
    "warm_controller.token_file",
    "migration.token_file",
    "metrics_scraper.token_file",
    "operator.token_file",
    "toolkits.seal_key_file",
];

/// The first setting under `at` that differs between two configurations and that no reload applies.
fn first_change(running: &Value, next: &Value, at: &str) -> Option<String> {
    if RELOADED.contains(&at) || running == next {
        return None;
    }
    let (Value::Object(running), Value::Object(next)) = (running, next) else {
        return Some(at.to_owned());
    };
    // A map holds the keys its file states: a class, for one, is there in one of the two alone.
    let keys: BTreeSet<&String> = running.keys().chain(next.keys()).collect();
    keys.into_iter().find_map(|key| {
        let of = |map: &serde_json::Map<String, Value>| map.get(key).cloned().unwrap_or_default();
        let path = match at {
            "" => key.clone(),
            at => format!("{at}.{key}"),
        };
        first_change(&of(running), &of(next), &path)
    })
}

/// A class's rank: `best_effort` below `latency_sensitive`.
pub fn class_rank(class: SandboxClass) -> u8 {
    match class {
        SandboxClass::BestEffort => 0,
        SandboxClass::LatencySensitive => 1,
    }
}

fn check_limits(what: &str, limits: &RateLimits) -> Result<()> {
    for (group, budget) in [
        ("list", limits.list),
        ("read", limits.read),
        ("create", limits.create),
        ("delete", limits.delete),
        ("ticket", limits.ticket),
        ("mutate", limits.mutate),
    ] {
        let Some(budget) = budget else { continue };
        if budget.rate == 0
            || budget.burst == Some(0)
            || !(1..=RATE_PERIOD_MAX_SECS).contains(&budget.period_secs)
        {
            return Err(ApiError::config(format!(
                "{what}: rate_limits.{group} needs a rate and burst above 0 and a period of 1 to 3600 s"
            )));
        }
    }
    let MaxInFlight { create, other } = limits.max_in_flight;
    if create == 0 || other == 0 {
        return Err(ApiError::config(format!(
            "{what}: rate_limits.max_in_flight needs create and other above 0"
        )));
    }
    if let Some(pause) = limits.pause_per_sandbox
        && (pause.limit == 0 || !(1..=RATE_PERIOD_MAX_SECS).contains(&pause.period_secs))
    {
        return Err(ApiError::config(format!(
            "{what}: rate_limits.pause_per_sandbox needs a limit above 0 and a period of 1 to 3600 s"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
