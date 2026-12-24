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
        config_text(cell.dir.path(), extra_tenant).replacen("[data_plane]", &audit, 1)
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

#[tokio::test]
async fn a_file_that_cannot_be_opened_refuses_the_start() {
    let cell = Cell::new().await;
    let text = Audited::config(&cell, "").replace("audit.log", "none/audit.log");
    let config = ServerConfig::parse(&text).unwrap();
    let refused = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer).await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.contains("none/audit.log"), "{refused}");
}
