#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixDatagram;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_node::Phase;
use agentrun_node_config::{DevProfile, MemoryProtection, NodeConfiguration};
use agentrun_vmm_simulated::SimBackend;

use super::{
    ControlProcess, descriptor_need, host_boot, load, protection_mismatches, read_protection,
};
use crate::backend::BackendKind;
use crate::systemd::{Manager, Notifier, NotifyAddress};
use crate::testkit::{node_file, short_dir};

#[test]
fn a_node_file_is_loaded_and_checked() {
    let dir = short_dir("cf");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, node_file(dir.path())).unwrap();
    let configuration = load(&path).unwrap();
    assert_eq!(configuration.node.system_dir, dir.path().join("system"));
    std::fs::write(&path, "[node]\nunknown = 1\n").unwrap();
    assert!(load(&path).is_err(), "an unknown key is refused");
    std::fs::write(&path, "[vmm]\nbackend = \"simulated\"\n").unwrap();
    assert!(load(&path).is_err(), "a file without a listener is refused");
    assert!(load(&dir.path().join("absent.toml")).is_err());
}

#[test]
fn the_doctor_reports_one_line_per_feature() {
    let (text, _passed) = super::doctor(None, false);
    assert!(text.lines().count() > 3, "{text}");
    let (json, _) = super::doctor(None, true);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(
        value["capabilities"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );
}

#[test]
fn the_incarnation_is_kept_for_the_host_s_boot() {
    let dir = tempfile::tempdir().unwrap();
    let first = host_boot(dir.path(), None).unwrap();
    let again = host_boot(dir.path(), None).unwrap();
    assert_eq!(first.instance, again.instance, "one boot, one incarnation");
    // A host reset clears the run directory: a new incarnation.
    std::fs::remove_dir_all(dir.path()).unwrap();
    let after_reset = host_boot(dir.path(), None).unwrap();
    assert_ne!(first.instance, after_reset.instance);
}

#[test]
fn the_descriptor_need_grows_with_the_sandboxes_and_the_threads() {
    let mut configuration = NodeConfiguration::default();
    let dir = tempfile::tempdir().unwrap();
    let ceiling = super::sellable(&configuration, BackendKind::Simulated, dir.path()).unwrap();
    let settings =
        agentrun_node::EngineSettings::from_control(&configuration.control(), 8, ceiling).unwrap();
    let base = descriptor_need(&configuration, &settings);
    configuration.node.max_sandboxes += 10;
    assert_eq!(descriptor_need(&configuration, &settings), base + 80);
    assert!(base > 4_096);
}

#[test]
fn a_unit_s_memory_protection_must_equal_its_request() {
    assert_eq!(read_protection("268435456\n"), Some(256));
    assert_eq!(read_protection("max"), Some(u64::MAX));
    assert_eq!(read_protection("lots"), None);
    let configuration = NodeConfiguration::default();
    let requested = |unit: &str, protection: MemoryProtection| match (unit, protection) {
        (_, MemoryProtection::Low(mib) | MemoryProtection::Min(mib)) => Some(mib),
    };
    assert!(protection_mismatches(&configuration, requested).is_empty());
    let none = |_: &str, _: MemoryProtection| None;
    assert!(
        protection_mismatches(&configuration, none).is_empty(),
        "a unit that does not run is not judged"
    );
    let low = |unit: &str, _: MemoryProtection| (unit == "agentrund-remote.service").then_some(1);
    let mismatches = protection_mismatches(&configuration, low);
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0].0, "agentrund-remote.service");
}

fn get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: node\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

fn messages(socket: &UnixDatagram) -> Vec<String> {
    socket.set_nonblocking(true).unwrap();
    let mut buffer = [0u8; 4096];
    let mut seen = Vec::new();
    while let Ok(n) = socket.recv(&mut buffer) {
        seen.push(String::from_utf8_lossy(&buffer[..n]).into_owned());
    }
    seen
}

#[test]
fn the_development_profile_starts_is_ready_serves_health_and_stops() {
    // A short root: the per-VM socket paths under it fit `sun_path`.
    let dir = tempfile::Builder::new()
        .prefix("ad")
        .tempdir_in("/tmp")
        .unwrap();
    let notify = dir.path().join("notify");
    let socket = UnixDatagram::bind(&notify).unwrap();
    let manager = Arc::new(Manager::with(
        Some(Notifier::new(NotifyAddress::Path(notify))),
        None,
    ));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let profile = DevProfile {
            root: dir.path().to_path_buf(),
            listen: "127.0.0.1:0".parse().unwrap(),
        };
        let mut process =
            ControlProcess::<SimBackend>::start(profile.configuration(), Arc::clone(&manager))
                .await
                .unwrap();
        process.recovered().await;
        let until = Instant::now() + Duration::from_secs(10);
        while process.engine().phase() != Phase::Serving && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(process.engine().phase(), Phase::Serving);
        let addr = process.control_addr();
        let answer = tokio::task::spawn_blocking(move || get(addr, "/livez"))
            .await
            .unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(dir.path().join("system").exists());
        assert!(dir.path().join("run").join("incarnation").exists());
        process.stop().await;
    });
    let seen = messages(&socket);
    let ready = seen
        .iter()
        .position(|message| message.starts_with("READY=1"))
        .expect("READY=1 was sent");
    let stopping = seen
        .iter()
        .position(|message| message.starts_with("STOPPING=1"))
        .expect("STOPPING=1 was sent");
    assert!(ready < stopping);
    assert!(
        seen[..ready]
            .iter()
            .any(|message| message.contains("STATUS=control 7/27")),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_fresh_control_listener_goes_to_the_descriptor_store_and_a_kept_one_is_served() {
    let dir = short_dir("cl");
    let (socket, manager) = crate::testkit::notified(dir.path());
    let listen: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
    let fresh = super::control_listener(
        None,
        listen,
        agentrun_node_config::Transport::LoopbackCleartext,
        None,
        &manager,
    )
    .unwrap();
    let seen = crate::testkit::wait_for(&socket, "FDSTORE=1");
    assert!(
        seen.iter().any(|m| m.contains("FDNAME=control")),
        "{seen:?}"
    );
    drop(fresh);

    // A kept listener is served as it is: a dial waiting in its backlog is answered.
    let kept = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = kept.local_addr().unwrap();
    let mut early = TcpStream::connect(address).unwrap();
    let listener = super::control_listener(
        Some(kept),
        address,
        agentrun_node_config::Transport::LoopbackCleartext,
        None,
        &manager,
    )
    .unwrap();
    assert_eq!(listener.local_addr(), address);
    let router = axum::Router::new().route("/livez", axum::routing::get(|| async { "ok" }));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let answer = tokio::task::spawn_blocking(move || {
        early
            .write_all(b"GET /livez HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n")
            .unwrap();
        let mut text = String::new();
        early.read_to_string(&mut text).unwrap();
        text
    })
    .await
    .unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    // A kept listener of another address is let go and the configured one bound.
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let wanted = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let wanted_address = wanted.local_addr().unwrap();
    drop(wanted);
    let bound = super::control_listener(
        Some(other),
        wanted_address,
        agentrun_node_config::Transport::LoopbackCleartext,
        None,
        &manager,
    )
    .unwrap();
    assert_eq!(bound.local_addr(), wanted_address);
}
