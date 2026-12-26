use std::path::PathBuf;
use std::sync::Arc;

use agentrun_sdk::models::{Sandbox, SandboxState};
use clap::Parser;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors/network-policy")
}

#[test]
fn compile_answers_each_valid_vector_s_digest_and_size() {
    let text = std::fs::read_to_string(vectors().join("documents.valid.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let bytes = serde_json::to_vec(&case["document"]).unwrap();
        let Output::Compiled {
            digest,
            canonical_bytes,
            document,
        } = compile(&bytes).unwrap()
        else {
            panic!("a compilation");
        };
        assert_eq!(digest, case["digest"].as_str().unwrap());
        assert_eq!(
            canonical_bytes,
            case["canonical_hex"].as_str().unwrap().len() / 2
        );
        // The normalized document compiles to the same digest.
        let again = compile(&serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(matches!(again, Output::Compiled { digest: ref d, .. } if *d == digest));
    }
}

#[test]
fn compile_refuses_each_invalid_vector() {
    let text = std::fs::read_to_string(vectors().join("documents.invalid.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    for case in cases {
        let bytes = match &case["document"] {
            Value::String(raw) => raw.clone().into_bytes(),
            document => serde_json::to_vec(document).unwrap(),
        };
        let error = compile(&bytes).unwrap_err();
        assert!(matches!(error, CliError::Policy { .. }), "{case}");
        assert_eq!(crate::error::exit_status(&error), 2);
    }
}

#[test]
fn a_guest_exit_code_is_the_process_s_exit_status() {
    assert_eq!(exit_status(0), 0);
    assert_eq!(exit_status(3), 3);
    assert_eq!(exit_status(255), 255);
    assert_eq!(exit_status(-1), 255);
    assert_eq!(exit_status(4096), 255);
}

fn cli(args: &[&str]) -> Cli {
    let mut argv = vec!["agentrun"];
    argv.extend_from_slice(args);
    Cli::try_parse_from(argv).unwrap()
}

#[test]
fn a_client_needs_an_endpoint_and_a_readable_token() {
    let mut global = cli(&["sandbox", "get", SANDBOX]).global;
    global.endpoint = None;
    let error = client(&global).unwrap_err();
    assert!(report(&error).contains("no endpoint"), "{}", report(&error));
    global.endpoint = Some("http://127.0.0.1:1".to_string());
    global.token_file = Some(PathBuf::from("/nonexistent/agentrun/token"));
    let error = client(&global).unwrap_err();
    assert!(matches!(error, CliError::ReadFile { .. }));
    global.token_file = None;
    global.ca_file = Some(PathBuf::from("/nonexistent/agentrun/ca.pem"));
    assert!(matches!(
        client(&global).unwrap_err(),
        CliError::ReadFile { .. }
    ));
}

#[test]
fn a_json_file_that_is_not_its_model_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("request.json");
    std::fs::write(&path, b"{\"source\": 5}").unwrap();
    let error = read_json::<CreateSandboxRequest>(&path, "create request").unwrap_err();
    assert!(matches!(error, CliError::ParseFile { .. }));
    assert_eq!(crate::error::exit_status(&error), 2);
    let missing = read_json::<CreateSandboxRequest>(&dir.path().join("none"), "x").unwrap_err();
    assert!(matches!(missing, CliError::ReadFile { .. }));
}

fn report(error: &CliError) -> String {
    crate::error::report(error)
}

/// One request the test server received: its head and its body.
#[derive(Clone, Debug)]
struct Seen {
    head: String,
    body: Vec<u8>,
}

/// A server that answers each connection with the next of `answers` (status and JSON body).
async fn server(answers: Vec<(u16, Value)>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    tokio::spawn(async move {
        for (status, body) in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head, body_start) = loop {
                let read = stream.read(&mut chunk).await.unwrap();
                buffer.extend_from_slice(&chunk[..read]);
                if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    break (
                        String::from_utf8_lossy(&buffer[..end]).into_owned(),
                        end + 4,
                    );
                }
            };
            let length = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            while buffer.len() < body_start + length {
                let read = stream.read(&mut chunk).await.unwrap();
                buffer.extend_from_slice(&chunk[..read]);
            }
            record.lock().push(Seen {
                head,
                body: buffer[body_start..body_start + length].to_vec(),
            });
            let body = serde_json::to_vec(&body).unwrap();
            let answer = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
            stream.shutdown().await.unwrap();
        }
    });
    (format!("http://{address}"), seen)
}

fn record() -> Value {
    serde_json::to_value(Sandbox {
        sandbox_id: SANDBOX.to_string(),
        state: SandboxState::Running,
        ..Sandbox::default()
    })
    .unwrap()
}

#[tokio::test]
async fn sandbox_get_prints_the_record() {
    let (endpoint, seen) = server(vec![(200, record())]).await;
    let cli = cli(&[
        "--endpoint",
        &endpoint,
        "--token",
        "tenant-token",
        "sandbox",
        "get",
        SANDBOX,
    ]);
    let Outcome::Print(output) = run(&cli).await.unwrap() else {
        panic!("a result");
    };
    assert!(matches!(*output, Output::Sandbox(ref sandbox) if sandbox.sandbox_id == SANDBOX));
    let head = seen.lock()[0].head.clone();
    assert!(
        head.starts_with(&format!("GET /v1/sandboxes/{SANDBOX} HTTP/1.1")),
        "{head}"
    );
    assert!(
        head.contains("authorization: Bearer tenant-token"),
        "{head}"
    );
    assert!(head.contains("user-agent: agentrun-cli/"), "{head}");
}

#[tokio::test]
async fn sandbox_create_sends_the_options_request() {
    let (endpoint, seen) = server(vec![(201, record())]).await;
    let cli = cli(&[
        "--endpoint",
        &endpoint,
        "sandbox",
        "create",
        "--template",
        "t0a1b2c3/base",
        "--warm",
        "prefer",
    ]);
    run(&cli).await.unwrap();
    let seen = seen.lock()[0].clone();
    assert!(
        seen.head.starts_with("POST /v1/sandboxes HTTP/1.1"),
        "{}",
        seen.head
    );
    assert!(!seen.head.contains("idempotency-key"), "{}", seen.head);
    let body: Value = serde_json::from_slice(&seen.body).unwrap();
    assert_eq!(
        body,
        json!({"source": {"kind": "boot", "template": "t0a1b2c3/base"},
            "delivery": {"warm": "prefer"}})
    );
}

#[tokio::test]
async fn a_named_key_reaches_the_mutation() {
    let (endpoint, seen) = server(vec![(200, record())]).await;
    let cli = cli(&[
        "--endpoint",
        &endpoint,
        "--idempotency-key",
        "delete-once",
        "sandbox",
        "delete",
        SANDBOX,
    ]);
    run(&cli).await.unwrap();
    let head = seen.lock()[0].head.clone();
    assert!(head.starts_with("DELETE "), "{head}");
    assert!(head.contains("idempotency-key: delete-once"), "{head}");
}

#[tokio::test]
async fn a_refused_call_is_a_typed_error() {
    let (endpoint, _) = server(vec![(
        404,
        json!({"code": "not_found", "message": "no such sandbox", "retryable": false,
            "request_id": "r1"}),
    )])
    .await;
    let cli = cli(&["--endpoint", &endpoint, "sandbox", "get", SANDBOX]);
    let error = run(&cli).await.unwrap_err();
    assert_eq!(
        crate::error::report(&error),
        "error: 404 not_found: no such sandbox (request r1)"
    );
    assert_eq!(crate::error::exit_status(&error), 1);
}

#[tokio::test]
async fn policy_publish_is_refused_offline_before_any_call() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.json");
    std::fs::write(
        &path,
        br#"{"allow": {"mode": "rules", "rules": []}, "deny": []}"#,
    )
    .unwrap();
    let cli = cli(&[
        "--endpoint",
        "http://127.0.0.1:1",
        "policy",
        "publish",
        "egress",
        "v1",
        path.to_str().unwrap(),
    ]);
    let error = run(&cli).await.unwrap_err();
    assert!(matches!(error, CliError::Policy { .. }));
}

#[tokio::test]
async fn policy_compile_runs_offline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("policy.json");
    std::fs::write(&path, br#"{"allow": {"mode": "none"}, "deny": []}"#).unwrap();
    let cli = cli(&["policy", "compile", path.to_str().unwrap()]);
    let Outcome::Print(output) = run(&cli).await.unwrap() else {
        panic!("a result");
    };
    assert!(matches!(
        *output,
        Output::Compiled { ref digest, canonical_bytes: 31, .. }
            if digest == "sha256:3c83a7438b5149312640e4747548deb3c896899ebd5be4620fd1669e1e8301f9"
    ));
}

#[tokio::test]
async fn a_list_follows_every_page_with_all() {
    let page = |items: Vec<Value>, next: Option<&str>| {
        json!({"sandboxes": items, "next_cursor": next, "unreached_nodes": 0,
            "anchors_unread": false})
    };
    let (endpoint, seen) = server(vec![
        (200, page(vec![record()], Some("p2"))),
        (200, page(vec![record()], None)),
    ])
    .await;
    let cli = cli(&[
        "--endpoint",
        &endpoint,
        "sandbox",
        "list",
        "--all",
        "--limit",
        "1",
    ]);
    let Outcome::Print(output) = run(&cli).await.unwrap() else {
        panic!("a result");
    };
    let Output::Sandboxes {
        sandboxes,
        next_cursor,
        ..
    } = *output
    else {
        panic!("a list");
    };
    assert_eq!(sandboxes.len(), 2);
    assert_eq!(next_cursor, None);
    let heads: Vec<String> = seen.lock().iter().map(|seen| seen.head.clone()).collect();
    assert!(
        heads[0].starts_with("GET /v1/sandboxes?limit=1 "),
        "{heads:?}"
    );
    assert!(
        heads[1].starts_with("GET /v1/sandboxes?cursor=p2&limit=1 "),
        "{heads:?}"
    );
}

#[tokio::test]
async fn metrics_go_to_standard_output_or_to_a_new_file_of_its_owner() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("api.prom");
    let file = path.to_str().unwrap();
    // The server writes JSON: a body of any text serves.
    let served = json!("agentrun_events_total 3");
    let (endpoint, seen) = server(vec![
        (200, served.clone()),
        (200, served.clone()),
        (200, served),
    ])
    .await;
    let given = ["--endpoint", &endpoint, "--token", "scraper", "metrics"];
    let with = |more: &[&str]| cli(&[&given[..], more].concat());

    let Outcome::Print(output) = run(&with(&[])).await.unwrap() else {
        panic!("a result");
    };
    let text = "\"agentrun_events_total 3\"";
    assert_eq!(*output, Output::Metrics(text.to_string()));
    assert_eq!(output.render(crate::output::Format::Text), text);
    assert_eq!(output.json()["metrics"], text);

    let to_file = with(&["--path", "/metrics", "--file", file]);
    let Outcome::Print(output) = run(&to_file).await.unwrap() else {
        panic!("a result");
    };
    assert_eq!(output.json(), json!({"file": file, "bytes": text.len()}));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    // A file that is there stays as it is.
    let error = run(&to_file).await.unwrap_err();
    assert!(matches!(error, CliError::WriteFile { .. }), "{error:?}");

    let paths: Vec<String> = seen.lock().iter().map(|one| one.head.clone()).collect();
    assert!(
        paths[0].starts_with("GET /internal/v1/metrics "),
        "{paths:?}"
    );
    assert!(paths[1].starts_with("GET /metrics "), "{paths:?}");
}
