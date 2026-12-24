//! What a replica makes of the shared directory: it saves the question at the node of the
//! sandbox's tag, and names nobody whom this replica does not know.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_derived::{
    Change, DerivedBackend, DerivedConfig, Entry, HintState, MemoryBackend, Owner, Version,
};
use agentrun_identity::SandboxId;
use axum::http::{Method, StatusCode};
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
    // The key's prefix where the configuration names no Redis.
    let key = DerivedConfig::api_server("agentrun").sandbox_key(&sandbox.to_string());
    let round = [(key, Change::Publish(entry))];
    shared.write_directory(&round, 600).await.unwrap();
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
