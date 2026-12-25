//! A managed control process on the simulated backend joins its cell: a fake cell (an HTTP
//! server in the test) answers the node's registrations. The node registers with its addresses
//! and catalog; a node ID bound to another tag fences admissions until a later registration is
//! accepted; a tag bound to another node is drawn again and sent at once; an accepted answer
//! accepts the tag, clears the fence and adopts the condemnations it carries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_daemon::control::ControlProcess;
use agentrun_daemon::systemd::Manager;
use agentrun_identity::{CopyId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::FenceReason;
use agentrun_node_config::NodeConfiguration;
use agentrun_vmm_simulated::SimBackend;
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use parking_lot::Mutex;

const NODE_TOKEN: &str = "node-identity-token";

/// The registrations the fake cell saw, with the bearer each carried.
type Seen = Arc<Mutex<Vec<(String, serde_json::Value)>>>;

fn refusal(code: internal::InternalErrorCode) -> Response {
    (
        StatusCode::CONFLICT,
        Json(internal::InternalError {
            code,
            message: "refused".into(),
            public_detail: None,
            retryable: false,
            request_id: Uuid::now_v7(),
        }),
    )
        .into_response()
}

fn condemnation() -> internal::Condemnation {
    internal::Condemnation {
        origin_id: "origin-a".into(),
        condemnation_id: 7,
        fence: 1,
        holder: "collector-1".into(),
        mode: internal::CondemnationMode::Enforce,
        state: internal::CondemnationState::Decided,
        listed_at: 1,
        deleted_before: 1,
        candidates: ["blobs/aa", "blobs/bb"]
            .map(|key| {
                internal::CondemnedObject::new(key.into(), vec![CopyId::new_v7().to_string()])
            })
            .to_vec(),
        candidate_count: 2,
        doomed_count: 1,
        doomed: vec!["blobs/bb".into()],
        acknowledged: Vec::new(),
        artifacts: Vec::new(),
        deleted: false,
        created_at: 1,
        decided_at: Some(2),
        purged_at: None,
    }
}

/// A cell that answers its first registration `node_tag_conflict`, its second
/// `node_tag_taken`, and every later one accepted with one decided condemnation.
async fn fake_cell(seen: Seen) -> SocketAddr {
    let router = axum::Router::new().route(
        "/internal/v1/nodes/register",
        post(
            move |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| {
                let seen = Arc::clone(&seen);
                async move {
                    let bearer = headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default()
                        .to_owned();
                    let count = {
                        let mut seen = seen.lock();
                        seen.push((bearer, body));
                        seen.len()
                    };
                    match count {
                        1 => refusal(internal::InternalErrorCode::NodeTagConflict),
                        2 => refusal(internal::InternalErrorCode::NodeTagTaken),
                        _ => Json(internal::NodeRegistrationAccepted {
                            view_epoch: 3,
                            condemnations: vec![condemnation()],
                        })
                        .into_response(),
                    }
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}

/// A managed node over `root` whose cell is at `cell`.
fn configuration(root: &Path, cell: SocketAddr) -> NodeConfiguration {
    let token = root.join("node.token");
    std::fs::write(&token, NODE_TOKEN).unwrap();
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o600)).unwrap();
    let text = format!(
        r#"
[node]
managed = true
node_id = "node-a"
system_dir = "{root}/system"
run_dir = "{root}/run"
stop_drain_secs = 1
heartbeat_interval_secs = 1
control_plane_url = "http://{cell}"
node_token_file = "{root}/node.token"
fact_listen = "127.0.0.1:0"
fact_transport = "loopback-cleartext"

# The default requests leave a host of 4 CPUs or fewer none to sell.
[capacity.components]
control = {{ memory_mib = 256, cpu_millicores = 0 }}
remote = {{ memory_mib = 4096, cpu_millicores = 0 }}
network = {{ memory_mib = 256, cpu_millicores = 0 }}

[api]
listen = "127.0.0.1:0"

[vmm]
backend = "simulated"

[auth]
ticket_keys = [{{ kid = "k1", public_key_file = "{root}/ticket-k1.pub" }}]

[network.ingress]
listen = "127.0.0.1:0"
forwarded_metadata_key_file = "{root}/forwarding.key"

[artifact_storage.origin]
kind = "filesystem"
id = "origin-a"
root = "{root}/origin"
"#,
        root = root.display()
    );
    let configuration = NodeConfiguration::parse(&text).unwrap();
    configuration.validate().unwrap();
    configuration
}

async fn until(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(Instant::now() < deadline, "{what} within 20 s");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[test]
fn a_managed_node_registers_through_a_tag_conflict_and_a_taken_tag_and_adopts_the_answer() {
    // A short root: the per-VM socket paths under it fit `sun_path`.
    let dir = tempfile::Builder::new()
        .prefix("ac")
        .tempdir_in("/tmp")
        .unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let interfaces = runtime.block_on(async {
        let seen: Seen = Arc::default();
        let cell = fake_cell(Arc::clone(&seen)).await;
        let configuration = configuration(dir.path(), cell);
        let process = ControlProcess::<SimBackend>::start(configuration, Arc::new(Manager::none()))
            .await
            .unwrap();
        let engine = process.engine().clone();
        until("the conflict fences admissions", || {
            engine.fence().has(FenceReason::TagConflict)
        })
        .await;
        until("three registrations", || seen.lock().len() >= 3).await;
        // The last step of the adoption.
        until("an accepted registration clears the conflict", || {
            !engine.fence().has(FenceReason::TagConflict)
        })
        .await;
        assert!(engine.identity().tag_accepted());
        let seen = seen.lock().clone();
        assert_eq!(seen.len(), 3, "a registered node registers no more");
        assert!(
            seen.iter()
                .all(|(bearer, _)| *bearer == format!("Bearer {NODE_TOKEN}"))
        );
        let tag = |at: usize| seen[at].1["node_tag"].as_str().unwrap().to_owned();
        assert_eq!(tag(0), tag(1), "a conflict keeps the tag");
        assert_ne!(tag(1), tag(2), "a taken tag is drawn again");
        assert_eq!(engine.identity().node_tag().to_string(), tag(2));
        let body = &seen[2].1;
        assert_eq!(body["instance"]["node_id"], "node-a");
        assert_eq!(
            body["control_address"],
            format!("http://{}", process.control_addr())
        );
        assert_eq!(
            body["fact_address"],
            process.fact_addr().unwrap().to_string()
        );
        assert_eq!(body["beat_interval_secs"], 1);
        // The configured realizations, served first; the inventory withdraws served while the
        // remote process is down.
        assert_eq!(body["rootfs"], serde_json::json!(["served", "assembled"]));
        assert!(body["restore_format"]["family"].as_str().is_some());
        assert!(
            body["capabilities"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("backend.simulated"))
        );
        let guests: Vec<&str> = (body["capabilities"].as_array().unwrap().iter())
            .filter_map(|name| name.as_str()?.strip_prefix("guest."))
            .collect();
        let architecture = std::env::consts::ARCH;
        assert_eq!(guests, ["linux", &format!("linux.{architecture}")]);
        assert!(
            !body["catalog"]["descriptors"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let request: internal::NodeRegistrationRequest =
            serde_json::from_value(body.clone()).unwrap();
        assert!(!request.cpu.current_template.is_empty());
        let condemnations = engine.condemnations().unwrap();
        assert_eq!(condemnations.len(), 1, "the decided condemnation is held");
        assert_eq!(condemnations[0].origin, "origin-a");
        assert_eq!(condemnations[0].id, 7);
        assert_eq!(
            condemnations[0].candidates, 1,
            "held by the copies it dooms"
        );
        let interfaces = process.api().downgrade();
        process.stop().await;
        interfaces
    });
    // The engine holds the node's archive calls, and they hold the interfaces only weakly: once
    // the process and its runtime are gone, nothing keeps the interfaces, nor the engine and the
    // store they hold.
    drop(runtime);
    let deadline = Instant::now() + Duration::from_secs(10);
    while interfaces.upgrade().is_some() {
        assert!(
            Instant::now() < deadline,
            "a stopped node's interfaces are freed within 10 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
