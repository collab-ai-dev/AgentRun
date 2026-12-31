//! The keepers of the remote process's backings, over the simulated backend and a remote
//! process that answers what the test says: a backing that ended ends its run with
//! `backing_lost`; a backing no execution of the node holds is closed, and one a start or a
//! restore holds before its row runs is kept; a remote process that does not serve has nothing
//! judged; a serving one is told the held manifests whole once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use agentrun_daemon::keepers::{BackingKeepers, InFlight};
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame, frame_length};
use agentrun_node_store::NodeState;
use agentrun_remote::BackingKind;
use agentrun_remote::keeper::{DeviceKey, EndReason, KeeperSettings};
use parking_lot::Mutex;
use prost::Message;
use support::{Node, sandbox};

/// A remote process answering `Hello` as `phase`, `List` with `listed`, and every `Close`;
/// it records each close.
fn serve(
    socket: PathBuf,
    phase: wire::Phase,
    listed: Vec<wire::BackingSummary>,
    closes: Arc<Mutex<Vec<wire::Close>>>,
) -> JoinHandle<()> {
    serve_list(socket, phase, Arc::new(Mutex::new(listed)), closes)
}

/// [`serve`], answering `List` with what `listed` holds at the time. Each connection has a thread
/// of its own.
fn serve_list(
    socket: PathBuf,
    phase: wire::Phase,
    listed: Arc<Mutex<Vec<wire::BackingSummary>>>,
    closes: Arc<Mutex<Vec<wire::Close>>>,
) -> JoinHandle<()> {
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let (listed, closes) = (Arc::clone(&listed), Arc::clone(&closes));
            std::thread::spawn(move || answer(stream, phase, &listed, &closes));
        }
    })
}

fn answer(
    mut stream: UnixStream,
    phase: wire::Phase,
    listed: &Mutex<Vec<wire::BackingSummary>>,
    closes: &Mutex<Vec<wire::Close>>,
) {
    let mut header = [0u8; 4];
    if stream.read_exact(&mut header).is_err() {
        return;
    }
    let mut body = vec![0u8; frame_length(header).unwrap()];
    stream.read_exact(&mut body).unwrap();
    let request = wire::Request::decode(body.as_slice()).unwrap();
    let answer = match request.request.unwrap() {
        wire::request::Request::Hello(_) => wire::answer::Answer::Hello(wire::Status {
            pid: 7,
            start_time: 1,
            phase: phase as i32,
            ..wire::Status::default()
        }),
        wire::request::Request::List(_) => wire::answer::Answer::Listed(wire::Listed {
            backings: listed.lock().clone(),
        }),
        wire::request::Request::Close(close) => {
            closes.lock().push(close);
            wire::answer::Answer::Closed(wire::Closed {})
        }
        wire::request::Request::HeldManifests(update) => {
            wire::answer::Answer::HeldAt(update.at.unwrap_or_default())
        }
        other => panic!("an unexpected request {other:?}"),
    };
    let frame = encode_frame(&wire::Answer {
        version: Some(ContractVersion::REMOTE.into()),
        answer: Some(answer),
    })
    .unwrap();
    let _ = stream.write_all(&frame);
}

fn summary(
    sandbox: agentrun_identity::SandboxId,
    execution: u64,
    ended: bool,
) -> wire::BackingSummary {
    wire::BackingSummary {
        kind: wire::BackingKind::Memory as i32,
        sandbox: sandbox.to_string(),
        execution,
        incarnation: "control-1".to_owned(),
        backing: 3,
        ended,
        devices: Vec::new(),
        end_reason: if ended { "its device failed" } else { "" }.to_owned(),
    }
}

/// Every device holds two requests.
#[derive(Debug)]
struct Busy;

impl InFlight for Busy {
    fn read(&mut self, _device: DeviceKey) -> Option<u64> {
        Some(2)
    }

    fn keep_only(&mut self, _kept: &HashMap<DeviceKey, Option<u64>>) {}
}

/// A device that holds requests and whose count does not move for its limit ends the run that
/// reads through it with `backing_lost`; another run on a device that answers goes on.
#[test]
fn a_device_that_holds_requests_and_answers_none_ends_its_run() {
    let node = Node::new();
    let stuck = node.create();
    let answering = node.create();
    let generation = |sandbox| node.engine().get(sandbox).unwrap().generation().0;
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let closes = Arc::new(Mutex::new(Vec::new()));
    let on = |sandbox, device_id, answered| {
        let mut summary = summary(sandbox, generation(sandbox), false);
        summary.devices = vec![wire::DeviceProgress {
            device_id,
            disk_sequence: u64::from(device_id) + 100,
            answered,
        }];
        summary
    };
    let settings = KeeperSettings {
        worker_stall: Duration::from_secs(120),
        guest_read_deadline: Duration::from_secs(30),
    };
    let start = tokio::time::Instant::now();
    let socket = dir.path().join("r.sock");
    let listed = Arc::new(Mutex::new(vec![on(stuck, 5, 3), on(answering, 6, 1)]));
    let _server = serve_list(
        socket.clone(),
        wire::Phase::Serving,
        Arc::clone(&listed),
        Arc::clone(&closes),
    );
    let stuck_generation = generation(stuck);
    let mut keepers =
        BackingKeepers::reading(RemoteChannel::new(&socket), settings, Box::new(Busy));
    assert!(keepers.pass(node.engine(), start).ended.is_empty());
    // The answering device has moved on by the limit; the stuck one has not.
    *listed.lock() = vec![on(stuck, 5, 3), on(answering, 6, 40)];
    let report = keepers.pass(node.engine(), start + Duration::from_secs(60));
    assert_eq!(
        report.ended,
        vec![(stuck, stuck_generation, EndReason::Hung)]
    );
    assert_eq!(report.oldest_unanswered, Duration::from_secs(60));
    assert_eq!(
        node.engine().get(stuck).unwrap().end_reason(),
        Some("backing_lost")
    );
    assert_eq!(
        node.engine().get(answering).unwrap().state(),
        NodeState::Running
    );
}

#[test]
fn an_ended_backing_ends_its_run_and_an_unheld_one_is_closed() {
    let node = Node::new();
    let running = node.create();
    let generation = node.engine().get(running).unwrap().generation().0;
    let gone = sandbox();
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve(
        socket.clone(),
        wire::Phase::Serving,
        vec![summary(running, generation, true), summary(gone, 1, false)],
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    let report = keepers.pass(node.engine(), tokio::time::Instant::now());
    assert!(report.serving);
    assert_eq!(report.ended, vec![(running, generation, EndReason::Ended)]);
    assert_eq!(keepers.finish_closes(), [(BackingKind::Memory, gone, 1)]);
    let view = node.engine().get(running).unwrap();
    assert_eq!(view.state(), NodeState::Ended);
    assert_eq!(view.end_reason(), Some("backing_lost"));
    let closed = closes.lock().clone();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].sandbox, gone.to_string());
    assert_eq!(closed[0].backing, Some(3));
}

#[test]
fn a_restore_s_backings_are_held_before_its_row_runs() {
    let node = Node::new();
    let running = node.create();
    let generation = node.engine().get(running).unwrap().generation().0;
    // The restore of `restoring` laid out its run on served devices; its VM may run on them
    // while its row is not running yet. An earlier run of the same sandbox holds nothing.
    let restoring = sandbox();
    node.assembly.holding.lock().push((restoring, 2));
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve(
        socket.clone(),
        wire::Phase::Serving,
        vec![
            summary(running, generation, false),
            summary(restoring, 2, false),
            summary(restoring, 1, false),
        ],
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    let report = keepers.pass(node.engine(), tokio::time::Instant::now());
    assert!(report.serving);
    assert!(report.ended.is_empty());
    keepers.finish_closes();
    let closed = closes.lock().clone();
    assert_eq!(closed.len(), 1, "{closed:?}");
    assert_eq!(closed[0].sandbox, restoring.to_string());
    assert_eq!(closed[0].execution, 1);
    assert_eq!(
        node.engine().get(running).unwrap().state(),
        NodeState::Running
    );
    // Once the run gives its backings back, they are closed as no execution's.
    node.assembly.holding.lock().clear();
    keepers.pass(node.engine(), tokio::time::Instant::now());
    keepers.finish_closes();
    let closed = closes.lock().clone();
    assert_eq!(closed.len(), 3, "{closed:?}");
}

/// A control process that starts again knows no run until it took inventory: no backing is closed
/// before, whatever its rows say, and afterwards only the one whose row is gone.
#[test]
fn nothing_is_closed_before_the_inventory_ended() {
    let mut node = Node::new();
    let running = node.create();
    let generation = node.engine().get(running).unwrap().generation().0;
    let gone = sandbox();
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve(
        socket.clone(),
        wire::Phase::Serving,
        vec![summary(running, generation, false), summary(gone, 1, false)],
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    node.crash();
    let engine = node.open();
    for _ in 0..3 {
        let report = keepers.pass(&engine, tokio::time::Instant::now());
        assert!(report.serving);
        assert_eq!(report.closed, vec![]);
        assert_eq!(keepers.finish_closes(), vec![]);
    }
    assert!(closes.lock().is_empty());
    engine.start().unwrap();
    let report = keepers.pass(&engine, tokio::time::Instant::now());
    assert!(report.ended.is_empty());
    assert_eq!(keepers.finish_closes(), [(BackingKind::Memory, gone, 1)]);
    assert_eq!(closes.lock().len(), 1);
}

/// A guest whose backing the remote process knows no longer waits for its device for ever: its run
/// ends. One that gave its backings back is left to its VMM's exit.
#[test]
fn a_backing_the_remote_process_lists_no_longer_ends_the_run_that_stands_on_it() {
    let node = Node::new();
    let (standing, given_back) = (node.create(), node.create());
    let generation = |sandbox| node.engine().get(sandbox).unwrap().generation().0;
    node.assembly
        .holding
        .lock()
        .push((standing, generation(standing)));
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let both = [standing, given_back].map(|sandbox| summary(sandbox, generation(sandbox), false));
    let listed = Arc::new(Mutex::new(both.to_vec()));
    let _server = serve_list(
        socket.clone(),
        wire::Phase::Serving,
        Arc::clone(&listed),
        Arc::default(),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    let mut pass = || {
        keepers
            .pass(node.engine(), tokio::time::Instant::now())
            .ended
    };
    assert_eq!(pass(), vec![]);
    listed.lock().clear();
    let of_the_run = generation(standing);
    assert_eq!((pass(), pass()), (vec![], vec![]));
    assert_eq!(pass(), [(standing, of_the_run, EndReason::NotReopened)]);
    let view = node.engine().get(standing).unwrap();
    assert_eq!(view.end_reason(), Some("backing_lost"));
    let view = node.engine().get(given_back).unwrap();
    assert_eq!(view.state(), NodeState::Running);
}

/// A close that takes long holds up no judgement.
#[test]
fn a_run_is_judged_while_a_backing_left_over_is_still_closing() {
    let node = Node::new();
    let running = node.create();
    let generation = node.engine().get(running).unwrap().generation().0;
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let listed = Arc::new(Mutex::new(vec![
        summary(running, generation, false),
        summary(sandbox(), 1, false),
    ]));
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve_list(
        socket.clone(),
        wire::Phase::Serving,
        Arc::clone(&listed),
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    // The answer of the close waits for this lock; so would a pass that closes by itself.
    let held = closes.lock();
    assert_eq!(
        keepers
            .pass(node.engine(), tokio::time::Instant::now())
            .ended,
        vec![]
    );
    listed.lock()[0].ended = true;
    let report = keepers.pass(node.engine(), tokio::time::Instant::now());
    drop(held);
    assert_eq!(report.ended, vec![(running, generation, EndReason::Ended)]);
    assert_eq!(keepers.finish_closes().len(), 1);
    assert_eq!(closes.lock().len(), 1, "one round of closes runs at a time");
}

#[test]
fn a_remote_process_that_does_not_serve_has_nothing_judged() {
    let node = Node::new();
    let running = node.create();
    let generation = node.engine().get(running).unwrap().generation().0;
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve(
        socket.clone(),
        wire::Phase::Recovering,
        vec![summary(running, generation, true)],
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    let report = keepers.pass(node.engine(), tokio::time::Instant::now());
    assert!(!report.serving);
    assert!(report.ended.is_empty());
    assert_eq!(
        node.engine().get(running).unwrap().state(),
        NodeState::Running
    );
    assert!(closes.lock().is_empty());
    // A remote process that is down is not serving either.
    let mut down = BackingKeepers::new(
        RemoteChannel::new(dir.path().join("none.sock")),
        KeeperSettings::default(),
    );
    assert!(
        !down
            .pass(node.engine(), tokio::time::Instant::now())
            .serving
    );
}

#[test]
fn a_serving_remote_process_is_told_the_held_manifests_whole_once() {
    let node = Node::new();
    let dir = tempfile::Builder::new().prefix("kp").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    let closes = Arc::new(Mutex::new(Vec::new()));
    let _server = serve(
        socket.clone(),
        wire::Phase::Serving,
        Vec::new(),
        Arc::clone(&closes),
    );
    let mut keepers = BackingKeepers::new(RemoteChannel::new(&socket), KeeperSettings::default());
    let first = keepers.pass(node.engine(), tokio::time::Instant::now());
    assert_eq!(first.told_held, Some(0));
    // Told, with nothing learned since: the next pass tells nothing.
    let second = keepers.pass(node.engine(), tokio::time::Instant::now());
    assert_eq!(second.told_held, None);
    // It serves since the first pass: what failed before that one is tried again then.
    assert!(first.serves_again && !second.serves_again);
}
