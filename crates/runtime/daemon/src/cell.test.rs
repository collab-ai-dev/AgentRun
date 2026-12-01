#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_identity::{ArtifactId, SandboxId, TenantId};
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt, ArchiveAuthority};
use agentrun_vmm_simulated::SimBackend;
use axum::Json;
use axum::routing::post;
use parking_lot::Mutex;

use super::{AttemptNames, CellArchives, CellClient};

fn attempt() -> ArchiveAttempt {
    static ARTIFACT: OnceLock<ArtifactId> = OnceLock::new();
    ArchiveAttempt {
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap(),
        artifact: *ARTIFACT
            .get_or_init(|| ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap())),
        tenancy: 2,
        attempt: 1,
        operation: None,
        commit_not_after_ms: 1_000,
        location: None,
        copies: Vec::new(),
        manifest_digest: None,
    }
}

#[test]
fn an_attempt_keeps_its_name_until_it_is_decided() {
    let dir = tempfile::tempdir().unwrap();
    let names = AttemptNames::under(dir.path());
    let first = names.name(&attempt()).unwrap();
    assert_eq!(
        names.name(&attempt()).unwrap(),
        first,
        "a retry names the same attempt"
    );
    assert_eq!(
        AttemptNames::under(dir.path()).name(&attempt()).unwrap(),
        first,
        "a restarted process names it alike"
    );
    names.forget(&attempt());
    assert_ne!(names.name(&attempt()).unwrap(), first);
}

#[test]
fn a_cell_url_is_http_or_https_with_an_identity() {
    assert!(CellClient::new("ftp://cell", String::new(), None, Duration::from_secs(1)).is_err());
    assert!(CellClient::new("https://cell", String::new(), None, Duration::from_secs(1)).is_err());
}

#[test]
fn an_abandon_reaches_the_cell_with_the_node_s_token_and_names_its_attempt() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let seen: Arc<Mutex<Vec<(String, serde_json::Value)>>> = Arc::default();
    let address = runtime.block_on(async {
        let seen = Arc::clone(&seen);
        let router = axum::Router::new()
            .route(
                "/internal/v1/archives:abandon",
                post({
                    let seen = Arc::clone(&seen);
                    move |headers: http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        let token = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default()
                            .to_owned();
                        seen.lock().push((token, body));
                        Json(serde_json::json!({"outcome": "abandoned"}))
                    }
                }),
            )
            .route(
                "/internal/v1/archives:commit",
                post(|| async { (http::StatusCode::SERVICE_UNAVAILABLE, "busy") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let dir = tempfile::tempdir().unwrap();
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    let names = AttemptNames::under(dir.path());
    let archives: CellArchives<SimBackend> = CellArchives::new(
        client,
        names.clone(),
        Arc::new(OnceLock::new()),
        runtime.handle().clone(),
    );
    assert!(archives.available());
    let id = names.name(&attempt()).unwrap();
    assert_eq!(
        archives.abandon(&attempt()).unwrap(),
        ArchiveAnswer::Abandoned
    );
    let seen = seen.lock().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "Bearer node-token");
    assert_eq!(seen[0].1["archive_attempt_id"], serde_json::json!(id));
    assert_eq!(seen[0].1["tenancy"], "2");
    assert_ne!(
        names.name(&attempt()).unwrap(),
        id,
        "a decided attempt is forgotten"
    );
    // A commit before the node's interfaces exist is no answer; nor is a refusal of the cell.
    assert!(archives.commit(&attempt()).is_err());
    // The node's own archive has no operation to tell why it failed.
    assert!(archives.fail(&attempt(), "lost").is_ok());
}
