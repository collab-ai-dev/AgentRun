//! The E2B facade over the server's own service: what its calls ask of the store and the nodes, and
//! that they say of a sandbox what the native routes say.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_api::metrics::REPLICA_METRICS;
use agentrun_identity::SandboxId;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::Calls;
use support::*;

/// A call through the facade with tenant acme's key.
async fn e2b(cell: &Cell, method: Method, path: &str, body: Option<Value>) -> Reply {
    let path = format!("/e2b{path}");
    cell.call_with(method, &path, None, body, &[("x-api-key", E2B_KEY)])
        .await
}

/// A cell with a template of acme's that runs the SDK's daemon.
async fn cell() -> Cell {
    let cell = Cell::new().await;
    let probe = json!({"kind": "exec", "argv": ["true"]});
    let envd = json!({"start": {
        "argv": ["/bin/serve"], "env": {}, "envd": true,
        "readiness": {"probe": probe, "period_ms": 100, "timeout_secs": 30}
    }});
    register_template_of(&cell.store, cell.tenant(), "python", 1, envd).await;
    cell
}

async fn create(cell: &Cell, more: Value) -> SandboxId {
    let mut body = json!({"templateID": "python", "timeout": 300});
    for (name, value) in more.as_object().unwrap() {
        body[name] = value.clone();
    }
    let made = e2b(cell, Method::POST, "/sandboxes", Some(body)).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.body["sandboxID"].as_str().unwrap().parse().unwrap()
}

/// The facade reads the template to learn that it runs the daemon, and the create to start it. The
/// second create of a name asks the store for nothing at all.
#[tokio::test]
async fn a_create_reads_its_template_once() {
    let cell = cell().await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    create(&cell, json!({})).await;
    let reads = calls.take();
    let templates = reads.iter().filter(|call| call.contains("python"));
    assert!(templates.count() <= 1, "{reads:?}");
    create(&cell, json!({})).await;
    assert_eq!(calls.take(), [""; 0]);
}

#[tokio::test]
async fn the_facade_says_of_a_sandbox_what_the_native_read_says() {
    let cell = cell().await;
    let id = create(&cell, json!({"metadata": {"team": "a b"}})).await;
    let other = create(&cell, json!({"metadata": {"team": "c"}})).await;
    for (sandbox, team) in [(id, "a b"), (other, "c")] {
        let holds = |node: &Arc<FakeNode>| {
            let mut records = node.records.lock();
            let record = records.get_mut(&sandbox.to_string());
            record.is_some_and(|r| r.labels.insert("team".into(), team.into()).is_none())
        };
        assert!(cell.nodes.iter().any(holds));
    }
    let native = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(native.status, StatusCode::OK, "{}", native.body);
    let read = e2b(&cell, Method::GET, &format!("/sandboxes/{id}"), None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["sandboxID"], native.body["sandbox_id"]);
    assert_eq!(read.body["state"], native.body["state"]);

    // Its filters are the native ones: the nodes see them, and the other sandbox stays out.
    let path = "/v2/sandboxes?metadata=team%3Da%2520b&state=running";
    let list = e2b(&cell, Method::GET, path, None).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    assert_eq!(list.body.as_array().unwrap().len(), 1, "{}", list.body);
    assert_eq!(list.body[0]["sandboxID"], id.to_string());
}

/// A node sorts out what it holds itself: it is sent the filters, and not every sandbox back.
#[tokio::test]
async fn a_list_sends_its_filters_to_every_node() {
    let cell = cell().await;
    let asked: Arc<parking_lot::Mutex<Vec<Value>>> = Arc::default();
    for node in &cell.nodes {
        let asked = Arc::clone(&asked);
        let listen = move |request: axum::extract::Request, next: axum::middleware::Next| {
            let asked = Arc::clone(&asked);
            async move {
                let (head, body) = request.into_parts();
                let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
                asked.lock().push(serde_json::from_slice(&body).unwrap());
                let request = axum::extract::Request::from_parts(head, body.into());
                next.run(request).await
            }
        };
        let router = node.router().layer(axum::middleware::from_fn(listen));
        cell.transport.serve(node.origin.clone(), router);
    }
    let path = "/v2/sandboxes?metadata=team%3Da%2520b&state=running,paused";
    let list = e2b(&cell, Method::GET, path, None).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    let sent = std::mem::take(&mut *asked.lock());
    assert_eq!(sent.len(), cell.nodes.len(), "{sent:?}");
    for query in sent {
        assert_eq!(query["labels"], json!({"team": "a b"}), "{query}");
        let states = query["states"].as_array().unwrap();
        assert!(states.contains(&json!("running")), "{query}");
        assert!(!states.contains(&json!("terminating")), "{query}");
    }
    // The cell's own interface: a value holds what follows the first `=`.
    let both = "?state=running&state=paused&label=team%3Dml&label=role%3Dx%3Dy";
    for (filter, labels) in [
        (both, json!({"team": "ml", "role": "x=y"})),
        ("", Value::Null),
    ] {
        let path = format!("/v1/sandboxes{filter}");
        let list = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(list.status, StatusCode::OK, "{}", list.body);
        let sent = std::mem::take(&mut *asked.lock());
        assert_eq!(sent.len(), cell.nodes.len(), "{sent:?}");
        for query in sent {
            assert_eq!(query["labels"], labels, "{query}");
            let states = query["states"].as_array();
            assert_eq!(states.is_some(), !filter.is_empty(), "{query}");
            let has = |state: &str| states.is_some_and(|all| all.contains(&json!(state)));
            assert_eq!(
                has("running") && has("paused_local_ready"),
                !filter.is_empty()
            );
            assert!(!has("terminating"), "{query}");
        }
    }
}

/// No node holds an archived sandbox: the store's row alone answers, as a paused one that waits
/// for its resume.
#[tokio::test]
async fn an_archived_sandbox_is_read_as_paused() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    cell.archive(&cell.nodes[0], &id, None).await;
    let read = e2b(&cell, Method::GET, &format!("/sandboxes/{id}"), None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["state"], "paused", "{}", read.body);
    let native = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(native.body["archived"], true, "{}", native.body);
    let template = native.body["template"].as_str().unwrap();
    assert_eq!(read.body["templateID"], template, "{}", read.body);
}

/// The SDK reaches its daemon through the ingress, by its port alone and for as long as a ticket
/// may live.
#[tokio::test]
async fn the_daemon_s_ticket_is_one_of_the_ingress_for_its_port() {
    use agentrun_ticket::{KeyId, KeySet, OfflineVerifier, TicketIssuer, TicketKind};

    let cell = cell().await;
    let body = json!({"templateID": "python", "timeout": 300});
    let made = e2b(&cell, Method::POST, "/sandboxes", Some(body)).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.body["sandboxID"].as_str().unwrap().to_owned();
    let read = e2b(&cell, Method::GET, &format!("/sandboxes/{id}"), None).await;
    let issuer = TicketIssuer::from_seed_text(KeyId::parse("k1").unwrap(), SEED).unwrap();
    let verifier = OfflineVerifier::new(KeySet::new([issuer.issuer_key()]).unwrap(), 5);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = i64::try_from(now.unwrap().as_secs()).unwrap();
    for answer in [made, read] {
        let ticket = answer.body["envdAccessToken"].as_str().unwrap();
        let ticket = verifier.verify(ticket, now).unwrap();
        assert_eq!(ticket.sandbox_id().to_string(), id);
        let port = 49_983.try_into().unwrap();
        assert_eq!(ticket.kind(), TicketKind::Ingress { port });
        assert!((86_390..=86_400).contains(&(ticket.expires_at() - now)));
    }
}

/// The SDK names no operation, so two pauses are two, and each is kept as the tenant keeps its own.
#[tokio::test]
async fn each_pause_is_one_of_its_own() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let path = format!("/sandboxes/{id}/pause");
    let pauses = || {
        let verbs = cell.nodes.iter().flat_map(|node| node.verbs.lock().clone());
        let pauses = verbs.filter(|(verb, _)| verb == "pause");
        pauses.map(|(_, body)| body).collect::<Vec<_>>()
    };
    for asked in 1..=2 {
        // The call waits for the archive, which nobody makes here.
        let reaches_its_node = async {
            while pauses().len() < asked {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        tokio::select! {
            reply = e2b(&cell, Method::POST, &path, Some(json!({}))) => {
                panic!("the pause ended: {} {}", reply.status, reply.body);
            }
            () = reaches_its_node => {}
        }
    }
    let [first, second] = &pauses()[..] else {
        panic!("another number of pauses");
    };
    // The tenant states nothing: it archives at once.
    assert_eq!(first["retention"], "archived");
    assert_eq!(second["retention"], "archived");
    let operation = |pause: &Value| {
        pause["mutation"]["operation_id"]
            .as_str()
            .map(str::to_owned)
    };
    assert!(operation(first).is_some());
    assert_ne!(operation(first), operation(second));
}

/// Whatever is no sandbox ID names no sandbox, on every route alike, and no peer is asked.
#[tokio::test]
async fn a_text_that_is_no_sandbox_id_is_not_found_on_every_call() {
    let cell = cell().await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for (method, path, body) in [
        (Method::GET, "", None),
        (Method::DELETE, "", None),
        (Method::POST, "/pause", Some(json!({}))),
        (Method::POST, "/connect", Some(json!({"timeout": 60}))),
        (Method::POST, "/timeout", Some(json!({"timeout": 60}))),
        (Method::GET, "/metrics", None),
    ] {
        let reply = e2b(&cell, method, &format!("/sandboxes/nope{path}"), body).await;
        assert_eq!(
            reply.status,
            StatusCode::NOT_FOUND,
            "{path}: {}",
            reply.body
        );
    }
    assert_eq!(calls.take(), [""; 0]);
}

/// No node knows an archived sandbox: the call that runs it again finds it in the store, and any
/// node takes it.
#[tokio::test]
async fn a_connect_runs_an_archived_sandbox_again_and_a_timeout_does_not() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    cell.archive(&cell.nodes[0], &id, None).await;
    let call = async |verb: &str, timeout: u32| {
        let path = format!("/sandboxes/{id}/{verb}");
        e2b(
            &cell,
            Method::POST,
            &path,
            Some(json!({"timeout": timeout})),
        )
        .await
    };
    let timeout = call("timeout", 600).await;
    assert_eq!(timeout.status, StatusCode::NOT_FOUND, "{}", timeout.body);
    assert!(cell.nodes.iter().all(|node| !node.runs(&id)));

    let connected = call("connect", 200).await;
    assert_eq!(connected.status, StatusCode::CREATED, "{}", connected.body);
    assert!(connected.body["envdAccessToken"].is_string());
    assert_eq!(cell.nodes.iter().filter(|node| node.runs(&id)).count(), 1);
    let read = e2b(&cell, Method::GET, &format!("/sandboxes/{id}"), None).await;
    assert_eq!(read.body["state"], "running", "{}", read.body);
}

/// To a caller that may not read it, a template is one that does not exist.
#[tokio::test]
async fn a_template_of_another_tenant_starts_nothing_until_it_is_shared() {
    let cell = cell().await;
    let (caller, owner) = (cell.tenant(), cell.server.tenants()["globex"]);
    let probe = json!({"kind": "exec", "argv": ["true"]});
    let start = json!({
        "argv": ["/bin/serve"], "env": {}, "envd": true,
        "readiness": {"probe": probe, "period_ms": 100, "timeout_secs": 30}
    });
    let private = json!({"start": start});
    register_template_of(&cell.store, owner, "secret", 2, private).await;
    let shared = json!({"start": start, "grants": [caller]});
    register_template_of(&cell.store, owner, "shared", 3, shared).await;
    let create = async |name: &str| {
        let body = json!({"templateID": format!("{owner}/{name}"), "timeout": 300});
        e2b(&cell, Method::POST, "/sandboxes", Some(body)).await
    };
    let [unknown, secret] = [create("nobody").await, create("secret").await];
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);
    assert_eq!(secret.status, StatusCode::NOT_FOUND, "{}", secret.body);
    let words = |reply: &Reply, name: &str| reply.body.to_string().replace(name, "<name>");
    assert_eq!(words(&unknown, "nobody"), words(&secret, "secret"));
    assert_eq!(cell.placer.requests.lock().len(), 0);
    let shared = create("shared").await;
    assert_eq!(shared.status, StatusCode::CREATED, "{}", shared.body);
}

/// The second client finds the restore of the first under way, at the store alone.
#[tokio::test]
async fn a_second_connect_waits_for_the_restore_of_the_first() {
    use std::time::Duration;

    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    cell.archive(&cell.nodes[0], &id, None).await;
    for node in &cell.nodes {
        let slow = support::restores::Next::Slow(Duration::from_millis(400));
        node.restores.next.lock().push_back(slow);
    }
    let restores = || {
        let sent = cell
            .nodes
            .iter()
            .map(|node| node.restores.sent.lock().len());
        sent.sum::<usize>()
    };
    let path = format!("/sandboxes/{id}/connect");
    let connect = || e2b(&cell, Method::POST, &path, Some(json!({"timeout": 200})));
    let meanwhile = async {
        while restores() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let read = e2b(&cell, Method::GET, &format!("/sandboxes/{id}"), None).await;
        (read, connect().await)
    };
    let (first, (read, second)) = tokio::join!(connect(), meanwhile);
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    for reply in [&first, &second] {
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        assert!(reply.body["envdAccessToken"].is_string());
    }
    assert_eq!(restores(), 1);
    assert_eq!(cell.nodes.iter().filter(|node| node.runs(&id)).count(), 1);
}

/// A field that the qualified SDK does not send is refused by its name and counted, each time: it
/// is how an operator learns of clients with a later release.
#[tokio::test]
async fn a_field_that_the_qualified_sdk_does_not_send_is_counted() {
    let cell = cell().await;
    let counted = || REPLICA_METRICS.e2b_unknown_fields_total.value();
    // No other test of this binary sends one.
    let before = counted();
    for times in 1..=2 {
        let body = json!({"templateID": "python", "timeout": 300, "gpuCount": 1});
        let refused = e2b(&cell, Method::POST, "/sandboxes", Some(body)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
        let words = refused.body.to_string();
        assert!(words.contains("gpuCount"), "{words}");
        assert_eq!(counted(), before + times);
    }
    assert_eq!(cell.placer.requests.lock().len(), 0);
    create(&cell, json!({})).await;
    assert_eq!(counted(), before + 2);
}

/// The node that holds `id`.
fn holder<'a>(cell: &'a Cell, id: &SandboxId) -> &'a Arc<FakeNode> {
    let holds = |node: &&Arc<FakeNode>| node.records.lock().contains_key(&id.to_string());
    cell.nodes.iter().find(holds).unwrap()
}

/// The answer of a pause waits for the archive that the node makes, and is the archive's.
#[tokio::test]
async fn a_pause_ends_with_its_archive() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let node = holder(&cell, &id);
    let archived = async {
        let operation = loop {
            let sent = node.verbs.lock().iter().find_map(|(verb, body)| {
                (verb == "pause").then(|| body["mutation"]["operation_id"].clone())
            });
            match sent {
                Some(operation) => break operation,
                None => tokio::time::sleep(std::time::Duration::from_millis(5)).await,
            }
        };
        let operation = agentrun_identity::Uuid::parse(operation.as_str().unwrap()).unwrap();
        let operation = agentrun_identity::OperationId::from_uuid(operation);
        cell.archive(node, &id, Some(operation)).await;
    };
    let path = format!("/sandboxes/{id}/pause");
    let (paused, ()) = tokio::join!(e2b(&cell, Method::POST, &path, None), archived);
    assert_eq!(paused.status, StatusCode::NO_CONTENT, "{}", paused.body);
}

#[tokio::test]
async fn a_timeout_and_a_kill_are_the_node_s() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let node = holder(&cell, &id);
    let path = format!("/sandboxes/{id}");
    let body = Some(json!({"timeout": 900}));
    let set = e2b(&cell, Method::POST, &format!("{path}/timeout"), body).await;
    assert_eq!(set.status, StatusCode::NO_CONTENT, "{}", set.body);
    let ttl = node.records.lock()[&id.to_string()]
        .effective_lifecycle
        .ttl_secs;
    assert_eq!(ttl, Some(900));
    let touched = node.verbs.lock().iter().any(|(verb, _)| verb == "touch");
    assert!(touched, "the deadline counts from the call");

    let killed = e2b(&cell, Method::DELETE, &path, None).await;
    assert_eq!(killed.status, StatusCode::NO_CONTENT, "{}", killed.body);
    assert!(!node.runs(&id));
    let again = e2b(&cell, Method::DELETE, &path, None).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND, "{}", again.body);
}

/// The figures are the daemon's, as the node read them; without them there are none to show.
#[tokio::test]
async fn the_metrics_are_what_the_node_read_from_the_daemon() {
    use axum::response::IntoResponse as _;

    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let node = holder(&cell, &id);
    for figures in [true, false] {
        let envd = figures.then(|| {
            json!({"cpu_count": 2, "cpu_used_pct": 12.5, "mem_used": 7, "mem_total": 9,
                "disk_used": 3, "disk_total": 4})
        });
        let mut usage = json!({
            "sandbox_id": id.to_string(),
            "execution_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(77)),
            "sampled_at_ms": 1_800_000_000_500_u64,
            "host": {"cpu_usec": 1, "memory_bytes": 2},
        });
        if let Some(envd) = envd {
            usage["envd"] = envd;
        }
        Calls::default().watch(&cell, &node.origin, node.router(), move |call| {
            (call.ends_with("usage")).then(|| axum::Json(usage.clone()).into_response())
        });
        let read = e2b(
            &cell,
            Method::GET,
            &format!("/sandboxes/{id}/metrics"),
            None,
        )
        .await;
        if figures {
            assert_eq!(read.status, StatusCode::OK, "{}", read.body);
            let sample = &read.body[0];
            assert_eq!(sample["timestampUnix"], 1_800_000_000);
            assert_eq!(
                (&sample["cpuCount"], &sample["memUsed"]),
                (&json!(2), &json!(7))
            );
            assert_eq!(
                (&sample["diskUsed"], &sample["memCache"]),
                (&json!(3), &json!(0))
            );
        } else {
            assert_eq!(
                read.status,
                StatusCode::SERVICE_UNAVAILABLE,
                "{}",
                read.body
            );
            assert_eq!(read.body["error_code"], "envd_figures_missing");
        }
    }
}

/// Of another tenant's sandbox the facade says what it says of none.
#[tokio::test]
async fn a_sandbox_of_another_tenant_is_not_found_on_every_call() {
    let cell = cell().await;
    let boot = json!({"source": {"kind": "boot", "template": "base"}});
    let theirs = cell
        .call(Method::POST, "/v1/sandboxes", Some(OTHER_TOKEN), Some(boot))
        .await;
    assert_eq!(theirs.status, StatusCode::CREATED, "{}", theirs.body);
    let id: SandboxId = theirs.body["sandbox_id"].as_str().unwrap().parse().unwrap();
    for (method, path, body) in [
        (Method::GET, "", None),
        (Method::DELETE, "", None),
        (Method::POST, "/pause", None),
        (Method::POST, "/connect", Some(json!({"timeout": 60}))),
        (Method::POST, "/timeout", Some(json!({"timeout": 60}))),
        (Method::GET, "/metrics", None),
    ] {
        let reply = e2b(&cell, method, &format!("/sandboxes/{id}{path}"), body).await;
        assert_eq!(
            reply.status,
            StatusCode::NOT_FOUND,
            "{path}: {}",
            reply.body
        );
        assert_eq!(reply.body["error_code"], "not_found", "{path}");
    }
    assert!(holder(&cell, &id).runs(&id));
}

/// A key says nothing any more once its tenant is revoked: nobody is asked.
#[tokio::test]
async fn a_key_of_a_revoked_tenant_is_refused_before_anything_is_read() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let revoked = config_text(cell.dir.path(), "").replacen(
        "auth_epoch = 1",
        "auth_epoch = 2\nrevoked = true",
        1,
    );
    let revoked = agentrun_cp_api::config::ServerConfig::parse(&revoked).unwrap();
    cell.server.reload(revoked).await.unwrap();
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    for path in [format!("/sandboxes/{id}"), "/v2/sandboxes".to_owned()] {
        let reply = e2b(&cell, Method::GET, &path, None).await;
        assert_eq!(
            reply.status,
            StatusCode::FORBIDDEN,
            "{path}: {}",
            reply.body
        );
        assert_eq!(reply.body["error_code"], "forbidden", "{path}");
    }
    assert_eq!(calls.take(), [""; 0]);
}

/// Who ends what a list does not name must never be told a part of it.
#[tokio::test]
async fn a_list_is_whole_or_refused_and_waits_for_no_lost_node() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let there = holder(&cell, &id).key();
    let away = cell.nodes.iter().find(|node| node.key() != there).unwrap();
    let calls = Calls::default();
    calls.watch(&cell, &away.origin, away.router(), |call| {
        (call.ends_with("query"))
            .then(|| support::life::refusing(StatusCode::SERVICE_UNAVAILABLE, "restoring", true))
    });
    let list = async || e2b(&cell, Method::GET, "/v2/sandboxes", None).await;
    let refused = list().await;
    assert_eq!(
        refused.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        refused.body
    );
    // The cell's own list names the gap and answers the rest.
    let native = cell
        .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(native.status, StatusCode::OK, "{}", native.body);
    assert_eq!(native.body["unreached_nodes"], 1, "{}", native.body);

    // Its sandboxes read as lost: it is not asked, and the rest is what there is.
    let silent = std::time::Duration::from_secs(601);
    cell.placer.silent.lock().insert(away.key(), silent);
    calls.take();
    let whole = list().await;
    assert_eq!(whole.status, StatusCode::OK, "{}", whole.body);
    assert_eq!(whole.body[0]["sandboxID"], id.to_string());
    assert_eq!(calls.take(), [""; 0]);
}

/// A create that names itself is made once, however often it is sent.
#[tokio::test]
async fn a_create_sent_again_under_its_key_makes_one_sandbox() {
    let cell = cell().await;
    let send = async |timeout: u32| {
        let headers = [("x-api-key", E2B_KEY), ("idempotency-key", "create-1")];
        let body =
            json!({"templateID": "python", "timeout": timeout, "cpuCount": 1, "memoryMB": 512});
        cell.call_with(
            Method::POST,
            "/e2b/v2/sandboxes",
            None,
            Some(body),
            &headers,
        )
        .await
    };
    let (first, again) = tokio::join!(send(300), send(300));
    for made in [&first, &again] {
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }
    assert_eq!(first.body["sandboxID"], again.body["sandboxID"]);
    assert_eq!(cell.placer.requests.lock().len(), 1);
    let other = send(301).await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{}", other.body);
    assert_eq!(other.body["error_code"], "idempotency_request_mismatch");
    assert_eq!(cell.placer.requests.lock().len(), 1);
}

/// A connect draws on the tenant's budget of tickets, and one above it is told when to come back.
#[tokio::test]
async fn the_facade_s_calls_draw_on_the_tenant_s_budgets() {
    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let path = format!("/sandboxes/{id}/connect");
    let mut replies = Vec::new();
    for _ in 0..3 {
        replies.push(e2b(&cell, Method::POST, &path, Some(json!({"timeout": 60}))).await);
    }
    for (reply, left) in replies[..2].iter().zip(["1", "0"]) {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        assert_eq!(reply.header("ratelimit-remaining"), Some(left));
    }
    let refused = &replies[2];
    assert_eq!(
        refused.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        refused.body
    );
    assert_eq!(refused.body["error_code"], "rate_limited");
    assert!(refused.header("retry-after").is_some());
}

/// A connect waits for a pause under way, and is counted once for it.
#[tokio::test]
async fn a_connect_counts_the_transition_that_it_waits_for() {
    use agentrun_cp_api::metrics::ConnectWait;
    use agentrun_internal_api::models::NodeSandboxLifecycle::{Pausing, Running};

    let cell = cell().await;
    let id = create(&cell, json!({})).await;
    let node = holder(&cell, &id);
    let state = |state| {
        let mut records = node.records.lock();
        records.get_mut(&id.to_string()).unwrap().state = state;
    };
    state(Pausing);
    let waits = || (REPLICA_METRICS.e2b_connect_waits_total).get(ConnectWait::Pausing);
    let before = waits();
    let goes_on = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        state(Running);
    };
    let path = format!("/sandboxes/{id}/connect");
    let connect = e2b(&cell, Method::POST, &path, Some(json!({"timeout": 60})));
    let (connected, ()) = tokio::join!(connect, goes_on);
    assert_eq!(connected.status, StatusCode::OK, "{}", connected.body);
    assert_eq!(waits(), before + 1);
}
