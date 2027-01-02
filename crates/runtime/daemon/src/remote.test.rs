#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use agentrun_node_config::{Choice, NodeConfiguration};
use agentrun_remote::service::Phase;
use tokio_util::sync::CancellationToken;

use super::{
    Progressing, REOPENING_STALL, SERVING_STALL, goes_without_devices, hydration_dirs, run,
    settings, sparse_cache_dir, start_time_of,
};
use crate::start::RunMode;
use crate::testkit::{node_file, notified, short_dir, wait_for};

fn configuration(root: &Path) -> NodeConfiguration {
    let text = node_file(root);
    let mut configuration = NodeConfiguration::parse(&text).unwrap();
    configuration.node.max_sandboxes = 4;
    configuration
}

#[test]
fn the_remote_process_reads_its_view_of_the_node_file() {
    let root = Path::new("/srv/n");
    let mut configuration = configuration(root);
    configuration.remote.device_ring_threads = 8;
    let settings = settings(&configuration);
    assert_eq!(settings.unit.socket(), root.join("run/remote.sock"));
    assert_eq!(settings.unit.lock_path(), root.join("run/remote.lock"));
    assert_eq!(settings.unit.system_dir, root.join("system"));
    assert_eq!(settings.bounds.device_ring_threads, 8);
    assert_eq!(
        hydration_dirs(&configuration, &settings),
        vec![root.join("system/hydrated")],
        "the data directory is the system directory by default"
    );
    configuration.hydration.dirs = vec!["/fast/hydrated".into()];
    let settings = super::settings(&configuration);
    assert_eq!(
        hydration_dirs(&configuration, &settings),
        vec![Path::new("/fast/hydrated").to_path_buf()]
    );
}

/// The sparse chunk cache is the block plane's directory, else the memory plane's, which shares
/// it, else the system directory's `sparse-chunks`.
#[test]
fn the_sparse_cache_directory_is_the_block_plane_s_then_the_memory_plane_s() {
    let root = Path::new("/srv/n");
    let mut configuration = configuration(root);
    assert_eq!(
        sparse_cache_dir(&configuration),
        root.join("system/sparse-chunks")
    );
    configuration.remote_memory.sparse_cache_dir = Some("/fast/memory-chunks".into());
    assert_eq!(
        sparse_cache_dir(&configuration),
        Path::new("/fast/memory-chunks")
    );
    configuration.remote_block.sparse_cache_dir = Some("/fast/chunks".into());
    assert_eq!(sparse_cache_dir(&configuration), Path::new("/fast/chunks"));
}

#[test]
fn the_start_time_is_field_22_of_the_stat_line() {
    let stat = "4242 (agentrund (remote)) S 1 4242 4242 0 -1 4194560 120 0 0 0 1 2 0 0 20 0 18 0 987654 123456 789";
    assert_eq!(start_time_of(stat), Some(987_654));
    assert_eq!(start_time_of("garbage"), None);
}

#[test]
fn the_remote_process_is_ready_once_its_socket_is_bound_and_stops_when_asked() {
    let dir = short_dir("rp");
    let (socket, manager) = notified(dir.path());
    let configuration = configuration(dir.path());
    let stop = CancellationToken::new();
    let running = std::thread::spawn({
        let stop = stop.clone();
        move || run(&configuration, manager, stop, RunMode::EMBEDDED)
    });
    let seen = wait_for(&socket, "READY=1");
    assert!(
        seen.iter()
            .any(|message| message == "FDSTORE=1\nFDNAME=remote"),
        "the channel socket is kept: {seen:?}"
    );
    let channel = dir.path().join("run/remote.sock");
    let mode = std::fs::metadata(&channel).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(std::os::unix::net::UnixStream::connect(&channel).is_ok());
    wait_for(&socket, "STATUS=serving");
    stop.cancel();
    wait_for(&socket, "STOPPING=1");
    running.join().unwrap().unwrap();
}

#[test]
fn a_standalone_node_s_remote_process_asks_no_cell() {
    let root = Path::new("/srv/n");
    let configuration = configuration(root);
    assert!(super::RemoteCell::of(&configuration).unwrap().is_none());
    let mut managed = configuration.clone();
    managed.node.managed = true;
    managed.node.control_plane_url = None;
    assert!(
        super::RemoteCell::of(&managed).is_err(),
        "a managed node names its cell"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_remote_process_asks_its_cell_with_the_node_token_and_reads_a_rotated_one() {
    use agentrun_remote::copies::{CellCalls, present_path};
    use axum::Json;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use parking_lot::Mutex;
    use std::sync::Arc;

    // A short root: the node file's socket paths must fit `sun_path`.
    let dir = short_dir("rc");
    let token_file = dir.path().join("node.token");
    let write_token = |token: &str| {
        std::fs::write(&token_file, token).unwrap();
        std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    };
    let seen: Arc<Mutex<Vec<(String, String, serde_json::Value)>>> = Arc::default();
    let router = axum::Router::new().route(
        "/internal/v1/origins/{origin}/copies:present",
        post({
            let seen = Arc::clone(&seen);
            move |axum::extract::Path(origin): axum::extract::Path<String>,
                  headers: HeaderMap,
                  Json(body): Json<serde_json::Value>| {
                let seen = Arc::clone(&seen);
                async move {
                    let token = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                        .to_owned();
                    seen.lock().push((origin, token.clone(), body));
                    if token == "Bearer new-node-token" {
                        (StatusCode::OK, Json(serde_json::json!({"copies": []})))
                    } else {
                        (StatusCode::UNAUTHORIZED, Json(serde_json::json!({})))
                    }
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });

    let mut configuration = configuration(dir.path());
    configuration.node.managed = true;
    configuration.node.control_plane_url = Some(format!("http://{address}"));
    configuration.node.node_token_file = Some(token_file.clone());
    // A token that is not there yet keeps the process from no start: the call that needs it fails.
    let cell = super::RemoteCell::of(&configuration).unwrap().unwrap();
    let path = present_path("drill");
    let body = serde_json::json!({"names": ["sha256:00"]});
    assert!(cell.post(&path, &body).await.is_err());
    write_token("old-node-token");
    // The cell refuses the token the process started with, and the file holds no other.
    let (status, _) = cell.post(&path, &body).await.unwrap();
    assert_eq!(status, 401);
    // The node's token rotates: the next call the cell refuses reads it again and is sent again.
    write_token("new-node-token");
    let (status, answer) = cell.post(&path, &body).await.unwrap();
    assert_eq!(status, 200);
    assert_eq!(&answer[..], br#"{"copies":[]}"#);
    let seen = seen.lock();
    assert!(
        seen.iter()
            .all(|(origin, _, sent)| origin == "drill" && *sent == body)
    );
    assert_eq!(
        seen.iter()
            .map(|(_, token, _)| token.as_str())
            .collect::<Vec<_>>(),
        vec![
            "Bearer old-node-token",
            "Bearer old-node-token",
            "Bearer new-node-token"
        ]
    );
}

/// The service manager counts from `READY=1`: a process that is not judged until it serves is
/// killed while it reopens its backings, and again after each restart.
#[tokio::test(start_paused = true)]
async fn a_process_that_reopens_backings_makes_progress_while_their_count_moves() {
    let judge = Progressing::new();
    let almost = REOPENING_STALL - Duration::from_secs(1);
    for reopened in 0..4 {
        assert!(judge.judge(Phase::Recovering, 0, reopened));
        tokio::time::advance(almost).await;
        assert!(judge.judge(Phase::Recovering, 0, reopened), "{reopened}");
    }
    tokio::time::advance(Duration::from_secs(1)).await;
    assert!(!judge.judge(Phase::Recovering, 0, 3), "it stands still");
    assert!(judge.judge(Phase::Recovering, 0, 4), "it moved again");

    // One that serves is judged by its probe, however long the reopening took.
    tokio::time::advance(REOPENING_STALL).await;
    let stall = u64::try_from(SERVING_STALL.as_millis()).unwrap();
    assert!(judge.judge(Phase::Serving, stall - 1, 4));
    assert!(!judge.judge(Phase::Serving, stall, 4));
}

#[test]
fn a_host_without_the_device_driver_starts_only_where_guests_are_paged() {
    let refused = goes_without_devices(Choice::Off, "no control file").unwrap_err();
    let text = refused.to_string();
    assert!(
        text.contains("(no control file)") && text.contains("remote_memory.userfaultfd"),
        "{text}"
    );
    for pager in [Choice::Auto, Choice::On] {
        goes_without_devices(pager, "no control file").unwrap();
    }
}
