//! The cold-cell bench's flags and how they interlock.
//!
//! The reference cell: one producer node and one consumer node behind a 1 ms round trip to the
//! consumer's object store; 1 to 128 checkpoints of a guest that wrote 128 MiB; the heads pushed
//! to the consumer first; then the burst of restores sent at once, straight to the consumer's
//! `:restore` route, over connections opened before it. One burst a fresh cell.

use std::path::PathBuf;

use clap::Parser;
use serde::Serialize;

/// The levels a push distributes a template's checkpoints at; `none` pushes nothing.
pub const PREDISTRIBUTIONS: [&str; 5] = ["head", "hot", "disk", "full", "none"];

/// How the producer's guests start.
pub const PRODUCER_STARTS: [&str; 2] = ["boot", "startup"];

/// The VMMs a run names.
pub const BACKENDS: [&str; 2] = ["firecracker", "cloud-hypervisor"];

/// How a restored guest's root may be realised on the consumer: `any` lets the node choose from
/// both.
pub const ROOTFS: [&str; 3] = ["served", "assembled", "any"];

/// The levels the placed creates' template is held at on the consumer: `flat` is `full` with its
/// disk laid out and its memory decoded.
pub const PLACED_BASES: [&str; 4] = ["flat", "full", "hot", "head"];

/// How a guest's memory resizes.
pub const RESIZE_MODES: [&str; 2] = ["grow", "grow-and-shrink"];

/// The cold-cell bench: restores of checkpoints a producer made, burst at a consumer.
#[derive(Clone, Debug, Parser, Serialize)]
#[command(name = "agentrun-bench-origin-restore", version)]
pub struct OriginArgs {
    // the two nodes and their tokens
    /// The producer node's endpoint, `http://host:port`.
    #[arg(long)]
    pub producer: String,
    /// The producer's incarnation (its instance UUID), as its node record names it.
    #[arg(long)]
    pub producer_instance: Option<String>,
    /// How the producer's guests start: `boot` or `startup` (a restore of the template's startup
    /// snapshot).
    #[arg(long, default_value = "boot")]
    pub producer_start: String,
    /// The tenant bearer on the producer.
    #[arg(long)]
    pub producer_token_file: Option<PathBuf>,
    /// The control bearer on the producer.
    #[arg(long)]
    pub producer_control_token_file: Option<PathBuf>,
    /// The consumer node's endpoint, `http://host:port`.
    #[arg(long)]
    pub consumer: String,
    /// The consumer's incarnation (its instance UUID): a restore names it.
    #[arg(long)]
    pub consumer_instance: Option<String>,
    /// The control bearer on the consumer.
    #[arg(long)]
    pub consumer_control_token_file: Option<PathBuf>,
    /// The consumer's remote process's metrics, as `remote.metrics_listen` names it.
    #[arg(long, default_value = "http://127.0.0.1:2677")]
    pub consumer_remote_metrics: String,
    /// The tenant bearer on the consumer: the read-back's execs and the local guests.
    #[arg(long)]
    pub consumer_token_file: Option<PathBuf>,
    /// The consumer's placement service, `host:port`, served in clear on loopback: the placed
    /// creates and their channel go there.
    #[arg(long)]
    pub consumer_placement: Option<String>,
    /// The consumer's node id, as the cell knows it.
    #[arg(long)]
    pub consumer_node_id: Option<String>,
    /// The placement domain the placed creates name.
    #[arg(long)]
    pub placement_domain: Option<String>,

    // the guest and its fills
    /// The template the producer's guests start from.
    #[arg(long, default_value = "acceptance")]
    pub template: String,
    /// The VMM: `firecracker` or `cloud-hypervisor`.
    #[arg(long, default_value = "firecracker")]
    pub vmm_backend: String,
    #[arg(long, default_value_t = 2)]
    pub vcpus: u32,
    /// The vCPUs a resize may grow to.
    #[arg(long)]
    pub vcpus_max: Option<u32>,
    #[arg(long, default_value_t = 2048)]
    pub mem_mib: u64,
    /// The memory a resize may grow to.
    #[arg(long)]
    pub mem_max_mib: Option<u64>,
    /// `grow` or `grow-and-shrink`.
    #[arg(long)]
    pub mem_resize_mode: Option<String>,
    /// The memory each producer guest writes before its checkpoint, in MiB (into `/dev/shm`):
    /// half the guest, at most 1024, where not given.
    #[arg(long)]
    pub fill_memory_mib: Option<u64>,
    /// The disk each producer guest writes before its checkpoint, in MiB.
    #[arg(long, default_value_t = 0)]
    pub fill_disk_mib: u64,
    /// The consumer maps a restored guest's memory from a remote device.
    #[arg(long)]
    pub remote_memory: bool,
    /// How a restored guest's root may be realised: `served`, `assembled` or `any` (both, the
    /// node's choice).
    #[arg(long, default_value = "any")]
    pub rootfs: String,
    /// How long a fill, a pause and a publication may take.
    #[arg(long, default_value_t = 300)]
    pub fill_wait_secs: u64,

    // the burst
    /// The burst's width: the restores sent at once.
    #[arg(long, default_value_t = 1000)]
    pub concurrency: u32,
    /// The checkpoints the burst restores, in turn: restore i restores checkpoint i mod N. The
    /// burst's width where not given, so every restore has a checkpoint of its own.
    #[arg(long)]
    pub checkpoints: Option<u32>,
    /// The checkpoints made at once.
    #[arg(long, default_value_t = 8)]
    pub make_concurrency: u32,
    /// Bursts run and not reported. Each burst, warm-up or not, restores checkpoints made for it,
    /// which the consumer never held.
    #[arg(long, default_value_t = 1)]
    pub warmup: u32,
    /// Bursts reported.
    #[arg(long, default_value_t = 30)]
    pub samples: u32,
    /// The cell's name in the report.
    #[arg(long)]
    pub cell: Option<String>,
    /// Where the JSON report goes; standard output otherwise.
    #[arg(long)]
    pub output: Option<PathBuf>,
    /// The level the checkpoints are pushed to the consumer at: `head`, `hot`, `disk`, `full` or
    /// `none`.
    #[arg(long, default_value = "head")]
    pub predistribute: String,
    /// The origin's id the pushed templates name.
    #[arg(long)]
    pub origin_id: Option<String>,
    /// How long the consumer may take to hold what was pushed.
    #[arg(long, default_value_t = 600)]
    pub predistribute_wait_secs: u64,
    /// The push's fence: advance it between cells on the same nodes.
    #[arg(long, default_value_t = 1)]
    pub push_fence: u64,
    /// The pushed templates ask a disk laid out from every layer.
    #[arg(long)]
    pub flat_disk: bool,
    /// The pushed templates ask memory decoded from every generation.
    #[arg(long)]
    pub flat_memory: bool,
    /// Seconds waited after the push settled, for late settles, before the burst.
    #[arg(long, default_value_t = 0)]
    pub late_settle_secs: u64,
    /// The burst ends at its restores' answers: no read-back.
    #[arg(long)]
    pub skip_burst_read_back: bool,
    /// Each restore opens its connection inside the burst.
    #[arg(long)]
    pub connect_in_burst: bool,
    /// A command run (by `sh -c`) right before the burst.
    #[arg(long)]
    pub before_burst: Option<String>,
    /// The read-back reads the disk fill again too.
    #[arg(long)]
    pub disk_reread: bool,
    /// Seconds the consumer's metrics are sampled after the read-back.
    #[arg(long, default_value_t = 0)]
    pub probe_tail_secs: u64,

    // placed creates, over the consumer's placement channel
    /// Creates sent at once after the bursts, as a scheduler replica sends them: each a direct
    /// create over the consumer's placement channel, timed to its settle frame.
    #[arg(long, default_value_t = 0)]
    pub placed_creates: u32,
    /// The level the consumer holds the placed creates' checkpoints at: `flat`, `full`, `hot` or
    /// `head`.
    #[arg(long, default_value = "flat")]
    pub placed_base: String,
    /// The template the placed creates name; the burst's template where not given.
    #[arg(long)]
    pub placed_template: Option<String>,
    /// A template registered with the cell whose startups the placed creates restore.
    #[arg(long)]
    pub registered_template: Option<String>,
    /// The tenant the registered template belongs to.
    #[arg(long)]
    pub registered_tenant: Option<String>,
    /// The producer builds the startup snapshots of --registered-template through this template.
    #[arg(long)]
    pub producer_probe_template: Option<String>,
    /// The producer holds its checkpoints whole.
    #[arg(long)]
    pub producer_holds_whole: bool,
    /// The producer builds its startups without the fill.
    #[arg(long)]
    pub producer_builds_unfilled: bool,
    /// The placed creates' application start, as JSON.
    #[arg(long)]
    pub template_start: Option<String>,

    // the application arm
    /// Each placed guest's application must answer its gateway.
    #[arg(long)]
    pub aio_usable: bool,
    /// The consumer's ticket seed, for the ingress.
    #[arg(long)]
    pub consumer_ticket_seed_file: Option<PathBuf>,
    /// The consumer's ingress endpoint.
    #[arg(long)]
    pub consumer_ingress: Option<String>,
    /// The ticket key id the ingress lists.
    #[arg(long)]
    pub consumer_ticket_kid: Option<String>,
    /// The business id the application answers.
    #[arg(long)]
    pub business_id: Option<String>,
    #[arg(long, default_value_t = 8080)]
    pub gateway_port: u16,
    #[arg(long, default_value_t = 9900)]
    pub business_port: u16,
    #[arg(long, default_value_t = 120)]
    pub usable_timeout_secs: u64,

    // cycles, resize, warm and host memory
    /// A third node that restores, checkpoints and publishes in cycles.
    #[arg(long)]
    pub cycler: Option<String>,
    #[arg(long)]
    pub cycler_instance: Option<String>,
    #[arg(long)]
    pub cycler_control_token_file: Option<PathBuf>,
    #[arg(long)]
    pub cycler_token_file: Option<PathBuf>,
    /// The cycler writes memory between its cycles.
    #[arg(long)]
    pub cycler_memory: bool,
    /// The cycles of restore, checkpoint and publication.
    #[arg(long, default_value_t = 1)]
    pub cycles: u32,
    /// Each restored guest resizes once it answers.
    #[arg(long)]
    pub resize_after_restore: bool,
    /// One archive restored after its fill, instead of a burst.
    #[arg(long)]
    pub warm_restore: bool,
    /// The burst takes from the warm stock: before each burst the consumer builds stock of the
    /// burst's pushed checkpoints, each stocked guest under a key that names its checkpoint, and
    /// take i takes stock of checkpoint i mod N, as restore i of a cold burst restores it.
    #[arg(long)]
    pub warm_burst: bool,
    /// The stocked guests built before each warm burst: at least its width, which is the stock
    /// where not given.
    #[arg(long)]
    pub warm_stock: Option<u32>,
    /// The warm stock across an outage of the remote process: a warm burst whose stock is held
    /// while the consumer's remote process is killed and started again, before its takes; each
    /// taken guest's fill must hold its checkpoint's digest.
    #[arg(long)]
    pub warm_outage: bool,
    /// The host's memory is read around the burst.
    #[arg(long)]
    pub host_memory: bool,
    /// A command that prints the remote process's CPU seconds.
    #[arg(long)]
    pub remote_cpu_command: Option<String>,
    /// A command that prints the process ID of the consumer's remote process: its peak memory, its
    /// threads and its context switches are read around each burst from `/proc`.
    #[arg(long)]
    pub remote_pid_command: Option<String>,

    // outages and restarts
    /// A command that kills the consumer's remote process.
    #[arg(long)]
    pub remote_kill: Option<String>,
    /// A command that starts it again.
    #[arg(long)]
    pub remote_start: Option<String>,
    /// A command that kills the consumer's control process.
    #[arg(long)]
    pub control_kill: Option<String>,
    /// A command that starts it again.
    #[arg(long)]
    pub control_start: Option<String>,
    /// Fresh guests are restored across each restart and probed.
    #[arg(long)]
    pub restart_fresh: bool,
    /// The restarts of the remote process after the burst.
    #[arg(long, default_value_t = 0)]
    pub restarts: u32,
    #[arg(long)]
    pub verify_disk_outage: bool,
    #[arg(long)]
    pub outage_data_dir: Option<PathBuf>,
    #[arg(long)]
    pub outage_cgroup: Option<String>,
    #[arg(long)]
    pub verify_flat_outage: bool,
    #[arg(long)]
    pub verify_missing_outage: bool,
    /// After the last burst the consumer's control process is killed with every restored guest
    /// running: its VMMs must live on and its remote process serve on while it is down, and every
    /// guest must read its fill back unchanged once it is back.
    #[arg(long)]
    pub verify_control_outage: bool,
    /// Local guests created while the consumer's remote process is down.
    #[arg(long, default_value_t = 0)]
    pub outage_creates: u32,
    /// A template the consumer holds locally.
    #[arg(long)]
    pub local_template: Option<String>,
    /// An archive of this many MiB published on the consumer beside the burst.
    #[arg(long, default_value_t = 0)]
    pub publish_beside_mib: u64,

    // cold captures and the empty base
    #[arg(long, default_value_t = 0)]
    pub cold_captures: u32,
    #[arg(long)]
    pub capture_mode: Option<String>,
    #[arg(long)]
    pub capture_data_dir: Option<PathBuf>,
    #[arg(long)]
    pub capture_delta_root: Option<PathBuf>,
    #[arg(long)]
    pub capture_cgroup: Option<String>,
    #[arg(long)]
    pub verify_empty_base: bool,
    #[arg(long)]
    pub capture_consumer_data: Option<PathBuf>,
    #[arg(long)]
    pub capture_consumer_deltas: Option<PathBuf>,
    #[arg(long)]
    pub capture_consumer_cgroup: Option<String>,

    // the origin and peers
    /// The origin's fetch configuration the cell runs under, recorded in the report.
    #[arg(long)]
    pub fetch_config: Option<PathBuf>,
    /// The source profile the cell's origin runs under, recorded in the report.
    #[arg(long, default_value = "unspecified")]
    pub source_profile: String,
    /// A peer that holds the checkpoints: the restores name it as a holder.
    #[arg(long)]
    pub peer_endpoint: Option<String>,
    /// After a flat burst, one restored guest is checkpointed and published again, and a guest
    /// restored from that checkpoint must hold the producer's fill, byte for byte (by SHA-256).
    #[arg(long)]
    pub verify_recapture: bool,
}

/// What a step of the reference bench does that this build cannot.
fn unported(flag: &str, why: &str) -> String {
    format!("not yet ported: {flag}: {why}")
}

impl OriginArgs {
    /// The memory each producer guest writes: as given, else half the guest, at most 1024 MiB.
    pub fn memory_fill_mib(&self) -> u64 {
        self.fill_memory_mib
            .unwrap_or_else(|| (self.mem_mib / 2).min(1024))
    }

    /// The checkpoints each burst restores: as given, else one for each restore.
    pub fn checkpoint_count(&self) -> u32 {
        self.checkpoints.unwrap_or(self.concurrency)
    }

    /// The backend as the node's wire names it.
    pub fn wire_backend(&self) -> &'static str {
        match self.vmm_backend.as_str() {
            "cloud-hypervisor" => "cloud-hv",
            _ => "firecracker",
        }
    }

    /// The realizations a restore lets the node choose from.
    pub fn realizations(&self) -> Vec<&'static str> {
        match self.rootfs.as_str() {
            "served" => vec!["served"],
            "assembled" => vec!["assembled"],
            _ => vec!["served", "assembled"],
        }
    }

    /// Whether the bursts take from the warm stock.
    pub fn warm(&self) -> bool {
        self.warm_burst || self.warm_outage
    }

    /// The stocked guests built before each warm burst: as given, else one for each take.
    pub fn warm_stock_count(&self) -> u32 {
        self.warm_stock.unwrap_or(self.concurrency)
    }

    /// Whether each restore of a burst is followed into its guest: a command run there, timed
    /// from the restore's send. Off where the burst ends at its restores' answers.
    pub fn burst_usable(&self) -> bool {
        !self.skip_burst_read_back && self.consumer_token_file.is_some()
    }

    /// Refuses flags that do not interlock, each with the reason.
    pub fn check(&self) -> Result<(), String> {
        for (flag, value, allowed) in [
            (
                "--producer-start",
                &self.producer_start,
                &PRODUCER_STARTS[..],
            ),
            ("--vmm-backend", &self.vmm_backend, &BACKENDS[..]),
            (
                "--predistribute",
                &self.predistribute,
                &PREDISTRIBUTIONS[..],
            ),
            ("--rootfs", &self.rootfs, &ROOTFS[..]),
            ("--placed-base", &self.placed_base, &PLACED_BASES[..]),
        ] {
            if !allowed.contains(&value.as_str()) {
                return Err(format!("{flag} is one of {}", allowed.join(", ")));
            }
        }
        if let Some(mode) = &self.mem_resize_mode
            && !RESIZE_MODES.contains(&mode.as_str())
        {
            return Err(format!(
                "--mem-resize-mode is one of {}",
                RESIZE_MODES.join(", ")
            ));
        }
        for (flag, endpoint) in [
            ("--producer", &self.producer),
            ("--consumer", &self.consumer),
        ] {
            if !endpoint.starts_with("http://") {
                return Err(format!(
                    "{flag} is an http:// endpoint: the burst's connections are opened bare"
                ));
            }
        }
        if self.concurrency == 0 {
            return Err("--concurrency must be greater than zero".to_owned());
        }
        if self.samples == 0 {
            return Err("--samples must be greater than zero".to_owned());
        }
        if self.make_concurrency == 0 {
            return Err("--make-concurrency must be greater than zero".to_owned());
        }
        if self.checkpoint_count() == 0 || self.checkpoint_count() > self.concurrency {
            return Err("--checkpoints must be between one and the burst's width".to_owned());
        }
        for (flag, missing) in [
            ("--producer-token-file", self.producer_token_file.is_none()),
            (
                "--producer-control-token-file",
                self.producer_control_token_file.is_none(),
            ),
            (
                "--consumer-control-token-file",
                self.consumer_control_token_file.is_none(),
            ),
            ("--consumer-instance", self.consumer_instance.is_none()),
        ] {
            if missing {
                return Err(format!("{flag} is required"));
            }
        }
        if !self.skip_burst_read_back && self.consumer_token_file.is_none() {
            return Err(
                "the read-back execs in each restored guest, which needs --consumer-token-file"
                    .to_owned(),
            );
        }
        if self.memory_fill_mib() == 0 {
            return Err("--fill-memory-mib must write something for a restore to read".to_owned());
        }
        if self.memory_fill_mib().saturating_mul(2) > self.mem_mib {
            return Err(
                "--fill-memory-mib must leave the guest at least half its memory".to_owned(),
            );
        }
        if self.publish_beside_mib.saturating_mul(2) >= self.mem_mib && self.publish_beside_mib > 0
        {
            return Err(
                "--publish-beside-mib must leave the beside guest some memory of its own"
                    .to_owned(),
            );
        }
        if self.resize_after_restore
            && (self.mem_max_mib.is_none()
                || self.mem_resize_mode.as_deref() != Some("grow-and-shrink"))
        {
            return Err(
                "--resize-after-restore needs --mem-max-mib and --mem-resize-mode grow-and-shrink"
                    .to_owned(),
            );
        }
        if self.mem_max_mib.is_some_and(|max| max < self.mem_mib) {
            return Err("--mem-max-mib must be at least --mem-mib".to_owned());
        }
        if self.vcpus_max.is_some_and(|max| max < self.vcpus) {
            return Err("--vcpus-max must be at least --vcpus".to_owned());
        }
        if self.flat_disk && self.predistribute != "full" {
            return Err(
                "--flat-disk asks a disk laid out from every layer --predistribute full holds"
                    .to_owned(),
            );
        }
        if self.flat_memory && self.predistribute != "full" {
            return Err(
                "--flat-memory asks memory decoded from every generation --predistribute full holds"
                    .to_owned(),
            );
        }
        if self.verify_recapture && !((self.flat_disk || self.flat_memory) && self.concurrency > 1)
        {
            return Err(
                "--verify-recapture runs after a flat burst with --concurrency above one"
                    .to_owned(),
            );
        }
        if (self.verify_recapture || self.verify_control_outage)
            && (self.consumer_token_file.is_none() || self.skip_burst_read_back)
        {
            return Err("--verify-recapture and --verify-control-outage read each guest's fill back, which needs --consumer-token-file and a read-back".to_owned());
        }
        if (self.verify_recapture || self.verify_control_outage) && self.producer_builds_unfilled {
            return Err("--verify-recapture and --verify-control-outage compare each guest's fill with its producer's, which --producer-builds-unfilled does not write".to_owned());
        }
        if self.verify_control_outage
            && (self.control_kill.is_none() || self.control_start.is_none())
        {
            return Err("--verify-control-outage kills the consumer's control process, which needs --control-kill and --control-start".to_owned());
        }
        if self.cycles > 1 && self.cycler.is_none() {
            return Err("--cycles above one needs --cycler: a checkpoint a restored guest made is made on a node that restored it, which must not be the consumer under measurement".to_owned());
        }
        if self.cycler.is_some()
            && (self.cycler_instance.is_none()
                || self.cycler_control_token_file.is_none()
                || self.cycler_token_file.is_none())
        {
            return Err(
                "--cycler needs its incarnation and its control and tenant tokens".to_owned(),
            );
        }
        if self.warm_restore && (self.concurrency > 1 || self.warm()) {
            return Err(
                "--warm-restore restores one archive after its fill, which a burst does not have"
                    .to_owned(),
            );
        }
        if self.skip_burst_read_back && (self.warm_restore || self.remote_kill.is_some()) {
            return Err("--skip-burst-read-back ends a burst at its restores' answers, which needs a burst and no --remote-kill, whose probes take the read-back's place".to_owned());
        }
        if self.restart_fresh && self.remote_kill.is_none() {
            return Err(
                "--restart-fresh probes fresh guests across a restart, which needs --remote-kill"
                    .to_owned(),
            );
        }
        if (self.remote_kill.is_some() != self.remote_start.is_some())
            || (self.control_kill.is_some() != self.control_start.is_some())
        {
            return Err(
                "a kill command needs the start command that brings its process back".to_owned(),
            );
        }
        if self.restarts > 0 && self.remote_kill.is_none() {
            return Err(
                "--restarts restarts the consumer's remote process, which needs --remote-kill"
                    .to_owned(),
            );
        }
        if self.warm_stock.is_some() && !self.warm() {
            return Err("--warm-stock sizes the stock of --warm-burst".to_owned());
        }
        if self.warm() && self.warm_stock_count() < self.concurrency {
            return Err(
                "--warm-stock must be at least the burst's width: each take has stock of its own"
                    .to_owned(),
            );
        }
        if self.warm() && self.predistribute == "none" {
            return Err("--warm-burst builds its stock of the pushed checkpoints, which needs --predistribute".to_owned());
        }
        if self.warm() && self.consumer_node_id.is_none() {
            return Err("--warm-burst builds and takes its stock at the consumer's incarnation, which needs --consumer-node-id".to_owned());
        }
        if self.warm_outage && self.remote_kill.is_none() {
            return Err("--warm-outage kills the consumer's remote process under the stock, which needs --remote-kill".to_owned());
        }
        if self.warm_outage && (self.restarts > 0 || self.restart_fresh) {
            return Err("--warm-outage restarts the remote process once between each stock's build and its takes; --restarts and --restart-fresh follow a restored burst".to_owned());
        }
        if self.verify_disk_outage
            && (self.warm_restore || !self.flat_memory || self.restart_fresh || self.warm_outage)
        {
            return Err("--verify-disk-outage needs a restored burst, flat memory and no fresh or warm-outage guests".to_owned());
        }
        if self.publish_beside_mib > 0
            && (self.local_template.is_none() || self.consumer_token_file.is_none())
        {
            return Err("--publish-beside-mib makes its archive on the consumer, which needs --local-template and its tenant token".to_owned());
        }
        if self.outage_creates > 0
            && (self.remote_kill.is_none()
                || self.local_template.is_none()
                || self.consumer_token_file.is_none())
        {
            return Err("--outage-creates stops the consumer's remote process, which needs --remote-kill, and starts local guests, which needs --local-template and its tenant token".to_owned());
        }
        if (self.placed_template.is_some()
            || self.registered_template.is_some()
            || self.template_start.is_some()
            || self.aio_usable)
            && self.placed_creates == 0
        {
            return Err("--placed-template, --registered-template, --template-start and --aio-usable follow the creates of --placed-creates".to_owned());
        }
        if self.placed_creates > 0
            && (self.consumer_placement.is_none() || self.consumer_node_id.is_none())
        {
            return Err("--placed-creates are sent over the consumer's placement channel, which needs --consumer-placement and --consumer-node-id".to_owned());
        }
        if self.aio_usable && (self.business_id.is_none() || self.consumer_token_file.is_none()) {
            return Err("--aio-usable follows each placed guest until its business service answers its template's id, which needs --business-id and --consumer-token-file".to_owned());
        }
        if self.producer_probe_template.is_some() && self.registered_template.is_none() {
            return Err(
                "--producer-probe-template builds the startup snapshots of --registered-template"
                    .to_owned(),
            );
        }
        let ingress = [
            self.consumer_ticket_seed_file.is_some(),
            self.consumer_ingress.is_some(),
            self.consumer_ticket_kid.is_some(),
        ];
        if ingress.contains(&true) && ingress.contains(&false) {
            return Err("--consumer-ingress, --consumer-ticket-seed-file and --consumer-ticket-kid name the ingress together".to_owned());
        }
        if let Some(start) = &self.template_start
            && serde_json::from_str::<serde_json::Value>(start).is_err()
        {
            return Err("--template-start is the application start as JSON".to_owned());
        }
        self.unported()
    }

    /// The modes this build keeps the flags of but cannot run.
    fn unported(&self) -> Result<(), String> {
        let refusals = [
            (
                self.cold_captures > 0
                    || self.capture_mode.is_some()
                    || self.capture_data_dir.is_some()
                    || self.capture_delta_root.is_some()
                    || self.capture_cgroup.is_some(),
                "--cold-captures",
                "it reads each capture's VMM, root writer and memory peak over the capture from the node's records, and no node route answers them: a sandbox's record names no VMM or cgroup leaf, its usage route reads only a running VMM (a pause's capture ends it), and a capture's publication status names no root writer",
            ),
            (
                self.verify_empty_base
                    || self.capture_consumer_data.is_some()
                    || self.capture_consumer_deltas.is_some()
                    || self.capture_consumer_cgroup.is_some(),
                "--verify-empty-base",
                "it reads whether each cold capture's restore on the consumer lies over the empty base, which needs --cold-captures, and a consumer's sandbox record names its memory base only as an artifact, never the empty base",
            ),
            (
                self.registered_template.is_some() || self.registered_tenant.is_some(),
                "--registered-template",
                "its placed creates name the registered template as the cell registered it (its startups, object copies and lower manifests), which only the cell's control store answers (GET /internal/v1/templates/{owner}/{name}); the population runs no control store, and a standalone node answers no registered template (GET /v1/templates/{owner}/{name} is not found)",
            ),
            (
                self.verify_flat_outage,
                "--verify-flat-outage",
                "it reads which flat memory image each restored guest reads from across the remote process's outage; a sandbox's record names no memory image (its memory base is an artifact) and no route of the node answers one",
            ),
            (
                self.verify_missing_outage,
                "--verify-missing-outage",
                "it reads which restored guests found their flat memory image missing across the remote process's outage; the node counts restores that found no image (agentrun_flat_memory_misses_total) but names no guest, and a sandbox's record names no memory image",
            ),
            (
                self.verify_disk_outage
                    || self.outage_data_dir.is_some()
                    || self.outage_cgroup.is_some(),
                "--verify-disk-outage",
                "it reads, for each restored guest, the data directory (--outage-data-dir) its flat memory image and root lie in and its VMM's leaf under --outage-cgroup across the outage; a sandbox's record names neither its images' data directory nor its VMM, and its usage route answers only the VMM's own counters",
            ),
        ];
        match refusals.into_iter().find(|(asked, _, _)| *asked) {
            Some((_, flag, why)) => Err(unported(flag, why)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "args.test.rs"]
mod tests;
