use std::io::{IoSliceMut, Write};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::Duration;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::*;
use crate::api::model::{VmRunState, WrittenPages, WrittenPagesSource};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

/// What the server saw of one request.
#[derive(Debug)]
struct Seen {
    head: String,
    fds: usize,
}

/// Serves one request with `answer` (after `delay`), reporting what it read.
fn serve_once(
    listener: UnixListener,
    answer: &'static str,
    delay: Duration,
) -> mpsc::Receiver<Seen> {
    let (sent, seen) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = Vec::new();
        let mut fds = 0;
        loop {
            let mut buf = [0u8; 4096];
            let mut space =
                [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(8))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let got = rustix::net::recvmsg(
                &stream,
                &mut [IoSliceMut::new(&mut buf)],
                &mut control,
                RecvFlags::empty(),
            )
            .unwrap();
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(rights) = message {
                    fds += rights.count();
                }
            }
            bytes.extend_from_slice(&buf[..got.bytes]);
            let text = String::from_utf8_lossy(&bytes);
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if bytes.len() >= end + 4 + length || got.bytes == 0 {
                    break;
                }
            }
            if got.bytes == 0 {
                break;
            }
        }
        sent.send(Seen {
            head: String::from_utf8_lossy(&bytes).into_owned(),
            fds,
        })
        .unwrap();
        std::thread::sleep(delay);
        let _ = stream.write_all(answer.as_bytes());
    });
    seen
}

const NO_CONTENT: &str = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";

#[test]
fn a_request_and_its_descriptors_reach_the_socket() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        NO_CONTENT,
        Duration::ZERO,
    );
    let client = ApiClient::new(socket, rt.handle().clone());
    let lent = std::fs::File::open(dir.path()).unwrap();
    let call = ApiCall::WrittenPages(WrittenPages {
        source: WrittenPagesSource::Pagemap,
    });
    let answer = client
        .call(&call, &[lent.as_fd(), lent.as_fd()], Duration::from_secs(5))
        .unwrap();
    assert_eq!(answer.status, 204);
    let seen = seen.recv().unwrap();
    assert_eq!(seen.fds, 2);
    assert!(
        seen.head.starts_with("PUT /written-pages HTTP/1.1\r\n"),
        "{}",
        seen.head
    );
    assert!(
        seen.head.ends_with("{\"source\":\"pagemap\"}"),
        "{}",
        seen.head
    );
}

#[test]
fn an_error_answer_is_a_fault_with_its_message() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let body = "{\"fault_message\":\"OperationNotSupportedPostBoot\"}";
    let answer: &'static str = Box::leak(
        format!("HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}", body.len())
            .into_boxed_str(),
    );
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    let client = ApiClient::new(socket, rt.handle().clone());
    let error = client
        .call(
            &ApiCall::PatchVm(VmRunState::Paused),
            &[],
            Duration::from_secs(5),
        )
        .unwrap_err();
    assert_eq!(error.fault(), Some((400, "OperationNotSupportedPostBoot")));
    assert!(error.answered());
}

#[test]
fn an_answer_past_the_bound_is_no_answer() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let _seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        NO_CONTENT,
        Duration::from_secs(2),
    );
    let client = ApiClient::new(socket, rt.handle().clone());
    let started = std::time::Instant::now();
    let error = client
        .call(&ApiCall::GetInstanceInfo, &[], Duration::from_millis(100))
        .unwrap_err();
    assert!(
        matches!(error, FirecrackerError::NoAnswer { .. }),
        "{error:?}"
    );
    assert!(!error.answered());
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_socket_that_takes_no_connection_fails_to_connect() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let client = ApiClient::new(dir.path().join("none.sock"), rt.handle().clone());
    let error = client
        .call(&ApiCall::GetInstanceInfo, &[], Duration::from_secs(1))
        .unwrap_err();
    assert!(
        matches!(error, FirecrackerError::Connect { .. }),
        "{error:?}"
    );
    let moved = client.moved_to(dir.path().join("other.sock"));
    assert_eq!(moved.socket(), dir.path().join("other.sock"));
}

#[test]
fn a_call_from_a_current_thread_runtime_is_refused() {
    // Its one thread would wait for the exchange it alone could run.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let client = ApiClient::new(dir.path().join("api.sock"), rt.handle().clone());
    let error = rt
        .block_on(async { client.call(&ApiCall::GetInstanceInfo, &[], Duration::from_secs(1)) })
        .unwrap_err();
    assert!(
        matches!(error, FirecrackerError::OnRuntimeThread { .. }),
        "{error:?}"
    );
}

#[test]
fn a_call_from_a_blocking_thread_of_the_runtime_is_answered() {
    // The node's lanes run each driver call on a blocking thread of its runtime.
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let body = "{\"state\":\"Running\",\"id\":\"x\"}";
    let answer: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    let client = ApiClient::new(socket, rt.handle().clone());
    let call = rt.spawn_blocking(move || {
        client.get::<crate::api::model::InstanceInfo>(
            &ApiCall::GetInstanceInfo,
            Duration::from_secs(5),
        )
    });
    let info = rt.block_on(call).unwrap().unwrap();
    assert_eq!(info.state, "Running");
}

#[test]
fn a_json_answer_decodes() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let body = "{\"state\":\"Paused\",\"id\":\"x\"}";
    let answer: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    let client = ApiClient::new(socket, rt.handle().clone());
    let info: crate::api::model::InstanceInfo = client
        .get(&ApiCall::GetInstanceInfo, Duration::from_secs(5))
        .unwrap();
    assert_eq!(info.state, "Paused");
}
