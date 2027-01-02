use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_error::ErrorBody;
use agentrun_node_channel::net::v1 as wire;
use agentrun_ticket::{
    FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER,
    ForwardedMetadata, ForwardedScheme, ForwardingKey, TicketIssuer, TicketKind,
};
use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::sync::mpsc;

use super::*;
use crate::guest::{AGENT_PORT, DialCause, DialFailure, read_line};
use crate::headers::CAPABILITY_HEADER;
use crate::route::{DesktopSystem, Lifecycle, ResumeMode, SdkCredential, SdkRoute};
use crate::support::{
    Play, Programs, connect_ticket, in_state, ingress_ticket, issuer, run, running, sandbox,
};

const FORWARDING_KEY: [u8; 32] = [5; 32];

/// A guest behind a fake VMM socket: the agent port echoes; the forwarder answers its prelude
/// and serves HTTP/1.1 that describes what it received.
#[derive(Clone, Debug, Default)]
pub(crate) struct FakeGuest {
    pub(crate) refuse: Option<&'static str>,
    /// The agent takes the forward and the head of the request, and answers this in place of
    /// `OK`; an empty text closes the stream, and `...` answers nothing for ever.
    pub(crate) after_the_head: Option<&'static str>,
    pub(crate) unreachable: bool,
    /// The forwarder answers nothing.
    pub(crate) silent: bool,
    pub(crate) dials: Arc<AtomicUsize>,
    /// Holds every dial back until it has a permit.
    pub(crate) hold: Option<Arc<tokio::sync::Semaphore>>,
    /// Holds every dial back for so long.
    pub(crate) slow: Option<Duration>,
    /// The path and the daemon's credential of each request that reached the guest.
    pub(crate) reached: Arc<parking_lot::Mutex<Vec<(String, String)>>>,
    /// Runs programs on the agent port, which echoes without it.
    pub(crate) programs: Option<Arc<Programs>>,
}

impl GuestDial for FakeGuest {
    type Stream = DuplexStream;

    async fn dial(&self, _vsock: &Path, port: u32) -> Result<DuplexStream, DialFailure> {
        self.dials.fetch_add(1, Ordering::SeqCst);
        if self.unreachable {
            return Err(DialFailure::new(DialCause::NoSocket, "no VMM"));
        }
        if let Some(slow) = self.slow {
            tokio::time::sleep(slow).await;
        }
        if let Some(hold) = &self.hold {
            hold.acquire().await.unwrap().forget();
        }
        let (host, guest) = duplex(64 * 1024);
        if self.silent {
            tokio::spawn(async move {
                let _guest = guest;
                std::future::pending::<()>().await;
            });
            return Ok(host);
        }
        if let Some(programs) = self.programs.clone().filter(|_| port == AGENT_PORT) {
            tokio::spawn(programs.serve(guest));
            return Ok(host);
        }
        tokio::spawn(guest_side(
            guest,
            port,
            self.refuse,
            self.after_the_head,
            Arc::clone(&self.reached),
        ));
        Ok(host)
    }
}

type GuestBody = http_body_util::combinators::BoxBody<Bytes, io::Error>;

fn whole(body: Full<Bytes>) -> GuestBody {
    body.map_err(|never| match never {}).boxed()
}

/// A body that gives one piece and then nothing, or one piece after the other for ever.
fn endless(flood: bool) -> GuestBody {
    let (mut sender, body) = http_body_util::channel::Channel::<Bytes, io::Error>::new(1);
    tokio::spawn(async move {
        while sender
            .send_data(Bytes::from(vec![b'x'; 16 * 1024]))
            .await
            .is_ok()
        {
            if !flood {
                std::future::pending::<()>().await;
            }
        }
    });
    body.boxed()
}

async fn guest_side(
    mut stream: DuplexStream,
    port: u32,
    refuse: Option<&'static str>,
    after_the_head: Option<&'static str>,
    reached: Arc<parking_lot::Mutex<Vec<(String, String)>>>,
) {
    if port == AGENT_PORT {
        let mut buffer = [0u8; 1024];
        while let Ok(read) = stream.read(&mut buffer).await {
            if read == 0 || stream.write_all(&buffer[..read]).await.is_err() {
                break;
            }
        }
        return;
    }
    let Ok(line) = read_line(&mut stream).await else {
        return;
    };
    assert!(line.starts_with("FORWARD "), "{line}");
    if let Some(code) = refuse {
        let _ = stream.write_all(format!("ERR {code}\n").as_bytes()).await;
        return;
    }
    if let Some(answer) = after_the_head {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        if answer == "..." {
            std::future::pending::<()>().await;
        }
        let _ = stream.write_all(answer.as_bytes()).await;
        return;
    }
    if line == "FORWARD 7000" {
        // A raw port: echo.
        let _ = stream.write_all(b"OK\n").await;
        let mut buffer = [0u8; 1024];
        while let Ok(read) = stream.read(&mut buffer).await {
            if read == 0 || stream.write_all(&buffer[..read]).await.is_err() {
                break;
            }
        }
        return;
    }
    let _ = stream.write_all(b"OK\n").await;
    let service = service_fn(|mut request: Request<hyper::body::Incoming>| {
        let credential = request.headers().get("x-access-token");
        let credential = credential.map(|value| value.to_str().unwrap().to_owned());
        reached.lock().push((
            request.uri().path().to_owned(),
            credential.unwrap_or_default(),
        ));
        async move {
            if request.uri().path() == "/ws" {
                let key = request.headers()["sec-websocket-key"].clone();
                let version = request.headers()["sec-websocket-version"].clone();
                let upgrade = hyper::upgrade::on(&mut request);
                tokio::spawn(async move {
                    if let Ok(upgraded) = upgrade.await {
                        let mut io = TokioIo::new(upgraded);
                        let mut buffer = [0u8; 64];
                        while let Ok(read) = io.read(&mut buffer).await {
                            if read == 0 || io.write_all(&buffer[..read]).await.is_err() {
                                break;
                            }
                        }
                    }
                });
                let response = Response::builder()
                    .status(StatusCode::SWITCHING_PROTOCOLS)
                    .header("connection", "upgrade")
                    .header("upgrade", "websocket")
                    .header(
                        "sec-websocket-accept",
                        if key == "dGhlIHNhbXBsZSBub25jZQ==" {
                            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
                        } else {
                            "an answer to another key"
                        },
                    )
                    .header("sec-websocket-protocol", "chat")
                    .header("x-seen-version", version)
                    .body(Full::new(Bytes::new()))
                    .unwrap();
                return Ok::<_, io::Error>(response.map(whole));
            }
            match request.uri().path() {
                "/never" => return std::future::pending().await,
                "/hangup" => return Err(io::ErrorKind::ConnectionReset.into()),
                "/process.Process/List" => return std::future::pending().await,
                path @ ("/quiet"
                | "/flood"
                | "/process.Process/Start"
                | "/process.Process/Connect") => {
                    let flood = matches!(path, "/flood" | "/process.Process/Connect");
                    return Ok(Response::new(endless(flood)));
                }
                "/http10" => {
                    let mut response = Response::new(whole(Full::new(Bytes::from("of 1.0"))));
                    *response.version_mut() = http::Version::HTTP_10;
                    return Ok(response);
                }
                _ => {}
            }
            let mut seen = String::new();
            seen.push_str(&format!("{} {}\n", request.method(), request.uri()));
            let mut names: Vec<_> = request.headers().iter().collect();
            names.sort_by_key(|(name, _)| name.as_str().to_owned());
            for (name, value) in names {
                seen.push_str(&format!("{}: {}\n", name, value.to_str().unwrap_or("?")));
            }
            let body = request
                .into_body()
                .collect()
                .await
                .map(|b| b.to_bytes())
                .unwrap_or_default();
            seen.push_str(&format!("body: {}\n", String::from_utf8_lossy(&body)));
            let response = Response::builder()
                .header("set-cookie", "session=1")
                .header("x-agentrun-owner-not-here", "1")
                .header("x-access-token", "daemon-secret")
                .header("connection", "x-hidden")
                .header("x-hidden", "1")
                .body(whole(Full::new(Bytes::from(seen))))
                .unwrap();
            Ok(response)
        }
    });
    let _ = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
}

pub(crate) struct Harness {
    pub(crate) ingress: Arc<Ingress<FakeGuest>>,
    pub(crate) issuer: TicketIssuer,
    pub(crate) control: mpsc::Receiver<wire::FromNet>,
}

pub(crate) fn harness_with(config: IngressConfig, guest: FakeGuest) -> Harness {
    let (issuer, keys) = issuer();
    let table = Arc::new(RouteTable::new());
    let link = Arc::new(ControlLink::new());
    let (sender, control) = mpsc::channel(64);
    link.attach(1, sender);
    let ingress = Arc::new(Ingress::new(
        config,
        table,
        link,
        keys,
        ForwardingKey::new(&FORWARDING_KEY).into(),
        guest,
    ));
    Harness {
        ingress,
        issuer,
        control,
    }
}

pub(crate) fn harness() -> Harness {
    let config = IngressConfig {
        handshake_timeout: Duration::from_millis(500),
        ..IngressConfig::default()
    };
    harness_with(config, FakeGuest::default())
}

fn agent_request(token: &str) -> Request<Full<Bytes>> {
    Request::builder()
        .uri(format!("/v1/sandboxes/{}/agent", sandbox(1)))
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Full::new(Bytes::new()))
        .unwrap()
}

/// A forwarded request as the public ingress sends it.
pub(crate) fn forwarded_request(
    token: &str,
    port: u16,
    path: &str,
    method: Method,
) -> Request<Full<Bytes>> {
    sealed_request(token, port, path, method, &FORWARDING_KEY)
}

/// The same, sealed with a key of its own.
fn sealed_request(
    token: &str,
    port: u16,
    path: &str,
    method: Method,
    key: &[u8; 32],
) -> Request<Full<Bytes>> {
    let now = crate::clock::unix_secs();
    let id = sandbox(1).to_string();
    let metadata = ForwardedMetadata {
        at: now,
        client: "203.0.113.7",
        scheme: ForwardedScheme::Https,
        sandbox_id: &id,
        port,
        method: method.as_str(),
        path,
        host: "app.example.com",
        ticket: token,
    };
    let signature = metadata.sign(&ForwardingKey::new(key));
    Request::builder()
        .method(method)
        .uri(format!("/internal/v1/ingress/{id}/{port}{path}"))
        .header("host", "app.example.com")
        .header(CAPABILITY_HEADER, token)
        .header(FORWARDED_FOR_HEADER, "203.0.113.7")
        .header(FORWARDED_PROTO_HEADER, "https")
        .header(FORWARDED_AT_HEADER, now.to_string())
        .header(FORWARDED_SIGNATURE_HEADER, signature.as_str())
        .header("cookie", "browser=1")
        .header("authorization", "Basic dXNlcjo=")
        .body(Full::new(Bytes::from_static(b"payload")))
        .unwrap()
}

pub(crate) async fn code_of(
    response: Response<crate::body::Body>,
) -> (StatusCode, Option<String>, http::HeaderMap) {
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let code = serde_json::from_slice::<ErrorBody>(&bytes)
        .ok()
        .map(|body| body.code.as_str().to_owned());
    (parts.status, code, parts.headers)
}

pub(crate) async fn text_of(
    response: Response<crate::body::Body>,
) -> (StatusCode, http::HeaderMap, String) {
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        parts.headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// Waits until no session is open: the task that talks to the guest gives it back.
pub(crate) async fn no_session(h: &Harness) {
    for _ in 0..200 {
        if h.ingress.limits.open() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("{} sessions are still open", h.ingress.limits.open());
}

pub(crate) fn state(h: &Harness, routes: Vec<crate::route::Route>) {
    h.ingress.table.restate(routes);
}

#[tokio::test]
async fn a_process_that_heard_no_state_answers_a_retryable_503() {
    let h = harness();
    let token = connect_ticket(&h.issuer, sandbox(1));
    let (status, code, headers) =
        code_of(Arc::clone(&h.ingress).handle(agent_request(&token)).await).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code.as_deref(), Some("owner_unavailable"));
    assert_eq!(headers["retry-after"], "1");
}

#[tokio::test]
async fn the_ticket_is_checked_first() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let now = crate::clock::unix_secs();
    let cases = [
        (
            "atk1.bad.ticket".to_owned(),
            StatusCode::UNAUTHORIZED,
            "invalid_capability",
        ),
        (
            h.issuer
                .sign(TicketKind::Connect, sandbox(1), now - 600, now - 300)
                .into_token(),
            StatusCode::UNAUTHORIZED,
            "capability_expired",
        ),
        (
            connect_ticket(&h.issuer, sandbox(2)),
            StatusCode::FORBIDDEN,
            "capability_scope_denied",
        ),
        (
            ingress_ticket(&h.issuer, sandbox(1), 80),
            StatusCode::FORBIDDEN,
            "capability_scope_denied",
        ),
    ];
    for (token, status, expected) in cases {
        let (got, code, _) =
            code_of(Arc::clone(&h.ingress).handle(agent_request(&token)).await).await;
        assert_eq!((got, code.as_deref()), (status, Some(expected)));
    }
    assert_eq!(h.ingress.dial.dials.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_sandbox_not_held_is_not_here_on_the_forwarded_route_and_unavailable_on_the_others() {
    let h = harness();
    state(
        &h,
        vec![in_state(
            running(sandbox(1), run(1, 1)),
            Lifecycle::TerminalLocal,
        )],
    );
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/", Method::GET))
        .await;
    assert_eq!(response.status(), StatusCode::MISDIRECTED_REQUEST);
    assert_eq!(response.headers()[agentrun_relay::NOT_HERE_HEADER], "1");

    let token = connect_ticket(&h.issuer, sandbox(1));
    let (status, code, _) =
        code_of(Arc::clone(&h.ingress).handle(agent_request(&token)).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
    assert_eq!(h.ingress.limits.open(), 0, "no session was reserved");
}

#[tokio::test]
async fn states_that_take_no_session_are_refused_by_their_rows() {
    let h = harness();
    let base = running(sandbox(1), run(1, 1));
    let mut cold = in_state(base.clone(), Lifecycle::PausedLocalReady);
    cold.resume_mode = Some(ResumeMode::ColdBoot);
    let mut held = base.clone();
    held.data_plane = crate::route::DataPlane::Held;
    let token = connect_ticket(&h.issuer, sandbox(1));
    for (route, status, expected) in [
        (cold, StatusCode::CONFLICT, "explicit_resume_required"),
        (
            in_state(base.clone(), Lifecycle::Killing),
            StatusCode::SERVICE_UNAVAILABLE,
            "owner_unavailable",
        ),
        (held, StatusCode::SERVICE_UNAVAILABLE, "owner_unavailable"),
        (
            in_state(base.clone(), Lifecycle::Creating),
            StatusCode::SERVICE_UNAVAILABLE,
            "owner_unavailable",
        ),
    ] {
        state(&h, vec![route]);
        let (got, code, _) =
            code_of(Arc::clone(&h.ingress).handle(agent_request(&token)).await).await;
        assert_eq!((got, code.as_deref()), (status, Some(expected)));
    }
}

#[tokio::test]
async fn a_route_on_its_way_is_waited_for() {
    let h = harness_with(
        IngressConfig {
            handshake_timeout: Duration::from_secs(5),
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    state(
        &h,
        vec![in_state(
            running(sandbox(1), run(1, 1)),
            Lifecycle::Creating,
        )],
    );
    let table = Arc::clone(&h.ingress.table);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        table.upsert(running(sandbox(1), run(1, 1)));
    });
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/ok", Method::GET))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_forwarded_route_rewrites_headers_both_ways() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(
            &token,
            8080,
            "/api/items?x=1",
            Method::POST,
        ))
        .await;
    let (status, headers, seen) = text_of(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(seen.starts_with("POST /api/items?x=1\n"), "{seen}");
    assert!(seen.contains("x-forwarded-for: 203.0.113.7\n"), "{seen}");
    assert!(seen.contains("x-forwarded-proto: https\n"), "{seen}");
    assert!(
        seen.contains("x-forwarded-host: app.example.com\n"),
        "{seen}"
    );
    assert!(
        seen.contains("forwarded: for=203.0.113.7;proto=https;host=app.example.com\n"),
        "{seen}"
    );
    assert!(seen.contains("host: app.example.com\n"), "{seen}");
    assert!(seen.contains("body: payload\n"), "{seen}");
    for gone in [
        "authorization",
        "cookie",
        "x-agentrun-capability",
        "x-agentrun-forwarded",
    ] {
        assert!(!seen.contains(gone), "{gone} reached the guest: {seen}");
    }
    assert!(headers.get("set-cookie").is_none());
    assert!(headers.get(agentrun_relay::NOT_HERE_HEADER).is_none());
    assert!(headers.get("x-hidden").is_none());
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(
        headers["x-access-token"], "daemon-secret",
        "not the SDK route"
    );
    no_session(&h).await;
}

#[tokio::test]
async fn forwarded_metadata_that_does_not_open_is_an_invalid_request() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let mut request = forwarded_request(&token, 8080, "/", Method::GET);
    request
        .headers_mut()
        .insert("host", http::HeaderValue::from_static("evil.example.com"));
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::BAD_REQUEST, Some("invalid_ingress_request"))
    );
}

#[tokio::test]
async fn the_sandbox_bound_answers_connection_limit() {
    let h = harness_with(
        IngressConfig {
            max_sandbox_connections: 1,
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let held = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/", Method::GET))
        .await;
    assert_eq!(held.status(), StatusCode::OK);
    let (status, code, _) = code_of(
        Arc::clone(&h.ingress)
            .handle(forwarded_request(&token, 8080, "/", Method::GET))
            .await,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::TOO_MANY_REQUESTS, Some("connection_limit"))
    );
    drop(held);
    no_session(&h).await;
}

#[tokio::test]
async fn a_paused_sandbox_is_woken_and_then_reached() {
    let mut h = harness();
    state(
        &h,
        vec![in_state(
            running(sandbox(1), run(1, 1)),
            Lifecycle::PausedLocalReady,
        )],
    );
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let ingress = Arc::clone(&h.ingress);
    let request = tokio::spawn(async move {
        ingress
            .handle(forwarded_request(&token, 8080, "/", Method::GET))
            .await
    });
    let ask = loop {
        match h.control.recv().await.unwrap().message {
            Some(wire::from_net::Message::Resume(resume)) => break resume,
            _ => continue,
        }
    };
    assert_eq!(ask.sandbox_id, sandbox(1).to_string());
    // The resume's route commits before its answer.
    h.ingress.table.upsert(running(sandbox(1), run(2, 2)));
    h.ingress.wakes.resumed(wire::Resumed {
        ask: ask.ask,
        outcome: Some(wire::resumed::Outcome::Resumed(wire::ResumedTo {
            tenancy: 2,
            execution_id: vec![2; 16],
        })),
    });
    assert_eq!(request.await.unwrap().status(), StatusCode::OK);
}

/// A request that meets a pause waits for it to end and wakes what paused: a client that saw the
/// sandbox as paused calls it at once. One that meets its archive wakes it as it is.
#[tokio::test]
async fn a_request_that_meets_a_pause_or_an_archive_wakes_what_paused() {
    let mut h = harness_with(
        IngressConfig {
            handshake_timeout: Duration::from_secs(5),
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    let route = running(sandbox(1), run(1, 1));
    for (first, then) in [
        (Lifecycle::Pausing, Some(Lifecycle::PausedLocalReady)),
        (Lifecycle::Archiving, None),
    ] {
        state(&h, vec![in_state(route.clone(), first)]);
        let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
        let ingress = Arc::clone(&h.ingress);
        let asked = tokio::spawn(async move {
            let request = forwarded_request(&token, 8080, "/ok", Method::GET);
            ingress.handle(request).await
        });
        if let Some(then) = then {
            tokio::time::sleep(Duration::from_millis(30)).await;
            assert!(!asked.is_finished(), "{first:?}: it waits for the pause");
            h.ingress.table.upsert(in_state(route.clone(), then));
        }
        let ask = next_resume(&mut h).await;
        assert_eq!(ask.sandbox_id, sandbox(1).to_string());
        resumes(&h, route.clone(), ask);
        assert_eq!(asked.await.unwrap().status(), StatusCode::OK, "{first:?}");
        no_session(&h).await;
    }

    // A pause that outlasts the wait is refused for its state, retryably.
    let h = harness();
    state(&h, vec![in_state(route, Lifecycle::Pausing)]);
    let token = connect_ticket(&h.issuer, sandbox(1));
    let (got, code, _) = code_of(Arc::clone(&h.ingress).handle(agent_request(&token)).await).await;
    assert_eq!(
        (got, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
}

#[tokio::test(start_paused = true)]
async fn the_sdk_route_admits_its_calls_and_holds_the_daemon_credential() {
    let h = harness();
    let mut route = running(sandbox(1), run(1, 1));
    route.sdk = Some(SdkRoute {
        port: 49_983,
        epoch: 1,
        credential: SdkCredential::parse("daemon-secret"),
    });
    state(&h, vec![route.clone()]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 49_983);

    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(
            &token,
            49_983,
            "/filesystem.Filesystem/Stat",
            Method::POST,
        ))
        .await;
    let (status, headers, seen) = text_of(response).await;
    assert_eq!(status, StatusCode::OK);
    assert!(seen.contains("x-access-token: daemon-secret\n"), "{seen}");
    assert!(seen.contains("authorization: Basic dXNlcjo=\n"), "{seen}");
    assert!(headers.get("x-access-token").is_none());

    let (status, code, _) = code_of(
        Arc::clone(&h.ingress)
            .handle(forwarded_request(&token, 49_983, "/init", Method::POST))
            .await,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::FORBIDDEN, Some("capability_scope_denied"))
    );

    route.sdk = Some(SdkRoute {
        port: 49_983,
        epoch: 2,
        credential: None,
    });
    state(&h, vec![route]);
    let dials = h.ingress.dial.dials.load(Ordering::SeqCst);
    let (status, code, headers) = code_of(
        Arc::clone(&h.ingress)
            .handle(forwarded_request(&token, 49_983, "/files", Method::GET))
            .await,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("route_closed"))
    );
    assert_eq!(headers["retry-after"], "1");
    assert_eq!(
        h.ingress.dial.dials.load(Ordering::SeqCst),
        dials,
        "nothing forwarded"
    );

    let connect = connect_ticket(&h.issuer, sandbox(1));
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/49983", sandbox(1)))
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {connect}"))
        .body(Full::new(Bytes::new()))
        .unwrap();
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::FORBIDDEN, Some("capability_scope_denied"))
    );
}

/// The agent has more places than one sandbox's clients may take: past them a client hears why and
/// when to come again, and a stream that ends gives its place back.
#[tokio::test]
async fn a_sandbox_has_a_bound_of_agent_streams_of_its_own() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let mut open = Vec::new();
    let Lookup::Found(slot) = h.ingress.table.lookup(&sandbox(1)) else {
        panic!("no route");
    };
    for _ in 0..agentrun_guest_wire::transport::CLIENT_STREAMS {
        let permit = h
            .ingress
            .limits
            .reserve(&slot.sessions, 1, Counts::Activity);
        let mut permit = permit.unwrap();
        assert!(permit.take_agent() && permit.take_agent());
        open.push(permit);
    }
    let token = connect_ticket(&h.issuer, sandbox(1));
    let ask = || Arc::clone(&h.ingress).handle(agent_request(&token));
    let (status, code, headers) = code_of(ask().await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::TOO_MANY_REQUESTS, Some("connection_limit"))
    );
    assert_eq!(headers["retry-after"], "1");
    open.pop();
    assert_eq!(ask().await.status(), StatusCode::SWITCHING_PROTOCOLS);
}

/// The dial and the forwarder's answer have one bound together.
#[tokio::test(start_paused = true)]
async fn a_forward_takes_no_longer_than_its_one_bound() {
    let bound = Duration::from_secs(5);
    let h = harness_with(
        IngressConfig {
            handshake_timeout: bound,
            ..IngressConfig::default()
        },
        FakeGuest {
            slow: Some(bound.mul_f32(0.8)),
            silent: true,
            ..FakeGuest::default()
        },
    );
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = connect_ticket(&h.issuer, sandbox(1));
    let request = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/8080", sandbox(1)))
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Full::new(Bytes::new()))
        .unwrap();
    let started = tokio::time::Instant::now();
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
    assert_eq!(started.elapsed().as_secs(), bound.as_secs());
}

#[tokio::test]
async fn a_guest_port_that_refuses_answers_503() {
    let h = harness_with(
        IngressConfig::default(),
        FakeGuest {
            refuse: Some("guest_port_refused"),
            ..FakeGuest::default()
        },
    );
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let answer = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/", Method::GET))
        .await;
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers()["x-agentrun-refused"], "port_closed");
    assert_eq!(answer.headers()["retry-after"], "1");
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["code"], "owner_unavailable");
    assert_eq!(body["reason"], "guest_port_refused");
    // A stream of the port is refused before its upgrade, with the same answer.
    let token = connect_ticket(&h.issuer, sandbox(1));
    let stream = Request::builder()
        .uri(format!("/v1/sandboxes/{}/ports/8080", sandbox(1)))
        .header("connection", "upgrade")
        .header("upgrade", "agentrun-vsock")
        .header("authorization", format!("Bearer {token}"))
        .body(Full::new(Bytes::new()))
        .unwrap();
    let answer = Arc::clone(&h.ingress).handle(stream).await;
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = answer.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["reason"], "guest_port_refused");

    let unreachable = harness_with(
        IngressConfig::default(),
        FakeGuest {
            unreachable: true,
            ..FakeGuest::default()
        },
    );
    state(&unreachable, vec![running(sandbox(1), run(1, 1))]);
    let token = connect_ticket(&unreachable.issuer, sandbox(1));
    let (status, code, headers) = code_of(
        Arc::clone(&unreachable.ingress)
            .handle(agent_request(&token))
            .await,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
    assert_eq!(headers["x-agentrun-refused"], "owner_unavailable");
}

#[tokio::test(start_paused = true)]
async fn a_request_leaves_with_its_dial_and_an_answer_that_is_lost_is_not_called_unsent() {
    let ask = |answer, method: Method| async move {
        let h = harness_with(
            IngressConfig::default(),
            FakeGuest {
                after_the_head: Some(answer),
                ..FakeGuest::default()
            },
        );
        state(&h, vec![running(sandbox(1), run(1, 1))]);
        let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
        let request = forwarded_request(&token, 8080, "/", method);
        Arc::clone(&h.ingress).handle(request).await
    };
    // The agent answers only once it holds the request: nobody waits for it.
    let answered = ask("OK\nHTTP/1.1 204 No Content\r\n\r\n", Method::GET).await;
    assert_eq!(answered.status(), StatusCode::NO_CONTENT);
    // It refused the port: the port got nothing, and the request may go again.
    let (status, code, headers) =
        code_of(ask("ERR guest_port_refused\n", Method::POST).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
    assert_eq!(headers["x-agentrun-refused"], "port_closed");
    // It said nothing, or closed: the port may have the request.
    for answer in ["", "..."] {
        let (status, code, headers) = code_of(ask(answer, Method::POST).await).await;
        assert_eq!(
            (status, code.as_deref()),
            (StatusCode::GATEWAY_TIMEOUT, Some("outcome_unknown")),
            "{answer:?}"
        );
        assert!(headers.get("retry-after").is_none(), "{answer:?}");
    }
}

#[tokio::test]
async fn a_desktop_route_without_a_display_is_unsupported_and_a_paused_one_unavailable() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = connect_ticket(&h.issuer, sandbox(1));
    let screen = || {
        Request::builder()
            .uri(format!("/v1/sandboxes/{}/screen", sandbox(1)))
            .header("authorization", format!("Bearer {token}"))
            .body(Full::new(Bytes::new()))
            .unwrap()
    };
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(screen()).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::CONFLICT, Some("unsupported"))
    );
    state(
        &h,
        vec![in_state(
            running(sandbox(1), run(1, 1)),
            Lifecycle::PausedLocalReady,
        )],
    );
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(screen()).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("owner_unavailable"))
    );
    assert_eq!(
        h.ingress.wakes.in_flight(),
        0,
        "a desktop route wakes nothing"
    );
}

fn desktop_request(token: &str, route: &str, body: &str) -> Request<Full<Bytes>> {
    let method = if route == "screen" {
        Method::GET
    } else {
        Method::POST
    };
    Request::builder()
        .method(method)
        .uri(format!("/v1/sandboxes/{}/{route}", sandbox(1)))
        .header("authorization", format!("Bearer {token}"))
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes())))
        .unwrap()
}

/// A node whose one guest shows the desktop of `system` and runs programs as `plays` say.
fn desktop_node(
    system: DesktopSystem,
    plays: impl IntoIterator<Item = Play>,
) -> (Harness, Arc<Programs>, Route) {
    let programs = Programs::playing(plays);
    let guest = FakeGuest {
        programs: Some(Arc::clone(&programs)),
        ..FakeGuest::default()
    };
    let h = harness_with(IngressConfig::default(), guest);
    let mut route = running(sandbox(1), run(1, 1));
    route.desktop_system = system;
    state(&h, vec![route.clone()]);
    (h, programs, route)
}

const TREE: &str = r#"{"operation":"tree","application":null,"depth":3,"elements":10}"#;
const TREE_READ: &str =
    r#"{"answer":"tree","application":{"pid":1,"name":"Finder"},"elements":[],"truncated":false}"#;

#[tokio::test]
async fn the_elements_of_a_paused_desktop_are_read_after_a_wake_and_a_wrong_request_wakes_nobody() {
    let (mut h, programs, route) = desktop_node(DesktopSystem::Macos, [Play::answers(TREE_READ)]);
    let paused = in_state(route.clone(), Lifecycle::PausedLocalReady);
    state(&h, vec![paused]);
    let token = connect_ticket(&h.issuer, sandbox(1));
    for (body, expected) in [
        ("{}", StatusCode::BAD_REQUEST),
        (
            r#"{"operation":"tree","application":null,"depth":65,"elements":1}"#,
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let request = desktop_request(&token, "accessibility", body);
        let (status, ..) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
        assert_eq!(status, expected, "{body}");
    }
    assert_eq!(h.ingress.wakes.in_flight(), 0);

    let ingress = Arc::clone(&h.ingress);
    let request = desktop_request(&token, "accessibility", TREE);
    let asked = tokio::spawn(async move { ingress.handle(request).await });
    let ask = loop {
        if let Some(wire::from_net::Message::Resume(resume)) =
            h.control.recv().await.unwrap().message
        {
            break resume;
        }
    };
    let mut woken = route;
    woken.run = Some(run(2, 2));
    h.ingress.table.upsert(woken);
    h.ingress.wakes.resumed(wire::Resumed {
        ask: ask.ask,
        outcome: Some(wire::resumed::Outcome::Resumed(wire::ResumedTo {
            tenancy: 2,
            execution_id: vec![2; 16],
        })),
    });
    let (status, headers, answer) = text_of(asked.await.unwrap()).await;
    assert_eq!((status, answer.as_str()), (StatusCode::OK, TREE_READ));
    assert_eq!(headers["content-type"], "application/json");
    assert_eq!(programs.asked.lock()[0].1, TREE.as_bytes());
    no_session(&h).await;
}

#[tokio::test]
async fn only_a_desktop_of_macos_has_elements_and_its_ticket_opens_no_port() {
    let (h, programs, _) = desktop_node(DesktopSystem::Android, []);
    let token = connect_ticket(&h.issuer, sandbox(1));
    let request = desktop_request(&token, "accessibility", TREE);
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::CONFLICT, Some("unsupported"))
    );
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    for route in ["accessibility", "pointer", "screen"] {
        let request = desktop_request(&token, route, TREE);
        let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
        assert_eq!(
            (status, code.as_deref()),
            (StatusCode::FORBIDDEN, Some("capability_scope_denied")),
            "{route}"
        );
    }
    assert!(programs.asked.lock().is_empty());
}

#[tokio::test]
async fn an_android_guest_shows_its_screen_and_is_touched_through_its_own_programs() {
    let mut screen: Vec<u8> = [2u32, 1, 1, 1]
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect();
    screen.extend([1, 2, 3, 255, 4, 5, 6, 255]);
    let (h, programs, _) = desktop_node(
        DesktopSystem::Android,
        [
            Play::answers(screen.clone()),
            Play::answers(screen),
            Play::answers(""),
            Play::ends(125, "", "Android does not run"),
            Play::ends(1, "", ""),
        ],
    );
    let token = connect_ticket(&h.issuer, sandbox(1));
    let request = desktop_request(&token, "screen", "");
    let response = Arc::clone(&h.ingress).handle(request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let tag = response.headers()["etag"].clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert!(body.starts_with(b"\x89PNG\r\n\x1a\n"));
    let mut request = desktop_request(&token, "screen", "");
    request.headers_mut().insert("if-none-match", tag);
    let response = Arc::clone(&h.ingress).handle(request).await;
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);

    let tap = r#"{"actions":[{"kind":"tap","at":{"x":3,"y":4}}]}"#;
    let mut answers = Vec::new();
    for _ in 0..3 {
        let request = desktop_request(&token, "pointer", tap);
        let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
        answers.push((status.as_u16(), code.unwrap_or_default()));
    }
    let expected = [
        (204, ""),
        (503, "owner_unavailable"),
        (504, "outcome_unknown"),
    ];
    assert_eq!(
        answers,
        expected.map(|(status, code)| (status, code.to_owned()))
    );
    let asked = programs.asked.lock();
    assert_eq!(asked[0].0.last().unwrap(), "/system/bin/screencap");
    assert_eq!(asked[2].0.last().unwrap(), "cmd input tap 3 4");
}

#[tokio::test]
async fn a_guest_of_http_1_0_is_answered_for_in_the_version_of_this_hop() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/http10", Method::GET))
        .await;
    assert_eq!(
        (response.status(), response.version()),
        (StatusCode::OK, http::Version::HTTP_11)
    );
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body, "of 1.0");
}

#[tokio::test]
async fn a_run_change_ends_a_flowing_body() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/quiet", Method::GET))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    h.ingress.table.upsert(running(sandbox(1), run(2, 2)));
    let result = response.into_body().collect().await;
    assert!(result.is_err(), "the old run's body ends");
    no_session(&h).await;
}

/// Neither a guest that says nothing more nor a client that reads nothing holds a session for
/// longer than its bound, and the client learns that the answer is not whole.
#[tokio::test]
async fn an_answer_on_which_nothing_moves_gives_its_session_back() {
    let bound = Duration::from_millis(300);
    let h = harness_with(
        IngressConfig {
            stream_idle_timeout: bound,
            response_header_timeout: bound,
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    for path in ["/quiet", "/flood"] {
        let response = Arc::clone(&h.ingress)
            .handle(forwarded_request(&token, 8080, path, Method::GET))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(h.ingress.limits.open(), 1);
        // The client holds the answer and does not ask for more of it.
        let started = std::time::Instant::now();
        no_session(&h).await;
        assert!(started.elapsed() >= Duration::from_millis(200), "{path}");
        assert!(response.into_body().collect().await.is_err(), "{path}");
    }
}

/// An answer that flows for longer than the bound is not silent.
#[tokio::test]
async fn an_answer_that_is_read_slowly_lives() {
    let h = harness_with(
        IngressConfig {
            // Far over the pause between two reads, for a host that is busy with other work.
            stream_idle_timeout: Duration::from_secs(1),
            response_header_timeout: Duration::from_secs(1),
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, "/flood", Method::GET))
        .await;
    let mut body = response.into_body();
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        for _ in 0..4 {
            body.frame().await.unwrap().unwrap();
        }
    }
}

/// The four steps in which a cell changes the key of the forwarded metadata. No request is refused
/// as long as an owner holds the key of every proxy, and the counters tell when the old one may go.
#[tokio::test]
async fn a_change_of_the_forwarding_key_refuses_no_request() {
    use base64::Engine as _;
    const NEW: [u8; 32] = [77; 32];
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let send = |key: &'static [u8; 32]| {
        let request = sealed_request(&token, 8080, "/", Method::GET, key);
        let ingress = Arc::clone(&h.ingress);
        async move { code_of(ingress.handle(request).await).await }
    };
    let line = |key: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key);
    let reload = |text: String| {
        let keys = agentrun_ticket::KeySet::new([h.issuer.issuer_key()]).unwrap();
        let forwarding = agentrun_ticket::ForwardingKeys::from_key_text(&text).unwrap();
        h.ingress.reload_keys(keys, forwarding);
    };
    let sealed = |key| METRICS.forwarded_total.get(key);

    assert_eq!(send(&FORWARDING_KEY).await.0, StatusCode::OK);
    let (status, code, _) = send(&NEW).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code.as_deref(), Some("invalid_ingress_request"));

    // The nodes hold both, whichever a proxy has.
    reload(format!("{}\n{}\n", line(&NEW), line(&FORWARDING_KEY)));
    let before = (sealed(ForwardedKey::First), sealed(ForwardedKey::Second));
    assert_eq!(send(&FORWARDING_KEY).await.0, StatusCode::OK);
    assert_eq!(send(&NEW).await.0, StatusCode::OK);
    // Other tests of this binary count too.
    assert!(sealed(ForwardedKey::First) > before.0);
    assert!(sealed(ForwardedKey::Second) > before.1);

    // Every proxy has the new one.
    reload(line(&NEW));
    assert_eq!(send(&NEW).await.0, StatusCode::OK);
    assert_eq!(send(&FORWARDING_KEY).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn reloading_other_keys_refuses_tickets_of_the_removed_key() {
    let h = harness();
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let other = TicketIssuer::new(agentrun_ticket::KeyId::parse("other").unwrap(), &[8; 32]);
    h.ingress.reload_keys(
        agentrun_ticket::KeySet::new([other.issuer_key()]).unwrap(),
        ForwardingKey::new(&FORWARDING_KEY).into(),
    );
    let (status, code, _) = code_of(
        Arc::clone(&h.ingress)
            .handle(forwarded_request(&token, 8080, "/", Method::GET))
            .await,
    )
    .await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::UNAUTHORIZED, Some("invalid_capability"))
    );
}

#[tokio::test]
async fn the_listener_counts_and_times_each_answer_and_an_id_that_is_no_uuid() {
    use agentrun_telemetry::StatusClass;

    use crate::metrics::{EVENTS, NetEvent, REQUESTS};

    let h = harness();
    let token = connect_ticket(&h.issuer, sandbox(1));
    let replaced = EVENTS.count(NetEvent::InvalidRequestId);
    let unavailable = REQUESTS.answered(StatusClass::ServerError);
    let timed = REQUESTS.timed();
    let mut request = agent_request(&token);
    request.headers_mut().insert(
        agentrun_telemetry::REQUEST_ID_HEADER,
        http::HeaderValue::from_static("not-a-uuid"),
    );
    let (status, _, _) = code_of(Arc::clone(&h.ingress).handle(request).await).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    // Other tests of the process answer through the same series: each count only grows.
    assert!(EVENTS.count(NetEvent::InvalidRequestId) > replaced);
    assert!(REQUESTS.answered(StatusClass::ServerError) > unavailable);
    assert!(REQUESTS.timed() > timed);
}

/// The code, the retryability and the `Retry-After` of the internal route's refusal.
async fn refusal_of(h: &Harness, path: &str, method: Method) -> (StatusCode, String, bool, bool) {
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let response = Arc::clone(&h.ingress)
        .handle(forwarded_request(&token, 8080, path, method))
        .await;
    let retry_after = response.headers().contains_key("retry-after");
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: ErrorBody = serde_json::from_slice(&bytes).unwrap();
    (
        status,
        body.code.as_str().to_owned(),
        body.retryable,
        retry_after,
    )
}

#[tokio::test]
async fn a_request_that_reached_the_guest_and_got_no_answer_has_an_unknown_outcome() {
    let config = IngressConfig {
        response_header_timeout: Duration::from_millis(100),
        ..IngressConfig::default()
    };
    let h = harness_with(config, FakeGuest::default());
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let unknown = || (StatusCode::GATEWAY_TIMEOUT, "outcome_unknown".to_owned());
    for path in ["/never", "/hangup"] {
        let (status, code, retryable, retry_after) = refusal_of(&h, path, Method::POST).await;
        assert_eq!((status, code), unknown(), "{path}");
        assert!(!retryable && !retry_after, "{path}: a POST may have run");
        let (status, code, retryable, retry_after) = refusal_of(&h, path, Method::GET).await;
        assert_eq!((status, code), unknown(), "{path}");
        assert!(retryable && retry_after, "{path}: a GET has no effect");
    }
}

#[tokio::test]
async fn an_upload_longer_than_the_head_bound_gets_the_guests_answer() {
    let config = IngressConfig {
        response_header_timeout: Duration::from_millis(800),
        stream_idle_timeout: Duration::from_millis(1_200),
        ..IngressConfig::default()
    };
    let h = harness_with(config, FakeGuest::default());
    state(&h, vec![running(sandbox(1), run(1, 1))]);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let upload = |frames: usize| {
        let (parts, _) = forwarded_request(&token, 8080, "/up", Method::POST).into_parts();
        let (mut sender, body) = http_body_util::Channel::<Bytes, BodyError>::new(1);
        tokio::spawn(async move {
            for _ in 0..frames {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if sender
                    .send_data(Bytes::from_static(b"piece "))
                    .await
                    .is_err()
                {
                    return;
                }
            }
            if frames < 5 {
                std::future::pending::<()>().await;
            }
        });
        Request::from_parts(parts, body)
    };
    let (status, _, seen) = text_of(Arc::clone(&h.ingress).handle(upload(5)).await).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        seen.contains("body: piece piece piece piece piece"),
        "{seen}"
    );

    // A body that stands still ends at the idle bound, not at the head's.
    let started = std::time::Instant::now();
    let (status, code, _) = code_of(Arc::clone(&h.ingress).handle(upload(1)).await).await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(code.as_deref(), Some("outcome_unknown"));
    assert!(started.elapsed() >= Duration::from_millis(1_450));
}

/// The caller of a port stream names its bound, within the node's most; without a word of it the
/// node's own holds.
#[tokio::test]
async fn a_port_stream_lives_as_its_caller_asks_within_the_nodes_most() {
    let h = harness_with(
        IngressConfig {
            port_stream_idle_max: Duration::from_secs(3_600),
            ..IngressConfig::default()
        },
        FakeGuest::default(),
    );
    let idle = |values: &[&str]| {
        let headers = values
            .iter()
            .map(|value| (STREAM_IDLE_HEADER.parse().unwrap(), value.parse().unwrap()));
        h.ingress
            .port_idle(&HeaderMap::from_iter(headers))
            .map(|idle| idle.as_secs())
    };
    assert_eq!(idle(&[]).unwrap(), 610);
    assert_eq!(idle(&["60"]).unwrap(), 60);
    assert_eq!(idle(&["1200"]).unwrap(), 1_200);
    assert_eq!(idle(&["86400"]).unwrap(), 3_600);
    for wrong in [&["59"][..], &["86401"], &["60s"], &["-1"], &["60", "60"]] {
        let refusal = idle(wrong).unwrap_err();
        assert_eq!(refusal.status(), StatusCode::BAD_REQUEST, "{wrong:?}");
    }
}

/// A refused wake whose sandbox another resume brought back is served, one whose sandbox ended is
/// not here, and the reason of any other stays in the log.
#[tokio::test(start_paused = true)]
async fn a_refused_wake_is_answered_by_what_the_route_says_now() {
    let paused = in_state(running(sandbox(1), run(1, 1)), Lifecycle::PausedLocalReady);
    type Change = fn(&Harness);
    let cases: [(Change, StatusCode, Option<&str>); 3] = [
        (
            |h| {
                h.ingress.table.upsert(running(sandbox(1), run(2, 2)));
            },
            StatusCode::OK,
            None,
        ),
        (
            |h| {
                h.ingress.table.remove(&sandbox(1));
            },
            StatusCode::MISDIRECTED_REQUEST,
            None,
        ),
        (
            |_| {},
            StatusCode::SERVICE_UNAVAILABLE,
            Some("owner_unavailable"),
        ),
    ];
    for (change, status, code) in cases {
        let mut h = harness();
        state(&h, vec![paused.clone()]);
        let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
        let ingress = Arc::clone(&h.ingress);
        let request = tokio::spawn(async move {
            ingress
                .handle(forwarded_request(&token, 8080, "/", Method::GET))
                .await
        });
        let ask = loop {
            match h.control.recv().await.unwrap().message {
                Some(wire::from_net::Message::Resume(resume)) => break resume,
                _ => continue,
            }
        };
        change(&h);
        h.ingress.wakes.resumed(wire::Resumed {
            ask: ask.ask,
            outcome: Some(wire::resumed::Outcome::Refused(wire::ResumeRefused {
                reason: "no room under /srv/agentrun".into(),
                retry_after_ms: Some(1_500),
                explicit_resume_required: false,
            })),
        });
        let answer = request.await.unwrap();
        assert_eq!(answer.status(), status);
        let Some(code) = code else { continue };
        let (_, headers, body) = text_of(answer).await;
        assert!(body.contains(code), "{body}");
        assert!(!body.contains("/srv/agentrun"), "{body}");
        assert_eq!(headers["retry-after"], "2");
    }
}

/// The next ask for a resume.
async fn next_resume(h: &mut Harness) -> wire::Resume {
    loop {
        if let Some(wire::from_net::Message::Resume(resume)) =
            h.control.recv().await.unwrap().message
        {
            return resume;
        }
    }
}

/// The sandbox of `route` resumes as the run 2, as `ask` wants.
fn resumes(h: &Harness, mut route: crate::route::Route, ask: wire::Resume) {
    route.run = Some(run(2, 2));
    h.ingress.table.upsert(route);
    h.ingress.wakes.resumed(wire::Resumed {
        ask: ask.ask,
        outcome: Some(wire::resumed::Outcome::Resumed(wire::ResumedTo {
            tenancy: 2,
            execution_id: vec![2; 16],
        })),
    });
}

/// A request that comes between the control process's last question and the pause wakes what
/// paused, whether it read the route before the question or after it.
#[tokio::test]
async fn a_request_that_meets_the_pause_of_an_idle_sandbox_wakes_it() {
    let (mut h, _, route) = desktop_node(DesktopSystem::Macos, [Play::answers(TREE_READ)]);
    let pauses = |h: &Harness| {
        for state in [Lifecycle::Pausing, Lifecycle::PausedLocalReady] {
            h.ingress.table.upsert(in_state(route.clone(), state));
        }
    };
    state(&h, vec![route.clone()]);

    // After it.
    assert_eq!(h.ingress.table.hold_if_idle(&sandbox(1)), None);
    let token = ingress_ticket(&h.issuer, sandbox(1), 8080);
    let ingress = Arc::clone(&h.ingress);
    let asked = tokio::spawn(async move {
        let request = forwarded_request(&token, 8080, "/ok", Method::GET);
        ingress.handle(request).await
    });
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!asked.is_finished());
    assert_eq!(h.ingress.limits.open(), 0);
    pauses(&h);
    let ask = next_resume(&mut h).await;
    resumes(&h, route.clone(), ask);
    assert_eq!(asked.await.unwrap().status(), StatusCode::OK);
    no_session(&h).await;

    // Before it: the request's body ends once the question was answered.
    state(&h, vec![route.clone()]);
    let token = connect_ticket(&h.issuer, sandbox(1));
    let (parts, _) = desktop_request(&token, "accessibility", TREE).into_parts();
    let (mut sender, body) = http_body_util::Channel::<Bytes, BodyError>::new(1);
    let ingress = Arc::clone(&h.ingress);
    let asked = ingress.handle(Request::from_parts(parts, body));
    let meets = async {
        sender.send_data(Bytes::from_static(b"")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(matches!(
            h.ingress.table.hold_if_idle(&sandbox(1)),
            Some(Err(_))
        ));
        sender
            .send_data(Bytes::from_static(TREE.as_bytes()))
            .await
            .unwrap();
        drop(sender);
        while h.ingress.limits.open() == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        pauses(&h);
        let ask = next_resume(&mut h).await;
        resumes(&h, route.clone(), ask);
    };
    let (answer, ()) = tokio::join!(asked, meets);
    let (status, _, answer) = text_of(answer).await;
    assert_eq!((status, answer.as_str()), (StatusCode::OK, TREE_READ));
    no_session(&h).await;
}
