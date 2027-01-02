//! What a create hands the node that starts it: the version and the checkpoint it resolved, the
//! application the version declares, its mounts, and what a node must present to run it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::engine::{Born, PlaceRequest, Placed, Reason};
use agentrun_identity::{InstanceId, NodeId, OperationId, SandboxId, Uuid};
use agentrun_scheduling::{AdmissionGeneration, DISK, MEMORY, NodeKey, Unplaced, VCPU};
use axum::body::Body;
use axum::extract::Request;
use axum::response::IntoResponse;
use http::{Method, StatusCode};
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::life::Calls;
use support::*;
use tower::ServiceExt;

async fn create(cell: &Cell, token: &str, body: Value) -> Reply {
    cell.call(Method::POST, "/v1/sandboxes", Some(token), Some(body))
        .await
}

/// Creates `body` for the cell's tenant; what the placement step was asked, and the workload.
async fn started(cell: &Cell, body: Value) -> (PlaceRequest, Value) {
    let reply = create(cell, TENANT_TOKEN, body).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload = serde_json::from_slice(&request.workload).unwrap();
    (request, workload)
}

/// `body` is refused with `status`, and no node is asked for it; the refusal.
async fn refused(cell: &Cell, token: &str, body: Value, status: StatusCode) -> Value {
    let before = cell.placer.requests.lock().len();
    let reply = create(cell, token, body.clone()).await;
    assert_eq!(reply.status, status, "{body}: {}", reply.body);
    assert_eq!(cell.placer.requests.lock().len(), before, "{body}");
    reply.body
}

/// A create of `source`, with what `more` adds to it.
fn from(mut source: Value, more: &Value) -> Value {
    for (name, value) in more.as_object().unwrap() {
        source[name] = value.clone();
    }
    json!({ "source": source })
}

fn boot(template: &str) -> Value {
    json!({"kind": "boot", "template": template})
}

fn startup(template: &str) -> Value {
    json!({"kind": "restore", "from": {"kind": "startup"}, "template": template})
}

fn snapshot(snapshot: &str, template: &str) -> Value {
    json!({
        "kind": "restore", "from": {"kind": "snapshot", "snapshot": snapshot}, "template": template
    })
}

const SMALL: Checkpoint = Checkpoint {
    n: 1,
    vcpus: 1,
    mem_mib: 512,
    revision: 1,
};

/// Stages the tools release `release`, whose agent speaks `agent_wire`.
async fn tools(cell: &Cell, release: &str, agent_wire: &str) {
    let digest = agentrun_identity::ContentDigest::of_bytes(release.as_bytes()).to_string();
    let body = json!({"images": [{
        "system": "linux", "architecture": "x86_64", "flavor": "plain", "digest": digest,
        "size_bytes": 1, "format": "tools-erofs", "agent_wire": agent_wire
    }]});
    let path = format!("/internal/v1/tools-releases/{release}");
    store_admin(&cell.store, Method::PUT, &path, body).await;
}

/// A name says which version once, here: the node is told the version, never the name. What the
/// version needs of a node is a filter; where its files already lie is not.
#[tokio::test]
async fn a_boot_of_a_name_names_the_exact_version_and_what_its_node_must_present() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let artifact = register_template(&cell.store, owner, "python", 1).await;
    let name = format!("{owner}/python");
    let (request, workload) = started(&cell, from(boot(&name), &json!({}))).await;
    let start = &workload["start"];
    assert_eq!(start["kind"], "boot_registered");
    let registered = &start["registered"];
    assert_eq!(registered["artifact_id"], artifact.as_str());
    let digest = |of: &str| agentrun_identity::ContentDigest::of_bytes(of.as_bytes()).to_string();
    assert_eq!(registered["manifest_digest"], digest("manifest-1"));

    let needs = &request.constraints;
    assert_eq!(
        needs.required_capabilities,
        ["backend.simulated", "guest.linux.x86_64"]
    );
    assert_eq!(needs.origin.as_deref(), Some("o1"));
    let preferred = needs.registered_template.as_ref().map(ToString::to_string);
    assert_eq!(preferred.as_deref(), Some(artifact.as_str()));
    assert_eq!(needs.template, None);
    // The disk is the image's.
    assert_eq!(request.request.get(DISK), 1 << 30);

    let nowhere = from(boot(&format!("{owner}/nowhere")), &json!({}));
    refused(&cell, TENANT_TOKEN, nowhere, StatusCode::NOT_FOUND).await;
}

/// The agent a boot starts comes with the version's tools, and a node of another wire refuses it:
/// each such node would cost the create an attempt.
#[tokio::test]
async fn a_boot_asks_for_the_agent_wire_of_its_version_s_tools() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    tools(&cell, "r2", "2.0").await;
    register_template(&cell.store, owner, "python", 1).await;
    let second = json!({"tools_release": "r2"});
    register_template_of(&cell.store, owner, "python", 2, second).await;
    let name = format!("{owner}/python");
    for (template, major) in [
        (name.clone(), Some(2)),
        (format!("{name}@2"), Some(2)),
        (format!("{name}@1"), Some(1)),
        // The node's own template: the node knows its tools.
        ("base".to_owned(), None),
    ] {
        let (request, _) = started(&cell, from(boot(&template), &json!({}))).await;
        assert_eq!(request.constraints.agent_wire_major, major, "{template}");
    }
}

/// The application is the version's own: its command, its environment, its probe and its stop go
/// to the node as they were registered, and the create waits for its readiness on top of the
/// cell's own ceiling.
#[tokio::test]
async fn a_boot_carries_the_application_of_its_version_and_waits_for_its_readiness() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let application = json!({
        "argv": ["/opt/run", "--port", "8080"],
        "env": {"MODE": "serve"},
        "readiness": {"probe": {"kind": "exec", "argv": ["/opt/ready"]}, "period_ms": 200,
            "timeout_secs": 30},
        "stop": {"argv": ["/opt/stop"], "timeout_ms": 4_000},
    });
    let served = json!({ "start": application });
    register_template_of(&cell.store, owner, "server", 1, served).await;
    register_template(&cell.store, owner, "python", 2).await;
    for (template, wait_ms) in [("server", 60_000), ("python", 30_000)] {
        let source = boot(&format!("{owner}/{template}"));
        let (request, workload) = started(&cell, from(source, &json!({}))).await;
        let within = |ms: u64| ms <= wait_ms - 1_000 && ms > wait_ms - 3_000;
        let placed_for = request.not_after.0 - request.arrival.0;
        let budget = workload["budget_ms"].as_u64().unwrap();
        assert!(within(placed_for) && within(budget), "{template}: {budget}");
        let sent = &workload["start"]["application"];
        if template == "python" {
            assert!(sent.is_null(), "{sent}");
            continue;
        }
        for field in ["argv", "env", "readiness", "stop"] {
            assert_eq!(sent[field], application[field], "{field}");
        }
    }
}

/// The memory of a snapshot is read by the nodes that save as its own did and speak to its agent;
/// the template it names is the one whose application it runs.
#[tokio::test]
async fn a_restore_of_a_snapshot_asks_for_a_node_that_reads_its_memory() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    let own = ready_checkpoint(&cell.store, owner, SMALL).await;
    let source = snapshot(&own, &format!("{owner}/python"));
    let (request, workload) = started(&cell, from(source, &json!({}))).await;
    let start = &workload["start"];
    assert_eq!(start["kind"], "restore_snapshot_registered");
    assert_eq!(start["registered"]["artifact_id"], version.as_str());
    let ready = &start["source"]["ready"];
    assert_eq!(ready["artifact_id"], own.as_str());
    assert_eq!(
        (&ready["cpu_template"], &ready["agent_wire"]),
        (&json!("t2"), &json!("1.0"))
    );
    let digest = ready["manifest_digest"].as_str().unwrap();
    assert!(digest.starts_with("sha256:"), "{digest}");
    let needs = &request.constraints;
    assert_eq!(needs.cpu_template.as_deref(), Some("t2"));
    let format = needs.restore_format.as_ref().unwrap();
    assert_eq!((format.family.as_str(), format.revision), ("simulated", 1));
    assert_eq!(needs.agent_wire_major, Some(1));
    // The size it was captured with, and none may be named.
    let charged = [VCPU, MEMORY, DISK].map(|of| request.request.get(of));
    assert_eq!(charged, [1_000, 512 << 20, 1 << 30]);
    let resizes = [
        json!({"vcpus_resize": {"max_vcpus": 2}}),
        json!({"mem_resize": {"mode": "grow", "max_mib": 1_024}}),
        json!({"vcpus": 2}),
    ];
    for more in resizes {
        for source in [
            snapshot(&own, "base"),
            startup(&format!("{owner}/python")),
            startup("base"),
        ] {
            let body = from(source, &more);
            refused(&cell, TENANT_TOKEN, body, StatusCode::BAD_REQUEST).await;
        }
    }
}

/// A node's own template is known to its nodes alone: a snapshot under its name runs no
/// application the control plane knows of, and a startup restore of it is the node's to resolve.
#[tokio::test]
async fn a_restore_under_a_node_s_own_template_names_no_version() {
    let cell = Cell::new().await;
    let own = ready_checkpoint(&cell.store, cell.tenant(), SMALL).await;
    let (_, workload) = started(&cell, from(snapshot(&own, "base"), &json!({}))).await;
    let start = &workload["start"];
    assert_eq!(start["kind"], "restore_snapshot_configured");
    assert_eq!(start["template_ref"], "base");
    assert!(start.get("registered").is_none(), "{start}");
    assert!(start["application"].is_null(), "{start}");

    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let (request, workload) = started(&cell, from(startup("base"), &json!({}))).await;
    assert_eq!(calls.take(), [""; 0]);
    let start = &workload["start"];
    assert_eq!(start["kind"], "restore_startup_local");
    assert_eq!(start["template_ref"], "base");
    assert!(start.get("source").is_none(), "{start}");
    assert_eq!(request.constraints.cpu_template, None);
}

/// A checkpoint that every node refuses to take for want of room is a full cell, and no reason to
/// boot what the caller asked to restore.
#[tokio::test]
async fn a_restore_no_node_has_room_for_is_a_full_cell_and_no_boot() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    prepare(&cell.store, owner, &version, SMALL).await;
    cell.placer.push(Script::Fail {
        attempts: vec![],
        why: Reason::Unplaced(Unplaced::NoCapacity),
    });
    let body = from(startup(&format!("{owner}/python")), &json!({}));
    let full = create(&cell, TENANT_TOKEN, body).await;
    assert_eq!(
        full.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        full.body
    );
    assert_eq!(full.body["code"], "capacity_unavailable");
    assert_eq!(full.body["retryable"], true);
    let requests = cell.placer.requests.lock();
    let kinds: Vec<Value> = (requests.iter())
        .map(|request| serde_json::from_slice::<Value>(&request.workload).unwrap())
        .map(|workload| workload["start"]["kind"].clone())
        .collect();
    assert_eq!(kinds, ["restore_startup_registered"]);
}

/// A snapshot above the plan is refused before the quota is asked: with room for one sandbox, the
/// restore after it has it.
#[tokio::test]
async fn a_snapshot_above_the_plan_takes_no_quota() {
    let plan = "quota_mode = \"approx\"\nquota_limit = 1\nsandbox_vcpus_max = 4
sandbox_mem_mib_max = 8192\n
[redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\"";
    let cell = Cell::with(store_router(), plan).await;
    let globex = cell.server.tenants()["globex"];
    let large = Checkpoint {
        n: 2,
        vcpus: 5,
        mem_mib: 1_024,
        revision: 1,
    };
    let above = ready_checkpoint(&cell.store, globex, large).await;
    let body = from(snapshot(&above, "base"), &json!({}));
    let error = refused(&cell, OTHER_TOKEN, body, StatusCode::BAD_REQUEST).await;
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains('4') && message.contains("8192"),
        "{message}"
    );
    let small = ready_checkpoint(&cell.store, globex, SMALL).await;
    let body = from(snapshot(&small, "base"), &json!({}));
    let first = create(&cell, OTHER_TOKEN, body.clone()).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let second = create(&cell, OTHER_TOKEN, body).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
}

/// Each provider's client mounts are counted, whatever the order the request names them in.
#[tokio::test]
async fn a_create_with_volumes_asks_each_provider_for_its_mounts() {
    let cell = Cell::new().await;
    let volume = |name: &str, provider: &str, access: &str| {
        json!({"name": name, "guest_path": format!("/{name}"), "snapshot_policy": "excluded",
            "source": {"kind": "provider", "provider": provider, "volume": name,
                "access": access}})
    };
    let mounts = json!([
        volume("one", "nas-a", "read_only"),
        volume("two", "nas-b", "exclusive"),
        volume("three", "nas-a", "shared_write"),
    ]);
    let body = json!({"source": boot("base"), "mounts": mounts,
        "live_fs": {"delivery": "nfs", "capture": "remount_on_resume"}});
    let (request, workload) = started(&cell, body).await;
    let capture = &workload["start"]["live_fs"]["capture"];
    assert_eq!(capture, "remount_on_resume");
    let carried: Vec<[&Value; 3]> = (workload["start"]["mounts"].as_array().unwrap().iter())
        .map(|m| {
            assert_eq!(m["snapshot_policy"], "excluded");
            [
                &m["guest_path"],
                &m["source"]["provider"],
                &m["source"]["access"],
            ]
        })
        .collect();
    assert_eq!(
        json!(carried),
        json!([
            ["/one", "nas-a", "read_only"],
            ["/two", "nas-b", "exclusive"],
            ["/three", "nas-a", "shared_write"],
        ])
    );
    let asked: Vec<(&str, u32)> = (request.constraints.mounts.iter())
        .map(|mount| (mount.provider.as_str(), mount.count))
        .collect();
    assert_eq!(asked, [("nas-a", 2), ("nas-b", 1)]);
}

/// The node would refuse each of these as well, after room was held there.
#[tokio::test]
async fn mounts_that_contradict_each_other_are_refused_before_a_node_is_asked() {
    let cell = Cell::new().await;
    let volume = |name: &str, path: &str| {
        json!({"name": name, "guest_path": path, "snapshot_policy": "excluded",
            "source": {"kind": "provider", "provider": "nas", "volume": name,
                "access": "read_only"}})
    };
    let one = volume("one", "/one");
    let live_fs = json!({"delivery": "nfs", "capture": "detach_on_pause"});
    for (mounts, live_fs) in [
        (json!([]), &live_fs),
        (json!([one]), &Value::Null),
        (json!([one, volume("one", "/two")]), &live_fs),
        (json!([one, volume("two", "/one")]), &live_fs),
        (json!([one, volume("two", "/one/below")]), &live_fs),
        (json!([volume("one", "relative")]), &live_fs),
        (json!([volume("one", "/a/../b")]), &live_fs),
        (json!([volume("one", "/proc")]), &live_fs),
    ] {
        let mut body = json!({"source": boot("base"), "mounts": mounts});
        if !live_fs.is_null() {
            body["live_fs"] = live_fs.clone();
        }
        let no = refused(&cell, TENANT_TOKEN, body, StatusCode::BAD_REQUEST).await;
        assert_eq!(no["code"], "invalid_request", "{no}");
    }
    // A path of a host, and sources that lack what their kind needs.
    let of = |source: Value| json!([{"name": "one", "guest_path": "/one", "snapshot_policy": "excluded", "source": source}]);
    let provider = |field: &str, value: Value| {
        let mut mounts = json!([one]);
        mounts[0]["source"][field] = value;
        mounts
    };
    let mut cached = provider("access", json!("shared_write"));
    cached[0]["cache"] = json!(true);
    for (mounts, live_fs, said) in [
        (
            of(json!({"kind": "host_directory", "path": "/etc", "access": "read_only"})),
            &Value::Null,
            "no path of a host",
        ),
        (
            of(
                json!({"kind": "external_socket", "socket_path": "/run/fs.sock",
                "access": "read_only"}),
            ),
            &Value::Null,
            "no path of a host",
        ),
        (of(json!({"kind": "ephemeral"})), &Value::Null, "size_bytes"),
        (provider("volume", Value::Null), &live_fs, "volume"),
        (provider("access", Value::Null), &live_fs, "access"),
        (cached, &live_fs, "never cached"),
    ] {
        let mut body = json!({"source": boot("base"), "mounts": mounts});
        if !live_fs.is_null() {
            body["live_fs"] = live_fs.clone();
        }
        let no = refused(&cell, TENANT_TOKEN, body, StatusCode::BAD_REQUEST).await;
        assert_eq!(no["code"], "invalid_request", "{no}");
        assert!(no["message"].as_str().unwrap().contains(said), "{no}");
    }
    let good = json!({"source": boot("base"), "live_fs": live_fs,
        "mounts": [one, volume("two", "/two")]});
    started(&cell, good).await;
}

/// The versions prepared and those that are not: a boot takes the latest at the size asked, a
/// restore the highest prepared, and a name with none prepared says which version to prepare.
#[tokio::test]
async fn a_name_nobody_prepared_boots_and_is_not_restored() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let name = format!("{owner}/python");
    register_template(&cell.store, owner, "python", 1).await;
    let latest = register_template(&cell.store, owner, "python", 2).await;
    let body = from(startup(&name), &json!({}));
    let error = refused(&cell, TENANT_TOKEN, body, StatusCode::CONFLICT).await;
    assert_eq!(error["code"], "snapshot_not_ready");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(&format!("{name}@2")), "{message}");

    let (request, workload) = started(&cell, from(boot(&name), &json!({}))).await;
    let version = &workload["start"]["registered"]["artifact_id"];
    assert_eq!(version, latest.as_str());
    let charged = |request: &PlaceRequest| [VCPU, MEMORY].map(|of| request.request.get(of));
    assert_eq!(charged(&request), [2_000, 2_048 << 20]);
    let sized = json!({"vcpus": 4, "mem_mib": 8_192});
    let (request, _) = started(&cell, from(boot(&name), &sized)).await;
    assert_eq!(charged(&request), [4_000, 8_192 << 20]);
}

/// A recording that is turned off asks nothing of the node, as one that is not named.
#[tokio::test]
async fn a_recording_turned_off_is_not_sent() {
    let cell = Cell::new().await;
    let mut body = from(boot("base"), &json!({}));
    body["diagnostics"] = json!({"enabled": false, "period_secs": 5});
    let (_, workload) = started(&cell, body.clone()).await;
    assert!(workload["diagnostics"].is_null(), "{workload}");
    for bound in [
        json!({"enabled": true, "period_secs": 61}),
        json!({"enabled": true, "top_n": 0}),
    ] {
        body["diagnostics"] = bound;
        refused(&cell, TENANT_TOKEN, body.clone(), StatusCode::BAD_REQUEST).await;
    }
}

/// A class with no rate of its own lets the caller name one.
#[tokio::test]
async fn a_rate_the_class_leaves_open_is_the_caller_s() {
    let cell = Cell::new().await;
    let mut body = from(boot("base"), &json!({}));
    body["class"] = json!("best_effort");
    body["limits"] = json!({"disk": {"operations_per_sec": 77}});
    let (_, workload) = started(&cell, body).await;
    assert_eq!(workload["class"], "best_effort");
    assert_eq!(workload["limits"]["disk"]["operations_per_sec"], 77);
    assert!(workload["limits"]["egress"].is_null(), "{workload}");
}

/// Registers a version of the template `name` that was published with the memory `of` its running
/// source: the registration itself names the checkpoint.
async fn published_with_memory(cell: &Cell, name: &str, of: Checkpoint) {
    let owner = cell.tenant();
    let id = ready_checkpoint(&cell.store, owner, of).await;
    let startup = json!({
        "artifact_id": id, "vcpus": of.vcpus, "mem_mib": of.mem_mib,
        "network": {"egress_mode": "native", "adapter_profile_version": 1},
        "class": {"restore_format": {"family": "simulated", "revision": of.revision},
            "cpu_template": "t2"},
        // The guest that ran had the plain image of the cell's tools release.
        "tools_drive_digest": format!("sha256:{}", "e".repeat(64)),
        "built_at": 1, "producer": "source",
    });
    register_template_of(&cell.store, owner, name, 1, json!({"startup": startup})).await;
}

/// The processes of such a version live in its memory alone: a boot would start a guest without
/// them, and a build of its startup checkpoint would replace them by one.
#[tokio::test]
async fn a_version_published_with_its_source_s_memory_is_restored_and_never_booted() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    published_with_memory(&cell, "python", SMALL).await;
    let name = format!("{owner}/python");
    let asked = from(boot(&name), &json!({}));
    let no = refused(&cell, TENANT_TOKEN, asked, StatusCode::BAD_REQUEST).await;
    assert_eq!(no["code"], "unsupported_combination");
    assert!(no["message"].as_str().unwrap().contains("memory"), "{no}");
    let (request, workload) = started(&cell, from(startup(&name), &json!({}))).await;
    assert_eq!(workload["start"]["kind"], "restore_startup_registered");
    assert_eq!(request.request.get(MEMORY), 512 << 20);

    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let path = format!("/v1/templates/{owner}/python/startup");
    let body = Some(json!({}));
    let build = cell
        .call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &key("b-1"))
        .await;
    assert_eq!(build.status, StatusCode::BAD_REQUEST, "{}", build.body);
    assert_eq!(build.body["code"], "unsupported_combination");
    let recorded = calls.take();
    assert!(
        !recorded.iter().any(|c| c.contains("POST operations")),
        "{recorded:?}"
    );
}

/// The nodes may be of the class again in a minute, so the caller comes back; what is lost is
/// never made up by a boot.
#[tokio::test]
async fn a_version_left_with_the_checkpoints_of_other_nodes_is_not_restored_for_now() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let first = register_template(&cell.store, owner, "python", 1).await;
    let here = prepare(&cell.store, owner, &first, SMALL).await;
    let elsewhere = Checkpoint {
        n: 2,
        revision: 2,
        ..SMALL
    };
    prepare(&cell.store, owner, &first, elsewhere).await;
    let name = format!("{owner}/python@1");
    let (_, workload) = started(&cell, from(startup(&name), &json!({}))).await;
    let restored = &workload["start"]["source"]["ready"]["artifact_id"];
    assert_eq!(restored, here.as_str(), "the one its nodes restore");

    // The name holds its own checkpoints, until a later version has one.
    let delete = async |k| {
        let path = format!("/v1/snapshots/{here}");
        cell.call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &key(k))
            .await
    };
    assert_eq!(delete("d-1").await.status, StatusCode::CONFLICT);
    let second = register_template(&cell.store, owner, "python", 2).await;
    prepare(&cell.store, owner, &second, Checkpoint { n: 3, ..SMALL }).await;
    let gone = delete("d-2").await;
    assert_eq!(gone.status, StatusCode::OK, "{}", gone.body);
    let asked = from(startup(&name), &json!({}));
    let later = refused(&cell, TENANT_TOKEN, asked, StatusCode::SERVICE_UNAVAILABLE).await;
    assert_eq!(later["code"], "snapshot_not_restorable");
    assert_eq!(later["retryable"], true);
}

/// A guest has the size it was captured with: a record that does not say it would charge the
/// tenant and the node for another one. And an ID names a snapshot only where its owner made one:
/// what else the store keeps under it, the checkpoint of an archived sandbox too, is not found.
#[tokio::test]
async fn a_snapshot_with_no_size_and_an_artifact_that_is_no_snapshot_start_nothing() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let answer = Arc::new(Mutex::new(Value::Null));
    let (said, calls) = (Arc::clone(&answer), Calls::default());
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET artifacts").then(|| axum::Json(said.lock().clone()).into_response())
    });
    let recovery = json!({"sandbox_id": cell.nodes[0].attempt(owner, OperationId::new_create()),
        "tenancy": "3", "operation_id": Uuid::now_v7()});
    let unsized_ = (StatusCode::SERVICE_UNAVAILABLE, "snapshot_not_restorable");
    let none = (StatusCode::NOT_FOUND, "not_found");
    for (n, (field, value, (status, code))) in [
        ("vcpus", Value::Null, unsized_),
        ("mem_mib", Value::Null, unsized_),
        ("disk_mib", Value::Null, unsized_),
        ("kind", json!("rootfs"), none),
        ("recovery", recovery, none),
    ]
    .into_iter()
    .enumerate()
    {
        let of = Checkpoint {
            n: u8::try_from(n).unwrap() + 1,
            ..SMALL
        };
        let id = ready_checkpoint(&cell.store, owner, of).await;
        let path = format!("/internal/v1/artifacts/{id}?reader={owner}&contents=false");
        let mut record = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
        record[field] = value;
        *answer.lock() = record;
        let asked = from(snapshot(&id, "base"), &json!({}));
        let no = refused(&cell, TENANT_TOKEN, asked, status).await;
        assert_eq!(no["code"], code, "{field}: {no}");
        let says_why = no["message"].as_str().unwrap().contains("size");
        assert_eq!(says_why, code != "not_found", "{field}: {no}");
    }
}

/// The answer cannot say where the sandbox is, and names it: the caller lists or ends it once its
/// node is back in the table.
#[tokio::test]
async fn a_sandbox_ready_at_a_node_that_left_is_named() {
    let cell = Cell::new().await;
    let node = Arc::clone(&cell.nodes[0]);
    let gone = InstanceId::from_uuid(Uuid::from_bytes([7; 16]));
    cell.placer.push(Script::Answer(Box::new(move |request| {
        let tag = node.key_tag();
        let sandbox = SandboxId::create_attempt(request.tenant, request.operation, gone, tag);
        Ok(Placed {
            operation: request.operation,
            node: NodeKey::new(NodeId::parse("nodea").unwrap(), gone),
            sandbox,
            record: serde_json::to_vec(&node.record(&sandbox)).unwrap(),
            generation: AdmissionGeneration::FIRST,
            born: Born::Attempt,
        })
    })));
    let reply = create(&cell, TENANT_TOKEN, from(boot("base"), &json!({}))).await;
    assert!(!reply.status.is_success(), "{}", reply.body);
    let operation = cell.placer.requests.lock()[0].operation;
    let tag = cell.nodes[0].key_tag();
    let named = SandboxId::create_attempt(cell.tenant(), operation, gone, tag);
    assert_eq!(reply.body["sandbox_ids"], json!([named.to_string()]));
    assert_eq!(
        reply.body["code"], "create_outcome_ambiguous",
        "{}",
        reply.body
    );
}

/// Another replica deletes the version. Until this one hears of it, stock of it may be handed out:
/// for as long as its poll of the policies takes to come round.
#[tokio::test(start_paused = true)]
async fn stock_of_a_version_another_replica_deleted_is_handed_out_for_seconds_at_most() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    register_template(&cell.store, owner, "python", 1).await;
    let _tasks = cell.server.spawn_tasks();
    let pinned = || from(boot(&format!("{owner}/python@1")), &json!({}));
    let take = || cell.placer.push(Script::Stock { on: 0 });
    take();
    let taken = create(&cell, TENANT_TOKEN, pinned()).await;
    assert_eq!(taken.status, StatusCode::CREATED, "{}", taken.body);
    assert_eq!(taken.body["served_from"], "warm", "{}", taken.body);

    register_template(&cell.store, owner, "python", 2).await;
    let deleted = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/internal/v1/templates/{owner}/python?version=1"))
        .header("authorization", format!("Bearer {STORE_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let deleted = cell.store.clone().oneshot(deleted).await.unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);
    // The poll of the policies names the store's generation every 5 s.
    tokio::time::sleep(Duration::from_secs(6)).await;
    take();
    refused(&cell, TENANT_TOKEN, pinned(), StatusCode::NOT_FOUND).await;
}

/// The plan is all that the coordinator has: what of the running sandbox becomes the version, how
/// large it is, and what its guest runs already. Nobody waits for it past its end.
#[tokio::test]
async fn an_accepted_publication_says_what_is_captured_and_until_when() {
    const HALF_AN_HOUR_MS: i64 = 1_800_000;
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let source = register_template(&cell.store, owner, "python", 1).await;
    let id = cell.create().await;
    {
        let mut records = cell.nodes[0].records.lock();
        let record = records.get_mut(&id.to_string()).unwrap();
        record.template_ref = source.clone();
        (record.resources.vcpus, record.resources.mem_mib) = (3, 1_536);
    }
    // A newer release came after the version was made.
    tools(&cell, "r9", "1.0").await;
    for (memory, of) in [(Some("source"), "source"), (None, "version")] {
        let mut body = json!({"name": "mine", "origin": "o1", "drop_page_cache": false});
        if let Some(memory) = memory {
            body["memory"] = json!(memory);
        }
        let before = support::life::now_ms();
        let path = format!("/v1/sandboxes/{id}:template");
        let accepted = cell
            .call_with(
                Method::POST,
                &path,
                Some(TENANT_TOKEN),
                Some(body),
                &key(of),
            )
            .await;
        assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
        let operation = accepted.body["operation_id"].as_str().unwrap();
        let path = format!("/internal/v1/operations/{operation}");
        let (_, held) = cell.store_call(Method::GET, &path, Value::Null).await;
        let since = held["deadline"].as_i64().unwrap() - HALF_AN_HOUR_MS;
        assert!(
            (before..=support::life::now_ms()).contains(&since),
            "{held}"
        );

        let plan = &held["coordinator_plan"]["template_publish"];
        let startup = &plan["startup"];
        assert_eq!(startup["snapshot_of"], of);
        assert_eq!(
            (&startup["vcpus"], &startup["mem_mib"]),
            (&json!(3), &json!(1_536))
        );
        let request = &plan["request"];
        assert_eq!(request["drop_page_cache"], false);
        assert_eq!(request["source"]["artifact_id"], source.as_str());
        assert_eq!(request["startup"]["snapshot_of"], of);
        let release = &request["startup"]["tools"]["release"];
        assert_eq!(release, "r1", "{request}");
        // A guest boots for the version's own checkpoint, and has the network of any start of it.
        let booted = &request["startup"]["network"];
        assert_eq!(booted.is_object(), of == "version", "{request}");
        if of == "version" {
            for part in ["egress_mode", "adapter_profile_version"] {
                assert_eq!(booted[part], startup["network"][part], "{held}");
            }
        }
    }
}

/// The node would refuse it once the operation runs, and the owner would learn it there.
#[tokio::test]
async fn a_publication_that_its_node_cannot_take_writes_no_operation() {
    let cell = Cell::new().await;
    let source = register_template(&cell.store, cell.tenant(), "python", 1).await;
    let id = cell.create().await;
    let node = &cell.nodes[0];
    let state = |change: &dyn Fn(&mut Value)| {
        let mut body = node.registration();
        change(&mut body);
        let register = "/internal/v1/nodes/register";
        async {
            let made = cell
                .call(
                    Method::POST,
                    register,
                    Some(&node.identity_token),
                    Some(body),
                )
                .await;
            assert_eq!(made.status, StatusCode::OK, "{}", made.body);
            cell.server.refresh_nodes().await.unwrap();
        }
    };
    let publish = async || {
        let body = json!({"name": "mine", "origin": "o1"});
        let path = format!("/v1/sandboxes/{id}:template");
        cell.call_with(
            Method::POST,
            &path,
            Some(TENANT_TOKEN),
            Some(body),
            &key("p-1"),
        )
        .await
    };
    if let Some(record) = node.records.lock().get_mut(&id.to_string()) {
        record.template_ref = source;
    }
    state(&|body| body["capabilities"] = json!(["backend.simulated", "guest.linux"])).await;
    let refused = publish().await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert_eq!(refused.body["code"], "unsupported_combination");
    // The key made nothing: it takes a request that can be served.
    state(&|_| {}).await;
    let accepted = publish().await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    assert_ne!(accepted.header("idempotency-replayed"), Some("true"));
}

#[tokio::test]
async fn how_an_expiry_pauses_is_said_only_of_one_that_pauses() {
    let cell = Cell::new().await;
    let body = |lifecycle: Value| json!({"source": boot("base"), "lifecycle": lifecycle});
    for lifecycle in [
        json!({"expiry_pause_kind": "filesystem_only"}),
        json!({"expiry_pause_kind": "filesystem_only", "on_expiry": "kill"}),
    ] {
        let no = refused(
            &cell,
            TENANT_TOKEN,
            body(lifecycle),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(no["code"], "unsupported_combination", "{no}");
    }
    let good = json!({"expiry_pause_kind": "filesystem_only", "on_expiry": "pause"});
    let (_, workload) = started(&cell, body(good)).await;
    let sent = &workload["effective_lifecycle"];
    assert_eq!(sent["expiry_pause_kind"], "filesystem_only", "{workload}");
}
