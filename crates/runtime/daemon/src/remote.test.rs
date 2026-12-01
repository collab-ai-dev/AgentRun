#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use agentrun_node_config::NodeConfiguration;
use tokio_util::sync::CancellationToken;

use super::{hydration_dirs, run, settings, start_time_of};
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
