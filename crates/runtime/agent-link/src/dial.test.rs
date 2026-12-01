use tokio::io::AsyncWriteExt;
use tokio::net::UnixListener;

use super::*;

async fn vmm(answer: &'static [u8]) -> (tempfile::TempDir, VsockTarget) {
    let dir = tempfile::tempdir().unwrap();
    let target = VsockTarget::hybrid_in(dir.path());
    let VsockTarget::Hybrid { socket } = &target else {
        unreachable!()
    };
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let line = read_line(&mut stream, 32).await.unwrap().unwrap();
            assert_eq!(line, b"CONNECT 1024\n");
            stream.write_all(answer).await.unwrap();
            // A byte of the guest's stream right behind the answer.
            stream.write_all(b"G").await.unwrap();
        }
    });
    (dir, target)
}

#[tokio::test]
async fn a_hybrid_dial_leaves_the_guest_s_bytes_to_the_stream() {
    let (_dir, target) = vmm(b"OK 1073741824\n").await;
    let mut stream = target.dial(1024, Duration::from_secs(1)).await.unwrap();
    let mut first = [0u8; 1];
    stream.read_exact(&mut first).await.unwrap();
    assert_eq!(&first, b"G");
}

#[tokio::test]
async fn a_vmm_that_does_not_answer_ok_refuses_the_dial() {
    let (_dir, target) = vmm(b"NO\n").await;
    let error = target.dial(1024, Duration::from_secs(1)).await.unwrap_err();
    assert!(matches!(error, Error::VmmRefused { .. }), "{error:?}");
    let (_dir, target) = vmm(b"OK 1073741824 and far too much text\n").await;
    assert!(target.dial(1024, Duration::from_secs(1)).await.is_err());
}

#[tokio::test]
async fn a_missing_socket_fails_to_connect() {
    let dir = tempfile::tempdir().unwrap();
    let error = VsockTarget::hybrid_in(dir.path())
        .dial(1024, Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::ConnectSocket { .. }), "{error:?}");
    assert!(!error.disqualifies());
}
