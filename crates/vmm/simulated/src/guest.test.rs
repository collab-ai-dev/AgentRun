use std::io::Cursor;
use std::time::Duration;

use agentrun_guest_wire::operations::{
    HookPoint, HookReason, ReclaimStep, RunHookRequest, SetOnlineMemoryRequest,
    SetOnlineVcpusRequest,
};
use agentrun_guest_wire::{Hello, IdempotencyKey, Keepalive, ReclaimGuestRequest, RequestFrame};

use super::*;

fn connect(path: &Path, port: u32) -> (BufReader<UnixStream>, UnixStream) {
    let stream = UnixStream::connect(path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    writer
        .write_all(format!("CONNECT {port}\n").as_bytes())
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("OK "), "{line:?}");
    (reader, writer)
}

fn send(writer: &mut UnixStream, frame: &HostFrame) {
    writer.write_all(&encode_control(frame).unwrap()).unwrap();
}

fn recv(reader: &mut BufReader<UnixStream>) -> GuestFrame {
    let mut payload = Vec::new();
    read_frame(reader, &mut payload).unwrap();
    decode_control(&payload).unwrap()
}

fn hello(seed: Option<&str>) -> HostFrame {
    HostFrame::Hello(Hello {
        wire: GuestWireVersion::CURRENT,
        restore: seed.map(|id| RestoreSeed {
            machine_id: id.to_string(),
            wall_clock_unix_nanos: 1,
        }),
        reclaim_min_age_ms: None,
        trim_free_lists_secs: None,
        idle_reclaim: None,
    })
}

fn request(id: u64, request: AgentRequest) -> HostFrame {
    HostFrame::Request(RequestFrame {
        request_id: id,
        idempotency_key: IdempotencyKey::try_from(format!("request-{id}")).unwrap(),
        request,
    })
}

fn probe(id: u64) -> HostFrame {
    request(id, AgentRequest::Probe)
}

/// The hello's answer: `HelloAck`, then `Ready`.
fn greeted(reader: &mut BufReader<UnixStream>) -> Ready {
    assert!(matches!(recv(reader), GuestFrame::HelloAck(_)));
    match recv(reader) {
        GuestFrame::Ready(ready) => ready,
        other => panic!("{other:?}"),
    }
}

fn served(behavior: AgentBehavior) -> (tempfile::TempDir, PathBuf, Arc<SimulatedGuest>, Server) {
    let dir = tempfile::Builder::new().prefix("g").tempdir().unwrap();
    let path = dir.path().join("v.sock");
    let guest = SimulatedGuest::new(behavior, None);
    let server = Server::vsock(&path, Arc::clone(&guest), None).unwrap();
    (dir, path, guest, server)
}

#[test]
fn the_handshake_then_a_probe() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    send(&mut writer, &probe(1));
    match recv(&mut reader) {
        GuestFrame::Error(error) => {
            assert_eq!(error.request_id, Some(1));
            assert_eq!(error.error.code, AgentErrorCode::Conflict);
        }
        other => panic!("{other:?}"),
    }
    send(&mut writer, &hello(None));
    match recv(&mut reader) {
        GuestFrame::HelloAck(ack) => {
            assert_eq!(ack.wire, GuestWireVersion::CURRENT);
            assert_eq!(ack.agent, SIMULATED_AGENT);
        }
        other => panic!("{other:?}"),
    }
    match recv(&mut reader) {
        GuestFrame::Ready(ready) => assert_eq!(ready.restored, None),
        other => panic!("{other:?}"),
    }
    send(&mut writer, &HostFrame::Keepalive(Keepalive {}));
    send(&mut writer, &probe(2));
    assert_eq!(
        recv(&mut reader),
        GuestFrame::Response(Response {
            request_id: 2,
            response: AgentResponse::Alive
        })
    );
    assert_eq!(guest.hellos(), 1);
    server.stop();
}

#[test]
fn a_restore_seed_is_taken_once_per_seed() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    guest.set_running(true);
    for _ in 0..2 {
        let (mut reader, mut writer) = connect(&path, AGENT_PORT);
        send(&mut writer, &hello(Some("aaaa")));
        assert_eq!(greeted(&mut reader).restored.as_deref(), Some("aaaa"));
    }
    assert_eq!(guest.machine_id().as_deref(), Some("aaaa"));
    assert_eq!(guest.seeds_taken(), 1);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    send(&mut writer, &hello(Some("bbbb")));
    assert_eq!(greeted(&mut reader).restored.as_deref(), Some("bbbb"));
    assert_eq!(guest.machine_id().as_deref(), Some("bbbb"));
    assert_eq!(guest.seeds_taken(), 2);
    server.stop();
}

#[test]
fn another_major_is_answered_and_refused() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    send(
        &mut writer,
        &HostFrame::Hello(Hello {
            wire: GuestWireVersion { major: 2, minor: 0 },
            restore: None,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }),
    );
    assert!(matches!(recv(&mut reader), GuestFrame::HelloAck(_)));
    match recv(&mut reader) {
        GuestFrame::Error(error) => assert_eq!(error.error.code, AgentErrorCode::Unsupported),
        other => panic!("{other:?}"),
    }
    let mut payload = Vec::new();
    assert!(
        read_frame(&mut reader, &mut payload).is_err(),
        "the agent closes"
    );
    server.stop();
}

#[test]
fn a_stopped_guest_answers_once_it_runs() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    send(&mut writer, &hello(None));
    let mut payload = Vec::new();
    assert!(
        read_frame(&mut reader, &mut payload).is_err(),
        "no answer while stopped"
    );
    guest.set_running(true);
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    greeted(&mut reader);
    server.stop();
}

#[test]
fn an_agent_that_never_says_hello() {
    let (_dir, path, guest, server) = served(AgentBehavior::NeverHello);
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    send(&mut writer, &hello(None));
    let mut payload = Vec::new();
    assert!(read_frame(&mut reader, &mut payload).is_err());
    assert_eq!(guest.hellos(), 0);
    server.stop();
}

#[test]
fn the_lifecycle_requests_of_a_guest_with_no_workload() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    send(&mut writer, &hello(None));
    greeted(&mut reader);
    let mut answer = |id, asked| {
        send(&mut writer, &request(id, asked));
        match recv(&mut reader) {
            GuestFrame::Response(response) if response.request_id == id => Ok(response.response),
            GuestFrame::Error(error) if error.request_id == Some(id) => Err(error.error.code),
            other => panic!("{other:?}"),
        }
    };
    let reclaimed = answer(
        1,
        AgentRequest::ReclaimGuest(ReclaimGuestRequest {
            generation: 1,
            steps: vec![ReclaimStep::Sync, ReclaimStep::DropCaches],
            step_budget_ms: 1000,
            trim_round: None,
        }),
    );
    let Ok(AgentResponse::GuestReclaimed(reclaimed)) = reclaimed else {
        panic!("{reclaimed:?}");
    };
    assert_eq!(reclaimed.steps.len(), 2);
    let ran = answer(
        2,
        AgentRequest::RunHook(RunHookRequest {
            point: HookPoint::BeforeCheckpoint,
            reason: HookReason::Checkpoint,
            wait_ms: 10,
        }),
    );
    assert!(matches!(ran, Ok(AgentResponse::HookRan(ref ran)) if ran.outcome == HookOutcome::None));
    let vcpus = answer(
        3,
        AgentRequest::SetOnlineVcpus(SetOnlineVcpusRequest { count: 2 }),
    );
    assert!(matches!(vcpus, Ok(AgentResponse::OnlineVcpusSet(ref set)) if set.online == 2));
    let memory = answer(
        4,
        AgentRequest::SetOnlineMemory(SetOnlineMemoryRequest { plugged_mib: 512 }),
    );
    assert!(
        matches!(memory, Ok(AgentResponse::OnlineMemorySet(ref set)) if set.plugged_mib == 512)
    );
    assert_eq!(
        (guest.online_vcpus(), guest.plugged_mib()),
        (Some(2), Some(512))
    );
    assert_eq!(
        answer(5, AgentRequest::GetMetrics),
        Err(AgentErrorCode::Unsupported)
    );
    server.stop();
}

#[test]
fn a_forward_is_refused_and_another_port_closes() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, FORWARD_PORT);
    writer.write_all(b"FORWARD 8080\n").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "ERR guest_port_refused\n");
    let (mut reader, mut writer) = connect(&path, FORWARD_PORT);
    writer.write_all(b"FORWARD 0\n").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "ERR invalid_prelude\n");

    let mut stream = UnixStream::connect(&path).unwrap();
    stream.write_all(b"CONNECT 9999\n").unwrap();
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty());
    server.stop();
}

#[test]
fn stopping_the_server_ends_its_connections() {
    let (_dir, path, guest, server) = served(AgentBehavior::Answers);
    let (mut reader, _writer) = connect(&path, AGENT_PORT);
    server.stop();
    guest.end();
    let mut payload = Vec::new();
    assert!(read_frame(&mut reader, &mut payload).is_err());
    // A second stop does nothing.
    server.stop();
}

#[test]
fn a_prelude_is_one_short_line() {
    let mut long = Cursor::new(vec![b'a'; 100]);
    assert_eq!(read_line(&mut long, 64).unwrap(), None);
    let mut ok = Cursor::new(b"CONNECT 1024\nrest".to_vec());
    assert_eq!(
        read_line(&mut ok, 32).unwrap().as_deref(),
        Some(&b"CONNECT 1024\n"[..])
    );
    let mut cut = Cursor::new(b"CONNECT".to_vec());
    assert_eq!(read_line(&mut cut, 32).unwrap(), None);
}

/// A workload that echoes every byte back, uppercased, so the test sees it ran.
#[derive(Debug)]
struct Echo;

impl GuestWorkload for Echo {
    fn serve_agent(&self, _vm: BackendId, stream: UnixStream) {
        std::thread::spawn(move || {
            let mut reader = stream.try_clone().unwrap();
            let mut writer = stream;
            let mut chunk = [0u8; 256];
            while let Ok(read) = reader.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                let upper: Vec<u8> = chunk[..read].to_ascii_uppercase();
                if writer.write_all(&upper).is_err() {
                    break;
                }
            }
        });
    }
}

#[test]
fn a_workload_serves_the_agent_port_only_while_the_vcpus_run() {
    let dir = tempfile::Builder::new().prefix("g").tempdir().unwrap();
    let path = dir.path().join("v.sock");
    let guest = SimulatedGuest::new(AgentBehavior::Answers, None);
    let vm = BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 1).unwrap();
    let workload: Arc<dyn GuestWorkload> = Arc::new(Echo);
    let server = Server::vsock(&path, Arc::clone(&guest), Some((workload, vm))).unwrap();
    guest.set_running(true);
    let (mut reader, mut writer) = connect(&path, AGENT_PORT);
    writer.write_all(b"hello\n").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "HELLO\n");

    // A stopped guest answers nothing until its vCPUs run again.
    guest.set_running(false);
    writer.write_all(b"again\n").unwrap();
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut held = String::new();
    assert!(reader.read_line(&mut held).is_err(), "{held:?}");
    guest.set_running(true);
    reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut late = String::new();
    reader.read_line(&mut late).unwrap();
    assert_eq!(format!("{held}{late}"), "AGAIN\n");

    // The VM's end ends the connection.
    server.stop();
    let mut rest = String::new();
    assert_eq!(reader.read_line(&mut rest).unwrap_or(0), 0);
}

/// A workload that serves forwards: it accepts each prelude and names the port it asked for.
#[derive(Debug)]
struct Ports;

impl GuestWorkload for Ports {
    fn serve_agent(&self, _vm: BackendId, _stream: UnixStream) {}

    fn serve_forward(&self, _vm: BackendId, stream: UnixStream) -> bool {
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            let prelude = ForwardPrelude::parse(&line).unwrap();
            writer
                .write_all(ForwardReply::Ok.line().as_bytes())
                .unwrap();
            writer
                .write_all(format!("port {}\n", prelude.port).as_bytes())
                .unwrap();
        });
        true
    }
}

#[test]
fn a_workload_that_serves_forwards_takes_them_and_another_refuses_every_port() {
    let dir = tempfile::Builder::new().prefix("g").tempdir().unwrap();
    let vm = BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 1).unwrap();
    let forward = |workload: Arc<dyn GuestWorkload>, name: &str| {
        let path = dir.path().join(name);
        let guest = SimulatedGuest::new(AgentBehavior::Answers, None);
        let server = Server::vsock(&path, Arc::clone(&guest), Some((workload, vm))).unwrap();
        guest.set_running(true);
        let (mut reader, mut writer) = connect(&path, FORWARD_PORT);
        writer.write_all(b"FORWARD 49983 100\n").unwrap();
        let mut answer = String::new();
        while reader.read_line(&mut answer).unwrap_or(0) > 0 {}
        server.stop();
        answer
    };
    assert_eq!(forward(Arc::new(Ports), "p.sock"), "OK\nport 49983\n");
    assert_eq!(
        forward(Arc::new(Echo), "e.sock"),
        "ERR guest_port_refused\n"
    );
}

/// A forward workload that reads its request to the host's end of the stream, then answers what
/// it read, uppercased; it reports what its write after the answer met, once told to write.
#[derive(Debug)]
struct UntilEnd {
    read_end: std::sync::mpsc::Sender<()>,
    write_again: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    wrote_again: std::sync::mpsc::Sender<io::Result<()>>,
}

impl GuestWorkload for UntilEnd {
    fn serve_agent(&self, _vm: BackendId, _stream: UnixStream) {}

    fn serve_forward(&self, _vm: BackendId, stream: UnixStream) -> bool {
        let read_end = self.read_end.clone();
        let write_again = self.write_again.lock().take();
        let wrote_again = self.wrote_again.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut line = Vec::new();
            reader.read_until(b'\n', &mut line).unwrap();
            ForwardPrelude::parse(&line).unwrap();
            writer
                .write_all(ForwardReply::Ok.line().as_bytes())
                .unwrap();
            let mut request = Vec::new();
            reader.read_to_end(&mut request).unwrap();
            let _ = read_end.send(());
            writer.write_all(&request.to_ascii_uppercase()).unwrap();
            if let Some(write_again) = write_again {
                let _ = write_again.recv();
                let _ = wrote_again.send(writer.write_all(b"late"));
            }
        });
        true
    }
}

/// A server whose guest runs `UntilEnd`, and the ends of its channels.
struct UntilEndServer {
    guest: Arc<SimulatedGuest>,
    server: Server,
    /// Told once the workload read its request's end.
    ended: std::sync::mpsc::Receiver<()>,
    /// Tells the workload to write after its answer.
    again: std::sync::mpsc::Sender<()>,
    /// What that write met.
    wrote: std::sync::mpsc::Receiver<io::Result<()>>,
}

fn until_end(dir: &Path, hold: bool) -> UntilEndServer {
    let vm = BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 1).unwrap();
    let (read_end, ended) = std::sync::mpsc::channel();
    let (again, write_again) = std::sync::mpsc::channel();
    let (wrote_again, wrote) = std::sync::mpsc::channel();
    let workload: Arc<dyn GuestWorkload> = Arc::new(UntilEnd {
        read_end,
        write_again: Mutex::new(hold.then_some(write_again)),
        wrote_again,
    });
    let guest = SimulatedGuest::new(AgentBehavior::Answers, None);
    let server = Server::vsock(
        &dir.join("h.sock"),
        Arc::clone(&guest),
        Some((workload, vm)),
    )
    .unwrap();
    guest.set_running(true);
    UntilEndServer {
        guest,
        server,
        ended,
        again,
        wrote,
    }
}

#[test]
fn a_host_half_close_reaches_the_workload_which_still_answers() {
    let dir = tempfile::Builder::new().prefix("g").tempdir().unwrap();
    let serving = until_end(dir.path(), false);
    let (mut reader, mut writer) = connect(&dir.path().join("h.sock"), FORWARD_PORT);
    writer.write_all(b"FORWARD 8080 100\nping").unwrap();
    // The host's half-close: the workload reads the end of its request and answers.
    writer.shutdown(std::net::Shutdown::Write).unwrap();
    serving.ended.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut answer = String::new();
    reader.read_to_string(&mut answer).unwrap();
    assert_eq!(answer, "OK\nPING");
    serving.server.stop();
}

#[test]
fn the_server_stop_ends_a_half_closed_connection_the_workload_holds() {
    let dir = tempfile::Builder::new().prefix("g").tempdir().unwrap();
    let serving = until_end(dir.path(), true);
    let (mut reader, mut writer) = connect(&dir.path().join("h.sock"), FORWARD_PORT);
    writer.write_all(b"FORWARD 8080 100\nping").unwrap();
    writer.shutdown(std::net::Shutdown::Write).unwrap();
    serving.ended.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line, "OK\n");
    // The workload still holds its end, answered and silent: the VM's end ends the connection
    // with no move of the workload's, so a write it makes then finds its peer gone.
    serving.server.stop();
    serving.guest.end();
    std::thread::sleep(Duration::from_millis(500));
    serving.again.send(()).unwrap();
    let late = serving.wrote.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(late.is_err(), "the connection outlived the server's stop");
}
