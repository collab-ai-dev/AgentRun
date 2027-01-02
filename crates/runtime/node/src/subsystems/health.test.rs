#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame, frame_length};
use prost::Message;

use super::{BEAT, HUNG_AFTER, Health, RemoteHealth, UNANSWERED_HUNG};
use crate::subsystems::RemoteChannel;

fn status(serving: bool, devices: bool, unanswered_ms: u64) -> wire::Status {
    wire::Status {
        phase: if serving {
            wire::Phase::Serving as i32
        } else {
            wire::Phase::Recovering as i32
        },
        devices: devices.then_some(1),
        unanswered_ms,
        ..wire::Status::default()
    }
}

fn serving() -> wire::Status {
    status(true, true, 0)
}

#[test]
fn a_process_is_judged_by_its_beats_and_hung_after_ten_missed() {
    let health = RemoteHealth::new();
    let start = Instant::now();
    assert_eq!(health.judge(start).0, Health::Unknown);
    health.dialed(start);
    assert_eq!(health.judge(start).0, Health::Unknown);
    health.beat(start, &serving());
    assert_eq!(health.judge(start).0, Health::Serving);
    assert!(health.judge(start).0.serves());
    // Nine missed beats are not hung; ten are.
    assert_eq!(health.judge(start + BEAT * 9).0, Health::Serving);
    let (judged, reason) = health.judge(start + HUNG_AFTER);
    assert_eq!(judged, Health::Hung);
    assert!(judged.withdrawn());
    assert!(reason.contains("10 missed beats"), "{reason}");
    // A dial that reads no beat is hung as long after it.
    let redialed = start + HUNG_AFTER;
    health.dialed(redialed);
    assert_eq!(health.judge(redialed + BEAT).0, Health::Unknown);
    assert_eq!(health.judge(redialed + HUNG_AFTER).0, Health::Hung);
}

#[test]
fn a_recovering_process_serves_nothing_and_a_stalled_one_is_hung() {
    let health = RemoteHealth::new();
    let start = Instant::now();
    health.dialed(start);
    health.beat(start, &status(false, true, 0));
    let (judged, reason) = health.judge(start);
    assert_eq!(
        (judged, reason.as_str()),
        (Health::NotServing, "it recovers")
    );
    assert!(!judged.withdrawn());
    health.beat(start, &status(true, false, 0));
    assert_eq!(health.judge(start).1, "it presents no device");

    // Beats that flow and each carry a probe unanswered past the bound: hung once they have
    // flowed that long.
    let health = RemoteHealth::new();
    health.dialed(start);
    let stalled = u64::try_from((UNANSWERED_HUNG + Duration::from_secs(12)).as_millis()).unwrap();
    let mut at = start;
    for beat in 0..11 {
        at = start + BEAT * beat;
        health.beat(at, &status(true, true, stalled));
    }
    let (judged, reason) = health.judge(at);
    assert_eq!(judged, Health::Hung, "{reason}");
    assert!(reason.contains("unanswered"), "{reason}");
}

#[test]
fn the_first_beats_after_a_stop_carry_its_age_and_are_not_a_stall() {
    let health = RemoteHealth::new();
    let start = Instant::now();
    health.dialed(start);
    health.beat(start, &serving());
    let resumed = start + Duration::from_secs(12);
    assert_eq!(health.judge(resumed).0, Health::Hung);
    health.beat(resumed, &status(true, true, 12_175));
    assert_eq!(health.judge(resumed).0, Health::Serving);
    health.beat(resumed + BEAT, &status(true, true, 12_675));
    assert_eq!(health.judge(resumed + BEAT).0, Health::Serving);
}

#[test]
fn an_ended_watch_is_down_until_the_process_beats_again() {
    let health = RemoteHealth::new();
    let start = Instant::now();
    health.dialed(start);
    health.beat(start, &serving());
    health.ended("it was stopped");
    let (judged, reason) = health.judge(start);
    assert_eq!(judged, Health::Down);
    assert!(judged.withdrawn());
    assert!(reason.ends_with("watch ended: it was stopped"), "{reason}");
    // A dial may have reached only the queue of the socket the service manager keeps.
    health.dialed(start + BEAT);
    assert_eq!(health.judge(start + BEAT).0, Health::Down);
    assert_eq!(health.judge(start + BEAT + HUNG_AFTER).0, Health::Down);
    health.beat(start + BEAT, &serving());
    assert_eq!(health.judge(start + BEAT).0, Health::Serving);
}

#[test]
fn a_channel_that_reads_a_withdrawn_judgement_refuses_at_once() {
    use agentrun_error::ErrorExt as _;

    let health = Arc::new(RemoteHealth::new());
    health.ended("no process listens");
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    // No process listens: the refusal comes from the judgement, before any connect.
    let channel = RemoteChannel::new(dir.path().join("r.sock")).with_health(Arc::clone(&health));
    let started = Instant::now();
    let error = channel.hello().unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(error.to_string().contains("withdrawn"), "{error}");
    assert!(error.is_retryable());
    // The watch is dialed whatever the judgement.
    let error = channel.watch().unwrap_err();
    assert!(error.to_string().contains("down"), "{error}");
}

/// A remote process that answers one watch with `beats`, each written in two halves `gap`
/// apart, then holds the connection open until `hold` returns.
fn beating_server(
    socket: PathBuf,
    beats: Vec<wire::Status>,
    gap: Duration,
    hold: impl FnOnce() + Send + 'static,
) -> std::thread::JoinHandle<()> {
    beating_server_of(ContractVersion::REMOTE, socket, beats, gap, hold)
}

/// The same, which speaks `version`.
fn beating_server_of(
    version: ContractVersion,
    socket: PathBuf,
    beats: Vec<wire::Status>,
    gap: Duration,
    hold: impl FnOnce() + Send + 'static,
) -> std::thread::JoinHandle<()> {
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut header = [0u8; 4];
        stream.read_exact(&mut header).unwrap();
        let mut body = vec![0u8; frame_length(header).unwrap()];
        stream.read_exact(&mut body).unwrap();
        let request = wire::Request::decode(body.as_slice()).unwrap();
        assert!(matches!(
            request.request,
            Some(wire::request::Request::Watch(_))
        ));
        for beat in beats {
            let frame = encode_frame(&wire::Answer {
                version: Some(version.into()),
                answer: Some(wire::answer::Answer::Beat(beat)),
            })
            .unwrap();
            let (first, second) = frame.split_at(frame.len() / 2);
            stream.write_all(first).unwrap();
            std::thread::sleep(gap);
            stream.write_all(second).unwrap();
        }
        hold();
    })
}

/// A hold that ends when the answered sender is dropped: a test that the host keeps waiting between
/// its steps finds the connection open all the same.
fn until_dropped() -> (std::sync::mpsc::Sender<()>, impl FnOnce() + Send + 'static) {
    let (release, released) = std::sync::mpsc::channel();
    let hold = move || {
        let _ = released.recv_timeout(Duration::from_secs(60));
    };
    (release, hold)
}

#[test]
fn a_watch_reads_beats_cut_across_reads_and_answers_none_when_none_comes() {
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let (release, hold) = until_dropped();
    let beats = vec![serving(), status(false, true, 7)];
    let server = beating_server(socket.clone(), beats, Duration::from_millis(30), hold);
    let mut watch = RemoteChannel::new(&socket).watch().unwrap();
    let first = watch.beat_within(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(first.phase, wire::Phase::Serving as i32);
    let second = watch.beat_within(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(second.unanswered_ms, 7);
    assert!(
        watch
            .beat_within(Duration::from_millis(50))
            .unwrap()
            .is_none()
    );
    drop(release);
    server.join().unwrap();
    // The process ended the watch.
    assert!(watch.beat_within(Duration::from_secs(1)).is_err());
}

/// Waits for the judgement `wanted`, and answers how long it took.
fn judged_within(health: &RemoteHealth, wanted: Health, most: Duration) -> Duration {
    let from = Instant::now();
    while health.judged().0 != wanted {
        assert!(from.elapsed() < most, "{:?}", health.judged());
        std::thread::sleep(Duration::from_millis(2));
    }
    from.elapsed()
}

#[test]
fn the_watch_thread_judges_a_live_process_and_one_that_is_gone() {
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let (release, hold) = until_dropped();
    let beats = vec![serving(), serving(), serving()];
    let server = beating_server(socket.clone(), beats, Duration::from_millis(5), hold);
    let health = RemoteHealth::watch(RemoteChannel::new(&socket)).unwrap();
    judged_within(&health, Health::Serving, Duration::from_secs(5));
    drop(release);
    server.join().unwrap();
    // The server is gone and nothing listens: down once the watch ends and no dial reaches it.
    judged_within(&health, Health::Down, Duration::from_secs(5));
    health.stop();
}

#[test]
fn a_process_of_another_version_is_told_apart_from_one_that_is_down() {
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let ours = ContractVersion::REMOTE.major;
    let server = beating_server_of(
        ContractVersion {
            major: ours + 1,
            minor: 0,
        },
        socket.clone(),
        vec![serving()],
        Duration::ZERO,
        || {},
    );
    let error = RemoteChannel::new(&socket)
        .watch()
        .unwrap()
        .beat_within(Duration::from_secs(20))
        .unwrap_err();
    server.join().unwrap();

    let health = RemoteHealth::new();
    let start = Instant::now();
    health.ended_by(&error);
    let (judged, reason) = health.judge(start);
    assert_eq!(judged, Health::OtherVersion);
    assert!(judged.withdrawn() && !judged.serves());
    for major in [ours, ours + 1] {
        assert!(reason.contains(&format!("major {major}")), "{reason}");
    }
    // It stays so over the next dial, which such a process answers at once; one that nobody
    // answers reached the socket of a process that is gone.
    health.dialed(start + BEAT);
    assert_eq!(health.judge(start + BEAT * 2).0, Health::OtherVersion);
    assert_eq!(health.judge(start + BEAT + HUNG_AFTER).0, Health::Down);
    health.beat(start + BEAT * 2, &serving());
    assert_eq!(health.judge(start + BEAT * 2).0, Health::Serving);
}

/// Linux: elsewhere the connection alone tells a process's end.
#[cfg(target_os = "linux")]
#[test]
fn a_process_that_ended_is_down_at_once_though_its_connection_is_held_open() {
    use agentrun_vmm_driver::discovery::{HostView as _, ProcFs};

    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let mut process = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let beat = wire::Status {
        pid: i32::try_from(process.id()).unwrap(),
        start_time: ProcFs.start_ticks(process.id()).unwrap(),
        ..serving()
    };
    // The server stands for the child that holds the connection of the process.
    let hold = || std::thread::sleep(Duration::from_secs(3));
    let server = beating_server(socket.clone(), vec![beat], Duration::ZERO, hold);
    let health = RemoteHealth::watch(RemoteChannel::new(&socket)).unwrap();
    judged_within(&health, Health::Serving, Duration::from_secs(20));
    process.kill().unwrap();
    let took = judged_within(&health, Health::Down, Duration::from_secs(20));
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert!(health.judged().1.ends_with("the remote process ended"));
    assert!(!server.is_finished(), "the connection was still open");
    health.stop();
    process.wait().unwrap();
    server.join().unwrap();
}

/// A process ID that names another process now, or none that this process sees, ends no watch.
#[cfg(target_os = "linux")]
#[test]
fn a_process_that_is_not_the_one_named_is_not_watched() {
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    for (pid, start_time) in [(1, 0), (i32::MAX, 7), (-1, 0), (0, 0)] {
        let socket = dir.path().join("r.sock");
        let beat = wire::Status {
            pid,
            start_time,
            ..serving()
        };
        let hold = || std::thread::sleep(Duration::from_millis(100));
        let server = beating_server(socket.clone(), vec![beat], Duration::ZERO, hold);
        // The server's thread binds the socket before it answers.
        let mut watch = RemoteChannel::new(&socket).watch().unwrap();
        assert!(
            watch
                .beat_within(Duration::from_secs(20))
                .unwrap()
                .is_some()
        );
        let next = watch.beat_within(Duration::from_millis(20));
        assert!(matches!(next, Ok(None)), "{pid}: {next:?}");
        server.join().unwrap();
        std::fs::remove_file(&socket).unwrap();
    }
}

#[test]
fn a_host_nearly_out_of_devices_is_told_by_the_last_beat() {
    let health = RemoteHealth::new();
    let start = Instant::now();
    assert!(!health.room_low());
    health.dialed(start);
    let low = wire::Status {
        device_room_low: true,
        ..serving()
    };
    health.beat(start, &low);
    assert!(health.room_low());
    // The process is as well as before: what it serves goes on.
    assert_eq!(health.judge(start).0, Health::Serving);
    health.beat(start + BEAT, &serving());
    assert!(!health.room_low());
    health.beat(start + BEAT * 2, &low);
    health.ended("its process exited");
    assert!(!health.room_low());
}

/// The socket of a process that is gone still takes connections, and answers none of them.
#[test]
fn an_exchange_that_waits_ends_once_the_process_is_judged_down() {
    use agentrun_error::ErrorExt as _;

    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    let health = Arc::new(RemoteHealth::new());
    let channel = RemoteChannel::new(&socket).with_health(Arc::clone(&health));
    let asking = std::thread::spawn(move || channel.release_stock());
    std::thread::sleep(Duration::from_millis(50));
    assert!(!asking.is_finished());
    health.ended("it is gone");
    let started = Instant::now();
    let error = asking.join().unwrap().unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5), "{error}");
    assert!(error.to_string().contains("it is gone"), "{error}");
    assert!(error.is_retryable());
}

/// The queue of a kept socket fills up, and a connect that finds it full waits for the next process.
/// Linux: elsewhere such a connect is refused at once.
#[cfg(target_os = "linux")]
#[test]
fn a_connect_to_a_full_queue_is_given_up() {
    let dir = tempfile::Builder::new().prefix("rh").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    rustix::net::listen(&listener, 0).unwrap();
    let channel = RemoteChannel::new(&socket);
    let mut queued = Vec::new();
    let started = Instant::now();
    let error = loop {
        match channel.watch() {
            Ok(watch) => queued.push(watch),
            Err(error) => break error,
        }
        assert!(queued.len() < 10, "its queue holds none");
    };
    assert!(
        error.to_string().contains("queued at its socket"),
        "{error}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}
