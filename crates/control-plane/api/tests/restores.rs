//! What a create that restores is asked of which node: the version and the checkpoint its template
//! resolves to, the size it was captured with, and the refusals that come before any node.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_placement::engine::PlaceRequest;
use agentrun_scheduling::{MEMORY, VCPU};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use support::acts::{Act, Acts};
use support::life::Faulty;
use support::*;

async fn create(cell: &Cell, token: &str, body: Value) -> Reply {
    cell.call(Method::POST, "/v1/sandboxes", Some(token), Some(body))
        .await
}

/// A restore of the startup checkpoint of `template`.
fn startup(template: &str) -> Value {
    json!({"source": {"kind": "restore", "from": {"kind": "startup"}, "template": template}})
}

/// A restore of `snapshot`, a sandbox of `template`.
fn snapshot(snapshot: &str, template: &str) -> Value {
    json!({"source": {
        "kind": "restore", "from": {"kind": "snapshot", "snapshot": snapshot}, "template": template
    }})
}

/// The last request the placement step got, and the workload it carries.
fn asked(cell: &Cell) -> (PlaceRequest, Value) {
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload = serde_json::from_slice(&request.workload).unwrap();
    (request, workload)
}

fn placed(cell: &Cell) -> usize {
    cell.placer.requests.lock().len()
}

/// The checkpoint a workload restores.
fn restored(workload: &Value) -> &str {
    workload["start"]["source"]["ready"]["artifact_id"]
        .as_str()
        .unwrap()
}

const SMALL: Checkpoint = Checkpoint {
    n: 1,
    vcpus: 1,
    mem_mib: 512,
    revision: 1,
};

/// A restore of a name takes the highest version that has a checkpoint, at the checkpoint's size;
/// a boot takes the latest. A restore that finds none says so, and nothing is booted for it.
#[tokio::test]
async fn a_restore_takes_the_highest_prepared_version_and_never_boots_in_its_place() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let first = register_template(&cell.store, owner, "python", 1).await;
    let checkpoint = prepare(&cell.store, owner, &first, SMALL).await;
    let second = register_template(&cell.store, owner, "python", 2).await;
    let name = format!("{owner}/python");

    let reply = create(&cell, TENANT_TOKEN, startup(&name)).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    assert_eq!(reply.body["served_from"], "snapshot");
    let (request, workload) = asked(&cell);
    assert_eq!(restored(&workload), checkpoint);
    assert_eq!(
        workload["start"]["registered"]["artifact_id"],
        first.as_str()
    );
    let charged = |of| request.request.get(of);
    assert_eq!((charged(VCPU), charged(MEMORY)), (1_000, 512 << 20));
    let needs = &request.constraints;
    assert_eq!(needs.cpu_template.as_deref(), Some("t2"));
    assert_eq!(needs.restore_format.as_ref().unwrap().revision, 1);
    assert_eq!(needs.agent_wire_major, Some(1));
    assert_eq!(needs.origin.as_deref(), Some("o1"));

    let boot = json!({"source": {"kind": "boot", "template": name}});
    let reply = create(&cell, TENANT_TOKEN, boot).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let (request, workload) = asked(&cell);
    assert_eq!(
        workload["start"]["registered"]["artifact_id"],
        second.as_str()
    );
    assert_eq!(request.request.get(VCPU), 2_000);

    let before = placed(&cell);
    let unprepared = create(&cell, TENANT_TOKEN, startup(&format!("{name}@2"))).await;
    assert_eq!(
        unprepared.status,
        StatusCode::CONFLICT,
        "{}",
        unprepared.body
    );
    assert_eq!(unprepared.body["code"], "snapshot_not_ready");
    assert_eq!(unprepared.body["retryable"], false);
    let message = unprepared.body["message"].as_str().unwrap();
    assert!(message.contains("python@2"), "{message}");
    let unknown = startup(&format!("{owner}/nowhere"));
    let unknown = create(&cell, TENANT_TOKEN, unknown).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);
    assert_eq!(placed(&cell), before);
    let pinned = create(&cell, TENANT_TOKEN, startup(&format!("{name}@1"))).await;
    assert_eq!(pinned.status, StatusCode::CREATED, "{}", pinned.body);
}

/// A checkpoint no node reads may be read again when nodes come back: the refusal is one that a
/// retry can change, and it says nothing of the cell's machines.
#[tokio::test]
async fn a_checkpoint_of_a_format_no_node_reads_is_refused_for_now() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    let newer = Checkpoint {
        revision: 9,
        ..SMALL
    };
    prepare(&cell.store, owner, &version, newer).await;
    let reply = create(&cell, TENANT_TOKEN, startup(&format!("{owner}/python"))).await;
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        reply.body
    );
    assert_eq!(reply.body["code"], "snapshot_not_restorable");
    assert_eq!(reply.body["retryable"], true);
    let message = reply.body["message"].as_str().unwrap();
    for detail in ["simulated", "revision", "t2", "nodea"] {
        assert!(!message.contains(detail), "{message}");
    }
    assert_eq!(placed(&cell), 0);
}

/// What a guest sees of its network is in the checkpoint; what it may reach is not. Were a policy
/// part of the choice, each would need a checkpoint of its own.
#[tokio::test]
async fn another_policy_restores_the_same_checkpoint_and_another_guest_network_does_not() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    prepare(&cell.store, owner, &version, SMALL).await;
    let policy = json!({"allow": {"mode": "none"}, "deny": []});
    let path = "/v1/network-policies/closed/versions/v1";
    let stored = cell
        .call(Method::PUT, path, Some(TENANT_TOKEN), Some(policy))
        .await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.body);
    let plain = create(&cell, TENANT_TOKEN, startup(&format!("{owner}/python"))).await;
    assert_eq!(plain.status, StatusCode::CREATED, "{}", plain.body);
    let first = restored(&asked(&cell).1).to_owned();

    let under = |adapter: u32| {
        let mut body = startup(&format!("{owner}/python"));
        body["network"] = json!({
            "egress_mode": "native", "adapter_profile_version": adapter,
            "inspection": "http_tls_sni",
            "policy": {"restrictions": [{"policy_id": "closed", "version": "v1"}]},
            "dns": {"servers": [{"address": "192.0.2.53"}]},
        });
        body
    };
    let closed = create(&cell, TENANT_TOKEN, under(1)).await;
    assert_eq!(closed.status, StatusCode::CREATED, "{}", closed.body);
    let (_, workload) = asked(&cell);
    assert_eq!(restored(&workload), first);
    let pins = &workload["network"]["policy"]["restrictions"];
    assert_eq!(pins[0]["reference"]["policy_id"], "closed", "{pins}");

    let before = placed(&cell);
    let other = create(&cell, TENANT_TOKEN, under(2)).await;
    assert_eq!(other.status, StatusCode::BAD_REQUEST, "{}", other.body);
    assert_eq!(placed(&cell), before);
}

/// The size of a restored guest is in its memory: it is charged that, whatever the cell's defaults
/// are, and held to the tenant's plan.
#[tokio::test]
async fn a_restore_of_a_snapshot_has_the_size_it_was_captured_with() {
    let cell = Cell::with(
        store_router(),
        "sandbox_vcpus_max = 1\nsandbox_mem_mib_max = 1024",
    )
    .await;
    let large = Checkpoint {
        n: 2,
        vcpus: 3,
        mem_mib: 1_536,
        revision: 1,
    };
    let own = ready_checkpoint(&cell.store, cell.tenant(), large).await;
    let mut body = snapshot(&own, "base");
    let reply = create(&cell, TENANT_TOKEN, body.clone()).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let (request, workload) = asked(&cell);
    assert_eq!(restored(&workload), own);
    let charged = |of| request.request.get(of);
    assert_eq!((charged(VCPU), charged(MEMORY)), (3_000, 1_536 << 20));
    assert_eq!(request.constraints.cpu_template.as_deref(), Some("t2"));
    // A command is the template's; the request may only ask that it starts anew.
    body["restart_application"] = json!(true);
    let restarted = create(&cell, TENANT_TOKEN, body).await;
    assert_eq!(restarted.status, StatusCode::CREATED, "{}", restarted.body);
    assert_eq!(asked(&cell).1["restart_application"], true);

    // Another tenant's plan is one vCPU: below the default size, and enough for a small snapshot.
    let globex = cell.server.tenants()["globex"];
    let before = placed(&cell);
    let foreign = create(&cell, OTHER_TOKEN, snapshot(&own, "base")).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    let above = Checkpoint {
        n: 3,
        vcpus: 2,
        mem_mib: 1_024,
        revision: 1,
    };
    let above = ready_checkpoint(&cell.store, globex, above).await;
    let refused = create(&cell, OTHER_TOKEN, snapshot(&above, "base")).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert_eq!(placed(&cell), before);
    let small = Checkpoint { n: 4, ..SMALL };
    let small = ready_checkpoint(&cell.store, globex, small).await;
    let reply = create(&cell, OTHER_TOKEN, snapshot(&small, "base")).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
}

/// The checkpoint of an archived sandbox is that sandbox, and no snapshot of its tenant's: whoever
/// started a second one from it would have two of it.
#[tokio::test]
async fn an_archive_is_no_snapshot() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    prepare(&cell.store, owner, &version, SMALL).await;
    let (id, runs) = (cell.create().await, cell.create().await);
    cell.nodes[0]
        .records
        .lock()
        .get_mut(&id.to_string())
        .unwrap()
        .state = agentrun_internal_api::models::NodeSandboxLifecycle::PausedLocalReady;
    let anchor = cell.archive(&cell.nodes[0], &id, None).await;
    let archive = anchor["artifact_id"].as_str().unwrap();
    let listed = cell
        .call(Method::GET, "/v1/snapshots", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    // The template's own is one.
    let snapshots = listed.body["snapshots"].as_array().unwrap();
    assert!(!snapshots.is_empty());
    assert!(snapshots.iter().all(|s| s["artifact_id"] != archive));

    let before = placed(&cell);
    let name = format!("{owner}/python");
    let second = create(&cell, TENANT_TOKEN, snapshot(archive, &name)).await;
    assert_eq!(second.status, StatusCode::NOT_FOUND, "{}", second.body);
    assert_eq!(placed(&cell), before);
    let path = format!("/v1/sandboxes/{runs}:rollback");
    let body = Some(json!({"snapshot_id": archive}));
    let back = cell
        .call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &key("b"))
        .await;
    assert_eq!(back.status, StatusCode::NOT_FOUND, "{}", back.body);
    let verbs = cell.nodes[0].verbs.lock();
    assert!(verbs.iter().all(|(verb, _)| verb != "rollback"));
}

/// A caller that tries many ends from one snapshot asks the store for it once in a while.
#[tokio::test]
async fn rollbacks_to_one_snapshot_read_it_once() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let of = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let snapshot = ready_checkpoint(&cell.store, cell.tenant(), of).await;
    let transport = Faulty::new(&cell);
    let replica = cell.replica(&transport, "").await;
    transport.take();
    let back = async |token: &str, name: &str| {
        let path = format!("/v1/sandboxes/{id}:rollback");
        let body = json!({"snapshot_id": snapshot});
        let headers = key(name);
        call_at(
            &replica.router(),
            Method::POST,
            &path,
            Some(token),
            Some(body),
            &headers,
        )
        .await
    };
    for name in ["r-1", "r-2", "r-3"] {
        let done = back(TENANT_TOKEN, name).await;
        assert_eq!(done.status, StatusCode::OK, "{}", done.body);
        assert_eq!(done.body["sandbox_id"], id.to_string());
    }
    let calls = transport.take();
    let reads = calls.iter().filter(|call| call.contains("artifacts"));
    assert_eq!(reads.count(), 1, "{calls:?}");
    // What is kept is the reader's own.
    let foreign = back(OTHER_TOKEN, "r-4").await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
}

/// Who does not hear how a rollback ended sends it again under its key: the node knows it by that,
/// and rolls back once.
#[tokio::test]
async fn a_rollback_answers_what_its_node_said_and_one_without_an_answer_is_sent_again() {
    let of = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let refuse = |status, code, retryable| Some(Act::Refuse(status, code, retryable));
    for (act, status, code) in [
        (None, 409, "explicit_resume_required"),
        (
            refuse(StatusCode::CONFLICT, "lifecycle_conflict", false),
            409,
            "lifecycle_conflict",
        ),
        (
            refuse(StatusCode::SERVICE_UNAVAILABLE, "owner_unavailable", true),
            503,
            "owner_unavailable",
        ),
        (Some(Act::EffectThenDrop), 503, "owner_unavailable"),
    ] {
        let cell = Cell::new().await;
        let id = cell.create().await;
        let snapshot = ready_checkpoint(&cell.store, cell.tenant(), of).await;
        let back = async || {
            let path = format!("/v1/sandboxes/{id}:rollback");
            let body = Some(json!({"snapshot_id": snapshot}));
            cell.call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &key("b"))
                .await
        };
        let is_archived = act.is_none();
        let lost = matches!(act, Some(Act::EffectThenDrop));
        if is_archived {
            cell.archive(&cell.nodes[0], &id, None).await;
        }
        let peers = Acts::over(&cell);
        if let Some(act) = act {
            peers.next("nodea POST rollback", act);
        }
        let refused = back().await;
        assert_eq!(refused.status.as_u16(), status, "{}", refused.body);
        assert_eq!(refused.body["code"], code, "{}", refused.body);
        assert_eq!(refused.body["retryable"], status == 503, "{code}");
        assert!(peers.played());
        if status == 503 {
            let again = back().await;
            assert_eq!(again.status, StatusCode::OK, "{}", again.body);
            let replayed = again.header("idempotency-replayed");
            assert_eq!(replayed, lost.then_some("true"));
        }
    }
}
