//! Fake owners, a fake control plane, a public ingress over them, and a raw HTTP/1.1 client.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_dp_ingress::{
    AdmissionBounds, ApiError, ClientBounds, ConnectionBounds, ControlPlane, Domains, Drain,
    IngressSettings, Live, LookupSettings, OwnerClients, OwnerLookup, PublicIngress, StopBounds,
    TableAnswer, TrustedProxies, serve,
};
use agentrun_identity::{NodeTag, RequestId, SandboxId};
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneNodeTable, DataPlaneOwner};
use agentrun_relay::HeadBounds;
use agentrun_ticket::{
    FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER, FORWARDED_SIGNATURE_HEADER,
    ForwardedMetadata, ForwardedScheme, ForwardingKey, KeyId, KeySet, OfflineVerifier,
    TicketIssuer, TicketKind,
};
use bytes::Bytes;
use http::{HeaderMap, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
pub const OTHER_ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6";
pub const FORWARDING_KEY: [u8; 32] = [9u8; 32];
pub const REQUEST_ID: &str = "x-agentrun-request-id";
pub const SDK_DOMAIN: &str = "sdk.example.com";

pub fn sandbox() -> SandboxId {
    SandboxId::parse(ID).unwrap()
}

/// The `n`th of many sandboxes born on the same node.
pub fn sibling(n: u128) -> String {
    let sandbox = sandbox();
    SandboxId::new(
        agentrun_identity::TenantId::parse("t0a1b2c3").unwrap(),
        n,
        sandbox.tag(),
    )
    .to_string()
}

pub fn issuer() -> TicketIssuer {
    TicketIssuer::new(KeyId::parse("k1").unwrap(), &[7u8; 32])
}

pub fn now() -> i64 {
    agentrun_ticket::now_secs()
}

/// An `ingress` ticket for `port` of `id`.
pub fn ticket(id: &str, port: u16) -> String {
    issuer()
        .issue_ingress(SandboxId::parse(id).unwrap(), port, Some(600), now())
        .unwrap()
        .into_token()
}

pub fn connect_ticket(id: &str) -> String {
    issuer()
        .issue_connect(SandboxId::parse(id).unwrap(), now())
        .into_token()
}

pub fn expired_ticket(port: u16) -> String {
    issuer()
        .sign(
            TicketKind::Ingress {
                port: std::num::NonZeroU16::new(port).unwrap(),
            },
            sandbox(),
            now() - 7200,
            now() - 3600,
        )
        .into_token()
}

pub fn foreign_ticket(port: u16) -> String {
    TicketIssuer::new(KeyId::parse("k9").unwrap(), &[3u8; 32])
        .issue_ingress(sandbox(), port, Some(600), now())
        .unwrap()
        .into_token()
}

/// What a fake owner does with the next requests.
#[derive(Clone, Debug)]
pub enum Behavior {
    /// Answers 200 with the request's body, after reading it.
    Echo,
    /// Answers the owner's marked 421 without reading the body.
    NotHere,
    /// Reads the whole body, then answers the owner's marked 421.
    NotHereAfterBody,
    /// Answers a 421 of its own, unmarked, as a guest may.
    GuestMisdirected,
    /// Answers this status and body.
    Status(u16, &'static str),
    /// Refuses as the owner itself: this status, mark and body.
    Refusal(u16, &'static str, &'static str),
    /// Waits this long, then echoes.
    Slow(Duration),
    /// Waits for the notify, then echoes.
    Held(Arc<Notify>),
    /// Reads the whole body, then never answers.
    Never,
    /// Closes the connection without an answer.
    Hangup,
    /// Switches protocols and echoes the stream.
    Upgrade,
    /// Answers 200 and one piece of a body, and then nothing more.
    Quiet,
    /// Answers 200 and one piece of a body, and then ends the connection.
    Broken,
    /// Answers 200 and a body that does not end, as fast as it is read.
    Flood,
    /// Answers 200 and this many bytes, one after each wait.
    Drip(usize, Duration),
    /// Answers 200 in HTTP/1.0, whose body of no stated length ends with the connection.
    Http10,
}

/// The body of a fake owner's answer.
pub type OwnerBody = http_body_util::combinators::BoxBody<Bytes, std::io::Error>;

/// `count` pieces of `size` bytes, each after `wait`, and then the end or nothing more.
fn pieces(count: usize, size: usize, wait: Duration, ends: bool) -> OwnerBody {
    let (mut sender, body) = http_body_util::channel::Channel::<Bytes, std::io::Error>::new(1);
    tokio::spawn(async move {
        for _ in 0..count {
            tokio::time::sleep(wait).await;
            if sender
                .send_data(Bytes::from(vec![b'x'; size]))
                .await
                .is_err()
            {
                return;
            }
        }
        if !ends {
            std::future::pending::<()>().await;
        }
    });
    body.boxed()
}

/// One request a fake owner saw.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: HeaderMap,
    pub body: Bytes,
    /// Whether the forwarded metadata verified under the shared key.
    pub sealed: bool,
}

/// An owner ingress that answers as its behavior says and checks the forwarded metadata.
#[derive(Clone)]
pub struct FakeOwner {
    pub address: SocketAddr,
    pub seen: Arc<Mutex<Vec<Seen>>>,
    pub behavior: Arc<Mutex<Behavior>>,
}

impl FakeOwner {
    pub fn origin(&self) -> String {
        format!("http://{}", self.address)
    }

    pub fn set(&self, behavior: Behavior) {
        *self.behavior.lock() = behavior;
    }

    pub fn count(&self) -> usize {
        self.seen.lock().len()
    }

    pub fn last(&self) -> Seen {
        self.seen.lock().last().cloned().unwrap()
    }
}

fn header(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

/// Opens the metadata as an owner does.
pub fn sealed(method: &str, target: &str, headers: &HeaderMap) -> bool {
    let Some(rest) = target.strip_prefix("/internal/v1/ingress/") else {
        return false;
    };
    let Some((id, rest)) = rest.split_once('/') else {
        return false;
    };
    let (port, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => return false,
    };
    let Ok(at) = ForwardedMetadata::parse_at(&header(headers, FORWARDED_AT_HEADER)) else {
        return false;
    };
    let Ok(scheme) = ForwardedScheme::parse(&header(headers, FORWARDED_PROTO_HEADER)) else {
        return false;
    };
    let client = header(headers, FORWARDED_FOR_HEADER);
    let host = header(headers, "host");
    let ticket = header(headers, "x-agentrun-capability");
    let metadata = ForwardedMetadata {
        at,
        client: &client,
        scheme,
        sandbox_id: id,
        port: port.parse().unwrap_or(0),
        method,
        path,
        host: &host,
        ticket: &ticket,
    };
    metadata
        .verify(
            &ForwardingKey::new(&FORWARDING_KEY).into(),
            &header(headers, FORWARDED_SIGNATURE_HEADER),
            now(),
            30,
        )
        .is_ok()
}

pub fn respond(status: u16, body: impl Into<Bytes>) -> Response<OwnerBody> {
    let body = Full::new(body.into()).map_err(|never| match never {});
    let mut response = Response::new(body.boxed());
    *response.status_mut() = StatusCode::from_u16(status).unwrap();
    response
}

async fn owner_answer(
    mut request: Request<Incoming>,
    seen: Arc<Mutex<Vec<Seen>>>,
    behavior: Behavior,
) -> Result<Response<OwnerBody>, std::io::Error> {
    let method = request.method().to_string();
    let target = request.uri().to_string();
    let headers = request.headers().clone();
    let is_sealed = sealed(&method, &target, &headers);
    let record = |body: Bytes| {
        seen.lock().push(Seen {
            method: method.clone(),
            target: target.clone(),
            headers: headers.clone(),
            body,
            sealed: is_sealed,
        });
    };
    match behavior {
        Behavior::NotHere => {
            record(Bytes::new());
            let mut response = respond(421, "not here");
            response
                .headers_mut()
                .insert("x-agentrun-owner-not-here", "1".parse().unwrap());
            Ok(response)
        }
        Behavior::GuestMisdirected => {
            record(Bytes::new());
            Ok(respond(421, "the guest's own"))
        }
        Behavior::Hangup => {
            record(Bytes::new());
            Err(std::io::Error::other("hang up"))
        }
        Behavior::Upgrade => {
            record(Bytes::new());
            let upgrade = hyper::upgrade::on(&mut request);
            tokio::spawn(async move {
                if let Ok(upgraded) = upgrade.await {
                    let mut io = TokioIo::new(upgraded);
                    let mut buf = [0u8; 1024];
                    loop {
                        match io.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if io.write_all(&buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                }
            });
            let mut response = respond(101, Bytes::new());
            let h = response.headers_mut();
            h.insert("connection", "upgrade".parse().unwrap());
            h.insert("upgrade", "websocket".parse().unwrap());
            h.insert(
                "sec-websocket-accept",
                "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=".parse().unwrap(),
            );
            Ok(response)
        }
        other => {
            let body = request
                .into_body()
                .collect()
                .await
                .map(|b| b.to_bytes())
                .unwrap_or_default();
            record(body.clone());
            match other {
                Behavior::NotHereAfterBody => {
                    let mut response = respond(421, "not here");
                    response
                        .headers_mut()
                        .insert("x-agentrun-owner-not-here", "1".parse().unwrap());
                    Ok(response)
                }
                Behavior::Status(status, text) => {
                    let mut response = respond(status, text);
                    // A guest cannot speak for the node: the marker must never reach a client.
                    response
                        .headers_mut()
                        .insert("set-by-guest", "1".parse().unwrap());
                    Ok(response)
                }
                Behavior::Refusal(status, mark, text) => {
                    let mut response = respond(status, text);
                    let headers = response.headers_mut();
                    headers.insert("x-agentrun-refused", mark.parse().unwrap());
                    headers.insert("content-type", "application/json".parse().unwrap());
                    if status == 503 {
                        headers.insert("retry-after", "1".parse().unwrap());
                    }
                    Ok(response)
                }
                Behavior::Slow(wait) => {
                    tokio::time::sleep(wait).await;
                    Ok(respond(200, body))
                }
                Behavior::Never => std::future::pending().await,
                Behavior::Quiet => {
                    Ok(respond(200, "").map(|_| pieces(1, 5, Duration::ZERO, false)))
                }
                Behavior::Broken => {
                    let (mut sender, body) =
                        http_body_util::channel::Channel::<Bytes, std::io::Error>::new(1);
                    tokio::spawn(async move {
                        let _ = sender.send_data(Bytes::from_static(b"xxxxx")).await;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        sender.abort(std::io::Error::other("broken"));
                    });
                    Ok(respond(200, "").map(|_| body.boxed()))
                }
                Behavior::Flood => {
                    Ok(respond(200, "")
                        .map(|_| pieces(usize::MAX, 16 * 1024, Duration::ZERO, false)))
                }
                Behavior::Drip(count, wait) => {
                    Ok(respond(200, "").map(|_| pieces(count, 1, wait, true)))
                }
                Behavior::Http10 => {
                    let mut response = respond(200, "").map(|_| pieces(3, 1, Duration::ZERO, true));
                    *response.version_mut() = hyper::Version::HTTP_10;
                    Ok(response)
                }
                Behavior::Held(release) => {
                    release.notified().await;
                    Ok(respond(200, body))
                }
                _ => {
                    let mut response = respond(200, body);
                    // A guest may write any header, the platform's own too.
                    let of_guest = "11111111111111111111111111111111".parse().unwrap();
                    response.headers_mut().insert(REQUEST_ID, of_guest);
                    Ok(response)
                }
            }
        }
    }
}

pub async fn fake_owner() -> FakeOwner {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let owner = FakeOwner {
        address: listener.local_addr().unwrap(),
        seen: Arc::default(),
        behavior: Arc::new(Mutex::new(Behavior::Echo)),
    };
    let kept = owner.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let owner = kept.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request: Request<Incoming>| {
                    let seen = Arc::clone(&owner.seen);
                    let behavior = owner.behavior.lock().clone();
                    owner_answer(request, seen, behavior)
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .with_upgrades()
                    .await;
            });
        }
    });
    owner
}

/// A control plane answering from memory.
#[derive(Default)]
pub struct FakeControl {
    pub table: Mutex<Vec<(String, String)>>,
    pub owner: Mutex<Option<(String, Option<u16>)>>,
    pub refusal: Mutex<Option<(&'static str, u16)>>,
    pub retry_after: Mutex<Option<Duration>>,
    pub asked: AtomicUsize,
}

impl FakeControl {
    pub fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    pub fn route_tag_to(&self, origin: &str) {
        self.table
            .lock()
            .push((sandbox().tag().to_string(), origin.to_owned()));
    }

    pub fn answer_owner(&self, origin: &str) {
        *self.owner.lock() = Some((origin.to_owned(), None));
        *self.refusal.lock() = None;
    }

    pub fn refuse(&self, code: &'static str, status: u16) {
        *self.refusal.lock() = Some((code, status));
    }
}

impl ControlPlane for FakeControl {
    fn endpoints(&self) -> usize {
        1
    }

    async fn node_table(&self, _passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let table = DataPlaneNodeTable::new(
            self.table
                .lock()
                .iter()
                .map(|(t, a)| DataPlaneNode::new(t.clone(), a.clone()))
                .collect(),
        );
        Ok(TableAnswer { table, endpoint: 0 })
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        _not_here: &[NodeTag],
        _request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some((code, status)) = *self.refusal.lock() {
            let code = serde_json::from_value(code.into()).unwrap();
            return Err(ApiError::refused(code, status, *self.retry_after.lock()));
        }
        match self.owner.lock().clone() {
            Some((origin, _)) => Ok(DataPlaneOwner::new(sandbox.to_string(), origin)),
            None => Err(ApiError::unavailable("no API server")),
        }
    }
}

/// The bounds of a stop, in milliseconds.
pub fn stop(lame_duck: u64, drain: u64) -> StopBounds {
    StopBounds {
        lame_duck: Duration::from_millis(lame_duck),
        drain: Duration::from_millis(drain),
    }
}

/// So many relays, all of which one sandbox may have.
pub fn relays(relays: usize) -> AdmissionBounds {
    AdmissionBounds {
        relays,
        share_from: relays,
        tenant_share: relays,
        sandbox: relays,
    }
}

/// How a test ingress is set up.
#[derive(Clone, Debug)]
pub struct Options {
    pub admission: AdmissionBounds,
    pub clients: ClientBounds,
    pub head_bounds: HeadBounds,
    pub connect_timeout: Duration,
    pub trusted: Vec<ipnet::IpNet>,
    pub identity: Option<agentrun_tls::HopIdentity>,
    pub connection: ConnectionBounds,
    pub browser_domain: Option<String>,
    /// Where it listens.
    pub bind: SocketAddr,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            admission: relays(64),
            clients: ClientBounds {
                connections: 1_024,
                per_address: 256,
            },
            head_bounds: HeadBounds {
                body_idle: Duration::from_secs(10),
                head: Duration::from_secs(10),
            },
            connect_timeout: Duration::from_millis(500),
            trusted: Vec::new(),
            identity: None,
            connection: ConnectionBounds {
                head: Duration::from_secs(10),
                idle: Duration::from_secs(75),
                silence: None,
            },
            browser_domain: None,
            bind: SocketAddr::from(([127, 0, 0, 1], 0)),
        }
    }
}

pub struct Harness {
    pub address: SocketAddr,
    pub control: Arc<FakeControl>,
    pub ingress: Arc<PublicIngress<FakeControl>>,
    pub drain: Arc<Drain>,
}

pub async fn start(control: FakeControl, options: Options) -> Harness {
    let control = Arc::new(control);
    let owners = Arc::new(OwnerLookup::new(
        Arc::clone(&control),
        LookupSettings {
            route_cache_entries: 1024,
            refresh_period: Duration::from_secs(60),
            unknown_tag_refresh: Duration::from_millis(10),
        },
        None,
    ));
    owners.refresh().await.unwrap();
    let drain = Drain::new();
    let keys = KeySet::new([issuer().issuer_key()]).unwrap();
    let ingress = Arc::new(PublicIngress::new(
        IngressSettings {
            scheme: ForwardedScheme::Https,
            domains: Domains {
                sdk: Some(SDK_DOMAIN.to_owned()),
                browser: options.browser_domain,
            },
            admission: options.admission,
            clients: options.clients,
        },
        Live {
            verifier: OfflineVerifier::new(keys, 30),
            forwarding: ForwardingKey::new(&FORWARDING_KEY),
            trusted: TrustedProxies::new(options.trusted),
            head_bounds: options.head_bounds,
            connection: options.connection,
            stop: stop(0, 1_000),
            clients: Arc::new(OwnerClients::new(
                options.identity,
                options.connect_timeout,
                agentrun_tls::AddressRule {
                    own_host: true,
                    ..Default::default()
                },
            )),
        },
        owners,
        Arc::clone(&drain),
    ));
    let listener = TcpListener::bind(options.bind).await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, Arc::clone(&ingress)));
    Harness {
        address,
        control,
        ingress,
        drain,
    }
}

/// A response as the raw client read it.
#[derive(Clone, Debug)]
pub struct Raw {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Raw {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap().to_owned()
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_head(head: &str) -> (u16, Vec<(String, String)>) {
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap();
    let headers = lines
        .filter(|l| !l.is_empty())
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
        .collect();
    (status, headers)
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(end) = find(data, b"\r\n") {
        let size = usize::from_str_radix(
            std::str::from_utf8(&data[..end])
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .trim(),
            16,
        )
        .unwrap();
        if size == 0 {
            break;
        }
        let start = end + 2;
        out.extend_from_slice(&data[start..start + size]);
        data = &data[start + size + 2..];
    }
    out
}

/// Sends `request` (its head ends `Connection: close`) and reads the whole answer.
pub async fn send_raw(address: SocketAddr, request: &[u8]) -> Raw {
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(request).await.unwrap();
    read_raw(&mut stream).await
}

/// Reads an answer to the end of its connection.
pub async fn read_raw(stream: &mut TcpStream) -> Raw {
    let mut data = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut data))
        .await
        .expect("the answer ends")
        .unwrap();
    let split = find(&data, b"\r\n\r\n").expect("a head");
    let (status, headers) = parse_head(std::str::from_utf8(&data[..split]).unwrap());
    let rest = &data[split + 4..];
    let chunked = headers
        .iter()
        .any(|(n, v)| n.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked"));
    let body = if chunked {
        dechunk(rest)
    } else {
        rest.to_vec()
    };
    Raw {
        status,
        headers,
        body,
    }
}

/// A `GET` with these extra header lines.
pub async fn get(address: SocketAddr, host: &str, target: &str, extra: &[&str]) -> Raw {
    let mut request = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\n");
    for line in extra {
        request.push_str(line);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n\r\n");
    send_raw(address, request.as_bytes()).await
}

/// A `POST` of `body` with these extra header lines.
pub async fn post(
    address: SocketAddr,
    host: &str,
    target: &str,
    extra: &[&str],
    body: &str,
) -> Raw {
    let mut request = format!(
        "POST {target} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n",
        body.len()
    );
    for line in extra {
        request.push_str(line);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n\r\n");
    request.push_str(body);
    send_raw(address, request.as_bytes()).await
}

/// The path origin's target for `port`, with the ticket as `cap`.
pub fn path_target(port: u16, rest: &str, cap: &str) -> String {
    format!(
        "/sandbox/{ID}/{port}{rest}{}cap={cap}",
        if rest.contains('?') { "&" } else { "?" }
    )
}

/// The path origin's target for port 8080 of the sandbox `id`, with a ticket of its own.
pub fn target_of(id: &str) -> String {
    format!("/sandbox/{id}/8080/?cap={}", ticket(id, 8080))
}
