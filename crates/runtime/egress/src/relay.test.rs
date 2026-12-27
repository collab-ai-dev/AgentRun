use std::sync::Arc;
use std::time::Instant;

use rustix::net::SendFlags;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::*;

/// The two ends of a connection over the loopback.
pub(crate) async fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (near, far) = tokio::join!(TcpStream::connect(address), listener.accept());
    let (near, far) = (near.unwrap(), far.unwrap().0);
    near.set_nodelay(true).unwrap();
    far.set_nodelay(true).unwrap();
    (near, far)
}

pub(crate) fn reset(stream: TcpStream) {
    stream.set_zero_linger().unwrap();
}

struct Flow {
    guest: TcpStream,
    server: TcpStream,
    moved: Arc<Moved>,
    relay: JoinHandle<Result<(), Broken>>,
}

/// A guest and a server with a relay between them.
async fn flow(still: Duration) -> Flow {
    let (guest, client) = pair().await;
    let (upstream, server) = pair().await;
    let moved = Arc::new(Moved::default());
    let counts = Arc::clone(&moved);
    let relay = tokio::spawn(async move { between(&client, &upstream, &counts, still).await });
    Flow {
        guest,
        server,
        moved,
        relay,
    }
}

async fn soon<T>(what: &str, done: impl Future<Output = T>) -> T {
    let within = Duration::from_secs(10);
    let done = tokio::time::timeout(within, done).await;
    done.unwrap_or_else(|_| panic!("{what} within {within:?}"))
}

/// `length` bytes that repeat at no page's length.
fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

#[tokio::test]
async fn an_end_that_closes_its_side_still_gets_the_rest() {
    for guest_first in [true, false] {
        let mut flow = flow(STILL).await;
        let (first, second) = match guest_first {
            true => (&mut flow.guest, &mut flow.server),
            false => (&mut flow.server, &mut flow.guest),
        };
        first.write_all(b"ask").await.unwrap();
        first.shutdown().await.unwrap();
        let mut heard = Vec::new();
        soon("the end of the first side", second.read_to_end(&mut heard))
            .await
            .unwrap();
        assert_eq!(heard, b"ask");
        let answer = pattern(300_000);
        let (written, read) = tokio::join!(
            async {
                second.write_all(&answer).await.unwrap();
                second.shutdown().await
            },
            async {
                let mut got = Vec::new();
                soon("the rest", first.read_to_end(&mut got)).await.unwrap();
                got
            }
        );
        written.unwrap();
        assert!(read == answer);
        assert_eq!(soon("the end", flow.relay).await.unwrap(), Ok(()));
        assert_eq!(flow.moved.total(), 300_003);
    }
}

/// Short and long messages, both ways at once, with a reader that stops now and then.
#[tokio::test]
async fn what_goes_in_comes_out() {
    let flow = flow(STILL).await;
    let sent = pattern(3 << 20);
    async fn send(mut to: tokio::net::tcp::OwnedWriteHalf, bytes: Vec<u8>) {
        let (mut at, mut length) = (0, 1);
        while at < bytes.len() {
            let end = bytes.len().min(at + length);
            to.write_all(&bytes[at..end]).await.unwrap();
            (at, length) = (end, (length * 3 + 1) % 90_000);
        }
    }
    async fn take(mut from: tokio::net::tcp::OwnedReadHalf) -> Vec<u8> {
        let (mut got, mut chunk) = (Vec::new(), vec![0; 50_000]);
        loop {
            let read = from.read(&mut chunk).await.unwrap();
            if read == 0 {
                return got;
            }
            got.extend_from_slice(&chunk[..read]);
            if got.len() % 7 == 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    }
    let (from_guest, to_guest) = flow.guest.into_split();
    let (from_server, to_server) = flow.server.into_split();
    let (_, _, down, up) = soon("both ways", async {
        tokio::join!(
            send(to_guest, sent.clone()),
            send(to_server, sent.clone()),
            take(from_guest),
            take(from_server),
        )
    })
    .await;
    assert!(up == sent && down == sent);
    assert_eq!(soon("the end", flow.relay).await.unwrap(), Ok(()));
}

#[tokio::test]
async fn a_byte_of_urgent_data_neither_stops_nor_ends_a_flow() {
    // The second round's byte follows a long read, which goes through the pipe.
    for before in [0, 200_000] {
        let mut flow = flow(STILL).await;
        let mut wanted = pattern(before);
        let sent = wanted.clone();
        let (written, heard) = tokio::join!(flow.guest.write_all(&sent), async {
            let mut heard = vec![0; before];
            soon("what came before", flow.server.read_exact(&mut heard))
                .await
                .unwrap();
            heard
        });
        written.unwrap();
        assert!(heard == sent);
        flow.guest.write_all(b"a").await.unwrap();
        rustix::net::send(&flow.guest, b"!", SendFlags::OOB).unwrap();
        flow.guest.write_all(b"b").await.unwrap();
        let mut heard = [0; 2];
        soon(
            "the bytes around the urgent one",
            flow.server.read_exact(&mut heard),
        )
        .await
        .unwrap();
        assert_eq!(&heard, b"ab");
        rustix::net::send(&flow.guest, b"!", SendFlags::OOB).unwrap();
        flow.guest.write_all(b"c").await.unwrap();
        flow.guest.shutdown().await.unwrap();
        wanted.clear();
        soon("the end", flow.server.read_to_end(&mut wanted))
            .await
            .unwrap();
        assert_eq!(wanted, b"c");
        drop(flow.server);
        assert_eq!(soon("the relay's end", flow.relay).await.unwrap(), Ok(()));
    }
}

#[tokio::test]
async fn an_answer_that_a_reset_breaks_off_is_carried_and_counts_as_broken() {
    for length in [500, 5_000, 40_000] {
        let mut flow = flow(STILL).await;
        let answer = pattern(length);
        flow.server.write_all(&answer).await.unwrap();
        let mut got = vec![0; length];
        soon("the answer", flow.guest.read_exact(&mut got))
            .await
            .unwrap();
        assert!(got == answer);
        reset(flow.server);
        let ended = soon("the relay's end", flow.relay).await.unwrap();
        assert_eq!(ended, Err(Broken::Reset));
        assert_eq!(flow.moved.down.load(Ordering::Relaxed), length as u64);
    }
}

/// The upload fails first: the answer that came before it is the guest's all the same.
#[tokio::test]
async fn an_upload_that_is_refused_costs_no_byte_of_the_answer() {
    let flow = flow(STILL).await;
    let (mut from_worker, mut to_worker) = flow.guest.into_split();
    let upload =
        tokio::spawn(async move { while to_worker.write_all(&[7; 9_000]).await.is_ok() {} });
    let answer = pattern(20_000);
    let mut server = flow.server;
    server.write_all(&answer).await.unwrap();
    // It has reached the worker, which nobody asks for it yet.
    let mut got = vec![0; 1];
    from_worker.read_exact(&mut got).await.unwrap();
    reset(server);
    while got.len() < answer.len() {
        let read = soon("the answer", from_worker.read_buf(&mut got)).await;
        assert_ne!(read.unwrap(), 0, "after {} bytes", got.len());
    }
    assert!(got == answer);
    assert_eq!(
        soon("the relay's end", flow.relay).await.unwrap(),
        Err(Broken::Reset)
    );
    upload.await.unwrap();
}

#[tokio::test]
async fn a_guest_that_resets_ends_a_flow_that_waits_for_its_server() {
    let mut flow = flow(STILL).await;
    flow.guest.write_all(b"ask").await.unwrap();
    let mut heard = [0; 3];
    flow.server.read_exact(&mut heard).await.unwrap();
    let began = Instant::now();
    reset(flow.guest);
    assert_eq!(
        soon("the relay's end", flow.relay).await.unwrap(),
        Err(Broken::Reset)
    );
    assert!(began.elapsed() < Duration::from_secs(1));
}

/// One end is lost, and the other holds the rest of its bytes without reading them.
#[tokio::test]
async fn a_flow_whose_last_end_takes_nothing_does_not_stay() {
    let still = Duration::from_millis(300);
    let mut flow = flow(still).await;
    let filled = async { while flow.guest.write_all(&[1; 60_000]).await.is_ok() {} };
    let _ = tokio::time::timeout(Duration::from_secs(1), filled).await;
    let before = flow.moved.total();
    assert!(before > 0);
    reset(flow.guest);
    let began = Instant::now();
    assert_eq!(
        soon("the relay's end", flow.relay).await.unwrap(),
        Err(Broken::Stalled)
    );
    assert!(began.elapsed() >= still);
    drop(flow.server);
}

#[tokio::test]
async fn a_flow_that_never_stops_leaves_the_others_their_turn() {
    let busy = flow(STILL).await;
    let (mut from_busy, _held) = busy.guest.into_split();
    let mut server = busy.server;
    tokio::spawn(async move { while server.write_all(&[3; 1 << 20]).await.is_ok() {} });
    tokio::spawn(async move {
        let mut chunk = vec![0; 1 << 20];
        while from_busy.read(&mut chunk).await.is_ok_and(|read| read > 0) {}
    });
    let mut quiet = flow(STILL).await;
    let before = busy.moved.total();
    for _ in 0..50 {
        let mut heard = [0; 4];
        quiet.guest.write_all(b"ping").await.unwrap();
        soon("the question", quiet.server.read_exact(&mut heard))
            .await
            .unwrap();
        quiet.server.write_all(b"pong").await.unwrap();
        soon("the answer", quiet.guest.read_exact(&mut heard))
            .await
            .unwrap();
    }
    assert!(busy.moved.total() > before, "the busy flow went on");
    busy.relay.abort();
}

/// The worker's end of a connection that it `accepts` or opens, and the peer's: the worker's has the
/// queues of a proxied connection from before the handshake, and segments are an Ethernet's. With
/// queues set after it and the loopback's segments, longer than such a queue, the bulk did not end in
/// three minutes, not even copied.
#[cfg(target_os = "linux")]
async fn proxied(accepts: bool) -> (TcpStream, TcpStream) {
    let socket = |is_ours: bool| {
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None);
        let socket = socket.unwrap();
        socket.set_tcp_mss(1_460).unwrap();
        if is_ours {
            let bytes = crate::sys::SOCKET_BUFFER_BYTES;
            socket.set_send_buffer_size(bytes).unwrap();
            socket.set_recv_buffer_size(bytes).unwrap();
        }
        socket.set_nonblocking(true).unwrap();
        socket
    };
    let (listens, connects) = (socket(accepts), socket(!accepts));
    let any = std::net::SocketAddr::from(([127, 0, 0, 1], 0));
    listens.bind(&any.into()).unwrap();
    listens.listen(1).unwrap();
    let listener = TcpListener::from_std(listens.into()).unwrap();
    let connects = tokio::net::TcpSocket::from_std_stream(connects.into());
    let address = listener.local_addr().unwrap();
    let (connected, accepted) = tokio::join!(connects.connect(address), listener.accept());
    let (connected, accepted) = (connected.unwrap(), accepted.unwrap().0);
    connected.set_nodelay(true).unwrap();
    accepted.set_nodelay(true).unwrap();
    if accepts {
        (accepted, connected)
    } else {
        (connected, accepted)
    }
}

/// What a relayed byte and a relayed message cost, against the plain copy: read by a person. Pages
/// move through a pipe on Linux alone.
#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn the_cost_of_a_relayed_byte() {
    fn cpu() -> Duration {
        let spent = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(spent.tv_sec as u64, spent.tv_nsec as u32)
    }
    const TOTAL: usize = 256 << 20;
    for (name, message, count) in [
        ("64 B", 64, 40_000),
        ("1 KiB", 1 << 10, 40_000),
        ("16 KiB", 16 << 10, 8_000),
        ("bulk", 1 << 20, TOTAL >> 20),
    ] {
        for spliced in [false, true] {
            // The two ends run on a thread of their own, so this one's time is the relay's.
            let (ends, given) = std::sync::mpsc::channel();
            let (client, guest) = proxied(true).await;
            let (upstream, server) = proxied(false).await;
            ends.send((guest.into_std().unwrap(), server.into_std().unwrap()))
                .unwrap();
            let peers = std::thread::spawn(move || {
                use std::io::{Read, Write};
                let (mut guest, mut server) = given.recv().unwrap();
                guest.set_nonblocking(false).unwrap();
                server.set_nonblocking(false).unwrap();
                let echo = std::thread::spawn(move || {
                    let mut bytes = vec![0; message];
                    for _ in 0..count {
                        server.read_exact(&mut bytes).unwrap();
                        server.write_all(&bytes[..message.min(64)]).unwrap();
                    }
                });
                let mut bytes = vec![5; message];
                for _ in 0..count {
                    guest.write_all(&bytes).unwrap();
                    guest.read_exact(&mut bytes[..message.min(64)]).unwrap();
                }
                drop(guest);
                echo.join().unwrap();
            });
            let (before, began) = (cpu(), Instant::now());
            let moved = Moved::default();
            if spliced {
                between(&client, &upstream, &moved, STILL).await.unwrap();
            } else {
                let (mut client, mut upstream) = (client, upstream);
                let copied = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                copied.unwrap();
            }
            let spent = cpu() - before;
            peers.join().unwrap();
            println!(
                "{name:>7} {}: {:6.2} us of CPU a message, {:.3} s a GiB, {:?} in all",
                if spliced { "relay" } else { " copy" },
                spent.as_secs_f64() * 1e6 / count as f64,
                spent.as_secs_f64() * f64::from(1 << 30) / (message * count) as f64,
                began.elapsed(),
            );
        }
    }
}
