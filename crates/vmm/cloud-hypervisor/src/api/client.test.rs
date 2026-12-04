use std::fs::File;
use std::io::{IoSliceMut, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::*;
use crate::error::ChError;

/// A one-connection server: it reads one request (with its descriptors), reports it, and
/// answers `reply` after `delay`, or closes with no answer where `reply` is none.
fn server(
    reply: Option<&'static str>,
    delay: Duration,
) -> (tempfile::TempDir, PathBuf, mpsc::Receiver<(String, usize)>) {
    let dir = tempfile::Builder::new()
        .prefix("a")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path().join("api.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(8))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let got = rustix::net::recvmsg(
            &stream,
            &mut [IoSliceMut::new(&mut buf)],
            &mut control,
            RecvFlags::empty(),
        )
        .unwrap();
        let fds: Vec<OwnedFd> = control
            .drain()
            .flat_map(|m| match m {
                RecvAncillaryMessage::ScmRights(r) => r.collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        let text = String::from_utf8_lossy(&buf[..got.bytes]).to_string();
        tx.send((text, fds.len())).unwrap();
        std::thread::sleep(delay);
        if let Some(reply) = reply {
            let _ = stream.write_all(reply.as_bytes());
        }
        let mut rest = Vec::new();
        let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
        let _ = stream.read_to_end(&mut rest);
    });
    (dir, path, rx)
}

fn soon() -> Instant {
    Instant::now() + Duration::from_millis(300)
}

#[test]
fn a_call_lends_its_descriptors_and_reads_the_answer() {
    let (_dir, path, rx) = server(
        Some("HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n{\"id\":\"net0\"}  "),
        Duration::ZERO,
    );
    let file = tempfile::tempfile().unwrap();
    let client = ApiClient::new(&path);
    let answer = client
        .call(
            Method::Put,
            "vm.add-net",
            Some(b"{\"id\":\"net0\"}"),
            &[file.as_fd(), file.as_fd()],
            soon(),
        )
        .unwrap();
    assert_eq!(answer.status, 200);
    let (text, fds) = rx.recv().unwrap();
    assert!(text.starts_with("PUT /api/v1/vm.add-net HTTP/1.1\r\n"));
    assert!(text.ends_with("{\"id\":\"net0\"}"));
    assert_eq!(fds, 2);
}

#[test]
fn errors_say_whether_the_call_could_have_acted() {
    // Nothing listens: nothing was sent.
    let dir = tempfile::tempdir().unwrap();
    let error = ApiClient::new(dir.path().join("none.sock"))
        .put_empty("vm.pause", &[], soon())
        .unwrap_err();
    assert!(matches!(error, ChError::Connect { .. }));
    assert!(error.changed_nothing());

    // A refusal: nothing changed.
    let (_d, path, _rx) = server(
        Some("HTTP/1.1 400 Bad Request\r\nContent-Length: 3\r\n\r\nbad"),
        Duration::ZERO,
    );
    let error = ApiClient::new(&path)
        .put_empty("vm.pause", &[], soon())
        .unwrap_err();
    assert_eq!(error.status(), Some(400));
    assert!(error.changed_nothing());

    // A failure in the VMM: the effect is unknown.
    let (_d, path, _rx) = server(
        Some("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\n\r\nboom"),
        Duration::ZERO,
    );
    let error = ApiClient::new(&path)
        .put_empty("vm.pause", &[], soon())
        .unwrap_err();
    assert_eq!(error.status(), Some(500));
    assert!(!error.changed_nothing());
    assert!(error.to_string().contains("boom"));

    // A close with no answer.
    let (_d, path, _rx) = server(None, Duration::ZERO);
    let error = ApiClient::new(&path)
        .put_empty("vm.pause", &[], soon())
        .unwrap_err();
    assert!(matches!(error, ChError::NoAnswer { .. }), "{error}");
    assert!(!error.changed_nothing());

    // No answer within the bound: a timeout after the request was sent.
    let (_d, path, _rx) = server(
        Some("HTTP/1.1 204 No Content\r\n\r\n"),
        Duration::from_millis(500),
    );
    let started = Instant::now();
    let error = ApiClient::new(&path)
        .put_empty("vm.pause", &[], Instant::now() + Duration::from_millis(100))
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_millis(400));
    assert!(
        matches!(error, ChError::Timeout { sent: true, .. }),
        "{error}"
    );
    assert!(!error.changed_nothing());
}

#[test]
fn a_call_past_its_deadline_or_with_a_bad_name_sends_nothing() {
    let (_d, path, _rx) = server(Some("HTTP/1.1 204 No Content\r\n\r\n"), Duration::ZERO);
    let client = ApiClient::new(&path);
    let error = client
        .put_empty("vm.pause", &[], Instant::now())
        .unwrap_err();
    assert!(error.changed_nothing(), "{error}");
    let error = client.put_empty("../x", &[], soon()).unwrap_err();
    assert!(matches!(error, ChError::Malformed { .. }));
    let file = File::open("/dev/null").unwrap();
    let many: Vec<_> = (0..=MAX_LENT_DESCRIPTORS).map(|_| file.as_fd()).collect();
    let error = client.put_empty("vm.pause", &many, soon()).unwrap_err();
    assert!(matches!(error, ChError::Descriptors { .. }));
    assert!(!expired("vm.pause").maybe_delivered());
}

#[test]
fn an_answer_is_decoded_or_refused() {
    let (_d, path, _rx) = server(
        Some("HTTP/1.1 200 OK\r\nContent-Length: 18\r\n\r\n{\"state\":\"Paused\"}"),
        Duration::ZERO,
    );
    let info: crate::api::model::VmInfo = ApiClient::new(&path).get("vm.info", soon()).unwrap();
    assert_eq!(info.state, crate::api::model::VmState::Paused);
    let (_d, path, _rx) = server(
        Some("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]"),
        Duration::ZERO,
    );
    let error = ApiClient::new(&path)
        .get::<crate::api::model::VmInfo>("vm.info", soon())
        .unwrap_err();
    assert!(matches!(error, ChError::Json { .. }));
    assert!(!socket_answers(&path.with_file_name("absent.sock")));
}
