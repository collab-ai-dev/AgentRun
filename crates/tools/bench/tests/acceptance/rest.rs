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
            "r3.evacuation.full-targets",
            "R3",
            "A drained node empties into nodes that sold 95 % of their memory; no guest is stopped for a node that then refuses it",
            crate::fullmoves::full_targets,
        )
        .within(Duration::from_secs(480)),
        Scenario::run(
            "r3.host-loss",
            "R3",
            "A withdrawn host's replicated sandboxes restore elsewhere; nothing restores for a silent node",
            host_loss,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "r3.protected-guests",
            "R3",
            "A node full of busy guests that are protected keeps the replica of each within its period",
            crate::protection::busy_guests,
        )
        .within(crate::protection::bound()),
        Scenario::after(
            "r3.cloud-hypervisor",
            "R3",
            "The R1 scenarios that Cloud Hypervisor admits",
            cloud_hypervisor,
        ),
        Scenario::after(
            "r3.pvm",
            "R3",
            "The R1 scenarios on a PVM host, and the drills that only such a host runs",
            pvm,
        ),
    ]
}

fn r4() -> Vec<Scenario> {
    vec![
        Scenario::linux(
            "r4.windows-macos-android",
            "R4",
            "Each profile's admitted operations, and a refusal for each refused one",
            "Windows and macOS guests run on Cloud Hypervisor under KVM with their own agents in real guest images; Android on Firecracker is judged by the drills android and cell-android of scripts/regression.sh, which need an Android kernel and image",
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
        Scenario::run(
            "named.guest-self-check",
            "R1",
            "A guest writer's acknowledged values survive pauses, forks and handoffs (V22)",
            crate::selfcheck::guest_self_check,
        )
        .within(Duration::from_secs(1800)),
        Scenario::run(
            "named.rounds-differential",
            "R1",
            "A multi-queue local COW drive written while rounds harvest equals the guest's own log",
            rounds_differential,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "named.rounds-differential.restored",
            "R1",
            "The rounds differential of a guest restored from a published checkpoint",
            rounds_differential_restored,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "named.rounds-differential.restored-here",
            "R1",
            "The rounds differential of a guest restored on the node that published its checkpoint",
            rounds_differential_restored_here,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "named.live-policy-update-refused",
            "R1",
            "A live network policy update on a node with no native network is refused before any side effect; the binding stands",
            live_policy_update_refused,
        ),
        Scenario::run(
            "named.live-policy-update",
            "R1",
            "A live network policy update moves a running sandbox's egress to another policy without ending its flows",
            crate::isolation::live_policy_update,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "named.contract-descriptions",
            "R1",
            "Every route of the node's public API answers what its description says",
            crate::r1::contract_public_routes,
        ),
        Scenario::run(
            "named.shared-device-failure",
            "R2",
            "A memory device failing under its members ends them; a new restore starts another device (V20)",
            crate::devicelost::shared_device_failure,
        )
        .within(Duration::from_secs(600)),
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
        Scenario::run(
            "v05.partial-writes",
            "R1",
            "Partial writes, explicit zeros and interrupted seals of the COW disk",
            crate::partial::partial_writes,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "v06.dirty-record",
            "R1",
            "Concurrent producers on a dirty record",
            crate::dirty::dirty_record,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "v07.reconcile-twice",
            "R1",
            "A reconcile called twice in one process keeps one catalog",
            v07,
        ),
        Scenario::run(
            "v08.relief-across-filesystems",
            "R1",
            "Relief and placement across several filesystems",
            crate::pressure::relief_across_filesystems,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "v09.late-harvest",
            "R1",
            "A late harvest answer after a timeout",
            crate::dirty::late_harvest,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "v10a.flush-memory-fails",
            "R1",
            "A pause of a device-served guest whose FlushMemory fails seals without a read record",
            crate::readrecord::flush_memory_fails,
        )
        .within(Duration::from_secs(900)),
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
        Scenario::run(
            "v13.recorder-network",
            "R2",
            "A startup build's recorder speaks through the build's network, and a killed node keeps no guest of the build",
            crate::recorded::recorder_network,
        )
        .within(Duration::from_secs(600)),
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
        Scenario::run(
            "further.01-disk-pressure-bands",
            "R1",
            "Disk pressure bands with ballast",
            crate::pressure::disk_pressure_bands,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.02-service-classes",
            "R1",
            "Service classes: OOM scores, cpu.weight, cpu.idle, DAMON",
            crate::further::service_classes,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.03-guest-health",
            "R1",
            "Guest health and diagnostics",
            crate::health::guest_health,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.04-capture-trims",
            "R1",
            "Capture trims",
            crate::trims::capture_trims,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.33-served-disk-growth",
            "R2",
            "What a guest on a served disk writes and deletes between two captures is in neither",
            crate::trims::served_disk_growth,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            "further.05-hydration",
            "R2",
            "Hydration survives restarts and origin loss",
            crate::r2::hydration_survives,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.06-mark-epoch-retirement",
            "R1",
            "Mark epoch retirement",
            crate::epoch::mark_epoch_retirement,
        )
        .within(Duration::from_secs(1500)),
        Scenario::run(
            "further.07-paged-checkpoints",
            "R2",
            "Paged checkpoints and chains",
            crate::paged::paged_checkpoints,
        )
        .within(Duration::from_secs(1800)),
        Scenario::run(
            "further.08-scratch-disks",
            "R1",
            "Scratch disks",
            crate::further::scratch_disks,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.20-disk-versions",
            "R1",
            "Versions of a running data disk, and disks that begin as one",
            crate::diskversions::disk_versions,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.21-disk-versions-of-two-disks",
            "R1",
            "Versions that hold the root, two disks at one instant, and a disk whose older versions went",
            crate::diskversions::disk_versions_of_two_disks,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.22-writes-through-a-remote-outage",
            "R2",
            "Guests write and read with direct I/O while the remote process is killed, then stopped",
            crate::outage::writes_through_an_outage,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.09-startup-hinting",
            "R2",
            "Startup hinting run",
            crate::further::startup_hinting,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.10-live-mounts",
            "R2",
            "Live mounts",
            crate::livemounts::live_mounts,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.11-overlay-templates",
            "R2",
            "Overlay templates and published layers",
            crate::overlays::overlay_templates,
        )
        .within(Duration::from_secs(2400)),
        Scenario::run(
            "further.12-oci-images",
            "R2",
            "OCI and application images boot with their entrypoint",
            crate::appimages::oci_images,
        )
        .within(Duration::from_secs(2400)),
        Scenario::run(
            "further.13-template-registration",
            "R2",
            "Template registration and hot distribution",
            template_registration,
        ),
        Scenario::run(
            "further.14-stopped-remote-process",
            "R2",
            "A stopped remote process",
            crate::stopped::stopped_remote_process,
        )
        .within(Duration::from_secs(1200)),
        Scenario::run(
            "further.15-virtio-fs",
            "R2",
            "The virtio-fs lifecycle without DAX",
            crate::virtiofs::virtio_fs,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.16-closure-export-import",
            "R2",
            "Closure export and import between peers with a local restore",
            closure_export_import,
        ),
        Scenario::run(
            "further.17-port-stream-ends",
            "R2",
            "A port stream ends as soon as the guest's service answers and closes, and a client that half-closes after its request still reads the answer",
            crate::ports::a_port_stream_ends_when_the_guest_service_closes,
        ),
        Scenario::run(
            "further.18-silent-port-stream",
            "R2",
            "A port stream whose caller vouches for it outlives the node's bound of a silent one (15 minutes against 610 s only with AGENTRUN_ACCEPTANCE_LONG)",
            crate::ports::a_silent_port_stream_lives_while_its_caller_vouches,
        )
        .within(Duration::from_secs(1_200)),
        Scenario::run(
            "further.19-port-stream-over-a-pause",
            "R2",
            "A pause ends an open port stream at its client, and the next stream wakes the sandbox and reaches the same program",
            crate::ports::a_port_stream_after_a_pause_finds_the_same_program,
        ),
        Scenario::run(
            "further.23-hooks-that-abort",
            "R1",
            "A pause that the guest's hook refuses or outlasts leaves the sandbox running, and a resume that it refuses leaves it paused",
            crate::hooks::hooks_that_abort,
        ),
        Scenario::run(
            "further.24-streams-over-checkpoints",
            "R1",
            "Open port and command streams live through two snapshots and a fork, and the child takes new ones",
            crate::ports::open_streams_live_through_checkpoints,
        ),
        Scenario::run(
            "further.26-hooks-over-http",
            "R1",
            "A hook that is a request to the guest's own service stops a pause while nothing hears it, and a resume does not wait for an asynchronous hook",
            crate::hooks::hooks_over_http,
        ),
        Scenario::run(
            "further.27-starts-that-fail",
            "R1",
            "A create answers what its application or its guest failed with: an application that ends or is never ready, a VMM that dies, a guest that stands still",
            crate::starts::starts_that_fail,
        ),
        Scenario::run(
            "further.28-held-stream-and-idle-time",
            "R1",
            "A silent stream keeps its sandbox running past the sandbox's idle time, and the pause follows its close",
            crate::ports::a_held_stream_holds_the_idle_time,
        ),
        Scenario::run(
            "further.29-network-process-in-trouble",
            "R1",
            "What clients see while the network process stands still, while one of them reads nothing, while it has no descriptor left, and while it hands over to a successor",
            crate::netstates::network_process_in_trouble,
        ),
        Scenario::run(
            "further.30-origin-in-trouble",
            "R2",
            "Guests read on while the object store is slow, refuses, says nothing, cuts its answers short or sends other bytes",
            crate::origintrouble::an_origin_in_trouble,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            "further.31-peer-in-trouble",
            "R2",
            "Guests read on while the node that sends them their bytes stands still, dies or starts again",
            crate::origintrouble::a_peer_in_trouble,
        )
        .within(Duration::from_secs(600)),
        Scenario::run(
            "further.25-greetings",
            "R1",
            "An agent that greets the node late or in pieces starts, one that answers wrongly ends its start at once, and one that does not answer ends it at the node's bound",
            crate::greetings::greetings,
        ),
        Scenario::run(
            "further.34-guest-that-hangs",
            "R1",
            "A burst describes the VMM of a guest that does not answer while it hangs: its threads, its log and what is open for it",
            crate::hung::a_guest_that_hangs,
        ),
        Scenario::run(
            "further.35-held-at-a-device-start",
            "R1",
            "The remote process stands between the start of a device and its record while the control process restarts: the next boot runs on a device and the lost one leaves nothing",
            crate::devicestart::held_at_a_device_start,
        ),
        Scenario::run(
            "further.36-version-with-its-memory",
            "R2",
            "A version published with its source's memory: its process finds on the disk what it remembers, in the source and in a guest started from the version",
            crate::published::published_with_memory,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.37-node-retired-for-good",
            "R1",
            "A node goes with its directory while a device serves its guest: the next node that starts on the host deletes the device, and its own guest runs on one",
            crate::retired::retired_for_good,
        ),
        Scenario::run(
            "further.38-paged-without-devices",
            "R2",
            "On hosts without a device driver a pager serves a restored guest's memory, goes on when its process is replaced, and the guest's own checkpoints hold what it wrote",
            crate::nodevices::paged_without_devices,
        )
        .within(Duration::from_secs(900)),
        Scenario::run(
            "further.39-confined-commands",
            "R1",
            "Commands at each confinement in a real guest: what a hardened and a sandboxed one may do, and a workspace that is read, held, resumed, committed and dropped",
            crate::confined::confined_commands,
        ),
        Scenario::run(
            "further.40-what-a-restore-asks",
            "R2",
            "What a restore asks the object store for on a node that was given the template at its head, hot and whole: nothing twice, and nothing at all where the node has it whole",
            crate::restorereads::what_a_restore_asks,
        ),
        Scenario::run(
            "further.41-primed-template",
            "R2",
            "The commands of a startup build: once the application is ready, as it runs, their work in each restore and in no boot; one that fails or runs too long leaves no checkpoint",
            crate::primed::primed_template,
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

/// How long the drain of a node takes to reach a replica's view of it.
const DRAIN_SEEN: Duration = Duration::from_secs(10);

/// Starts an evacuation of `node` through replica 0's operator route, after the operator's
/// drain closed the node's admission. The replica refuses it until the node's fact stream has
/// told it the drain: asked again meanwhile.
pub(crate) fn evacuate(
    cell: &Cell,
    node: &str,
    deadline_secs: u64,
) -> Result<crate::raw::Answer, String> {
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
    let request = json!({"node_id": node, "deadline_secs": deadline_secs});
    crate::raw::conforms::<agentrun_internal_api::models::EvacuationRequest>(
        &request,
        "evacuation",
    )?;
    let asked = std::time::Instant::now();
    loop {
        let answer = crate::raw::call(
            cell.replicas[0].address,
            "POST",
            "/internal/v1/evacuations",
            OPERATOR_TOKEN,
            &[],
            Some(&request),
        )?;
        if !matches!(answer.status, 409 | 503) || asked.elapsed() >= DRAIN_SEEN {
            return Ok(answer);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The node of the cell that runs a VMM, by index.
pub(crate) fn busy_node(cell: &Cell) -> Option<usize> {
    cell.nodes.iter().position(|node| node.live_vmms() > 0)
}

/// The node of the cell whose engine holds `id`'s row and has not ended it, by index. Over a
/// real backend, whose engines run in the nodes' own processes, the node whose control API
/// answers the sandbox's record in a state other than `ended`.
pub(crate) fn owner_node(cell: &Cell, id: &agentrun_sdk::SandboxId) -> Option<usize> {
    // The node's record names an ended row `terminal_local`.
    cell.nodes
        .iter()
        .position(|node| recorded_state(node, id).is_some_and(|state| state != "terminal_local"))
}

/// The state of `id`'s row on `node`, as the node's record names it: of its engine, or over a real
/// backend, whose engine runs in the node's own process, of its control API.
fn recorded_state(node: &crate::node::Node, id: &agentrun_sdk::SandboxId) -> Option<String> {
    if !crate::real::is_real() {
        let view = node.control().ok()?.engine().get(*id).ok()?;
        return Some(view.state().as_str().to_owned());
    }
    let text = id.to_string();
    let path = format!(
        "/internal/v1/sandboxes/{text}?tenant_id={}",
        text.split('-').nth(1).unwrap_or_default()
    );
    let token = format!("{}-control-token-0123456789", node.setup.name);
    let answer = crate::raw::call(node.api, "GET", &path, &token, &[], None).ok()?;
    let state = answer.body["state"].as_str()?;
    (answer.status == 200).then(|| state.to_owned())
}

/// The states of a row whose guest runs no more: its checkpoint is sealed, its commit may have been
/// sent, or its run ended.
const STOPPED_ROWS: [&str; 3] = ["paused_local_ready", "archiving", "terminal_local"];

/// Waits until the sandbox `id` left the node `source`: no VMM is there and one is elsewhere. It
/// never runs twice: the source keeps its stopped VM until it hears that its commit was decided, so
/// a VMM elsewhere may stand beside it, and finds the source's row paused by then.
fn until_moved(
    cell: &Cell,
    id: &agentrun_sdk::SandboxId,
    source: usize,
    bound: Duration,
) -> Outcome {
    let (mut most, mut beside) = (0, None);
    crate::node::until("the source empties and the target runs", bound, || {
        let left = cell.nodes[source].live_vmms();
        let elsewhere = cell.live_vmms().saturating_sub(left);
        most = most.max(elsewhere);
        if left > 0 && elsewhere > 0 && beside.is_none() {
            beside = recorded_state(&cell.nodes[source], id)
                .filter(|state| !STOPPED_ROWS.contains(&state.as_str()));
        }
        left == 0 && elsewhere == 1
    })?;
    ensure!(most <= 1, "{most} VMMs took the sandbox over at once");
    ensure!(
        beside.is_none(),
        "a VMM ran the sandbox elsewhere while its row on the source was {beside:?}"
    );
    Ok(())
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
    until_moved(&cell, &id, source, SETTLE)?;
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
        // One that is archived is on no node, and there is nothing to move.
        let stays = model::<PauseRequest>(json!({"retention": "node_local"}))?;
        client.pause_sandbox(&id, &stays).await.ctx("pause")?;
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

/// Why the rounds differential needs a real backend.
const DIFFERENTIAL_REAL: &str = "the writes come from a real guest through the VMM's multi-queue virtio-blk device, and rounds harvest the VMM's dirty pages";

/// The pages of the writer's memory file and of its disk file, each.
const DIFF_PAGES: usize = 4096;
/// A page of either file.
const DIFF_PAGE: usize = 4096;

/// The guest's writer: each step writes one page of a memory file (tmpfs) and one page of a disk
/// file past the page cache, each page the step's number right-aligned and closed by a newline,
/// then the step's line in its log (in memory too), until told to stop. Its pages are spread by
/// two strides prime to the page count, so every page is written again while rounds harvest.
const DIFF_WRITER: &str = r#"pages=4096
mem=/dev/shm/rounds.mem
disk=/var/tmp/rounds.disk
log=/dev/shm/rounds.log
page=/dev/shm/rounds.page
i=0
while [ ! -e /dev/shm/rounds.stop ]; do
  m=$(( (i * 7919) % pages ))
  d=$(( (i * 104729) % pages ))
  printf '%4095s
' "$i" > $page
  dd if=$page of=$mem bs=4096 seek=$m count=1 conv=notrunc 2>/dev/null || exit 3
  dd if=$page of=$disk bs=4096 seek=$d count=1 conv=notrunc oflag=direct 2>/dev/null || exit 4
  echo "$i $m $d" >> $log
  i=$((i + 1))
done
echo "$i" > /dev/shm/rounds.done
"#;

/// Lays the writer's files out (zero pages; the disk file written past the page cache, so its
/// device holds it) and starts the writer in a session of its own, which outlives the call.
const DIFF_START: &str = "set -e; \
dd if=/dev/zero of=/dev/shm/rounds.mem bs=4096 count=4096 2>/dev/null; \
dd if=/dev/zero of=/var/tmp/rounds.disk bs=4096 count=4096 oflag=direct 2>/dev/null; \
: > /dev/shm/rounds.log; rm -f /dev/shm/rounds.stop /dev/shm/rounds.done; \
setsid sh /dev/shm/rounds-writer.sh </dev/null >/dev/null 2>&1 &";

fn rounds_differential() -> Outcome {
    crate::real::needs_real(DIFFERENTIAL_REAL)?;
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    differential(&cell, &client, &id).map(drop)
}

fn rounds_differential_restored() -> Outcome {
    crate::real::needs_real(DIFFERENTIAL_REAL)?;
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async {
        let source = id_of(&create_running(&client).await?)?;
        let artifact = published_snapshot(&client, &source).await?;
        client
            .delete_sandbox(&source)
            .await
            .ctx("end the snapshot's source")?;
        let restored = client
            .create_sandbox(&model(json!({
                "source": {
                    "kind": "restore",
                    "from": {"kind": "snapshot", "snapshot": artifact},
                    "template": crate::node::TEMPLATE
                }
            }))?)
            .await
            .ctx("create from the published snapshot")?;
        ensure!(
            state(&restored) == "running",
            "the restored sandbox answers `{}`",
            state(&restored)
        );
        id_of(&restored)
    })?;
    crate::node::until("the snapshot's source ends", SETTLE, || {
        cell.live_vmms() == 1
    })?;
    differential(&cell, &client, &id).map(drop)
}

/// The rounds differential of a guest restored on the node that took and published its
/// snapshot: the other node is drained while the restore is placed, so the guest runs over the
/// node's own checkpoint and its rounds lie over the chain that publication encoded.
fn rounds_differential_restored_here() -> Outcome {
    crate::real::needs_real(DIFFERENTIAL_REAL)?;
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let (source, artifact) = cell.block_on(async {
        let source = id_of(&create_running(&client).await?)?;
        let artifact = published_snapshot(&client, &source).await?;
        Ok::<_, String>((source, artifact))
    })?;
    let here = busy_node(&cell).ok_or("no node runs the snapshot's source")?;
    let other = &cell.nodes[1 - here];
    cell.block_on(async {
        client
            .delete_sandbox(&source)
            .await
            .ctx("end the snapshot's source")
    })?;
    crate::node::until("the snapshot's source ends", SETTLE, || {
        cell.live_vmms() == 0
    })?;
    let drain = |method: &str| {
        let answer = crate::raw::call(
            other.api,
            method,
            "/v1/drain",
            crate::node::ADMIN_TOKEN,
            &[],
            None,
        )?;
        ensure!(
            answer.status < 300,
            "{method} /v1/drain of {} answered {} {}",
            other.setup.name,
            answer.status,
            answer.body
        );
        Ok::<_, String>(())
    };
    drain("POST")?;
    let restored = cell.block_on(async {
        let restored = client
            .create_sandbox(&model(json!({
                "source": {
                    "kind": "restore",
                    "from": {"kind": "snapshot", "snapshot": artifact},
                    "template": crate::node::TEMPLATE
                }
            }))?)
            .await
            .ctx("create from the published snapshot");
        restored.and_then(|restored| {
            ensure!(
                state(&restored) == "running",
                "the restored sandbox answers `{}`",
                state(&restored)
            );
            id_of(&restored)
        })
    });
    drain("DELETE")?;
    let id = restored?;
    ensure!(
        busy_node(&cell) == Some(here),
        "the restore was placed on {}, not on the node that published the snapshot",
        other.setup.name
    );
    differential(&cell, &client, &id).map(drop)
}

/// The lines of the guest's log so far.
async fn logged(
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
) -> Result<u64, String> {
    let (code, out) = exec(
        client,
        id,
        &["/bin/sh", "-c", "wc -l < /dev/shm/rounds.log"],
    )
    .await?;
    ensure!(code == 0, "the log's count answered {code}");
    out.trim().parse().ctx("the log's line count")
}

/// Waits until the guest's log holds `lines` lines; answers how many it holds.
async fn until_logged(
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
    lines: u64,
    bound: Duration,
) -> Result<u64, String> {
    let deadline = std::time::Instant::now() + bound;
    loop {
        let now = logged(client, id).await?;
        if now >= lines {
            return Ok(now);
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "the writer logged {now} of {lines} steps within {} s",
            bound.as_secs()
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// The rounds the source's control process logged for `id` since its log held `from` bytes.
fn rounds_logged(log: &str, from: usize, id: &agentrun_sdk::SandboxId) -> Option<u64> {
    let sandbox = id.to_string();
    log.get(from..)?
        .lines()
        .filter(|line| line.contains("a handoff's rounds ended") && line.contains(&sandbox))
        .filter_map(|line| {
            let plain: String = strip_colour(line);
            let at = plain.find("rounds=")? + "rounds=".len();
            plain[at..]
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse()
                .ok()
        })
        .next_back()
}

/// A log line without its terminal colour sequences.
pub(crate) fn strip_colour(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for end in chars.by_ref() {
                if end.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The page a step writes: its number right-aligned in 4,095 bytes, then a newline.
fn diff_page(step: u64) -> Vec<u8> {
    format!("{step:>4095}\n").into_bytes()
}

/// Compares a file of `DIFF_PAGES` pages with the last step its log names for each page (a page
/// no step names is zero); answers the pages that differ.
fn diff_file(name: &str, bytes: &[u8], last: &[Option<u64>]) -> Result<(), String> {
    ensure!(
        bytes.len() == DIFF_PAGES * DIFF_PAGE,
        "the {name} file holds {} bytes, not {}",
        bytes.len(),
        DIFF_PAGES * DIFF_PAGE
    );
    let zero = vec![0u8; DIFF_PAGE];
    let wrong: Vec<String> = bytes
        .chunks(DIFF_PAGE)
        .zip(last)
        .enumerate()
        .filter_map(|(page, (held, step))| {
            let wanted = step.map_or_else(|| zero.clone(), diff_page);
            (held != wanted.as_slice()).then(|| {
                let shown = String::from_utf8_lossy(held)
                    .trim()
                    .chars()
                    .take(12)
                    .collect::<String>();
                format!("page {page}: wanted step {step:?}, holds `{shown}`")
            })
        })
        .collect();
    ensure!(
        wrong.is_empty(),
        "{} pages of the {name} file differ from the guest's log: {}",
        wrong.len(),
        wrong.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
    );
    Ok(())
}

/// The rounds differential of a running sandbox `id`: its writer runs while an evacuation moves
/// it with rounds, then the target's memory and disk files equal what the guest's log says.
/// The rounds differential of a move the cell's evacuation of the source starts: the rounds it
/// took, which must be some.
fn differential(
    cell: &Cell,
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
) -> Result<u64, String> {
    let rounds = differential_moved(cell, client, id, |cell, source| {
        evacuate(cell, &cell.nodes[source].setup.name, 120)
    })?;
    rounds.ok_or_else(|| {
        "memory and disk equal the guest's log, but the source logged no rounds of the sandbox's handoff"
            .to_owned()
    })
}

/// The rounds differential of a move `start` starts off source node `source`: a writer logs
/// each page it writes to memory and disk while the move's rounds harvest, and once moved both
/// files must equal its log. The data is checked first; answers the rounds the source logged,
/// none where it logged none.
pub(crate) fn differential_moved(
    cell: &Cell,
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
    start: impl FnOnce(&Cell, usize) -> Result<crate::raw::Answer, String>,
) -> Result<Option<u64>, String> {
    cell.block_on(async {
        let agent = client.agent(id).await.ctx("connect to the guest agent")?;
        agent
            .upload_bytes(
                "/dev/shm/rounds-writer.sh",
                DIFF_WRITER.as_bytes(),
                &agentrun_sdk::data_plane::UploadOptions::default(),
            )
            .await
            .ctx("upload the writer")?;
        let (code, out) = exec(client, id, &["/bin/sh", "-c", DIFF_START]).await?;
        ensure!(code == 0, "the writer's start answered {code}: {out}");
        until_logged(client, id, 200, SETTLE).await.map(drop)
    })?;
    let source = busy_node(cell).ok_or("no node runs the sandbox")?;
    let from = cell.nodes[source].control_log().len();
    let answer = start(cell, source)?;
    ensure!(
        answer.status < 300,
        "the move is refused: {} {}",
        answer.status,
        answer.body
    );
    until_moved(cell, id, source, Duration::from_secs(180))?;
    let rounds = rounds_logged(&cell.nodes[source].control_log(), from, id);
    cell.block_on(async {
        until_state(client, id, &["running"], SETTLE).await?;
        // The writer runs on in the target before it is stopped.
        let moved = logged(client, id).await?;
        until_logged(client, id, moved + 50, SETTLE).await?;
        let (code, _) = exec(client, id, &["/bin/sh", "-c", "touch /dev/shm/rounds.stop"]).await?;
        ensure!(code == 0, "the stop answered {code}");
        let deadline = std::time::Instant::now() + SETTLE;
        loop {
            let (code, _) = exec(
                client,
                id,
                &["/bin/sh", "-c", "test -e /dev/shm/rounds.done"],
            )
            .await?;
            if code == 0 {
                break;
            }
            ensure!(
                std::time::Instant::now() < deadline,
                "the writer did not stop within {} s",
                SETTLE.as_secs()
            );
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        // The disk file read past the page cache, from the target's device.
        let (code, out) = exec(
            client,
            id,
            &[
                "/bin/sh",
                "-c",
                "dd if=/var/tmp/rounds.disk of=/dev/shm/rounds.disk.read bs=4096 iflag=direct 2>&1",
            ],
        )
        .await?;
        ensure!(code == 0, "the disk's read answered {code}: {out}");
        let agent = client.agent(id).await.ctx("connect to the moved guest")?;
        let log = agent
            .download_bytes("/dev/shm/rounds.log")
            .await
            .ctx("download the log")?;
        let done = agent
            .download_bytes("/dev/shm/rounds.done")
            .await
            .ctx("download the writer's end")?;
        let memory = agent
            .download_bytes("/dev/shm/rounds.mem")
            .await
            .ctx("download the memory file")?;
        let disk = agent
            .download_bytes("/dev/shm/rounds.disk.read")
            .await
            .ctx("download the disk file")?;
        let steps: u64 = String::from_utf8_lossy(&done)
            .trim()
            .parse()
            .ctx("the writer's step count")?;
        let mut last_memory = vec![None; DIFF_PAGES];
        let mut last_disk = vec![None; DIFF_PAGES];
        let text = String::from_utf8_lossy(&log);
        let mut count = 0u64;
        for line in text.lines() {
            let fields: Vec<u64> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ctx("a log line")?;
            ensure!(
                fields.len() == 3 && fields[0] == count,
                "log line {count} is `{line}`: the log lost or reordered a step"
            );
            let (m, d) = (fields[1] as usize, fields[2] as usize);
            ensure!(
                m < DIFF_PAGES && d < DIFF_PAGES,
                "log line `{line}` names no page"
            );
            last_memory[m] = Some(count);
            last_disk[d] = Some(count);
            count += 1;
        }
        ensure!(
            count == steps,
            "the log holds {count} steps and the writer ended after {steps}"
        );
        diff_file("memory", &memory, &last_memory)?;
        diff_file("disk", &disk, &last_disk)?;
        // The data is checked first: a move without rounds must keep it too.
        if let Some(rounds) = rounds {
            ensure!(rounds >= 1, "the handoff took {rounds} rounds");
        }
        println!("  {steps} steps, {rounds:?} rounds; memory and disk equal the guest's log");
        Ok(rounds)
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
    // The node that is left holds both sandboxes, and its volume may be small.
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        node: crate::node::disk_room(),
        ..CellSetup::default()
    })?;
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
    // What its tenant reads of the sandbox.
    let api = cell.replicas[0].address;
    let path = format!("/v1/sandboxes/{id}");
    let read = || crate::raw::call(api, "GET", &path, crate::cell::ACME_TOKEN, &[], None);
    let before = read()?;
    ensure!(
        before.status == 200 && before.body["replicated_at_ms"].is_null(),
        "the record before the first replica: {} {}",
        before.status,
        before.body
    );
    // A round commits the sandbox's replica before the host is lost.
    let replicated = Duration::from_secs(75);
    crate::node::until("a replica round commits", replicated, || {
        cell.block_on(replica_of(&cell, &id)).is_some()
    })?;
    let at = cell.block_on(committed_at(&cell, &id))?;
    // The node takes the time as the store's answer comes, a moment after the commit.
    let shown = || {
        let record = read().ok()?;
        record.body["replicated_at_ms"].as_i64()
    };
    crate::node::until(
        "the record says when the replica was committed",
        Duration::from_secs(5),
        || shown().is_some_and(|shown| (at..at + 5_000).contains(&shown)),
    )?;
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
    // Its tenant hears from what time the sandbox can be had again.
    let at = cell.block_on(committed_at(&cell, &id))?;
    let silent = crate::raw::call(api, "GET", &path, crate::cell::ACME_TOKEN, &[], None)?;
    ensure!(
        silent.status == 503
            && silent.code() == "owner_unavailable"
            && silent.body["replicated_at_ms"] == at,
        "the record of a silent node, whose replica is of {at}: {} {}",
        silent.status,
        silent.body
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

/// When the replica that the anchor of `id` holds was committed.
async fn committed_at(cell: &Cell, id: &agentrun_sdk::SandboxId) -> Result<i64, String> {
    let replica = replica_of(cell, id).await.ok_or("the replica is gone")?;
    let at = replica["committed_at"].as_i64();
    at.ok_or_else(|| format!("a replica without its time: {replica}"))
}

/// The replica the anchor of `id` holds, as the store answers it.
async fn replica_of(cell: &Cell, id: &agentrun_sdk::SandboxId) -> Option<serde_json::Value> {
    let anchor = cell.anchor(&id.to_string()).ok()?;
    let replica = anchor.get("replica")?.clone();
    (!replica.is_null()).then_some(replica)
}

/// The R3 roll-up over a Cloud Hypervisor run: every R1 scenario of the catalog ran in it and
/// passed or was not admitted. Its PVM part needs PVM's guest kernel, which no run has.
fn cloud_hypervisor(run: &crate::runner::Run<'_>) -> crate::runner::Summary {
    if crate::real::backend() != crate::real::Backend::CloudHypervisor {
        return Err(format!(
            "{}a Cloud Hypervisor run's R1 verdicts",
            crate::real::OTHER_BACKEND
        ));
    }
    r1_verdicts(run, "Cloud Hypervisor")
}

/// The report of the drills on a PVM host: a JSON object a line, `{"drill", "status", "detail"}`,
/// as `scripts/pvm-acceptance.py` writes it.
const PVM_DRILLS: &str = "AGENTRUN_ACCEPTANCE_PVM_DRILLS";

fn pvm(run: &crate::runner::Run<'_>) -> crate::runner::Summary {
    if !std::path::Path::new("/sys/module/kvm_pvm").exists() {
        return Err(format!(
            "{}a host whose KVM is kvm_pvm",
            crate::real::NEEDS_HOST
        ));
    }
    if crate::real::backend() != crate::real::Backend::Firecracker {
        return Err(format!(
            "{}a Firecracker run's R1 verdicts",
            crate::real::OTHER_BACKEND
        ));
    }
    let verdicts = r1_verdicts(run, "PVM")?;
    let path = std::env::var_os(PVM_DRILLS)
        .ok_or_else(|| format!("{verdicts}, and {PVM_DRILLS} names no report of the drills"))?;
    let report = std::fs::read_to_string(&path)
        .map_err(|error| format!("{}: {error}", path.to_string_lossy()))?;
    Ok(format!("{verdicts}; {}", drills_passed(&report)?))
}

/// Whether every drill of a report passed. A drill that was not run is no pass.
fn drills_passed(report: &str) -> Result<String, String> {
    let mut passed = 0;
    let mut open = Vec::new();
    for line in report.lines().filter(|line| !line.trim().is_empty()) {
        let line: serde_json::Value =
            serde_json::from_str(line).map_err(|error| format!("a drill's line: {error}"))?;
        let text = |key: &str| line[key].as_str().unwrap_or_default().to_owned();
        if text("status") == "pass" {
            passed += 1;
        } else {
            open.push(format!(
                "{} {}: {}",
                text("drill"),
                text("status"),
                text("detail")
            ));
        }
    }
    if passed > 0 && open.is_empty() {
        Ok(format!("{passed} drills pass"))
    } else {
        Err(format!("{passed} drills pass; not passed: {open:?}"))
    }
}

/// The verdicts of this run on every R1 scenario.
fn r1_verdicts(run: &crate::runner::Run<'_>, on: &str) -> crate::runner::Summary {
    let mut failed = Vec::new();
    let mut unbuilt = Vec::new();
    let mut unselected = Vec::new();
    let mut admitted = 0;
    for (id, _) in run.catalog.iter().filter(|(_, release)| *release == "R1") {
        match run.verdict(id) {
            None => unselected.push(*id),
            Some(verdict) if verdict.status == "pass" => admitted += 1,
            Some(verdict) if verdict.status == "unbuilt" => unbuilt.push(*id),
            Some(verdict) if crate::runner::NOT_ADMITTED.contains(&verdict.status) => {}
            Some(_) => failed.push(*id),
        }
    }
    if failed.is_empty() && unbuilt.is_empty() && unselected.is_empty() {
        Ok(format!("{admitted} R1 scenarios pass on {on}"))
    } else {
        Err(format!(
            "R1 on {on}: failed {failed:?}; no real body {unbuilt:?}; not selected {unselected:?}"
        ))
    }
}

fn live_policy_update_refused() -> Outcome {
    crate::real::refused_on(
        &[crate::real::Backend::Firecracker],
        "Firecracker refuses a node with no native network",
    )?;
    let mut setup = crate::node::NodeSetup::standalone("node-a");
    setup.extra = "[network.native]\nenabled = false\n".to_owned();
    let mut node = Node::new(setup)?;
    node.start()?;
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

/// The control store as a collector calls it, holding the collector at its `stall_at`-th tenure
/// claim (a renewal before a delete batch) until it is resumed, as a delayed process would be.
struct StalledStore {
    inner: agentrun_cp_collector::HttpStore,
    claims: std::sync::atomic::AtomicUsize,
    stall_at: usize,
    stalled: tokio::sync::Notify,
    resume: tokio::sync::watch::Sender<bool>,
}

impl agentrun_cp_collector::ControlStore for StalledStore {
    async fn claim_tenure(
        &self,
        name: &str,
        claim: agentrun_internal_api::models::ReapLeaseClaim,
    ) -> Result<agentrun_internal_api::models::ReapLease, agentrun_cp_collector::CallError> {
        let n = self
            .claims
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        // From its stall on, every claim of the collector waits: its renewals as well.
        if n >= self.stall_at {
            if n == self.stall_at {
                self.stalled.notify_one();
            }
            let _ = self.resume.subscribe().wait_for(|resumed| *resumed).await;
        }
        self.inner.claim_tenure(name, claim).await
    }

    fn condemnations(
        &self,
        origin: &str,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::CondemnationList,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.condemnations(origin)
    }

    fn reached(
        &self,
        origin: &str,
        query: agentrun_internal_api::models::ObjectReachQuery,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::ObjectReachAnswer,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.reached(origin, query)
    }

    fn copies(
        &self,
        origin: &str,
        before: i64,
        after: Option<&str>,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::OriginCopyPage,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.copies(origin, before, after)
    }

    fn missing(
        &self,
        origin: &str,
        request: agentrun_internal_api::models::OriginMissingCopies,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::OriginMissingAnswer,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.missing(origin, request)
    }

    fn lost_artifacts(
        &self,
        origin: &str,
        after: Option<&str>,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::LostArtifactPage,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.lost_artifacts(origin, after)
    }

    fn record(
        &self,
        origin: &str,
        request: agentrun_internal_api::models::CondemnationRecordRequest,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::Condemnation,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.record(origin, request)
    }

    fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: agentrun_internal_api::models::CondemnationDecisionRequest,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::Condemnation,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.decide(origin, condemnation, request)
    }

    fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: agentrun_internal_api::models::CondemnationPurgeRequest,
    ) -> impl std::future::Future<
        Output = Result<
            agentrun_internal_api::models::Condemnation,
            agentrun_cp_collector::CallError,
        >,
    > + Send {
        self.inner.purge(origin, condemnation, request)
    }

    fn admitted_nodes(
        &self,
    ) -> impl std::future::Future<
        Output = Result<Vec<agentrun_cp_collector::AdmittedNode>, agentrun_cp_collector::CallError>,
    > + Send {
        self.inner.admitted_nodes()
    }
}

/// The copies under the cell origin's `objects/`, by their key.
fn origin_copies(cell: &Cell) -> std::collections::BTreeSet<String> {
    let root = cell.root.join("origin");
    files_ending(&root.join("objects"), "")
        .into_iter()
        .filter_map(|path| {
            path.strip_prefix(&root)
                .ok()
                .map(|key| key.to_string_lossy().into_owned())
        })
        .filter(|key| !key.contains(".tmp") && !key.contains("/."))
        .collect()
}

/// The object a copy key stores: its name before the copy's suffix.
fn object_of(key: &str) -> String {
    let name = key.rsplit('/').next().unwrap_or(key);
    name.rsplit_once('.')
        .map_or(name, |(object, _)| object)
        .to_owned()
}

/// A snapshot of `id` through the cell, answered once published: its artifact.
pub(crate) async fn published_snapshot(
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
) -> Result<String, String> {
    match client
        .snapshot_sandbox(id, &model::<SnapshotRequest>(json!({}))?)
        .await
        .ctx("snapshot")?
    {
        SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
        SnapshotOutcome::Accepted(operation) => {
            let done = client
                .wait_operation(
                    &operation.operation_id,
                    Duration::from_millis(200),
                    Duration::from_secs(60),
                )
                .await
                .ctx("the snapshot's operation")?;
            let value = serde_json::to_value(&done).ctx("operation")?;
            ensure!(
                value["state"] == json!("succeeded"),
                "the snapshot ends {}: {}",
                value["state"],
                value["error"]
            );
            value["result"]["artifact_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("the snapshot names no artifact: {value}"))
        }
    }
}

fn delayed_collector_delete() -> Outcome {
    use agentrun_cp_collector::{
        CollectionSettings, Collector, HttpCaller, HttpNodes, HttpStore, Mode, RoundOutcome,
        SystemClock,
    };
    use agentrun_secret_file::{NodeTokens, Token};
    use std::sync::Arc;

    // The node keeps what it published for half a minute, not half a day.
    let cell = Cell::new(&CellSetup {
        node: "\n[lifecycle]\nsweep_interval_secs = 1\nterminal_retention_secs = 60\ncreate_operation_lifetime_secs = 60\npublication_deadline_secs = 60\n"
            .to_owned(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let settings = CollectionSettings {
        mode: Mode::Enforce,
        interval_secs: 1,
        lease_ttl_secs: 3,
        min_object_age_secs: 0,
        max_candidates: 10_000,
        call_timeout_secs: 2,
        delete_concurrency: 1,
        node_concurrency: 4,
    };
    let caller = Arc::new(HttpCaller::new(
        Some(cell.identity("api-0")?),
        settings.call_timeout(),
    ));
    let store_url = format!("http://{}", cell.store.address);
    let store_token =
        Token::parse("store-collector-token-0123456789").map_err(|e| e.to_string())?;
    let tokens = cell
        .nodes
        .iter()
        .map(|node| format!("{0}={0}-control-token-0123456789", node.setup.name))
        .collect::<Vec<_>>()
        .join(" ");
    let origin_config =
        agentrun_origin::OriginConfig::Filesystem(agentrun_origin::FilesystemConfig {
            id: "origin-a".to_owned(),
            root: cell.root.join("origin"),
        });
    let origin = || -> Result<agentrun_origin::Origin, String> {
        let client = agentrun_origin::OriginClient::new(agentrun_origin::ClientSettings::default())
            .map_err(|e| e.to_string())?;
        agentrun_origin::Origin::open(&origin_config, &client).map_err(|e| e.to_string())
    };
    let nodes = || -> Result<Arc<HttpNodes>, String> {
        Ok(Arc::new(HttpNodes::new(
            Arc::clone(&caller),
            NodeTokens::parse(&tokens).map_err(|e| e.to_string())?,
        )))
    };

    // Object K: a snapshot's copies, released when the snapshot is deleted.
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let before = origin_copies(&cell);
    let first = cell.block_on(published_snapshot(&client, &id))?;
    let released: Vec<String> = origin_copies(&cell).difference(&before).cloned().collect();
    ensure!(
        released.len() >= 2,
        "the snapshot stored {} copies, not two or more: {released:?}",
        released.len()
    );
    cell.block_on(client.delete_snapshot(&first))
        .ctx("delete the snapshot")?;
    // An API server may still answer a start from a record released a moment ago.
    cell.store.age_releases(Duration::from_secs(2 * 3_600))?;
    // A node claims what its own stores hold, and with it the copies of that object. It keeps
    // what the running sandbox stands on, and lets the rest of the ended publication go.
    let store = cell.nodes[0].root.clone();
    let let_go = || -> Vec<String> {
        let held: std::collections::BTreeSet<String> = files_ending(&store, "")
            .iter()
            .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .collect();
        let gone = released
            .iter()
            .filter(|key| !held.contains(&object_of(key)));
        gone.cloned().collect()
    };
    crate::node::until("the node lets the publication's files go", SETTLE, || {
        let_go().len() >= 2
    })
    .map_err(|error| {
        let kept = files_ending(&store, "").into_iter().filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            released.iter().any(|key| object_of(key) == name)
        });
        format!("{error}; it has {:?}", kept.collect::<Vec<_>>())
    })?;
    let released = let_go();

    // C1 condemns and deletes one copy a batch; it stalls before its second batch.
    let stalled = Arc::new(StalledStore {
        inner: HttpStore::new(Arc::clone(&caller), &store_url, store_token.clone()),
        claims: std::sync::atomic::AtomicUsize::new(0),
        stall_at: 3,
        stalled: tokio::sync::Notify::new(),
        resume: tokio::sync::watch::channel(false).0,
    });
    let c1 = Arc::new(Collector::new(
        "c1".to_owned(),
        settings,
        origin()?,
        Arc::clone(&stalled),
        nodes()?,
        Arc::new(SystemClock),
    ));
    let mut running = {
        let c1 = Arc::clone(&c1);
        cell.runtime.spawn(async move { c1.round().await })
    };
    cell.block_on(async {
        tokio::select! {
            () = stalled.stalled.notified() => Ok(()),
            ended = &mut running => Err(format!("C1's round ended before it stalled: {ended:?}")),
            () = tokio::time::sleep(SETTLE) => {
                Err("C1 never reached its second batch".to_owned())
            }
        }
    })?;
    let now = origin_copies(&cell);
    let gone: Vec<&String> = released.iter().filter(|k| !now.contains(*k)).collect();
    // The copies C1 had yet to delete: a delete of any of them could be in flight.
    let pending: Vec<String> = released
        .iter()
        .filter(|k| now.contains(*k))
        .cloned()
        .collect();
    ensure!(!gone.is_empty(), "C1's first batch deleted nothing");
    ensure!(!pending.is_empty(), "C1's first batch took every copy");

    // C2 takes the tenure past C1's lease, at a higher fence: it finishes C1's condemnation,
    // deletes, purges and tells the nodes.
    std::thread::sleep(Duration::from_secs(4));
    let c2 = Collector::new(
        "c2".to_owned(),
        settings,
        origin()?,
        Arc::new(HttpStore::new(Arc::clone(&caller), &store_url, store_token)),
        nodes()?,
        Arc::new(SystemClock),
    );
    let report = cell.block_on(c2.round()).ctx("C2's round")?;
    ensure!(
        matches!(report.outcome, RoundOutcome::Purged { .. }) && report.fence > Some(1),
        "C2's round: {report:?}"
    );
    let after = origin_copies(&cell);
    let left: Vec<&String> = released.iter().filter(|k| after.contains(*k)).collect();
    ensure!(left.is_empty(), "C2 left {left:?} in the origin");

    // K is published again: the store refuses a reference to K.c1, so the node uploads K.c2.
    // K is an object of both snapshots, one whose copy C1 had yet to delete when it stalled
    // where there is one, else the one its first batch deleted.
    let second = cell.block_on(published_snapshot(&client, &id))?;
    let republished = origin_copies(&cell);
    let (k1, k2) = pending
        .iter()
        .chain(gone.iter().copied())
        .find_map(|k1| {
            let object = object_of(k1);
            republished
                .iter()
                .find(|key| object_of(key) == object)
                .map(|k2| (k1.clone(), k2.clone()))
        })
        .ok_or_else(|| {
            format!(
                "the republication of {second} stored no object of {released:?} again: {republished:?}"
            )
        })?;
    ensure!(k2 != k1, "the republication named the condemned copy {k1}");

    // C1 wakes: its tenure is lost and it sends nothing more; a delete of K.c1 it had in
    // flight lands now, removes nothing, and K.c2 stays.
    stalled.resume.send_replace(true);
    let late = cell
        .block_on(running)
        .map_err(|e| e.to_string())?
        .ctx("C1's late round")?;
    // Its renewals waited too, so by now the tenure may be C1's again under a fresh fence: the
    // round's own fence is lost either way, and it deleted nothing past its first batch.
    ensure!(
        matches!(&late.outcome, RoundOutcome::TenureLost { fence, .. } if Some(*fence) > late.fence)
            && late.deleted == 1,
        "C1's late round: {late:?}"
    );
    let landed = cell
        .block_on(origin()?.delete(&k1, None))
        .map_err(|e| e.to_string())?;
    ensure!(
        landed == agentrun_origin::DeleteOutcome::Absent,
        "C1's late delete of {k1} answered {landed:?}"
    );
    ensure!(
        origin_copies(&cell).contains(&k2),
        "the ready record's copy {k2} is gone"
    );
    let snapshot = cell
        .block_on(client.get_snapshot(&second))
        .ctx("the republished snapshot")?;
    let snapshot = serde_json::to_value(&snapshot).ctx("snapshot")?;
    ensure!(
        snapshot["state"] == json!("ready"),
        "the republished snapshot is {}",
        snapshot["state"]
    );
    Ok(())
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
    // (d) A restart; during inventory every route answers 503 with `Retry-After: 1`. The
    // restart's adoption is held until a route answered: at the driver's adoption on the
    // simulated host; over a real backend by the node's VMMs stopped, which the adoption waits on
    // within its bound of one control request, so the hold ends at the probe's answer.
    node.crash();
    let adoption = node.host.hold_at("adopt", Edge::Entry, None)?;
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

/// The rejection code of a reply, or its outcome's name.
fn rejection_code(reply: &agentrun_placement_wire::placement::v1::CreateReply) -> String {
    use agentrun_placement_wire::placement::v1::{RejectionCode, create_reply::Outcome};
    match &reply.outcome {
        Some(Outcome::Rejected(rejected)) => RejectionCode::try_from(rejected.code).map_or_else(
            |_| format!("code {}", rejected.code),
            |code| code.as_str_name().to_owned(),
        ),
        _ => outcome_name(reply),
    }
}

/// V01 (e) to (g): the late requests a cell sends a managed node, through its placement service.
fn v01_managed() -> Outcome {
    use agentrun_cp_placement::client::CallOutcome;
    use agentrun_placement_wire::placement::v1::{FailureClass, NodeErrorCode, create_reply};
    let mut cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin: false,
        ..CellSetup::default()
    })?;
    let client = cell.block_on(placement_client(&cell, 0))?;
    let answered = |outcome: CallOutcome, what: &str| match outcome {
        CallOutcome::Answered(reply) => Ok(reply),
        CallOutcome::Unknown(error) => Err(format!("{what}: no answer: {error}")),
        CallOutcome::NotSent => Err(format!("{what}: never sent")),
    };
    // (e) A create whose `not_after` passed at receipt: refused before any row.
    let late = agentrun_identity::OperationId::new_create();
    let mut request = try_create(&cell, 0, late)?;
    request.not_after_unix_ms = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ctx("the clock")?
            .as_millis(),
    )
    .ctx("now")?
        - 1_000;
    let reply = answered(cell.block_on(client.try_create(request)), "(e)")?;
    ensure!(
        rejection_code(&reply) == "REJECTION_CODE_REQUEST_DEADLINE_EXCEEDED",
        "(e) a late create answers {reply:?}"
    );
    let known = cell
        .block_on(client.query_operation(late))
        .ctx("(e) query")?;
    ensure!(
        known.as_ref().is_none_or(|reply| {
            !matches!(
                reply.outcome,
                Some(create_reply::Outcome::Creating(_) | create_reply::Outcome::Ready(_))
            )
        }),
        "(e) a late create left an attempt: {known:?}"
    );
    ensure!(cell.live_vmms() == 0, "(e) a late create started a VM");
    // (g) A request that names another incarnation of the node: `stale_instance`.
    let stale = agentrun_identity::OperationId::new_create();
    let mut request = try_create(&cell, 0, stale)?;
    request.instance_uid = "0190f000-aaaa-7bbb-8ccc-0dddeeeefff0".to_owned();
    let reply = answered(cell.block_on(client.try_create(request)), "(g)")?;
    ensure!(
        rejection_code(&reply) == "REJECTION_CODE_NODE_INCARNATION_MISMATCH",
        "(g) a create for another incarnation answers {reply:?}"
    );
    ensure!(cell.live_vmms() == 0, "(g) a stale create started a VM");
    // (f) A create the control process's restart interrupted at `creating`: recovery ends its
    // row and records its cancel; a redelivery is refused, and a query answers `failed`.
    let held = cell.nodes[0].host.break_at("create", Edge::Entry, None);
    let interrupted = agentrun_identity::OperationId::new_create();
    let first = cell.block_on(client.try_create(try_create(&cell, 0, interrupted)?));
    // A real backend's kill point comes after the `creating` commit, before the answer: a
    // create with no answer stands as well as one answered `creating`.
    ensure!(
        matches!(&first, CallOutcome::Answered(reply) if outcome_name(reply) == "creating")
            || (crate::real::is_real() && matches!(&first, CallOutcome::Unknown(_))),
        "(f) the create answers {first:?}"
    );
    ensure!(
        held.wait_held(SETTLE),
        "(f) the create never reached the driver"
    );
    // The dead process's thread stays held at the driver call: it never runs again.
    cell.nodes[0].crash();
    cell.nodes[0].start_control()?;
    // The cell's placement worker dials the new process; a client of the harness dials anew.
    let client = cell.block_on(placement_client(&cell, 0))?;
    let again = answered(
        cell.block_on(client.try_create(try_create(&cell, 0, interrupted)?)),
        "(f) the redelivery",
    )?;
    ensure!(
        !matches!(
            again.outcome,
            Some(create_reply::Outcome::Creating(_) | create_reply::Outcome::Ready(_))
        ),
        "(f) the redelivered create was accepted: {again:?}"
    );
    let queried = cell
        .block_on(client.query_operation(interrupted))
        .ctx("(f) query")?;
    match queried.as_ref().and_then(|reply| reply.outcome.as_ref()) {
        Some(create_reply::Outcome::Failed(failed)) => {
            let class = FailureClass::try_from(failed.class).ok();
            let code = NodeErrorCode::try_from(failed.code).ok();
            ensure!(
                matches!(
                    (class, code),
                    (
                        Some(FailureClass::HostFault),
                        Some(NodeErrorCode::Cancelled)
                    ) | (
                        Some(FailureClass::Ambiguous),
                        Some(NodeErrorCode::Ambiguous)
                    )
                ),
                "(f) the query answers failed {class:?} {code:?}, not host_fault/cancelled or ambiguous"
            );
        }
        _ => {
            return Err(format!(
                "(f) a query of the interrupted create answers {queried:?}, not `failed`"
            ));
        }
    }
    ensure!(
        cell.live_vmms() == 0,
        "(f) the interrupted create left a VM"
    );
    Ok(())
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
    let key = node_key(cell, at)?;
    let fact = node
        .configuration
        .node
        .fact_listen
        .ok_or("the node file names no fact listener")?;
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

/// Node `at`'s key as its own node file names it: the setup's name and `node.instance_uid`.
fn node_key(cell: &Cell, at: usize) -> Result<agentrun_scheduling::NodeKey, String> {
    let node = &cell.nodes[at];
    let node_id = agentrun_identity::NodeId::parse(&node.setup.name).ctx("the node's ID")?;
    let instance = node
        .configuration
        .node
        .instance_uid
        .as_deref()
        .ok_or("the node file names no instance")?;
    let instance = agentrun_identity::InstanceId::parse(instance).ctx("the node's instance")?;
    Ok(agentrun_scheduling::NodeKey::new(node_id, instance))
}

/// Whether node `at` runs a native network: its creates with a network and the offers whose
/// ticket asks are charged a network slot.
fn native_network(cell: &Cell, at: usize) -> bool {
    cell.nodes[at].configuration.network.native.enabled
}

/// What the standard catalog means by each of `entries`, as every sender states it.
fn meanings(
    entries: &[agentrun_fact_wire::node::v1::ResourceEntry],
) -> Result<Vec<agentrun_placement_wire::placement::v1::ResourceMeaning>, String> {
    let names = entries.iter().map(|entry| entry.name.as_str());
    let meanings = agentrun_scheduling::standard_meanings(names).ctx("the resources' meanings")?;
    Ok(meanings
        .iter()
        .map(agentrun_placement_wire::convert::wire_meaning)
        .collect())
}

/// A direct create of the test template, as an API server builds it.
pub(crate) fn try_create(
    cell: &Cell,
    at: usize,
    operation: agentrun_identity::OperationId,
) -> Result<agentrun_placement_wire::placement::v1::TryCreateRequest, String> {
    use agentrun_fact_wire::node::v1 as facts;
    let key = node_key(cell, at)?;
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
        // The realizations an API server asks by default.
        "remote_memory": ["device"],
        "rootfs": ["served", "assembled"],
        "archive_target": "none"
    });
    crate::raw::conforms::<agentrun_internal_api::models::NodeWorkload>(&workload, "workload")?;
    let entries = shape(native_network(cell, at));
    let meanings = meanings(&entries)?;
    Ok(agentrun_placement_wire::placement::v1::TryCreateRequest {
        version: None,
        operation_id: operation.to_string(),
        node_id: key.node_id.to_string(),
        instance_uid: key.incarnation.to_string(),
        generation: 1,
        not_after_unix_ms: 0,
        domain_id: "default".to_owned(),
        resource_request: Some(facts::ResourceVector { entries }),
        // Canonical JSON: the map's keys are sorted, nothing insignificant is written.
        workload: serde_json::to_vec(&workload).ctx("the workload")?,
        meanings,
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
        node: crate::hooks::node_lines()?,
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
    // A real backend holds no create at its driver call: there the hooked template's readiness
    // holds it.
    if crate::real::is_real() {
        crate::hooks::v03_at_creating(&cell, &client, tenant.as_str())?;
    } else {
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
            let early_answer =
                tokio::time::timeout(Duration::from_millis(500), &mut cancelling).await;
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
    }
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

/// Waits until the node holds idle warm stock and the cell's profile `name` counts it ready,
/// and answers the node's idle stock.
fn idle_stock(
    cell: &Cell,
    at: usize,
    name: &str,
) -> Result<Vec<agentrun_identity::SandboxId>, String> {
    let client = cell.client(0)?;
    cell.block_on(async {
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            let profile = client
                .get_warm_profile(name)
                .await
                .ctx("read the profile")?;
            let value = serde_json::to_value(&profile).ctx("profile")?;
            if value["frozen_ready"].as_u64().unwrap_or(0) >= 1 {
                return Ok::<_, String>(());
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "the profile holds no ready frozen stock: {value}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })?;
    let engine = cell.nodes[at].control()?.engine().clone();
    let mut idle = Vec::new();
    crate::node::until("the node holds idle frozen stock", SETTLE, || {
        idle = engine
            .warm_index()
            .list()
            .into_iter()
            .filter(|stock| stock.frozen && stock.claim.is_none() && stock.held_for_offer.is_none())
            .map(|stock| stock.sandbox_id)
            .collect();
        !idle.is_empty()
    })?;
    Ok(idle)
}

/// The state of a sandbox's row at node `at`.
fn row_state(cell: &Cell, at: usize, id: agentrun_identity::SandboxId) -> String {
    cell.nodes[at].control().map_or_else(
        |_| "no control process".to_owned(),
        |control| {
            control.engine().get(id).map_or_else(
                |error| format!("unreadable: {error}"),
                |view| view.state().short_name().to_owned(),
            )
        },
    )
}

/// V03 (d), (e): the caller of a take leaves. (d) It leaves while the take stands between the
/// exchange of step 4 and the commit of step 7 (its `after_restore` hook held): the take is not
/// cancelled at its node, and the API server kills the sandbox it took. (e) It leaves after the
/// take's answer: the sandbox is the caller's, and nothing ends it.
fn v03_take() -> Outcome {
    if crate::real::is_real() {
        return crate::hooks::v03_take();
    }
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin_flags: [
            "--warm-interval-secs",
            "2",
            "--warm-resolve-spread-secs",
            "1",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let base = cell.registered_base()?;
    cell.block_on(async {
        let profile = model(
            json!({"source": {"kind": "boot", "template": base}, "count": 1, "frozen_count": 1}),
        )?;
        client
            .set_warm_profile("take-pool", &profile)
            .await
            .ctx("set a frozen warm profile")
    })?;
    let take: agentrun_sdk::models::CreateSandboxRequest = model(json!({
        "source": {"kind": "boot", "template": base},
        "delivery": {"warm": "prefer"}
    }))?;
    let controls = std::sync::Arc::clone(&cell.nodes[0].workload.controls);

    // (d) The take stands at its `after_restore` hook, past the exchange; its caller leaves.
    let stock = idle_stock(&cell, 0, "take-pool")?;
    controls.hold_hook(HookPoint::AfterRestore);
    let leaving = {
        let client = client.clone();
        let take = take.clone();
        cell.runtime
            .spawn(async move { client.create_sandbox(&take).await.map(|_| ()) })
    };
    if !controls.wait_hook_held(SETTLE) {
        controls.release_hook();
        let ran = controls.hooks_run.lock().clone();
        let answer = cell.block_on(leaving);
        let left = cell.nodes[0].control()?.engine().warm_index().list();
        return Err(format!(
            "(d) the take never ran its `after_restore` hook; the hooks run: {ran:?}; the create answered {answer:?}; stock {stock:?} then {left:?}"
        ));
    }
    let taken = cell.nodes[0]
        .control()?
        .engine()
        .warm_index()
        .list()
        .into_iter()
        .find(|entry| stock.contains(&entry.sandbox_id) && entry.claim.is_some())
        .map(|entry| entry.sandbox_id);
    leaving.abort();
    // The caller's connection closes before the take answers.
    std::thread::sleep(Duration::from_millis(300));
    controls.release_hook();
    let taken = match taken {
        Some(taken) => taken,
        // The take had left the index at its exchange: the stock that is gone is the taken one.
        None => {
            let left: Vec<_> = cell.nodes[0]
                .control()?
                .engine()
                .warm_index()
                .list()
                .into_iter()
                .map(|entry| entry.sandbox_id)
                .collect();
            *stock
                .iter()
                .find(|id| !left.contains(id))
                .ok_or("(d) no stock was taken")?
        }
    };
    crate::node::until(
        "(d) the API server kills the sandbox its gone caller's take took",
        SETTLE,
        || row_state(&cell, 0, taken) == "ended",
    )
    .map_err(|e| {
        format!(
            "{e}; the taken sandbox's row is `{}`",
            row_state(&cell, 0, taken)
        )
    })?;

    // (e) A take whose answer came: its caller leaving afterwards ends nothing.
    // A take is best effort: a create the stock did not serve (the cell's view of the stock
    // lags its node's) is ended and asked again.
    let mut taken = None;
    for _ in 0..5 {
        idle_stock(&cell, 0, "take-pool")?;
        let answered = cell
            .block_on(client.create_sandbox(&take))
            .ctx("(e) a take")?;
        let served = serde_json::to_value(answered.served_from).ctx("served_from")?;
        let id = id_of(&answered)?;
        if served == json!("warm") {
            taken = Some(id);
            break;
        }
        cell.block_on(client.delete_sandbox(&id))
            .ctx("(e) end a create")?;
        std::thread::sleep(Duration::from_secs(1));
    }
    let id = taken.ok_or("(e) no create was served from warm stock")?;
    drop(client);
    std::thread::sleep(Duration::from_secs(3));
    let owner = cell.client(0)?;
    cell.block_on(async {
        let read = owner.get_sandbox(&id).await.ctx("(e) get")?;
        ensure!(
            state(&read) == "running",
            "(e) the taken sandbox answers `{}`",
            state(&read)
        );
        Ok(())
    })
}

fn v10b() -> Outcome {
    if crate::real::is_real() {
        return crate::hooks::v10b();
    }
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
        // The snapshot's answer waits for no hook of the source that runs on.
        let deadline = std::time::Instant::now() + SETTLE;
        loop {
            let ran = node.workload.controls.hooks_run.lock().clone();
            if ran.contains(&HookPoint::AfterRestore) {
                break;
            }
            ensure!(
                std::time::Instant::now() < deadline,
                "the source never ran its after_restore hook: {ran:?}"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}`",
            state(&read)
        );
        Ok(())
    })
}

/// The test double that refuses the node database's writes: a connection of its own holding the
/// database's write lock, so every write of the control process meets a busy database. Dropped,
/// it gives the lock back.
struct NodeDbLock {
    _held: agentrun_node_store::testkit::HeldWriteLock,
}

impl NodeDbLock {
    fn take(node: &Node) -> Result<NodeDbLock, String> {
        let path = node.configuration.node.system_dir.join("node.sqlite");
        agentrun_node_store::testkit::HeldWriteLock::take(&path)
            .map(|held| NodeDbLock { _held: held })
            .map_err(|e| format!("take the node database's write lock: {e}"))
    }
}

/// The flat memory directory of `node`'s first data directory.
fn flat_root(node: &Node) -> std::path::PathBuf {
    node.configuration
        .node
        .data_dirs()
        .into_iter()
        .next()
        .unwrap_or_else(|| node.configuration.node.system_dir.clone())
        .join("flat-memory")
}

/// Image ID `n` of a vector: a lower `n` is a lower ID.
fn vector_image(n: u8) -> agentrun_node::flat::ImageId {
    let mut bytes = [0x01; 16];
    bytes[15] = n;
    agentrun_node::flat::ImageId::from_uuid(agentrun_identity::Uuid::from_bytes(bytes))
}

/// Generations 1 to `n` of the chain `tag`, each named by objects of its own.
fn vector_generations(tag: &str, n: usize) -> Vec<agentrun_node::flat::GenerationNames> {
    (1..=n)
        .map(|at| {
            let name = |what: &str| {
                agentrun_identity::ObjectDigest::of_bytes(format!("{tag}{at}:{what}").as_bytes())
                    .to_string()
            };
            agentrun_node::flat::GenerationNames {
                owned: name("owned"),
                zero: name("zero"),
                data: Some(name("data")),
                index: None,
            }
        })
        .collect()
}

/// Writes a complete image directory into `dir`: an image of `pages` pages, read only, and
/// last its entry naming `generations` of chain `chain`.
fn write_flat_image(
    dir: &std::path::Path,
    id: agentrun_node::flat::ImageId,
    chain: agentrun_identity::ChainIdentity,
    generations: Vec<agentrun_node::flat::GenerationNames>,
    pages: usize,
) -> Outcome {
    use agentrun_node::flat::{FlatEntry, IMAGE_FILE};
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).ctx("an image directory")?;
    let image = dir.join(IMAGE_FILE);
    std::fs::write(&image, vec![0x5a; pages * 4096]).ctx("an image")?;
    std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o444)).ctx("chmod")?;
    let entry = FlatEntry::describe(dir, id, chain, generations, IMAGE_FILE, Vec::new())
        .ctx("describe an image")?;
    entry.write(dir).ctx("an entry")
}

/// The names under `root`, sorted.
fn names_under(root: &std::path::Path) -> Result<Vec<String>, String> {
    let mut names = std::fs::read_dir(root)
        .ctx("list the flat memory directory")?
        .map(|item| {
            item.map(|item| item.file_name().to_string_lossy().into_owned())
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    Ok(names)
}

/// Whether `image` is the empty base of a length: the image of the empty generation alone, which
/// a restore of a seed makes in its shard and offers under every chain of that length.
fn empty_base(image: &agentrun_node::flat::ImageView) -> bool {
    image.generations == 1
}

/// The catalog's images, the empty bases aside.
fn without_empty_bases(
    view: Vec<agentrun_node::flat::ImageView>,
) -> Vec<agentrun_node::flat::ImageView> {
    view.into_iter()
        .filter(|image| !empty_base(image))
        .collect()
}

/// The names under `root`, the empty bases' directories aside.
fn names_beside_empty_bases(
    root: &std::path::Path,
    catalog: &agentrun_node::flat::FlatCatalog,
) -> Result<Vec<String>, String> {
    let bases: std::collections::BTreeSet<String> = catalog
        .view()
        .iter()
        .filter(|image| empty_base(image))
        .map(|image| image.id.to_string())
        .collect();
    Ok(names_under(root)?
        .into_iter()
        .filter(|name| !bases.contains(name))
        .collect())
}

/// The images a disk guard took between `before` and `after`, the empty bases aside: a restore
/// of a seed makes the empty base of its length, and the guard may take it while no VMM maps it.
fn evicted_beside_empty_bases(
    before: &[agentrun_node::flat::ImageView],
    after: &[agentrun_node::flat::ImageView],
) -> Vec<agentrun_node::flat::ImageId> {
    before
        .iter()
        .filter(|image| !empty_base(image))
        .filter(|image| !after.iter().any(|kept| kept.id == image.id))
        .map(|image| image.id)
        .collect()
}

/// V07: image directories I1 and I2 of chain X (generations 1 to 3), I3 of X (1 to 2), then a
/// reconcile at the control process's start, a second call in the same process, and a restart
/// of the control process within this process. The catalog after each equals the first: I1
/// (the lower ID) offered and I2 removed with its directory, whatever the listing order, and
/// I3 kept as its own chain's entry.
fn v07() -> Outcome {
    crate::real::needs_sim(
        "the scenario writes flat images under the node and reads its flat memory catalog in process; a real node's catalog is in its control process",
    )?;
    // The node's first start claims the directory for this boot of the host: one that names no
    // boot is emptied. The images appear then, and the next process finds them.
    let mut node = Node::standalone("node-a")?;
    let root = flat_root(&node);
    let (i1, i2, i3) = (vector_image(1), vector_image(2), vector_image(3));
    let x = agentrun_identity::ChainIdentity::of_bytes(b"X");
    // I2 first, so the order the directories were made in is not the IDs' order.
    write_flat_image(
        &root.join(i2.to_string()),
        i2,
        x,
        vector_generations("x", 3),
        2,
    )?;
    write_flat_image(
        &root.join(i1.to_string()),
        i1,
        x,
        vector_generations("x", 3),
        2,
    )?;
    write_flat_image(
        &root.join(i3.to_string()),
        i3,
        x,
        vector_generations("x", 2),
        1,
    )?;
    node.restart()?;
    let catalog = std::sync::Arc::clone(node.control()?.engine().flat_memory());
    let first = catalog.view();
    let offered: Vec<_> = first
        .iter()
        .filter(|image| image.offered)
        .map(|image| (image.id, image.generations))
        .collect();
    ensure!(
        offered == [(i1, 3), (i3, 2)] && first.len() == 2,
        "the first reconcile kept {first:?}"
    );
    let on_disk = names_under(&root)?;
    // The mark of this boot of the host stays beside the images.
    let expected = vec![
        ".boot".to_owned(),
        i1.to_string(),
        i3.to_string(),
        "staging".to_owned(),
    ];
    ensure!(
        on_disk == expected,
        "after the first reconcile the directory holds {on_disk:?}"
    );
    let offer = catalog
        .offer(&vector_generations("x", 3))
        .ok_or("no image of X (1 to 3) is offered")?;
    ensure!(offer.id == i1, "X (1 to 3) offers {:?}", offer.id);

    let second = catalog.reconcile();
    ensure!(!second.ran, "a second reconcile ran: {second:?}");
    ensure!(
        catalog.view() == first,
        "the second call changed the catalog: {:?}",
        catalog.view()
    );
    ensure!(
        names_under(&root)? == expected,
        "the second call changed the files"
    );

    node.restart()?;
    let again = node.control()?.engine().flat_memory().view();
    ensure!(
        again == first,
        "after a restart in this process the catalog is {again:?}"
    );
    ensure!(
        names_under(&root)? == expected,
        "the restart's reconcile changed the files"
    );
    v07_held()
}

/// V07, the variant: I1 held by a live execution and incomplete, I2 complete, both of one chain.
/// The reconcile of a restart offers I2 and keeps I1 for its holder, offered to nobody; I1 goes
/// with its directory at its last lease.
fn v07_held() -> Outcome {
    let mut node = Node::standalone("node-b")?;
    let client = node.client()?;
    let (id, chain, generations) = paused_with_chain(&node, &client, 0xc)?;
    let root = flat_root(&node);
    let (i1, i2) = (vector_image(1), vector_image(2));
    write_flat_image(
        &root.join(i1.to_string()),
        i1,
        chain,
        generations.clone(),
        4,
    )?;
    // The catalog takes I1 in at its next reconcile, a restart's; the resume then maps it.
    node.restart()?;
    node.block_on(async {
        let resumed = client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume")?;
        ensure!(
            state(&resumed) == "running",
            "the resume answers `{}`",
            state(&resumed)
        );
        Ok(())
    })?;
    let held = node.control()?.engine().flat_memory().view();
    ensure!(
        held.iter()
            .any(|image| image.id == i1 && image.offered && image.leases == 1),
        "the resumed execution does not hold I1: {held:?}"
    );
    // I2 appears beside it, and I1 loses its seal while its execution maps it.
    write_flat_image(
        &root.join(i2.to_string()),
        i2,
        chain,
        generations.clone(),
        4,
    )?;
    {
        use std::os::unix::fs::PermissionsExt;
        let image = root
            .join(i1.to_string())
            .join(agentrun_node::flat::IMAGE_FILE);
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o644)).ctx("chmod")?;
    }
    node.restart()?;
    let catalog = std::sync::Arc::clone(node.control()?.engine().flat_memory());
    // The resume's restore of the seed made the empty base of its length beside them.
    let view = catalog.view();
    let summary: Vec<_> = without_empty_bases(view.clone())
        .iter()
        .map(|image| (image.id, image.offered, image.leases))
        .collect();
    ensure!(
        summary == [(i1, false, 1), (i2, true, 0)],
        "the reconcile with I1 held and incomplete kept {view:?}"
    );
    let offer = catalog
        .offer(&generations)
        .ok_or("the chain has no offered image")?;
    ensure!(offer.id == i2, "the chain offers {:?}", offer.id);
    // I1's last lease ends with its VMM.
    node.block_on(async {
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })?;
    // The catalog renames the image's directory aside, then removes it: both names go.
    let until = std::time::Instant::now() + Duration::from_secs(30);
    let lingers = || root.join(i1.to_string()).exists() || root.join(format!("{i1}.gone")).exists();
    while lingers() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    ensure!(
        !lingers(),
        "I1 outlived its last lease: {:?}",
        catalog.view()
    );
    let left = names_beside_empty_bases(&root, &catalog)?;
    ensure!(
        left == [".boot".to_owned(), i2.to_string(), "staging".to_owned()],
        "after I1's last lease the directory holds {left:?}"
    );
    let after: Vec<_> = without_empty_bases(catalog.view())
        .iter()
        .map(|image| (image.id, image.offered))
        .collect();
    ensure!(
        after == [(i2, true)],
        "after I1's last lease the catalog is {after:?}"
    );
    Ok(())
}

/// A paused sandbox of `node` whose checkpoint names an encoded memory chain, the chain's
/// document held in the node's publication store as the node's own encode leaves it. Answers
/// the sandbox, the chain and its generations.
fn paused_with_chain(
    node: &Node,
    client: &agentrun_sdk::Client,
    fill: u8,
) -> Result<
    (
        agentrun_sdk::SandboxId,
        agentrun_identity::ChainIdentity,
        Vec<agentrun_node::flat::GenerationNames>,
    ),
    String,
> {
    let id = node.block_on(async {
        let id = id_of(&create_running(client).await?)?;
        crate::r2::pause(client, &id, json!({})).await?;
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
    let encoded = crate::r2::seeded_chain(artifact, fill)?;
    let chain = encoded.identity();
    let generations = agentrun_node::flat::GenerationNames::of_chain(&encoded.document);
    let data = flat_root(node)
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or("the flat memory directory has no data directory")?;
    let store = agentrun_publication::store::PublicationStore::open(&data.join("published"))
        .map_err(|e| e.to_string())?;
    let name = agentrun_artifact_format::ObjectName::Content(
        agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()),
    );
    store
        .write_object(&name, encoded.document.bytes())
        .map_err(|e| e.to_string())?;
    engine
        .settle_memory_encode(artifact, move || Ok(encoded))
        .map_err(|e| e.to_string())?;
    ensure!(
        engine.sandbox_memory_chain(sandbox) == Some(chain),
        "the paused sandbox does not name its chain"
    );
    Ok((id, chain, generations))
}

/// Installs a flat memory image of `generations` of `chain` into `node`'s catalog, as a build
/// would: staged, then renamed into place and indexed. Answers its ID.
fn install_flat(
    node: &Node,
    chain: agentrun_identity::ChainIdentity,
    generations: Vec<agentrun_node::flat::GenerationNames>,
) -> Result<agentrun_node::flat::ImageId, String> {
    let catalog = std::sync::Arc::clone(node.control()?.engine().flat_memory());
    let (id, staged) = catalog.stage().map_err(|e| e.to_string())?;
    write_flat_image(&staged, id, chain, generations, 4)?;
    match catalog.install(&staged).map_err(|e| e.to_string())? {
        agentrun_node::flat::Installed::Offered(installed) if installed == id => Ok(id),
        other => Err(format!("the install answered {other:?}")),
    }
}

/// The restores the simulated host's VMMs were asked for.
fn restores(node: &Node) -> Result<usize, String> {
    Ok(node
        .host
        .sim()?
        .events()
        .iter()
        .filter(|event| event.call == "restore")
        .count())
}

/// Sends one resume of `id` under `key`, with no retry.
fn resume_once(
    api: std::net::SocketAddr,
    id: &agentrun_sdk::SandboxId,
    key: &str,
) -> Result<crate::raw::Answer, String> {
    crate::raw::call(
        api,
        "POST",
        &format!("/v1/sandboxes/{id}:resume"),
        crate::node::TENANT_TOKEN,
        &[("idempotency-key", key)],
        Some(&json!({})),
    )
}

/// Sends one resume of `id` under `key` from a thread of its own.
fn resume_aside(
    node: &Node,
    id: &agentrun_sdk::SandboxId,
    key: &'static str,
) -> std::thread::JoinHandle<Result<crate::raw::Answer, String>> {
    let (api, id) = (node.api, *id);
    std::thread::spawn(move || resume_once(api, &id, key))
}

/// V04: the source of a resume and the disk guard, which evicts idle flat memory images once a
/// filler fills the filesystem past `capacity.disk.evict_above`. An image that the guard took is
/// not offered: the checkpoint's own memory serves the resume. An image that a resume planned is
/// held from its plan on: the guard leaves it wherever the start stands, and evicts it only once
/// the VMM that mapped it is gone. The lease and the eviction never both succeed.
fn v04() -> Outcome {
    use agentrun_vmm_simulated::SIM_DISK_BYTES;
    crate::real::needs_sim(
        "the scenario fills the simulated host's disk to a set fraction and reads the flat memory catalog in process",
    )?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let host = node.host.sim()?;
    let engine = node.control()?.engine().clone();
    let root = flat_root(&node);
    let filler = Some(SIM_DISK_BYTES / 100 * 90);

    // The guard before the plan.
    let (id, chain, generations) = paused_with_chain(&node, &client, 0xa)?;
    let f = install_flat(&node, chain, generations)?;
    let before = restores(&node)?;
    host.fill_disk(filler);
    let before_guard = engine.flat_memory().view();
    let guarded = engine.guard_disk();
    host.fill_disk(None);
    let evicted = evicted_beside_empty_bases(&before_guard, &engine.flat_memory().view());
    ensure!(
        evicted == [f] && !root.join(f.to_string()).exists(),
        "the disk guard did not evict F alone: {guarded:?}, took {evicted:?}"
    );
    let answer = resume_once(node.api, &id, "v04-guard-then-plan")?;
    ensure!(
        answer.status == 200 && answer.body["state"] == json!("running"),
        "the resume without its image answered {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        restores(&node)? == before + 1,
        "the resume without its image did not restore once"
    );
    let view = engine.flat_memory().view();
    ensure!(
        view.iter().all(|image| image.leases == 0) && without_empty_bases(view.clone()).is_empty(),
        "a lease of an image that is gone: {view:?}"
    );

    // The plan before the guard: the guard leaves the image, at the start's first look at the
    // checkpoint and at its restore.
    let (id, chain, generations) = paused_with_chain(&node, &client, 0xb)?;
    let f = install_flat(&node, chain, generations)?;
    let planned = host.break_at("describe_snapshot", Edge::Return, None);
    let leased = host.break_at("restore", Edge::Entry, None);
    let resume = resume_aside(&node, &id, "v04-plan-then-guard");
    for (point, held) in [("plan", &planned), ("restore", &leased)] {
        ensure!(
            held.wait_held(Duration::from_secs(30)),
            "the resume never reached its {point}"
        );
        host.fill_disk(filler);
        let before_guard = engine.flat_memory().view();
        let guarded = engine.guard_disk();
        let evicted = evicted_beside_empty_bases(&before_guard, &engine.flat_memory().view());
        ensure!(
            evicted.is_empty() && root.join(f.to_string()).exists(),
            "the disk guard evicted the image of a resume at its {point}: {guarded:?}, took {evicted:?}"
        );
        if point == "plan" {
            // A start is refused on a full disk; what is asked here is the guard.
            host.fill_disk(None);
            planned.release();
        }
    }
    leased.release();
    let answer = resume
        .join()
        .map_err(|_| "the resume's thread panicked".to_owned())??;
    ensure!(
        answer.status == 200 && answer.body["state"] == json!("running"),
        "the resume over a leased image answered {} {}",
        answer.status,
        answer.body
    );
    let before_guard = engine.flat_memory().view();
    let _ = engine.guard_disk();
    ensure!(
        evicted_beside_empty_bases(&before_guard, &engine.flat_memory().view()).is_empty()
            && root.join(f.to_string()).exists(),
        "the disk guard evicted the image a running VMM maps"
    );
    // The VMM that mapped F ends: its lease goes with it, and then the guard may evict F.
    node.block_on(async {
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })?;
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while engine
        .flat_memory()
        .view()
        .iter()
        .any(|image| image.leases > 0)
        && std::time::Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    let before_guard = engine.flat_memory().view();
    let guarded = engine.guard_disk();
    host.fill_disk(None);
    let evicted = evicted_beside_empty_bases(&before_guard, &engine.flat_memory().view());
    ensure!(
        evicted == [f] && !root.join(f.to_string()).exists(),
        "F stayed after its last lease: {guarded:?}, took {evicted:?}"
    );
    Ok(())
}

/// V10 (c): a seal whose preparation fails after the capture: the node database refuses the
/// checkpoint's record. The sandbox runs on and its operation fails, for a snapshot and for a
/// pause alike: a pause ends its VMM only once its checkpoint is recorded.
fn v10c() -> Outcome {
    crate::real::needs_sim(
        "the scenario holds a snapshot's capture at its return while the node database refuses writes; a real node's write lock is a BEGIN IMMEDIATE transaction on its WAL-mode database, which a test can take, but no hold of a real capture at its return exists",
    )?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    // The snapshot: its capture returns, then every node database write is refused.
    let captured = node.host.hold_at("snapshot", Edge::Return, None)?;
    let snapshot = {
        let client = client.clone();
        node.runtime.spawn(async move {
            client
                .snapshot_sandbox(&id, &model::<SnapshotRequest>(json!({}))?)
                .await
                .map_err(|error| crate::steps::code_of(&error))
        })
    };
    ensure!(
        captured.wait_held(SETTLE),
        "the snapshot never reached its capture"
    );
    let lock = NodeDbLock::take(&node)?;
    captured.release();
    let answer = node
        .block_on(snapshot)
        .map_err(|e| format!("the snapshot's task: {e}"))?;
    drop(lock);
    ensure!(
        answer.is_err(),
        "a snapshot whose seal preparation failed answered {answer:?}"
    );
    node.block_on(async {
        let read = client
            .get_sandbox(&id)
            .await
            .ctx("get after the snapshot")?;
        ensure!(
            state(&read) == "running",
            "the snapshot's sandbox answers `{}`",
            state(&read)
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the sandbox's exec answered {code}");
        Ok(())
    })?;
    ensure!(
        node.live_vmms() == 1,
        "the snapshot's sandbox left {} VMMs",
        node.live_vmms()
    );
    // The same for a pause: the seal fails after the VMM was checkpointed, and the guest is given
    // back.
    let captured = node.host.hold_at("checkpoint", Edge::Return, None)?;
    let pause = {
        let client = client.clone();
        node.runtime.spawn(async move {
            client
                .pause_sandbox(&id, &PauseRequest::default())
                .await
                .map_err(|error| crate::steps::code_of(&error))
        })
    };
    ensure!(
        captured.wait_held(SETTLE),
        "the pause never reached its checkpoint"
    );
    let lock = NodeDbLock::take(&node)?;
    captured.release();
    let answer = node
        .block_on(pause)
        .map_err(|e| format!("the pause's task: {e}"))?;
    drop(lock);
    ensure!(
        answer.is_err(),
        "a pause whose seal preparation failed answered {answer:?}"
    );
    ensure!(
        node.live_vmms() == 1,
        "the pause's sandbox left {} VMMs",
        node.live_vmms()
    );
    node.block_on(async {
        let read = client.get_sandbox(&id).await.ctx("get after the pause")?;
        ensure!(
            state(&read) == "running",
            "the pause's sandbox answers `{}`",
            state(&read)
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(
            code == 0,
            "the sandbox's exec after its pause answered {code}"
        );
        // The store takes writes again, and so does the pause.
        client
            .pause_sandbox(&id, &PauseRequest::default())
            .await
            .ctx("pause again")?;
        until_state(&client, &id, &["paused"], SETTLE).await?;
        Ok(())
    })
}

/// V11: chain A selected and its artifact install failed once (the row stays `selected`); the
/// retry installs A and writes no object of a chain B. Variant 1, a crash before the select:
/// B is encoded, selected and installed. Variant 2, an artifact row that holds a planted chain
/// C: C is repaired to A and the repairs rise by one.
fn v11() -> Outcome {
    use agentrun_publication::selected::Settled;
    crate::real::needs_sim(
        "the scenario fails an artifact install and settles the selected result through the engine in process",
    )?;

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
        // The node's own pass may have come first.
        matches!(
            settled,
            Settled::Installed { encoded: false, .. } | Settled::Gone
        ),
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
    let reset = agentrun_node::EncodeRecord::owed(None, 0);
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

/// The directories under `root` whose name contains `name` and that hold `file`.
fn dirs_holding(root: &std::path::Path, name: &str, file: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().contains(name))
                && path.join(file).is_file()
            {
                found.push(path.clone());
            }
            stack.push(path);
        }
    }
    found
}

/// The files under `root` whose name ends with `suffix`.
fn files_ending(root: &std::path::Path, suffix: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(path),
                Ok(_) if path.to_string_lossy().ends_with(suffix) => found.push(path),
                _ => {}
            }
        }
    }
    found
}

/// A publication step ordered of node `at`'s remote process as its control process orders one.
fn order_step(
    cell: &Cell,
    at: usize,
    fence: u64,
    step: &agentrun_publication::PublicationStep,
) -> Result<String, String> {
    let socket = cell.nodes[at]
        .configuration
        .node
        .run_dir
        .join("remote.sock");
    let channel = agentrun_node::subsystems::RemoteChannel::new(socket);
    let value = serde_json::to_value(step).ctx("a step")?;
    Ok(match channel.publish(fence, &value) {
        Ok(outcome) => outcome.to_string(),
        Err(error) => format!("refused: {error}"),
    })
}

fn v12() -> Outcome {
    use agentrun_publication::{
        ArtifactRow, EncodeOrder, LayoutEntry, MemoryPlan, PublicationStep, SendOrder, StepClass,
    };

    crate::real::needs_sim("the scenario reads the node's engine in process")?;
    // (d)'s target may already hold (a)'s paused sandbox and (c)'s source: its ledger admits the
    // move's room beside them whatever the host's CPUs and `/tmp`.
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: crate::node::sim_room(),
        ..CellSetup::default()
    })?;
    // A step the remote process does not answer is asked again after a second, not fifteen.
    for at in 0..cell.nodes.len() {
        cell.nodes[at].configuration.publication.retry_after_secs = 1;
        cell.nodes[at].crash();
        cell.nodes[at].start_control()?;
    }
    let client = cell.client(0)?;

    // (e) Full captures on Firecracker are refused by the node's configuration, before any
    // guest runs, naming the setting.
    let mut firecracker = cell.nodes[0].configuration.clone();
    firecracker.vmm.backend = Some(agentrun_node_config::Backend::Firecracker);
    firecracker.vmm.firecracker.binary = Some("/opt/agentrun/firecracker".into());
    firecracker.vmm.firecracker.kernel = Some("/opt/agentrun/vmlinux".into());
    firecracker.network.native.enabled = true;
    firecracker.network.native.net_uid = Some(990);
    firecracker.network.native.control_uid = Some(0);
    firecracker.network.native.marks = Some("0x10000-0x1ffff".into());
    firecracker.network.native.claim_directory = Some("/run/agentrun-host".into());
    let keys = |c: &agentrun_node_config::NodeConfiguration| -> Vec<String> {
        match c.validate() {
            Ok(()) => Vec::new(),
            Err(error) => error.violations().iter().map(|v| v.key.clone()).collect(),
        }
    };
    let before = keys(&firecracker);
    firecracker.snapshot.mode = agentrun_node_config::SnapshotMode::Full;
    let after = keys(&firecracker);
    ensure!(
        after
            .iter()
            .filter(|k| !before.contains(k))
            .collect::<Vec<_>>()
            == ["snapshot.mode"],
        "(e) full on Firecracker is refused by {after:?} (before: {before:?})"
    );

    // (a) The closure's memory gains 4096 bytes between its seal and its `encode`.
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let at = busy_node(&cell).ok_or("no node runs the sandbox")?;
    cell.nodes[at].stop_remote();
    let key = agentrun_sdk::IdempotencyKey::parse("v12-a").ctx("key")?;
    let request: PauseRequest = model(json!({"retention": "archived"}))?;
    // The archive's operation is the pause's, whether the pause answered it (202) or the
    // paused record (a pause that sealed before its answer).
    cell.block_on(
        client
            .with_idempotency_key(key.clone())
            .pause_sandbox(&id, &request),
    )
    .ctx("(a) an archived pause")?;
    let sandbox =
        agentrun_identity::SandboxId::parse(&id.to_string()).map_err(|e| e.to_string())?;
    let operation =
        agentrun_identity::OperationId::mutation(sandbox.tenant(), &id.to_string(), key.as_str())
            .uuid()
            .to_string();
    let mut artifact = None;
    crate::node::until("(a) the pause seals", SETTLE, || {
        artifact = cell.nodes[at]
            .control()
            .ok()
            .and_then(|c| c.engine().get(sandbox).ok())
            .and_then(|row| row.checkpoint());
        artifact.is_some()
    })?;
    let artifact = artifact.ok_or("(a) no checkpoint")?;
    let dir = std::path::PathBuf::from(
        cell.nodes[at]
            .control()?
            .engine()
            .checkpoint_record(&artifact)
            .map_err(|e| format!("(a) the checkpoint's record: {e}"))?
            .directory,
    );
    let dir = &dir;
    let memory = dir.join(agentrun_vmm_simulated::MEMORY_FILE);
    {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&memory)
            .ctx("(a) open the closure's memory")?;
        file.write_all(&[0x5a; 4096]).ctx("(a) grow the memory")?;
    }
    cell.nodes[at].start_remote()?;
    let done = cell
        .block_on(client.wait_operation(
            &operation,
            Duration::from_millis(200),
            Duration::from_secs(60),
        ))
        .map_err(|e| {
            let status = cell.nodes[at]
                .control()
                .ok()
                .map(|c| c.engine().publication_status(artifact));
            format!("(a) the pause's operation: {e}; the job: {status:?}")
        })?;
    let done = serde_json::to_value(&done).ctx("operation")?;
    ensure!(
        done["state"] == json!("failed")
            && done["error"]["code"] == json!("publication_failed")
            && done["error"]["retryable"] == json!(false),
        "(a) the archived pause ends {}: {}",
        done["state"],
        done["error"]
    );
    let status = cell.nodes[at]
        .control()?
        .engine()
        .publication_status(artifact)
        .map_err(|e| e.to_string())?;
    if let Some(status) = &status {
        ensure!(
            status.phase == agentrun_node::JobPhase::Failed,
            "(a) the job is {:?}, not failed",
            status.phase
        );
    }
    let read = cell.block_on(client.get_sandbox(&id)).ctx("(a) get")?;
    ensure!(
        state(&read) == "paused" && !read.archived,
        "(a) after the failed archive the sandbox is `{}` (archived {})",
        state(&read),
        read.archived
    );
    ensure!(
        files_ending(&cell.nodes[at].root, ".staging").is_empty(),
        "(a) a laid-out closure was left staged"
    );

    // (b) An `encode` order whose plan disagrees with the artifact's row: a sealed plan of a
    // chain the row does not name.
    let row = ArtifactRow {
        kind: agentrun_artifact_format::ArtifactKind::Snapshot,
        parent: None,
        template: crate::node::TEMPLATE.to_owned(),
        agent_version: agentrun_artifact_format::AgentVersion { major: 1, minor: 2 },
        checkpoint: dir.clone(),
        manifest_file: agentrun_vmm_simulated::CHECKPOINT_FILE.to_owned(),
        layout: vec![
            LayoutEntry {
                name: agentrun_vmm_simulated::CHECKPOINT_FILE.to_owned(),
                size: 1,
                media_type: "application/json".to_owned(),
            },
            LayoutEntry {
                name: agentrun_vmm_simulated::MEMORY_FILE.to_owned(),
                size: 1,
                media_type: "application/octet-stream".to_owned(),
            },
        ],
        memory_chain: None,
        toolkits: None,
        image_reads: None,
    };
    let disagreeing = PublicationStep::Encode(Box::new(EncodeOrder {
        artifact_id: artifact,
        operation_id: agentrun_identity::OperationId::new_create(),
        artifact: Some(row),
        memory: Some(MemoryPlan::Sealed {
            file: agentrun_vmm_simulated::MEMORY_FILE.to_owned(),
            chain: agentrun_identity::ChainIdentity::of_bytes(b"another chain"),
            referenced: Vec::new(),
        }),
        disk: None,
        written_drives: Vec::new(),
        tools: None,
        class: StepClass::Background,
    }));
    let answered = order_step(&cell, at, 1_000_000, &disagreeing)?;
    ensure!(
        answered.contains("not the row's chain") && !answered.contains("\"encoded\""),
        "(b) a plan that disagrees with its row answered {answered}"
    );

    // (c) A `send` naming a laid-out manifest other than the one `encode` answered: the
    // publication of a snapshot, then a send of another manifest of its artifact.
    let source = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let accepted = cell
        .block_on(client.snapshot_sandbox(&source, &model::<SnapshotRequest>(json!({}))?))
        .ctx("(c) snapshot")?;
    if let SnapshotOutcome::Accepted(operation) = accepted {
        let done = cell
            .block_on(client.wait_operation(
                &operation.operation_id,
                Duration::from_millis(200),
                Duration::from_secs(60),
            ))
            .ctx("(c) the snapshot's operation")?;
        let done = serde_json::to_value(&done).ctx("operation")?;
        ensure!(
            done["state"] == json!("succeeded"),
            "(c) the snapshot ends {}: {}",
            done["state"],
            done["error"]
        );
    }
    let encoded = (0..cell.nodes.len())
        .flat_map(|n| {
            files_ending(&cell.nodes[n].root, ".encoded.json")
                .into_iter()
                .map(move |f| (n, f))
        })
        .find(|(_, f)| !f.to_string_lossy().contains(&artifact.to_string()))
        .ok_or("(c) no encoded publication is laid out")?;
    let published = encoded
        .1
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .trim_end_matches(".encoded.json")
                .to_owned()
        })
        .unwrap_or_default();
    let published =
        agentrun_identity::ArtifactId::parse(&published).map_err(|e| format!("(c) {e}"))?;
    let other = PublicationStep::Send(SendOrder {
        artifact_id: published,
        manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"another manifest"),
        uploads: Default::default(),
        peers_only: false,
        granted: Vec::new(),
        repair: None,
    });
    let answered = order_step(&cell, encoded.0, 1_000_000, &other)?;
    ensure!(
        answered.contains("laid-out manifest") && !answered.contains("\"sent\""),
        "(c) a send of another manifest answered {answered}"
    );

    // (d) A held capture whose rounds' record names another checkpoint: a migration of a
    // running sandbox, its held capture taken, and the record beside its checkpoint naming
    // another checkpoint's rounds. The seal refuses the capture: the sandbox does not move.
    let moved = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let source = owner_node(&cell, &moved).ok_or("(d) no node holds the sandbox")?;
    let target = (source + 1) % cell.nodes.len();
    let held = cell.nodes[source]
        .host
        .break_at("checkpoint_held", Edge::Return, None);
    let answer = cell.migrate(&moved.to_string(), &cell.nodes[target].setup.name, "v12-d")?;
    ensure!(
        answer.status < 300,
        "(d) a running migration is refused: {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        held.wait_held(SETTLE),
        "(d) the migration never held the source's VM"
    );
    let staged = dirs_holding(
        &cell.nodes[source].root,
        ".tmp",
        agentrun_vmm_simulated::CHECKPOINT_FILE,
    );
    let Some(staging) = staged.first() else {
        held.release();
        return Err("(d) the held capture is staged nowhere".to_owned());
    };
    let name = staging
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let checkpoint = name
        .trim_start_matches('.')
        .trim_end_matches(".tmp")
        .to_owned();
    let rounds = staging.with_file_name(format!(".{checkpoint}.rounds"));
    std::fs::create_dir_all(&rounds).ctx("(d) the rounds' directory")?;
    std::fs::write(
        rounds.join("rounds.json"),
        serde_json::to_vec(&json!({
            "checkpoint": artifact.to_string(),
            "rounds": 2,
            "in_flight": false,
            "memory_chain": agentrun_identity::ChainIdentity::of_bytes(b"other rounds").to_string(),
        }))
        .ctx("(d) a record")?,
    )
    .ctx("(d) write the rounds' record")?;
    held.release();
    crate::node::until("(d) the refused seal settles", SETTLE, || {
        cell.nodes[source].control().is_ok_and(|control| {
            let sandbox = agentrun_identity::SandboxId::parse(&moved.to_string());
            sandbox.is_ok_and(|sandbox| {
                control
                    .engine()
                    .get(sandbox)
                    .is_ok_and(|view| view.state().short_name() != "pausing")
            })
        })
    })?;
    std::thread::sleep(Duration::from_secs(2));
    let on_target = cell.nodes[target].control().is_ok_and(|control| {
        agentrun_identity::SandboxId::parse(&moved.to_string()).is_ok_and(|sandbox| {
            control
                .engine()
                .get(sandbox)
                .is_ok_and(|view| view.state().short_name() != "ended")
        })
    });
    ensure!(
        !on_target,
        "(d) the target runs the sandbox of a refused capture"
    );
    // A seal that fails gives the guest back to its source; nothing moved.
    cell.block_on(async {
        let read = until_state(&client, &moved, &["running"], SETTLE).await?;
        ensure!(
            read.is_some(),
            "(d) after the refused seal the sandbox is gone"
        );
        let (code, _) = exec(&client, &moved, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "(d) the guest's exec answered {code}");
        Ok(())
    })
}

/// A placement channel of a scheduler of the harness to a cell node: the frames it sends, and
/// the node's frames other than facts.
struct PlacementChannel {
    frames: tokio::sync::mpsc::Sender<agentrun_placement_wire::placement::v1::SchedulerFrame>,
    replies: tonic::Streaming<agentrun_placement_wire::placement::v1::NodeFrame>,
    sequence: u64,
    scheduler: String,
    node_id: String,
    instance_uid: String,
    /// The frames other than facts read while watching the facts, in order, for the next event.
    pending:
        std::collections::VecDeque<agentrun_placement_wire::placement::v1::node_frame::Payload>,
    /// The node's last inventory on the channel.
    inventory: Option<agentrun_fact_wire::node::v1::NodeInventory>,
    /// The last totals its state reports carried.
    totals: Option<agentrun_fact_wire::node::v1::StateTotals>,
    /// Whether the node charges a ticket's offer a network slot.
    native: bool,
}

/// The test template's shape as a ticket or a create asks for it; a network slot on a node
/// with a native network.
fn shape(native: bool) -> Vec<agentrun_fact_wire::node::v1::ResourceEntry> {
    let entry = |name: &str, quantity: u64| agentrun_fact_wire::node::v1::ResourceEntry {
        name: name.to_owned(),
        quantity,
    };
    // Names sorted by byte value.
    let mut entries = vec![
        entry("disk", 1_024 << 20),
        entry("memory", 512 << 20),
        entry("sandbox", 1),
        entry("vcpu", 1_000),
    ];
    if native {
        entries.insert(2, entry("native_network_slots", 1));
    }
    entries
}

impl PlacementChannel {
    /// Opens the channel of a new scheduler instance and waits for its hello's answer.
    async fn open(cell: &Cell, at: usize) -> Result<PlacementChannel, String> {
        use agentrun_fact_wire::node::v1::StateSection;
        use agentrun_placement_wire::placement::v1 as wire;
        let client = placement_client(cell, at).await?;
        let key = node_key(cell, at)?;
        let node_id = key.node_id.to_string();
        let instance_uid = key.incarnation.to_string();
        let scheduler = agentrun_identity::SchedulerInstanceId::new_v7().to_string();
        let (frames, receiver) = tokio::sync::mpsc::channel(64);
        let hello = wire::Hello {
            version: Some(agentrun_placement_wire::PLACEMENT),
            scheduler_instance_id: scheduler.clone(),
            node_id: node_id.clone(),
            instance_uid: instance_uid.clone(),
            stream_epoch: 1,
            sections: vec![StateSection::Totals as i32, StateSection::Tenants as i32],
        };
        frames
            .send(wire::SchedulerFrame {
                sequence: 1,
                payload: Some(wire::scheduler_frame::Payload::Hello(hello)),
            })
            .await
            .ctx("send the hello")?;
        let replies = client
            .open_channel(tonic::codegen::tokio_stream::wrappers::ReceiverStream::new(
                receiver,
            ))
            .await
            .ctx("open the placement channel")?;
        let mut channel = PlacementChannel {
            frames,
            replies,
            sequence: 1,
            scheduler,
            node_id,
            instance_uid,
            pending: std::collections::VecDeque::new(),
            inventory: None,
            totals: None,
            native: native_network(cell, at),
        };
        match channel.event().await? {
            wire::node_frame::Payload::HelloAck(_) => Ok(channel),
            other => Err(format!("the hello is answered {other:?}")),
        }
    }

    async fn send(
        &mut self,
        payload: agentrun_placement_wire::placement::v1::scheduler_frame::Payload,
    ) -> Outcome {
        self.sequence += 1;
        self.frames
            .send(agentrun_placement_wire::placement::v1::SchedulerFrame {
                sequence: self.sequence,
                payload: Some(payload),
            })
            .await
            .ctx("send a frame")
    }

    /// The next frame that is not a fact, within 10 s.
    async fn event(
        &mut self,
    ) -> Result<agentrun_placement_wire::placement::v1::node_frame::Payload, String> {
        self.event_within(Duration::from_secs(10)).await
    }

    /// The next frame that is not a fact, within `bound`; the facts on the way are kept.
    async fn event_within(
        &mut self,
        bound: Duration,
    ) -> Result<agentrun_placement_wire::placement::v1::node_frame::Payload, String> {
        if let Some(kept) = self.pending.pop_front() {
            return Ok(kept);
        }
        let deadline = tokio::time::Instant::now() + bound;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.next_frame(left).await? {
                Some(other) => return Ok(other),
                None if tokio::time::Instant::now() >= deadline => {
                    return Err(format!("no frame of the node within {} s", bound.as_secs()));
                }
                None => {}
            }
        }
    }

    /// Reads one frame within `bound`: a fact is kept and answers `None`, as does no frame;
    /// another frame is answered.
    async fn next_frame(
        &mut self,
        bound: Duration,
    ) -> Result<Option<agentrun_placement_wire::placement::v1::node_frame::Payload>, String> {
        use agentrun_fact_wire::FactPayload;
        use agentrun_placement_wire::placement::v1::node_frame::Payload;
        let Ok(frame) = tokio::time::timeout(bound, self.replies.message()).await else {
            return Ok(None);
        };
        let frame = frame
            .ctx("the placement channel")?
            .ok_or("the placement channel ended")?;
        match frame.payload {
            Some(Payload::Inventory(inventory)) => self.inventory = Some(inventory),
            Some(Payload::State(report)) => self.keep_state(report),
            Some(Payload::CompressedFact(compressed)) => {
                match agentrun_fact_wire::inflate(&compressed).ctx("a compressed fact")? {
                    FactPayload::Inventory(inventory) => self.inventory = Some(*inventory),
                    FactPayload::State(report) => self.keep_state(*report),
                    _ => {}
                }
            }
            None => {}
            Some(other) => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn keep_state(&mut self, report: agentrun_fact_wire::node::v1::StateReport) {
        if let Some(totals) = report.totals {
            self.totals = Some(totals);
        }
    }

    /// The node's live offers, and whether committed plus offered fits its allocatable
    /// quantities, by its last totals against its inventory's catalog.
    fn offers_now(&self) -> Result<(usize, bool), String> {
        let inventory = self
            .inventory
            .as_ref()
            .ok_or("no inventory on the channel")?;
        let totals = self
            .totals
            .as_ref()
            .ok_or("no state totals on the channel")?;
        let catalog = inventory
            .catalog
            .as_ref()
            .ok_or("the inventory has no catalog")?;
        let allocatable = inventory
            .allocatable
            .as_ref()
            .map(|vector| vector.entries.as_slice())
            .unwrap_or_default();
        let held = |vector: &Option<agentrun_fact_wire::node::v1::OccupancyVector>,
                    ordinal: u32| {
            vector.as_ref().map_or(0, |vector| {
                vector
                    .entries
                    .iter()
                    .filter(|entry| entry.catalog_ordinal == ordinal)
                    .map(|entry| entry.quantity)
                    .sum::<u64>()
            })
        };
        let fits = catalog
            .descriptors
            .iter()
            .enumerate()
            .all(|(ordinal, descriptor)| {
                let ordinal = u32::try_from(ordinal).unwrap_or(u32::MAX);
                let ceiling = allocatable
                    .iter()
                    .find(|entry| entry.name == descriptor.name)
                    .map_or(0, |entry| entry.quantity);
                held(&totals.committed, ordinal).saturating_add(held(&totals.offered, ordinal))
                    <= ceiling
            });
        Ok((totals.live_offers as usize, fits))
    }

    /// The live offers once they read `want`, watching the state reports up to 5 s; what they
    /// read at the bound otherwise. Frames other than facts are kept for the next event.
    async fn offers(&mut self, want: (usize, bool)) -> Result<(usize, bool), String> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(now) = self.offers_now()
                && now == want
            {
                return Ok(now);
            }
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return self.offers_now();
            }
            if let Some(other) = self.next_frame(left).await? {
                self.pending.push_back(other);
            }
        }
    }

    /// Every reading of the live offers the state reports give over `window`, the first the
    /// current one.
    async fn watch_offers(&mut self, window: Duration) -> Result<Vec<(usize, bool)>, String> {
        let mut seen = vec![self.offers_now()?];
        let deadline = tokio::time::Instant::now() + window;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return Ok(seen);
            }
            if let Some(other) = self.next_frame(left).await? {
                self.pending.push_back(other);
            }
            let now = self.offers_now()?;
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
    }

    /// A ticket of `operation` at `generation` for the test template's shape.
    fn ticket(
        &self,
        operation: agentrun_identity::OperationId,
        generation: u64,
        tenant: agentrun_identity::TenantId,
    ) -> Result<agentrun_placement_wire::placement::v1::WaitTicket, String> {
        use agentrun_fact_wire::node::v1 as facts;
        let entries = shape(self.native);
        Ok(agentrun_placement_wire::placement::v1::WaitTicket {
            meanings: meanings(&entries)?,
            ticket_id: agentrun_identity::Uuid::now_v7().to_string(),
            operation_id: operation.to_string(),
            node_id: self.node_id.clone(),
            instance_uid: self.instance_uid.clone(),
            scheduler_instance_id: self.scheduler.clone(),
            resource_request: Some(facts::ResourceVector { entries }),
            generation,
            domain_id: "default".to_owned(),
            tenant_id: tenant.to_string(),
            ..Default::default()
        })
    }
}

/// V14: an old offer's late decline after its replacement frees nothing, and the new offer is
/// redeemed; the variant where a higher generation's ticket replaces a live offer.
fn v14() -> Outcome {
    use agentrun_placement_wire::placement::v1 as wire;
    use wire::node_frame::Payload as Node;
    use wire::scheduler_frame::Payload as Send;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin: false,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    cell.block_on(async {
        let mut channel = PlacementChannel::open(&cell, 0).await?;
        let operation = agentrun_identity::OperationId::new_create();
        let ticket = channel.ticket(operation, 1, tenant)?;
        channel.send(Send::EnqueueTicket(ticket)).await?;
        let Node::TicketAck(_) = channel.event().await? else {
            return Err("the ticket is not acknowledged".to_owned());
        };
        let Node::ReadyOffer(o1) = channel.event().await? else {
            return Err("the ticket is not offered".to_owned());
        };
        ensure!(
            (1_800..=2_200).contains(&o1.remaining_ttl_ms),
            "o1's TTL is {} ms",
            o1.remaining_ttl_ms
        );
        let o1_offers = channel.offers((1, true)).await?;
        ensure!(o1_offers == (1, true), "o1: {o1_offers:?}");
        // o1 expires unredeemed: its room goes back once and its ticket ends with it. The
        // operation's next ticket, of the same generation, is offered anew (o2).
        let ended = loop {
            match channel.event().await? {
                Node::TicketTerminated(ended) => break ended,
                Node::ReadyOffer(offer) => {
                    return Err(format!("offered again with no new ticket: {offer:?}"));
                }
                _ => {}
            }
        };
        ensure!(
            ended.reason == wire::TicketTerminalReason::TicketExpired as i32
                && ended.operation_id == o1.operation_id,
            "o1's expiry ends its ticket as {ended:?}"
        );
        let ticket = channel.ticket(operation, 1, tenant)?;
        channel.send(Send::EnqueueTicket(ticket)).await?;
        let o2 = loop {
            match channel.event().await? {
                Node::ReadyOffer(offer) => break offer,
                Node::TicketTerminated(ended) => {
                    return Err(format!("the second ticket ended: {ended:?}"));
                }
                _ => {}
            }
        };
        ensure!(
            o2.operation_id == o1.operation_id,
            "o2 names another operation"
        );
        let (offers, fits) = channel.offers((1, true)).await?;
        ensure!(
            offers == 1 && fits,
            "after o2 the node holds {offers} offers (fits: {fits})"
        );
        // The late decline of o1 frees nothing: o2 stays live.
        channel
            .send(Send::DeclineOffer(wire::OfferDisposition {
                operation_id: operation.to_string(),
                offer_id: o1.offer_id.clone(),
            }))
            .await?;
        // The steady check watches the state reports for 300 ms, within o2's 2 s life.
        let seen = channel.watch_offers(Duration::from_millis(300)).await?;
        ensure!(
            seen.iter().all(|now| *now == (1, true)),
            "the late decline of o1 moved the offers: {seen:?}"
        );
        // o2 is redeemed and never refused for the room it protects.
        let client = placement_client(&cell, 0).await?;
        let mut create = try_create(&cell, 0, operation)?;
        create.scheduler_instance_id = channel.scheduler.clone();
        let redeemed = client
            .create_with_offer(wire::CreateWithOfferRequest {
                version: None,
                offer: Some(o2.clone()),
                resource_request: create.resource_request.clone(),
                meanings: create.meanings.clone(),
                workload: create.workload.clone(),
                scheduler_instance_id: channel.scheduler.clone(),
                budget_ms: create.budget_ms,
                ..Default::default()
            })
            .await;
        let agentrun_cp_placement::client::CallOutcome::Answered(reply) = redeemed else {
            return Err(format!("the redeem of o2 had no answer: {redeemed:?}"));
        };
        ensure!(
            matches!(
                reply.outcome,
                Some(
                    wire::create_reply::Outcome::Creating(_)
                        | wire::create_reply::Outcome::Ready(_)
                )
            ),
            "the redeem of o2 answers {reply:?}"
        );
        let settled = loop {
            if let Node::CreateSettled(settled) =
                channel.event_within(Duration::from_secs(40)).await?
            {
                break settled;
            }
        };
        ensure!(
            matches!(settled.outcome, Some(wire::create_reply::Outcome::Ready(_))),
            "the redeemed create settles {settled:?}"
        );
        let (offers, fits) = channel.offers((0, true)).await?;
        ensure!(
            offers == 0 && fits,
            "after the redeem {offers} offers stay (fits: {fits})"
        );

        // The variant: a ticket of generation 2 replaces the live offer of generation 1.
        let operation = agentrun_identity::OperationId::new_create();
        let ticket = channel.ticket(operation, 1, tenant)?;
        channel.send(Send::EnqueueTicket(ticket)).await?;
        let Node::TicketAck(_) = channel.event().await? else {
            return Err("the variant's ticket is not acknowledged".to_owned());
        };
        let Node::ReadyOffer(old) = channel.event().await? else {
            return Err("the variant's ticket is not offered".to_owned());
        };
        let ticket = channel.ticket(operation, 2, tenant)?;
        channel.send(Send::EnqueueTicket(ticket)).await?;
        let mut superseded = false;
        let mut acknowledged = false;
        let mut next = None;
        while !(superseded && acknowledged && next.is_some()) {
            match channel.event().await? {
                Node::TicketTerminated(ended) => {
                    ensure!(
                        ended.reason == wire::TicketTerminalReason::GenerationSuperseded as i32,
                        "generation 1's ticket ends {ended:?}"
                    );
                    superseded = true;
                }
                Node::TicketAck(_) => acknowledged = true,
                Node::ReadyOffer(offer) => {
                    ensure!(
                        offer.generation == 2,
                        "an offer of generation {} after the replacement",
                        offer.generation
                    );
                    next = Some(offer);
                }
                other => return Err(format!("the replacement answers {other:?}")),
            }
        }
        let after = channel.offers((1, true)).await?;
        ensure!(after == (1, true), "after the replacement: {after:?}");
        // A late decline of the old offer leaves generation 2's ticket and offer.
        channel
            .send(Send::DeclineOffer(wire::OfferDisposition {
                operation_id: operation.to_string(),
                offer_id: old.offer_id.clone(),
            }))
            .await?;
        let seen = channel.watch_offers(Duration::from_millis(300)).await?;
        ensure!(
            seen.iter().all(|now| *now == (1, true)),
            "the old offer's late decline moved the offers: {seen:?}"
        );
        // A redeem of the old offer is refused; a replay of generation 1 is stale.
        let refused = client
            .create_with_offer(wire::CreateWithOfferRequest {
                version: None,
                offer: Some(old),
                resource_request: create.resource_request.clone(),
                meanings: create.meanings.clone(),
                workload: create.workload.clone(),
                scheduler_instance_id: channel.scheduler.clone(),
                budget_ms: create.budget_ms,
                ..Default::default()
            })
            .await;
        let agentrun_cp_placement::client::CallOutcome::Answered(reply) = refused else {
            return Err(format!(
                "the redeem of the old offer had no answer: {refused:?}"
            ));
        };
        ensure!(
            rejection_code(&reply) == "REJECTION_CODE_OFFER_INVALID_OR_EXPIRED",
            "the redeem of the old offer answers {reply:?}"
        );
        let ticket = channel.ticket(operation, 1, tenant)?;
        channel.send(Send::EnqueueTicket(ticket)).await?;
        match channel.event().await? {
            Node::TicketRejected(rejected) => ensure!(
                rejected.code == wire::RejectionCode::StaleGeneration as i32,
                "a replay of generation 1 is refused {rejected:?}"
            ),
            other => return Err(format!("a replay of generation 1 answers {other:?}")),
        }
        let after = channel.offers((1, true)).await?;
        ensure!(after == (1, true), "after the stale replay: {after:?}");
        Ok(())
    })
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

/// Where a node commits a replica's round.
const REPLICA_COMMIT_PATH: &str = "/internal/v1/replicas:commit";

fn v16() -> Outcome {
    crate::real::needs_sim("the scenario reads the node's engine in process")?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        links: true,
        tenant: "replica_period_secs = 30".to_owned(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let link = &cell.links[0].to_cell;
    link.hold(REPLICA_COMMIT_PATH);
    let created = cell.block_on(create_running(&client))?;
    ensure!(
        created.survives_node_failure,
        "a sandbox of a tenant whose policy sets a replica period is not protected, so no replica commit exists"
    );
    let id = id_of(&created)?;
    // A round's commit is held on the node's path to the cell: the round is published, and the
    // commit the next pass sends waits on the link. (The simulated guest uses no CPU time, so
    // only its first round is busy: that round is the one delayed.)
    let started = std::time::Instant::now();
    while replica_stage(&cell, 0, &id).as_deref() != Some("committing") || link.holds() == 0 {
        ensure!(
            started.elapsed() < Duration::from_secs(120),
            "no round reaches its commit"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let delay = Duration::from_secs(45);
    link.delay(delay);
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
    crate::node::until(
        "the node pauses the sandbox at its deadline",
        SETTLE,
        || node_state(&cell, &id) == "paused_local_ready",
    )
    .map_err(|why| format!("{why}: the node holds it `{}`", node_state(&cell, &id)))?;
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
    // Decided before any node runs: the late target execution is the simulated host's injected
    // spawn failure.
    crate::real::needs_sim(
        "the late target execution is a spawn failure the simulated host injects",
    )?;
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
    // The closure is held by its peers alone while the source's answers are dropped: the
    // candidates import it from the source, whose view of the members must name them first.
    cell.until_peers_known()?;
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

/// The state of `id`'s row on node 0, read on the node's own control listener (which the cell's
/// cut links do not cross): `none` where it answers no record.
fn node_state(cell: &Cell, id: &agentrun_sdk::SandboxId) -> String {
    let Some(tenant) = cell.tenant else {
        return "no tenant".to_owned();
    };
    match cell.nodes[0].sandbox_record(&id.to_string(), tenant.as_str()) {
        Ok(Some(record)) => record["state"].as_str().unwrap_or("unnamed").to_owned(),
        Ok(None) => "none".to_owned(),
        Err(error) => format!("unreadable: {error}"),
    }
}

/// Creates a sandbox and pauses it archived; answers once the node holds its archive at the
/// commit (`archiving`), whose request the link holds until the caller cuts or changes the link.
fn archive_until_committing(cell: &Cell) -> Result<agentrun_sdk::SandboxId, String> {
    let client = cell.client(0)?;
    let link = &cell.links[0].to_cell;
    link.hold(COMMIT_PATH);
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
        if state == "archiving" && link.holds() > 0 {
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
        node_state(&cell, &id) == "terminal_local"
    })
    .map_err(|why| format!("{why}: the node holds it `{}`", node_state(&cell, &id)))?;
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
    crate::raw::conforms::<agentrun_internal_api::models::StoreArchiveAbandon>(
        &abandon,
        "stale abandon",
    )?;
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
    cell.activate_stand_in_tools("python")?;
    // Documents that decode, over objects that nobody stored: the control plane reads no origin.
    let version = agentrun_artifact_format::test_support::overlay("python");
    let mut copies = std::collections::BTreeMap::new();
    for blob in version.root.blobs.iter().chain(&version.layer.blobs) {
        let copy = format!("0190f000aaaa7bbb8ccc0000000000{:02x}", copies.len() + 1);
        copies.entry(blob.digest.to_string()).or_insert(copy);
    }
    let chain = agentrun_identity::ObjectDigest::of_bytes(version.chain.bytes()).to_string();
    let copy = |name: &str| json!({"name": name, "copy": copies.get(name)});
    let registration: agentrun_sdk::models::TemplateRegistration = model(json!({
        "backend": "simulated",
        "manifest_digest": version.root.digest().to_string(),
        "manifest": agentrun_artifact_format::test_support::json(&version.root),
        "chain": String::from_utf8_lossy(version.chain.bytes()),
        "lower_manifests": [agentrun_artifact_format::test_support::json(&version.layer)],
        "origin": "origin-a",
        "root": copy(&chain),
        "copies": copies.keys().map(|name| copy(name)).collect::<Vec<_>>()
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

/// The objects of the cell's origin.
fn origin_objects(cell: &Cell) -> std::collections::BTreeSet<String> {
    files_ending(&cell.root.join("origin"), "")
        .into_iter()
        .map(|path| path.display().to_string())
        .collect()
}

fn closure_export_import() -> Outcome {
    // A running sandbox moved by a migration: its source exports the closure to the target
    // over the peer transport (the origin carries none of it), the target imports it into its
    // own store and restores it locally. The simulated guest keeps its files beside its VMM,
    // not in its memory, so the restore is checked by its run and its exec.
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let id = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    let source = owner_node(&cell, &id).ok_or("no node holds the sandbox")?;
    let target = (source + 1) % 2;
    // A node states its peer endpoint only once its remote process opened it, after its first
    // registration: a move asked before that has no node to go to.
    cell.until_peers_known()?;
    let before = origin_objects(&cell);
    let answer = cell.migrate(&id.to_string(), &cell.nodes[target].setup.name, "f16")?;
    ensure!(
        answer.status < 300,
        "a running migration is refused: {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        answer.body["status"] != "failed",
        "the migration ended before it began: {}",
        answer.body
    );
    crate::node::until("the target holds the sandbox", SETTLE, || {
        owner_node(&cell, &id) == Some(target)
    })
    .map_err(|error| {
        // The same key answers the operation it began, with how it ended.
        let ended = cell.migrate(&id.to_string(), &cell.nodes[target].setup.name, "f16");
        format!(
            "{error}; the migration: {:?}",
            ended.map(|answer| answer.body)
        )
    })?;
    cell.block_on(async {
        until_state(&client, &id, &["running"], SETTLE).await?;
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the moved guest's exec answered {code}");
        Ok(())
    })?;
    ensure!(
        cell.nodes[source].live_vmms() == 0,
        "the source still runs a VMM after the move"
    );
    let added: Vec<String> = origin_objects(&cell).difference(&before).cloned().collect();
    ensure!(
        added.is_empty(),
        "the closure went through the origin: {added:?}"
    );
    // The target restored from its own copy: the closure's objects are in its store.
    let imported = files_ending(&cell.nodes[target].root, "")
        .into_iter()
        .filter(|path| path.to_string_lossy().contains("published"))
        .count();
    ensure!(imported > 0, "the target's store holds nothing it imported");
    Ok(())
}
