//! The audit file: a line for each change with who asked for it, and none with a secret.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::server::ApiServer;
use agentrun_telemetry::REQUEST_ID_HEADER;
use agentrun_tls::HopPeer;
use axum::http::{Method, StatusCode};
use axum::{Extension, Router};
use serde_json::{Value, json};
use support::contract::{filled, operations, sample_body};
use support::*;

const CLIENT: &str = "203.0.113.9";
/// What no line may hold.
const MARKER: &str = "marker-0123456789abcdef";

/// A replica of `cell` that audits, and its router as a client behind the cell's proxy reaches it.
struct Audited {
    server: Arc<ApiServer>,
    router: Router,
    file: PathBuf,
}

impl Audited {
    async fn new(cell: &Cell) -> Self {
        let file = cell.dir.path().join("audit.log");
        let config = ServerConfig::parse(&Self::config(cell, "")).unwrap();
        let server = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
            .await
            .unwrap();
        let proxy = HopPeer::cleartext("10.0.0.1:4000".parse().unwrap());
        Audited {
            router: server.router().layer(Extension(proxy)),
            server,
            file,
        }
    }

    fn config(cell: &Cell, extra_tenant: &str) -> String {
        let audit = format!(
            "[audit]\nfile = {:?}\ntrusted_proxies = [\"10.0.0.0/8\"]\n\n[data_plane]",
            cell.dir.path().join("audit.log")
        );
        config_text(cell.dir.path(), extra_tenant)
            .replacen("[data_plane]", &audit, 1)
            .replacen("rate = 1, burst = 2", "rate = 9, burst = 9", 1)
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        let headers = [("idempotency-key", "k-1"), ("x-forwarded-for", CLIENT)];
        call_at(&self.router, method, path, token, body, &headers).await
    }

    /// The lines of the file, which takes no more afterwards.
    fn lines(&self) -> Vec<Value> {
        self.server.close_audit();
        let text = std::fs::read_to_string(&self.file).unwrap();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

#[tokio::test]
async fn each_change_of_a_tenant_leaves_one_line_and_a_read_none() {
    let cell = Cell::new().await;
    let audited = Audited::new(&cell).await;
    let tenant = cell.tenant().to_string();
    let mut asked = Vec::new();
    for operation in operations("public") {
        let path = filled(&operation, &tenant, None);
        let body = sample_body(&operation.id, &tenant);
        let method = operation.method.clone();
        let answer = audited
            .call(method.clone(), &path, Some(TENANT_TOKEN), body)
            .await;
        if method != Method::GET {
            asked.push((operation.id, answer));
        }
    }
    let lines = audited.lines();
    let actions: Vec<&str> = lines
        .iter()
        .map(|line| line["action"].as_str().unwrap())
        .collect();
    let expected: Vec<&str> = asked.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(actions, expected);
    for (line, (_, answer)) in lines.iter().zip(&asked) {
        assert_eq!(
            line["actor"],
            json!({"kind": "tenant", "id": tenant, "credential": 0})
        );
        assert_eq!(line["replica"], "api-0");
        assert_eq!(line["peer"], CLIENT);
        assert_eq!(line["status"], answer.status.as_u16(), "{line}");
        let outcome = match answer.status.is_success() {
            true => "ok",
            false => answer.body["code"].as_str().unwrap(),
        };
        assert_eq!(line["outcome"], outcome, "{line}");
        let id = answer.headers[REQUEST_ID_HEADER].to_str().unwrap();
        assert_eq!(line["request_id"], id, "{line}");
        assert!(line["at_ms"].as_u64().unwrap() > 0);
    }
}

#[tokio::test]
async fn a_kill_is_found_by_its_sandbox() {
    let cell = Cell::new().await;
    let audited = Audited::new(&cell).await;
    let create = json!({
        "source": {"kind": "boot", "template": "base"},
        "env": {"SECRET": MARKER}
    });
    let post = Method::POST;
    let made = audited
        .call(post, "/v1/sandboxes", Some(TENANT_TOKEN), Some(create))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.body["sandbox_id"].as_str().unwrap();
    let path = format!("/v1/sandboxes/{id}");
    let read = audited
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(read.status, StatusCode::OK);
    // The facade's callers are the same tenants.
    let headers = [("x-api-key", E2B_KEY), ("x-forwarded-for", CLIENT)];
    let facade = format!("/e2b/sandboxes/{id}");
    let killed = call_at(
        &audited.router,
        Method::DELETE,
        &facade,
        None,
        None,
        &headers,
    )
    .await;
    let lines = audited.lines();
    let of_it: Vec<&Value> = lines
        .iter()
        .filter(|line| line.to_string().contains(id))
        .collect();
    let [created, kill] = of_it[..] else {
        panic!("{lines:?}")
    };
    assert_eq!(created["action"], "createSandbox");
    assert_eq!(created["made"], path);
    let ticket = json!([{
        "sandbox": id, "profile": "connect", "expires_at_ms": made.body["ticket_expires_at"]
    }]);
    assert_eq!(created["tickets"], ticket, "{created}");
    assert_eq!(kill["action"], "e2b_killSandbox");
    assert_eq!(kill["object"], json!({"kind": "sandboxes", "id": id}));
    assert_eq!(kill["status"], killed.status.as_u16());
    assert_eq!(kill["actor"]["id"], cell.tenant().to_string());
    let text = std::fs::read_to_string(&audited.file).unwrap();
    for secret in [MARKER, TENANT_TOKEN, E2B_KEY] {
        assert!(!text.contains(secret), "{text}");
    }
}

#[tokio::test]
async fn a_ticket_is_told_of_by_what_it_opens_and_never_shown() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let audited = Audited::new(&cell).await;
    let asked = [
        ("connect", None, json!({})),
        ("ingress", Some(8080), json!({"port": 8080, "ttl_secs": 60})),
        ("ports/3389/ticket", Some(3389), json!({})),
        // One that is refused opens nothing.
        ("ports/49983/ticket", None, json!({})),
    ];
    let mut issued = Vec::new();
    for (route, port, body) in asked {
        let path = format!("/v1/sandboxes/{id}/{route}");
        let body = (route != "connect").then_some(body);
        let answer = audited
            .call(Method::POST, &path, Some(TENANT_TOKEN), body)
            .await;
        issued.push((port, answer));
    }
    let lines = audited.lines();
    assert_eq!(lines.len(), issued.len(), "{lines:?}");
    let profiles = ["connect", "ingress", "port"];
    for ((line, (port, answer)), profile) in lines.iter().zip(&issued).zip(profiles) {
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        let expires = &answer.body["expires_at_ms"];
        let mut ticket =
            json!({"sandbox": id.to_string(), "profile": profile, "expires_at_ms": expires});
        if let Some(port) = port {
            ticket["port"] = json!(port);
        }
        assert_eq!(line["tickets"], json!([ticket]), "{line}");
        let token = answer.body["ticket"].as_str().unwrap();
        assert!(!line.to_string().contains(token), "{line}");
    }
    assert_eq!(lines[3]["outcome"], "invalid_request", "{}", lines[3]);
    assert_eq!(lines[3]["tickets"], Value::Null);
}

/// While a tenant changes its key both open the facade, and the lines tell which one is still used.
#[tokio::test]
async fn a_line_names_the_place_of_the_key_that_asked() {
    let cell = Cell::new().await;
    let probe = json!({"kind": "exec", "argv": ["true"]});
    let envd = json!({"start": {
        "argv": ["/bin/serve"], "env": {}, "envd": true,
        "readiness": {"probe": probe, "period_ms": 100, "timeout_secs": 30}
    }});
    register_template_of(&cell.store, cell.tenant(), "python", 1, envd).await;
    let next = format!("e2b_{}", "7".repeat(64));
    let keys = [E2B_KEY, &next];
    cell.secrets.put("/s/acme-e2b", keys.join("\n"));
    let audited = Audited::new(&cell).await;
    let mut made = Vec::new();
    for key in keys {
        let body = Some(json!({"templateID": "python", "timeout": 300}));
        let headers = [("x-api-key", key)];
        let path = "/e2b/sandboxes";
        let answer = call_at(&audited.router, Method::POST, path, None, body, &headers).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        made.push(answer.body["sandboxID"].clone());
    }
    let lines = audited.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    for (place, (line, sandbox)) in lines.iter().zip(&made).enumerate() {
        assert_eq!(line["action"], "e2b_createSandbox");
        assert_eq!(line["actor"]["credential"], place, "{line}");
        // The one it answers opens the daemon's port.
        let tickets = line["tickets"].as_array().unwrap();
        let last = tickets.last().unwrap();
        assert_eq!(
            (&last["sandbox"], &last["profile"]),
            (sandbox, &json!("ingress"))
        );
        assert_eq!(last["port"], 49_983);
    }
}

#[tokio::test]
async fn a_scan_of_tokens_is_sampled() {
    let cell = Cell::new().await;
    let audited = Audited::new(&cell).await;
    for n in 0..100 {
        let token = format!("{MARKER}-{n}");
        let paths = ["/v1/sandboxes", "/internal/v1/metrics"];
        let answer = audited
            .call(Method::GET, paths[n % 2], Some(&token), None)
            .await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    }
    let lines = audited.lines();
    // The minute may turn once meanwhile.
    assert!(matches!(lines.len(), 10 | 20), "{}", lines.len());
    for line in &lines {
        assert_eq!(line["actor"], json!({"kind": "unknown"}));
        assert_eq!(line["outcome"], "unauthenticated");
        assert_eq!(line["peer"], CLIENT);
        assert!(!line.to_string().contains(MARKER), "{line}");
    }
}

#[tokio::test]
async fn the_platform_s_callers_and_reloads_leave_lines() {
    let cell = Cell::new().await;
    let audited = Audited::new(&cell).await;
    let node = &cell.nodes[0];
    let register = "/internal/v1/nodes/register";
    let body = Some(node.registration());
    let answer = audited
        .call(Method::POST, register, Some(&node.identity_token), body)
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let evacuations = "/internal/v1/evacuations";
    for token in [OPERATOR_TOKEN, TENANT_TOKEN] {
        audited
            .call(Method::POST, evacuations, Some(token), Some(json!({})))
            .await;
    }
    audited
        .call(
            Method::POST,
            "/internal/v1/evacuations/nodea:cancel",
            Some(OPERATOR_TOKEN),
            None,
        )
        .await;
    // Reads leave none.
    let metrics = "/internal/v1/metrics";
    audited
        .call(Method::GET, metrics, Some(SCRAPER_TOKEN), None)
        .await;

    let revoked = Audited::config(&cell, "revoked = true");
    let revoked = revoked.replace("auth_epoch = 1", "auth_epoch = 2");
    let revoked = ServerConfig::parse(&revoked).unwrap();
    audited.server.reload(revoked).await.unwrap();
    let moved = Audited::config(&cell, "").replace("api-0", "api-1");
    let moved = ServerConfig::parse(&moved).unwrap();
    audited.server.reload(moved).await.unwrap_err();

    let lines = audited.lines();
    let told: Vec<Value> = lines
        .iter()
        .map(|line| json!([line["actor"]["kind"], line["action"], line["object"]["id"]]))
        .collect();
    let cancel = "POST /internal/v1/evacuations/{segment}:cancel";
    assert_eq!(
        told,
        [
            json!(["node", format!("POST {register}"), null]),
            json!(["operator", format!("POST {evacuations}"), null]),
            json!(["tenant", format!("POST {evacuations}"), null]),
            json!(["operator", cancel, "nodea"]),
            json!(["replica", "reload", "tenants"]),
            json!(["replica", "reload", "api_server,tenants"]),
        ]
    );
    assert_eq!(lines[0]["actor"]["id"], "nodea");
    assert_eq!(lines[2]["outcome"], "forbidden");
    assert_eq!(lines[4]["outcome"], "ok");
    assert_ne!(lines[5]["outcome"], "ok");
}

/// Two signals during a reload ask for one more, of the file as it is then: what stood in it
/// between the two was never installed.
#[tokio::test]
async fn signals_during_a_reload_are_one_more_with_the_last_file() {
    let cell = Cell::new().await;
    let audited = Audited::new(&cell).await;
    // The store answers a registration once it is let.
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let hold = {
        let (gate, asked) = (Arc::clone(&gate), Arc::clone(&asked));
        axum::middleware::map_request(move |request: axum::extract::Request| {
            let (gate, asked) = (Arc::clone(&gate), Arc::clone(&asked));
            async move {
                if request.uri().path() == "/internal/v1/tenants" {
                    asked.lock().push(());
                    gate.acquire().await.unwrap().forget();
                }
                request
            }
        })
    };
    cell.transport.serve(STORE, cell.store.clone().layer(hold));
    let tenant = |name: &str| {
        cell.secrets
            .put(format!("/s/{name}"), format!("{name}-token-0123456789"));
        format!("[[tenants]]\nname = \"{name}\"\ntoken_file = \"/s/{name}\"\nauth_epoch = 1\n")
    };
    let path = cell.dir.path().join("api-server.toml");
    let write = |more: &str| std::fs::write(&path, Audited::config(&cell, more)).unwrap();
    let hangup = tokio::signal::unix::SignalKind::hangup();
    let hangup = tokio::signal::unix::signal(hangup).unwrap();
    let signal = || {
        rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::HUP)
            .unwrap();
    };
    let reloader = tokio::spawn(Arc::clone(&audited.server).reload_at(hangup, path.clone()));
    let until = async |done: &dyn Fn() -> bool| {
        for _ in 0..1_000 {
            if done() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("it did not come");
    };

    let (first, between, last) = (tenant("first"), tenant("between"), tenant("last"));
    write(&first);
    signal();
    until(&|| asked.lock().len() == 1).await;
    write(&format!("{first}{between}"));
    signal();
    write(&format!("{first}{last}"));
    signal();
    gate.add_permits(9);
    until(&|| audited.server.tenants().contains_key("last")).await;
    // Another one, were there one, would have begun by now.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    reloader.abort();
    let tenants: Vec<String> = audited.server.tenants().into_keys().collect();
    assert_eq!(tenants, ["acme", "first", "globex", "last"]);
    assert_eq!(asked.lock().len(), 2);
    let reloads = audited.lines();
    assert_eq!(reloads.len(), 2, "{reloads:?}");
    assert!(reloads.iter().all(|line| line["outcome"] == "ok"));
}

#[tokio::test]
async fn a_file_that_cannot_be_opened_refuses_the_start() {
    let cell = Cell::new().await;
    let text = Audited::config(&cell, "").replace("audit.log", "none/audit.log");
    let config = ServerConfig::parse(&text).unwrap();
    let refused = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("none/audit.log"), "{refused}");
}
