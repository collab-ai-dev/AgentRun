use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_network_policy::{DenySet, FORWARD_SOURCE};
use parking_lot::Mutex;
use tokio::io::{DuplexStream, duplex};

use agentrun_node_channel::net::v1 as wire;

use bytes::Bytes;
use http::{Request, Response};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;

use super::*;
use crate::admission::tests::{admission, admit};
use crate::dns::{build_query, parse_response, rcode, rtype};
use crate::judge::Policy;
use crate::support::{https_with_ech, policy, response};
use crate::tls::tests::client_hello;

pub(crate) const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"]},
    {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
]}, "deny": []}"#;

/// How the fake upstream behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Behavior {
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
    /// Serves each connection by the upstream's script.
    Scripted,
}

/// Serves a connection, by its number from 0.
pub(crate) type Script =
    Box<dyn Fn(usize, DuplexStream) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub(crate) struct FakeUpstream {
    behavior: Behavior,
    pub(crate) script: Option<Script>,
    pub(crate) connects: Mutex<Vec<(SocketAddr, u32)>>,
    /// The source address each connect asked for.
    sources: Mutex<Vec<Option<std::net::Ipv4Addr>>>,
    /// The connects under way.
    dialing: AtomicUsize,
    /// The connections of a server that stopped reading which the worker still holds.
    pub(crate) stalled: Arc<AtomicUsize>,
}

/// Counts a connect while its future lives.
struct UnderWay<'a>(&'a AtomicUsize);

impl Drop for UnderWay<'_> {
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

    async fn connect(&self, destination: SocketAddr, dial: Dial) -> io::Result<DuplexStream> {
        self.dialing.fetch_add(1, Ordering::SeqCst);
        let _under_way = UnderWay(&self.dialing);
        self.sources.lock().push(dial.source());
        let turn = {
            let mut connects = self.connects.lock();
            connects.push((destination, dial.mark()));
            connects.len() - 1
        };
        if self.behavior == Behavior::Silent {
            std::future::pending::<()>().await;
        }
        let (ours, mut theirs) = duplex(64 * 1024);
        if let Some(script) = &self.script {
            tokio::spawn(script(turn, theirs));
            return Ok(ours);
        }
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
                Behavior::Silent | Behavior::Scripted => {}
            }
        });
        Ok(ours)
    }
}

#[derive(Default)]
pub(crate) struct FakeDns {
    asked: AtomicUsize,
    /// The servers asked.
    servers: Mutex<Vec<SocketAddr>>,
}

impl DnsTransport for FakeDns {
    async fn udp(&self, server: SocketAddr, query: &[u8]) -> io::Result<Vec<u8>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.servers.lock().push(server);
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

pub(crate) fn flow_context(
    policy: Policy,
    behavior: Behavior,
    original: &str,
    max_flows: u32,
) -> FlowContext<FakeUpstream, FakeDns> {
    let judge = Judge {
        denials: Arc::new(DenySet::of_lists("", "203.0.113.0/24", &[]).unwrap()),
        policy: Arc::new(policy),
    };
    let settings = WorkerSettings {
        inspect_timeout_ms: 200,
        ..WorkerSettings::default()
    };
    FlowContext {
        admission: Arc::new(admission(&admit(9), judge, max_flows).unwrap()),
        original: original.parse().unwrap(),
        settings: Arc::new(settings),
        resolver: Arc::new(Resolver::new(
            "192.0.2.53:53".parse().unwrap(),
            Duration::from_secs(1),
        )),
        upstream: Arc::new(FakeUpstream {
            behavior,
            script: None,
            connects: Mutex::new(Vec::new()),
            sources: Mutex::default(),
            dialing: AtomicUsize::new(0),
            stalled: Arc::new(AtomicUsize::new(0)),
        }),
        dns: Arc::default(),
        audit: None,
        flow: 1,
        course: Course::default(),
        live: None,
    }
}

pub(crate) async fn run(
    context: FlowContext<FakeUpstream, FakeDns>,
    send: &[u8],
) -> (FlowEnd, Vec<u8>) {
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

/// A lookup tells whoever serves the zone what the guest wrote in the name.
#[tokio::test]
async fn a_name_that_the_policy_refuses_is_never_asked_about() {
    let names = r#"{"allow": {"mode": "rules", "rules": [
        {"transport": "tcp", "domains": ["allowed.test"]}
    ]}, "deny": []}"#;
    let hello = |name| client_hello(Some(name), false);
    let request = |host: &str| format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n").into_bytes();
    let (https, http) = ("192.0.2.10:443", "192.0.2.10:80");
    for (original, sent, asked) in [
        (https, hello("secret.attacker.test"), 0),
        (http, request("secret.attacker.test"), 0),
        (http, request("allowed.test:81"), 0),
        (https, hello("allowed.test"), 1),
        (http, request("allowed.test"), 1),
    ] {
        let context = flow_context(policy(names), Behavior::Http, original, 8);
        let dns = Arc::clone(&context.dns);
        run(context, &sent).await;
        assert_eq!(dns.asked.load(Ordering::SeqCst), asked);
    }
}

/// The node may take the address of a network's server after the admission: 192.0.2.64 is its own.
#[tokio::test]
async fn a_server_that_became_the_node_s_is_asked_no_more() {
    let asking = |servers: &[&str]| {
        let mut policy = policy(POLICY);
        policy.dns_servers = servers.iter().map(|s| s.parse().unwrap()).collect();
        flow_context(policy, Behavior::Echo, "192.0.2.10:443", 8)
    };
    let query = dns::build_query(7, "allowed.test", rtype::A);
    let code = |answer: Option<Vec<u8>>| dns::parse_response(&answer.unwrap()).unwrap().rcode;
    let context = asking(&["192.0.2.64:53", "[64:ff9b::cb00:7101]:53", "192.0.2.65:53"]);
    let answer = context.answer_dns(&query, true).await;
    assert_eq!(code(answer), rcode::NOERROR);
    let left: SocketAddr = "192.0.2.65:53".parse().unwrap();
    assert_eq!(context.dns.servers.lock()[..], [left]);
    // Where none is left nobody is asked, the node's own resolver neither.
    let context = asking(&["192.0.2.64:53"]);
    let answer = context.answer_dns(&query, true).await;
    assert_eq!(code(answer), rcode::REFUSED);
    let dns = Arc::clone(&context.dns);
    let (end, _) = run(context, &client_hello(Some("allowed.test"), false)).await;
    assert_eq!(end, FlowEnd::Refused(Denial::Resolution));
    assert_eq!(dns.asked.load(Ordering::SeqCst), 0);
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
    // The kernel lets a worker reach loopback from this address alone, and no other flow has it.
    assert_eq!(upstream.sources.lock()[..], [Some(FORWARD_SOURCE)]);
    let guests = flow_context(Policy::allow_all(), Behavior::Echo, "192.0.2.100:22", 8);
    let upstream = Arc::clone(&guests.upstream);
    run(guests, b"x").await;
    assert_eq!(upstream.sources.lock()[..], [None]);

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

/// A connection for DNS costs its place while it asks, and no longer.
#[tokio::test(start_paused = true)]
async fn dns_over_tcp_takes_no_message_that_is_no_query_and_waits_for_none() {
    let query = build_query(5, "allowed.test", rtype::A);
    let mut asks = (query.len() as u16).to_be_bytes().to_vec();
    asks.extend_from_slice(&query);
    let part = [&4_095u16.to_be_bytes()[..], b"x"].concat();
    for (said, answers, closed_after) in [
        (&[0xff, 0xff][..], 0, Duration::ZERO),
        (&[0x10, 0x01], 0, Duration::ZERO),
        (&[0, 11], 0, Duration::ZERO),
        (&part, 0, DNS_QUERY),
        (&[], 0, DNS_IDLE),
        (&asks, 2, DNS_IDLE),
    ] {
        let context = flow_context(policy(POLICY), Behavior::Echo, "169.254.0.21:53", 8);
        let flows = Arc::clone(&context.admission.budget.flows);
        let (client, mut guest) = duplex(4096);
        let flow = tokio::spawn(context.serve_tcp(client, None));
        for _ in 0..answers {
            tokio::time::sleep(Duration::from_secs(3)).await;
            guest.write_all(said).await.unwrap();
            let length = guest.read_u16().await.unwrap();
            let mut answer = vec![0u8; usize::from(length)];
            guest.read_exact(&mut answer).await.unwrap();
            assert_eq!(parse_response(&answer).unwrap().id, 5);
        }
        let since = Instant::now();
        if answers == 0 {
            guest.write_all(said).await.unwrap();
        }
        assert_eq!(flow.await.unwrap(), FlowEnd::Dns);
        assert_eq!(since.elapsed().as_secs(), closed_after.as_secs());
        assert_eq!(flows.taken(), 0);
    }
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

/// An audit file of a test, and the records in it.
pub(crate) struct Trail {
    directory: tempfile::TempDir,
    log: Arc<crate::audit::AuditLog>,
}

impl Trail {
    pub(crate) fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("audit");
        let log = Arc::new(crate::audit::AuditLog::open(&file, "w", 1 << 20, 64).unwrap());
        Trail { directory, log }
    }

    /// `context` as the flow `flow`, its records kept here.
    pub(crate) fn of(
        &self,
        flow: u64,
        mut context: FlowContext<FakeUpstream, FakeDns>,
    ) -> FlowContext<FakeUpstream, FakeDns> {
        context.audit = Some(Arc::clone(&self.log));
        context.flow = flow;
        context
    }

    /// The records, once every flow let go of the log.
    pub(crate) async fn records(self) -> Vec<serde_json::Value> {
        let mut log = self.log;
        loop {
            match Arc::try_unwrap(log) {
                Ok(log) => break log.close(),
                Err(held) => log = held,
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let file = crate::audit::audit_path(&self.directory.path().join("audit"), "w");
        let text = std::fs::read_to_string(file).unwrap();
        let lines = text.lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }
}

/// What the records of `flow` say, each as its event, its protocol, and its decision or, of an
/// end, the reason or the status.
pub(crate) fn said_of(records: &[serde_json::Value], flow: u64) -> Vec<String> {
    let of = records.iter().filter(|record| record["flow"] == flow);
    of.map(|record| {
        let text = |field: &str| record[field].as_str().unwrap_or_default().to_owned();
        let status = record["status"].as_u64().map(|status| status.to_string());
        let what = text("decision") + &text("reason") + &status.unwrap_or_default();
        assert_eq!(record["duration"].is_u64(), record["event"] == "end");
        format!("{} {} {what}", text("event"), text("protocol"))
            .trim_end()
            .to_owned()
    })
    .collect()
}

/// A policy that audits, and allows one name and one address.
pub(crate) const AUDITED: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["allowed.test"]},
    {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
]}, "deny": [], "audit": "metadata"}"#;

#[tokio::test(start_paused = true)]
async fn every_allowed_flow_has_one_end_however_it_ends() {
    let trail = Trail::new();
    let context = |flow, behavior, original| {
        trail.of(flow, flow_context(policy(AUDITED), behavior, original, 8))
    };
    let hello = client_hello(Some("allowed.test"), false);
    run(context(1, Behavior::Echo, "192.0.2.10:443"), &hello).await;
    // Nobody answers its connect.
    let (end, _) = run(context(2, Behavior::Silent, "192.0.2.100:22"), b"\x01x").await;
    assert_eq!(end, FlowEnd::Unreachable);
    // Cut before its guest said a word, and once it is known but not connected.
    for (flow, original, said) in [
        (3, "192.0.2.100:22", &[][..]),
        (4, "192.0.2.10:443", &hello),
    ] {
        let context = context(flow, Behavior::Silent, original);
        let (upstream, cut) = (Arc::clone(&context.upstream), context.admission.cut.clone());
        let (client, mut guest) = duplex(4_096);
        let served = tokio::spawn(context.serve_tcp(client, None));
        guest.write_all(said).await.unwrap();
        dialing(&upstream, 1).await;
        cut.cancel();
        assert_eq!(served.await.unwrap(), FlowEnd::Cut);
    }
    // Its connect stands before the guest says what it speaks.
    let late = context(5, Behavior::Echo, "192.0.2.100:443");
    let (client, mut guest) = duplex(4_096);
    let served = tokio::spawn(late.serve_tcp(client, None));
    tokio::time::sleep(Duration::from_secs(1)).await;
    guest.write_all(&client_hello(None, false)).await.unwrap();
    drop(guest);
    served.await.unwrap();
    // Refused ones, before and after it is known what they speak.
    run(context(6, Behavior::Echo, "203.0.113.9:22"), b"x").await;
    let other = client_hello(Some("other.test"), false);
    run(context(7, Behavior::Echo, "192.0.2.10:443"), &other).await;

    let records = trail.records().await;
    let said = |flow| said_of(&records, flow);
    assert_eq!(said(1), ["decision tls allow", "end tls"]);
    assert_eq!(said(2), ["decision tcp allow", "end tcp unreachable"]);
    assert_eq!(said(3), ["decision tcp allow", "end tcp cut"]);
    assert_eq!(said(4), ["decision tls allow", "end tls cut"]);
    assert_eq!(said(5)[0], "decision tls allow");
    assert!(said(5)[1].starts_with("end tls"), "{:?}", said(5));
    assert_eq!(said(5).len(), 2);
    assert_eq!(said(6), ["decision tcp denydeny_set"]);
    assert_eq!(said(7), ["decision tls denyresolution_mismatch"]);
    let end = |flow| {
        let of = |record: &&serde_json::Value| record["flow"] == flow && record["event"] == "end";
        records.iter().find(of).unwrap()
    };
    let sent = hello.len() as u64;
    assert_eq!(end(1)["bytes_up"].as_u64(), Some(sent));
    assert_eq!(end(1)["bytes_down"].as_u64(), Some(sent));
    assert_eq!(end(2)["bytes_up"].as_u64(), Some(0));
    assert_eq!(end(2)["duration"].as_u64(), Some(10_000));
}

#[tokio::test]
async fn a_query_s_record_names_what_was_asked_also_where_it_is_refused() {
    let trail = Trail::new();
    let context = |flow, rules: &str| {
        let flow_of = flow_context(policy(rules), Behavior::Echo, "169.254.0.21:53", 8);
        trail.of(flow, flow_of)
    };
    let ask = async |flow, rules: &str, name: &str| {
        let context = context(flow, rules);
        let query = build_query(1, name, rtype::A);
        context.answer_dns(&query, true).await.unwrap();
    };
    let open = r#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#;
    // Without an address rule only the names of its rules may be asked about.
    let names = r#"{"allow": {"mode": "rules", "rules": [
        {"transport": "tcp", "domains": ["allowed.test"]}
    ]}, "deny": [], "audit": "metadata"}"#;
    ask(1, names, "allowed.test").await;
    ask(2, names, "denied.test").await;
    ask(3, open, "rebind.test").await;
    let records = trail.records().await;
    assert_eq!(said_of(&records, 1), ["decision dns allow"]);
    assert_eq!(records[0]["answers"], serde_json::json!(["192.0.2.10"]));
    assert_eq!(said_of(&records, 2), ["decision dns denydns_query_denied"]);
    assert_eq!(records[1]["name"], "denied.test");
    assert_eq!(said_of(&records, 3), ["decision dns denydns_answer_denied"]);
    assert_eq!(records[2]["name"], "rebind.test");
}

/// The audit records of what `contexts` ran, each with the bytes its guest sent.
async fn audited(
    contexts: Vec<(FlowContext<FakeUpstream, FakeDns>, Vec<u8>)>,
) -> Vec<serde_json::Value> {
    let trail = Trail::new();
    for (flow, (context, send)) in (1..).zip(contexts) {
        let _ = run(trail.of(flow, context), &send).await;
    }
    trail.records().await
}

#[tokio::test]
async fn an_audited_decision_names_the_host_its_flow_claimed() {
    let http = |host: &str| {
        format!("HEAD / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").into_bytes()
    };
    let records = audited(vec![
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
    ])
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
    let admission = Arc::new(admission(&admit, context.judge(), 8).unwrap());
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
        up: send.len() as u64,
        down: received.len() as u64,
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
    let next = Arc::new(crate::support::binding(10, nothing));
    admission.sockets.prepare(next).unwrap();
    assert_eq!(admission.sockets.publish().unwrap().kept, 1);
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
