//! The steps of a cold cell: the producer's checkpoints (create, fill, pause, publish), their
//! push to the consumer, the burst of restores at the consumer's `:restore` route, the
//! read-back, and the end of everything the run made.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::levels::node::{Node, create_request, http_address};
use agentrun_identity::{ArtifactId, NodeTag, SandboxId, SemanticDigest, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::origin::args::OriginArgs;
use crate::origin::error::{self, OriginError, Result, TimeoutSnafu, UsageSnafu};
use crate::origin::http::{self, Answer, Conn};
use crate::origin::report::{CheckpointReport, Restore};

/// How long a control exchange outside the burst may take.
const CONTROL_WITHIN: Duration = Duration::from_secs(120);
/// How often a wait polls.
const POLL: Duration = Duration::from_millis(250);
/// The startups one pushed template holds at most.
pub const STARTUPS_PER_TARGET: usize = 8;
/// How long a release still held is asked again.
const RELEASE_RETRY: Duration = Duration::from_secs(30);
/// Where a guest's memory fill is written: a tmpfs, so the bytes live in the guest's memory.
pub const MEMORY_FILL: &str = "/dev/shm/agentrun-fill";
/// Where a guest's disk fill is written.
pub const DISK_FILL: &str = "/var/tmp/agentrun-fill";
const MIB: u64 = 1 << 20;

/// A node the bench drives: its control routes under the control bearer, its public routes
/// under the tenant's.
pub struct Endpoint {
    pub name: &'static str,
    pub address: SocketAddr,
    pub control: String,
    pub node: Option<Node>,
    pub instance: Option<Uuid>,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("name", &self.name)
            .field("address", &self.address)
            .field("instance", &self.instance)
            .finish_non_exhaustive()
    }
}

impl Endpoint {
    /// The node at `endpoint`.
    pub fn new(
        name: &'static str,
        endpoint: &str,
        control: String,
        tenant: Option<&str>,
        instance: Option<&str>,
        within: Duration,
    ) -> Result<Endpoint> {
        let address = http_address(endpoint).map_err(|source| usage(source.to_string()))?;
        let node = tenant
            .map(|token| Node::new(endpoint, token, None, None, within))
            .transpose()
            .map_err(|source| usage(source.to_string()))?;
        let instance = instance
            .map(|text| {
                Uuid::parse(text)
                    .map_err(|error| usage(format!("{name}'s incarnation {text}: {error}")))
            })
            .transpose()?;
        Ok(Endpoint {
            name,
            address,
            control: control.trim().to_owned(),
            node,
            instance,
        })
    }

    /// The public client: the tenant's bearer is required.
    pub fn public(&self) -> Result<&Node> {
        self.node
            .as_ref()
            .ok_or_else(|| usage(format!("the {} needs its tenant token", self.name)))
    }

    /// One control exchange.
    pub async fn control(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Answer> {
        http::once(
            self.address,
            method,
            path,
            Some(&self.control),
            body,
            CONTROL_WITHIN,
        )
        .await
        .map_err(|reason| error::node(format!("{method} {path} at the {}", self.name), reason))
    }

    /// A control exchange that must answer 2xx.
    pub async fn control_ok(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        let answer = self.control(method, path, body).await?;
        if !answer.ok() {
            return Err(error::node(
                format!("{method} {path} at the {}", self.name),
                format!("answered {}: {}", answer.status, answer.text()),
            ));
        }
        Ok(answer.json())
    }

    /// The verb `verb` of `sandbox`.
    pub async fn verb(&self, sandbox: &str, verb: &str, body: &Value) -> Result<Value> {
        self.control_ok(
            "POST",
            &format!("/internal/v1/sandboxes/{sandbox}:{verb}"),
            Some(body),
        )
        .await
    }

    /// Its control `/metrics`.
    pub async fn metrics(&self) -> crate::levels::metrics::Scrape {
        match self.control("GET", "/metrics", None).await {
            Ok(answer) if answer.ok() => crate::levels::metrics::parse(&answer.text()),
            _ => crate::levels::metrics::Scrape::new(),
        }
    }
}

fn usage(message: String) -> OriginError {
    UsageSnafu { message }.build()
}

/// A mutation's identity: a fresh operation, its digest and the tenant.
pub fn mutation(tenant: &str) -> Value {
    let operation = Uuid::now_v7();
    json!({
        "request_id": Uuid::now_v7(),
        "operation_id": operation,
        "operation_digest": SemanticDigest::of_bytes(operation.as_bytes()).to_string(),
        "tenant_id": tenant,
    })
}

/// The tenant of a sandbox id.
pub fn tenant_of(sandbox: &str) -> Result<TenantId> {
    sandbox
        .parse::<SandboxId>()
        .map(|id| id.tenant())
        .map_err(|error| error::node("a created sandbox's id", error))
}

/// Waits until `ready` answers `Some`, polling; past `bound` the run aborts.
pub async fn until<T, F, Fut>(what: &str, bound: Duration, mut ready: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<Option<T>>>,
{
    let start = Instant::now();
    loop {
        if let Some(value) = ready().await? {
            return Ok(value);
        }
        if start.elapsed() > bound {
            return TimeoutSnafu {
                what: what.to_owned(),
                secs: bound.as_secs(),
            }
            .fail();
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Runs `command` by `sh -c`; fails when it exits non-zero.
pub async fn shell(what: &str, command: &str) -> Result<String> {
    let output = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .output()
        .await
        .map_err(|error| error::node(what, error))?;
    if !output.status.success() {
        return Err(error::node(
            what,
            format!(
                "`{command}` exited {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The fill commands of a guest: bytes, because the guest's `head` is busybox's and takes no
/// `M`. The memory fill first grows `/dev/shm` where it is smaller than the fill and 64 MiB (a
/// tmpfs holds half the guest's memory by default, and a fill of half the guest would not fit);
/// it never shrinks it.
pub fn fill_commands(memory_mib: u64, disk_mib: u64) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    if memory_mib > 0 {
        let need = memory_mib + 64;
        commands.push(shell_command(format!(
            "have=$(df -m /dev/shm | awk 'NR == 2 {{ print $2 }}'); \
             [ \"${{have:-0}}\" -ge {need} ] || mount -o remount,size={need}m /dev/shm; \
             head -c {} /dev/urandom > {MEMORY_FILL}",
            memory_mib * MIB
        )));
    }
    if disk_mib > 0 {
        commands.push(shell_command(format!(
            "head -c {} /dev/urandom > {DISK_FILL} && sync",
            disk_mib * MIB
        )));
    }
    commands
}

fn shell_command(script: String) -> Vec<String> {
    vec!["sh".to_owned(), "-c".to_owned(), script]
}

/// The read-back of a restored guest: its memory fill read whole in blocks of 1 MiB, and its
/// disk fill too where asked, read directly, so each read reaches the served disk and not the
/// guest's page cache.
pub fn read_back_command(disk: bool) -> Vec<String> {
    let mut script = format!("dd if={MEMORY_FILL} of=/dev/null bs=1M");
    if disk {
        script.push_str(&format!(
            " && dd if={DISK_FILL} of=/dev/null bs=1M iflag=direct"
        ));
    }
    shell_command(script)
}

/// The digests of a guest's fills: its memory fill's SHA-256, and its disk fill's where it has
/// one.
pub fn digest_command(disk: bool) -> Vec<String> {
    let mut script = format!("sha256sum {MEMORY_FILL}");
    if disk {
        script.push_str(&format!(" {DISK_FILL}"));
    }
    shell_command(script)
}

/// The digests `sha256sum` printed, in its order: one line a file, the digest first.
pub fn parse_digests(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Runs `argv` in `sandbox` through the node's public API and answers its standard output. A
/// command that exits non-zero fails with its exit code and its standard error.
pub async fn guest_output(
    node: &Node,
    sandbox: &str,
    argv: &[String],
) -> std::result::Result<String, String> {
    let id = sandbox
        .parse::<SandboxId>()
        .map_err(|error| format!("sandbox {sandbox}: {error}"))?;
    let agent = node
        .client()
        .agent(&id)
        .await
        .map_err(|error| format!("the guest agent of {sandbox}: {error}"))?;
    let request = agentrun_sdk::data_plane::ExecRequest::new(argv.iter().map(String::as_str));
    let output = agent
        .run(&request)
        .await
        .map_err(|error| format!("an exec in {sandbox}: {error}"))?;
    if output.exit_code != 0 {
        return Err(format!(
            "{argv:?} in {sandbox} exited {}: {}",
            output.exit_code,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A checkpoint the producer made and published.
#[derive(Clone, Debug)]
pub struct Checkpoint {
    /// The paused source on the producer.
    pub source: String,
    pub tenant: String,
    pub sealed: internal::SealedArtifactDescriptor,
    pub published: internal::NodePublicationStatus,
    pub report: CheckpointReport,
    /// The SHA-256 of the memory fill its guest held when it was made; none for a guest that
    /// wrote none.
    pub fill_digest: Option<String>,
}

impl Checkpoint {
    /// The startup a pushed template names it by.
    pub fn startup(&self) -> Result<internal::RegisteredStartupRef> {
        let published = &self.published;
        let missing = |what: &str| {
            error::node(
                format!("the publication of {}", self.sealed.artifact_id),
                format!("answered no {what}"),
            )
        };
        Ok(internal::RegisteredStartupRef {
            artifact_id: self.sealed.artifact_id.clone(),
            manifest_digest: published
                .manifest_digest
                .clone()
                .ok_or_else(|| missing("manifest digest"))?,
            compatibility_fingerprint: self.sealed.compatibility_fingerprint.clone(),
            cpu_template: self.sealed.cpu_template.clone(),
            restore_format: self.sealed.restore_format.clone(),
            agent_wire: self.sealed.agent_wire.clone(),
            boot_fingerprint: self.sealed.boot_fingerprint.clone(),
            vcpus: published.vcpus.unwrap_or(0),
            mem_mib: published.mem_mib.unwrap_or(0),
            disk_mib: published.disk_mib.unwrap_or(0),
            ready_revision: 1,
            object_url: published
                .durable_location
                .clone()
                .ok_or_else(|| missing("durable location"))?,
            memory_chain: published.memory_chain.clone(),
            rootfs_chain: published.rootfs_chain.clone(),
        })
    }

    /// The descriptor a restore of it names: ready, read from its durable location.
    pub fn ready(&self, peer: Option<&str>) -> Result<Value> {
        let startup = self.startup()?;
        let mut ready = json!({
            "artifact_id": startup.artifact_id,
            "kind": "snapshot",
            "manifest_digest": startup.manifest_digest,
            "tenant_id": self.tenant,
            "compatibility_fingerprint": startup.compatibility_fingerprint,
            "cpu_template": startup.cpu_template,
            "restore_format": startup.restore_format,
            "agent_wire": startup.agent_wire,
            "memory_base": self.sealed.memory_base,
            "boot_fingerprint": startup.boot_fingerprint,
            "vcpus": startup.vcpus,
            "mem_mib": startup.mem_mib,
            "disk_mib": startup.disk_mib,
            "ready_revision": startup.ready_revision,
            "object_url": startup.object_url,
            "object_access_expires_at": 0,
            "memory_chain": startup.memory_chain,
            "rootfs_chain": startup.rootfs_chain,
        });
        if let Some(peer) = peer {
            ready["holders"] = json!([{"endpoint": peer}]);
        }
        Ok(ready)
    }
}

/// The producer's create source of `template`.
fn producer_source(args: &OriginArgs, template: &str) -> Value {
    match args.producer_start.as_str() {
        "startup" => {
            json!({"kind": "restore", "from": {"kind": "startup"}, "template": template})
        }
        _ => {
            json!({"kind": "boot", "template": template, "vcpus": args.vcpus, "mem_mib": args.mem_mib})
        }
    }
}

/// What a set of checkpoints is made of: the template its guests start from, whether they are
/// filled, the probe each guest must answer (and the answer it must print) before its pause, so
/// a checkpoint is taken settled, and how many are made.
#[derive(Clone, Debug)]
pub struct Making {
    pub template: String,
    pub fill: bool,
    pub settle: Option<(Vec<String>, String)>,
    pub count: u32,
}

impl Making {
    /// A burst's checkpoints: of `--template`, filled unless the producer builds them unfilled.
    pub fn burst(args: &OriginArgs) -> Making {
        Making {
            template: args.template.clone(),
            fill: !args.producer_builds_unfilled,
            settle: None,
            count: args.checkpoint_count(),
        }
    }
}

/// Makes one checkpoint on `producer`: a guest created, filled, paused and published.
pub async fn make_checkpoint(
    producer: &Endpoint,
    args: &OriginArgs,
    making: &Making,
) -> Result<Checkpoint> {
    let public = producer.public()?;
    let request = create_request(
        producer_source(args, &making.template),
        "never",
        false,
        Default::default(),
    )
    .map_err(|source| usage(source.to_string()))?;
    let created = public
        .create(&request)
        .await
        .map_err(|source| error::node("a producer create", source))?;
    let id = created.id.to_string();
    let tenant = tenant_of(&id)?.to_string();
    let mut report = CheckpointReport {
        create_ms: created.span.as_secs_f64() * 1000.0,
        ..CheckpointReport::default()
    };
    let fill_start = Instant::now();
    let mut fill_digest = None;
    if making.fill {
        for command in fill_commands(args.memory_fill_mib(), args.fill_disk_mib) {
            public
                .exec(&created.id, &command, None)
                .await
                .map_err(|source| error::node("a producer fill", source))?;
        }
    }
    report.fill_ms = fill_start.elapsed().as_secs_f64() * 1000.0;
    if let Some((probe, wanted)) = &making.settle {
        let bound = Duration::from_secs(args.usable_timeout_secs);
        until("the producer's application to settle", bound, || async {
            Ok(match guest_output(public, &id, probe).await {
                Ok(answer) if answer.trim() == wanted.trim() => Some(()),
                Ok(answer) => {
                    return Err(error::check(
                        "the producer's application",
                        format!("answered {:?}, not {wanted:?}", answer.trim()),
                    ));
                }
                Err(_) => None,
            })
        })
        .await?;
    }
    if making.fill {
        // The digest the restored guests' fills are checked against: read after the fill's time.
        let text = guest_output(public, &id, &digest_command(false))
            .await
            .map_err(|reason| error::node("a producer fill's digest", reason))?;
        fill_digest = parse_digests(&text).into_iter().next();
        if fill_digest.is_none() {
            return Err(error::node(
                "a producer fill's digest",
                format!("sha256sum printed no digest: {text:?}"),
            ));
        }
        report.fill_digest = fill_digest.clone();
    }
    let bound = Duration::from_secs(args.fill_wait_secs);
    let pause_start = Instant::now();
    let body = mutation(&tenant);
    let operation = body["operation_id"].as_str().unwrap_or_default().to_owned();
    producer
        .verb(
            &id,
            "pause",
            &json!({"mutation": body, "kind": "memory", "retention": "node_local", "reuse": "many"}),
        )
        .await?;
    let sealed: internal::SealedArtifactDescriptor = until("the pause's seal", bound, || async {
        let disposition = producer
            .control_ok(
                "GET",
                &format!("/internal/v1/operations/{operation}/disposition"),
                None,
            )
            .await?;
        let artifact = &disposition["pause_sealed"]["artifact"];
        if artifact.is_null() {
            return Ok(None);
        }
        serde_json::from_value(artifact.clone())
            .map(Some)
            .map_err(|error| error::node("the pause's sealed artifact", error))
    })
    .await?;
    report.pause_ms = pause_start.elapsed().as_secs_f64() * 1000.0;
    report.artifact_id = sealed.artifact_id.clone();
    let publish_start = Instant::now();
    let published = publish(producer, &sealed.artifact_id, args.push_fence, bound).await?;
    report.publish_ms = publish_start.elapsed().as_secs_f64() * 1000.0;
    report.manifest_digest = published.manifest_digest.clone();
    Ok(Checkpoint {
        source: id,
        tenant,
        sealed,
        published,
        report,
        fill_digest,
    })
}

/// Publishes `artifact` on `node` and waits until its objects are in the origin.
pub async fn publish(
    node: &Endpoint,
    artifact: &str,
    fence: u64,
    bound: Duration,
) -> Result<internal::NodePublicationStatus> {
    let path = format!("/internal/v1/artifacts/{artifact}/publication");
    node.control_ok(
        "PUT",
        &path,
        Some(&json!({"operation_id": Uuid::now_v7(), "fence": fence})),
    )
    .await?;
    until(&format!("the publication of {artifact}"), bound, || async {
        let status = node.control_ok("GET", &path, None).await?;
        match status["phase"].as_str() {
            Some("published") => serde_json::from_value(status)
                .map(Some)
                .map_err(|error| error::node("a publication's status", error)),
            Some(phase @ ("failed" | "cancelled")) => Err(error::node(
                format!("the publication of {artifact}"),
                format!("{phase}: {}", status["failure"]),
            )),
            _ => Ok(None),
        }
    })
    .await
}

/// Makes the checkpoints of one burst, `args.make_concurrency` at once.
pub async fn make_checkpoints(
    producer: Arc<Endpoint>,
    args: Arc<OriginArgs>,
) -> Result<Vec<Checkpoint>> {
    let making = Making::burst(&args);
    make_checkpoints_of(producer, args, making).await
}

/// Makes the checkpoints `making` names, `args.make_concurrency` at once.
pub async fn make_checkpoints_of(
    producer: Arc<Endpoint>,
    args: Arc<OriginArgs>,
    making: Making,
) -> Result<Vec<Checkpoint>> {
    let making = Arc::new(making);
    let mut made = Vec::new();
    let mut failed = None;
    let mut left = making.count;
    while left > 0 && failed.is_none() {
        let round = left.min(args.make_concurrency.max(1));
        let mut tasks = JoinSet::new();
        for _ in 0..round {
            let producer = producer.clone();
            let args = args.clone();
            let making = making.clone();
            tasks.spawn(async move { make_checkpoint(&producer, &args, &making).await });
        }
        while let Some(joined) = tasks.join_next().await {
            match joined.map_err(|error| error::node("a checkpoint's task", error)) {
                Ok(Ok(checkpoint)) => made.push(checkpoint),
                Ok(Err(error)) | Err(error) => failed = failed.or(Some(error)),
            }
        }
        left -= round;
    }
    match failed {
        // The checkpoints made before the failure end with it.
        Some(error) => {
            let _ = release(&producer, &made).await;
            Err(error)
        }
        None => Ok(made),
    }
}

/// The level a push asks the consumer to hold its checkpoints at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub level: String,
    pub flat_disk: bool,
    pub flat_memory: bool,
}

impl Level {
    /// The bursts' level: `--predistribute`, with the flat forms asked.
    pub fn burst(args: &OriginArgs) -> Level {
        Level {
            level: args.predistribute.clone(),
            flat_disk: args.flat_disk,
            flat_memory: args.flat_memory,
        }
    }

    /// The placed creates' level: `--placed-base`, `flat` being `full` with both flat forms.
    pub fn placed(args: &OriginArgs) -> Level {
        let flat = args.placed_base == "flat";
        Level {
            level: if flat {
                "full".to_owned()
            } else {
                args.placed_base.clone()
            },
            flat_disk: flat,
            flat_memory: flat,
        }
    }
}

/// The revision of the `index`th push of this process: under one fence a push replaces the
/// last, so each needs a higher revision, and the fence a later process pushes under is
/// higher, so its revisions are higher too.
pub fn push_revision(fence: u64, index: u64) -> u64 {
    fence.saturating_mul(1_000_000).saturating_add(index)
}

/// The templates a push names the checkpoints under: at most eight startups each, each template
/// a fresh artifact id of the checkpoints' tenant, held at `level`.
pub fn push_templates(
    args: &OriginArgs,
    checkpoints: &[Checkpoint],
    level: &Level,
) -> Result<Vec<Value>> {
    let mut templates = Vec::new();
    for chunk in checkpoints.chunks(STARTUPS_PER_TARGET) {
        let first = &chunk[0];
        let tenant: TenantId = first
            .tenant
            .parse()
            .map_err(|error| error::node("a checkpoint's tenant", error))?;
        let startups = chunk
            .iter()
            .map(Checkpoint::startup)
            .collect::<Result<Vec<_>>>()?;
        templates.push(json!({
            "artifact_id": ArtifactId::new_v7(false, tenant).to_string(),
            "manifest_digest": startups[0].manifest_digest,
            "origin": args.origin_id.clone().unwrap_or_else(|| "origin".to_owned()),
            "durable_location": first.published.durable_location,
            "backend": args.wire_backend(),
            "startups": startups,
            "level": level.level,
            "flat_disk": level.flat_disk,
            "flat_memory": level.flat_memory,
        }));
    }
    Ok(templates)
}

/// The push of `templates` to the consumer at `revision`.
pub fn push_body(args: &OriginArgs, templates: &[Value], revision: u64) -> Result<Value> {
    let body = json!({
        "fence": args.push_fence,
        "revision": revision,
        "templates": templates,
    });
    serde_json::from_value::<internal::TemplateTargetPush>(body.clone())
        .map_err(|error| error::node("the push's shape", error))?;
    Ok(body)
}

/// Pushes `templates` to the consumer at `revision` and waits until it holds `wanted`
/// checkpoints ready; answers how long that took.
pub async fn push(
    consumer: &Endpoint,
    args: &OriginArgs,
    templates: &[Value],
    revision: u64,
    wanted: usize,
) -> Result<Duration> {
    let start = Instant::now();
    let ack = consumer
        .control_ok(
            "PUT",
            "/internal/v1/template-targets",
            Some(&push_body(args, templates, revision)?),
        )
        .await?;
    if ack["refused"]
        .as_array()
        .is_some_and(|refused| !refused.is_empty())
    {
        return Err(error::node(
            "the push",
            format!("refused: {}", ack["refused"]),
        ));
    }
    let wanted = wanted as f64;
    until(
        "the consumer to hold the pushed checkpoints ready",
        Duration::from_secs(args.predistribute_wait_secs),
        || async {
            let ready = crate::origin::metrics::ready_checkpoints(&consumer.metrics().await);
            Ok((ready >= wanted).then_some(()))
        },
    )
    .await?;
    Ok(start.elapsed())
}

/// A tag for the sandboxes a burst restores: the consumer checks none, so one is derived from its
/// incarnation.
pub fn burst_tag(instance: Uuid) -> Result<NodeTag> {
    let value = u128::from_be_bytes(*instance.as_bytes()) as u64 % 36u64.pow(8);
    NodeTag::from_value(value).ok_or_else(|| error::node("a burst's tag", "outside its range"))
}

/// The body of one restore of `checkpoint` at `instance` (the sandbox is named by its route).
pub fn restore_body(args: &OriginArgs, checkpoint: &Checkpoint, instance: Uuid) -> Result<Vec<u8>> {
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX);
    let lease_until = now + 600_000;
    let operation = Uuid::now_v7();
    let startup = checkpoint.startup()?;
    let mut spec = json!({
        "template_ref": args.template,
        "backend": args.wire_backend(),
        "cpu_template": startup.cpu_template,
        "resources": {"vcpus": args.vcpus, "mem_mib": args.mem_mib, "disk_mib": startup.disk_mib},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "labels": {},
        "effective_lifecycle": {"ttl_secs": 3600, "on_expiry": "kill", "auto_resume": true},
        "effective_network": {
            "egress_mode": "native",
            "policy_digest": SemanticDigest::of_bytes(b"policy").to_string(),
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
            "binding_revision": 1
        },
        "created_at": now,
    });
    if let Some(vcpus_max) = args.vcpus_max {
        spec["vcpus_max"] = json!(vcpus_max);
    }
    if let (Some(max), Some(mode)) = (args.mem_max_mib, &args.mem_resize_mode) {
        spec["mem_resize"] = json!({"mode": mode.replace('-', "_"), "max_mib": max});
    }
    let body = json!({
        "request_id": Uuid::now_v7(),
        "operation_id": operation,
        "operation_digest": SemanticDigest::of_bytes(operation.as_bytes()).to_string(),
        "tenant_id": checkpoint.tenant,
        "tenancy": "1",
        "instance_uid": instance,
        "execution_id": Uuid::now_v7(),
        "resume_mode": "memory_restore",
        "source": {"kind": "ready", "ready": checkpoint.ready(args.peer_endpoint.as_deref())?},
        "restore_spec": spec,
        "virt": "any",
        "remote_memory": if args.remote_memory { json!(["device"]) } else { json!([]) },
        "rootfs": args.realizations(),
        "lease_expires_at": lease_until,
        "expires_at": lease_until + 3_600_000,
        "network_authority": {"mandatory_epoch": 0},
        "archive_target": "none",
    });
    serde_json::from_value::<internal::NodeRestoreRequest>(body.clone())
        .map_err(|error| error::node("a restore's shape", error))?;
    serde_json::to_vec(&body).map_err(|error| error::node("a restore's body", error))
}

/// One planned restore: its sandbox, the index of the checkpoint it restores, and its body.
#[derive(Debug)]
pub struct Planned {
    pub sandbox: String,
    pub tenant: String,
    pub checkpoint: usize,
    pub body: Vec<u8>,
}

/// The restores of a burst of `width`, the checkpoints taken in turn.
pub fn plan(
    args: &OriginArgs,
    checkpoints: &[Checkpoint],
    instance: Uuid,
    width: usize,
) -> Result<Vec<Planned>> {
    if checkpoints.is_empty() {
        return Err(error::node("a burst's plan", "no checkpoint to restore"));
    }
    let tag = burst_tag(instance)?;
    (0..width)
        .map(|n| {
            let index = n % checkpoints.len();
            let checkpoint = &checkpoints[index];
            let tenant: TenantId = checkpoint
                .tenant
                .parse()
                .map_err(|error| error::node("a checkpoint's tenant", error))?;
            let sandbox =
                SandboxId::new(tenant, u128::from_be_bytes(*Uuid::now_v7().as_bytes()), tag)
                    .to_string();
            let body = restore_body(args, checkpoint, instance)?;
            Ok(Planned {
                sandbox,
                tenant: checkpoint.tenant.clone(),
                checkpoint: index,
                body,
            })
        })
        .collect()
}

/// The command a restored guest runs to be counted usable: the first command its agent answers.
pub fn usable_command() -> Vec<String> {
    vec!["true".to_owned()]
}

/// One request of a burst: a restore of a planned sandbox, or a take of warm stock.
#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    pub body: Vec<u8>,
    /// The sandbox the route names; none for a take, whose sandbox its answer names.
    pub sandbox: Option<String>,
    pub tenant: String,
    /// The index of the checkpoint its guest is of.
    pub checkpoint: usize,
}

impl Request {
    /// The restore `planned` names, sent to its sandbox's `:restore` route.
    pub fn restore(planned: &Planned) -> Request {
        Request {
            path: format!("/internal/v1/sandboxes/{}:restore", planned.sandbox),
            body: planned.body.clone(),
            sandbox: Some(planned.sandbox.clone()),
            tenant: planned.tenant.clone(),
            checkpoint: planned.checkpoint,
        }
    }
}

/// What one request of a burst answered: its times, and its sandbox (a restore's always; a
/// take's where it took one).
#[derive(Clone, Debug)]
pub struct Sent {
    pub restore: Restore,
    pub sandbox: Option<String>,
}

/// How many times a take is sent again at once while a probe holds the stock it would take.
const STOCK_HELD_AGAIN: usize = 3;

/// A request's answer as a burst judges it: its status, and its sandbox or why it has none; or
/// why no answer came.
type Judged = std::result::Result<(u16, std::result::Result<Option<String>, String>), String>;

/// Judges a take's answer: the sandbox it took, or why it took none. A take that found no stock
/// it could take answers `no_warm`, with `stock_held` where a probe held it.
pub fn judge_take(answer: &Value) -> std::result::Result<String, String> {
    match answer["outcome"].as_str() {
        Some("taken") => answer["sandbox"]["sandbox_id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "taken, but the answer names no sandbox".to_owned()),
        Some(outcome) => Err(match answer["error"]["code"].as_str() {
            Some(code) => format!("{outcome} ({code}): {}", answer["error"]["message"]),
            None => outcome.to_owned(),
        }),
        None => Err(format!("an answer with no outcome: {answer}")),
    }
}

/// Whether a take's refusal is a probe's hold of the stock, which the node asks to be retried at
/// once.
pub fn stock_held(reason: &str) -> bool {
    reason.starts_with("no_warm (stock_held)")
}

/// Sends every planned restore at once over connections opened before (or, with
/// `in_burst`, inside) the burst; answers each restore in plan order. With `usable`, each
/// restore that answered runs a command in its guest at once, and its usable time runs from its
/// send to that command's answer.
pub async fn burst(
    consumer: &Endpoint,
    planned: &[Planned],
    in_burst: bool,
    usable: bool,
) -> Result<Vec<Restore>> {
    let sends: Vec<Request> = planned.iter().map(Request::restore).collect();
    Ok(send_all(consumer, &sends, in_burst, usable)
        .await?
        .into_iter()
        .map(|sent| sent.restore)
        .collect())
}

/// Sends every request of `sends` at once, as [`burst`] sends its restores; answers each in
/// order. A take counts as answered only where it took a sandbox; one a probe's hold refused is
/// sent again at once, on its connection, within its time.
pub async fn send_all(
    consumer: &Endpoint,
    sends: &[Request],
    in_burst: bool,
    usable: bool,
) -> Result<Vec<Sent>> {
    let guest = if usable {
        Some(consumer.public()?.clone())
    } else {
        None
    };
    let mut conns = Vec::with_capacity(sends.len());
    if !in_burst {
        for _ in sends {
            conns.push(Some(
                Conn::open(consumer.address)
                    .await
                    .map_err(|error| error::node("a burst's connection", error))?,
            ));
        }
    } else {
        conns.resize_with(sends.len(), || None);
    }
    let gate = Arc::new(tokio::sync::Barrier::new(sends.len() + 1));
    let mut tasks = JoinSet::new();
    for (index, (one, conn)) in sends.iter().zip(conns).enumerate() {
        let gate = gate.clone();
        let token = consumer.control.clone();
        let address = consumer.address;
        let one = one.clone();
        let guest = guest.clone();
        tasks.spawn(async move {
            gate.wait().await;
            let began = Instant::now();
            let answered: Judged = async {
                let mut conn = match conn {
                    Some(conn) => conn,
                    None => Conn::open(address)
                        .await
                        .map_err(|error| format!("connect: {error}"))?,
                };
                let mut again = 0;
                loop {
                    let answer = conn
                        .exchange("POST", &one.path, Some(&token), Some(&one.body))
                        .await?;
                    if !answer.ok() {
                        return Ok((
                            answer.status,
                            Err(format!("{}: {}", answer.status, answer.text())),
                        ));
                    }
                    if one.sandbox.is_some() {
                        return Ok((answer.status, Ok(one.sandbox.clone())));
                    }
                    match judge_take(&answer.json()) {
                        Ok(sandbox) => return Ok((answer.status, Ok(Some(sandbox)))),
                        Err(reason) if stock_held(&reason) && again < STOCK_HELD_AGAIN => {
                            again += 1;
                        }
                        Err(reason) => return Ok((answer.status, Err(reason))),
                    }
                }
            }
            .await;
            let ended = Instant::now();
            let (mut restore, sandbox) = match answered {
                Ok((status, Ok(sandbox))) => (
                    Restore {
                        began,
                        ended,
                        ok: true,
                        status,
                        reason: None,
                        usable: None,
                    },
                    sandbox,
                ),
                Ok((status, Err(reason))) => (
                    Restore {
                        began,
                        ended,
                        ok: false,
                        status,
                        reason: Some(reason),
                        usable: None,
                    },
                    one.sandbox.clone(),
                ),
                Err(reason) => (
                    Restore {
                        began,
                        ended,
                        ok: false,
                        status: 0,
                        reason: Some(reason),
                        usable: None,
                    },
                    one.sandbox.clone(),
                ),
            };
            if restore.ok
                && let (Some(guest), Some(sandbox)) = (guest, &sandbox)
            {
                let answered = guest_output(&guest, sandbox, &usable_command()).await;
                restore.usable = Some(answered.map(|_| Instant::now()));
            }
            (index, Sent { restore, sandbox })
        });
    }
    gate.wait().await;
    let mut answered: Vec<Option<Sent>> = vec![None; sends.len()];
    while let Some(joined) = tasks.join_next().await {
        let (index, sent) = joined.map_err(|error| error::node("a burst's task", error))?;
        answered[index] = Some(sent);
    }
    Ok(answered.into_iter().flatten().collect())
}

/// Every guest of `sandboxes` prints its fill's digest, all at once: each answer in order, the
/// digest or why there is none.
pub async fn fill_digests(
    consumer: &Endpoint,
    sandboxes: &[String],
) -> Result<Vec<std::result::Result<String, String>>> {
    let public = consumer.public()?;
    let mut tasks = JoinSet::new();
    for (index, sandbox) in sandboxes.iter().enumerate() {
        let node = public.clone();
        let sandbox = sandbox.clone();
        tasks.spawn(async move {
            let answer = guest_output(&node, &sandbox, &digest_command(false))
                .await
                .and_then(|text| {
                    parse_digests(&text)
                        .into_iter()
                        .next()
                        .ok_or_else(|| format!("sha256sum in {sandbox} printed no digest"))
                });
            (index, answer)
        });
    }
    let mut answers: Vec<std::result::Result<String, String>> =
        vec![Err("no answer".to_owned()); sandboxes.len()];
    while let Some(joined) = tasks.join_next().await {
        let (index, answer) = joined.map_err(|error| error::node("a digest's task", error))?;
        answers[index] = answer;
    }
    Ok(answers)
}

/// The guests whose fill does not hold the digest of the checkpoint it was restored from, each
/// with what it held; a guest whose checkpoint has no digest is not judged.
pub fn digest_mismatches(
    restored: &[(String, Option<String>)],
    answers: &[std::result::Result<String, String>],
) -> Vec<String> {
    restored
        .iter()
        .zip(answers)
        .filter_map(|((sandbox, wanted), answer)| {
            let wanted = wanted.as_deref()?;
            match answer {
                Ok(held) if held == wanted => None,
                Ok(held) => Some(format!("{sandbox} holds {held}, not {wanted}")),
                Err(reason) => Some(format!("{sandbox}: {reason}")),
            }
        })
        .collect()
}

/// The read-back: every restored guest reads its fill again, all at once. Answers the spans of
/// the reads that ended and how many failed.
pub async fn read_back(
    consumer: &Endpoint,
    sandboxes: &[String],
    disk: bool,
) -> Result<(Vec<Duration>, usize)> {
    let public = consumer.public()?;
    let command = read_back_command(disk);
    let mut tasks = JoinSet::new();
    for sandbox in sandboxes {
        let Ok(id) = agentrun_sdk::SandboxId::parse(sandbox) else {
            continue;
        };
        let node = public.clone();
        let command = command.clone();
        tasks.spawn(async move { node.exec(&id, &command, None).await });
    }
    let mut spans = Vec::new();
    let mut failed = 0;
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok(Ok(span)) => spans.push(span),
            _ => failed += 1,
        }
    }
    Ok((spans, failed))
}

/// Kills every sandbox in `sandboxes` on `node`, 64 at once; answers how many kills failed (a
/// guest whose kill failed is left to the node's own expiry).
pub async fn kill_all(node: &Arc<Endpoint>, sandboxes: &[(String, String)]) -> usize {
    let mut failed = 0;
    for chunk in sandboxes.chunks(64) {
        let mut kills = JoinSet::new();
        for (sandbox, tenant) in chunk {
            let node = node.clone();
            let (sandbox, tenant) = (sandbox.clone(), tenant.clone());
            kills.spawn(async move {
                node.verb(&sandbox, "kill", &json!({"mutation": mutation(&tenant)}))
                    .await
                    .is_ok()
            });
        }
        while let Some(joined) = kills.join_next().await {
            if !joined.unwrap_or(false) {
                failed += 1;
            }
        }
    }
    failed
}

/// Ends each checkpoint's paused source, then releases its artifact; a release still held is
/// asked again for 30 s.
pub async fn release(producer: &Endpoint, checkpoints: &[Checkpoint]) -> Vec<String> {
    let mut problems = Vec::new();
    for checkpoint in checkpoints {
        if let Err(error) = producer
            .verb(
                &checkpoint.source,
                "kill",
                &json!({"mutation": mutation(&checkpoint.tenant)}),
            )
            .await
        {
            problems.push(format!("the source {}: {error}", checkpoint.source));
        }
        let path = format!(
            "/internal/v1/artifacts/{}:release",
            checkpoint.sealed.artifact_id
        );
        let start = Instant::now();
        loop {
            match producer
                .control(
                    "POST",
                    &path,
                    Some(&json!({"tenant_id": checkpoint.tenant})),
                )
                .await
            {
                Ok(answer) if answer.ok() => break,
                Ok(answer) if start.elapsed() < RELEASE_RETRY => {
                    let _ = answer;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Ok(answer) => {
                    problems.push(format!(
                        "the release of {}: {}: {}",
                        checkpoint.sealed.artifact_id,
                        answer.status,
                        answer.text()
                    ));
                    break;
                }
                Err(error) => {
                    problems.push(format!(
                        "the release of {}: {error}",
                        checkpoint.sealed.artifact_id
                    ));
                    break;
                }
            }
        }
    }
    problems
}

#[cfg(test)]
#[path = "steps.test.rs"]
mod tests;
