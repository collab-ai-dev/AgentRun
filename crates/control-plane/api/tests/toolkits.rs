//! Toolkits: which builds are refused before anything hears of them, whose toolkits a list names,
//! and what a create that mounts them hands its node.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::Calls;
use support::*;

const HOST: &str = "tools.example.com";

/// A cell that reads toolkits from [`HOST`] alone.
async fn cell() -> Cell {
    let cell = Cell::new().await;
    let path = "/internal/v1/toolkits/hosts";
    store_admin(&cell.store, Method::PUT, path, json!({"hosts": [HOST]})).await;
    cell
}

/// The archive `name` of a bucket at [`HOST`], with the key that opens it.
fn kit(name: &str) -> Value {
    json!({"format": "tar", "source": {
        "url": format!("s3://kits/{name}.tar"), "endpoint": format!("https://{HOST}"),
        "access_key_id": "AKID", "secret_access_key": "s3cr3t",
    }})
}

async fn build(cell: &Cell, token: &str, body: Value, k: &str) -> Reply {
    let path = "/v1/toolkits";
    cell.call_with(Method::POST, path, Some(token), Some(body), &key(k))
        .await
}

/// The toolkit `n` of the cell's tenant, ready under the digest that `n` names.
async fn ready(cell: &Cell, n: u8) -> (String, String) {
    let name = format!("tk-{n}");
    let accepted = build(cell, TENANT_TOKEN, kit(&name), &name).await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let toolkit = text(&accepted.body["toolkit"]["toolkit_id"]);
    let operation = text(&accepted.body["operation"]["operation_id"]);
    let lease = json!({"holder": "w1", "ttl_secs": 60});
    let path = format!("/internal/v1/operations/{operation}/lease");
    store_admin(&cell.store, Method::POST, &path, lease).await;
    let digest = format!("sha256:{}", format!("{n:02x}").repeat(32));
    let made = json!({
        "operation_id": operation, "holder": "w1", "lease_fence": 1, "digest": digest,
        "size_bytes": 4096, "origin_id": "o1",
        "origin": format!("objects/{digest}.0190f000aaaa7bbb8ccc0000000004{n:02x}"),
    });
    let path = format!("/internal/v1/toolkits/{toolkit}:ready");
    store_admin(&cell.store, Method::POST, &path, made).await;
    (toolkit, digest)
}

async fn list(cell: &Cell, token: &str) -> Vec<String> {
    let reply = cell.call(Method::GET, "/v1/toolkits", Some(token), None);
    let reply = reply.await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let toolkits = reply.body["toolkits"].as_array().unwrap();
    toolkits
        .iter()
        .map(|t| t["toolkit_id"].as_str().unwrap().to_owned())
        .collect()
}

/// A build is recorded before a node is asked, so what no node could do is refused first. The
/// refusal is read by people: it repeats neither the key nor the query, which may sign the
/// download.
#[tokio::test]
async fn a_source_that_cannot_be_read_is_refused_before_anything_is_recorded() {
    let cell = cell().await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    let bucket = "s3://kits/kit.tar";
    let web = format!("https://{HOST}/kits/?sig=QUERY");
    let server = format!("https://{HOST}");
    for (n, (url, endpoint, format)) in [
        ("https://other.example.com/kit.tar?sig=QUERY", None, "tar"),
        (bucket, Some("https://other.example.com"), "tar"),
        // Only an object store lists what a directory holds.
        (web.as_str(), None, "directory"),
        (bucket, None, "tar"),
        // One object has a key, and a key's `%` starts an escape.
        ("s3://kits/", Some(server.as_str()), "tar"),
        ("s3://kits/100%.tar", Some(server.as_str()), "tar"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = kit("kit");
        body["format"] = json!(format);
        let source = body["source"].as_object_mut().unwrap();
        source.insert("url".to_owned(), json!(url));
        source.remove("endpoint");
        if let Some(endpoint) = endpoint {
            source.insert("endpoint".to_owned(), json!(endpoint));
        }
        let refused = build(&cell, TENANT_TOKEN, body, &format!("r-{n}")).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
        let said = refused.body.to_string();
        for secret in ["AKID", "s3cr3t", "QUERY"] {
            assert!(!said.contains(secret), "{said}");
        }
    }
    // Only an archive is unpacked, or not.
    let mut body = kit("kit");
    body["format"] = json!("file");
    body["extract"] = json!(false);
    let refused = build(&cell, TENANT_TOKEN, body, "extract").await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    let written: Vec<_> = calls.take().into_iter().collect();
    assert!(!written.iter().any(|c| !c.contains(" GET ")), "{written:?}");
}

/// A build goes to the node whose turn its operation is, a repeated one where the first went, and
/// a cell in which no node builds toolkits refuses it before anything is recorded.
#[tokio::test]
async fn a_build_goes_to_the_node_whose_turn_it_is() {
    let cell = cell().await;
    for n in 0..4 {
        let name = format!("tk-{n}");
        let first = build(&cell, TENANT_TOKEN, kit(&name), &name).await;
        assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.body);
        // It asks once more, with the same key.
        ready(&cell, n).await;
    }
    let mut works = Vec::new();
    for node in &cell.nodes {
        for sent in node.toolkit_builds.lock().iter() {
            let turn = |name: &str| agentrun_domain::turn_of(sent.operation_id.as_bytes(), name);
            let next = cell.nodes.iter().map(|other| turn(&other.node_id)).max();
            assert_eq!(Some(turn(&node.node_id)), next, "{}", node.node_id);
            works.push(sent.operation_id.to_string());
        }
    }
    works.sort();
    works.dedup();
    assert_eq!(works.len(), 4);

    for node in &cell.nodes {
        let mut body = node.registration();
        body["capabilities"] = json!(["backend.simulated", "guest.linux"]);
        let path = "/internal/v1/nodes/register";
        let token = Some(&*node.identity_token);
        let made = cell.call(Method::POST, path, token, Some(body)).await;
        assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    }
    cell.server.refresh_nodes().await.unwrap();
    let refused = build(&cell, TENANT_TOKEN, kit("none"), "none").await;
    assert_eq!(
        refused.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        refused.body
    );
}

#[tokio::test]
async fn a_tenant_lists_its_own_toolkits_and_no_deleted_one() {
    let cell = cell().await;
    let (first, _) = ready(&cell, 1).await;
    let (second, _) = ready(&cell, 2).await;
    let theirs = build(&cell, OTHER_TOKEN, kit("theirs"), "tk-9").await;
    let theirs = theirs.body["toolkit"]["toolkit_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut ours = list(&cell, TENANT_TOKEN).await;
    ours.sort();
    let mut both = vec![first.clone(), second.clone()];
    both.sort();
    assert_eq!(ours, both);
    assert_eq!(list(&cell, OTHER_TOKEN).await, [theirs]);
    let path = format!("/v1/toolkits/{first}");
    let gone = cell
        .call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &key("d-1"))
        .await;
    assert!(gone.status.is_success(), "{}", gone.body);
    assert_eq!(list(&cell, TENANT_TOKEN).await, [second]);
}

#[tokio::test]
async fn each_start_but_a_snapshot_s_carries_the_toolkits_in_the_order_they_were_named() {
    let cell = cell().await;
    let owner = cell.tenant();
    let version = register_template(&cell.store, owner, "python", 1).await;
    let of = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    prepare(&cell.store, owner, &version, of).await;
    let snapshot = ready_checkpoint(&cell.store, owner, Checkpoint { n: 2, ..of }).await;
    let (one, one_digest) = ready(&cell, 1).await;
    let (two, two_digest) = ready(&cell, 2).await;
    // The second one first.
    let toolkits = json!([
        {"toolkit": two, "path": "/opt/two", "mode": "rw"}, {"toolkit": one, "path": "/opt/one"},
    ]);
    let create = async |source: &Value, toolkits: &Value| {
        let body = json!({"source": source, "toolkits": toolkits, "exports": "/opt/out"});
        let path = "/v1/sandboxes";
        cell.call(Method::POST, path, Some(TENANT_TOKEN), Some(body))
            .await
    };
    let named = format!("{owner}/python");
    let startup = json!({"kind": "startup"});
    let boot = json!({"kind": "boot", "template": named});
    for source in [
        &json!({"kind": "boot", "template": "base"}),
        &boot,
        &json!({"kind": "restore", "template": "base", "from": startup}),
        &json!({"kind": "restore", "template": named, "from": startup}),
    ] {
        let created = create(source, &toolkits).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let request = cell.placer.requests.lock().last().unwrap().clone();
        let workload: Value = serde_json::from_slice(&request.workload).unwrap();
        let start = &workload["start"];
        assert_eq!(start["export_path"], "/opt/out", "{source}");
        let mounts = start["toolkit_mounts"].as_array().unwrap();
        let told = |of: &Value| {
            let text = |field: &str| of[field].as_str().unwrap().to_owned();
            let index = of["index"].as_u64().unwrap();
            (
                index,
                text("toolkit"),
                text("digest"),
                text("path"),
                text("mode"),
            )
        };
        let expected = [
            (
                0,
                two.clone(),
                two_digest.clone(),
                "/opt/two".into(),
                "rw".into(),
            ),
            (
                1,
                one.clone(),
                one_digest.clone(),
                "/opt/one".into(),
                "ro".into(),
            ),
        ];
        assert_eq!(mounts.iter().map(told).collect::<Vec<_>>(), expected);
    }

    let placed = cell.placer.requests.lock().len();
    let of_snapshot = json!({"kind": "restore", "template": "base",
        "from": {"kind": "snapshot", "snapshot": snapshot}});
    let at = |path: &str| json!([{"toolkit": one, "path": path}]);
    let nine: Vec<_> = (0..9)
        .map(|n| {
            json!({"toolkit": format!("art1-{owner}-0190f000aaaa7bbb8ccc5555555555{n:02x}"),
            "path": format!("/opt/{n}")})
        })
        .collect();
    for (source, toolkits) in [
        (&of_snapshot, &toolkits),
        (&boot, &at("/proc/kits")),
        (&boot, &json!(nine)),
    ] {
        let refused = create(source, toolkits).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    assert_eq!(cell.placer.requests.lock().len(), placed);
}
