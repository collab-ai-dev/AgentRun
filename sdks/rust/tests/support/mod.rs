//! A local mock of the public API and of owner ingress: each request is recorded and answered
//! by the test's handler; an agent or port upgrade is served by the scripted agent or an echo.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

pub mod agent;

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use http::{HeaderMap, Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::net::TcpListener;

pub const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";
pub const OTHER_SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000002-n0000001";
pub const OPERATION: &str = "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b";

/// One request the mock received.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub method: Method,
    /// The path and query, as sent.
    pub target: String,
    pub path: String,
    pub query: Option<String>,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Recorded {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }
}

/// How the mock answers one request.
#[derive(Clone, Debug)]
pub enum Reply {
    Json {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: Value,
    },
    Text {
        status: u16,
        body: &'static str,
    },
    /// A body of a given content type.
    Typed {
        status: u16,
        content_type: &'static str,
        body: String,
    },
    /// Bytes with headers of their own.
    Bytes {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
    },
    /// Switches protocols and serves the scripted agent.
    Agent(agent::Hello),
    /// Switches protocols and echoes every byte back.
    Echo,
    /// Drops the connection without an answer.
    Hangup,
}

pub fn ok(body: Value) -> Reply {
    status(200, body)
}

pub fn status(status: u16, body: Value) -> Reply {
    Reply::Json {
        status,
        headers: Vec::new(),
        body,
    }
}

/// An error answer with the contract's body.
pub fn error(status: u16, code: &str, retryable: bool) -> Reply {
    Reply::Json {
        status,
        headers: Vec::new(),
        body: json!({"code": code, "message": format!("mock {code}"), "retryable": retryable,
            "request_id": "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b"}),
    }
}

/// A retryable error that advises `retry_after_ms` and `Retry-After`.
pub fn retry_after(status: u16, code: &str, ms: u64) -> Reply {
    Reply::Json {
        status,
        headers: vec![("retry-after", ms.div_ceil(1000).max(1).to_string())],
        body: json!({"code": code, "message": "later", "retryable": true,
            "request_id": "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b", "retry_after_ms": ms}),
    }
}

type Handler = dyn Fn(&Recorded) -> Reply + Send + Sync;

/// The mock server.
pub struct Mock {
    pub address: SocketAddr,
    requests: Arc<Mutex<Vec<Recorded>>>,
    pub seen: Arc<Mutex<agent::Seen>>,
}

impl Mock {
    /// Serves `handler` on a fresh loopback port.
    pub async fn start(handler: impl Fn(&Recorded) -> Reply + Send + Sync + 'static) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::new(Mutex::new(agent::Seen::default()));
        let handler: Arc<Handler> = Arc::new(handler);
        let (requests_task, seen_task) = (Arc::clone(&requests), Arc::clone(&seen));
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let handler = Arc::clone(&handler);
                let requests = Arc::clone(&requests_task);
                let seen = Arc::clone(&seen_task);
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let handler = Arc::clone(&handler);
                        let requests = Arc::clone(&requests);
                        let seen = Arc::clone(&seen);
                        async move { answer(request, &*handler, &requests, seen).await }
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .with_upgrades()
                        .await;
                });
            }
        });
        Mock {
            address,
            requests,
            seen,
        }
    }

    pub fn endpoint(&self) -> String {
        format!("http://{}", self.address)
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().clone()
    }

    /// The one request the mock received.
    pub fn only(&self) -> Recorded {
        let requests = self.requests();
        assert_eq!(requests.len(), 1, "{requests:#?}");
        requests[0].clone()
    }
}

#[derive(Debug)]
struct Hangup;

impl std::fmt::Display for Hangup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("hang up")
    }
}

impl std::error::Error for Hangup {}

async fn answer(
    mut request: Request<Incoming>,
    handler: &Handler,
    requests: &Mutex<Vec<Recorded>>,
    seen: Arc<Mutex<agent::Seen>>,
) -> Result<Response<Full<Bytes>>, Hangup> {
    let upgrade = hyper::upgrade::on(&mut request);
    let (parts, body) = request.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    let recorded = Recorded {
        method: parts.method,
        target: parts.uri.to_string(),
        path: parts.uri.path().to_string(),
        query: parts.uri.query().map(str::to_string),
        headers: parts.headers,
        body,
    };
    requests.lock().push(recorded.clone());
    let reply = handler(&recorded);
    let switch =
        |upgrade: hyper::upgrade::OnUpgrade,
         serve: Box<dyn FnOnce(TokioIo<hyper::upgrade::Upgraded>) + Send>| {
            tokio::spawn(async move {
                if let Ok(upgraded) = upgrade.await {
                    serve(TokioIo::new(upgraded));
                }
            });
            Response::builder()
                .status(StatusCode::SWITCHING_PROTOCOLS)
                .header("connection", "upgrade")
                .header("upgrade", "agentrun-vsock")
                .body(Full::new(Bytes::new()))
                .unwrap()
        };
    Ok(match reply {
        Reply::Json {
            status,
            headers,
            body,
        } => {
            let mut response = Response::builder()
                .status(status)
                .header("content-type", "application/json");
            for (name, value) in headers {
                response = response.header(name, value);
            }
            response
                .body(Full::new(Bytes::from(serde_json::to_vec(&body).unwrap())))
                .unwrap()
        }
        Reply::Text { status, body } => Response::builder()
            .status(status)
            .body(Full::new(Bytes::from_static(body.as_bytes())))
            .unwrap(),
        Reply::Typed {
            status,
            content_type,
            body,
        } => Response::builder()
            .status(status)
            .header("content-type", content_type)
            .body(Full::new(Bytes::from(body)))
            .unwrap(),
        Reply::Bytes {
            status,
            headers,
            body,
        } => {
            let mut response = Response::builder().status(status);
            for (name, value) in headers {
                response = response.header(name, value);
            }
            response.body(Full::new(Bytes::from(body))).unwrap()
        }
        Reply::Agent(hello) => switch(
            upgrade,
            Box::new(move |io| {
                tokio::spawn(agent::serve(io, hello, seen));
            }),
        ),
        Reply::Echo => switch(
            upgrade,
            Box::new(|io| {
                tokio::spawn(async move {
                    let (mut reader, mut writer) = tokio::io::split(io);
                    let _ = tokio::io::copy(&mut reader, &mut writer).await;
                    let _ = tokio::io::AsyncWriteExt::shutdown(&mut writer).await;
                });
            }),
        ),
        Reply::Hangup => return Err(Hangup),
    })
}

/// Counts calls, for a handler that answers by attempt.
#[derive(Clone, Debug, Default)]
pub struct Counter(Arc<AtomicUsize>);

impl Counter {
    /// The number of this call, from 1.
    pub fn next(&self) -> usize {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn get(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

pub fn ticket(id: &str) -> Value {
    json!({"sandbox_id": id, "ticket": "atk1.renewed.ticket", "expires_at_ms": u64::MAX / 2})
}
