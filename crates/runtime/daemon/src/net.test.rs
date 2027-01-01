#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use agentrun_node_config::{Listen, NodeConfiguration};
use tokio_util::sync::CancellationToken;

use super::{
    KeySource, NET_ACCOUNT, NetSettings, channel_socket, check_account, run, upgrade_command,
};
use crate::start::RunMode;
use crate::testkit::{node_file, notified, short_dir, wait_for};

/// A public key that is a valid Ed25519 point, as unpadded base64url.
const PUBLIC_KEY: &str = "WGZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmZmY";
/// Thirty-two bytes as unpadded base64url.
const FORWARDING_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

fn configuration(root: &Path) -> NodeConfiguration {
    NodeConfiguration::parse(&node_file(root)).unwrap()
}

fn keys(root: &Path) {
    std::fs::write(root.join("ticket-k1.pub"), PUBLIC_KEY).unwrap();
    let forwarding = root.join("forwarding.key");
    std::fs::write(&forwarding, FORWARDING_KEY).unwrap();
    std::fs::set_permissions(&forwarding, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn the_network_process_reads_its_view_of_the_node_file() {
    let root = Path::new("/srv/n");
    let mut configuration = configuration(root);
    let settings = NetSettings::of(&configuration, Some(0)).unwrap();
    assert_eq!(settings.data, "127.0.0.1:0".parse().unwrap());
    assert_eq!(settings.metrics, configuration.network.metrics_listen);
    assert_eq!(settings.channel, root.join("run/net/net.sock"));
    assert_eq!(settings.channel, channel_socket(&root.join("run")));
    assert_eq!(settings.control_uid, Some(0));
    assert_eq!(settings.ingress.stop_drain.as_secs(), 1);
    assert!(settings.identity.is_none());
    configuration.network.native.control_uid = Some(990);
    assert_eq!(
        NetSettings::of(&configuration, Some(0))
            .unwrap()
            .control_uid,
        Some(990),
        "the node file's control account wins"
    );
    configuration.network.ingress.listen = Listen::Unix("/run/x.sock".into());
    assert!(NetSettings::of(&configuration, None).is_err());
}

#[test]
fn the_network_account_must_exist() {
    let passwd =
        format!("root:x:0:0::/root:/bin/sh\n{NET_ACCOUNT}:x:990:990::/:/usr/sbin/nologin\n");
    assert_eq!(check_account(&passwd).unwrap(), 990);
    assert!(check_account("root:x:0:0::/root:/bin/sh\n").is_err());
}

#[test]
fn a_hot_upgrade_runs_this_binary_by_its_absolute_name() {
    let (executable, _arguments) = upgrade_command();
    assert!(executable.is_absolute());
}

#[test]
fn the_network_process_keeps_its_listeners_is_ready_serves_and_drains() {
    let dir = short_dir("np");
    keys(dir.path());
    let (socket, manager) = notified(dir.path());
    let configuration = configuration(dir.path());
    let stop = CancellationToken::new();
    let running = std::thread::spawn({
        let stop = stop.clone();
        move || run(&configuration, None, manager, stop, RunMode::EMBEDDED, None)
    });
    let seen = wait_for(&socket, "READY=1");
    for name in ["data", "net", "metrics"] {
        assert!(
            seen.iter()
                .any(|message| *message == format!("FDSTORE=1\nFDNAME={name}")),
            "{name} is kept: {seen:?}"
        );
    }
    let ready = seen.last().unwrap();
    let address = ready
        .split("serves on ")
        .nth(1)
        .unwrap()
        .trim()
        .parse::<std::net::SocketAddr>()
        .unwrap();
    assert!(std::net::TcpStream::connect(address).is_ok());
    let channel = dir.path().join("run/net/net.sock");
    let mode = std::fs::metadata(&channel).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let parent = std::fs::metadata(channel.parent().unwrap()).unwrap();
    assert_eq!(parent.permissions().mode() & 0o777, 0o700);
    stop.cancel();
    wait_for(&socket, "STOPPING=1");
    running.join().unwrap().unwrap();
}

#[test]
fn a_missing_ticket_key_refuses_the_start() {
    let dir = short_dir("nk");
    let configuration = configuration(dir.path());
    let (_socket, manager) = notified(dir.path());
    assert!(
        run(
            &configuration,
            None,
            manager,
            CancellationToken::new(),
            RunMode::EMBEDDED,
            None
        )
        .is_err()
    );
}

#[test]
fn a_hangup_reads_the_ticket_keys_of_the_node_file_again() {
    let dir = short_dir("nh");
    keys(dir.path());
    let configuration = configuration(dir.path());
    let path = dir.path().join("config.toml");
    std::fs::write(&path, node_file(dir.path())).unwrap();
    let settings = NetSettings::of(&configuration, None).unwrap();
    let ingress = super::ingress(&configuration.net(), &settings).unwrap();
    let source = KeySource::new(&configuration, Some(&path));
    source.reload(&ingress).unwrap();
    // One key above the other, as while a cell changes it, and then a file that says nothing.
    let forwarding = dir.path().join("forwarding.key");
    let old = std::fs::read_to_string(&forwarding).unwrap();
    let new = "A".repeat(43);
    std::fs::write(&forwarding, format!("{new}\n{old}")).unwrap();
    source.reload(&ingress).unwrap();
    std::fs::write(&forwarding, "\n").unwrap();
    assert!(source.reload(&ingress).is_err());
    std::fs::write(&forwarding, &old).unwrap();
    source.reload(&ingress).unwrap();
    // A key file that no longer reads leaves the keys as they were, and says so.
    std::fs::write(dir.path().join("ticket-k1.pub"), "not a key").unwrap();
    assert!(source.reload(&ingress).is_err());
    assert!(
        KeySource::new(&configuration, None)
            .reload(&ingress)
            .is_err()
    );
}

/// Each of the two ends a process that does not catch it. What comes while the process still reads
/// its settings, on no runtime, is answered by the one that serves.
#[test]
fn what_is_asked_before_the_process_serves_is_answered_once_it_does() {
    use rustix::process::{Signal, getpid, kill_process};
    let mut asked = super::Asked::catch().unwrap();
    kill_process(getpid(), Signal::HUP).unwrap();
    kill_process(getpid(), Signal::USR2).unwrap();
    let serving = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let heard = serving.block_on(async {
        let both = async { (asked.hangup.recv().await, asked.upgrade.recv().await) };
        tokio::time::timeout(std::time::Duration::from_secs(10), both).await
    });
    assert_eq!(heard, Ok((Some(()), Some(()))));
}
