use super::*;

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
    let error = unexpected::<()>(&Response::Error {
        message: "no".into(),
    })
    .unwrap_err();
    assert!(error.to_string().contains("no"));
    assert!(unexpected::<()>(&Response::Stopped { uploaded: 0 }).is_err());
}
