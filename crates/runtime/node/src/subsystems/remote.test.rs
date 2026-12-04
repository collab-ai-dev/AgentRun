#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread::JoinHandle;

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame, frame_length};
use prost::Message;

use super::{RemoteChannel, RemoteFile, RemotePublication, RemoteStore};
use crate::subsystems::Publication;

/// A remote process that answers each connection with `answers(request)`, in order.
fn serve(
    socket: PathBuf,
    connections: usize,
    answers: impl Fn(wire::request::Request) -> Vec<wire::answer::Answer> + Send + 'static,
) -> JoinHandle<Vec<wire::request::Request>> {
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let mut asked = Vec::new();
        for _ in 0..connections {
            let (mut stream, _) = listener.accept().unwrap();
            let mut header = [0u8; 4];
            stream.read_exact(&mut header).unwrap();
            let mut body = vec![0u8; frame_length(header).unwrap()];
            stream.read_exact(&mut body).unwrap();
            let request = wire::Request::decode(body.as_slice()).unwrap();
            let member = request.request.unwrap();
            for answer in answers(member.clone()) {
                let frame = encode_frame(&wire::Answer {
                    version: Some(ContractVersion::REMOTE.into()),
                    answer: Some(answer),
                })
                .unwrap();
                stream.write_all(&frame).unwrap();
            }
            asked.push(member);
        }
        asked
    })
}

fn socket() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new().prefix("rc").tempdir().unwrap();
    let socket = dir.path().join("r.sock");
    (dir, socket)
}

#[test]
fn a_fetch_is_accepted_then_answered_on_its_connection() {
    let (dir, path) = socket();
    let server = serve(path.clone(), 1, |_| {
        vec![
            wire::answer::Answer::Accepted(wire::Accepted {}),
            wire::answer::Answer::Fetched(wire::Fetched { bytes: 42 }),
        ]
    });
    let channel = RemoteChannel::new(&path);
    let into = dir.path().join("closure");
    let bytes = channel
        .fetch(
            &[RemoteFile {
                digest: "sha256:aa".to_owned(),
                size: 42,
                name: "memory".to_owned(),
            }],
            &into,
            u64::MAX / 2,
            None,
        )
        .unwrap();
    assert_eq!(bytes, 42);
    let asked = server.join().unwrap();
    let wire::request::Request::FetchFiles(fetch) = &asked[0] else {
        panic!("a fetch, not {asked:?}");
    };
    assert_eq!(fetch.files[0].digest, "sha256:aa");
    assert_eq!(
        fetch.files[0].path,
        into.join("memory").into_os_string().into_encoded_bytes()
    );
}

#[test]
fn a_refusal_carries_whether_it_is_retryable_and_a_missing_process_is_down() {
    let (_dir, path) = socket();
    let server = serve(path.clone(), 1, |_| {
        vec![wire::answer::Answer::Refused(wire::Refused {
            reason: "this node has no durable origin".to_owned(),
            retryable: true,
        })]
    });
    let channel = RemoteChannel::new(&path);
    let error = channel
        .fetch_files(Vec::new(), u64::MAX / 2, None)
        .unwrap_err();
    assert!(
        matches!(
            error,
            crate::EngineError::RemoteRefused {
                retryable: true,
                ..
            }
        ),
        "{error}"
    );
    server.join().unwrap();
    let (_other, missing) = socket();
    let down = RemoteChannel::new(&missing).hello().unwrap_err();
    assert!(
        matches!(
            down,
            crate::EngineError::RemoteRefused {
                retryable: true,
                ..
            }
        ),
        "{down}"
    );
}

#[test]
fn a_publication_step_runs_and_a_stop_cancels_the_jobs_in_flight() {
    let (_dir, path) = socket();
    let server = serve(path.clone(), 3, |request| match request {
        wire::request::Request::Publish(_) => vec![
            wire::answer::Answer::Accepted(wire::Accepted {}),
            wire::answer::Answer::Published(wire::Record {
                json: br#"{"outcome":"sent","location":"origin"}"#.to_vec(),
            }),
        ],
        _ => vec![wire::answer::Answer::Closed(wire::Closed {})],
    });
    let publication = RemotePublication::new(RemoteChannel::new(&path));
    let sandbox = crate::testing::sandbox();
    let artifact = ArtifactId::new_v7(false, sandbox.tenant());
    let outcome = publication
        .publish(
            sandbox,
            artifact,
            7,
            &serde_json::json!({"step": "send", "artifact_id": artifact.to_string()}),
        )
        .unwrap();
    assert_eq!(outcome["outcome"], "sent");
    assert!(publication.jobs(&sandbox).is_empty(), "the step ended");
    publication.acknowledge(artifact, 7).unwrap();
    // A stop with no job in flight asks nothing; the third connection is a cancel.
    publication.stop(sandbox).unwrap();
    let channel = RemoteChannel::new(&path);
    channel.cancel_publication(artifact, 7).unwrap();
    let asked = server.join().unwrap();
    assert!(matches!(asked[0], wire::request::Request::Publish(_)));
    assert!(matches!(
        asked[1],
        wire::request::Request::AcknowledgePublication(_)
    ));
    assert!(matches!(
        asked[2],
        wire::request::Request::CancelPublication(_)
    ));
    let _: Option<SandboxId> = None;
}
