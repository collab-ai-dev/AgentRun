use std::sync::atomic::AtomicUsize;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};

use super::*;
use crate::flow::tests::{
    AUDITED, Behavior, FakeDns, FakeUpstream, POLICY, Trail, flow_context, run, said_of,
};
use crate::live::Marked;
use crate::places::FlowRefusal;
use crate::support::policy;

type Context = FlowContext<FakeUpstream, FakeDns>;

fn context(behavior: Behavior) -> Context {
    flow_context(policy(POLICY), behavior, "192.0.2.10:80", 8)
}

/// A flow to a server whose connections `serve` serves, each by its number from 0.
fn scripted<F>(serve: impl Fn(usize, DuplexStream) -> F + Send + Sync + 'static) -> Context
where
    F: Future<Output = ()> + Send + 'static,
{
    let mut context = context(Behavior::Scripted);
    let script: crate::flow::tests::Script =
        Box::new(move |turn, stream| Box::pin(serve(turn, stream)));
    Arc::get_mut(&mut context.upstream).unwrap().script = Some(script);
    context
}

/// Reads up to the end of a head; nothing once the other side ended.
async fn head_of(stream: &mut (impl AsyncRead + Unpin)) -> Option<String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.ok()?);
    }
    Some(String::from_utf8(head).unwrap().to_ascii_lowercase())
}

/// Reads one answer whose length is announced: its status and its body.
async fn answer_of(stream: &mut (impl AsyncRead + Unpin)) -> Option<(u16, String)> {
    let head = head_of(stream).await?;
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.ok()?;
    Some((status, String::from_utf8(body).unwrap()))
}

const GET: &[u8] = b"GET /x HTTP/1.1\r\nHost: allowed.test\r\n\r\n";
const DENIED: &[u8] = b"GET /x HTTP/1.1\r\nHost: other.test\r\n\r\n";
const OK: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
const TOO_LARGE: &[u8] = b"HTTP/1.1 413 Payload Too Large\r\ncontent-length: 2\r\n\r\nno";

fn post(length: usize) -> Vec<u8> {
    let head =
        format!("POST /x HTTP/1.1\r\nHost: allowed.test\r\nContent-Length: {length}\r\n\r\n");
    head.into_bytes()
}

#[tokio::test]
async fn http_requests_are_checked_one_by_one() {
    let context = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 8);
    let request =
        b"GET http://Allowed.Test/x HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n";
    let (end, received) = run(context, request).await;
    assert_eq!(end, FlowEnd::Http);
    let text = String::from_utf8_lossy(&received);
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    assert!(text.contains("GET /x host=allowed.test"), "{text}");
    assert!(!text.contains("x-private"), "{text}");

    let denied = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 8);
    let request = b"GET / HTTP/1.1\r\nHost: other.test\r\nConnection: close\r\n\r\n";
    let (_, received) = run(denied, request).await;
    assert!(String::from_utf8_lossy(&received).starts_with("HTTP/1.1 403"));

    let malformed = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 8);
    let request =
        b"GET / HTTP/1.1\r\nHost: allowed.test\r\nUpgrade: h2c\r\nConnection: close\r\n\r\n";
    let (_, received) = run(malformed, request).await;
    assert!(String::from_utf8_lossy(&received).starts_with("HTTP/1.1 400"));
}

#[tokio::test]
async fn an_inspected_http_connection_holds_two_places_while_it_is_open() {
    let context = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 2);
    let flows = Arc::clone(&context.admission.budget.flows);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    guest
        .write_all(b"GET /x HTTP/1.1\r\nHost: allowed.test\r\n\r\n")
        .await
        .unwrap();
    assert_eq!(guest.read_u8().await.unwrap(), b'H');
    assert_eq!(flows.taken(), 2);
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    assert_eq!(flows.taken(), 0);

    // With one place left it is refused once it is known to be HTTP.
    let context = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 1);
    let flows = Arc::clone(&context.admission.budget.flows);
    let request = b"GET /x HTTP/1.1\r\nHost: allowed.test\r\n\r\n";
    let (end, received) = run(context, request).await;
    assert_eq!(
        end,
        FlowEnd::Refused(Denial::Flows(FlowRefusal::SandboxFlows))
    );
    assert!(received.is_empty());
    assert_eq!(flows.taken(), 0);
}

/// A server that takes no more of an upload keeps nothing of a flow whose guest is gone.
#[tokio::test]
async fn the_upstream_connection_of_an_http_flow_ends_with_its_guest() {
    let context = flow_context(policy(POLICY), Behavior::StopsReading, "192.0.2.10:80", 2);
    let flows = Arc::clone(&context.admission.budget.flows);
    let stalled = Arc::clone(&context.upstream.stalled);
    let (client, guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let (mut reads, mut writes) = tokio::io::split(guest);
    writes
        .write_all(b"POST /x HTTP/1.1\r\nHost: allowed.test\r\nContent-Length: 1000000000\r\n\r\n")
        .await
        .unwrap();
    // It uploads until nothing takes more.
    let mut blocked = false;
    for _ in 0..4_096 {
        let part = writes.write_all(&[b'u'; 1_024]);
        if tokio::time::timeout(Duration::from_millis(200), part)
            .await
            .is_err()
        {
            blocked = true;
            break;
        }
    }
    assert!(blocked);
    assert_eq!(reads.read_u8().await.unwrap(), b'H');
    assert_eq!(stalled.load(Ordering::SeqCst), 1);
    drop((reads, writes));
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    assert_eq!(flows.taken(), 0);
    let mut waits = 0;
    while stalled.load(Ordering::SeqCst) > 0 {
        assert!(waits < 200, "the worker holds the upstream connection");
        waits += 1;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_request_head_past_the_buffer_is_refused() {
    let head = |bytes: usize| {
        let mut request =
            b"GET /x HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n".to_vec();
        for line in 0..bytes / 1_024 {
            request.extend_from_slice(format!("x-{line:05}: {}\r\n", "a".repeat(1_013)).as_bytes());
        }
        request.extend_from_slice(b"\r\n");
        request
    };
    let served = |request: Vec<u8>| async move {
        let context = flow_context(policy(POLICY), Behavior::Http, "192.0.2.10:80", 8);
        let (client, guest) = duplex(4096);
        let flow = tokio::spawn(context.serve_tcp(client, None));
        let (mut reads, mut writes) = tokio::io::split(guest);
        // The worker may close before it read the head to its end.
        let sent = tokio::spawn(async move {
            let _ = writes.write_all(&request).await;
        });
        let mut received = Vec::new();
        let _ = reads.read_to_end(&mut received).await;
        sent.await.unwrap();
        assert_eq!(flow.await.unwrap(), FlowEnd::Http);
        String::from_utf8_lossy(&received).into_owned()
    };
    let text = served(head(24 * 1_024)).await;
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    let text = served(head(64 * 1_024)).await;
    assert!(text.starts_with("HTTP/1.1 431"), "{text}");
}

/// The version and the end of the upstream's connection are that hop's: the guest's connection
/// takes the next request, which goes to a connection of its own.
#[tokio::test]
async fn an_upstream_of_http_1_0_does_not_end_the_guests_connection() {
    let context = flow_context(policy(POLICY), Behavior::Http10, "192.0.2.10:80", 8);
    let upstream = Arc::clone(&context.upstream);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    for turn in 0..20 {
        guest
            .write_all(b"GET / HTTP/1.1\r\nHost: allowed.test\r\n\r\n")
            .await
            .unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"0\r\n\r\n") {
            answer.push(guest.read_u8().await.unwrap());
        }
        let answer = String::from_utf8_lossy(&answer).to_ascii_lowercase();
        assert!(answer.starts_with("http/1.1 200 "), "{turn}: {answer}");
        assert!(answer.contains("of 1.0"), "{turn}: {answer}");
        assert!(!answer.contains("connection: close"), "{turn}: {answer}");
        assert_eq!(upstream.connects.lock().len(), turn + 1);
    }
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
}

#[tokio::test]
async fn an_http_answer_that_breaks_off_does_not_look_whole() {
    let mut context = flow_context(policy(POLICY), Behavior::BreaksOff, "192.0.2.10:80", 8);
    let (client, mut guest) = crate::relay::tests::pair().await;
    let admission = Arc::clone(&context.admission);
    let cut = admission.cut.child_token();
    let side = crate::sys::descriptor_of(&client).map(|socket| Marked::new(socket, 9));
    context.live = Some(admission.sockets.register(side, cut));
    let flow = tokio::spawn(context.serve_tcp(client, None));
    guest
        .write_all(b"GET / HTTP/1.1\r\nHost: allowed.test\r\n\r\n")
        .await
        .unwrap();
    let mut heard = Vec::new();
    let ended = guest.read_to_end(&mut heard).await;
    // Another kernel may drop what came before the reset, and Linux delivers both.
    assert!(ended.is_err(), "a clean end after {} bytes", heard.len());
    if cfg!(target_os = "linux") {
        assert!(heard.ends_with(b"ten bytes."), "{} bytes", heard.len());
    }
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    assert_eq!(admission.budget.flows.taken(), 0);
}

/// The answer to an upload may come before the server read it, and the connection goes on.
#[tokio::test]
async fn an_answer_before_the_end_of_an_upload_costs_no_later_request() {
    const BODY: usize = 256 * 1_024;
    let context = scripted(|_, mut stream| async move {
        while head_of(&mut stream).await.is_some() {
            stream.write_all(TOO_LARGE).await.unwrap();
            stream.read_exact(&mut vec![0u8; BODY]).await.unwrap();
        }
    });
    let upstream = Arc::clone(&context.upstream);
    let (client, guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let (mut reads, mut writes) = tokio::io::split(guest);
    for turn in 0..10 {
        let upload = async {
            writes.write_all(&post(BODY)).await.unwrap();
            writes.write_all(&vec![b'u'; BODY]).await.unwrap();
        };
        let ((), answer) = tokio::join!(upload, answer_of(&mut reads));
        assert_eq!(answer.unwrap(), (413, "no".to_owned()), "{turn}");
    }
    assert_eq!(upstream.connects.lock().len(), 1);
    drop((reads, writes));
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
}

/// A server that has answered and takes no more of the upload holds neither the guest's
/// connection nor its places.
#[tokio::test(start_paused = true)]
async fn an_upload_that_its_server_does_not_read_ends_with_its_answer() {
    let context = scripted(|_, mut stream| async move {
        head_of(&mut stream).await.unwrap();
        stream.write_all(TOO_LARGE).await.unwrap();
        std::future::pending::<()>().await;
    });
    let flows = Arc::clone(&context.admission.budget.flows);
    let (client, guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let (mut reads, mut writes) = tokio::io::split(guest);
    let sent = tokio::spawn(async move {
        writes.write_all(&post(8 << 20)).await.unwrap();
        let _ = writes.write_all(&vec![b'u'; 8 << 20]).await;
    });
    assert_eq!(answer_of(&mut reads).await.unwrap(), (413, "no".to_owned()));
    let since = Instant::now();
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    assert!(since.elapsed() <= 2 * UNREAD, "{:?}", since.elapsed());
    assert_eq!(flows.taken(), 0);
    sent.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_server_that_does_not_answer_a_connect_delays_no_refusal_and_is_asked_once() {
    let context = context(Behavior::Silent);
    let upstream = Arc::clone(&context.upstream);
    let bound = context.settings.connect_timeout();
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let started = Instant::now();
    guest.write_all(DENIED).await.unwrap();
    assert_eq!(answer_of(&mut guest).await.unwrap().0, 403);
    assert!(started.elapsed() < Duration::from_millis(100));

    guest.write_all(GET).await.unwrap();
    let unreachable = (502, "upstream_unreachable".to_owned());
    assert_eq!(answer_of(&mut guest).await.unwrap(), unreachable);
    assert_eq!(started.elapsed().as_secs(), bound.as_secs());
    assert_eq!(upstream.connects.lock().len(), 1);
    // The next request is another attempt.
    guest.write_all(GET).await.unwrap();
    assert_eq!(answer_of(&mut guest).await.unwrap(), unreachable);
    assert_eq!(upstream.connects.lock().len(), 2);
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
}

#[tokio::test(start_paused = true)]
async fn every_allowed_request_has_one_end_and_its_connection_has_none() {
    let trail = Trail::new();
    let context = |flow, behavior| {
        let context = flow_context(policy(AUDITED), behavior, "192.0.2.10:80", 8);
        trail.of(flow, context)
    };
    // Two requests and a refused one of a connection, then one that nobody answers.
    let closing = b"GET /x HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n";
    let asked = [GET, DENIED, closing].concat();
    run(context(1, Behavior::Http), &asked).await;
    run(context(2, Behavior::Silent), closing).await;
    // One that waits for its answer as its admission ends.
    let mut waiting = context(3, Behavior::Scripted);
    let script: crate::flow::tests::Script = Box::new(|_, mut stream| {
        Box::pin(async move {
            head_of(&mut stream).await;
            std::future::pending::<()>().await;
        })
    });
    Arc::get_mut(&mut waiting.upstream).unwrap().script = Some(script);
    let cut = waiting.admission.cut.clone();
    let (client, mut guest) = duplex(4_096);
    let served = tokio::spawn(waiting.serve_tcp(client, None));
    guest.write_all(GET).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    cut.cancel();
    assert_eq!(served.await.unwrap(), FlowEnd::Cut);

    let records = trail.records().await;
    assert_eq!(
        said_of(&records, 1),
        [
            "decision http allow",
            "end http 200",
            "decision http denyresolution_mismatch",
            "decision http allow",
            "end http 200",
        ]
    );
    assert_eq!(
        said_of(&records, 2),
        ["decision http allow", "end http upstream_unreachable"]
    );
    assert_eq!(
        said_of(&records, 3),
        ["decision http allow", "end http cut"]
    );
    let end = &records[1];
    assert_eq!(
        (&end["method"], &end["path"]),
        (&"GET".into(), &"/x".into())
    );
    assert!(end.get("headers").is_none());
}

/// A kept connection that ends as a request goes out on it: the server reads the request and
/// closes. What may be sent twice is, over a new connection, and nothing a third time.
#[tokio::test]
async fn a_request_on_a_connection_that_ends_is_sent_once_more_where_it_may_be() {
    let get = String::from_utf8(GET.to_vec()).unwrap();
    let with_body = [&post(2)[..], b"up"].concat();
    let no_body = get
        .replace("GET", "POST")
        .replace("\r\n\r\n", "\r\nContent-Length: 0\r\n\r\n");
    for (request, next_serves, status, seen) in [
        (get.clone().into_bytes(), true, 200, 3),
        (get.replace("GET", "DELETE").into_bytes(), true, 200, 3),
        (get.into_bytes(), false, 502, 3),
        (no_body.into_bytes(), true, 502, 2),
        (with_body, true, 502, 2),
    ] {
        let requests = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&requests);
        let context = scripted(move |turn, mut stream| {
            let count = Arc::clone(&count);
            async move {
                for request in 0.. {
                    if head_of(&mut stream).await.is_none() {
                        return;
                    }
                    count.fetch_add(1, Ordering::SeqCst);
                    if request > 0 || (turn > 0 && !next_serves) {
                        return;
                    }
                    stream.write_all(OK).await.unwrap();
                }
            }
        });
        let (client, mut guest) = duplex(4096);
        let flow = tokio::spawn(context.serve_tcp(client, None));
        guest.write_all(GET).await.unwrap();
        assert_eq!(answer_of(&mut guest).await.unwrap().0, 200);
        let named = String::from_utf8_lossy(&request).into_owned();
        guest.write_all(&request).await.unwrap();
        assert_eq!(answer_of(&mut guest).await.unwrap().0, status, "{named}");
        assert_eq!(requests.load(Ordering::SeqCst), seen, "{named}");
        drop(guest);
        assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    }
}

#[tokio::test(start_paused = true)]
async fn an_upstream_connection_is_kept_for_a_short_pause_alone() {
    let context = context(Behavior::Http);
    let upstream = Arc::clone(&context.upstream);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    for (pause, connects) in [(Duration::ZERO, 1), (KEPT / 2, 1), (KEPT * 2, 2)] {
        tokio::time::sleep(pause).await;
        guest.write_all(GET).await.unwrap();
        assert_eq!(answer_of(&mut guest).await.unwrap().0, 200);
        assert_eq!(upstream.connects.lock().len(), connects, "{pause:?}");
    }
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
}

/// A head that never ends and a connection that nobody uses give their places back.
#[tokio::test(start_paused = true)]
async fn a_connection_waits_for_the_head_of_a_request_for_a_bounded_time() {
    for first in [&b""[..], GET] {
        let context = context(Behavior::Http);
        let flows = Arc::clone(&context.admission.budget.flows);
        let (client, mut guest) = duplex(4096);
        let flow = tokio::spawn(context.serve_tcp(client, None));
        // Slow once it is known to be HTTP, and served.
        let (known, slow) = GET.split_at(20);
        guest.write_all(known).await.unwrap();
        for part in slow.chunks(3) {
            guest.write_all(part).await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(answer_of(&mut guest).await.unwrap().0, 200);
        if !first.is_empty() {
            guest.write_all(&first[..first.len() - 1]).await.unwrap();
        }
        let since = Instant::now();
        assert_eq!(flow.await.unwrap(), FlowEnd::Http);
        assert!(since.elapsed() <= HEAD_WITHIN, "{:?}", since.elapsed());
        assert_eq!(flows.taken(), 0);
    }
}

/// The library does not read the guest's connection while a request waits for its server, and a
/// guest that is gone holds no places for it.
#[tokio::test(start_paused = true)]
async fn a_guest_that_is_gone_ends_the_wait_for_its_server() {
    let mut context = scripted(|_, mut stream| async move {
        head_of(&mut stream).await.unwrap();
        std::future::pending::<()>().await;
    });
    let (client, mut guest) = crate::relay::tests::pair().await;
    let admission = Arc::clone(&context.admission);
    let cut = admission.cut.child_token();
    let side = crate::sys::descriptor_of(&client).map(|socket| Marked::new(socket, 9));
    context.live = Some(admission.sockets.register(side, cut));
    let upstream = Arc::clone(&context.upstream);
    guest.write_all(GET).await.unwrap();
    let flow = tokio::spawn(context.serve_tcp(client, None));
    while upstream.connects.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    guest.set_zero_linger().unwrap();
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Http);
    assert_eq!(admission.budget.flows.taken(), 0);
}
