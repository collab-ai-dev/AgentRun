//! What a delete of a snapshot leaves on the nodes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use support::life::{Fault, Faulty};
use support::*;

/// A cell whose two nodes hold the files of the snapshot that the first of them sealed.
async fn cell() -> (Cell, String) {
    let cell = Cell::new().await;
    let small = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let snapshot = ready_checkpoint(&cell.store, cell.tenant(), small).await;
    for node in &cell.nodes {
        node.restores.closures.lock().insert(snapshot.clone());
    }
    (cell, snapshot)
}

fn holds(cell: &Cell, node: usize, snapshot: &str) -> bool {
    let closures = cell.nodes[node].restores.closures.lock();
    closures.contains(snapshot)
}

async fn delete(cell: &Cell, router: &axum::Router, token: &str, snapshot: &str) -> Reply {
    let path = format!("/v1/snapshots/{snapshot}");
    let _ = cell;
    call_at(router, Method::DELETE, &path, Some(token), None, &key("d")).await
}

#[tokio::test]
async fn a_deleted_snapshot_leaves_the_node_that_sealed_it() {
    let (cell, snapshot) = cell().await;
    let foreign = delete(&cell, &cell.router, OTHER_TOKEN, &snapshot).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(holds(&cell, 0, &snapshot), "another tenant deletes nothing");

    let deleted = delete(&cell, &cell.router, TENANT_TOKEN, &snapshot).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    let released = tokio::time::timeout(Duration::from_secs(5), async {
        while holds(&cell, 0, &snapshot) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    released.await.expect("its node is told");
    assert!(holds(&cell, 1, &snapshot), "a cache is its node's to clear");
}

/// The snapshot is gone for its tenant whatever its node does, and a repeat tells the node again.
#[tokio::test]
async fn a_node_that_is_away_holds_up_no_delete() {
    let (cell, snapshot) = cell().await;
    let transport = Faulty::new(&cell);
    let replica = cell.replica(&transport, "").await;
    transport.arm(1, Fault::Unreached);
    let deleted = delete(&cell, &replica.router(), TENANT_TOKEN, &snapshot).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(holds(&cell, 0, &snapshot), "{:?}", transport.take());
    let again = delete(&cell, &replica.router(), TENANT_TOKEN, &snapshot).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    let released = tokio::time::timeout(Duration::from_secs(5), async {
        while holds(&cell, 0, &snapshot) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    released.await.expect("the repeat tells its node");
}
