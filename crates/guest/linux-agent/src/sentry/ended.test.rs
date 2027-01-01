#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::super::ring::drain;
use super::*;

/// The log of a sentry that wrote `lines` and ended.
fn log(lines: &str) -> LogRing {
    let ring = LogRing::new(1);
    drain(&ring, lines.as_bytes());
    ring
}

#[test]
fn the_parents_status_says_how_the_sentry_ended() {
    let none = log("");
    for (status, kind) in [
        (Some(134), SentryEndKind::Panic),
        (Some(128 + 31), SentryEndKind::RefusedCall),
        (Some(128 + 11), SentryEndKind::Fault),
        (Some(128 + 7), SentryEndKind::Fault),
        (Some(137), SentryEndKind::Killed),
        (Some(0), SentryEndKind::Exit),
        (Some(1), SentryEndKind::Exit),
        (Some(128 + 15), SentryEndKind::Exit),
        (None, SentryEndKind::Stopped),
    ] {
        let end = end_of(status, &none);
        assert_eq!((end.kind, end.panicked_at), (kind, None), "{status:?}");
    }
}

#[test]
fn a_panic_names_its_place_and_not_its_message() {
    let lines = concat!(
        "{\"time\":\"t\",\"level\":\"info\",\"event\":\"sentry started\",\"pid\":7}\n",
        "no record\n",
        "{\"event\":\"refused\",\"file\":\"\\\"event\\\":\\\"panic\\\"\"}\n",
        "{\"event\":\"panic\",\"file\":\"crates/a/src/b.rs\",\"line\":41,\"message\":\"held 7\",\"tid\":9}\n",
        "{\"event\":\"panic\",\"file\":\"second.rs\",\"line\":1}\n",
        "{\"event\":\"sentry ended\",\"code\":134}\n",
    );
    let end = end_of(Some(134), &log(lines));
    assert_eq!(end.panicked_at.as_deref(), Some("crates/a/src/b.rs:41"));
    // Any other end has none, whatever the log says.
    assert_eq!(end_of(Some(137), &log(lines)).panicked_at, None);

    let long = format!(
        "{{\"event\":\"panic\",\"file\":\"{}/end.rs\",\"line\":5}}\n",
        "ä".repeat(200)
    );
    let place = end_of(Some(134), &log(&long)).panicked_at.unwrap();
    assert!(
        place.len() <= 256 && place.ends_with("ä/end.rs:5"),
        "{place}"
    );
}

#[test]
fn the_last_lines_wait_for_the_logs_end_and_no_longer_than_they_may() {
    let (read, mut write) = std::io::pipe().unwrap();
    let ring = std::sync::Arc::new(LogRing::new(1));
    let draining = std::sync::Arc::clone(&ring);
    let drained = std::thread::spawn(move || drain(&draining, read));
    assert_eq!(ring.last_lines(Duration::from_millis(10)), b"");
    let late = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        std::io::Write::write_all(&mut write, b"last\n").unwrap();
    });
    assert_eq!(ring.last_lines(Duration::from_secs(20)), b"last\n");
    late.join().unwrap();
    drained.join().unwrap();
}
