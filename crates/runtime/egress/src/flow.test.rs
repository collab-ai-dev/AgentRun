use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::io::{DuplexStream, duplex};

use agentrun_node_channel::net::v1 as wire;

use super::*;
use crate::admission::tests::{admit, places};
use crate::dns::{build_query, parse_response, rcode, rtype};
use crate::judge::{Denials, Policy};
use crate::support::{https_with_ech, policy, response};
use crate::tls::tests::client_hello;

const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"]},
    {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
]}, "deny": []}"#;

/// How the fake upstream behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Behavior {
    Echo,
    SpeaksFirst,
    Http,
    /// Answers one request in HTTP/1.0 and ends the connection.
    Http10,
    /// Answers a request with a body that never ends, and reads nothing after its head.
    StopsReading,
    /// Announces an answer of 100 bytes and ends the connection after 10.
    BreaksOff,
    /// Speaks once its client has closed its side.
    SpeaksLast,
    /// Answers no connect.
    Silent,
}

struct FakeUpstream {
    behavior: Behavior,
    connects: Mutex<Vec<(SocketAddr, u32)>>,
    /// The connects under way.
    dialing: AtomicUsize,
    /// The connections of a server that stopped reading which the worker still holds.
    stalled: Arc<AtomicUsize>,
}

/// Counts a connect while its future lives.
struct Dial<'a>(&'a AtomicUsize);

impl Drop for Dial<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Upstream for FakeUpstream {
    type Stream = DuplexStream;

    fn holds(&self, address: std::net::IpAddr) -> bool {
        address == std::net::IpAddr::from([192, 0, 2, 64])
            || address == "2001:db8::64".parse::<std::net::IpAddr>().unwrap()
    }

    async fn connect(&self, destination: SocketAddr, mark: u32) -> io::Result<DuplexStream> {
        self.dialing.fetch_add(1, Ordering::SeqCst);
        let _dial = Dial(&self.dialing);
        self.connects.lock().push((destination, mark));
        if self.behavior == Behavior::Silent {
            std::future::pending::<()>().await;
        }
        let (ours, mut theirs) = duplex(64 * 1024);
        let behavior = self.behavior;
        let stalled = Arc::clone(&self.stalled);
        tokio::spawn(async move {
            match behavior {
                Behavior::Echo | Behavior::SpeaksFirst => {
                    if behavior == Behavior::SpeaksFirst {
                        let _ = theirs.write_all(b"220 hello\r\n").await;
                    }
                    let mut buffer = [0u8; 1024];
                    while let Ok(read) = theirs.read(&mut buffer).await {
                        if read == 0 || theirs.write_all(&buffer[..read]).await.is_err() {
                            break;
                        }
                    }
                }
                Behavior::Http => {
                    let service =
                        hyper::service::service_fn(|request: Request<Incoming>| async move {
                            let host = request.headers().get("host").cloned();
                            let text = format!(
                                "{} {} host={}",
                                request.method(),
                                request.uri(),
                                host.and_then(|h| h.to_str().ok().map(str::to_owned))
                                    .unwrap_or_default()
                            );
                            Ok::<_, std::convert::Infallible>(
                                Response::builder()
                                    .header("connection", "x-private")
                                    .header("x-private", "1")
                                    .body(http_body_util::Full::new(Bytes::from(text)))
                                    .unwrap(),
                            )
                        });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(theirs), service)
                        .await;
                }
                Behavior::Http10 => {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(theirs.read_u8().await.unwrap());
                    }
                    theirs
                        .write_all(b"HTTP/1.0 200 OK\r\nserver: old\r\n\r\nof 1.0")
                        .await
                        .unwrap();
                }
                Behavior::StopsReading => {
                    stalled.fetch_add(1, Ordering::SeqCst);
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(theirs.read_u8().await.unwrap());
                    }
                    let _ = theirs
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000000000\r\n\r\n")
                        .await;
                    while theirs.write_all(&[b'x'; 1_024]).await.is_ok() {}
                    stalled.fetch_sub(1, Ordering::SeqCst);
                }
                Behavior::BreaksOff => {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(theirs.read_u8().await.unwrap());
                    }
                    let _ = theirs
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\nten bytes.")
                        .await;
                }
                Behavior::SpeaksLast => {
                    let _ = theirs.read_to_end(&mut Vec::new()).await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let _ = theirs.write_all(b"ten bytes.").await;
                }
                Behavior::Silent => {}
            }
        });
        Ok(ours)
    }
}

struct FakeDns {
    asked: AtomicUsize,
}

impl DnsTransport for FakeDns {
    async fn udp(&self, _server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let parsed = dns::parse_query(query).map_err(|_| io::ErrorKind::InvalidData)?;
        let answers: Vec<crate::support::Answer<'_>> =
            match (parsed.question.name.as_str(), parsed.question.qtype) {
                ("allowed.test", rtype::A) => {
                    vec![("allowed.test", rtype::A, 60, vec![192, 0, 2, 10])]
                }
                ("rebind.test", rtype::A) => {
                    vec![("rebind.test", rtype::A, 60, vec![203, 0, 113, 9])]
                }
                ("allowed.test", rtype::HTTPS) => {
                    vec![("allowed.test", rtype::HTTPS, 60, https_with_ech())]
                }
                _ => vec![],
            };
        Ok(response(query, rcode::NOERROR, &answers))
    }

    async fn tcp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        self.udp(server, query).await
    }
}

fn flow_context(
    policy: Policy,
    behavior: Behavior,
    original: &str,
    max_flows: u32,
) -> FlowContext<FakeUpstream, FakeDns> {
    let judge = Judge {
        denials: Arc::new(Denials::of_lists("", "203.0.113.0/24").unwrap()),
        policy: Arc::new(policy),
    };
    let settings = WorkerSettings {
        inspect_timeout_ms: 200,
        ..WorkerSettings::default()
    };
    FlowContext {
        admission: Arc::new(Admission::from_admit(&admit(9), judge, places(max_flows), 0).unwrap()),
        original: original.parse().unwrap(),
        settings: Arc::new(settings),
        resolver: Arc::new(Resolver::new(
            "192.0.2.53:53".parse().unwrap(),
            Duration::from_secs(1),
        )),
        upstream: Arc::new(FakeUpstream {
            behavior,
            connects: Mutex::new(Vec::new()),
            dialing: AtomicUsize::new(0),
            stalled: Arc::new(AtomicUsize::new(0)),
        }),
        dns: Arc::new(FakeDns {
            asked: AtomicUsize::new(0),
        }),
        audit: None,
        flow: 1,
        course: Course::default(),
        live: None,
    }
}

async fn run(context: FlowContext<FakeUpstream, FakeDns>, send: &[u8]) -> (FlowEnd, Vec<u8>) {
    let (client, mut guest) = duplex(64 * 1024);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    guest.write_all(send).await.unwrap();
    guest.shutdown().await.unwrap();
    let mut received = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), guest.read_to_end(&mut received)).await;
    (flow.await.unwrap(), received)
}

/// Waits, for at most 5 s, until `count` connects of `upstream` are under way.
async fn dialing(upstream: &FakeUpstream, count: usize) {
    for _ in 0..500 {
        if upstream.dialing.load(Ordering::SeqCst) == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{} connects are under way, not {count}",
        upstream.dialing.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn a_connect_ends_with_the_guest_it_was_for() {
    let context = flow_context(policy(POLICY), Behavior::Silent, "192.0.2.100:80", 8);
    let upstream = Arc::clone(&context.upstream);
    let cut = context.admission.cut.clone();
    let (client, _guest) = duplex(1024);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    dialing(&upstream, 1).await;
    cut.cancel();
    assert_eq!(flow.await.unwrap(), FlowEnd::Cut);
    dialing(&upstream, 0).await;
    assert_eq!(upstream.connects.lock().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_connect_nobody_answers_ends_within_its_bound() {
    let context = flow_context(policy(POLICY), Behavior::Silent, "192.0.2.100:80", 8);
    let upstream = Arc::clone(&context.upstream);
    let bound = context.settings.connect_timeout();
    let (client, _guest) = duplex(1024);
    let started = Instant::now();
    let end = tokio::time::timeout(bound * 2, context.serve_tcp(client, None))
        .await
        .unwrap();
    assert_eq!(end, FlowEnd::Unreachable);
    assert_eq!(started.elapsed().as_secs(), bound.as_secs());
    assert_eq!(upstream.dialing.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_address_authorized_opaque_flow_is_relayed_with_its_mark() {
    let context = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.100:22", 8);
    let upstream = Arc::clone(&context.upstream);
    let (end, received) = run(context, b"\x00binary").await;
    assert!(matches!(end, FlowEnd::Relayed { .. }), "{end:?}");
    assert_eq!(received, b"\x00binary");
    assert_eq!(
        upstream.connects.lock()[0],
        ("192.0.2.100:22".parse().unwrap(), 9)
    );
}

#[tokio::test]
async fn an_unauthorized_flow_that_is_not_recognized_is_refused() {
    let context = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.7:22", 8);
    let upstream = Arc::clone(&context.upstream);
    let (end, received) = run(context, b"SSH-2.0-x\r\n").await;
    assert_eq!(end, FlowEnd::Refused(Denial::Unrecognized));
    assert!(received.is_empty());
    assert!(upstream.connects.lock().is_empty(), "nothing went upstream");
}

#[tokio::test]
async fn the_deny_set_refuses_before_any_byte() {
    let context = flow_context(Policy::allow_all(), Behavior::Echo, "203.0.113.5:443", 8);
    let (end, _) = run(context, b"").await;
    assert_eq!(end, FlowEnd::Refused(Denial::DenySet));
}

#[tokio::test]
async fn tls_is_judged_by_its_server_name_through_the_resolver() {
    let hello = client_hello(Some("allowed.test"), true);
    let context = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.10:443", 8);
    let (end, received) = run(context, &hello).await;
    assert!(matches!(end, FlowEnd::Relayed { .. }), "{end:?}");
    assert_eq!(
        received, hello,
        "the ClientHello reached the upstream whole"
    );

    let elsewhere = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.11:443", 8);
    let (end, _) = run(elsewhere, &hello).await;
    assert_eq!(end, FlowEnd::Refused(Denial::Resolution));

    let cover = client_hello(Some("cover.test"), true);
    let refused = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.10:443", 8);
    let (end, _) = run(refused, &cover).await;
    assert_eq!(end, FlowEnd::Refused(Denial::Resolution));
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
    let text = served(head(64 * 1_024)).await;
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    let text = served(head(192 * 1_024)).await;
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
async fn a_server_that_speaks_first_makes_the_flow_opaque() {
    let context = flow_context(policy(POLICY), Behavior::SpeaksFirst, "192.0.2.100:25", 8);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let mut greeting = [0u8; 11];
    guest.read_exact(&mut greeting).await.unwrap();
    assert_eq!(&greeting, b"220 hello\r\n");
    guest.write_all(b"EHLO x\r\n").await.unwrap();
    let mut echoed = [0u8; 8];
    guest.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"EHLO x\r\n");
    drop(guest);
    assert!(matches!(flow.await.unwrap(), FlowEnd::Relayed { .. }));
}

/// A client that only listens closes its side at once: `nc host port < /dev/null`.
#[tokio::test]
async fn a_client_that_says_nothing_hears_its_server() {
    let context = flow_context(policy(POLICY), Behavior::SpeaksLast, "192.0.2.100:25", 8);
    let upstream = Arc::clone(&context.upstream);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    // The flow has its upstream before the client's end.
    while upstream.connects.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    guest.shutdown().await.unwrap();
    let mut heard = Vec::new();
    guest.read_to_end(&mut heard).await.unwrap();
    assert_eq!(heard, b"ten bytes.");
    let whole = FlowEnd::Relayed {
        up: 0,
        down: 10,
        broken: None,
    };
    assert_eq!(flow.await.unwrap(), whole);
}

#[tokio::test]
async fn an_http_answer_that_breaks_off_does_not_look_whole() {
    let mut context = flow_context(policy(POLICY), Behavior::BreaksOff, "192.0.2.10:80", 8);
    let (client, mut guest) = crate::relay::tests::pair().await;
    let admission = Arc::clone(&context.admission);
    let cut = admission.cut.child_token();
    context.live = Some(
        admission
            .sockets
            .register(crate::sys::descriptor_of(&client), cut),
    );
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

#[tokio::test]
async fn forwards_listeners_capacity_and_packet_bindings() {
    let none = || policy(r#"{"allow": {"mode": "none"}, "deny": []}"#);
    let forward = flow_context(none(), Behavior::Echo, "169.254.0.21:2049", 8);
    let upstream = Arc::clone(&forward.upstream);
    let (end, received) = run(forward, b"nfs").await;
    assert!(matches!(end, FlowEnd::Relayed { .. }));
    assert_eq!(received, b"nfs");
    assert_eq!(
        upstream.connects.lock()[0].0,
        "127.0.0.1:40000".parse().unwrap()
    );

    let listener = flow_context(Policy::allow_all(), Behavior::Echo, "10.240.0.1:15001", 8);
    assert_eq!(
        run(listener, b"").await.0,
        FlowEnd::Refused(Denial::Protocol("listener"))
    );

    let full = flow_context(Policy::allow_all(), Behavior::Echo, "192.0.2.100:22", 1);
    let _held = full.admission.budget.flows.take().unwrap();
    assert_eq!(
        run(full, b"x").await.0,
        FlowEnd::Refused(Denial::Flows(FlowRefusal::SandboxFlows))
    );

    let mut packet = policy(POLICY);
    packet.inspection = false;
    let by_address = flow_context(packet, Behavior::Echo, "192.0.2.100:443", 8);
    assert!(matches!(
        run(by_address, &client_hello(Some("x"), false)).await.0,
        FlowEnd::Relayed { .. }
    ));
}

#[tokio::test]
async fn a_retired_admission_cuts_its_flows() {
    let context = flow_context(policy(POLICY), Behavior::Echo, "192.0.2.100:22", 8);
    let cut = context.admission.cut.clone();
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    guest.write_all(b"\x01x").await.unwrap();
    let mut echoed = [0u8; 2];
    guest.read_exact(&mut echoed).await.unwrap();
    cut.cancel();
    let cut = FlowEnd::Relayed {
        up: 2,
        down: 0,
        broken: Some(Broken::Cut),
    };
    assert_eq!(flow.await.unwrap(), cut);
}

#[tokio::test]
async fn dns_is_answered_judged_or_refused() {
    let context = flow_context(policy(POLICY), Behavior::Echo, "169.254.0.21:53", 8);
    let allowed = build_query(1, "allowed.test", rtype::A);
    let answer = context.answer_dns(&allowed, true).await.unwrap();
    let parsed = parse_response(&answer).unwrap();
    assert_eq!(parsed.answers.len(), 1, "rcode {}", parsed.rcode);

    // A rule with no domain passes every query name (its answers are judged by address), so
    // the query refusal needs domain rules alone.
    let names_only = flow_context(
        policy(
            r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["allowed.test"]}]}, "deny": []}"#,
        ),
        Behavior::Echo,
        "169.254.0.21:53",
        8,
    );
    let denied = build_query(2, "denied.test", rtype::A);
    assert_eq!(
        parse_response(&names_only.answer_dns(&denied, true).await.unwrap())
            .unwrap()
            .rcode,
        rcode::REFUSED
    );

    let rebind_policy = policy(r#"{"allow": {"mode": "unrestricted"}, "deny": []}"#);
    let rebinding = flow_context(rebind_policy, Behavior::Echo, "169.254.0.21:53", 8);
    let rebound = build_query(3, "rebind.test", rtype::A);
    assert_eq!(
        parse_response(&rebinding.answer_dns(&rebound, true).await.unwrap())
            .unwrap()
            .rcode,
        rcode::REFUSED,
        "an answer naming a denied address is refused"
    );

    let ech = build_query(4, "allowed.test", rtype::HTTPS);
    let withheld = parse_response(&context.answer_dns(&ech, true).await.unwrap()).unwrap();
    assert!(withheld.answers.is_empty());
    assert_eq!(withheld.rcode, rcode::NOERROR);
    assert!(context.answer_dns(b"junk", true).await.is_none());
}

#[tokio::test]
async fn dns_over_tcp_is_framed() {
    let context = flow_context(policy(POLICY), Behavior::Echo, "169.254.0.21:53", 8);
    let (client, mut guest) = duplex(4096);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    let query = build_query(5, "allowed.test", rtype::A);
    guest
        .write_all(&(query.len() as u16).to_be_bytes())
        .await
        .unwrap();
    guest.write_all(&query).await.unwrap();
    let length = guest.read_u16().await.unwrap();
    let mut answer = vec![0u8; usize::from(length)];
    guest.read_exact(&mut answer).await.unwrap();
    assert_eq!(parse_response(&answer).unwrap().id, 5);
    drop(guest);
    assert_eq!(flow.await.unwrap(), FlowEnd::Dns);
}

#[tokio::test]
async fn an_audited_policy_records_decisions_and_ends_without_payloads() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("audit");
    let log = Arc::new(crate::audit::AuditLog::open(&file, "w", 1 << 20, 64).unwrap());
    let audited = policy(
        r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["allowed.test"]}]}, "deny": [], "audit": "metadata"}"#,
    );
    let mut context = flow_context(audited, Behavior::Echo, "192.0.2.10:443", 8);
    context.audit = Some(Arc::clone(&log));
    context.flow = 77;
    let hello = client_hello(Some("allowed.test"), false);
    let (end, _) = run(context, &hello).await;
    assert!(matches!(end, FlowEnd::Relayed { .. }));
    let mut refused = flow_context(
        policy(r#"{"allow": {"mode": "none"}, "deny": [], "audit": "metadata"}"#),
        Behavior::Echo,
        "192.0.2.7:22",
        8,
    );
    refused.audit = Some(Arc::clone(&log));
    let _ = run(refused, b"SSH-2.0-x").await;
    drop(log);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let text = std::fs::read_to_string(crate::audit::audit_path(&file, "w")).unwrap();
    let records: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(records.iter().any(|r| r["event"] == "decision"
        && r["protocol"] == "tls"
        && r["sni"] == "allowed.test"
        && r["flow"] == 77));
    assert!(records.iter().any(|r| r["event"] == "end"
        && r["protocol"] == "tls"
        && r["bytes_up"].as_u64() == Some(hello.len() as u64)));
    assert!(
        records
            .iter()
            .any(|r| r["decision"] == "deny" && r["reason"] == "unrecognized")
    );
    assert!(!text.contains("SSH-2.0"), "no record holds a payload");
}

/// The audit records of what `contexts` ran, each with the bytes its guest sent.
async fn audited(
    name: &str,
    contexts: Vec<(FlowContext<FakeUpstream, FakeDns>, Vec<u8>)>,
) -> Vec<serde_json::Value> {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("audit");
    let log = Arc::new(crate::audit::AuditLog::open(&file, name, 1 << 20, 64).unwrap());
    for (mut context, send) in contexts {
        context.audit = Some(Arc::clone(&log));
        let _ = run(context, &send).await;
    }
    // The writer ends once the last reference to the log is gone, which a task of a flow may
    // still hold for a moment.
    drop(log);
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::read_to_string(crate::audit::audit_path(&file, name))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[tokio::test]
async fn an_audited_decision_names_the_host_its_flow_claimed() {
    const AUDITED: &str = r#"{"allow": {"mode": "rules", "rules": [
        {"transport": "tcp", "domains": ["allowed.test"]},
        {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
    ]}, "deny": [], "audit": "metadata"}"#;
    let http = |host: &str| {
        format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").into_bytes()
    };
    let records = audited(
        "names",
        vec![
            (
                flow_context(policy(AUDITED), Behavior::Http, "192.0.2.10:80", 8),
                http("Allowed.Test"),
            ),
            (
                flow_context(policy(AUDITED), Behavior::Http, "192.0.2.10:80", 8),
                http("other.test"),
            ),
            (
                flow_context(policy(AUDITED), Behavior::Http, "192.0.2.100:80", 8),
                http("192.0.2.100"),
            ),
            (
                flow_context(policy(AUDITED), Behavior::Echo, "192.0.2.10:443", 8),
                client_hello(Some("allowed.test"), false),
            ),
            (
                flow_context(policy(AUDITED), Behavior::Echo, "192.0.2.10:443", 8),
                client_hello(Some("cover.test"), false),
            ),
        ],
    )
    .await;
    let decisions = |protocol: &str, decision: &str| -> Vec<&serde_json::Value> {
        records
            .iter()
            .filter(|r| {
                r["event"] == "decision" && r["protocol"] == protocol && r["decision"] == decision
            })
            .collect()
    };
    let allowed = decisions("http", "allow");
    assert_eq!(allowed.len(), 2, "{records:?}");
    assert_eq!(
        allowed[0]["name"], "allowed.test",
        "an allowed request names its normalized host"
    );
    assert_eq!(allowed[0]["method"], "HEAD");
    assert_eq!(allowed[0]["ip"], "192.0.2.10");
    assert!(
        allowed[1].get("name").is_none(),
        "a request to an address literal claims no name: {:?}",
        allowed[1]
    );
    let refused = decisions("http", "deny");
    assert_eq!(refused.len(), 1, "{records:?}");
    assert_eq!(
        refused[0]["name"], "other.test",
        "a refused request names the host it claimed"
    );
    let tls = decisions("tls", "allow");
    assert_eq!(tls.len(), 1, "{records:?}");
    assert_eq!(tls[0]["name"], "allowed.test");
    assert_eq!(tls[0]["sni"], "allowed.test");
    let cover = decisions("tls", "deny");
    assert_eq!(cover.len(), 1, "{records:?}");
    assert_eq!(cover[0]["sni"], "cover.test");
    assert!(
        cover[0].get("name").is_none(),
        "a name the flow did not prove is its SNI alone: {:?}",
        cover[0]
    );
}

#[tokio::test]
async fn the_export_port_is_served_by_the_worker_past_every_policy() {
    let mut context = flow_context(policy(POLICY), Behavior::Echo, "169.254.0.21:2048", 8);
    let mut admit = admit(9);
    admit.exports = Some(wire::Exports {
        guests: vec![crate::admission::tests::listener([169, 254, 0, 21], 2_048)],
        entries: Vec::new(),
    });
    let mut admission =
        Admission::from_admit(&admit, context.admission.judge.clone(), places(8), 0).unwrap();
    admission.exports = Some(crate::exports::ExportService::new());
    let admission = Arc::new(admission);
    let live = admission
        .sockets
        .register(None, admission.cut.child_token());
    context.admission = Arc::clone(&admission);
    context.live = Some(live);
    let upstream = Arc::clone(&context.upstream);
    // An NFS NULL call, record-marked.
    let record = crate::rpc::tests::call(77, 100_003, 3, 0, &[]);
    let mut send = ((record.len() as u32) | 0x8000_0000).to_be_bytes().to_vec();
    send.extend_from_slice(&record);
    let (end, received) = run(context, &send).await;
    let served = FlowEnd::Relayed {
        up: 0,
        down: 0,
        broken: None,
    };
    assert_eq!(end, served);
    assert_eq!(&received[4..8], &77u32.to_be_bytes(), "the reply's xid");
    assert!(upstream.connects.lock().is_empty(), "nothing went upstream");
}

#[tokio::test]
async fn a_forward_proves_the_node_among_the_live_sockets() {
    let mut context = flow_context(policy(POLICY), Behavior::Echo, "169.254.0.21:2049", 8);
    let admission = Arc::clone(&context.admission);
    context.live = Some(
        admission
            .sockets
            .register(None, admission.cut.child_token()),
    );
    let (client, mut guest) = duplex(64 * 1024);
    let flow = tokio::spawn(context.serve_tcp(client, None));
    guest.write_all(b"ping").await.unwrap();
    let mut echoed = [0u8; 4];
    guest.read_exact(&mut echoed).await.unwrap();
    // While it runs, a live update to a policy that allows nothing keeps it.
    let nothing = crate::support::judge(
        policy(
            r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["198.18.0.1/32"]}]}, "deny": []}"#,
        ),
        "",
    );
    let tag = |_: &std::os::fd::OwnedFd, _: u32| -> io::Result<()> { Ok(()) };
    let outcome = admission.sockets.prepare(9, 10, &nothing, &tag).unwrap();
    assert_eq!(outcome.kept, 1);
    guest.shutdown().await.unwrap();
    assert!(matches!(flow.await.unwrap(), FlowEnd::Relayed { .. }));
    assert!(admission.sockets.is_empty());
}

#[tokio::test]
async fn a_flow_to_an_address_the_node_holds_is_refused_before_any_connect() {
    for (original, send) in [
        ("192.0.2.64:22", b"\x00binary".to_vec()),
        ("192.0.2.64:443", client_hello(Some("allowed.test"), true)),
        (
            "192.0.2.64:80",
            b"GET / HTTP/1.1\r\nhost: allowed.test\r\n\r\n".to_vec(),
        ),
        ("[::ffff:192.0.2.64]:22", b"x".to_vec()),
        ("[64:ff9b::c000:240]:22", b"x".to_vec()),
        ("[2001:db8::64]:22", b"x".to_vec()),
    ] {
        let context = flow_context(Policy::allow_all(), Behavior::Echo, original, 8);
        let upstream = Arc::clone(&context.upstream);
        let (end, _) = run(context, &send).await;
        assert_eq!(end, FlowEnd::Refused(Denial::NodeAddress), "{original}");
        assert!(upstream.connects.lock().is_empty(), "{original}");
    }
    let context = flow_context(Policy::allow_all(), Behavior::Echo, "192.0.2.65:22", 8);
    let (end, _) = run(context, b"x").await;
    assert!(matches!(end, FlowEnd::Relayed { .. }), "{end:?}");
}
