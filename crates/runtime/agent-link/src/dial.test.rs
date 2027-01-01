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
async fn a_line_in_two_pieces_is_one_line_and_what_follows_is_the_stream_s() {
    let (mut near, mut far) = UnixStream::pair().unwrap();
    let telling = tokio::spawn(async move {
        far.write_all(b"OK 10").await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        far.write_all(b"73741824\nguest-bytes").await.unwrap();
        far
    });
    let line = read_line(&mut near, 32).await.unwrap().unwrap();
    assert_eq!(line, b"OK 1073741824\n");
    let mut rest = [0u8; 11];
    near.read_exact(&mut rest).await.unwrap();
    assert_eq!(&rest, b"guest-bytes");
    let mut far = telling.await.unwrap();

    // One that ends before its newline, and one past its bound.
    far.write_all(&[b'x'; 33]).await.unwrap();
    assert!(read_line(&mut near, 32).await.is_err());
    far.write_all(b"OK").await.unwrap();
    drop(far);
    assert_eq!(read_line(&mut near, 32).await.unwrap(), None);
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

/// Lets the other side of a socket pair take what was written to it.
async fn turn() {
    for _ in 0..4 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn an_answer_reads_the_same_wherever_it_is_cut() {
    const SAID: &[u8] = b"OK 1073741824\nguest";
    const LINE: usize = 14;
    for first in 1..SAID.len() {
        for second in first..SAID.len() {
            let (mut near, mut far) = UnixStream::pair().unwrap();
            let telling = tokio::spawn(async move {
                for piece in [&SAID[..first], &SAID[first..second], &SAID[second..]] {
                    far.write_all(piece).await.unwrap();
                    turn().await;
                }
            });
            let line = read_line(&mut near, MAX_CONNECT_REPLY_BYTES).await.unwrap();
            assert_eq!(line.as_deref(), Some(&SAID[..LINE]), "{first} {second}");
            let mut rest = Vec::new();
            near.read_to_end(&mut rest).await.unwrap();
            assert_eq!(rest, &SAID[LINE..], "{first} {second}");
            telling.await.unwrap();
        }
    }
}

#[tokio::test]
async fn an_answer_without_an_end_is_no_line_at_any_length() {
    for length in 0..=64 {
        let (mut near, mut far) = UnixStream::pair().unwrap();
        far.write_all(&vec![b'O'; length]).await.unwrap();
        drop(far);
        let read = read_line(&mut near, MAX_CONNECT_REPLY_BYTES).await;
        if length < MAX_CONNECT_REPLY_BYTES {
            assert_eq!(read.unwrap(), None, "{length}");
        } else {
            let error = read.unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{length}");
        }
    }
}
