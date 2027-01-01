//! One connection against an agent that the test plays: credit both ways, what a slow caller may
//! hold up, what a request leaves that nobody waits for, and the connection's end.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_guest_client::{
    DownloadEvent, Error, GuestSession, OpenedStream, ProcessEvent, ProcessStream, SessionConfig,
    StreamEnd,
};
use agentrun_guest_wire::agent::v1::output_credit::Process as Credited;
use agentrun_guest_wire::agent::v1::{
    self as pb, ExecutionCredit, FileCredit, FileOutput, ResponseData, guest_envelope,
    host_envelope::Payload,
};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, AttachRequest, AttachResponse, CreateSessionRequest,
    CreateSessionResponse, DetachedFrame, DownloadOpened, DownloadTransfer, ExecAccepted,
    ExecResult, ExitFrame, GuestFrame, HostFrame, InputRefusedFrame, OpenTransferRequest,
    OutputStream, ProcessKind, ResizePtyPayload, ResizePtyRequest, SessionKind, TransferCommit,
    TransferDirection, TransferEndedFrame, TransferResult, UploadOpened, UploadTransfer,
};
use agentrun_guest_wire::{AgentErrorCode, GuestWireVersion, decode_control_json};
use bytes::Bytes;
use support::{Agent, connected, connected_with, exec, key, soon, window_of};
use tokio::time::timeout;

const WINDOW: u64 = 1000;

fn small() -> SessionConfig {
    SessionConfig {
        output_window: WINDOW,
        output_bytes: WINDOW as usize,
        max_answer_bytes: 100,
        ..SessionConfig::default()
    }
}

async fn small_session() -> (GuestSession, Agent) {
    connected_with(small(), GuestWireVersion::CURRENT, 1 << 20).await
}

fn accepted(execution_id: u64, input_credit: u64) -> AgentResponse {
    AgentResponse::ExecAccepted(ExecAccepted {
        started: true,
        execution_id,
        input_credit: Some(input_credit),
    })
}

/// Starts execution `id`, whose agent has room for `input_credit` bytes of input.
async fn started(
    session: &GuestSession,
    agent: &mut Agent,
    id: u64,
    input_credit: u64,
) -> ProcessStream {
    let asked = session.execute(key(&format!("exec-{id}")), exec(), soon());
    let answered = async {
        let request = agent.request().await;
        agent
            .answer(request.request_id, accepted(id, input_credit))
            .await;
    };
    let (answer, ()) = tokio::join!(asked, answered);
    answer.unwrap().1.unwrap()
}

fn exit(execution_id: u64) -> GuestFrame {
    GuestFrame::Exit(ExitFrame {
        result: ExecResult {
            execution_id,
            exit_code: 0,
            setup_error: None,
            oom_killed: None,
            sentry_end: None,
            cpu_time_us: None,
        },
    })
}

fn upload() -> AgentRequest {
    AgentRequest::OpenTransfer(OpenTransferRequest {
        path: "/tmp/f".into(),
        direction: TransferDirection::Upload(UploadTransfer {
            commit: TransferCommit::Atomic,
            create: None,
            truncate: None,
            mode: None,
        }),
        digest: None,
    })
}

fn download(window: u64) -> AgentRequest {
    AgentRequest::OpenTransfer(OpenTransferRequest {
        path: "/tmp/f".into(),
        direction: TransferDirection::Download(DownloadTransfer {
            offset: None,
            length: None,
            window,
        }),
        digest: None,
    })
}

/// Asks `request` and lets the agent answer `response`.
async fn answered(
    session: &GuestSession,
    agent: &mut Agent,
    request: AgentRequest,
    response: AgentResponse,
) -> Option<OpenedStream> {
    let asked = session.request(key("asked"), request, soon());
    let answer = async {
        let request = agent.request().await;
        agent.answer(request.request_id, response).await;
    };
    tokio::join!(asked, answer).0.unwrap().stream
}

/// The next input frame: its offset, its bytes and whether it ends the input.
async fn input(agent: &mut Agent) -> (u64, usize, bool) {
    match agent.next().await.unwrap() {
        Payload::ExecutionInput(input) => (input.offset, input.data.len(), input.eof),
        other => panic!("{other:?}"),
    }
}

/// The credits that the client gave: the process, the stream and the offset, in any order.
async fn credits(agent: &mut Agent, count: usize) -> Vec<(Credited, i32, u64)> {
    let mut credits = Vec::new();
    while credits.len() < count {
        match agent.next().await.unwrap() {
            Payload::OutputCredit(credit) => {
                credits.push((credit.process.unwrap(), credit.stream, credit.up_to));
            }
            other => panic!("{other:?}"),
        }
    }
    credits.sort_by_key(|credit| credit.1);
    credits
}

/// Nothing comes from the client for a moment.
async fn quiet(agent: &mut Agent) {
    let next = timeout(Duration::from_millis(50), agent.next()).await;
    assert!(next.is_err(), "{next:?}");
}

#[tokio::test]
async fn input_goes_as_far_as_the_agent_has_room() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 10).await;
    let mut stdin = stream.take_input().unwrap();
    assert!(stream.take_input().is_none(), "a process has one input");
    let sent = tokio::spawn(async move {
        stdin.send(Bytes::from(vec![1; 25]), true).await.unwrap();
        stdin.offset()
    });
    assert_eq!(input(&mut agent).await, (0, 10, false));
    quiet(&mut agent).await;
    for up_to in [20, 100] {
        agent
            .stream(guest_envelope::Payload::ExecutionCredit(ExecutionCredit {
                execution_id: 1,
                up_to,
            }))
            .await;
        match up_to {
            20 => assert_eq!(input(&mut agent).await, (10, 10, false)),
            _ => assert_eq!(input(&mut agent).await, (20, 5, true)),
        }
    }
    assert_eq!(sent.await.unwrap(), 25);
}

#[tokio::test]
async fn the_end_of_an_input_needs_no_room() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 0).await;
    let mut stdin = stream.take_input().unwrap();
    stdin.send(Bytes::new(), true).await.unwrap();
    assert_eq!(input(&mut agent).await, (0, 0, true));
}

#[tokio::test]
async fn a_process_that_reads_no_more_ends_a_waiting_send_and_not_the_stream() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 4).await;
    let mut stdin = stream.take_input().unwrap();
    let send = stdin.send(Bytes::from(vec![1; 9]), false);
    let refuse = async {
        assert_eq!(input(&mut agent).await, (0, 4, false));
        agent
            .send(&GuestFrame::InputRefused(InputRefusedFrame {
                execution_id: 1,
                accepted: 0,
                ended: Some(true),
            }))
            .await;
    };
    let (sent, ()) = tokio::join!(send, refuse);
    let error = sent.unwrap_err();
    assert!(
        matches!(error, Error::InputEnded { sent: 4, .. }),
        "{error:?}"
    );
    // Its end is no error: there is nobody to tell.
    stdin.send(Bytes::new(), true).await.unwrap();
    agent.stdout(1, 0, b"still here").await;
    assert!(matches!(
        stream.next().await,
        Some(ProcessEvent::Output { offset: 0, .. })
    ));
}

#[tokio::test]
async fn a_stream_that_nobody_reads_holds_its_own_window_and_nothing_else() {
    let (session, mut agent) = small_session().await;
    let mut slow = started(&session, &mut agent, 1, 0).await;
    let mut quick = started(&session, &mut agent, 2, 0).await;
    agent.stdout(1, 0, &[1; WINDOW as usize]).await;
    for at in 0..10 {
        agent.stdout(2, at * 100, &[2; 100]).await;
    }
    agent.send(&exit(2)).await;
    let mut got = 0;
    while let Some(event) = quick.next().await {
        if let ProcessEvent::Output { data, .. } = event {
            got += data.len();
        }
    }
    assert_eq!((got, quick.end()), (1000, Some(StreamEnd::Exited)));
    // Taking what waited gives the agent room again.
    let Some(ProcessEvent::Output { data, .. }) = slow.next().await else {
        panic!("output");
    };
    assert_eq!(data.len(), WINDOW as usize);
    let credits = credits(&mut agent, 2).await;
    let stdout = pb::OutputStream::Stdout as i32;
    assert!(
        credits.contains(&(Credited::ExecutionId(1), stdout, 2 * WINDOW)),
        "{credits:?}"
    );
}

#[tokio::test]
async fn a_process_asks_for_the_session_s_window_where_the_request_names_none() {
    let (session, mut agent) = small_session().await;
    let attach = |exit_only, output_window| {
        AgentRequest::Attach(AttachRequest {
            kind: ProcessKind::Execution,
            id: 7,
            output: None,
            output_window,
            exit_only,
        })
    };
    for (request, window) in [
        (AgentRequest::Execute(exec()), Some(WINDOW)),
        (attach(None, None), Some(WINDOW)),
        (attach(None, Some(5)), Some(5)),
        (attach(Some(true), None), None),
    ] {
        let asked = session.request(key("w"), request, soon());
        let answer = async {
            let request = agent.request().await;
            assert_eq!(window_of(&request.request), window);
            agent
                .refuse(Some(request.request_id), AgentErrorCode::NotFound)
                .await;
        };
        let (answer, ()) = tokio::join!(asked, answer);
        assert_eq!(
            answer.unwrap_err().refusal().unwrap().code,
            AgentErrorCode::NotFound
        );
    }
}

#[tokio::test]
async fn an_agent_without_credit_is_asked_for_none_and_a_slow_reader_falls_behind() {
    let wire = GuestWireVersion { major: 1, minor: 7 };
    let (session, mut agent) = connected_with(small(), wire, 1 << 20).await;
    let asked = session.execute(key("e"), exec(), soon());
    let answer = async {
        let request = agent.request().await;
        assert_eq!(window_of(&request.request), None);
        agent
            .answer(
                request.request_id,
                AgentResponse::ExecAccepted(ExecAccepted {
                    started: true,
                    execution_id: 1,
                    input_credit: None,
                }),
            )
            .await;
    };
    let mut stream = tokio::join!(asked, answer).0.unwrap().1.unwrap();
    // Its input has no bound but the queue's.
    let mut stdin = stream.take_input().unwrap();
    stdin.send(Bytes::from(vec![1; 5000]), false).await.unwrap();
    assert_eq!(input(&mut agent).await, (0, 5000, false));
    for at in 0..3 {
        agent.stdout(1, at * 600, &[1; 600]).await;
    }
    let first = stream.next().await;
    assert!(matches!(first, Some(ProcessEvent::Output { .. })));
    while stream.next().await.is_some() {}
    assert_eq!(stream.end(), Some(StreamEnd::Behind));
    assert!(session.closed_reason().is_none());
}

#[tokio::test]
async fn output_past_the_credit_ends_the_connection() {
    let (session, mut agent) = small_session().await;
    let mut stream = started(&session, &mut agent, 1, 0).await;
    agent.stdout(1, 0, &[1; WINDOW as usize + 1]).await;
    let reason = session.closed().await;
    assert!(reason.contains("past its credit"), "{reason}");
    assert!(stream.next().await.is_none());
    assert_eq!(stream.end(), Some(StreamEnd::Closed(reason)));
}

#[tokio::test]
async fn a_dropped_stream_lets_its_process_run_on() {
    let (session, mut agent) = small_session().await;
    let stream = started(&session, &mut agent, 1, 0).await;
    drop(stream);
    let of = |stream: pb::OutputStream| (Credited::ExecutionId(1), stream as i32, u64::MAX);
    assert_eq!(
        credits(&mut agent, 2).await,
        [of(pb::OutputStream::Stdout), of(pb::OutputStream::Stderr)]
    );
    // What it writes from now on is dropped and ends nothing.
    agent.stdout(1, 0, &[1; 5000]).await;
    agent.send(&exit(1)).await;
    let mut other = started(&session, &mut agent, 2, 0).await;
    agent.stdout(2, 0, b"on").await;
    assert!(other.next().await.is_some());
}

#[tokio::test]
async fn what_an_abandoned_request_opened_is_given_back() {
    let (session, mut agent) = small_session().await;
    let abandon = async |request: AgentRequest| {
        let given_up = timeout(
            Duration::from_millis(20),
            session.request(key("a"), request, soon()),
        );
        assert!(given_up.await.is_err());
    };
    abandon(upload()).await;
    let id = agent.request().await.request_id;
    let opened = UploadOpened {
        transfer_id: 5,
        offset: 0,
        credit: 10,
    };
    agent.answer(id, AgentResponse::UploadOpened(opened)).await;
    let HostFrame::EndTransfer(end) = agent.control().await else {
        panic!("the end of a transfer");
    };
    assert_eq!(end.transfer_id, 5);

    abandon(AgentRequest::Execute(exec())).await;
    let id = agent.request().await.request_id;
    agent.answer(id, accepted(6, 10)).await;
    let credits = credits(&mut agent, 2).await;
    assert!(
        credits
            .iter()
            .all(|credit| credit.0 == Credited::ExecutionId(6) && credit.2 == u64::MAX),
        "{credits:?}"
    );
}

#[tokio::test]
async fn a_dropped_transfer_is_given_up_and_a_whole_one_is_not() {
    let (session, mut agent) = connected().await;
    let opened = |transfer_id| {
        AgentResponse::UploadOpened(UploadOpened {
            transfer_id,
            offset: 0,
            credit: 100,
        })
    };
    let ended = |transfer_id| {
        GuestFrame::TransferEnded(TransferEndedFrame {
            transfer_id,
            result: TransferResult {
                bytes: 3,
                sha256: None,
            },
        })
    };
    let stream = answered(&session, &mut agent, upload(), opened(1)).await;
    let Some(OpenedStream::Upload(mut half)) = stream else {
        panic!("an upload");
    };
    half.send(Bytes::from_static(b"abc"), false).await.unwrap();
    drop(half);
    // The agent passes over bytes of a transfer that it let go of, so either comes first.
    let mut given_up = None;
    for _ in 0..2 {
        match agent.next().await.unwrap() {
            Payload::FileInput(input) => assert_eq!(input.transfer_id, 1),
            Payload::ControlJson(json) => match decode_control_json(&json).unwrap() {
                HostFrame::EndTransfer(end) => given_up = Some(end.transfer_id),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(given_up, Some(1));
    // A late frame about it changes nothing.
    agent
        .stream(guest_envelope::Payload::FileCredit(FileCredit {
            transfer_id: 1,
            up_to: 1000,
        }))
        .await;

    let stream = answered(&session, &mut agent, upload(), opened(2)).await;
    let Some(OpenedStream::Upload(mut whole)) = stream else {
        panic!("an upload");
    };
    whole.send(Bytes::from_static(b"abc"), true).await.unwrap();
    assert!(matches!(agent.next().await, Some(Payload::FileInput(_))));
    agent.send(&ended(2)).await;
    assert_eq!(whole.finish().await.unwrap().bytes, 3);
    quiet(&mut agent).await;
}

#[tokio::test]
async fn a_download_moves_within_the_credit_and_past_it_ends_the_connection() {
    let (session, mut agent) = connected().await;
    let opened = AgentResponse::DownloadOpened(DownloadOpened {
        transfer_id: 3,
        offset: 0,
        size: 1000,
    });
    let stream = answered(&session, &mut agent, download(100), opened).await;
    let Some(OpenedStream::Download(mut file)) = stream else {
        panic!("a download");
    };
    let output = |offset, len| {
        guest_envelope::Payload::FileOutput(FileOutput {
            transfer_id: 3,
            data: Bytes::from(vec![1; len]),
            offset,
        })
    };
    agent.stream(output(0, 100)).await;
    let DownloadEvent::Data { offset, data } = file.next().await.unwrap() else {
        panic!("bytes");
    };
    assert_eq!((offset, data.len(), file.offset()), (0, 100, 100));
    let Some(Payload::FileCredit(credit)) = agent.next().await else {
        panic!("credit");
    };
    assert_eq!((credit.transfer_id, credit.up_to), (3, 200));
    agent.stream(output(100, 101)).await;
    let error = file.next().await.unwrap_err();
    assert!(matches!(error, Error::Closed { .. }), "{error:?}");
    assert!(session.closed().await.contains("past its credit"));
}

#[tokio::test]
async fn a_kill_goes_ahead_of_the_bytes_that_wait() {
    let (session, mut agent) =
        connected_with(SessionConfig::default(), GuestWireVersion::CURRENT, 4096).await;
    let mut stream = started(&session, &mut agent, 1, u64::MAX).await;
    let mut stdin = stream.take_input().unwrap();
    let full = timeout(Duration::from_millis(50), async {
        loop {
            stdin
                .send(Bytes::from(vec![1; 200 << 10]), false)
                .await
                .unwrap();
        }
    });
    assert!(full.await.is_err(), "the agent reads nothing");
    stream.kill(None);
    assert_eq!(input(&mut agent).await.0, 0);
    assert!(matches!(agent.control().await, HostFrame::KillExecution(_)));
}

#[tokio::test]
async fn a_session_is_resized_behind_its_input() {
    let (session, mut agent) = connected().await;
    let create = AgentRequest::CreateSession(CreateSessionRequest {
        argv: vec!["bash".into()],
        columns: None,
        cwd: None,
        env: None,
        kind: SessionKind::Pty,
        rows: None,
        run_as: None,
        confinement: None,
        output_window: None,
    });
    let created = AgentResponse::SessionCreated(CreateSessionResponse {
        kind: SessionKind::Pty,
        session_id: 9,
        input_credit: Some(1 << 20),
    });
    let stream = answered(&session, &mut agent, create, created).await;
    let Some(OpenedStream::Process(mut stream)) = stream else {
        panic!("a process");
    };
    assert_eq!((stream.kind(), stream.id()), (ProcessKind::Session, 9));
    let mut keys = stream.take_input().unwrap();
    keys.send(Bytes::from_static(b"vi\n"), false).await.unwrap();
    let resize = AgentRequest::ResizePty(ResizePtyPayload {
        session_id: 9,
        request: ResizePtyRequest {
            columns: 100,
            rows: 30,
        },
    });
    let asked = session.request(key("r"), resize, soon());
    let answer = async {
        let Some(Payload::SessionInput(typed)) = agent.next().await else {
            panic!("the keys come first");
        };
        let request = agent.request().await;
        agent
            .answer(typed.request_id, AgentResponse::SessionInputAccepted)
            .await;
        agent
            .answer(request.request_id, AgentResponse::PtyResized)
            .await;
    };
    tokio::join!(asked, answer).0.unwrap();
    // A session that ended refuses the next keys, which its input hears.
    keys.send(Bytes::from_static(b"q"), false).await.unwrap();
    let Some(Payload::SessionInput(typed)) = agent.next().await else {
        panic!("the next keys");
    };
    assert_eq!(typed.offset, 3);
    agent
        .refuse(Some(typed.request_id), AgentErrorCode::Conflict)
        .await;
    session_hears(&mut keys).await;
}

/// The input learns that nothing reads it.
async fn session_hears(keys: &mut agentrun_guest_client::ProcessInput) {
    for _ in 0..100 {
        match keys.send(Bytes::from_static(b"x"), false).await {
            Ok(()) => tokio::time::sleep(Duration::from_millis(5)).await,
            Err(Error::InputEnded { .. }) => return,
            Err(error) => panic!("{error:?}"),
        }
    }
    panic!("the input never heard its end");
}

#[tokio::test]
async fn a_process_that_another_client_took_ends_its_stream_as_detached() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 0).await;
    agent.stdout(1, 0, b"before").await;
    agent
        .send(&GuestFrame::Detached(DetachedFrame {
            kind: ProcessKind::Execution,
            id: 1,
        }))
        .await;
    assert!(matches!(
        stream.next().await,
        Some(ProcessEvent::Output { .. })
    ));
    assert!(stream.next().await.is_none());
    assert_eq!(stream.end(), Some(StreamEnd::Detached));

    // An attach on the same connection takes it from the stream before, too.
    let mut stream = started(&session, &mut agent, 2, 0).await;
    let attach = AgentRequest::Attach(AttachRequest {
        kind: ProcessKind::Execution,
        id: 2,
        output: None,
        output_window: None,
        exit_only: None,
    });
    let attached = AgentResponse::Attached(AttachResponse {
        kind: ProcessKind::Execution,
        id: 2,
        output: Vec::new(),
        input_offset: 40,
        exit_code: None,
        input_credit: Some(100),
    });
    let again = answered(&session, &mut agent, attach, attached).await;
    let Some(OpenedStream::Process(mut again)) = again else {
        panic!("a process");
    };
    assert!(stream.next().await.is_none());
    assert_eq!(stream.end(), Some(StreamEnd::Detached));
    assert_eq!(again.take_input().unwrap().offset(), 40);
    agent.stdout(2, 0, b"after").await;
    assert!(again.next().await.is_some());
}

#[tokio::test]
async fn a_start_under_a_running_command_s_name_opens_no_stream() {
    let (session, mut agent) = connected().await;
    let asked = session.execute(key("named"), exec(), soon());
    let answer = async {
        let request = agent.request().await;
        let running = ExecAccepted {
            started: false,
            execution_id: 4,
            input_credit: None,
        };
        agent
            .answer(request.request_id, AgentResponse::ExecAccepted(running))
            .await;
    };
    let (accepted, stream) = tokio::join!(asked, answer).0.unwrap();
    assert_eq!((accepted.execution_id, stream.is_none()), (4, true));
}

#[tokio::test]
async fn a_refusal_of_no_request_ends_the_connection_only_where_a_frame_was_not_understood() {
    let (session, mut agent) = connected().await;
    for code in [
        AgentErrorCode::NotFound,
        AgentErrorCode::Conflict,
        AgentErrorCode::ResourceExhausted,
    ] {
        agent.refuse(None, code).await;
    }
    let mut stream = started(&session, &mut agent, 1, 0).await;
    agent.refuse(None, AgentErrorCode::InvalidRequest).await;
    assert!(stream.next().await.is_none());
    assert!(session.closed_reason().is_some());
}

#[tokio::test]
async fn what_was_said_before_the_end_still_reaches_the_agent() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 100).await;
    let mut stdin = stream.take_input().unwrap();
    stdin.send(Bytes::from_static(b"last"), true).await.unwrap();
    stream.kill(Some(10));
    drop(session);
    let mut frames = Vec::new();
    while let Some(frame) = agent.next().await {
        frames.push(matches!(frame, Payload::ExecutionInput(_)));
    }
    frames.sort_unstable();
    assert_eq!(frames, [false, true], "the kill and the input");
    let error = stdin.send(Bytes::from_static(b"more"), false).await;
    assert!(matches!(error, Err(Error::Closed { .. })), "{error:?}");
}

#[tokio::test]
async fn a_streamed_answer_with_a_gap_or_past_its_bound_fails_alone() {
    let (session, mut agent) = small_session().await;
    for (offsets, too_large) in [(vec![0, 60], false), (vec![0, 50, 100], true)] {
        let asked = session.request(key("m"), AgentRequest::GetMetrics, soon());
        let answer = async {
            let request_id = agent.request().await.request_id;
            for offset in offsets {
                agent
                    .stream(guest_envelope::Payload::ResponseData(ResponseData {
                        request_id,
                        data: Bytes::from(vec![1; 50]),
                        offset,
                    }))
                    .await;
            }
        };
        let error = tokio::join!(asked, answer).0.unwrap_err();
        assert_eq!(
            matches!(error, Error::AnswerTooLarge { limit: 100, .. }),
            too_large,
            "{error:?}"
        );
    }
    assert!(session.closed_reason().is_none());
}

#[tokio::test]
async fn output_events_name_their_stream() {
    let (session, mut agent) = connected().await;
    let mut stream = started(&session, &mut agent, 1, 0).await;
    agent.stdout(1, 0, b"out").await;
    assert_eq!(
        stream.next().await,
        Some(ProcessEvent::Output {
            stream: OutputStream::Stdout,
            offset: 0,
            data: Bytes::from_static(b"out"),
        })
    );
    agent.send(&exit(1)).await;
    assert!(matches!(stream.next().await, Some(ProcessEvent::Exit(_))));
    assert!(stream.next().await.is_none());
    // A process that ended is not killed again.
    stream.kill(None);
    quiet(&mut agent).await;
}

/// An execution that is held ends with whoever holds it, whether its start was answered or not.
#[tokio::test]
async fn a_held_execution_ends_with_its_holder() {
    let (session, mut agent) = small_session().await;
    let killed = async |agent: &mut Agent| {
        loop {
            match agent.next().await.unwrap() {
                Payload::ControlJson(json) => match decode_control_json(&json).unwrap() {
                    HostFrame::KillExecution(kill) => return (kill.execution_id, kill.grace_ms),
                    other => panic!("{other:?}"),
                },
                Payload::OutputCredit(_) => {}
                other => panic!("{other:?}"),
            }
        }
    };
    // Its caller goes before the answer comes.
    let start = session.execute_held(key("a"), exec(), soon(), 2000);
    assert!(timeout(Duration::from_millis(20), start).await.is_err());
    let id = agent.request().await.request_id;
    agent.answer(id, accepted(1, 0)).await;
    assert_eq!(killed(&mut agent).await, (1, Some(2000)));

    // Its stream goes while it runs, and after it ended.
    let held = async |agent: &mut Agent, id| {
        let start = session.execute_held(key("b"), exec(), soon(), 2000);
        let answered = async {
            let request = agent.request().await;
            agent.answer(request.request_id, accepted(id, 0)).await;
        };
        tokio::join!(start, answered).0.unwrap().1.unwrap()
    };
    drop(held(&mut agent, 2).await);
    assert_eq!(killed(&mut agent).await, (2, Some(2000)));
    let mut stream = held(&mut agent, 3).await;
    agent.send(&exit(3)).await;
    assert!(matches!(stream.next().await, Some(ProcessEvent::Exit(_))));
    drop(stream);
    quiet(&mut agent).await;

    // Another client took one, and the connection of another ends before its stream goes.
    let taken = held(&mut agent, 4).await;
    let detached = DetachedFrame {
        kind: ProcessKind::Execution,
        id: 4,
    };
    agent.send(&GuestFrame::Detached(detached)).await;
    let last = held(&mut agent, 5).await;
    drop(taken);
    session.close();
    assert_eq!(killed(&mut agent).await, (5, Some(2000)));
    drop(last);
    let next = agent.next().await;
    assert!(next.is_none(), "{next:?}");
}
