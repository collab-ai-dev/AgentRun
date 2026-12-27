use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::*;
use crate::protocol::Fault;

#[test]
fn a_probe_of_a_port_nothing_serves_fails() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    assert!(!probe(port, Duration::from_millis(300)));
}

#[test]
fn a_probe_of_a_server_that_is_not_nfs_fails() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = std::io::Write::write_all(&mut stream, b"HTTP/1.1 400 X\r\n\r\n");
        }
    });
    assert!(!probe(port, Duration::from_millis(500)));
}

#[test]
fn an_error_answer_is_an_error() {
    for (fault, code) in [
        (Fault::Request, InternalCode::InvalidRequest),
        (Fault::Host, InternalCode::BackingFailed),
    ] {
        let error = unexpected::<()>(&Response::Error {
            message: "no".into(),
            fault,
        })
        .unwrap_err();
        assert!(error.to_string().contains("no"));
        assert_eq!(error.fault(), fault);
        assert_eq!(error.status_code(), StatusCode::Internal(code));
    }
    assert!(
        unexpected::<()>(&Response::Stopped {
            uploaded: 0,
            conflicts: 0
        })
        .is_err()
    );
}
