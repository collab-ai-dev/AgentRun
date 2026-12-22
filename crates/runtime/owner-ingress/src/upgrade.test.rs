use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use tokio::net::UnixStream;

use super::*;
use crate::support::{run, running, sandbox};

#[tokio::test]
async fn the_handoff_passes_the_state_and_stops_the_predecessor_at_ready() {
    let (mut predecessor, mut candidate) = UnixStream::pair().unwrap();
    let state = wire::State {
        routes: vec![running(sandbox(1), run(1, 1)).to_wire()],
        admissions: vec![],
        retiring: vec![],
    };
    let sent = state.clone();
    let stopped = std::sync::Arc::new(AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&stopped);
    let handing = tokio::spawn(async move {
        hand_off(&mut predecessor, sent, move || {
            flag.store(true, Ordering::SeqCst)
        })
        .await?;
        Ok::<_, crate::IngressError>(predecessor)
    });
    let received = receive_state(&mut candidate).await.unwrap();
    assert_eq!(received, state);
    assert!(
        !stopped.load(Ordering::SeqCst),
        "the predecessor accepts until the candidate serves"
    );
    confirm_serving(&mut candidate).await.unwrap();
    let predecessor = handing.await.unwrap().unwrap();
    assert!(stopped.load(Ordering::SeqCst));
    drop(predecessor);
    tokio::time::timeout(Duration::from_secs(5), predecessor_exit(&mut candidate))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_broken_handoff_is_refused() {
    let (mut predecessor, mut candidate) = UnixStream::pair().unwrap();
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        candidate.write_all(b"X").await.unwrap();
        candidate
    });
    let refused = hand_off(&mut predecessor, wire::State::default(), || {}).await;
    assert!(matches!(refused, Err(crate::IngressError::Handoff { .. })));
}

#[test]
fn the_guard_admits_one_upgrade_at_a_time() {
    let guard = UpgradeGuard::new();
    assert!(guard.try_begin());
    assert!(!guard.try_begin());
    guard.release();
    assert!(guard.try_begin());
    assert!(!UpgradeGuard::held().try_begin());
}

#[test]
fn inherited_descriptors_parse() {
    assert_eq!(
        parse_upgrade_env("data=7,net=8,handoff=9").unwrap(),
        vec![("data".into(), 7), ("net".into(), 8), ("handoff".into(), 9)]
    );
    assert!(parse_upgrade_env("data=1").is_err());
    assert!(parse_upgrade_env("data=7,data=8").is_err());
    assert!(parse_upgrade_env("data").is_err());
    assert_eq!(
        parse_listen_fds("2", "data:net").unwrap(),
        vec![("data".into(), 3), ("net".into(), 4)]
    );
    assert!(parse_listen_fds("2", "data").is_err());
    assert!(parse_listen_fds("x", "").is_err());
    assert_eq!(parse_listen_fds("0", "").unwrap(), vec![]);
}

#[test]
fn every_handoff_byte_round_trips() {
    for step in [
        Handoff::Prepared,
        Handoff::Control,
        Handoff::Ready,
        Handoff::Accepted,
    ] {
        assert_eq!(Handoff::of(step.byte()), Some(step));
    }
    assert_eq!(Handoff::of(b'x'), None);
}

#[test]
fn notify_without_a_socket_does_nothing() {
    if std::env::var_os("NOTIFY_SOCKET").is_none() {
        notify("READY=1").unwrap();
    }
}

#[test]
fn a_candidate_takes_the_unit_s_watchdog_for_its_own() {
    use std::ffi::{OsStr, OsString};

    let command = candidate_command(
        std::path::Path::new("/nonexistent/agentrund"),
        &[OsString::from("net")],
        "data=7,net=8,handoff=9",
    );
    let changed: BTreeMap<OsString, Option<OsString>> = command
        .get_envs()
        .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
        .collect();
    let of = |name: &str| changed.get(OsStr::new(name));
    assert_eq!(
        of(UPGRADE_ENV),
        Some(&Some(OsString::from("data=7,net=8,handoff=9")))
    );
    // The period the service manager set names the predecessor: a candidate that read it as
    // another process's would never feed the watchdog of the unit whose main process it
    // becomes.
    assert_eq!(of("WATCHDOG_PID"), Some(&None));
    for kept in ["NOTIFY_SOCKET", "WATCHDOG_USEC"] {
        assert_eq!(of(kept), None, "{kept} is inherited as it is");
    }
    for removed in ["LISTEN_PID", "LISTEN_FDS", "LISTEN_FDNAMES"] {
        assert_eq!(of(removed), Some(&None), "{removed} was this process's");
    }
}
