#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixDatagram;
use std::time::Duration;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

use super::{
    INHERITED_VARIABLES, Manager, Notice, Notifier, NotifyAddress, UNWATCHED_EVERY, Watchdog,
    message, parse_listen_fds, without_inherited,
};

/// A service manager's notify socket in a short temporary directory (`sun_path` is short).
fn listener() -> (tempfile::TempDir, UnixDatagram, Notifier) {
    let dir = tempfile::Builder::new()
        .prefix("sd")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path().join("notify");
    let socket = UnixDatagram::bind(&path).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    (dir, socket, Notifier::new(NotifyAddress::Path(path)))
}

fn receive(socket: &UnixDatagram) -> String {
    let mut buffer = [0u8; 4096];
    let n = socket.recv(&mut buffer).unwrap();
    String::from_utf8(buffer[..n].to_vec()).unwrap()
}

#[test]
fn the_notify_socket_is_a_path_or_an_abstract_name() {
    assert_eq!(NotifyAddress::parse(OsStr::new("")), None);
    assert_eq!(
        NotifyAddress::parse(OsStr::new("/run/systemd/notify")),
        Some(NotifyAddress::Path("/run/systemd/notify".into()))
    );
    assert_eq!(
        NotifyAddress::parse(OsStr::new("@/org/freedesktop/systemd1/notify/1")),
        Some(NotifyAddress::Abstract(
            b"/org/freedesktop/systemd1/notify/1".to_vec()
        ))
    );
}

#[test]
fn each_notice_is_one_assignment() {
    assert_eq!(
        message(&[Notice::Ready, Notice::Status("serving\non 2 lines".into()),]),
        "READY=1\nSTATUS=serving on 2 lines"
    );
    assert_eq!(message(&[Notice::Stopping]), "STOPPING=1");
    assert_eq!(message(&[Notice::Watchdog]), "WATCHDOG=1");
    assert_eq!(message(&[Notice::MainPid(42)]), "MAINPID=42");
    assert_eq!(
        message(&[Notice::ExtendTimeout(Duration::from_secs(2))]),
        "EXTEND_TIMEOUT_USEC=2000000"
    );
}

#[test]
fn readiness_status_and_the_watchdog_reach_the_socket() {
    let (_dir, socket, notifier) = listener();
    notifier
        .send(&[Notice::Ready, Notice::Status("serves".into())])
        .unwrap();
    assert_eq!(receive(&socket), "READY=1\nSTATUS=serves");
    let manager = Manager::with(Some(notifier), None);
    manager.status("recovering");
    assert_eq!(receive(&socket), "STATUS=recovering");
    manager.stopping("draining");
    assert_eq!(receive(&socket), "STOPPING=1\nSTATUS=draining");
    manager.notify(&[Notice::Watchdog]);
    assert_eq!(receive(&socket), "WATCHDOG=1");
}

#[test]
fn a_manager_without_a_socket_sends_nothing_and_fails_nothing() {
    let manager = Manager::none();
    manager.ready("serves");
    assert!(manager.notifier().is_none());
    assert!(manager.watchdog().is_none());
}

#[test]
fn a_stored_descriptor_crosses_with_its_name() {
    let (dir, socket, notifier) = listener();
    let file = dir.path().join("kept");
    std::fs::write(&file, b"listener").unwrap();
    let kept: OwnedFd = std::fs::File::open(&file).unwrap().into();
    notifier.store("data", kept.as_fd()).unwrap();

    let mut bytes = [0u8; 256];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let received = recvmsg(
        socket.as_fd(),
        &mut [std::io::IoSliceMut::new(&mut bytes)],
        &mut control,
        RecvFlags::empty(),
    )
    .unwrap();
    let text = std::str::from_utf8(&bytes[..received.bytes]).unwrap();
    assert_eq!(text, "FDSTORE=1\nFDNAME=data");
    let mut fds: Vec<OwnedFd> = Vec::new();
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(rights) = message {
            fds.extend(rights);
        }
    }
    assert_eq!(fds.len(), 1);
    let mut content = String::new();
    std::fs::File::from(fds.remove(0))
        .read_to_string(&mut content)
        .unwrap();
    assert_eq!(content, "listener");
}

#[cfg(not(target_os = "linux"))]
#[test]
fn an_abstract_socket_is_refused_off_linux() {
    let notifier = Notifier::new(NotifyAddress::Abstract(b"x".to_vec()));
    assert!(notifier.send(&[Notice::Ready]).is_err());
}

#[test]
fn the_watchdog_is_this_process_s_and_fed_at_half_its_period() {
    let me = 77;
    let parse = |usec, pid| Watchdog::parse(usec, pid, me).unwrap();
    let watchdog = parse(Some("20000000"), Some("77")).unwrap();
    assert_eq!(watchdog.timeout, Duration::from_secs(20));
    assert_eq!(watchdog.every(), Duration::from_secs(10));
    assert_eq!(
        parse(Some("20000000"), None),
        Some(watchdog),
        "no pid names this process"
    );
    assert_eq!(parse(Some("20000000"), Some("78")), None);
    assert_eq!(parse(Some("soon"), Some("78")), None, "another process's");
    assert_eq!(parse(Some("0"), None), None);
    assert_eq!(parse(None, Some("77")), None);
    let refused = Watchdog::parse(Some("soon"), None, me).unwrap_err();
    assert!(refused.contains("WATCHDOG_USEC") && refused.contains("soon"));
}

#[test]
fn the_passed_descriptors_start_at_3_with_their_names() {
    assert_eq!(
        parse_listen_fds(Some("9"), Some("2"), Some("data:net"), 9).unwrap(),
        vec![("data".to_owned(), 3), ("net".to_owned(), 4)]
    );
    assert_eq!(
        parse_listen_fds(Some("9"), Some("1"), None, 9).unwrap(),
        vec![("unknown".to_owned(), 3)]
    );
    assert!(
        parse_listen_fds(Some("8"), Some("2"), Some("a:b"), 9)
            .unwrap()
            .is_empty(),
        "another process's descriptors"
    );
    assert!(parse_listen_fds(None, None, None, 9).unwrap().is_empty());
    assert!(parse_listen_fds(Some("9"), Some("2"), Some("a"), 9).is_err());
    assert!(parse_listen_fds(Some("9"), Some("two"), None, 9).is_err());
}

#[tokio::test]
async fn the_watchdog_is_fed_while_alive_and_starves_otherwise() {
    let (_dir, socket, notifier) = listener();
    let manager = std::sync::Arc::new(Manager::with(
        Some(notifier),
        Some(Watchdog {
            timeout: Duration::from_millis(40),
        }),
    ));
    let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let stop = tokio_util::sync::CancellationToken::new();
    let feeding = tokio::spawn({
        let manager = std::sync::Arc::clone(&manager);
        let alive = std::sync::Arc::clone(&alive);
        let stop = stop.clone();
        async move {
            manager
                .feed_watchdog(
                    move || alive.load(std::sync::atomic::Ordering::Relaxed),
                    stop,
                )
                .await;
        }
    });
    let received = tokio::task::spawn_blocking(move || {
        let first = receive(&socket);
        (socket, first)
    })
    .await
    .unwrap();
    let (socket, first) = received;
    assert_eq!(first, "WATCHDOG=1");
    alive.store(false, std::sync::atomic::Ordering::Relaxed);
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Drain what was sent before the verdict failed; then nothing comes.
    socket.set_nonblocking(true).unwrap();
    let mut buffer = [0u8; 64];
    while socket.recv(&mut buffer).is_ok() {}
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        socket.recv(&mut buffer).is_err(),
        "a starving watchdog is fed"
    );
    stop.cancel();
    feeding.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_process_with_no_watchdog_is_still_asked_whether_it_makes_progress() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let manager = Manager::with(None, None);
    let asked = AtomicU32::new(0);
    let stop = tokio_util::sync::CancellationToken::new();
    let alive = || asked.fetch_add(1, Ordering::Relaxed) == 0;
    let feeding = manager.feed_watchdog(alive, stop);
    let _ = tokio::time::timeout(UNWATCHED_EVERY * 2 + Duration::from_secs(1), feeding).await;
    assert_eq!(asked.load(Ordering::Relaxed), 3);
}

#[test]
fn no_child_inherits_the_service_manager_s_variables() {
    let mut command = std::process::Command::new("env");
    command.env("NOTIFY_SOCKET", "/run/x").env("KEEP", "1");
    without_inherited(&mut command);
    let removed: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    for name in INHERITED_VARIABLES {
        assert!(removed.contains(&(*name).to_owned()), "{name}");
    }
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("KEEP=1"));
    assert!(!text.contains("NOTIFY_SOCKET"));
}

#[test]
fn a_process_waits_until_the_service_manager_took_its_messages() {
    let dir = crate::testkit::short_dir("sb");
    let (socket, manager) = crate::testkit::notified(dir.path());
    let taken = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        crate::testkit::wait_for(&socket, "BARRIER=1")
    });
    manager.forget("data");
    assert_eq!(
        taken.join().unwrap(),
        ["FDSTOREREMOVE=1\nFDNAME=data", "BARRIER=1"]
    );

    // One that takes nothing holds the process no longer than the bound.
    let (_silent, manager) = {
        let dir = crate::testkit::short_dir("ss");
        let (socket, manager) = crate::testkit::notified(dir.path());
        ((dir, socket), manager)
    };
    let notifier = manager.notifier().unwrap();
    assert!(!notifier.heard(Duration::from_millis(20)).unwrap());
}
