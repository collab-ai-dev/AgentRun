//! What a reload applies: nodes, budgets, the ticket key and the number of replicas. What it asks
//! others for, and what it leaves alone where it is refused; and when the boot file is written.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_api::boot::BootSnapshot;
use agentrun_cp_api::config::ServerConfig;
use agentrun_identity::SandboxId;
use agentrun_ticket::{IssuerKey, KeyId, KeySet, OfflineVerifier, TicketIssuer};
use axum::http::{Method, StatusCode};
use serde_json::Value;
use support::life::Calls;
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

/// A node that a reload names is served at once; its control token is what this server shows it.
#[tokio::test]
async fn a_node_that_a_reload_adds_registers_and_is_called() {
    let cell = Cell::new().await;
    let node = FakeNode::new(3, "nodec", "node0003");
    cell.transport.serve(node.origin.clone(), node.router());
    let register = async || {
        let (path, body) = ("/internal/v1/nodes/register", node.registration());
        cell.call(Method::POST, path, Some(&node.identity_token), Some(body))
            .await
    };
    let unknown = register().await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED, "{}", unknown.body);

    cell.secrets.put("/s/nodec-id", node.identity_token.clone());
    cell.secrets
        .put("/s/nodec-control", node.control_token.clone());
    let added = format!(
        "{}\n[[nodes]]\nnode_id = \"nodec\"\ninstance_uid = \"{:032x}\"\n\
         identity_token_file = \"/s/nodec-id\"\ncontrol_token_file = \"/s/nodec-control\"\n",
        config_text(cell.dir.path(), ""),
        3
    );
    let added = ServerConfig::parse(&added).unwrap();
    cell.server.reload(added).await.unwrap();
    let known = register().await;
    assert_eq!(known.status, StatusCode::OK, "{}", known.body);
    let calls = Calls::default();
    calls.watch(&cell, &node.origin, node.router(), |_| None);
    let list = "/v1/sandboxes?consistent=true";
    let listed = cell.call(Method::GET, list, Some(TENANT_TOKEN), None).await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(calls.take().len(), 1, "the list asked the node");
}

/// A caller's token is changed at one replica after the other, so both are known for a while.
#[tokio::test]
async fn both_tokens_of_a_rotation_open_the_routes_of_their_caller() {
    let cell = Cell::new().await;
    let next = "data-plane-next-0123456789";
    cell.secrets.put("/s/dp", format!("{next}\n{DP_TOKEN}\n"));
    let same = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    cell.server.reload(same).await.unwrap();
    let table = "/internal/v1/data-plane/nodes";
    for (token, status) in [
        (next, StatusCode::OK),
        (DP_TOKEN, StatusCode::OK),
        ("data-plane-other-0123456789", StatusCode::UNAUTHORIZED),
    ] {
        let reply = cell.call(Method::GET, table, Some(token), None).await;
        assert_eq!(reply.status, status, "{token}: {}", reply.body);
        if status == StatusCode::OK {
            let nodes = reply.body["nodes"].as_array().unwrap();
            assert_eq!(nodes.len(), cell.nodes.len());
        }
    }
}

/// The configuration of the cell with acme's budget of lists at `rate` a minute.
fn lists_at(cell: &Cell, rate: u32) -> ServerConfig {
    let text = config_text(cell.dir.path(), "").replace(
        "ticket = { rate = 1, burst = 2, period_secs = 60 }",
        &format!("list = {{ rate = {rate}, burst = {rate}, period_secs = 60 }}"),
    );
    ServerConfig::parse(&text).unwrap()
}

#[tokio::test]
async fn another_budget_acts_at_the_reload_and_what_was_spent_stays_spent() {
    let cell = Cell::new().await;
    let admitted = async |calls: usize| {
        let mut admitted = 0;
        for _ in 0..calls {
            let reply = cell
                .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
                .await;
            admitted += usize::from(reply.status == StatusCode::OK);
        }
        admitted
    };
    cell.server.reload(lists_at(&cell, 1)).await.unwrap();
    assert_eq!(admitted(3).await, 1);
    cell.server.reload(lists_at(&cell, 100)).await.unwrap();
    let after = admitted(110).await;
    assert!((98..=100).contains(&after), "{after}");
    cell.server.reload(lists_at(&cell, 1)).await.unwrap();
    assert_eq!(admitted(2).await, 0);
}

/// A reload that is refused changed nothing anywhere, and says why; one that brings nothing new
/// tells nobody anything.
#[tokio::test]
async fn a_refused_reload_and_one_with_nothing_new_ask_nobody_for_anything() {
    let cell = Cell::new().await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let terms = cell.placer.terms.lock().len();
    let own = config_text(cell.dir.path(), "");
    let reload = async |text: &str| cell.server.reload(ServerConfig::parse(text).unwrap()).await;
    let twice = own.replace("\"/s/globex\"", "\"/s/acme\"");
    let unread = own.replace("\"/s/globex\"", "\"/s/nowhere\"");
    let gone = own.replace("name = \"globex\"", "name = \"initech\"");
    for (text, why) in [
        (own.replace("8443", "9443"), "api.listen"),
        (gone, "globex"),
        (twice, "one secret"),
        (unread, "/s/nowhere"),
    ] {
        let refused = reload(&text).await.unwrap_err().to_string();
        assert!(refused.contains(why), "{why}: {refused}");
        assert_eq!(calls.take(), [""; 0], "{why}");
        assert_eq!(cell.placer.terms.lock().len(), terms, "{why}");
        for token in [TENANT_TOKEN, OTHER_TOKEN] {
            let list = "/v1/sandboxes?state=running";
            let reply = cell.call(Method::GET, list, Some(token), None).await;
            assert_eq!(reply.status, StatusCode::OK, "{why}: {}", reply.body);
        }
        calls.take();
    }
    reload(&own).await.unwrap();
    cell.server.push_policies().await.unwrap();
    let written = calls.take().into_iter().filter(|c| !c.contains(" GET "));
    assert_eq!(written.collect::<Vec<_>>(), [""; 0]);
    // The placement step is given the same terms again.
    let given = cell.placer.terms.lock();
    let (before, again) = given.split_at(terms);
    assert!(
        again.iter().all(|terms| before.contains(terms)),
        "{again:?}"
    );
}

/// The boot file is what the store answered, and its age says when: a write that changes nothing
/// would say that the store was heard of when it was not.
#[tokio::test]
async fn the_boot_file_is_written_at_the_start_and_where_something_changed() {
    let cell = Cell::new().await;
    let path = cell.dir.path().join("boot.json");
    let kept = || BootSnapshot::read(&path).unwrap().unwrap().snapshot;
    let first = kept();
    let names: Vec<&str> = first.tenants.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["acme", "globex"]);
    let policies = store_admin_get(&cell, "/internal/v1/tenants/policies/snapshot").await;
    assert_eq!(
        first.policies.revision,
        policies["revision"].as_u64().unwrap()
    );
    assert!(first.nodes.nodes.is_empty(), "none had registered");

    cell.server.keep_boot_snapshot().await.unwrap();
    let nodes = kept();
    assert_eq!(nodes.nodes.nodes.len(), 2);
    assert_eq!(nodes.policies, first.policies);

    // Nothing moved: what somebody else put there stays.
    std::fs::write(&path, b"not written over").unwrap();
    cell.server.keep_boot_snapshot().await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"not written over");

    // A tenant that a reload adds is in the file, though the store's nodes are the same.
    cell.secrets.put("/s/initech", "initech-token-0123456789");
    let added = "[[tenants]]\nname = \"initech\"\ntoken_file = \"/s/initech\"\nauth_epoch = 1\n";
    let added = ServerConfig::parse(&config_text(cell.dir.path(), added)).unwrap();
    cell.server.reload(added).await.unwrap();
    cell.server.keep_boot_snapshot().await.unwrap();
    let grown = kept();
    assert_eq!(grown.tenants.len(), 3);
    assert_eq!(grown.nodes.nodes, nodes.nodes.nodes);
}

/// What the store answers to a read of the API server.
async fn store_admin_get(cell: &Cell, path: &str) -> Value {
    let (status, body) = cell.store_call(Method::GET, path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}
