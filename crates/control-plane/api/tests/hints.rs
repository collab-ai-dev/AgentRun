//! What a replica makes of the shared directory: it saves the question at the node of the
//! sandbox's tag, and names nobody whom this replica does not know.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_cp_derived::{
    Change, DerivedBackend, DerivedConfig, Entry, HintState, MemoryBackend, Owner, Version,
};
use agentrun_identity::SandboxId;
use agentrun_internal_api::models::NodeSandboxLifecycle;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::acts::{Act, Acts};
use support::*;

/// Another replica's word that `node_id` runs `sandbox` at `tenancy`.
async fn told(
    shared: &MemoryBackend,
    sandbox: &SandboxId,
    node: &FakeNode,
    id: &str,
    tenancy: u64,
) {
    let version = Version {
        tenancy,
        owner: Owner {
            node_id: id.to_owned(),
            instance: node.instance.to_string(),
        },
        seq: 9,
    };
    let entry = Entry {
        sandbox_id: sandbox.to_string(),
        data_plane_address: format!("https://{id}.data.test:443"),
        state: HintState::Running,
        warm: None,
        version,
    };
    let round = [(key_of(sandbox), Change::Publish(entry))];
    shared.write_directory(&round, 600).await.unwrap();
}

/// The key of `sandbox` where the configuration names no Redis.
fn key_of(sandbox: &SandboxId) -> String {
    DerivedConfig::api_server("agentrun").sandbox_key(&sandbox.to_string())
}

/// The node that the shared directory names for `sandbox`.
async fn shared_owner(shared: &MemoryBackend, sandbox: &SandboxId) -> Option<String> {
    let entry = shared.read(&key_of(sandbox), &sandbox.to_string()).await;
    entry.unwrap().map(|entry| entry.version.owner.node_id)
}

/// A sandbox born on `nodes[0]` that runs on `nodes[on]`, of which no replica knows yet.
async fn unheard_of(on: usize) -> (Cell, SandboxId) {
    let cell = Cell::new().await;
    let tenant = cell.tenant().to_string();
    let id = SandboxId::parse(&contract::sample("SandboxId", &tenant)).unwrap();
    let mut record = cell.nodes[on].record(&id);
    if on != 0 {
        record.tenancy = "1".to_owned();
    }
    cell.nodes[on].hold(record);
    (cell, id)
}

async fn read(cell: &Cell, id: &SandboxId) -> Reply {
    let path = format!("/v1/sandboxes/{id}");
    cell.call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await
}

#[tokio::test]
async fn a_hit_in_the_shared_directory_asks_its_node_alone_and_is_kept() {
    let (cell, id) = unheard_of(1).await;
    told(&cell.derived, &id, &cell.nodes[1], "nodeb", 1).await;
    let peers = Acts::over(&cell);
    let found = read(&cell, &id).await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(peers.take(), ["nodeb GET sandboxes"]);
    // The directory is away: this replica holds what it found.
    cell.derived.fail_next(usize::MAX);
    let again = read(&cell, &id).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(peers.take(), ["nodeb GET sandboxes"]);
}

#[tokio::test]
async fn a_node_that_only_the_shared_directory_knows_is_never_asked() {
    let (cell, id) = unheard_of(0).await;
    told(&cell.derived, &id, &cell.nodes[1], "nodez", 7).await;
    let peers = Acts::over(&cell);
    for _ in 0..2 {
        let found = read(&cell, &id).await;
        assert_eq!(found.status, StatusCode::OK, "{}", found.body);
        assert_eq!(peers.take(), ["nodea GET sandboxes"]);
    }
}

/// The directory saves a question; without it the node of the tag is asked.
#[tokio::test]
async fn a_directory_that_is_away_costs_no_answer() {
    let (cell, id) = unheard_of(0).await;
    cell.derived.fail_next(usize::MAX);
    let peers = Acts::over(&cell);
    let found = read(&cell, &id).await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(peers.take(), ["nodea GET sandboxes"]);
    // Its own word of an end is worth more than any hint.
    peers.next(
        "nodea GET sandboxes",
        Act::Refuse(StatusCode::GONE, "gone", false),
    );
    assert_eq!(read(&cell, &id).await.status, StatusCode::GONE);
}

/// Whatever is asked, the node that the directory is wrong about is asked once, the one that made
/// the sandbox answers, and no replica meets the wrong entry again.
#[tokio::test]
async fn a_stale_hint_costs_one_question_and_is_gone_afterwards() {
    let running = NodeSandboxLifecycle::Running;
    let paused = NodeSandboxLifecycle::PausedLocalReady;
    for (method, what, state) in [
        (Method::GET, "", running),
        (Method::PATCH, "", running),
        (Method::POST, ":touch", running),
        (Method::POST, ":resize", running),
        (Method::POST, ":pause", running),
        (Method::POST, ":resume", paused),
        (Method::POST, ":fork", running),
        (Method::POST, ":rollback", running),
        (Method::DELETE, "", running),
    ] {
        let case = format!("{method} {what}");
        let (cell, id) = unheard_of(0).await;
        let of = Checkpoint {
            n: 1,
            vcpus: 1,
            mem_mib: 512,
            revision: 1,
        };
        let body = match (&method, what) {
            (&Method::PATCH, _) => json!({"labels": {"a": "b"}}),
            (_, ":resize") => json!({"vcpus": 1}),
            (_, ":pause") => json!({"retention": "node_local"}),
            (_, ":resume") => json!({}),
            (_, ":fork") => json!({"count": 1}),
            (_, ":rollback") => {
                json!({"snapshot_id": ready_checkpoint(&cell.store, id.tenant(), of).await})
            }
            _ => Value::Null,
        };
        {
            let mut records = cell.nodes[0].records.lock();
            let record = records.get_mut(&id.to_string()).unwrap();
            record.state = state;
        }
        told(&cell.derived, &id, &cell.nodes[1], "nodeb", 1).await;
        let _tasks = cell.server.spawn_tasks();
        let peers = Acts::over(&cell);
        let path = format!("/v1/sandboxes/{id}{what}");
        let reply = cell
            .call_with(
                method.clone(),
                &path,
                Some(TENANT_TOKEN),
                (!body.is_null()).then_some(body),
                &key("k"),
            )
            .await;
        assert!(reply.status.is_success(), "{case}: {}", reply.body);
        let calls = peers.take();
        let of = |peer: &str| calls.iter().filter(|call| call.starts_with(peer)).count();
        assert_eq!(of("nodeb "), 1, "{case}: {calls:?}");
        assert!(of("nodea ") >= 1, "{case}: {calls:?}");
        assert!(!calls.iter().any(|c| c.contains("anchors")), "{calls:?}");

        // The writer sends what this replica learned.
        let over = method == Method::DELETE;
        let settled = tokio::time::timeout(Duration::from_secs(5), async {
            while shared_owner(&cell.derived, &id).await.as_deref() == Some("nodeb") {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        settled.await.unwrap_or_else(|_| panic!("{case}"));
        peers.take();
        let next = read(&cell, &id).await;
        let status = if over {
            StatusCode::GONE
        } else {
            StatusCode::OK
        };
        assert_eq!(next.status, status, "{case}: {}", next.body);
        let calls = peers.take();
        assert!(!calls.iter().any(|c| c.starts_with("nodeb ")), "{calls:?}");
        assert_eq!(cell.anchor(&id).await, Value::Null, "{case}");
        if over {
            // Neither the kill nor the read after it put anything back.
            assert_eq!(shared_owner(&cell.derived, &id).await, None);
        }
        if what == ":pause" {
            let begun = cell.pause_operations(&id, &["k"]).await;
            assert!(begun.is_empty(), "{begun:?}");
        }
    }
}

/// The directory takes what it is sent and answers nothing: no caller waits for it, and what this
/// replica learned waits in its writer.
#[tokio::test(start_paused = true)]
async fn a_directory_that_hangs_holds_up_no_verb() {
    let (cell, id) = unheard_of(0).await;
    told(&cell.derived, &id, &cell.nodes[1], "nodeb", 1).await;
    // This replica holds the stale hint itself.
    let peers = Acts::over(&cell);
    peers.next("nodeb GET sandboxes", Act::Say(json!(null)));
    read(&cell, &id).await;
    let answers = cell.derived.hold_rounds();
    let _tasks = cell.server.spawn_tasks();
    peers.take();
    let path = format!("/v1/sandboxes/{id}:touch");
    let began = tokio::time::Instant::now();
    for (n, calls) in [
        [
            "nodeb POST touch",
            "nodea GET sandboxes",
            "nodea POST touch",
        ]
        .as_slice(),
        &["nodea POST touch"],
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("t-{n}");
        let touched = cell
            .call_with(Method::POST, &path, Some(TENANT_TOKEN), None, &key(&name))
            .await;
        assert_eq!(touched.status, StatusCode::OK, "{}", touched.body);
        assert_eq!(peers.take(), calls);
    }
    assert!(began.elapsed() < Duration::from_millis(100));
    assert_eq!(
        shared_owner(&cell.derived, &id).await.as_deref(),
        Some("nodeb")
    );
    // It answers again.
    answers.add_permits(100);
    let settled = tokio::time::timeout(Duration::from_secs(60), async {
        while shared_owner(&cell.derived, &id).await.as_deref() == Some("nodeb") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    settled.await.expect("the writer sends what waited");
}

/// Another replica made it: this one has heard nothing of it, and its directory is away.
#[tokio::test]
async fn a_sandbox_made_through_one_replica_is_found_through_another_without_the_directory() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    cell.derived.fail_next(usize::MAX);
    let transport = support::life::Faulty::new(&cell);
    let other = cell.replica(&transport, "").await;
    transport.take();
    let path = format!("/v1/sandboxes/{id}");
    let found = call_at(
        &other.router(),
        Method::GET,
        &path,
        Some(TENANT_TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    let endpoint = &found.body["data_plane"]["endpoint"];
    assert_eq!(endpoint, "https://nodea.data.test:443");
    assert_eq!(transport.take(), ["nodea GET sandboxes"]);
}
