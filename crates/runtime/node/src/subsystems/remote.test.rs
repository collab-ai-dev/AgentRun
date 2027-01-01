#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread::JoinHandle;

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame, frame_length};
use prost::Message;

use super::{FetchPurpose, RemoteChannel, RemoteFile, RemotePublication, RemoteStore};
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
            let member = request_on(&mut stream);
            for answer in answers(member.clone()) {
                stream.write_all(&answer_frame(answer)).unwrap();
            }
            asked.push(member);
        }
        asked
    })
}

/// The next request on `stream`.
fn request_on(stream: &mut std::os::unix::net::UnixStream) -> wire::request::Request {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).unwrap();
    let mut body = vec![0u8; frame_length(header).unwrap()];
    stream.read_exact(&mut body).unwrap();
    let request = wire::Request::decode(body.as_slice()).unwrap();
    request.request.unwrap()
}

fn answer_frame(answer: wire::answer::Answer) -> Vec<u8> {
    encode_frame(&wire::Answer {
        version: Some(ContractVersion::REMOTE.into()),
        answer: Some(answer),
    })
    .unwrap()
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
                source: None,
            }],
            &into,
            u64::MAX / 2,
            None,
            &FetchPurpose::start_waits(),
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
        .fetch_files(
            Vec::new(),
            u64::MAX / 2,
            None,
            &FetchPurpose::start_waits(),
            None,
        )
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

#[test]
fn a_round_is_asked_again_while_a_later_ask_may_pass_and_answers_its_chain() {
    let (_dir, path) = socket();
    let chain = agentrun_identity::ChainIdentity::from_bytes([7; 32]);
    let generation = format!(r#"{{"outcome":"generation","memory_chain":"{chain}"}}"#);
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&asked);
    let failed = |class: &str| {
        format!(r#"{{"outcome":"failed","class":"{class}","reason":"a reclaim","open":{{}}}}"#)
    };
    let outcomes = [failed("retryable"), generation, failed("terminal")];
    let server = serve(path.clone(), 4, move |request| {
        assert!(matches!(request, wire::request::Request::Publish(_)));
        let asked = counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if asked == 0 {
            return vec![wire::answer::Answer::Refused(wire::Refused {
                reason: "the remote process restarts".to_owned(),
                retryable: true,
            })];
        }
        vec![
            wire::answer::Answer::Accepted(wire::Accepted {}),
            wire::answer::Answer::Published(wire::Record {
                json: outcomes[asked - 1].clone().into_bytes(),
            }),
        ]
    });
    let root = tempfile::tempdir().unwrap();
    let publication = RemotePublication::new(RemoteChannel::new(&path)).with_rounds(
        super::super::RoundEncoder::new(root.path(), agentrun_publication::Compression::Lz4),
    );
    let sandbox = crate::testing::sandbox();
    let artifact = ArtifactId::new_v7(false, sandbox.tenant());
    let round_dir = root.path().join("rounds").join("0002");
    let parent = agentrun_identity::ContentDigest::from_bytes([3; 32]);
    let given_up = agentrun_publication::Stop::new();
    let round = super::super::RoundEncode {
        sandbox,
        artifact,
        round: 2,
        dir: &round_dir,
        parent: Some(parent),
        lineage: false,
        root: None,
        given_up: &given_up,
    };
    let encoded = publication.encode_round(&round).unwrap();
    assert_eq!(encoded.memory_chain.as_bytes(), chain.as_bytes());
    assert_eq!(encoded.rootfs_chain, None);
    // One that no later ask could pass is asked once.
    publication.encode_round(&round).unwrap_err();
    let asked = server.join().unwrap();
    assert_eq!(asked.len(), 4);
    let wire::request::Request::Publish(publish) = &asked[1] else {
        panic!("{:?}", asked[1]);
    };
    let (_, step) = agentrun_publication::PublicationStep::from_request(publish).unwrap();
    let agentrun_publication::PublicationStep::Round(order) = step else {
        panic!("{step:?}");
    };
    assert_eq!(order.artifact_id, artifact);
    assert_eq!(order.round, 2);
    assert_eq!(order.dir, round_dir);
    assert_eq!(
        order.parent.map(|p| *p.as_bytes()),
        Some(*parent.as_bytes())
    );
}

#[test]
fn a_cancelled_fetch_is_given_up_before_its_outcome() {
    let (dir, path) = socket();
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    // A process that takes the fetch and never ends it; it answers once its caller left.
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut header = [0u8; agentrun_node_channel::FRAME_HEADER_BYTES];
        stream.read_exact(&mut header).unwrap();
        let length = agentrun_node_channel::frame_length(header).unwrap();
        stream.read_exact(&mut vec![0u8; length]).unwrap();
        let accepted = agentrun_node_channel::encode_frame(&wire::Answer {
            version: Some(agentrun_node_channel::ContractVersion::REMOTE.into()),
            answer: Some(wire::answer::Answer::Accepted(wire::Accepted {})),
        })
        .unwrap();
        stream.write_all(&accepted).unwrap();
        stream.read(&mut [0u8; 1]).unwrap()
    });
    let cancel = crate::subsystems::CancelFlag::new();
    let asked = std::time::Instant::now();
    let error = std::thread::scope(|scope| {
        let fetch = scope.spawn(|| {
            RemoteChannel::new(&path).fetch_unless(
                &[],
                &dir.path().join("closure"),
                u64::MAX / 2,
                None,
                &FetchPurpose::start_waits(),
                &cancel,
            )
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        cancel.cancel();
        fetch.join().unwrap().unwrap_err()
    });
    assert!(error.to_string().contains("gave it up"), "{error}");
    assert!(asked.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(server.join().unwrap(), 0, "the connection is closed");
}

#[test]
fn a_fetch_for_later_starts_says_on_its_connection_that_a_start_waits() {
    let (dir, path) = socket();
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let purpose = FetchPurpose::later_starts();
    let server = std::thread::spawn({
        let purpose = purpose.clone();
        move || {
            let (mut stream, _) = listener.accept().unwrap();
            let asked = request_on(&mut stream);
            // A start joins while the fetch runs.
            purpose.start_waits_now();
            let accepted = wire::answer::Answer::Accepted(wire::Accepted {});
            stream.write_all(&answer_frame(accepted)).unwrap();
            let said = request_on(&mut stream);
            let fetched = wire::answer::Answer::Fetched(wire::Fetched { bytes: 6 });
            stream.write_all(&answer_frame(fetched)).unwrap();
            (asked, said)
        }
    });
    let bytes = RemoteChannel::new(&path)
        .fetch(
            &[],
            &dir.path().join("closure"),
            u64::MAX / 2,
            None,
            &purpose,
        )
        .unwrap();
    assert_eq!(bytes, 6);
    let (asked, said) = server.join().unwrap();
    let wire::request::Request::FetchFiles(fetch) = &asked else {
        panic!("a fetch, not {asked:?}");
    };
    assert_eq!(fetch.purpose(), wire::FetchPurpose::LaterStarts);
    assert!(matches!(said, wire::request::Request::FetchWaited(_)));
}
