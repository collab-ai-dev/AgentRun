use std::io::{IoSliceMut, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::Duration;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::*;
use crate::api::model::{VmRunState, WrittenPages, WrittenPagesSource};
use crate::error::FirecrackerError;

/// What the server saw of one request.
#[derive(Debug)]
struct Seen {
    head: String,
    fds: usize,
}

/// Reads one request off `stream`: `None` where the client closed first.
fn read_one(stream: &UnixStream) -> Option<Seen> {
    let mut bytes = Vec::new();
    let mut fds = 0;
    loop {
        let mut buf = [0u8; 4096];
        let mut space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(8))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let got = rustix::net::recvmsg(
            stream,
            &mut [IoSliceMut::new(&mut buf)],
            &mut control,
            RecvFlags::empty(),
        )
        .ok()?;
        for message in control.drain() {
            if let RecvAncillaryMessage::ScmRights(rights) = message {
                fds += rights.count();
            }
        }
        if got.bytes == 0 {
            return None;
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
            if bytes.len() >= end + 4 + length {
                return Some(Seen {
                    head: text.into_owned(),
                    fds,
                });
            }
        }
    }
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
        if let Some(request) = read_one(&stream) {
            sent.send(request).unwrap();
        }
        std::thread::sleep(delay);
        let _ = stream.write_all(answer.as_bytes());
    });
    seen
}

/// Serves `answers` in turn, each over the connection open (a connection is kept until its
/// client closes it, or an answer closes it), reporting each request with the number of the
/// connection it came on.
fn serve_kept(listener: UnixListener, answers: Vec<String>) -> mpsc::Receiver<(usize, Seen)> {
    let (sent, seen) = mpsc::channel();
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        let mut accepted = 0;
        'connections: while let Ok((mut stream, _)) = listener.accept() {
            accepted += 1;
            while let Some(request) = read_one(&stream) {
                let _ = sent.send((accepted, request));
                let Some(answer) = answers.next() else {
                    break 'connections;
                };
                let _ = stream.write_all(answer.as_bytes());
                if answer.contains("Connection: close") {
                    continue 'connections;
                }
            }
        }
    });
    seen
}

const NO_CONTENT: &str = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

#[test]
fn a_request_and_its_descriptors_reach_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        NO_CONTENT,
        Duration::ZERO,
    );
    let client = ApiClient::new(socket);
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
fn an_answer_split_across_writes_is_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        read_one(&stream).unwrap();
        for part in [
            "HTTP/1.1 200 OK\r\nContent-Le",
            "ngth: 27\r\n\r\n{\"state\":\"Pau",
            "sed\",\"id\":\"x\"}",
        ] {
            stream.write_all(part.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let info: crate::api::model::InstanceInfo = ApiClient::new(socket)
        .get(&ApiCall::GetInstanceInfo, Duration::from_secs(5))
        .unwrap();
    assert_eq!(info.state, "Paused");
}

#[test]
fn an_error_answer_is_a_fault_with_its_message() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let body = "{\"fault_message\":\"OperationNotSupportedPostBoot\"}";
    let answer = leaked(format!(
        "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}",
        body.len()
    ));
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    let client = ApiClient::new(socket);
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
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let _seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        NO_CONTENT,
        Duration::from_secs(2),
    );
    let client = ApiClient::new(socket);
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
fn an_answer_that_names_no_length_ends_at_the_close() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let _seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"Running\",\"id\":\"x\"}",
        Duration::ZERO,
    );
    let info: crate::api::model::InstanceInfo = ApiClient::new(socket)
        .get(&ApiCall::GetInstanceInfo, Duration::from_secs(5))
        .unwrap();
    assert_eq!(info.state, "Running");
}

#[test]
fn an_answer_that_is_not_http_or_closes_early_is_a_failed_exchange() {
    for answer in [
        "SSH-2.0-nope\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{\"state\"",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("api.sock");
        let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
        let error = ApiClient::new(socket)
            .call(&ApiCall::GetInstanceInfo, &[], Duration::from_secs(5))
            .unwrap_err();
        assert!(
            matches!(error, FirecrackerError::Exchange { .. }),
            "{answer}: {error:?}"
        );
    }
}

#[test]
fn a_socket_that_takes_no_connection_fails_to_connect() {
    let dir = tempfile::tempdir().unwrap();
    let client = ApiClient::new(dir.path().join("none.sock"));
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
    // Its one thread is the runtime's: a blocking call would stall everything it runs.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let client = ApiClient::new(dir.path().join("api.sock"));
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
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let body = "{\"state\":\"Running\",\"id\":\"x\"}";
    let answer = leaked(format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ));
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    let client = ApiClient::new(socket);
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
fn a_connections_calls_share_one_accept_and_a_lent_descriptor_goes_with_its_call() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let seen = serve_kept(
        UnixListener::bind(&socket).unwrap(),
        vec![NO_CONTENT.to_string(); 3],
    );
    let connection = ApiClient::new(socket).connection();
    assert!(!connection.is_open(), "opened by the first call");
    let lent = std::fs::File::open(dir.path()).unwrap();
    let bound = Duration::from_secs(5);
    connection
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], bound)
        .unwrap();
    connection
        .call(
            &ApiCall::WrittenPages(WrittenPages {
                source: WrittenPagesSource::Pagemap,
            }),
            &[lent.as_fd()],
            bound,
        )
        .unwrap();
    connection
        .call(&ApiCall::PatchVm(VmRunState::Resumed), &[], bound)
        .unwrap();
    assert!(connection.is_open());
    let requests: Vec<(usize, Seen)> = (0..3).map(|_| seen.recv().unwrap()).collect();
    assert!(
        requests.iter().all(|(accepted, _)| *accepted == 1),
        "one accepted connection carried all three: {requests:?}"
    );
    let fds: Vec<usize> = requests.iter().map(|(_, seen)| seen.fds).collect();
    assert_eq!(fds, [0, 1, 0], "the descriptor came with its own call");
}

#[test]
fn an_answer_that_closes_has_the_next_call_connect_again() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let closing = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let seen = serve_kept(
        UnixListener::bind(&socket).unwrap(),
        vec![closing.to_string(), NO_CONTENT.to_string()],
    );
    let connection = ApiClient::new(socket).connection();
    let bound = Duration::from_secs(5);
    connection
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], bound)
        .unwrap();
    assert!(!connection.is_open(), "the answer closed it");
    connection
        .call(&ApiCall::PatchVm(VmRunState::Resumed), &[], bound)
        .unwrap();
    let accepted: Vec<usize> = (0..2).map(|_| seen.recv().unwrap().0).collect();
    assert_eq!(accepted, [1, 2]);
}

#[test]
fn a_kept_connection_the_vmm_closed_gives_way_to_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sent, seen) = mpsc::channel();
    std::thread::spawn(move || {
        // The first connection answers one call, then closes unasked.
        for accepted in 1..=2 {
            let (mut stream, _) = listener.accept().unwrap();
            read_one(&stream).unwrap();
            sent.send(accepted).unwrap();
            stream.write_all(NO_CONTENT.as_bytes()).unwrap();
            if accepted == 1 {
                drop(stream);
                continue;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let connection = ApiClient::new(socket).connection();
    let bound = Duration::from_secs(5);
    connection
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], bound)
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    connection
        .call(&ApiCall::PatchVm(VmRunState::Resumed), &[], bound)
        .unwrap();
    assert_eq!(seen.iter().take(2).collect::<Vec<_>>(), [1, 2]);
}

#[test]
fn a_clients_calls_each_connect() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let seen = serve_kept(
        UnixListener::bind(&socket).unwrap(),
        vec![NO_CONTENT.to_string(); 2],
    );
    let client = ApiClient::new(socket);
    let bound = Duration::from_secs(5);
    client
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], bound)
        .unwrap();
    client
        .call(&ApiCall::PatchVm(VmRunState::Resumed), &[], bound)
        .unwrap();
    let accepted: Vec<usize> = (0..2).map(|_| seen.recv().unwrap().0).collect();
    assert_eq!(accepted, [1, 2]);
}

/// The failed exchange of one call answered with `answer`.
fn refused_answer(answer: &'static str) -> FirecrackerError {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let _seen = serve_once(UnixListener::bind(&socket).unwrap(), answer, Duration::ZERO);
    ApiClient::new(socket)
        .call(&ApiCall::GetInstanceInfo, &[], Duration::from_secs(5))
        .unwrap_err()
}

#[test]
fn an_answer_in_chunks_is_a_failed_exchange() {
    let error = refused_answer(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
    );
    match &error {
        FirecrackerError::Exchange { error, .. } => {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{error}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_answer_with_a_status_out_of_range_is_a_failed_exchange() {
    let error = refused_answer("HTTP/1.1 999 X\r\nContent-Length: 0\r\n\r\n");
    assert!(
        matches!(error, FirecrackerError::Exchange { .. }),
        "{error:?}"
    );
}

#[test]
fn an_answer_with_two_lengths_is_a_failed_exchange() {
    let error =
        refused_answer("HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n{}x");
    assert!(
        matches!(error, FirecrackerError::Exchange { .. }),
        "{error:?}"
    );
}

#[test]
fn bytes_past_an_answer_close_the_kept_connection() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (sent, seen) = mpsc::channel();
    std::thread::spawn(move || {
        // Each connection is served until its client closes it; the first answer of the first
        // carries a byte no call asked for.
        for accepted in 1.. {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let sent = sent.clone();
            std::thread::spawn(move || {
                let mut first = accepted == 1;
                while read_one(&stream).is_some() {
                    let _ = sent.send(accepted);
                    let answer = if first {
                        format!("{NO_CONTENT}X")
                    } else {
                        NO_CONTENT.to_owned()
                    };
                    first = false;
                    if stream.write_all(answer.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    let connection = ApiClient::new(socket).connection();
    let bound = Duration::from_secs(5);
    connection
        .call(&ApiCall::PatchVm(VmRunState::Paused), &[], bound)
        .unwrap();
    assert!(
        !connection.is_open(),
        "the stray byte, written with the answer, closed it"
    );
    connection
        .call(&ApiCall::PatchVm(VmRunState::Resumed), &[], bound)
        .unwrap();
    assert_eq!(seen.iter().take(2).collect::<Vec<_>>(), [1, 2]);
}

/// Needs Linux: a handled signal interrupts a socket read under a receive timeout with `EINTR`
/// there, even under `SA_RESTART`. A no-op `SIGUSR1` handler is installed and the calling thread
/// is signalled while it waits for an answer the fake VMM delays.
#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn an_interrupted_read_is_retried() {
    extern "C" fn ignore(_signal: libc::c_int) {}

    // SAFETY: a zeroed `sigaction` is a valid value of the C struct; its handler is set to a
    // function that touches nothing, with no flags, before the struct is passed by pointer.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = ignore as extern "C" fn(libc::c_int) as libc::sighandler_t;
    // SAFETY: `action` is a live, initialised `sigaction`; the old action is not asked for.
    let installed = unsafe { libc::sigaction(libc::SIGUSR1, &action, std::ptr::null_mut()) };
    assert_eq!(installed, 0);

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("api.sock");
    let _seen = serve_once(
        UnixListener::bind(&socket).unwrap(),
        NO_CONTENT,
        Duration::from_millis(200),
    );
    // SAFETY: `pthread_self` reads the calling thread's handle and has no precondition.
    let caller = unsafe { libc::pthread_self() };
    let signaller = std::thread::spawn(move || {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(40));
            // SAFETY: `caller` is the test's thread, alive until it joins this one; SIGUSR1 has
            // the no-op handler installed above.
            unsafe { libc::pthread_kill(caller, libc::SIGUSR1) };
        }
    });
    let answered = ApiClient::new(socket).call(
        &ApiCall::PatchVm(VmRunState::Paused),
        &[],
        Duration::from_secs(5),
    );
    signaller.join().unwrap();
    answered.unwrap();
}
