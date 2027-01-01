//! A full node file of a managed Firecracker node, with every section stated, parses and
//! validates; a full standalone file does too; and each changes the defaults it names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_node_config::{
    Addressing, Backend, Choice, Compression, Credentials, GuestProfile, HOST_ARCHITECTURE, Listen,
    NodeConfiguration, Origin, Playback, Realization, SnapshotMode, Switch, TokenSource, Transport,
    VolumeRole,
};

const MANAGED: &str = r#"
[node]
node_id = "node-a-01"
managed = true
system_dir = "/var/lib/agentrun"
data_dirs = ["/var/lib/agentrun", "/data1/agentrun"]
run_dir = "/run/agentrun"
control_plane_url = "https://cp.cell-a.example.net"
node_token_file = "/etc/agentrun/node.token"
fact_listen = "10.0.0.5:2675"
fact_advertise = "node-a-01.cell-a.example.net:2675"
fact_transport = "tls"
placement_domain = "eu-west"
max_sandboxes = 2048
max_concurrent_restores = 512
stop_drain_secs = 20
heartbeat_interval_secs = 5
consumer_replicas = 4
landlock = "auto"
control_request_timeout_secs = 10
runtime_threads = 8
placement_workers = 0

[node.lanes]
starts = 0
reads = 16
mutations = 64
background = 8
versions = 64

[node.placement]
worker_queue_capacity = 256
event_capacity = 1024
tickets = 256
tickets_per_scheduler = 128
tickets_per_tenant = 64
live_offers = 256
scheduling_classes = 256

[admission]
max_network_slots = 2048

[api]
listen = "0.0.0.0:2670"
advertise = "node-a-01.cell-a.example.net:2670"
transport = "tls"

[tls]
cert_file = "/etc/agentrun/tls/node.crt"
key_file = "/etc/agentrun/tls/node.key"
ca_file = "/etc/agentrun/tls/ca.crt"

[auth]
admin_token_file = "/etc/agentrun/admin.token"
control_token_file = "/etc/agentrun/control.token"
ticket_ttl_secs = 600
ticket_clock_skew_secs = 30
ticket_keys = [
  { kid = "cell-a-1", public_key_file = "/etc/agentrun/tickets/cell-a-1.pub" },
  { kid = "cell-a-2", public_key_file = "/etc/agentrun/tickets/cell-a-2.pub" },
]

[machine]
default_vcpus = 2
default_mem_mib = 2048
min_vcpus = 1
max_vcpus = 32
min_mem_mib = 256
max_mem_mib = 65536
balloon_free_page_reporting = true

[diagnostics]
retention_hours = 48
max_mib = 2048
keep_samples = 120
keep_events = 16
drain_period_secs = 30
drain_threads = 4
period_secs = 5
top_n = 10
watermark_percent = 75

[capacity.cpu]
overcommit = 20
reserved = 2

[capacity.memory]
overcommit = 8.0
reserved_mib = 4096
min_available_mib = 2048
start_reserve_mib = 256
elevated_used_ratio = 0.85
elevated_stall_percent = 10
high_used_ratio = 0.95
vmm_page_cache_mib = 128

[capacity.disk]
overcommit = 2.0
evict_above = 0.85
evict_to = 0.75
high_above = 0.90
refuse_above = 0.95
node_reserve_mib = 16384
usage_refresh_secs = 5

[[capacity.disk.volumes]]
mount = "/"
role = "internal"

[[capacity.disk.volumes]]
mount = "/var/lib/agentrun"
role = "mixed"
reserve_mib = 51200

[[capacity.disk.volumes]]
mount = "/data1"
role = "sellable"

[capacity.overhead]
memory_base_mib = 48
memory_per_guest_gib_mib = 16
memory_per_vcpu_mib = 4
memory_remote_mib = 15
cpu_millicores = 0
pvm_shadow_limit_per_guest_gib_mib = 41
pvm_shadow_charge_per_guest_gib_mib = 21

[capacity.components.control]
memory_mib = 256
cpu_millicores = 1000

[capacity.components.remote]
memory_mib = 6144
cpu_millicores = 2000

[capacity.components.network]
memory_mib = 256
cpu_millicores = 1000

[lifecycle]
terminal_retention_secs = 86400
max_create_budget_secs = 3600
create_operation_lifetime_secs = 3600
publication_deadline_secs = 1800
kept_copy_max_age_secs = 300
agent_probe_period_secs = 60
sweep_interval_secs = 10
orphan_age_guard_secs = 600
expire_ttl = "24h"
idle_pause_ttl = "30m"

[classes.latency_sensitive]
reclaim_min_age_ms = 30000

[classes.best_effort]
reclaim_min_age_ms = 5000

[warm]
max_fraction = 0.2
probe_period_secs = 30

[hydration]
dirs = ["/var/lib/agentrun/hydrated", "/data1/agentrun/hydrated"]
max_bytes = 0

[publication]
concurrent_jobs = 4
retry_after_secs = 15

[snapshot]
mode = "soft-dirty"
disk_object_compression = "lz4"
memory_object_compression = "none"
encode_threads = 8

[reclaim]
steps = ["sync"]
step_budget_ms = 500
trim_budget_ms = 1000

[local_cow]
allocate_ahead_kib = 32
settle_wait_ms = 150
fold_fanin = 4
hold_most = 16

[vmm]
backend = "firecracker"
virtiofsd = "/opt/agentrun/bin/virtiofsd"
capture_writes = "direct"
cgroup_io = "auto"
cgroup_pids = "auto"

[vmm.firecracker]
binary = "/opt/agentrun/bin/firecracker-1a2b3c"
kernel = "/opt/agentrun/kernels/vmlinux-6.1-4d5e6f"
cpu_template_helper = "/opt/agentrun/bin/cpu-template-helper-1a2b3c"
disk_queues = 4
guest_disk_read_ahead_kib = 1024
burst_restores_at = 10
written_pages = "auto"
memory_device = "auto"
discard_writable_drives = "on"

[vmm.firecracker.kernel_features]
cpu_mitigations = true
pv_spinlocks = false

[vmm.firecracker.runtime.platform]
os = "linux"
architecture = "x86_64"

[vmm.firecracker.runtime.boot]
kind = "linux"

[cpu]
templates = ["/etc/agentrun/cpu/baseline.json", "/etc/agentrun/cpu/hide-rdseed.json"]

[remote]
startup_floor = 0
memory_fill_floor = 0
disk_fill_floor = 0
publish_floor = 0
startup_floor_follows = true
floor_window_ms = 5000
floor_hold_ms = 2000
floor_raise_percent = 125
floor_queue_percent = 300
floor_cut_percent = 50
demand_ceiling = 1024
background_budget = 128
window_budget_mib = 512
chain_index_mib = 1024
decoded_cache_mib = 128
device_ring_threads = 64
device_io_threads = 64
device_read_threads = 64
metrics_listen = "127.0.0.1:2677"
memory_read_ahead_kib = 128
image_read_ahead_kib = 4096

[remote_block]
sparse_cache_dir = "/var/lib/agentrun/sparse-chunks"
sparse_cache_max_bytes = 0
playback_budget_mib = 0
playback = "on"
realizations = ["served", "assembled"]
serve_overlay_startup_builds = false
serve_held_images = false
lower_dax = "auto"
max_pending_cuts = 4
max_pending_cut_bytes = 8589934592
maintenance_interval_secs = 15

[remote_block.lower_device]
max_devices = 256

[remote_block.device]
queues = 4
queue_depth = 64
max_io_bytes = 262144
worker_stall_secs = 120
worker_recovery = "on"

[remote_block.range_provider]
enabled = true
bind_addr = "10.0.0.5:2690"
concurrency_limit = 8
max_read_bytes = 4194304

[remote_block.range_provider.limits]
max_requests = 32
background_percent = 50

[remote_memory]
device_queues = 4
playback = "recorded_or_newest"
playback_budget_mib = 0
prefetch_pages = 0
pager_recovery = true
userfaultfd = "off"

[remote_read]
background_peer_first = false
body_stall_percent = 50
guest_read_deadline_secs = 30

[remote_read.hedge]
enabled = true
quantile = 0.95

[remote_read.stream]
max_window_bytes = 4194304
readahead = true
readahead_percent = 0

[pool]
refill_concurrency = 16

[pool.ublk]
high_watermark = 4096
cachestat = "off"

[pool.ublk.disk]
low_watermark = 128
started_high_watermark = 1024
started_idle_secs = 600

[pool.ublk.memory]
low_watermark = 128

[pool.slot]
low_watermark = 1024
high_watermark = 2048
refill_workers = 8
inline_builds = 8

[pool.process]
low_watermark = 1024
high_watermark = 2048
ready_leaves = 1024
resizable_percent = 10

[network]
deny_always_file = "/etc/agentrun/deny-always.json"
internal_allow_file = "/etc/agentrun/internal-allow.json"
serving_threads = 16
metrics_listen = "127.0.0.1:2676"

[network.native]
enabled = true
guest_profile = "dual-stack"
ipv4_cidr = "10.240.0.0/16"
ipv6_cidr = "fd42:7362:6e61::/48"
guest_ipv4_cidr = "169.254.0.20/30"
guest_ipv6_cidr = "fd42:7362:6e62:ffff::/126"
dns_resolver = "1.1.1.1:53"
net_uid = 990
control_uid = 0
marks = "0x10000-0x1ffff"
claim_directory = "/run/agentrun-host"
mtu = 1500
policy_directory = "/etc/agentrun/egress-policies"

[network.native.workers]
max_executions = 50
max_processes = 256
max_flows = 12800
max_flows_per_sandbox = 1024
memory_max_mib = 2560

[network.ingress]
listen = "0.0.0.0:8443"
advertise = "node-a-01.cell-a.example.net:8443"
transport = "tls"
max_node_connections = 65536
max_sandbox_connections = 959
handshake_timeout_ms = 5000
response_header_timeout_ms = 30000
stream_idle_timeout_secs = 610
port_stream_idle_max_secs = 86400
agent_silence_secs = 45
forwarded_metadata_key_file = "/etc/agentrun/ingress-forwarding.key"
forwarded_metadata_max_age_secs = 30

[network.ingress.tls]
cert_file = "/etc/agentrun/tls/net.crt"
key_file = "/etc/agentrun/tls/net.key"
ca_file = "/etc/agentrun/tls/ca.crt"

[network.audit]
file = "/var/log/agentrun/egress-audit.jsonl"
rotate_mib = 64
queue_records = 8192
keep_mib = 4096
keep_days = 7

[network.probes]
ipv4_endpoint = "192.0.2.10:443"
ipv6_endpoint = "[2001:db8::10]:443"

[mounts]
credentials_dir = "/etc/agentrun/mount-credentials"
allow_shared_mount_server = true

[mounts.providers.s3-main]
kind = "s3"
max_mounts = 64
server = "/opt/agentrun/bin/mount-server"
endpoint = "https://s3.eu-west.example.net"
region = "eu-west"
cache_max_bytes = 1073741824

[artifact_storage]
root = "/srv/agentrun/artifacts"

[artifact_storage.origin]
kind = "s3"
id = "cell-a-primary"
endpoint = "https://s3.eu-west.example.net"
region = "eu-west"
bucket = "agentrun-cell-a"
prefix = "artifacts/"
addressing = "path"
credentials = { kind = "process", command = ["/opt/agentrun/bin/creds", "--cell", "a"] }
conditional_create = { header = "if-none-match", value = "*", on_multipart = true }
part_bytes = 16777216
max_concurrent_parts = 4
request_timeout_secs = 60

[template]
build_fill_stall_secs = 600

[template.startup_settle]
commands = [["ls", "-al", "/"]]
command_budget_ms = 5000
wait_ms = 3000

[template.startup_reclaim]
steps = ["sync"]
step_budget_ms = 5000
hinting_bound_ms = 10000

[migration]
deadline_secs = 600
stop_timeout_secs = 120
restore_lease_secs = 120
retry_attempts = 3
retry_window_secs = 600
rounds = 8
round_residual_mib = 32
round_residual_ms = 200
rounds_secs = 30
hold_margin_secs = 180

[replica]
rounds_at_once = 2
busy_cpu_permille = 10
start_deferral_secs = 30
"#;

/// The architecture the managed file names.
const NAMED_ARCHITECTURE: &str = "architecture = \"x86_64\"";

/// The managed file as this host reads it: a runtime boots only the host's architecture, so the
/// file names this host's.
fn managed() -> String {
    assert!(MANAGED.contains(NAMED_ARCHITECTURE));
    MANAGED.replacen(
        NAMED_ARCHITECTURE,
        &format!("architecture = \"{HOST_ARCHITECTURE}\""),
        1,
    )
}

#[test]
fn a_full_managed_firecracker_file_parses_and_validates() {
    let c = NodeConfiguration::parse(&managed()).unwrap();
    assert!(c.node.managed);
    assert_eq!(c.node.node_id, "node-a-01");
    assert_eq!(c.node.data_dirs().len(), 2);
    assert_eq!(c.node.landlock, Choice::Auto);
    assert_eq!(c.node.starts_lane(240), 240);
    assert_eq!(c.admission.max_network_slots, 2_048);
    assert_eq!(c.api.transport, Transport::Tls);
    assert!(c.api.listen.as_ref().is_some_and(Listen::is_wildcard));
    assert_eq!(c.auth.ticket_ttl_secs, 600);
    assert_eq!(c.auth.ticket_keys.len(), 2);
    assert_eq!(c.machine.max_mem_mib, 65_536);
    assert_eq!(c.capacity.cpu.overcommit, 20.0);
    assert_eq!(c.capacity.cpu.reserved, 2);
    assert_eq!(c.capacity.disk.volumes.len(), 3);
    assert_eq!(c.capacity.disk.volumes[1].role, VolumeRole::Mixed);
    assert_eq!(c.capacity.components.remote.memory_mib, 6_144);
    assert_eq!(c.capacity.components.memory_mib(), 256 + 6_144 + 256);
    assert_eq!(c.lifecycle.expire_ttl.secs(), 86_400);
    assert_eq!(c.lifecycle.idle_pause_ttl.secs(), 1_800);
    assert_eq!(c.warm.max_fraction, 0.2);
    assert_eq!(c.snapshot.mode, SnapshotMode::SoftDirty);
    assert_eq!(c.snapshot.memory_object_compression, Compression::None);
    assert_eq!(c.vmm.backend, Some(Backend::Firecracker));
    assert!(c.vmm.firecracker.kernel_features.cpu_mitigations);
    // The catalog's files, read through the helper of the node's Firecracker release.
    assert!(c.cpu.has_catalog());
    assert_eq!(c.cpu.templates.len(), 2);
    assert!(c.vmm.firecracker.cpu_template_helper.is_some());
    assert_eq!(c.control().cpu.templates, c.cpu.templates);
    assert_eq!(
        c.vmm.firecracker.runtime.platform.architecture.as_deref(),
        Some(HOST_ARCHITECTURE)
    );
    assert_eq!(c.remote_block.playback, Switch::On);
    assert_eq!(
        c.remote_block.realizations,
        [Realization::Served, Realization::Assembled]
    );
    assert_eq!(
        c.remote_block.range_provider.bind_addr.to_string(),
        "10.0.0.5:2690"
    );
    assert_eq!(c.remote_memory.playback, Playback::RecordedOrNewest);
    assert_eq!(c.remote_memory.userfaultfd, Choice::Off);
    assert_eq!(c.network.native.guest_profile, GuestProfile::DualStack);
    assert_eq!(c.network.native.transit_capacity(), Some(32_768));
    assert!(c.network.ingress.tls.is_some());
    assert_eq!(c.mounts.providers["s3-main"].max_mounts, 64);
    let Some(Origin::S3(origin)) = &c.artifact_storage.origin else {
        panic!("an s3 origin");
    };
    assert_eq!(origin.addressing, Addressing::Path);
    assert!(matches!(origin.credentials, Credentials::Process { .. }));
    assert_eq!(c.artifact_root(), PathBuf::from("/srv/agentrun/artifacts"));
    let migration = c.migration.enabled().unwrap();
    assert_eq!(migration.hold_margin_secs, 180);
    assert_eq!(c.replica.rounds_at_once, Some(2));
    assert!(c.tenants().is_empty());
    // The network process's view holds the public keys, never a token or a seed.
    let net = c.net();
    assert_eq!(net.ticket_keys.len(), 2);
    assert_eq!(net.network.native.mtu, 1_500);
}

#[test]
fn the_full_file_refuses_each_breaking_edit() {
    for (from, to) in [
        ("managed = true", "managed = false"),
        (
            "max_concurrent_restores = 512",
            "max_concurrent_restores = 0",
        ),
        (
            "heartbeat_interval_secs = 5",
            "heartbeat_interval_secs = 301",
        ),
        ("consumer_replicas = 4", "consumer_replicas = 65"),
        ("overcommit = 8.0", "overcommit = 16.5"),
        ("evict_to = 0.75", "evict_to = 0.85"),
        ("max_fraction = 0.2", "max_fraction = 1.5"),
        ("encode_threads = 8", "encode_threads = 65"),
        (
            "steps = [\"sync\"]\nstep_budget_ms = 500",
            "steps = [\"fstrim\"]\nstep_budget_ms = 500",
        ),
        ("trim_budget_ms = 1000", "trim_budget_ms = 2001"),
        (
            "disk_queues = 4\nguest_disk_read_ahead_kib = 1024\nburst_restores_at = 10\nwritten_pages",
            "disk_queues = 32\nguest_disk_read_ahead_kib = 1024\nburst_restores_at = 10\nwritten_pages",
        ),
        (
            "memory_read_ahead_kib = 128",
            "memory_read_ahead_kib = 16385",
        ),
        ("rounds = 8", "rounds = 33"),
        ("hold_margin_secs = 180", "hold_margin_secs = 100"),
        ("resizable_percent = 10", "resizable_percent = 101"),
        (
            "guest_read_deadline_secs = 30",
            "guest_read_deadline_secs = 0",
        ),
        ("worker_stall_secs = 120", "worker_stall_secs = 59"),
        ("usage_refresh_secs = 5", "usage_refresh_secs = 3601"),
        ("sweep_interval_secs = 10", "sweep_interval_secs = 0"),
        (
            "max_create_budget_secs = 3600",
            "max_create_budget_secs = 86401",
        ),
        ("ticket_ttl_secs = 600", "ticket_ttl_secs = 86401"),
        (
            "cpu_template_helper = \"/opt/agentrun/bin/cpu-template-helper-1a2b3c\"\n",
            "",
        ),
        ("mode = \"soft-dirty\"", "mode = \"full\""),
        (
            "enabled = true\nguest_profile",
            "enabled = false\nguest_profile",
        ),
        ("max_network_slots = 2048", "max_network_slots = 31000"),
        (
            "data_dirs = [\"/var/lib/agentrun\", \"/data1/agentrun\"]",
            "data_dirs = [\"/var/lib/agentrun\", \"/var/lib/agentrun/more\"]",
        ),
        (
            "root = \"/srv/agentrun/artifacts\"",
            "root = \"/var/lib/agentrun/artifacts\"",
        ),
        ("max_mem_mib = 65536", "max_mem_mib = 262145"),
        ("stop_drain_secs = 20", "stop_drain_secs = 301"),
        (
            "control_request_timeout_secs = 10",
            "control_request_timeout_secs = 61",
        ),
    ] {
        // The file stands as it is: an edit is refused for what it changes.
        let managed = managed();
        NodeConfiguration::parse(&managed).unwrap();
        assert!(managed.contains(from), "the example holds {from:?}");
        let text = managed.replacen(from, to, 1);
        let error = NodeConfiguration::parse(&text);
        assert!(error.is_err(), "{to:?} is accepted");
    }
    // A runtime of an architecture the host is not.
    let other = if HOST_ARCHITECTURE == "x86_64" {
        "aarch64"
    } else {
        "x86_64"
    };
    let text = MANAGED.replacen(
        NAMED_ARCHITECTURE,
        &format!("architecture = \"{other}\""),
        1,
    );
    assert!(
        NodeConfiguration::parse(&text).is_err(),
        "{other} is accepted"
    );
}

const STANDALONE: &str = r#"
[node]
node_id = "dev-box"
system_dir = "/var/lib/agentrun"
run_dir = "/run/agentrun"

[api]
listen = "unix:/run/agentrun/control.sock"

[auth]
admin_token_file = "/etc/agentrun/admin.token"
control_token_file = "/etc/agentrun/control.token"
ticket_seed_file = "/etc/agentrun/ticket.seed"
ticket_kid = "local-1"
ticket_keys = [{ kid = "local-1", public_key_file = "/etc/agentrun/ticket-local-1.pub" }]

[[auth.tenants]]
name = "acme0001"
token_file = "/etc/agentrun/tenants/acme0001.token"

[[auth.tenants]]
name = "beta0002"
token_env = "AGENTRUN_BETA_TOKEN"

[vmm]
backend = "cloud-hv"
tools_drive = "/opt/agentrun/tools/tools-2.6.0.erofs"

[vmm.cloud_hv]
binary = "/opt/agentrun/bin/cloud-hypervisor-7a8b9c"
kernel = "/opt/agentrun/kernels/vmlinux-6.6"
api_ready_timeout_ms = 9000

[snapshot]
mode = "anon"

[artifact_storage.origin]
kind = "filesystem"
id = "local"
root = "/srv/agentrun-origin"

[template.artifacts.python]
backend = "cloud-hv"

[template.artifacts.python.start]
command = ["python3", "-m", "http.server"]
"#;

#[test]
fn a_standalone_cloud_hypervisor_file_parses_and_lists_its_tenants() {
    let c = NodeConfiguration::parse(STANDALONE).unwrap();
    assert!(!c.node.managed);
    assert_eq!(
        c.api.listen,
        Some(Listen::Unix("/run/agentrun/control.sock".into()))
    );
    assert_eq!(c.vmm.cloud_hv.api_ready_timeout_ms, 9_000);
    let tenants = c.tenants();
    assert_eq!(tenants.len(), 2);
    assert_eq!(tenants[0].id.as_str(), "acme0001");
    assert_eq!(
        tenants[1].token,
        TokenSource::Env("AGENTRUN_BETA_TOKEN".into())
    );
    assert!(matches!(
        c.artifact_storage.origin,
        Some(Origin::Filesystem { .. })
    ));
    assert!(c.template.artifacts["python"].start.is_some());
    // Defaults hold where the file names nothing.
    assert_eq!(c.capacity.memory.overcommit, 8.0);
    assert_eq!(c.node.max_sandboxes, 4_096);
}
