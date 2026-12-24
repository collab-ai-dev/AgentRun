//! The operator's process between a Kubernetes API and a public API, both small and on loopback:
//! a resource becomes one sandbox, the process says that it works, and a deletion ends the sandbox
//! before the resource goes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{Sandbox, SandboxList, SandboxState};
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

const RESOURCE: &str = "/apis/agentrun.io/v1alpha1/namespaces/ns/sandboxes";

/// A Kubernetes API with the resources of one kind, of which one is there.
struct Kube {
    resource: Mutex<Option<Value>>,
    version: Mutex<u64>,
    changes: broadcast::Sender<String>,
}

fn merge(target: &mut Value, patch: &Value) {
    let Some(members) = patch.as_object() else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = json!({});
    }
    for (name, member) in members {
        if member.is_null() {
            target.as_object_mut().unwrap().remove(name);
        } else {
            merge(&mut target[name.as_str()], member);
        }
    }
}

impl Kube {
    /// Applies `patch`, tells the watchers, and answers the resource.
    fn patch(&self, patch: &Value) -> Value {
        let mut held = self.resource.lock();
        let resource = held.as_mut().unwrap();
        merge(resource, patch);
        *self.version.lock() += 1;
        resource["metadata"]["resourceVersion"] = json!(self.version.lock().to_string());
        let resource = resource.clone();
        let finalizers = resource["metadata"]["finalizers"].as_array();
        let is_gone = !resource["metadata"]["deletionTimestamp"].is_null()
            && finalizers.is_none_or(Vec::is_empty);
        let kind = if is_gone { "DELETED" } else { "MODIFIED" };
        if is_gone {
            *held = None;
        }
        let event = json!({ "type": kind, "object": resource });
        let _ = self.changes.send(format!("{event}\n"));
        resource
    }

    fn status(&self) -> Value {
        let resource = self.resource.lock();
        resource
            .as_ref()
            .map_or(Value::Null, |r| r["status"].clone())
    }
}

async fn body_of(request: Request) -> Bytes {
    axum::body::to_bytes(request.into_body(), 1 << 20)
        .await
        .unwrap()
}

async fn kube_api(State(kube): State<Arc<Kube>>, request: Request) -> Response {
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let query = request.uri().query().unwrap_or_default().to_owned();
    if method == Method::PATCH && path.starts_with(RESOURCE) {
        let patch: Value = serde_json::from_slice(&body_of(request).await).unwrap();
        let version = &patch["metadata"]["resourceVersion"];
        let is_old =
            kube.resource.lock().as_ref().is_some_and(|r| {
                !version.is_null() && *version != r["metadata"]["resourceVersion"]
            });
        if is_old {
            let status = json!({"kind": "Status", "apiVersion": "v1", "status": "Failure",
                "reason": "Conflict", "message": "old", "code": 409});
            return (StatusCode::CONFLICT, Json(status)).into_response();
        }
        return Json(kube.patch(&patch)).into_response();
    }
    if method != Method::GET || !path.starts_with("/apis/agentrun.io/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let is_ours = path == RESOURCE;
    if query.contains("watch=true") {
        let changes = BroadcastStream::new(kube.changes.subscribe());
        let changes = changes.filter(move |_| is_ours).filter_map(Result::ok);
        let changes = changes.map(Ok::<_, std::convert::Infallible>);
        return Body::from_stream(changes).into_response();
    }
    let items: Vec<Value> = match is_ours {
        true => kube.resource.lock().iter().cloned().collect(),
        false => Vec::new(),
    };
    let kind = if is_ours {
        "SandboxList"
    } else {
        "SandboxBatchList"
    };
    let version = kube.version.lock().to_string();
    Json(json!({
        "apiVersion": "agentrun.io/v1alpha1",
        "kind": kind,
        "metadata": { "resourceVersion": version },
        "items": items,
    }))
    .into_response()
}

/// The sandboxes of the public API, and what it was asked.
#[derive(Default)]
struct Cell {
    sandboxes: Mutex<Vec<Sandbox>>,
    asked: Mutex<Vec<String>>,
}

async fn public_api(State(cell): State<Arc<Cell>>, request: Request) -> Response {
    let token = request.headers()["authorization"]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(token, "Bearer tenant-token-0123456789");
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    cell.asked.lock().push(format!("{method} {path}"));
    let id = path
        .trim_start_matches("/v1/sandboxes")
        .trim_start_matches('/')
        .to_owned();
    if method == Method::POST {
        let asked: Value = serde_json::from_slice(&body_of(request).await).unwrap();
        let made = Sandbox {
            sandbox_id: "sbx-1".to_owned(),
            template: "owner/tpl@1".to_owned(),
            state: SandboxState::Running,
            labels: serde_json::from_value(asked["labels"].clone()).unwrap(),
            ..Sandbox::default()
        };
        cell.sandboxes.lock().push(made.clone());
        return (StatusCode::CREATED, Json(made)).into_response();
    }
    let mut sandboxes = cell.sandboxes.lock();
    if id.is_empty() {
        let list = SandboxList {
            sandboxes: sandboxes.clone(),
            ..SandboxList::default()
        };
        return Json(list).into_response();
    }
    match sandboxes.iter().position(|s| s.sandbox_id == id) {
        Some(at) if method == Method::DELETE => Json(sandboxes.remove(at)).into_response(),
        Some(at) => Json(&sandboxes[at]).into_response(),
        None => {
            let body = json!({"code": "not_found", "message": "no", "retryable": false,
                "request_id": "0190e1f0-0000-7000-8000-000000000000"});
            (StatusCode::NOT_FOUND, Json(body)).into_response()
        }
    }
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

/// What the operator's own listener answers to a `GET`: the status line, and the rest.
async fn read(port: u16, path: &str) -> Option<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .ok()?;
    let ask = format!("GET {path} HTTP/1.1\r\nhost: o\r\nconnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).await.ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.ok()?;
    Some(answer)
}

async fn until(what: &str, mut is_so: impl AsyncFnMut() -> bool) {
    for _ in 0..400 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not within 20 s: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resource_becomes_a_sandbox_and_goes_after_it() {
    let kube = Arc::new(Kube {
        resource: Mutex::new(Some(json!({
            "apiVersion": "agentrun.io/v1alpha1",
            "kind": "Sandbox",
            "metadata": {"name": "s1", "namespace": "ns", "uid": "u1", "generation": 1,
                "resourceVersion": "1"},
            "spec": {"template": "owner/tpl"},
        }))),
        version: Mutex::new(1),
        changes: broadcast::channel(64).0,
    });
    let cell = Arc::new(Cell::default());
    let kube_url = serve(
        Router::new()
            .fallback(kube_api)
            .with_state(Arc::clone(&kube)),
    )
    .await;
    let api_url = serve(
        Router::new()
            .fallback(public_api)
            .with_state(Arc::clone(&cell)),
    )
    .await;

    let dir = tempfile::tempdir().unwrap();
    let token = dir.path().join("token");
    std::fs::write(&token, "tenant-token-0123456789\n").unwrap();
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o400)).unwrap();
    // The process is told of this cluster alone, whatever others the host knows.
    let config = dir.path().join("kubeconfig");
    let cluster = json!({
        "apiVersion": "v1", "kind": "Config", "current-context": "c",
        "clusters": [{"name": "c", "cluster": {"server": kube_url}}],
        "contexts": [{"name": "c", "context": {"cluster": "c", "user": "u"}}],
        "users": [{"name": "u", "user": {}}],
    });
    std::fs::write(&config, cluster.to_string()).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut process = tokio::process::Command::new(env!("CARGO_BIN_EXE_agentrun-operator"))
        .arg(format!("--api-url={api_url}"))
        .arg(format!("--token-file={}", token.display()))
        .arg("--namespace=ns")
        .arg(format!("--metrics-listen=127.0.0.1:{port}"))
        .env("KUBECONFIG", &config)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    let ready = |status: &Value| status["conditions"][0]["status"] == "True";
    until("the resource is ready", async || ready(&kube.status())).await;
    let status = kube.status();
    assert_eq!(status["sandboxId"], "sbx-1");
    assert_eq!(status.get("createStartedAt"), None, "{status}");
    let finalizers = kube.resource.lock().as_ref().unwrap()["metadata"]["finalizers"].clone();
    assert_eq!(finalizers, json!(["operator.agentrun.io/sandbox"]));
    let creates = |cell: &Cell| {
        let asked = cell.asked.lock();
        asked.iter().filter(|a| a.starts_with("POST")).count()
    };
    assert_eq!(creates(&cell), 1);

    until("the operator is ready", async || {
        read(port, "/readyz")
            .await
            .is_some_and(|a| a.starts_with("HTTP/1.1 200"))
    })
    .await;
    let sample = "agentrun_operator_resources{resource=\"sandbox\",ready=\"true\"} 1";
    until("the resource is counted", async || {
        read(port, "/metrics")
            .await
            .is_some_and(|a| a.contains(sample))
    })
    .await;
    let metrics = read(port, "/metrics").await.unwrap();
    for sample in [
        "agentrun_operator_api_calls_total{route=\"create\",code=\"ok\"} 1",
        "agentrun_operator_secrets_current 1",
        "agentrun_operator_reconciles_total{resource=\"sandbox\",result=\"settled\"}",
    ] {
        assert!(metrics.contains(sample), "{sample}");
    }

    kube.patch(&json!({"metadata": {"deletionTimestamp": "2026-12-01T00:00:00Z"}}));
    until("the resource is gone", async || {
        kube.resource.lock().is_none()
    })
    .await;
    assert!(cell.sandboxes.lock().is_empty());
    assert_eq!(creates(&cell), 1);

    // It ends by itself when it is told to, and not by the signal.
    let id = i32::try_from(process.id().unwrap()).unwrap();
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(id).unwrap(),
        rustix::process::Signal::TERM,
    )
    .unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(20), process.wait()).await;
    assert_eq!(ended.unwrap().unwrap().code(), Some(0));
}
