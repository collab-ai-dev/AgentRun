//! What a startup build is asked of which node, and what a read of a version says of the nodes it
//! covers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_artifact_format::{
    Architecture, Boot, Firmware, Os, Platform, Runtime, SectorGeometry, VmShape,
};
use agentrun_identity::ObjectDigest;
use agentrun_scheduling::{
    DISK, MEMORY, NATIVE_NETWORK_SLOTS, NodeSnapshot, NodeTraits, ResourceVector, SANDBOX, VCPU,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::Calls;
use support::*;

async fn build(cell: &Cell, body: Value, k: &'static str) -> Reply {
    let path = format!("/v1/templates/{}/python/startup", cell.tenant());
    cell.call_with(Method::POST, &path, Some(TENANT_TOKEN), Some(body), &key(k))
        .await
}

/// What the worker of the build `reply` answered sends, and to which node.
async fn plan(cell: &Cell, reply: &Reply) -> (String, Value) {
    let operation = reply.body["operation_id"].as_str().unwrap();
    let path = format!("/internal/v1/operations/{operation}");
    let stored = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
    let plan = &stored["coordinator_plan"];
    (
        plan["target_node"]["node_id"].as_str().unwrap().to_owned(),
        plan["template_prepare_request"].clone(),
    )
}

/// Changes what the node at `at` states.
fn restate(cell: &Cell, at: usize, change: impl FnOnce(&mut NodeSnapshot, &mut NodeTraits)) {
    let mut facts = cell.placer.facts.lock();
    let mut fact = (*facts[at]).clone();
    let mut traits = (*fact.traits).clone();
    change(&mut fact, &mut traits);
    fact.traits = Arc::new(traits);
    facts[at] = Arc::new(fact);
}

fn full(fact: &mut NodeSnapshot, _: &mut NodeTraits) {
    fact.free = ResourceVector::of(&[(MEMORY, 1 << 20)]).unwrap();
}

/// A node class of the test cell, whose nodes all run the CPU template `t2`.
fn class(cpu_template: &str) -> Value {
    json!({"restore_format": {"family": "simulated", "revision": 1}, "cpu_template": cpu_template})
}

#[tokio::test]
async fn a_repeat_in_a_full_cell_answers_the_operation() {
    let cell = Cell::new().await;
    register_template(&cell.store, cell.tenant(), "python", 1).await;
    let accepted = build(&cell, json!({"vcpus": 1}), "b-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (node, request) = plan(&cell, &accepted).await;
    assert_eq!(node, "nodea");
    // The node refuses to build for another class than the one it was chosen for.
    assert_eq!(request["class"], class("t2"));

    restate(&cell, 0, full);
    restate(&cell, 1, full);
    let other = build(&cell, json!({"vcpus": 1}), "b-2").await;
    assert_eq!(
        other.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        other.body
    );
    assert_eq!(other.body["retryable"], true);
    let again = build(&cell, json!({"vcpus": 1}), "b-1").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    assert_eq!(again.body["operation_id"], accepted.body["operation_id"]);
    let changed = build(&cell, json!({"vcpus": 1, "hydrate": false}), "b-1").await;
    assert_eq!(changed.status, StatusCode::CONFLICT, "{}", changed.body);
    assert_eq!(changed.body["code"], "idempotency_conflict");
}

#[tokio::test]
async fn a_class_with_no_live_node_is_a_conflict_and_leaves_no_operation() {
    let cell = Cell::new().await;
    register_template(&cell.store, cell.tenant(), "python", 1).await;
    let refused = build(&cell, json!({"node_class": class("t9")}), "c-1").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["message"].as_str().unwrap();
    assert!(
        message.contains("simulated revision 1") && message.contains("t9"),
        "{message}"
    );
    // The key made nothing: it takes a request that can be served.
    let accepted = build(&cell, json!({"node_class": class("t2")}), "c-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
}

/// A caller that reads the end of its build and restores the name at once gets what it built,
/// though the replica holds what the name stood for before.
#[tokio::test]
async fn whoever_reads_that_a_build_is_complete_restores_what_it_made() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let small = |n: u8| Checkpoint {
        n,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let restored = async || {
        let body = json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": format!("{owner}/python")
        }});
        let made = cell
            .call(
                Method::POST,
                "/v1/sandboxes",
                Some(TENANT_TOKEN),
                Some(body),
            )
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        let request = cell.placer.requests.lock().last().unwrap().clone();
        let workload: Value = serde_json::from_slice(&request.workload).unwrap();
        let artifact = &workload["start"]["source"]["ready"]["artifact_id"];
        artifact.as_str().unwrap().to_owned()
    };
    let first = register_template(&cell.store, owner, "python", 1).await;
    let before = prepare(&cell.store, owner, &first, small(1)).await;
    let second = register_template(&cell.store, owner, "python", 2).await;
    assert_eq!(restored().await, before);

    let accepted = build(&cell, json!({"vcpus": 1, "mem_mib": 512}), "b-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let operation = accepted.body["operation_id"].as_str().unwrap();
    let made = finish_build(&cell.store, owner, &second, operation, small(2)).await;
    let path = format!("/v1/operations/{operation}");
    let read = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(read.body["state"], "succeeded", "{}", read.body);
    let text = read.body.to_string();
    assert!(!text.contains("template_write"), "{text}");
    assert_eq!(restored().await, made);
}

/// A replica that holds a version without its checkpoint refuses no create for it once the store
/// has one, whichever replica prepared it.
#[tokio::test]
async fn a_pinned_version_is_refused_on_the_store_s_word_alone() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    let create = async || {
        let from = json!({"kind": "restore", "from": {"kind": "startup"},
            "template": format!("{owner}/python@1")});
        let body = Some(json!({"source": from}));
        cell.call(Method::POST, "/v1/sandboxes", Some(TENANT_TOKEN), body)
            .await
    };
    let refused = create().await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.body["code"], "snapshot_not_ready");
    let small = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    prepare(&cell.store, owner, &version, small).await;
    let made = create().await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
}

/// A node of the version's guests is not always the one with the most room.
#[tokio::test]
async fn a_build_goes_only_to_a_node_that_boots_the_guest_at_its_one_shape() {
    let cell = Cell::new().await;
    let runtime = json!({"runtime": {
        "platform": {"os": "macos", "architecture": "x86_64"},
        "boot": {
            "kind": "uefi", "firmware_state": "volatile",
            "firmware": {"sha256": "a".repeat(64), "size_bytes": 4_194_304},
            "disk": {"logical_sector_bytes": 512, "physical_sector_bytes": 4_096},
            "vm_shape": {"vcpus": 4, "memory_mib": 8_192}
        }
    }});
    register_template_of(&cell.store, cell.tenant(), "python", 1, runtime).await;
    let guest = "guest.macos.x86_64";
    let very = Runtime {
        platform: Platform {
            os: Os::Macos,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: ObjectDigest::parse(&format!("sha256:{}", "a".repeat(64))).unwrap(),
                size_bytes: 4_194_304,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 4_096,
            },
            vm_shape: Some(VmShape {
                vcpus: 4,
                memory_mib: 8_192,
            }),
        },
    }
    .capability();
    // A node of the same system under another firmware is not one of them.
    restate(&cell, 0, |_, traits| {
        traits
            .capabilities
            .extend(["guest.macos", guest].map(str::to_owned));
        traits.capabilities.sort();
    });
    restate(&cell, 1, |fact, traits| {
        fact.free = ResourceVector::of(&[
            (SANDBOX, 9),
            (VCPU, 9_000),
            (MEMORY, 9 << 30),
            (DISK, 9 << 40),
            (NATIVE_NETWORK_SLOTS, 9),
        ])
        .unwrap();
        traits
            .capabilities
            .extend(["guest.macos", guest, &very].map(str::to_owned));
        traits.capabilities.sort();
    });
    let accepted = build(&cell, json!({}), "g-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (node, request) = plan(&cell, &accepted).await;
    assert_eq!(node, "nodeb");
    assert_eq!(request["resources"]["vcpus"], 4);
    assert_eq!(request["resources"]["mem_mib"], 8_192);

    let other = build(&cell, json!({"vcpus": 2}), "g-2").await;
    assert_eq!(other.status, StatusCode::BAD_REQUEST, "{}", other.body);
    // Without that node nobody boots it, however long the owner waits.
    restate(&cell, 1, |fact, _| fact.placeable = false);
    let refused = build(&cell, json!({}), "g-2").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["message"].as_str().unwrap();
    assert!(message.contains(&very), "{message}");
}

#[tokio::test]
async fn a_read_of_a_version_says_which_nodes_it_covers() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    register_template(&cell.store, owner, "python", 1).await;
    let read = async |path: String| {
        let reply = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body
    };
    let uncovered = json!([{"class": class("t2"), "nodes": 2, "covered": false}]);
    let one = format!("/v1/templates/{owner}/python");
    assert_eq!(read(one.clone()).await["coverage"], uncovered);
    let versions = read(format!("{one}/versions")).await;
    assert_eq!(versions["versions"][0]["coverage"], uncovered);
    let list = read("/v1/templates".to_owned()).await;
    assert_eq!(list["templates"][0]["latest"]["coverage"], uncovered);
    assert_eq!(list["templates"][0]["latest"]["published"], false);

    // A node that takes no creates is no node of the cell for now.
    restate(&cell, 1, |fact, _| fact.placeable = false);
    assert_eq!(read(one.clone()).await["coverage"][0]["nodes"], 1);
    // A replica that hears no node says nothing of nodes.
    cell.placer.facts.lock().clear();
    assert!(read(one).await.get("coverage").is_none());
}

/// What the owner may not run he may not prepare, and a version with no start is prepared at the
/// cell's default size.
#[tokio::test]
async fn a_build_has_the_size_asked_or_the_default_within_its_owner_s_plan() {
    let small = "sandbox_vcpus_max = 2\nsandbox_mem_mib_max = 2048";
    let cell = Cell::with(store_router(), small).await;
    let globex = cell.server.tenants()["globex"];
    register_template(&cell.store, globex, "python", 1).await;
    let path = format!("/v1/templates/{globex}/python/startup");
    let build = async |token: &str, body: Value, k: &'static str| {
        cell.call_with(Method::POST, &path, Some(token), Some(body), &key(k))
            .await
    };
    for body in [json!({"vcpus": 3}), json!({"mem_mib": 2_049})] {
        let refused = build(OTHER_TOKEN, body, "s-1").await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    // Nor does another tenant build it. The refusals left no operation: the key takes a request.
    let foreign = build(TENANT_TOKEN, json!({}), "s-1").await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    let accepted = build(OTHER_TOKEN, json!({}), "s-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (_, request) = plan(&cell, &accepted).await;
    assert_eq!(
        (
            &request["resources"]["vcpus"],
            &request["resources"]["mem_mib"]
        ),
        (&json!(2), &json!(2_048))
    );
}

/// Who may read a version may not write to it, and a version of eight classes takes no other one.
/// Neither is told to a node or written down.
#[tokio::test]
async fn a_reader_s_build_and_one_of_a_ninth_class_are_recorded_nowhere() {
    let cell = Cell::new().await;
    let (owner, reader) = (cell.tenant(), cell.server.tenants()["globex"]);
    let shared = json!({"grants": [reader]});
    let version = register_template_of(&cell.store, owner, "python", 1, shared).await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    let written = || {
        let written = calls.take().into_iter();
        written.filter(|c| !c.contains(" GET ")).collect::<Vec<_>>()
    };
    let path = format!("/v1/templates/{owner}/python");
    let read = cell.call(Method::GET, &path, Some(OTHER_TOKEN), None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let path = format!("{path}/startup");
    let body = Some(json!({}));
    let theirs = cell
        .call_with(Method::POST, &path, Some(OTHER_TOKEN), body, &key("r-1"))
        .await;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND, "{}", theirs.body);
    assert_eq!(written(), [""; 0]);

    // Each revision of the restore format is a class of its own; the cell's nodes are of the first.
    let of = |n: u8, revision: u64| Checkpoint {
        n,
        vcpus: 1,
        mem_mib: 512,
        revision,
    };
    for n in 2..=9 {
        prepare(&cell.store, owner, &version, of(n, u64::from(n))).await;
    }
    let ninth = build(&cell, json!({"version": 1}), "c-1").await;
    assert_eq!(ninth.status, StatusCode::BAD_REQUEST, "{}", ninth.body);
    let message = ninth.body["message"].as_str().unwrap();
    assert!(message.contains('8'), "{message}");
    assert_eq!(written(), [""; 0]);

    // One of the eight is built again.
    let version = register_template(&cell.store, owner, "python", 2).await;
    for n in 1..=8 {
        prepare(&cell.store, owner, &version, of(10 + n, u64::from(n))).await;
    }
    let again = build(&cell, json!({"version": 2}), "c-2").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
}

/// A slot's path must exist in the captured guest, for a create to mount there after the restore.
#[tokio::test]
async fn a_build_tells_its_node_the_slots_of_the_version() {
    let cell = Cell::new().await;
    let slots = json!([
        {"name": "data", "provider": "nas", "access": "shared_write", "guest_path": "/data"},
        {"name": "cache", "provider": "nas", "access": "read_only", "guest_path": "/cache",
            "required": false},
    ]);
    let disks = json!([{"size_bytes": 1 << 30, "fs": "xfs"}]);
    let more = json!({"mount_slots": slots, "scratch_disks": disks});
    register_template_of(&cell.store, cell.tenant(), "python", 1, more).await;
    for at in 0..2 {
        restate(&cell, at, |_, traits| {
            traits.capabilities.push("mount.nas".to_owned());
        });
    }
    let accepted = build(&cell, json!({}), "m-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (_, request) = plan(&cell, &accepted).await;
    let registered = &request["workload"]["start"]["registered"];
    assert_eq!(registered["scratch_disks"], disks);
    let told = &registered["mount_slots"];
    let paths: Vec<_> = told
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| &slot["guest_path"])
        .collect();
    assert_eq!(paths, [&json!("/data"), &json!("/cache")]);
    assert!(
        request["workload"]["start"]["mounts"].is_null(),
        "none is mounted"
    );
}
