//! R3, R4, the scenarios other pages name, the acceptance vectors and the further scenarios:
//! those that run here, and those that need a Linux/KVM host with the reason a mock would test
//! nothing of ours.

use std::time::Duration;

use agentrun_guest_wire::operations::HookPoint;
use agentrun_sdk::SnapshotOutcome;
use agentrun_sdk::models::{PauseRequest, ResumeRequest, SnapshotRequest};
use agentrun_vmm_simulated::Edge;
use serde_json::json;

use crate::cell::{Cell, CellSetup, OPERATOR_TOKEN};
use crate::ensure;
use crate::node::Node;
use crate::runner::{Outcome, Scenario};
use crate::steps::{
    Ctx, create_running, exec, id_of, model, resizable_request, state, until_state,
};

const SETTLE: Duration = Duration::from_secs(40);

/// Every scenario of this module.
pub fn catalog() -> Vec<Scenario> {
    let mut all = r3();
    all.extend(r4());
    all.extend(named());
    all.extend(vectors());
    all.extend(further());
    all
}

fn r3() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r3.migration.running",
            "R3",
            "A running sandbox moved off its node by an evacuation ends on exactly one node",
            migration_running,
        ),
        Scenario::run(
            "r3.migration.paused",
            "R3",
            "A paused sandbox moved off its node by an evacuation ends on exactly one node",
            migration_paused,
        ),
        Scenario::run(
            "r3.migration.interrupted-source",
            "R3",
            "A running migration whose source crashes at its held checkpoint ends on one node or rolls back",
            migration_interrupted,
        ),
        Scenario::run(
            "r3.evacuation",
            "R3",
            "A drained node empties within its deadline; failures are named",
            evacuation,
        ),
        Scenario::run(
            "r3.host-loss",
            "R3",
            "A withdrawn host's replicated sandboxes restore elsewhere; nothing restores for a silent node",
            host_loss,
        )
        .within(Duration::from_secs(300)),
        Scenario::linux(
            "r3.cloud-hypervisor-pvm",
            "R3",
            "The R1 scenarios each backend admits on Cloud Hypervisor and PVM",
            "the backends are real VMMs under KVM (and PVM's guest kernel); the simulated backend is neither",
        ),
    ]
}

fn r4() -> Vec<Scenario> {
    vec![
        Scenario::linux(
            "r4.windows-macos-android",
            "R4",
            "Each profile's admitted operations, and a refusal for each refused one",
            "Windows and macOS guests run on Cloud Hypervisor under KVM (macOS on Apple hardware) and Android on Firecracker, with their own agents in real guest images",
        ),
        Scenario::linux(
            "r4.desktops",
            "R4",
            "Native and browser RDP, accessibility, screen and pointer, revocation on close and fork",
            "RDP and accessibility are served by the desktop helpers inside Windows and macOS guests; the gateway alone is covered by its own tests",
        ),
        Scenario::linux(
            "r4.sentry",
            "R4",
            "The sentry's gate passes in full",
            "the sentry runs on Linux x86_64 with the address space switcher of the patched guest kernel",
        ),
        Scenario::linux(
            "r4.oci",
            "R4",
            "A containerd pod with the sentry's OCI runtime: create, start, exec, kill, delete, a console",
            "containerd and the sentry's OCI runtime run on a Linux host",
        ),
    ]
}

fn named() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "named.archived-filesystem-pause",
            "R2",
            "A filesystem-only pause archived through the cell, and its archived resume a cold boot",
            archived_filesystem_pause,
        ),
        Scenario::linux(
            "named.guest-self-check",
            "R1",
            "A guest writer's acknowledged values survive pauses, forks and handoffs (V22)",
            "the check reads a real guest's disk blocks and memory pages with direct I/O; the simulated backend has no guest memory or disk content",
        ),
        Scenario::linux(
            "named.rounds-differential",
            "R1",
            "A multi-queue local COW drive written while rounds harvest equals the guest's own log",
            "the writes come from a real guest through the VMM's multi-queue virtio-blk device, and rounds harvest the VMM's dirty pages",
        ),
        Scenario::run(
            "named.live-policy-update-refused",
            "R1",
            "A live network policy update on a node with no native network is refused before any side effect; the binding stands",
            live_policy_update_refused,
        ),
        Scenario::linux(
            "named.live-policy-update",
            "R1",
            "A live network policy update moves a running sandbox's egress to another policy without ending its flows",
            "the update stages and commits nf_tables elements and transfers an egress worker's served admission; the simulated backend runs no native network",
        ),
        Scenario::run(
            "named.contract-descriptions",
            "R1",
            "Every route of the node's public API answers what its description says",
            crate::r1::contract_public_routes,
        ),
        Scenario::linux(
            "named.shared-device-failure",
            "R2",
            "A memory device failing under its members ends them; a new restore starts another device (V20)",
            "memory devices are ublk devices of the remote process, Linux only",
        ),
        Scenario::run(
            "named.delayed-collector-delete",
            "R2",
            "A late delete of a stalled collector removes nothing republished (V19)",
            delayed_collector_delete,
        ),
    ]
}

fn vectors() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "v01.idempotency-and-restart",
            "R1",
            "Conflicting keys, a replay, 503 during inventory, the journal's answers after a restart",
            v01,
        ),
        Scenario::run(
            "v01.managed-late-requests",
            "R2",
            "A late managed create refused, a create interrupted in `creating` refused, a stale instance refused",
            v01_managed,
        ),
        Scenario::run(
            "v03.cancellation",
            "R1",
            "(a) to (c): a create cancelled before its delivery, at `creating` and after `ready`",
            v03,
        ),
        Scenario::run(
            "v03.take-disconnect",
            "R2",
            "(d), (e): a take whose caller leaves before and after the take's commit",
            v03_take,
        ),
        Scenario::run(
            "v04.source-loss",
            "R1",
            "Source loss between selection and retention: retryable `artifact_unavailable`",
            v04,
        ),
        Scenario::linux(
            "v05.partial-writes",
            "R1",
            "Partial writes, explicit zeros and interrupted seals of the COW disk",
            "the writes and the crash come from a guest through the VMM's virtio-blk device into the COW engine, and (e) needs a full filesystem under the payload write",
        ),
        Scenario::linux(
            "v06.dirty-record",
            "R1",
            "Concurrent producers on a dirty record",
            "the dirty record is the VMM's, marked by a 4-queue drive of a running guest",
        ),
        Scenario::run(
            "v07.reconcile-twice",
            "R1",
            "A reconcile called twice in one process keeps one catalog",
            v07,
        ),
        Scenario::linux(
            "v08.relief-across-filesystems",
            "R1",
            "Relief and placement across several filesystems",
            "three separate ext4 filesystems, one filled to 0.96; the harness shares the Mac's one disk",
        ),
        Scenario::linux(
            "v09.late-harvest",
            "R1",
            "A late harvest answer after a timeout",
            "dirty-page rounds are Firecracker's, stopped with SIGSTOP in its harvest",
        ),
        Scenario::linux(
            "v10a.flush-memory-fails",
            "R1",
            "A pause of a device-served guest whose FlushMemory fails seals without a read record",
            "a device-served guest reads its memory through the remote process's ublk device",
        ),
        Scenario::run(
            "v10b.after-restore-hook-fails",
            "R1",
            "A snapshot whose `after_restore` hook exits non-zero keeps its 200; the failure is reported",
            v10b,
        ),
        Scenario::run(
            "v10c.seal-preparation-fails",
            "R1",
            "A refused node database write fails the snapshot's operation; the sandbox runs on",
            v10c,
        ),
        Scenario::run(
            "v11.encode-divergence",
            "R2",
            "Cross-store encode divergence with retry chain B",
            v11,
        ),
        Scenario::run(
            "v12.metadata-mismatch",
            "R2",
            "Planned versus captured metadata mismatch refuses the encode",
            v12,
        ),
        Scenario::linux(
            "v13.recorder-network",
            "R2",
            "Recorder network effects and failed cleanup",
            "the recorder's connections go through the egress workers and nf_tables of a native network",
        ),
        Scenario::run(
            "v14.offer-cleanup",
            "R2",
            "An old offer's late decline frees nothing; the new offer is redeemed",
            v14,
        ),
        Scenario::run(
            "v15.missing-publication-intent",
            "R2",
            "A snapshot with `publish: true` crashed after its seal is published by the admin worker",
            v15,
        ),
        Scenario::run(
            "v16.replica-commit-after-release",
            "R3",
            "A replica commit delayed past an acknowledged release",
            v16,
        )
        .within(Duration::from_secs(360)),
        Scenario::run(
            "v17.pause-during-partition",
            "R2",
            "A pause during a partition is never reaped (the full eviction window only with AGENTRUN_ACCEPTANCE_LONG)",
            v17,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "v18.unknown-transfer-commit",
            "R3",
            "An unknown transfer commit, and a late target execution",
            v18,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "v21.physical-release",
            "R1",
            "A kill answers its final record at the `ended` commit; the charge stays until the VMM's exit",
            v21,
        ),
        Scenario::run(
            "v23.lost-archive-commit",
            "R2",
            "A lost archive commit reply is sent again and replayed",
            v23,
        ),
        Scenario::run(
            "v24.resume-during-archive-commit",
            "R2",
            "A resume while an archive commit is in flight",
            v24,
        ),
    ]
}

fn further() -> Vec<Scenario> {
    vec![
        Scenario::linux(
            "further.01-disk-pressure-bands",
            "R1",
            "Disk pressure bands with ballast",
            "the watermarks are fractions of a filesystem of its own filled with ballast (a loop device); the harness shares the Mac's one disk",
        ),
        Scenario::linux(
            "further.02-service-classes",
            "R1",
            "Service classes: OOM scores, cpu.weight, cpu.idle, DAMON",
            "cgroup v2, OOM scores and DAMON are Linux kernel interfaces of real VMM processes",
        ),
        Scenario::linux(
            "further.03-guest-health",
            "R1",
            "Guest health and diagnostics",
            "the agent's cgroup, OOM kills and the guard thread are inside a real Linux guest",
        ),
        Scenario::linux(
            "further.04-capture-trims",
            "R1",
            "Capture trims",
            "trims give back a real guest's freed memory and disk blocks",
        ),
        Scenario::linux(
            "further.05-hydration",
            "R2",
            "Hydration survives restarts and origin loss",
            "fills are served through the remote process's ublk devices",
        ),
        Scenario::linux(
            "further.06-mark-epoch-retirement",
            "R1",
            "Mark epoch retirement",
            "marks are nf_tables and socket marks of the native network",
        ),
        Scenario::linux(
            "further.07-paged-checkpoints",
            "R2",
            "Paged checkpoints and chains",
            "paged restores are served by userfaultfd pagers and ublk devices",
        ),
        Scenario::linux(
            "further.08-scratch-disks",
            "R1",
            "Scratch disks",
            "the base is an ext4 image mounted by a real guest",
        ),
        Scenario::linux(
            "further.09-startup-hinting",
            "R2",
            "Startup hinting run",
            "the hinting run records a real guest's first reads and free page hints",
        ),
        Scenario::linux(
            "further.10-live-mounts",
            "R2",
            "Live mounts",
            "NFSv3 from the gateway and rclone, mounted inside a real guest",
        ),
        Scenario::linux(
            "further.11-overlay-templates",
            "R2",
            "Overlay templates and published layers",
            "EROFS overlays are mounted by the guest kernel, and a publication from a sandbox cuts the guest's real ext4 disk with its filesystems frozen and builds the next version's writable disk with `mkfs.ext4` from a tar stream (e2fsprogs 1.47.1 or later): the simulated backend keeps no guest disk and macOS has no `mkfs.ext4`",
        ),
        Scenario::linux(
            "further.12-oci-images",
            "R2",
            "OCI and application images boot with their entrypoint",
            "the entrypoint runs in a real guest booted from the converted image",
        ),
        Scenario::run(
            "further.13-template-registration",
            "R2",
            "Template registration and hot distribution",
            template_registration,
        ),
        Scenario::linux(
            "further.14-stopped-remote-process",
            "R2",
            "A stopped remote process",
            "creates wait on the remote process's devices, Linux only",
        ),
        Scenario::linux(
            "further.15-virtio-fs",
            "R2",
            "The virtio-fs lifecycle without DAX",
            "vhost-user-fs and virtiofsd under a real VMM",
        ),
        Scenario::run(
            "further.16-closure-export-import",
            "R2",
            "Closure export and import between peers with a local restore",
            closure_export_import,
        ),
    ]
}

fn cell(nodes: usize, replicas: usize) -> Result<Cell, String> {
    Cell::new(&CellSetup {
        nodes,
        replicas,
        ..CellSetup::default()
    })
}

/// Starts an evacuation of `node` through replica 0's operator route, after the operator's
/// drain closed the node's admission.
fn evacuate(cell: &Cell, node: &str, deadline_secs: u64) -> Result<crate::raw::Answer, String> {
    let held = cell
        .nodes
        .iter()
        .find(|n| n.setup.name == node)
        .ok_or_else(|| format!("no node {node}"))?;
    let drained = crate::raw::call(
        held.api,
        "POST",
        "/v1/drain",
        crate::node::ADMIN_TOKEN,
        &[],
        None,
    )?;
    if drained.status >= 300 {
        return Err(format!(
            "the operator's drain of {node} is refused: {} {}",
            drained.status, drained.body
        ));
    }
    crate::raw::call(
        cell.replicas[0].address,
        "POST",
        "/internal/v1/evacuations",
        OPERATOR_TOKEN,
        &[],
        Some(&json!({"node_id": node, "deadline_secs": deadline_secs})),
    )
}

/// The node of the cell that runs a VMM, by index.
fn busy_node(cell: &Cell) -> Option<usize> {
    cell.nodes.iter().position(|node| node.live_vmms() > 0)
}

/// The node of the cell whose engine holds `id`'s row and has not ended it, by index. Over a
/// real backend, whose engines run in the nodes' own processes, the node whose control API
/// answers the sandbox's record in a state other than `ended`.
fn owner_node(cell: &Cell, id: &agentrun_sdk::SandboxId) -> Option<usize> {
    if crate::real::is_real() {
        let text = id.to_string();
        let path = format!(
            "/internal/v1/sandboxes/{text}?tenant_id={}",
            text.split('-').nth(1).unwrap_or_default()
        );
        return cell.nodes.iter().position(|node| {
            let token = format!("{}-control-token-0123456789", node.setup.name);
            crate::raw::call(node.api, "GET", &path, &token, &[], None).is_ok_and(|answer| {
                // The node's record names an ended row `terminal_local`.
                answer.status == 200
                    && answer.body["state"]
                        .as_str()
                        .is_some_and(|state| state != "terminal_local")
            })
        });
    }
    cell.nodes.iter().position(|node| {
        node.control().is_ok_and(|control| {
            control
                .engine()
                .get(*id)
                .is_ok_and(|view| view.state().short_name() != "ended")
        })
    })
}

fn migration_running() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let source = busy_node(&cell).ok_or("no node runs the sandbox")?;
    let answer = evacuate(&cell, &cell.nodes[source].setup.name, 60)?;
    ensure!(
        answer.status < 300,
        "the evacuation is refused: {} {}",
        answer.status,
        answer.body
    );
    // Never two runs: the source's held VM ends only once the commit is decided.
    let mut most = 0;
    crate::node::until("the source empties and the target runs", SETTLE, || {
        most = most.max(cell.live_vmms());
        cell.nodes[source].live_vmms() == 0 && cell.live_vmms() == 1
    })?;
    ensure!(most <= 1, "{most} VMMs ran the sandbox at once");
    cell.block_on(async {
        until_state(&client, &id, &["running"], SETTLE).await?;
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the moved guest's exec answered {code}");
        Ok(())
    })
}

fn migration_paused() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        client
            .pause_sandbox(&id, &PauseRequest::default())
            .await
            .ctx("pause")?;
        Ok::<_, String>(id)
    })?;
    let source = owner_node(&cell, &id).ok_or("no node holds the paused sandbox")?;
    let answer = evacuate(&cell, &cell.nodes[source].setup.name, 60)?;
    ensure!(
        answer.status < 300,
        "the evacuation is refused: {} {}",
        answer.status,
        answer.body
    );
    crate::node::until("the source lets the paused sandbox go", SETTLE, || {
        owner_node(&cell, &id).is_some_and(|owner| owner != source)
    })?;
    cell.block_on(async {
        let moved = until_state(&client, &id, &["paused", "running"], SETTLE)
            .await?
            .ok_or("the moved sandbox is gone")?;
        let resumed = client
            .resume_sandbox(&id, &ResumeRequest::default())
            .await
            .ctx("resume after the move")?;
        ensure!(
            state(&resumed) == "running",
            "the moved sandbox resumes to `{}` (was `{}`)",
            state(&resumed),
            state(&moved)
        );
        Ok(())
    })
}

fn migration_interrupted() -> Outcome {
    let mut cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let source = busy_node(&cell).ok_or("no node runs the sandbox")?;
    let held = cell.nodes[source]
        .host
        .break_at("checkpoint_held", Edge::Return, None);
    let answer = evacuate(&cell, &cell.nodes[source].setup.name, 60)?;
    ensure!(
        answer.status < 300,
        "the evacuation is refused: {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        held.wait_held(SETTLE),
        "the migration never held the source's VM"
    );
    cell.nodes[source].restart()?;
    cell.block_on(async {
        until_state(&client, &id, &["running", "paused"], SETTLE).await?;
        Ok::<_, String>(())
    })?;
    ensure!(
        cell.live_vmms() <= 1,
        "{} VMMs run the sandbox after the interrupted move",
        cell.live_vmms()
    );
    Ok(())
}

fn evacuation() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    cell.block_on(async {
        for _ in 0..2 {
            create_running(&client).await?;
        }
        Ok::<_, String>(())
    })?;
    let source = busy_node(&cell).ok_or("no node runs a sandbox")?;
    let answer = evacuate(&cell, &cell.nodes[source].setup.name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation is refused: {} {}",
        answer.status,
        answer.body
    );
    crate::node::until(
        "the drained node empties within its deadline",
        Duration::from_secs(35),
        || cell.nodes[source].live_vmms() == 0,
    )
}

/// A cell whose tenant's policy protects every sandbox by replicas.
fn protected_cell(nodes: usize) -> Result<Cell, String> {
    Cell::new(&CellSetup {
        nodes,
        replicas: 1,
        tenant: "replica_period_secs = 30".to_owned(),
        ..CellSetup::default()
    })
}

fn host_loss() -> Outcome {
    let mut cell = protected_cell(2)?;
    let client = cell.client(0)?;
    let created = cell.block_on(create_running(&client))?;
    ensure!(
        created.survives_node_failure,
        "a sandbox of a tenant whose policy sets a replica period does not survive a node failure"
    );
    let id = id_of(&created)?;
    let source = busy_node(&cell).ok_or("no node runs the sandbox")?;
    // A round commits the sandbox's replica before the host is lost.
    let replicated = Duration::from_secs(75);
    crate::node::until("a replica round commits", replicated, || {
        cell.block_on(replica_of(&cell, &id)).is_some()
    })?;
    cell.nodes[source].stop();
    for backend in cell.nodes[source].host.live() {
        cell.nodes[source].host.crash(backend);
    }
    // A node that is only silent: nothing restores.
    std::thread::sleep(Duration::from_secs(12));
    ensure!(
        cell.live_vmms() == 0,
        "a replica restored for a node that is only silent"
    );
    // The operator retires the incarnation: the replica restores elsewhere.
    cell.retire(source)?;
    cell.block_on(async {
        until_state(&client, &id, &["running"], Duration::from_secs(90)).await?;
        Ok::<_, String>(())
    })?;
    ensure!(
        cell.live_vmms() == 1,
        "{} VMMs run after the recovery",
        cell.live_vmms()
    );
    Ok(())
}

/// The replica the anchor of `id` holds, as the store answers it.
async fn replica_of(cell: &Cell, id: &agentrun_sdk::SandboxId) -> Option<serde_json::Value> {
    let anchor = cell.anchor(&id.to_string()).ok()?;
    let replica = anchor.get("replica")?.clone();
    (!replica.is_null()).then_some(replica)
}

fn live_policy_update_refused() -> Outcome {
    let mut node = Node::standalone("node-a")?;
    let client = node.client()?;
    let id = node.block_on(async {
        let created = client
            .create_sandbox(&crate::steps::boot_request()?)
            .await
            .ctx("create")?;
        id_of(&created)
    })?;
    let path = format!("/v1/sandboxes/{id}/network-policy");
    let token = crate::node::TENANT_TOKEN;
    let update = json!({"expected_revision": 1, "policy": {"restrictions": []}});
    let unkeyed = crate::raw::call(node.api, "PUT", &path, token, &[], Some(&update))?;
    ensure!(
        unkeyed.status == 400,
        "an update with no key answers {} {}",
        unkeyed.status,
        unkeyed.body
    );
    let key = [("idempotency-key", "policy-key-1")];
    let refused = crate::raw::call(node.api, "PUT", &path, token, &key, Some(&update))?;
    ensure!(
        refused.status == 400 && refused.code() == "unsupported_combination",
        "an update on a node with no native network answers {} {}",
        refused.status,
        refused.body
    );
    let binding = crate::raw::call(node.api, "GET", &path, token, &[], None)?;
    ensure!(
        binding.status == 200
            && binding.body["recorded_revision"] == json!(1)
            && binding.body["phase"] == json!("applied"),
        "the binding reads {} {}",
        binding.status,
        binding.body
    );
    node.stop();
    Ok(())
}

fn delayed_collector_delete() -> Outcome {
    Err("harness: needs two collectors with a stalled delete and a node's republication of the same object; the collectors and the publication path are not composed in this harness yet".to_owned())
}

fn v01() -> Outcome {
    let mut node = Node::standalone("node-a")?;
    let client = node.client()?;
    let id = node.block_on(async {
        let created = client
            .create_sandbox(&resizable_request()?)
            .await
            .ctx("create")?;
        id_of(&created)
    })?;
    let path = format!("/v1/sandboxes/{id}:resize");
    let token = crate::node::TENANT_TOKEN;
    let four = json!({"vcpus": 4});
    let two = json!({"vcpus": 2});
    let key = [("idempotency-key", "retry-key-1")];
    let first = crate::raw::call(node.api, "POST", &path, token, &key, Some(&four))?;
    ensure!(
        first.status == 200,
        "(a) answers {} {}",
        first.status,
        first.body
    );
    ensure!(
        first.body["vcpus"] == json!(4),
        "(a) runs {} vCPUs",
        first.body["vcpus"]
    );
    let conflict = crate::raw::call(node.api, "POST", &path, token, &key, Some(&two))?;
    ensure!(
        conflict.status == 409 && conflict.code() == "idempotency_conflict",
        "(b) answers {} {}",
        conflict.status,
        conflict.body
    );
    let replay = crate::raw::call(
        node.api,
        "POST",
        &path,
        token,
        &[
            key[0],
            ("x-request-id", "0190f000-aaaa-7bbb-8ccc-0dddeeeefff1"),
        ],
        Some(&four),
    )?;
    ensure!(
        replay.status == 200,
        "(c) answers {} {}",
        replay.status,
        replay.body
    );
    ensure!(
        replay.header("idempotency-replayed") == Some("true"),
        "(c) is not marked replayed: {:?}",
        replay.headers
    );
    // (d) A restart; during inventory every route answers 503 with `Retry-After: 1`.
    let adoption = node.host.break_at("adopt", Edge::Entry, None);
    node.crash();
    let api = node.api;
    let starting = std::thread::spawn(move || {
        adoption.wait_held(Duration::from_secs(30)).then(|| {
            let answer = crate::raw::call(api, "GET", "/v1/sandboxes", token, &[], None);
            adoption.release();
            answer
        })
    });
    node.start_control()?;
    let during = starting
        .join()
        .map_err(|_| "the inventory probe panicked".to_owned())?
        .ok_or("the restart never adopted the VM")??;
    ensure!(
        during.status == 503,
        "during inventory a route answers {} {}",
        during.status,
        during.body
    );
    ensure!(
        during.header("retry-after") == Some("1"),
        "during inventory `Retry-After` is {:?}",
        during.header("retry-after")
    );
    let replay = crate::raw::call(node.api, "POST", &path, token, &key, Some(&four))?;
    ensure!(
        replay.status == 200 && replay.header("idempotency-replayed") == Some("true"),
        "(c) after the restart answers {} {:?}",
        replay.status,
        replay.headers
    );
    let conflict = crate::raw::call(node.api, "POST", &path, token, &key, Some(&two))?;
    ensure!(
        conflict.status == 409,
        "(b) after the restart answers {} {}",
        conflict.status,
        conflict.body
    );
    Ok(())
}

fn v01_managed() -> Outcome {
    Err("harness: (e) to (g) are node control verbs a cell sends (a late `not_after`, a redelivered create, a stale instance); this harness drives them only through the API servers, which never send them".to_owned())
}

/// The scheduler's client of a cell node's placement service, over the cell's mutual TLS.
async fn placement_client(
    cell: &Cell,
    at: usize,
) -> Result<
    agentrun_cp_placement::client::NodeClient<agentrun_tls::GrpcChannel<tonic::body::Body>>,
    String,
> {
    use agentrun_cp_placement::client::{NodeClient, NodeDialer, NodeTarget, TlsDialer};
    let node = &cell.nodes[at];
    let engine = node.control()?.engine().clone();
    let key = agentrun_scheduling::NodeKey::new(
        engine.identity().node_id().clone(),
        engine.identity().instance(),
    );
    let fact = node
        .control()?
        .fact_addr()
        .ok_or("the node serves no facts")?;
    let identity = cell.identity("api-0")?;
    let dialer = TlsDialer::new(agentrun_tls::PooledConnector::new(
        identity,
        agentrun_tls::ConnectorSettings::default(),
    ));
    let target = NodeTarget {
        key: key.clone(),
        address: format!("127.0.0.1:{}", fact.port()),
    };
    let service = dialer
        .dial(&target)
        .await
        .ctx("dial the node's placement service")?;
    NodeClient::new(
        key,
        service,
        Some(&format!("{}-control-token-0123456789", node.setup.name)),
        Duration::from_secs(10),
    )
    .ctx("a placement client")
}

/// A direct create of the test template, as an API server builds it.
fn try_create(
    cell: &Cell,
    at: usize,
    operation: agentrun_identity::OperationId,
) -> Result<agentrun_placement_wire::placement::v1::TryCreateRequest, String> {
    use agentrun_fact_wire::node::v1 as facts;
    let engine = cell.nodes[at].control()?.engine().clone();
    let tenant = cell.tenant.ok_or("no tenant")?;
    let workload = json!({
        "tenant_id": tenant.as_str(),
        "start": {"kind": "boot_configured", "template_ref": crate::node::TEMPLATE},
        "budget_ms": 20_000,
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    });
    let entry = |name: &str, quantity: u64| facts::ResourceEntry {
        name: name.to_owned(),
        quantity,
    };
    Ok(agentrun_placement_wire::placement::v1::TryCreateRequest {
        version: None,
        operation_id: operation.to_string(),
        node_id: engine.identity().node_id().to_string(),
        instance_uid: engine.identity().instance().to_string(),
        generation: 1,
        not_after_unix_ms: 0,
        domain_id: "default".to_owned(),
        resource_request: Some(facts::ResourceVector {
            entries: vec![
                entry("disk", 1_024 << 20),
                entry("memory", 512 << 20),
                entry("sandbox", 1),
                entry("vcpu", 1_000),
            ],
        }),
        // Canonical JSON: the map's keys are sorted, nothing insignificant is written.
        workload: serde_json::to_vec(&workload).ctx("the workload")?,
        meanings: Vec::new(),
        constraints: None,
        scheduler_instance_id: agentrun_identity::SchedulerInstanceId::new_v7().to_string(),
        budget_ms: 20_000,
    })
}

fn outcome_name(reply: &agentrun_placement_wire::placement::v1::CreateReply) -> String {
    use agentrun_placement_wire::placement::v1::create_reply::Outcome;
    match &reply.outcome {
        Some(Outcome::Creating(_)) => "creating".to_owned(),
        Some(Outcome::Ready(_)) => "ready".to_owned(),
        Some(Outcome::Failed(failed)) => format!("failed {failed:?}"),
        Some(Outcome::Rejected(rejected)) => format!("rejected {rejected:?}"),
        Some(other) => format!("{other:?}"),
        None => "none".to_owned(),
    }
}

fn v03() -> Outcome {
    use agentrun_cp_placement::client::{CallOutcome, CancelAnswer};
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin: false,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    let client = cell.block_on(placement_client(&cell, 0))?;
    // (a) A cancel before the delivery is recorded; the create it names is refused.
    let early = agentrun_identity::OperationId::new_create();
    let answer = cell
        .block_on(client.cancel_create(early, tenant))
        .ctx("(a) the cancel")?;
    ensure!(
        matches!(answer, CancelAnswer::Ended),
        "(a) the cancel answers {answer:?}"
    );
    let delivered = cell.block_on(client.try_create(try_create(&cell, 0, early)?));
    ensure!(
        matches!(&delivered, CallOutcome::Answered(_)),
        "(a) the create after its cancel answered {delivered:?}"
    );
    // The admitting transaction reads the cancel record: the create ends and writes nothing.
    let settled = cell.block_on(async {
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            let reply = client.query_operation(early).await.ctx("(a) query")?;
            let name = reply
                .as_ref()
                .map_or_else(|| "unknown".to_owned(), outcome_name);
            if name != "creating" {
                return Ok::<_, String>(name);
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "(a) the cancelled create stays `creating`"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })?;
    ensure!(
        settled != "ready",
        "(a) a create its cancel came before became ready"
    );
    ensure!(
        cell.live_vmms() == 0,
        "(a) the cancelled create started a VM"
    );
    // (b) A cancel while the create stands at `creating`: it ends, and its VM is killed.
    let held = cell.nodes[0].host.break_at("create", Edge::Entry, None);
    let middle = agentrun_identity::OperationId::new_create();
    let first = cell.block_on(client.try_create(try_create(&cell, 0, middle)?));
    ensure!(
        matches!(&first, CallOutcome::Answered(reply) if outcome_name(reply) == "creating"),
        "(b) the create answers {first:?}"
    );
    ensure!(
        held.wait_held(SETTLE),
        "(b) the create never reached the driver"
    );
    let cancelled = cell.block_on(async {
        let cancelling = client.cancel_create(middle, tenant);
        tokio::pin!(cancelling);
        // The create stands at the driver while the cancel is recorded; then it goes on.
        let early_answer = tokio::time::timeout(Duration::from_millis(500), &mut cancelling).await;
        held.release();
        match early_answer {
            Ok(answer) => answer,
            Err(_) => cancelling.await,
        }
    });
    let cancelled = cancelled.ctx("(b) the cancel")?;
    ensure!(
        matches!(cancelled, CancelAnswer::Ended),
        "(b) the cancel answers {cancelled:?}"
    );
    crate::node::until("(b) the cancelled create's VM is killed", SETTLE, || {
        cell.live_vmms() == 0
    })?;
    // (c) A cancel after the create is ready is too late: the sandbox stays.
    let late = agentrun_identity::OperationId::new_create();
    cell.block_on(client.try_create(try_create(&cell, 0, late)?));
    cell.block_on(async {
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            let reply = client.query_operation(late).await.ctx("(c) query")?;
            if reply
                .as_ref()
                .is_some_and(|reply| outcome_name(reply) == "ready")
            {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "(c) the create is not ready: {reply:?}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let answer = client
            .cancel_create(late, tenant)
            .await
            .ctx("(c) the cancel")?;
        ensure!(
            matches!(answer, CancelAnswer::Ready),
            "(c) a late cancel answers {answer:?}"
        );
        Ok::<_, String>(())
    })?;
    ensure!(cell.live_vmms() == 1, "(c) the ready sandbox did not stay");
    Ok(())
}

fn v03_take() -> Outcome {
    Err("harness: a take's caller leaving before and after take step 7 is an API server's caller; the cell's warm takes must work first, and the breakpoints at take steps 4 and 7 stand between commits".to_owned())
}

fn v04() -> Outcome {
    Err("harness: the eviction must land between a restore's plan and its lease, where no driver call or guest request stands; the simulated checkpoint has no flat memory image for the disk guard to evict".to_owned())
}

fn v07() -> Outcome {
    Err("harness: the image directories of a memory layer chain are written by captures of real guest memory; the simulated backend writes a placeholder, so no catalog of chains forms".to_owned())
}

fn v10b() -> Outcome {
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    node.workload
        .controls
        .failing_hooks
        .lock()
        .push(HookPoint::AfterRestore);
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let answer = client
            .snapshot_sandbox(&id, &model::<SnapshotRequest>(json!({}))?)
            .await
            .ctx("a snapshot whose after_restore hook fails")?;
        ensure!(
            matches!(answer, SnapshotOutcome::Sealed(_)),
            "the snapshot is not sealed"
        );
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}`",
            state(&read)
        );
        let ran = node.workload.controls.hooks_run.lock().clone();
        ensure!(
            ran.contains(&HookPoint::AfterRestore),
            "the source never ran its after_restore hook: {ran:?}"
        );
        Ok(())
    })
}

fn v10c() -> Outcome {
    Err("harness: a test double that refuses one node database write is a seam of the node store the daemon does not expose; the store runs in the control process".to_owned())
}

/// V11: chain A selected and its artifact install failed once (the row stays `selected`); the
/// retry installs A and writes no object of a chain B. Variant 1, a crash before the select:
/// B is encoded, selected and installed. Variant 2, an artifact row that holds a planted chain
/// C: C is repaired to A and the repairs rise by one.
fn v11() -> Outcome {
    use agentrun_publication::selected::Settled;

    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let owing =
        || -> Result<(agentrun_identity::SandboxId, agentrun_identity::ArtifactId), String> {
            let id = node.block_on(async {
                let created = crate::steps::create_running(&client).await?;
                let id = crate::steps::id_of(&created)?;
                crate::r2::pause(&client, &id, json!({})).await?;
                Ok::<_, String>(id)
            })?;
            let sandbox =
                agentrun_identity::SandboxId::parse(&id.to_string()).map_err(|e| e.to_string())?;
            let engine = node.control()?.engine();
            let artifact = engine
                .get(sandbox)
                .map_err(|e| e.to_string())?
                .checkpoint()
                .ok_or("a paused sandbox names its checkpoint")?;
            engine
                .owe_memory_encode(artifact, sandbox, agentrun_node_store::EncodeOwner::Pause)
                .map_err(|e| e.to_string())?;
            Ok((sandbox, artifact))
        };
    let engine = node.control()?.engine().clone();

    // The artifact install failed once: the row stays selected with A.
    let (sandbox, artifact) = owing()?;
    let a = crate::r2::seeded_chain(artifact, 0xa)?;
    let b = crate::r2::seeded_chain(artifact, 0xb)?;
    crate::r2::crashed_state(&engine, artifact, &a, false)?;
    let settled = engine
        .settle_memory_encode(artifact, move || Ok(b))
        .map_err(|e| e.to_string())?;
    ensure!(
        matches!(settled, Settled::Installed { encoded: false, .. }),
        "the retry encoded: {settled:?}"
    );
    ensure!(
        engine
            .installed_memory_chain(artifact)
            .map_err(|e| e.to_string())?
            == Some(a.identity())
            && engine.sandbox_memory_chain(sandbox) == Some(a.identity()),
        "the end state is not artifact A, sandbox A"
    );

    // Variant 1: a crash before the select leaves the row pending; B is installed.
    let (sandbox, artifact) = owing()?;
    let b = crate::r2::seeded_chain(artifact, 0xb)?;
    let expected = b.identity();
    engine
        .settle_memory_encode(artifact, move || Ok(b))
        .map_err(|e| e.to_string())?;
    ensure!(
        engine
            .installed_memory_chain(artifact)
            .map_err(|e| e.to_string())?
            == Some(expected)
            && engine.sandbox_memory_chain(sandbox) == Some(expected),
        "variant 1: B is not installed"
    );

    // Variant 2: a planted chain C is repaired to A.
    let (_, artifact) = owing()?;
    let a = crate::r2::seeded_chain(artifact, 0xa)?;
    let c = crate::r2::seeded_chain(artifact, 0xc)?;
    crate::r2::crashed_state(&engine, artifact, &c, true)?;
    let reset = agentrun_node::EncodeRecord::pending();
    engine
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            if let Some(mut row) = txn.memory_encode(&artifact)? {
                row.body = agentrun_node_store::BodyCodec::json("memory_encodes", &reset)?;
                txn.put_memory_encode(&row)?;
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    let before = agentrun_publication::ENCODE_METRICS.repairs_total.value();
    let expected = a.identity();
    let settled = engine
        .settle_memory_encode(artifact, move || Ok(a))
        .map_err(|e| e.to_string())?;
    ensure!(
        matches!(settled, Settled::Installed { repairs: 1, .. }),
        "variant 2: {settled:?}"
    );
    ensure!(
        engine
            .installed_memory_chain(artifact)
            .map_err(|e| e.to_string())?
            == Some(expected),
        "variant 2: C is not repaired to A"
    );
    ensure!(
        agentrun_publication::ENCODE_METRICS.repairs_total.value() == before + 1,
        "variant 2: the repairs did not rise by one"
    );
    Ok(())
}

fn v12() -> Outcome {
    Err("harness: (a) to (d) change a publication's files between its steps inside the remote process, and (e) is Firecracker's full snapshot mode".to_owned())
}

fn v14() -> Outcome {
    Err("harness: offers are placement-channel messages; driving an expired offer, a late decline and a redeem needs a placement client of the harness".to_owned())
}

fn v15() -> Outcome {
    let mut cell = cell(1, 1)?;
    let client = cell.client(0)?;
    let artifact = cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        match client
            .snapshot_sandbox(&id, &model::<SnapshotRequest>(json!({"publish": true}))?)
            .await
            .ctx("a published snapshot")?
        {
            SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
            SnapshotOutcome::Accepted(operation) => {
                let done = client
                    .wait_operation(&operation.operation_id, Duration::from_millis(200), SETTLE)
                    .await
                    .ctx("wait for the snapshot")?;
                let value = serde_json::to_value(&done).ctx("operation")?;
                value["result"]["artifact_id"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("the snapshot names no artifact: {value}"))
            }
        }
    })?;
    cell.nodes[0].restart()?;
    cell.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let snapshot = client
                .get_snapshot(&artifact)
                .await
                .ctx("get the snapshot")?;
            let value = serde_json::to_value(snapshot.state).ctx("state")?;
            if value == json!("ready") {
                return Ok(());
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "the published snapshot is {value}, not ready"
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
}

/// The stage of `id`'s replica on node `index`, as its row records it.
fn replica_stage(cell: &Cell, index: usize, id: &agentrun_sdk::SandboxId) -> Option<String> {
    let control = cell.nodes[index].control().ok()?;
    let sandbox = agentrun_identity::SandboxId::parse(&id.to_string()).ok()?;
    let row = control
        .engine()
        .store()
        .node()
        .read(|view| view.replica(&sandbox))
        .ok()??;
    let body: serde_json::Value = row.body.decode("replicas").ok()?;
    body["stage"].as_str().map(str::to_owned)
}

fn v16() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        links: true,
        tenant: "replica_period_secs = 30".to_owned(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let created = cell.block_on(create_running(&client))?;
    ensure!(
        created.survives_node_failure,
        "a sandbox of a tenant whose policy sets a replica period is not protected, so no replica commit exists"
    );
    let id = id_of(&created)?;
    // A round's commit is held on the node's path to the cell: the round is published, and the
    // commit the next pass sends waits on the link. (The simulated guest reads no CPU time, so
    // only its first round is busy: that round is the one delayed.)
    let started = std::time::Instant::now();
    while replica_stage(&cell, 0, &id).as_deref() != Some("committing") {
        ensure!(
            started.elapsed() < Duration::from_secs(120),
            "no round reaches its commit"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let delay = Duration::from_secs(45);
    cell.links[0].to_cell.delay(delay);
    let delayed_at = std::time::Instant::now();
    cell.block_on(async {
        client.delete_sandbox(&id).await.ctx("the kill")?;
        Ok::<_, String>(())
    })?;
    // While the commit has no decoded answer, the release is not sent: the row stays.
    while delayed_at.elapsed() + Duration::from_secs(3) < delay {
        ensure!(
            replica_stage(&cell, 0, &id).is_some(),
            "the replica was released while its commit had no answer"
        );
        std::thread::sleep(Duration::from_secs(1));
    }
    crate::node::until(
        "the commit is answered and the release sent",
        Duration::from_secs(90),
        || replica_stage(&cell, 0, &id).is_none(),
    )?;
    let anchor = cell
        .anchor(&id.to_string())
        .unwrap_or(serde_json::Value::Null);
    ensure!(
        anchor.get("replica").is_none_or(serde_json::Value::is_null),
        "an anchor names a replica of the ended run: {anchor}"
    );
    Ok(())
}

fn v17() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        links: true,
        api_server: "evict_after_secs = 600\nlost_declare_after_secs = 3".to_owned(),
        admin_flags: vec!["--evict-after-secs".to_owned(), "600".to_owned()],
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let id = cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": crate::node::TEMPLATE},
                "lifecycle": {"ttl_secs": 3, "on_expiry": "pause"}
            }))?)
            .await
            .ctx("create with a pausing deadline")?;
        id_of(&created)
    })?;
    // `tc` cuts the node from its cell; its own sweep pauses the sandbox at the deadline.
    cell.links[0].cut();
    let engine = cell.nodes[0].control()?.engine().clone();
    crate::node::until(
        "the node pauses the sandbox at its deadline",
        SETTLE,
        || {
            engine
                .get(id)
                .is_ok_and(|view| view.state().short_name() == "paused")
        },
    )?;
    let during = cell.block_on(client.get_sandbox(&id));
    match &during {
        Err(error) if crate::steps::code_of(error) == "owner_unavailable" => {}
        other => {
            return Err(format!(
                "while the owner is cut off a read answers {other:?}, not 503 owner_unavailable"
            ));
        }
    }
    // The cut lasts past the eviction delay (at least 600 s) and the deadline's bucket, with a
    // fresh unreachable probe: only where `AGENTRUN_ACCEPTANCE_LONG` asks for it; otherwise the
    // cut lasts 40 s and the scenario checks that contact returns to a paused sandbox.
    let cut_for = if std::env::var_os("AGENTRUN_ACCEPTANCE_LONG").is_some() {
        Duration::from_secs(600 + 60 + 30)
    } else {
        Duration::from_secs(40)
    };
    std::thread::sleep(cut_for);
    cell.links[0].restore();
    cell.block_on(async {
        let read = until_state(&client, &id, &["paused"], SETTLE)
            .await?
            .ok_or("the paused sandbox was reaped: a tombstone answers gone")?;
        ensure!(
            state(&read) == "paused",
            "after contact returns the sandbox is `{}`",
            state(&read)
        );
        Ok(())
    })
}

fn v18() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 1,
        links: true,
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let source = busy_node(&cell).ok_or("no node runs the sandbox")?;
    let target = (source + 1) % 3;
    let next = (source + 2) % 3;
    // The source stops at its held capture; meanwhile its answers from the cell are dropped.
    let held = cell.nodes[source]
        .host
        .break_at("checkpoint_held", Edge::Return, None);
    // Target B fails its restore after the commit.
    cell.nodes[target]
        .host
        .sim()?
        .inject(agentrun_vmm_simulated::Fault::SpawnFails);
    let answer = cell.migrate(&id.to_string(), &cell.nodes[target].setup.name, "m-1")?;
    ensure!(
        answer.status < 300,
        "a running migration is refused: {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        held.wait_held(SETTLE),
        "the migration never held the source's VM"
    );
    cell.links[source].to_cell.drop_answers(true);
    held.release();
    // The commit applies; its answer is lost, and the source sends it again every second.
    crate::node::until("the commit applies", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["tenancy"] != serde_json::json!("0"))
    })?;
    ensure!(
        cell.nodes[source].live_vmms() == 1,
        "the source's held VM ended before a decoded answer"
    );
    std::thread::sleep(Duration::from_secs(3));
    ensure!(
        cell.nodes[source].live_vmms() == 1,
        "the source ran on or ended without the store's answer"
    );
    cell.links[source].to_cell.drop_answers(false);
    // Target B fails and is reverted; the next candidate (the source's own) restores at
    // tenancy 2, and B holds no run of the sandbox.
    cell.block_on(async {
        until_state(&client, &id, &["running"], Duration::from_secs(90)).await?;
        Ok::<_, String>(())
    })?;
    crate::node::until("one run of the sandbox", SETTLE, || cell.live_vmms() == 1)?;
    ensure!(
        cell.nodes[target].live_vmms() == 0,
        "the reverted target runs the sandbox"
    );
    ensure!(
        cell.nodes[next].live_vmms() == 1,
        "the next candidate does not run the sandbox"
    );
    let anchor = cell.anchor(&id.to_string())?;
    ensure!(
        anchor["tenancy"] == serde_json::json!("2"),
        "the sandbox runs at tenancy {} after the revert, not 2",
        anchor["tenancy"]
    );
    Ok(())
}

fn v21() -> Outcome {
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    let vmm = *node.host.live().first().ok_or("no VMM runs the sandbox")?;
    // The VMM is held in I/O at the kill: it outlives its SIGKILL until the test lets it exit.
    node.host
        .sim()?
        .inject_for(vmm, agentrun_vmm_simulated::Fault::KillSurvives);
    let answered = node.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), client.delete_sandbox(&id)).await
    });
    let ended = match answered {
        Ok(Ok(ended)) => ended,
        Ok(Err(error)) => {
            node.host.crash(vmm);
            return Err(format!("the kill failed: {error}"));
        }
        Err(_) => {
            node.host.crash(vmm);
            return Err("the kill does not answer while the VMM outlives its SIGKILL".to_owned());
        }
    };
    ensure!(
        state(&ended) == "killing",
        "the kill answers `{}`",
        state(&ended)
    );
    ensure!(
        node.host.live().contains(&vmm),
        "the held VMM exited before the check"
    );
    let (committed, exiting_zero) = node_view(&node)?;
    ensure!(
        committed > 0 || !exiting_zero,
        "the charge went back before the VMM's exit"
    );
    node.host.crash(vmm);
    crate::node::until("the charge goes back after the exit", SETTLE, || {
        node_view(&node).is_ok_and(|(committed, exiting_zero)| committed == 0 && exiting_zero)
    })
}

/// The ledger's committed sandboxes and what waits for an exit.
fn node_view(node: &Node) -> Result<(u64, bool), String> {
    let control = node.control()?;
    let view = control.engine().ledger_view();
    Ok((view.committed.sandboxes(), view.exiting.is_zero()))
}

const COMMIT_PATH: &str = "/internal/v1/archives:commit";
const ABANDON_PATH: &str = "/internal/v1/archives:abandon";

/// A cell of one node whose links can drop the store's answers.
fn linked_cell() -> Result<Cell, String> {
    Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        links: true,
        ..CellSetup::default()
    })
}

/// The node state of `id` on node 0.
fn node_state(cell: &Cell, id: &agentrun_sdk::SandboxId) -> String {
    cell.nodes[0]
        .control()
        .ok()
        .and_then(|control| control.engine().get(*id).ok())
        .map_or_else(
            || "none".to_owned(),
            |view| view.state().short_name().to_owned(),
        )
}

/// Creates a sandbox and pauses it archived; answers once the node holds its archive at the
/// commit (`archiving`), before the next archive pass sends it.
fn archive_until_committing(cell: &Cell) -> Result<agentrun_sdk::SandboxId, String> {
    let client = cell.client(0)?;
    let id = cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        client
            .pause_sandbox(
                &id,
                &model::<PauseRequest>(json!({"retention": "archived"}))?,
            )
            .await
            .ctx("an archived pause")?;
        Ok::<_, String>(id)
    })?;
    let deadline = std::time::Instant::now() + SETTLE;
    loop {
        let state = node_state(cell, &id);
        if state == "archiving" {
            return Ok(id);
        }
        if std::time::Instant::now() > deadline {
            return Err(format!(
                "the archive never reaches its commit (the node holds it `{state}`)"
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn v23() -> Outcome {
    let cell = linked_cell()?;
    let client = cell.client(0)?;
    let id = archive_until_committing(&cell)?;
    // The commit goes out and the store applies it; its answer is lost.
    let link = &cell.links[0].to_cell;
    link.drop_answers(true);
    crate::node::until("the store commits the archive", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["state"] == json!("archived"))
    })
    .map_err(|why| format!("{why}: {:?}", cell.anchor(&id.to_string())))?;
    let anchor = cell.anchor(&id.to_string())?;
    // The node stays `archiving` and sends the commit again, 2 s and then 4 s apart.
    crate::node::until("the commit is sent three times", SETTLE, || {
        link.dropped_requests(COMMIT_PATH).len() >= 3
    })?;
    ensure!(
        node_state(&cell, &id) == "archiving",
        "the node read a lost answer as one: it holds the sandbox `{}`",
        node_state(&cell, &id)
    );
    let commits = link.dropped_requests(COMMIT_PATH);
    let gaps: Vec<Duration> = commits
        .windows(2)
        .map(|pair| pair[1].0.saturating_duration_since(pair[0].0))
        .collect();
    ensure!(
        gaps.iter().all(|gap| *gap >= Duration::from_millis(1_900)),
        "the commit was sent again without its backoff: {gaps:?}"
    );
    ensure!(
        gaps.len() < 2 || gaps[1] >= gaps[0],
        "the backoff does not grow: {gaps:?}"
    );
    let first = &commits[0].1;
    ensure!(
        commits
            .iter()
            .all(|(_, commit)| commit["archive_attempt_id"] == first["archive_attempt_id"]),
        "a commit sent again names another attempt"
    );
    link.drop_answers(false);
    // The commit sent again is a replay: `committed`, and the anchor is not written again.
    crate::node::until("the node ends its row", SETTLE, || {
        node_state(&cell, &id) == "ended"
    })?;
    let after = cell.anchor(&id.to_string())?;
    ensure!(
        after == anchor,
        "the replayed commit wrote the anchor again: {anchor} then {after}"
    );
    // A stale task's abandon of the committed attempt answers `committed`.
    let abandon = json!({
        "caller": {
            "node_id": cell.nodes[0].setup.name,
            "instance_uid": cell.instance_uid(0),
        },
        "abandon": {
            "sandbox_id": first["sandbox_id"],
            "artifact_id": first["artifact"]["artifact_id"],
            "tenancy": first["tenancy"],
            "archive_attempt_id": first["archive_attempt_id"],
            "commit_not_after": first["commit_not_after"],
        }
    });
    let answer = cell.store_call("POST", "/internal/v1/archives/abandonments", &abandon)?;
    ensure!(
        answer.status < 300 && answer.body["outcome"] == json!("committed"),
        "the stale abandon answers {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        cell.anchor(&id.to_string())? == anchor,
        "the stale abandon changed the anchor"
    );
    cell.block_on(async {
        let archived = crate::steps::until_archived(&client, &id, SETTLE).await?;
        ensure!(
            state(&archived) == "paused",
            "the archived sandbox is `{}`",
            state(&archived)
        );
        Ok(())
    })
}

fn v24() -> Outcome {
    v24_committed()?;
    v24_not_committed()
}

/// (a) The store committed and its answer was lost: the node's own abandon answers
/// `committed`, so the node commits locally and the resume takes the archived path.
fn v24_committed() -> Outcome {
    let cell = linked_cell()?;
    let client = cell.client(0)?;
    let id = archive_until_committing(&cell)?;
    let link = &cell.links[0].to_cell;
    link.drop_answers(true);
    crate::node::until("the store commits the archive", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["state"] == json!("archived"))
    })?;
    // A resume while the answers are lost: the node asks the abandon itself and has no
    // decoded answer, so it runs nothing.
    let early = cell.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(60),
            client.resume_sandbox(&id, &ResumeRequest::default()),
        )
        .await
    });
    ensure!(
        cell.live_vmms() == 0,
        "the sandbox runs while its archive is committed: {early:?}"
    );
    crate::node::until("the node asks the abandon itself", SETTLE, || {
        !link.dropped_requests(ABANDON_PATH).is_empty()
    })?;
    ensure!(
        cell.live_vmms() == 0,
        "the sandbox runs beside an archived anchor"
    );
    link.drop_answers(false);
    // The abandon answers `committed`: the node commits locally, and the resume restores it
    // through the anchor.
    let resumed = cell.block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        loop {
            match client.resume_sandbox(&id, &ResumeRequest::default()).await {
                Ok(resumed) => return Ok(resumed),
                Err(error) if std::time::Instant::now() < deadline => {
                    tracing_note(&format!("a resume is answered {}", code_of_error(&error)));
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(error) => return Err(format!("the resume never succeeds: {error}")),
            }
        }
    })?;
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    let anchor = cell.anchor(&id.to_string())?;
    ensure!(
        anchor["tenancy"] != json!("0"),
        "the resume did not take the archived path: the anchor is {anchor}"
    );
    crate::node::until("one run of the sandbox", SETTLE, || cell.live_vmms() == 1)
}

/// (b) The store never saw the commit: the node's own abandon answers `abandoned`, and the
/// node resumes the sandbox locally at the same tenancy.
fn v24_not_committed() -> Outcome {
    let cell = linked_cell()?;
    let client = cell.client(0)?;
    let id = archive_until_committing(&cell)?;
    // The commit never reaches the store.
    cell.links[0].to_cell.cut();
    std::thread::sleep(Duration::from_secs(2));
    ensure!(
        node_state(&cell, &id) == "archiving",
        "the node left its commit: `{}`",
        node_state(&cell, &id)
    );
    // While the store is out of reach the resume is answered retryably and runs nothing.
    let early = cell.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(60),
            client.resume_sandbox(&id, &ResumeRequest::default()),
        )
        .await
    });
    ensure!(
        !matches!(early, Ok(Ok(_))),
        "the resume ran the sandbox with its commit unsettled"
    );
    ensure!(cell.live_vmms() == 0, "the sandbox runs unsettled");
    cell.links[0].to_cell.restore();
    let resumed = cell.block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        loop {
            match client.resume_sandbox(&id, &ResumeRequest::default()).await {
                Ok(resumed) => return Ok(resumed),
                Err(error) if std::time::Instant::now() < deadline => {
                    tracing_note(&format!("a resume is answered {}", code_of_error(&error)));
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(error) => return Err(format!("the resume never succeeds: {error}")),
            }
        }
    })?;
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    // The store never committed: no anchor was written, or none that says archived.
    if let Ok(anchor) = cell.anchor(&id.to_string()) {
        ensure!(
            anchor["state"] != json!("archived"),
            "the local resume runs beside an archived anchor: {anchor}"
        );
    }
    ensure!(
        node_state(&cell, &id) == "running",
        "the node holds the sandbox `{}`",
        node_state(&cell, &id)
    );
    crate::node::until("one run of the sandbox", SETTLE, || cell.live_vmms() == 1)
}

fn archived_filesystem_pause() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        client
            .pause_sandbox(
                &id,
                &model::<PauseRequest>(
                    json!({"kind": "filesystem_only", "retention": "archived"}),
                )?,
            )
            .await
            .ctx("an archived filesystem-only pause")?;
        let archived = crate::steps::until_archived(&client, &id, SETTLE).await?;
        let shape = serde_json::to_value(&archived).ctx("encode the record")?;
        ensure!(
            shape["resume_mode"] == json!("cold_boot"),
            "the archived sandbox resumes by {}",
            shape["resume_mode"]
        );
        let resumed = client
            .resume_sandbox(&id, &ResumeRequest::default())
            .await
            .ctx("the archived resume")?;
        ensure!(
            state(&resumed) == "running",
            "the archived resume answers `{}`",
            state(&resumed)
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the booted guest's exec answered {code}");
        Ok(())
    })
}

fn code_of_error(error: &agentrun_sdk::Error) -> String {
    crate::steps::code_of(error)
}

fn tracing_note(line: &str) {
    if std::env::var_os("AGENTRUN_ACCEPTANCE_VERBOSE").is_some() {
        eprintln!("{line}");
    }
}

fn template_registration() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    // The manifest's digest is SHA-256 over its canonical JSON, `{"kind":"acceptance"}`; the
    // root is the copy of an object the tool uploaded, each copy a UUIDv7.
    let manifest_digest = "sha256:f18908d9247d01a71c0f42aee6c7fddbfbdac607ccb23c219169a1bd9f11e011";
    let root = format!("sha256:{}", "ab".repeat(32));
    let copy = "0190f000aaaa7bbb8ccc000000000001";
    let registration: agentrun_sdk::models::TemplateRegistration = model(json!({
        "backend": "simulated",
        "manifest_digest": manifest_digest,
        "manifest": {"kind": "acceptance"},
        "origin": "origin-a",
        "root": {"name": root, "copy": copy},
        "copies": [{"name": root, "copy": copy}]
    }))?;
    let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
    let name = agentrun_sdk::TemplateName::new(tenant, "python").ctx("template name")?;
    cell.block_on(async {
        let first = client
            .register_template(&name, &registration)
            .await
            .ctx("register version 1")?;
        let again = client
            .register_template(&name, &registration)
            .await
            .ctx("register the identical manifest again")?;
        ensure!(
            !again.created,
            "an identical manifest registered a second version"
        );
        ensure!(
            first.version.version == again.version.version,
            "an identical manifest answered another version"
        );
        let other = cell.client_with(0, crate::cell::GLOBEX_TOKEN)?;
        match other.get_template(&name, None).await {
            Err(error) if crate::steps::code_of(&error) == "not_found" => Ok(()),
            other => Err(format!("another tenant reads the template: {other:?}")),
        }
    })
}

fn closure_export_import() -> Outcome {
    Err("harness: peer exports travel over the remote processes' peer transport between two nodes; the harness does not run remote processes yet".to_owned())
}
