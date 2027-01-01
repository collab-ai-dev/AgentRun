#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::net::UnixListener;

use super::*;
use crate::VsockTarget;

const PRELUDE: ForwardPrelude = ForwardPrelude {
    port: 49_983,
    wait_ms: None,
};
const LINES: &[u8] = b"CONNECT 1025\nFORWARD 49983\n";

fn dial(room: usize) -> (EarlyForward<DuplexStream>, DuplexStream) {
    let (host, guest) = duplex(room);
    (EarlyForward::from_vmm(host, PRELUDE), guest)
}

/// Reads `most` bytes, or until nothing more is there.
async fn read_exactly(guest: &mut DuplexStream, most: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; most];
    guest.read_exact(&mut bytes).await.unwrap();
    bytes
}

#[tokio::test]
async fn the_request_leaves_before_either_line_is_answered() {
    let (mut stream, mut guest) = dial(4096);
    let dialed = stream.dialed();
    stream.write_all(b"POST / HTTP/1.1\r\n\r\n").await.unwrap();
    // The peers answer only once they have it all.
    let sent = read_exactly(&mut guest, LINES.len() + 19).await;
    assert_eq!(sent, [LINES, b"POST / HTTP/1.1\r\n\r\n"].concat());
    guest
        .write_all(b"OK 1073741824\nOK\nHTTP/1.1 200 OK")
        .await
        .unwrap();
    let mut answer = [0u8; 8];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"HTTP/1.1");
    assert_eq!(dialed.await.unwrap(), Dialed::Open);
    let mut rest = [0u8; 7];
    stream.read_exact(&mut rest).await.unwrap();
    assert_eq!(&rest, b" 200 OK");
    // From here on it is the port's stream alone.
    stream.write_all(b"more").await.unwrap();
    assert_eq!(read_exactly(&mut guest, 4).await, b"more");
    guest.write_all(b"!").await.unwrap();
    drop(guest);
    let mut end = Vec::new();
    stream.read_to_end(&mut end).await.unwrap();
    assert_eq!(end, b"!");
}

#[tokio::test]
async fn lines_that_come_byte_by_byte_and_a_socket_with_little_room_lose_nothing() {
    // The socket takes five bytes at a time: the lines go out in pieces, and so does the body.
    let (mut stream, mut guest) = dial(5);
    let body: Vec<u8> = (0..=255).cycle().take(4_000).collect();
    let sent = body.clone();
    let write = async {
        stream.write_all(&sent).await.unwrap();
        stream.flush().await.unwrap();
        let mut answer = vec![0u8; 300];
        stream.read_exact(&mut answer).await.unwrap();
        answer
    };
    let serve = async {
        let taken = read_exactly(&mut guest, LINES.len() + body.len()).await;
        assert_eq!(&taken[..LINES.len()], LINES);
        assert_eq!(&taken[LINES.len()..], body);
        for byte in b"OK 1\nOK\n" {
            guest.write_all(&[*byte]).await.unwrap();
        }
        guest.write_all(&body[..300]).await.unwrap();
    };
    let (answer, ()) = tokio::join!(write, serve);
    assert_eq!(answer, body[..300]);
}

#[tokio::test]
async fn a_flush_without_a_byte_sends_the_dial() {
    let (mut stream, mut guest) = dial(4096);
    stream.flush().await.unwrap();
    assert_eq!(read_exactly(&mut guest, LINES.len()).await, LINES);
    // To the agent itself there is no line for the VMM.
    let (host, mut guest) = duplex(4096);
    let mut stream = EarlyForward::from_agent(host, PRELUDE);
    stream.write_all(b"x").await.unwrap();
    assert_eq!(read_exactly(&mut guest, 15).await, b"FORWARD 49983\nx");
}

/// What the dial is said to have come to, where the peer answers `said` and closes.
async fn heard(said: &[u8]) -> Dialed {
    let (mut stream, mut guest) = dial(4096);
    let dialed = stream.dialed();
    stream.write_all(b"POST").await.unwrap();
    guest.write_all(said).await.unwrap();
    drop(guest);
    let error = stream.read_u8().await.unwrap_err();
    let dialed = dialed.await.unwrap();
    let inside = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Dialed>());
    assert_eq!(inside, Some(&dialed), "the stream fails with the same");
    dialed
}

#[tokio::test]
async fn the_answers_say_whether_the_port_may_have_got_the_request() {
    for refusal in ForwardRefusal::ALL {
        let said = format!("OK 7\nERR {}\n", refusal.as_str());
        assert_eq!(heard(said.as_bytes()).await, Dialed::Refused(refusal));
    }
    // Nobody took the connection, or something else than a VMM did.
    for said in [&b""[..], b"OK", b"no\n", &[b'x'; 64]] {
        assert!(matches!(heard(said).await, Dialed::Unreached(_)));
    }
    // The agent has it, and did not say what it did with it.
    for said in [&b"OK 7\n"[..], b"OK 7\nO", b"OK 7\nwhat\n"] {
        assert!(matches!(heard(said).await, Dialed::Lost(_)));
    }
}

#[tokio::test]
async fn a_write_that_fails_says_what_the_peer_said_before_it_closed() {
    let (mut stream, mut guest) = dial(4096);
    let dialed = stream.dialed();
    stream.write_all(b"POST").await.unwrap();
    guest
        .write_all(b"OK 7\nERR guest_port_refused\n")
        .await
        .unwrap();
    drop(guest);
    let error = stream.write_all(&[0u8; 9_000]).await.unwrap_err();
    let refused = Dialed::Refused(ForwardRefusal::GuestPortRefused);
    assert_eq!(dialed.await.unwrap(), refused);
    assert_eq!(error.to_string(), refused.to_string());
}

#[tokio::test]
async fn a_forward_through_a_vmm_s_socket_waits_for_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let target = VsockTarget::hybrid_in(dir.path());
    let VsockTarget::Hybrid { socket } = &target else {
        panic!("a hybrid target");
    };
    let bound = Duration::from_secs(5);
    assert!(target.forward_early(PRELUDE, bound).await.is_err());
    let listener = UnixListener::bind(socket).unwrap();
    let mut stream = target.forward_early(PRELUDE, bound).await.unwrap();
    stream.write_all(b"GET /health").await.unwrap();
    let (mut vmm, _) = listener.accept().await.unwrap();
    let mut taken = vec![0u8; LINES.len() + 11];
    vmm.read_exact(&mut taken).await.unwrap();
    assert_eq!(taken, [LINES, b"GET /health"].concat());
    vmm.write_all(b"OK 9\nOK\nyes").await.unwrap();
    let mut answer = [0u8; 3];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"yes");
}

#[tokio::test]
async fn both_answers_read_the_same_wherever_they_are_cut() {
    let refused = Dialed::Refused(ForwardRefusal::GuestPortRefused);
    for (said, dialed, port) in [
        (&b"OK 7\nOK\nbytes"[..], Dialed::Open, &b"bytes"[..]),
        (&b"OK 7\nERR guest_port_refused\n"[..], refused, &b""[..]),
    ] {
        for first in 1..said.len() {
            for second in first..said.len() {
                let (mut stream, mut guest) = dial(4096);
                let told = stream.dialed();
                let telling = async {
                    for piece in [&said[..first], &said[first..second], &said[second..]] {
                        guest.write_all(piece).await.unwrap();
                        tokio::task::yield_now().await;
                    }
                    drop(guest);
                };
                let mut rest = Vec::new();
                let (read, ()) = tokio::join!(stream.read_to_end(&mut rest), telling);
                assert_eq!(read.is_ok(), dialed == Dialed::Open, "{first} {second}");
                assert_eq!(rest, port, "{first} {second}");
                assert_eq!(told.await.unwrap(), dialed, "{first} {second}");
            }
        }
    }
}
