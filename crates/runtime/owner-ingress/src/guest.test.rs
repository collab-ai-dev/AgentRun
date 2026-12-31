use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio::net::UnixListener;

use super::*;

#[tokio::test]
async fn the_vsock_dial_writes_connect_and_takes_ok() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("vsock.sock");
    let listener = UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let line = read_line(&mut stream).await.unwrap();
        assert_eq!(line, "CONNECT 1024");
        stream.write_all(b"OK 77\nhello").await.unwrap();
    });
    let dial = VsockDial {
        timeout: Duration::from_secs(5),
    };
    let mut stream = dial.dial(&path, AGENT_PORT).await.unwrap();
    let mut rest = [0u8; 5];
    stream.read_exact(&mut rest).await.unwrap();
    assert_eq!(
        &rest, b"hello",
        "bytes after the OK line belong to the stream"
    );
}

#[tokio::test]
async fn the_vsock_dial_refuses_another_answer() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("vsock.sock");
    let listener = UnixListener::bind(&path).unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_line(&mut stream).await;
        stream.write_all(b"NO\n").await.unwrap();
    });
    let dial = VsockDial {
        timeout: Duration::from_secs(5),
    };
    let failed = dial.dial(&path, FORWARD_PORT).await.unwrap_err();
    assert_eq!(failed.cause, DialCause::Refused, "{failed}");
}

/// Who did not answer is told from what the guest did not take.
#[tokio::test]
async fn a_failed_dial_says_what_it_failed_at() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("vsock.sock");
    let dial = VsockDial {
        timeout: Duration::from_millis(50),
    };
    let failed = dial.dial(&path, AGENT_PORT).await.unwrap_err();
    assert_eq!(failed.cause, DialCause::NoSocket, "{failed}");
    let failed = dial.forward(&path, 80).await.unwrap_err();
    assert_eq!(failed.cause, DialCause::NoSocket, "{failed}");
    let listener = UnixListener::bind(&path).unwrap();
    let failed = dial.dial(&path, AGENT_PORT).await.unwrap_err();
    assert_eq!(failed.cause, DialCause::TimedOut, "{failed}");
    // Its program ended and left the socket's name.
    drop(listener);
    let failed = dial.dial(&path, AGENT_PORT).await.unwrap_err();
    assert_eq!(failed.cause, DialCause::NoSocket, "{failed}");
}

#[tokio::test]
async fn the_forward_prelude_reads_ok_or_err() {
    let (mut host, mut guest) = duplex(256);
    tokio::spawn(async move {
        let line = read_line(&mut guest).await.unwrap();
        assert_eq!(line, "FORWARD 8080");
        guest.write_all(b"OK\n").await.unwrap();
        let _ = read_line(&mut guest).await;
        guest.write_all(b"ERR guest_port_refused\n").await.unwrap();
        let _ = read_line(&mut guest).await;
        guest.write_all(b"ERR a_later_reason\n").await.unwrap();
        let _ = read_line(&mut guest).await;
        guest.write_all(b"MAYBE\n").await.unwrap();
    });
    assert_eq!(forward(&mut host, 8080).await.unwrap(), Forwarded::Ok);
    assert_eq!(
        forward(&mut host, 8080).await.unwrap(),
        Forwarded::Refused(ForwardRefusal::GuestPortRefused)
    );
    assert_eq!(
        forward(&mut host, 8080).await.unwrap(),
        Forwarded::Refused(ForwardRefusal::GuestPortUnavailable)
    );
    assert!(forward(&mut host, 8080).await.is_err());
}

#[tokio::test]
async fn a_line_is_bounded() {
    let (mut host, mut guest) = duplex(256);
    guest.write_all(&[b'x'; MAX_LINE_BYTES + 1]).await.unwrap();
    assert!(read_line(&mut host).await.is_err());
}
