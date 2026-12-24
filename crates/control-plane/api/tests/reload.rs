//! What a reload applies beside tenants and nodes: the ticket key and the number of replicas.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_api::config::ServerConfig;
use agentrun_identity::SandboxId;
use agentrun_ticket::{IssuerKey, KeyId, KeySet, OfflineVerifier, TicketIssuer};
use axum::http::{Method, StatusCode};
use support::*;

fn key(kid: &str, seed: &[u8; 32]) -> IssuerKey {
    TicketIssuer::new(KeyId::parse(kid).unwrap(), seed).issuer_key()
}

/// Whether a new `connect` ticket verifies under `key`.
async fn signs_with(cell: &Cell, sandbox: &SandboxId, key: IssuerKey) -> bool {
    let path = format!("/v1/sandboxes/{sandbox}/connect");
    let reply = cell
        .call(Method::POST, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let now = reply.body["expires_at_ms"].as_i64().unwrap() / 1_000 - 10;
    OfflineVerifier::new(KeySet::new([key]).unwrap(), 0)
        .verify(reply.body["ticket"].as_str().unwrap(), now)
        .is_ok()
}

#[tokio::test]
async fn a_reload_signs_with_another_key_that_the_verifiers_hold() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    // Its budget of tickets is a small one until the last reload.
    let text = config_text(cell.dir.path(), "").replace(
        "ticket = { rate = 1, burst = 2,",
        "ticket = { rate = 99, burst = 99,",
    );
    let listed = |seed: &[u8; 32]| {
        let next = key("k2", seed);
        text.replace(
            "signing_key_id = \"k1\"\n",
            &format!(
                "signing_key_id = \"k2\"\nverifier_keys = [{{ kid = \"k2\", public_key = \"{}\" }}]\n",
                next.public_key_text()
            ),
        )
    };
    let reload = async |text: &str| cell.server.reload(ServerConfig::parse(text).unwrap()).await;
    let first = TicketIssuer::from_seed_text(KeyId::parse("k1").unwrap(), SEED)
        .unwrap()
        .issuer_key();
    assert!(signs_with(&cell, &id, first.clone()).await);

    // Another seed under the ID in use: every verifier would refuse the tickets.
    cell.secrets
        .put("/s/seed", TicketIssuer::seed_text(&[7; 32]));
    let refused = reload(&text).await.unwrap_err();
    assert!(refused.to_string().contains("signing_key_id"), "{refused}");

    // A key that the verifiers do not hold.
    let refused = reload(&listed(&[8; 32])).await.unwrap_err();
    assert!(refused.to_string().contains("verifier_keys"), "{refused}");
    assert!(signs_with(&cell, &id, first).await);

    reload(&listed(&[7; 32])).await.unwrap();
    assert!(signs_with(&cell, &id, key("k2", &[7; 32])).await);
}

#[tokio::test]
async fn a_reload_divides_the_budgets_by_another_number_of_replicas() {
    let cell = Cell::new().await;
    let text = config_text(cell.dir.path(), "")
        .replace(
            "domain = \"cell-a\"\n",
            "domain = \"cell-a\"\nreplicas = 2\n",
        )
        .replace(
            "ticket = { rate = 1, burst = 2, period_secs = 60 }",
            "list = { rate = 4, burst = 4, period_secs = 60 }",
        );
    cell.server
        .reload(ServerConfig::parse(&text).unwrap())
        .await
        .unwrap();
    let mut admitted = 0;
    for _ in 0..4 {
        let reply = cell
            .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
            .await;
        admitted += usize::from(reply.status == StatusCode::OK);
    }
    assert_eq!(admitted, 2);
}
