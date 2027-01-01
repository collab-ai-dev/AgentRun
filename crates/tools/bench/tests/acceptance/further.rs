//! Real-backend bodies of further scenarios, and the readers they share: a sandbox's VMM by its
//! owner manifest, its memory layout, and its cgroup leaf.
//!
//! - further.09-startup-hinting: one shed per startup build, none after restores;
//! - further.08-scratch-disks: the scratch disk's life;
//! - further.02-service-classes: OOM score, CPU share, reclaim age and disk ceiling per class.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{ExecRequest, RunAs};
use agentrun_sdk::models::{PauseRequest, ResumeRequest};
use agentrun_sdk::{Client, ForkOutcome, PauseOutcome, SandboxId};
use agentrun_vmm_ir::{MemoryState, OWNER_MANIFEST_FILE, OwnerManifest};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::givesback::{reclaims, starts_reclaim};
use crate::node::{Host, Node, NodeSetup, TEMPLATE};
use crate::real::{Backend, RealHost};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

// ----------------------------------------------------------------------------------------------
// Readers.

/// A sandbox's running VMM, by its owner manifest.
#[derive(Debug)]
pub(crate) struct Vmm {
    pub backend_id: agentrun_identity::BackendId,
    pub pid: u32,
    pub manifest: OwnerManifest,
}

/// The running VMM of sandbox `id` on `node`: the newest generation's manifest under
/// `<system_dir>/vms` whose process runs. A pause and resume leaves older run directories.
pub(crate) fn vmm_of(node: &Node, id: &SandboxId) -> Result<Vmm, String> {
    let vms = node.configuration.node.system_dir.join("vms");
    let wanted = id.to_string();
    let mut best: Option<OwnerManifest> = None;
    for entry in std::fs::read_dir(&vms)
        .map_err(|e| format!("{}: {e}", vms.display()))?
        .flatten()
    {
        let Ok(bytes) = std::fs::read(entry.path().join(OWNER_MANIFEST_FILE)) else {
            continue;
        };
        let Ok(manifest) = OwnerManifest::decode(&bytes) else {
            continue;
        };
        if manifest.owner_lease.sandbox_id.to_string() != wanted
            || !std::path::Path::new(&format!("/proc/{}", manifest.pid)).exists()
        {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|kept| kept.owner_lease.generation < manifest.owner_lease.generation)
        {
            best = Some(manifest);
        }
    }
    let manifest = best.ok_or_else(|| {
        format!(
            "no owner manifest under {} names a running VMM of {wanted}",
            vms.display()
        )
    })?;
    Ok(Vmm {
        backend_id: manifest.backend_id,
        pid: manifest.pid,
        manifest,
    })
}

/// A `dev_t`'s major and minor numbers, split the kernel's way.
pub(crate) fn major_minor(dev: u64) -> (u64, u64) {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    (major, minor)
}

/// The file the VMM maps the guest's memory from: a booted guest's image or a layered guest's
/// base.
pub(crate) fn memory_base(vmm: &Vmm) -> Option<PathBuf> {
    match &vmm.manifest.memory {
        MemoryState::Booted {
            base: Some(base), ..
        } => Some(base.as_path().to_path_buf()),
        MemoryState::Layered { base, .. } => Some(base.as_path().to_path_buf()),
        _ => None,
    }
}

/// Whether process `pid` maps file `path`: a line of its maps names the file's device and
/// inode.
pub(crate) fn maps_file(pid: u32, path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let (major, minor) = major_minor(meta.dev());
    let device = format!("{major:02x}:{minor:02x}");
    let inode = meta.ino().to_string();
    std::fs::read_to_string(format!("/proc/{pid}/maps"))
        .unwrap_or_default()
        .lines()
        .any(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            fields.len() >= 5 && fields[3] == device && fields[4] == inode
        })
}

/// Runs `script` under the guest's shell: its exit code and standard output.
pub(crate) async fn sh(
    client: &Client,
    id: &SandboxId,
    script: &str,
) -> Result<(i64, String), String> {
    crate::steps::exec(client, id, &["/bin/sh", "-c", script]).await
}

/// Runs `script` under the guest's shell as user `user`.
pub(crate) async fn sh_as(
    client: &Client,
    id: &SandboxId,
    user: &str,
    script: &str,
) -> Result<(i64, String), String> {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let mut request = ExecRequest::new(["/bin/sh", "-c", script]);
    request.run_as = Some(RunAs::User {
        name: user.to_owned(),
    });
    let output = agent.run(&request).await.ctx("exec")?;
    Ok((
        output.exit_code,
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

/// Pauses the sandbox with `body`; answers its state.
pub(crate) async fn pause(client: &Client, id: &SandboxId, body: Value) -> Result<String, String> {
    let request: PauseRequest = model(body)?;
    match client.pause_sandbox(id, &request).await.ctx("pause")? {
        PauseOutcome::Paused(sandbox) => Ok(state(&sandbox)),
        PauseOutcome::Archiving(_) => Err("a local pause answered an archive".to_owned()),
    }
}

/// Pauses the sandbox with `body` and resumes it; it must run again.
pub(crate) async fn pause_resume(client: &Client, id: &SandboxId, mut body: Value) -> Outcome {
    // A tenant of a cell archives a pause that names no retention.
    if let Some(body) = body.as_object_mut() {
        body.entry("retention").or_insert(json!("node_local"));
    }
    let paused = pause(client, id, body).await?;
    ensure!(paused == "paused", "the pause answers `{paused}`");
    let resumed = client
        .resume_sandbox(id, &model::<ResumeRequest>(json!({}))?)
        .await
        .ctx("resume")?;
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    Ok(())
}

/// The node's real host.
pub(crate) fn real_host(node: &Node) -> Result<&RealHost, String> {
    match &node.host {
        Host::Real(host) => Ok(host),
        Host::Sim(_) => Err("the node runs over the simulated backend".to_owned()),
    }
}

/// Builds the test template's startup checkpoint on `node` at 1 vCPU and 512 MiB.
pub(crate) fn build_startup(node: &Node) -> Outcome {
    build_startup_at(node, 1, 512, Duration::from_secs(180))
}

/// Builds the test template's startup checkpoint on `node` at `vcpus` and `mem_mib`.
pub(crate) fn build_startup_at(node: &Node, vcpus: u32, mem_mib: u64, bound: Duration) -> Outcome {
    let built = crate::raw::call_within(
        node.api,
        "POST",
        &format!("/v1/templates/{TEMPLATE}/startup"),
        crate::node::ADMIN_TOKEN,
        &[],
        Some(&json!({"vcpus": vcpus, "mem_mib": mem_mib})),
        bound,
    )?;
    ensure!(
        built.status == 200 && built.body["built_at"].is_number(),
        "the startup build answered {} {}",
        built.status,
        built.body
    );
    Ok(())
}

/// A create of the test template's startup checkpoint that takes no stock.
pub(crate) fn startup_restore() -> Result<agentrun_sdk::models::CreateSandboxRequest, String> {
    model(json!({
        "source": {"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE},
        "delivery": {"warm": "never"}
    }))
}

// ----------------------------------------------------------------------------------------------
// further.09-startup-hinting

const SHED_STEPS: &str =
    "\n[template.startup_reclaim]\nsteps = [\"sync\", \"drop_caches\", \"compact_memory\"]\n";
const SHED_DONE: &str = "the backend shed the build's free pages";
const SHED_SHORT: &str = "the backend did not shed the build's free pages";
/// Fills a 96 MiB tmpfs with 64 MiB of random bytes; prints their MD5.
const PATTERN_WRITE: &str = "mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=96m tmpfs /mnt/mem) \
     && dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=64 2>/dev/null && md5sum /mnt/mem/pattern | cut -d' ' -f1";
const PATTERN_READ: &str = "md5sum /mnt/mem/pattern | cut -d' ' -f1";

/// The control log's shed lines: those that shed, those that ended short.
fn sheds(node: &Node) -> (usize, usize) {
    (
        node.log_lines("control", SHED_DONE).len(),
        node.log_lines("control", SHED_SHORT).len(),
    )
}

/// The node shed exactly one build: on Firecracker one hinting run that ended done; on Cloud
/// Hypervisor, which has no hinting, one wait for the VMM's memory to settle, which may end short.
fn one_shed(node: &Node) -> Outcome {
    let (done, short) = sheds(node);
    let held = if crate::real::backend() == Backend::Firecracker {
        done == 1 && short == 0
    } else {
        done + short == 1
    };
    ensure!(
        held,
        "the node shed {done} builds and ended {short} short, not one"
    );
    Ok(())
}

async fn pattern(client: &Client, id: &SandboxId, script: &str) -> Result<String, String> {
    let (code, out) = sh(client, id, script).await?;
    let sum = out.trim().to_owned();
    ensure!(
        code == 0 && sum.len() == 32,
        "the pattern answered {code}: {sum:?}"
    );
    Ok(sum)
}

pub fn startup_hinting() -> Outcome {
    crate::real::needs_real(
        "a shed runs a real guest's free page hinting or waits on a real VMM's memory",
    )?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = SHED_STEPS.to_owned();
    let mut node = Node::new(setup)?;
    node.start()?;
    build_startup(&node)?;
    one_shed(&node)?;
    let client = node.client()?;
    node.block_on(async {
        let mut ids = Vec::new();
        let mut sums = Vec::new();
        for _ in 0..2 {
            let id = id_of(
                &client
                    .create_sandbox(&startup_restore()?)
                    .await
                    .ctx("a startup restore")?,
            )?;
            let vmm = vmm_of(&node, &id)?;
            let image = memory_base(&vmm)
                .ok_or_else(|| format!("the restore maps no image: {:?}", vmm.manifest.memory))?;
            ensure!(
                maps_file(vmm.pid, &image),
                "the restored VMM does not map its image {}",
                image.display()
            );
            sums.push(pattern(&client, &id, PATTERN_WRITE).await?);
            ids.push(id);
        }
        pause_resume(&client, &ids[0], json!({})).await?;
        for (id, sum) in ids.iter().zip(&sums) {
            let again = pattern(&client, id, PATTERN_READ).await?;
            ensure!(
                &again == sum,
                "a restore's pattern reads {again}, not {sum}"
            );
        }
        Ok::<_, String>(())
    })?;
    one_shed(&node)?;
    drop(node);
    published_restore()
}

/// A node that only restores a published checkpoint never sheds; its restore maps memory a
/// block device serves.
fn published_restore() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: SHED_STEPS.to_owned(),
        ..CellSetup::default()
    })?;
    let (client, template) = crate::r2::prepare_startup(&cell, "base")?;
    let builder = (0..2)
        .find(|&at| sheds(&cell.nodes[at]) != (0, 0))
        .ok_or("neither node logged a shed of the build")?;
    one_shed(&cell.nodes[builder])?;
    let name = cell.nodes[builder].setup.name.clone();
    let answer = crate::rest::evacuate(&cell, &name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation of {name} is refused: {} {}",
        answer.status,
        answer.body
    );
    let other = 1 - builder;
    cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()},
                "delivery": {"warm": "never"}
            }))?)
            .await
            .ctx("a restore of the published checkpoint")?;
        let id = id_of(&created)?;
        let vmm = vmm_of(&cell.nodes[other], &id)?;
        ensure!(
            crate::paged::stands_on_device(&vmm.manifest.memory),
            "the restore's memory stands on no device the remote process serves: {:?}",
            vmm.manifest.memory
        );
        let sum = pattern(&client, &id, PATTERN_WRITE).await?;
        pause_resume(&client, &id, json!({})).await?;
        let again = pattern(&client, &id, PATTERN_READ).await?;
        ensure!(again == sum, "the pattern reads {again} after a pause, not {sum}");
        Ok::<_, String>(())
    })?;
    ensure!(
        sheds(&cell.nodes[other]) == (0, 0),
        "the node that only restored shed: {:?}",
        sheds(&cell.nodes[other])
    );
    one_shed(&cell.nodes[builder])
}

// ----------------------------------------------------------------------------------------------
// further.08-scratch-disks

/// A scratch disk of 1 GiB at `/scratch`.
pub(crate) fn scratch_mount_declaration() -> Value {
    json!({
        "name": "scratch",
        "guest_path": "/scratch",
        "source": {
            "kind": "ephemeral",
            "size_bytes": 1u64 << 30,
            "fs": "ext4",
            "owner": "nobody",
            "mode": 0o750
        },
        "snapshot_policy": "excluded"
    })
}

/// A boot of the test template with `mounts` through the node's own create route, as a cell asks
/// it: the record of an earlier public create gives its owner, shape and network.
pub(crate) fn boot_on_node(
    node: &Node,
    record: &Value,
    mounts: Value,
) -> Result<crate::raw::Answer, String> {
    let effective = &record["effective_network"];
    let body = json!({
        "request_id": serde_json::to_value(agentrun_identity::OperationId::new_create()).ctx("id")?,
        "expected_instance": record["owner"],
        "resources": record["resources"],
        "workload": {
            "tenant_id": record["tenant_id"],
            "effective_lifecycle": record["effective_lifecycle"],
            "network": {
                "egress_mode": effective["egress_mode"],
                "required_capabilities": effective["required_capabilities"],
                "adapter_profile_version": effective["adapter_profile_version"],
                "inspection": effective["inspection"],
                "policy": effective["policy"],
            },
            "class": record["class"],
            "limits": record["limits"],
            "labels": {},
            "start": {"kind": "boot_configured", "template_ref": TEMPLATE, "mounts": mounts},
            "budget_ms": 120_000,
            "remote_memory": ["device"],
            "rootfs": ["served", "assembled"],
            "archive_target": "none",
        },
    });
    // A body its own schema refuses is the harness's fault: the node's refusal of it would
    // prove nothing of what the create asks.
    crate::raw::conforms::<agentrun_internal_api::models::NodeCreateRequest>(
        &body,
        "the node create",
    )?;
    let token = node.control_token()?;
    crate::raw::call_within(
        node.api,
        "POST",
        "/internal/v1/sandboxes",
        &token,
        &[],
        Some(&body),
        Duration::from_secs(150),
    )
}

/// The node's record of a public create of the test template, which then ends: what
/// [`boot_on_node`] builds its create from.
pub(crate) fn sample_record(node: &Node, client: &Client) -> Result<Value, String> {
    let before = node.live_vmms();
    let id = node.block_on(async { id_of(&crate::steps::create_running(client).await?) })?;
    let record = node
        .sandbox_record(&id.to_string(), crate::node::TENANT)?
        .ok_or("the node answers no record of its create")?;
    node.block_on(async {
        let _ = client.delete_sandbox(&id).await;
    });
    crate::node::until("the sample's VMM ends", Duration::from_secs(30), || {
        node.live_vmms() == before
    })?;
    Ok(record)
}

/// Waits up to 15 s for `/scratch` to be mounted; answers its type and options.
async fn scratch_mounted(client: &Client, id: &SandboxId) -> Result<(String, String), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let (_, out) = sh(client, id, "grep ' /scratch ' /proc/mounts").await?;
        let fields: Vec<&str> = out.split_whitespace().collect();
        if fields.len() >= 4 {
            return Ok((fields[2].to_owned(), fields[3].to_owned()));
        }
        if Instant::now() > deadline {
            return Ok(("none".to_owned(), String::new()));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn expect_scratch(client: &Client, id: &SandboxId, faults: &mut Vec<String>) -> Outcome {
    let (kind, options) = scratch_mounted(client, id).await?;
    ensure!(kind == "ext4", "/scratch is `{kind}`, not ext4");
    if !options.split(',').any(|option| option == "noatime") {
        let (_, cmdline) = sh(
            client,
            id,
            "tr ' ' '\\n' </proc/cmdline | grep agentrun_disk_atime=; grep ' / ' /proc/mounts",
        )
        .await?;
        faults.push(format!(
            "/scratch is mounted {options}, without noatime; {}",
            cmdline.trim()
        ));
    }
    let (_, df) = sh(client, id, "df -k /scratch | tail -1").await?;
    let size: u64 = df
        .split_whitespace()
        .nth(1)
        .and_then(|kib| kib.parse().ok())
        .unwrap_or(0);
    ensure!(
        (900 * 1024..=1024 * 1024).contains(&size),
        "/scratch holds {size} KiB, not about 1 GiB: {df}"
    );
    Ok(())
}

async fn expect_fresh(client: &Client, id: &SandboxId, what: &str) -> Outcome {
    let (_, marker) = sh(client, id, "cat /scratch/marker 2>/dev/null || echo none").await?;
    ensure!(
        marker.trim() == "none",
        "{what}: the scratch disk holds `{}`",
        marker.trim()
    );
    let (_, owner) = sh(client, id, "stat -c '%U:%a' /scratch").await?;
    ensure!(
        owner.trim() == "nobody:750",
        "{what}: /scratch is `{}`, not nobody:750",
        owner.trim()
    );
    let (code, mine) = sh_as(
        client,
        id,
        "nobody",
        "echo mine > /scratch/probe && cat /scratch/probe && rm /scratch/probe",
    )
    .await?;
    ensure!(
        code == 0 && mine.trim() == "mine",
        "{what}: nobody cannot write the scratch disk: {code} {mine:?}"
    );
    Ok(())
}

async fn expect_kept(client: &Client, id: &SandboxId, what: &str) -> Outcome {
    let (_, marker) = sh(client, id, "cat /scratch/marker 2>/dev/null || echo none").await?;
    ensure!(
        marker.trim() == "kept",
        "{what}: the marker reads `{}`",
        marker.trim()
    );
    let (_, owner) = sh(client, id, "stat -c '%U:%a' /scratch").await?;
    ensure!(
        owner.trim() == "nobody:777",
        "{what}: /scratch is `{}`, not nobody:777",
        owner.trim()
    );
    Ok(())
}

async fn fork_one(client: &Client, id: &SandboxId) -> Result<Result<SandboxId, String>, String> {
    match client.fork_sandbox(id, &model(json!({"count": 1}))?).await {
        Ok(ForkOutcome::Forked(result)) => Ok(Ok(id_of(
            result
                .sandboxes
                .first()
                .ok_or("a fork of 1 made no child")?,
        )?)),
        Ok(other) => Err(format!("a standalone fork answered {other:?}")),
        Err(error) => Ok(Err(error.to_string())),
    }
}

pub fn scratch_disks() -> Outcome {
    crate::real::needs_real("a scratch disk is an ext4 image a real guest mounts")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut faults = Vec::new();
    // A create with a live filesystem and a scratch disk is refused, leaving no VMM.
    let with_live = node.block_on(async {
        client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE},
                "mounts": [scratch_mount_declaration()],
                "live_fs": {"delivery": "nfs", "capture": "detach_on_pause"}
            }))?)
            .await
            .map_err(|error| crate::steps::code_of(&error))
            .map(|_| ())
            .or_else(|code| if code == "invalid_request" { Ok(()) } else { Err(format!("a create with live_fs and a scratch disk answered {code}, not invalid_request")) })
    });
    if let Err(fault) = with_live {
        faults.push(fault);
    }
    ensure!(node.live_vmms() == 0, "the refused create left a VMM");
    node.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE},
                "mounts": [scratch_mount_declaration()]
            }))?)
            .await
            .ctx("a create with a scratch disk")?;
        let id = id_of(&created)?;
        // The base: read-only, sparse, 1 GiB.
        let data = node
            .configuration
            .node
            .data_dirs()
            .first()
            .cloned()
            .ok_or("the node names no data directory")?;
        let base = data.join("scratch-bases/ext4-1g.img");
        let meta = std::fs::metadata(&base).map_err(|e| format!("{}: {e}", base.display()))?;
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        ensure!(
            meta.permissions().mode() & 0o777 == 0o444,
            "the scratch base is mode {:o}",
            meta.permissions().mode() & 0o777
        );
        ensure!(
            meta.len() == 1 << 30,
            "the scratch base is {} bytes",
            meta.len()
        );
        ensure!(
            meta.blocks() * 512 < (1 << 30) / 4,
            "the scratch base allocates {} bytes: not sparse",
            meta.blocks() * 512
        );
        expect_scratch(&client, &id, &mut faults).await?;
        expect_fresh(&client, &id, "a fresh create").await?;
        let (code, _) = sh(
            &client,
            &id,
            "echo kept > /scratch/marker && chmod 0777 /scratch && sync",
        )
        .await?;
        ensure!(code == 0, "the marker write answered {code}");
        expect_kept(&client, &id, "after the write").await?;
        pause_resume(&client, &id, json!({})).await?;
        expect_kept(&client, &id, "after a local pause").await?;
        let child = fork_one(&client, &id)
            .await?
            .map_err(|e| format!("a fork: {e}"))?;
        let (kind, _) = scratch_mounted(&client, &child).await?;
        if kind == "ext4" {
            expect_fresh(&client, &child, "a fork child").await?;
        } else {
            faults.push(format!(
                "a fork child holds nothing mounted at /scratch / `{kind}`"
            ));
        }
        expect_kept(&client, &id, "the fork's parent").await?;
        // A process holding the disk refuses a capture, naming it.
        let (code, _) = sh(
            &client,
            &id,
            "setsid sh -c 'cd /scratch && exec sleep 600' >/dev/null 2>&1 & sleep 1",
        )
        .await?;
        ensure!(code == 0, "the holder answered {code}");
        match fork_one(&client, &id).await? {
            Err(text) if text.contains("sleep") => {}
            Err(text) => faults.push(format!(
                "a fork while sleep holds /scratch was refused without naming it: {text}"
            )),
            Ok(_) => faults.push("a fork while a process holds /scratch was taken".to_owned()),
        }
        sh(&client, &id, "pkill -x sleep; sleep 1").await?;
        fork_one(&client, &id)
            .await?
            .map_err(|e| format!("a fork after the holder ended: {e}"))?;
        // A pause to the disk alone: the root is kept, the scratch disk is new.
        let (code, _) = sh(&client, &id, "echo rooted > /root/disk-marker && sync").await?;
        ensure!(code == 0, "the root marker answered {code}");
        pause_resume(&client, &id, json!({"kind": "filesystem_only"})).await?;
        let (_, rooted) = sh(&client, &id, "cat /root/disk-marker").await?;
        ensure!(
            rooted.trim() == "rooted",
            "the root marker reads `{}`",
            rooted.trim()
        );
        let (kind, _) = scratch_mounted(&client, &id).await?;
        if kind == "ext4" {
            expect_fresh(&client, &id, "after a filesystem-only pause").await?;
        } else {
            faults.push(format!(
                "after a filesystem-only pause /scratch is `{kind}`"
            ));
        }
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// further.02-service-classes

/// The disk ceiling a create asks for: 2 MiB/s, whose full bucket and 5 s more are 70 MiB. The
/// guest's disk has about 125 MiB free.
const ASKED_CEILING: u64 = 2 << 20;
/// The class bucket the asked ceiling fills for.
const ASKED_BURST_SECS: u64 = 30;
/// A probe write with no ceiling, in MiB.
const PROBE_MIB: u64 = 120;
/// The best-effort class's disk rate and bucket on Firecracker.
const BE_RATE_MIB: u64 = 20;
const BE_BURST_SECS: u64 = 1;

async fn create_class(
    client: &Client,
    source: Value,
    class: &str,
    limits: Option<Value>,
) -> Result<SandboxId, String> {
    let mut request = json!({"source": source, "class": class, "delivery": {"warm": "never"}});
    if let Some(limits) = limits {
        request["limits"] = limits;
    }
    let created = client
        .create_sandbox(&model(request)?)
        .await
        .ctx("a create of the class")?;
    id_of(&created)
}

/// Polls `file` of the leaf every 250 ms up to 8 s until it reads `wanted`.
fn until_leaf(leaf: &std::path::Path, file: &str, wanted: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let read = std::fs::read_to_string(leaf.join(file)).unwrap_or_default();
        if read.trim() == wanted {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "{} reads `{}`, not {wanted}",
                leaf.join(file).display(),
                read.trim()
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The guest's reclaim age, in milliseconds: the DAMON admin context's minimum age where one
/// runs, else the reclaim module's.
async fn guest_age(client: &Client, id: &SandboxId) -> Result<Option<u64>, String> {
    let (_, out) = sh(
        client,
        id,
        "k=/sys/kernel/mm/damon/admin/kdamonds; \
         if [ \"$(cat $k/nr_kdamonds 2>/dev/null || echo 0)\" -ge 1 ]; then \
           echo admin $(cat $k/0/contexts/0/schemes/0/access_pattern/age/min); \
         else echo module $(cat /sys/module/damon_reclaim/parameters/min_age 2>/dev/null); fi",
    )
    .await?;
    let mut fields = out.split_whitespace();
    let kind = fields.next().unwrap_or_default();
    let value: Option<u64> = fields.next().and_then(|v| v.parse().ok());
    Ok(match kind {
        // Aggregation intervals of 100 ms.
        "admin" => value.map(|intervals| intervals * 100),
        // Microseconds.
        "module" => value.map(|us| us / 1000),
        _ => None,
    })
}

async fn expect_class(
    node: &Node,
    client: &Client,
    id: &SandboxId,
    class: &str,
    vcpus: u64,
    what: &str,
) -> Result<Vec<String>, String> {
    let mut faults = Vec::new();
    let vmm = vmm_of(node, id)?;
    let (oom_wanted, age_wanted) = if class == "best_effort" {
        ("900", 5_000)
    } else {
        ("500", 30_000)
    };
    let oom =
        std::fs::read_to_string(format!("/proc/{}/oom_score_adj", vmm.pid)).unwrap_or_default();
    if oom.trim() != oom_wanted {
        faults.push(format!(
            "{what}: the VMM's OOM score is {}, not {oom_wanted}",
            oom.trim()
        ));
    }
    let leaf = real_host(node)?.leaf(vmm.backend_id);
    let shares = if class == "best_effort" {
        until_leaf(&leaf, "cpu.idle", "1")
    } else {
        until_leaf(&leaf, "cpu.weight", &(100 * vcpus).to_string())
            .and_then(|()| until_leaf(&leaf, "cpu.idle", "0"))
    };
    if let Err(error) = shares {
        faults.push(format!("{what}: {error}"));
    }
    // A restored agent reads its hello again every 30 s.
    let deadline = Instant::now() + Duration::from_secs(80);
    loop {
        let age = guest_age(client, id).await?;
        if age == Some(age_wanted) {
            break;
        }
        if Instant::now() > deadline {
            faults.push(format!(
                "{what}: the guest's reclaim age is {age:?} ms, not {age_wanted}"
            ));
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Ok(faults)
}

/// Writes `mib` MiB with direct I/O; answers how long it took. A write that stops early (a full
/// disk) is an error: it would pass for a fast one.
async fn timed_write(client: &Client, id: &SandboxId, mib: u64) -> Result<Duration, String> {
    let start = Instant::now();
    let (code, out) = sh(
        client,
        id,
        &format!("dd if=/dev/zero of=/var/tmp/limit-probe bs=1M count={mib} oflag=direct 2>&1 && rm -f /var/tmp/limit-probe"),
    )
    .await?;
    ensure!(code == 0, "the probe write answered {code}: {out}");
    Ok(start.elapsed())
}

/// The write that probes a ceiling of `rate` MiB/s with a `burst` s bucket, in MiB. A bucket
/// starts full and an idle time fills it once, so one bucket of credit may pass at once: past
/// it 5 s of writes are left, and the floor `0.9 * (probe - rate * burst) / rate` is 4.5 s.
const fn ceiling_probe_mib(rate: u64, burst: u64) -> u64 {
    rate * (burst + 5)
}

/// Under a ceiling of `rate` MiB/s and a `burst` s bucket, [`ceiling_probe_mib`] MiB take at
/// least 4.5 s; with none, [`PROBE_MIB`] take less.
async fn expect_disk_ceiling(
    client: &Client,
    id: &SandboxId,
    ceiling: Option<(u64, u64)>,
    what: &str,
) -> Result<Option<String>, String> {
    let floor = Duration::from_millis(4_500);
    Ok(match ceiling {
        Some((rate, burst)) => {
            let probe = ceiling_probe_mib(rate, burst);
            let took = timed_write(client, id, probe).await?;
            (took < floor).then(|| {
                format!(
                    "{what}: {probe} MiB under a ceiling of {rate} MiB/s took {took:?}, under 4.5 s"
                )
            })
        }
        None => {
            let took = timed_write(client, id, PROBE_MIB).await?;
            (took >= floor)
                .then(|| format!("{what}: {PROBE_MIB} MiB with no ceiling took {took:?}"))
        }
    })
}

pub fn service_classes() -> Outcome {
    crate::real::needs_real(
        "a class's OOM score, CPU share and reclaim age are a real VMM's and a real guest's",
    )?;
    let firecracker = crate::real::backend() == Backend::Firecracker;
    let mut setup = NodeSetup::standalone("node-a");
    if firecracker {
        setup.extra = format!(
            "\n[classes.best_effort.limits]\ndisk_mib_per_sec = {BE_RATE_MIB}\nburst_secs = {BE_BURST_SECS}\n"
        );
    }
    let mut node = Node::new(setup)?;
    node.start()?;
    build_startup(&node)?;
    let client = node.client()?;
    let mut faults = Vec::new();
    node.block_on(async {
        let boot = json!({"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512});
        let restore = json!({"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE});
        let mut restored_be = None;
        for (start, source) in [("boot", &boot), ("restore", &restore)] {
            for class in ["latency_sensitive", "best_effort"] {
                let what = format!("{start} {class}");
                let id = create_class(&client, source.clone(), class, None).await?;
                faults.extend(expect_class(&node, &client, &id, class, 1, &what).await?);
                let ceiling =
                    (class == "best_effort" && firecracker).then_some((BE_RATE_MIB, BE_BURST_SECS));
                faults.extend(expect_disk_ceiling(&client, &id, ceiling, &what).await?);
                // A restored guest's reclaim would push out what the guest is about to read, so
                // it waits for new file pages. The probe above writes past the page cache.
                let runs = reclaims(&client, &id).await?;
                if runs != (start == "boot") {
                    faults.push(format!(
                        "{what}: whether the guest's reclaim runs is {runs}"
                    ));
                }
                if start == "restore" {
                    faults.extend(starts_reclaim(&client, &id, &what).await.err());
                }
                if start == "restore" && class == "best_effort" {
                    restored_be = Some(id);
                } else {
                    let _ = client.delete_sandbox(&id).await;
                }
            }
            // A ceiling the create asks for holds as well.
            let limits = json!({"disk": {"bytes_per_sec": ASKED_CEILING}});
            match create_class(&client, source.clone(), "latency_sensitive", Some(limits)).await {
                Ok(id) => {
                    faults.extend(
                        expect_disk_ceiling(
                            &client,
                            &id,
                            Some((ASKED_CEILING >> 20, ASKED_BURST_SECS)),
                            &format!("{start} with an asked ceiling"),
                        )
                        .await?,
                    );
                    let _ = client.delete_sandbox(&id).await;
                }
                Err(error) if !firecracker => {
                    eprintln!("{start}: an asked disk ceiling is refused here: {error}");
                }
                Err(error) => faults.push(format!(
                    "{start}: an asked disk ceiling is refused: {error}"
                )),
            }
        }
        let id = restored_be.ok_or("no restored best-effort sandbox")?;
        // A reclaim that finds nothing more stops by itself a minute later: the pause follows a
        // reading that says it runs.
        faults.extend((starts_reclaim(&client, &id, "before the pause").await).err());
        pause_resume(&client, &id, json!({})).await?;
        if !reclaims(&client, &id).await? {
            faults.push("resumed best_effort: the guest's reclaim no longer runs".to_owned());
        }
        let record = node
            .sandbox_record(&id.to_string(), crate::node::TENANT)?
            .ok_or("no record of the resumed sandbox")?;
        if record["class"] != json!("best_effort") {
            faults.push(format!("the resumed record's class is {}", record["class"]));
        }
        faults.extend(
            expect_class(&node, &client, &id, "best_effort", 1, "resumed best_effort").await?,
        );
        let ceiling = firecracker.then_some((BE_RATE_MIB, BE_BURST_SECS));
        faults.extend(expect_disk_ceiling(&client, &id, ceiling, "resumed best_effort").await?);
        Ok::<_, String>(())
    })?;
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
