//! A scriptable HTTP/1.1 server on a loopback port: each request is answered by a handler that
//! says what to send and how (delays, chunks, stalls, early closes).

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// One request as the server read it.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// The request target as sent: path and query.
    pub target: String,
    /// Header names in lower case.
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("")
    }

    pub fn query(&self) -> &str {
        self.target.split_once('?').map_or("", |(_, q)| q)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    pub fn query_value(&self, name: &str) -> Option<String> {
        self.query().split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (k == name).then(|| percent_decode(v))
        })
    }

    pub fn has_query(&self, name: &str) -> bool {
        self.query()
            .split('&')
            .any(|pair| pair.split_once('=').map_or(pair, |(k, _)| k) == name)
    }
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&text[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// How the body goes out.
#[derive(Clone, Debug)]
pub enum BodyPlan {
    /// All at once, with `Content-Length`.
    Whole,
    /// In pieces of `piece` bytes, each after `delay`, with `Content-Length`.
    Paced { piece: usize, delay: Duration },
    /// `sent` bytes, then silence until the client hangs up.
    StallAfter { sent: usize },
    /// `sent` bytes of a longer declared length, then the connection closes.
    CloseAfter { sent: usize },
    /// Chunked transfer encoding (no `Content-Length`), ending cleanly.
    Chunked,
}

/// One answer.
#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// A wait before the head.
    pub delay: Duration,
    pub plan: BodyPlan,
}

impl Response {
    pub fn new(status: u16) -> Self {
        Response {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            delay: Duration::ZERO,
            plan: BodyPlan::Whole,
        }
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn plan(mut self, plan: BodyPlan) -> Self {
        self.plan = plan;
        self
    }
}

pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync>;

/// A running server.
pub struct Server {
    pub addr: std::net::SocketAddr,
    pub requests: Arc<AtomicUsize>,
    pub connections: Arc<AtomicUsize>,
    pub log: Arc<parking_lot::Mutex<Vec<Request>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    pub async fn start(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handler: Handler = Arc::new(handler);
        let requests = Arc::new(AtomicUsize::new(0));
        let connections = Arc::new(AtomicUsize::new(0));
        let accepted = Arc::clone(&connections);
        let log = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let (count, record) = (Arc::clone(&requests), Arc::clone(&log));
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                accepted.fetch_add(1, Ordering::SeqCst);
                let handler = Arc::clone(&handler);
                let (count, record) = (Arc::clone(&count), Arc::clone(&record));
                tokio::spawn(async move {
                    let _ = serve(stream, handler, count, record).await;
                });
            }
        });
        Server {
            addr,
            requests,
            connections,
            log,
            task,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    pub fn count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

async fn read_request(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> Option<Request> {
    loop {
        if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
            let mut lines = head.split("\r\n");
            let mut first = lines.next()?.split(' ');
            let method = first.next()?.to_owned();
            let target = first.next()?.to_owned();
            let mut headers = BTreeMap::new();
            for line in lines {
                let (name, value) = line.split_once(':')?;
                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
            let length: usize = headers
                .get("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let start = end + 4;
            while buffer.len() < start + length {
                let mut chunk = [0u8; 65536];
                let n = stream.read(&mut chunk).await.ok()?;
                if n == 0 {
                    return None;
                }
                buffer.extend_from_slice(&chunk[..n]);
            }
            let body = buffer[start..start + length].to_vec();
            buffer.drain(..start + length);
            return Some(Request {
                method,
                target,
                headers,
                body,
            });
        }
        let mut chunk = [0u8; 65536];
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    }
}

async fn serve(
    mut stream: TcpStream,
    handler: Handler,
    count: Arc<AtomicUsize>,
    record: Arc<parking_lot::Mutex<Vec<Request>>>,
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    while let Some(request) = read_request(&mut stream, &mut buffer).await {
        count.fetch_add(1, Ordering::SeqCst);
        record.lock().push(request.clone());
        let response = handler(&request);
        if !response.delay.is_zero() {
            tokio::time::sleep(response.delay).await;
        }
        let mut head = format!("HTTP/1.1 {} X\r\n", response.status);
        for (name, value) in &response.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let head_only = request.method == "HEAD";
        match response.plan {
            BodyPlan::Chunked => head.push_str("transfer-encoding: chunked\r\n\r\n"),
            _ => {
                let declared = response
                    .headers
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case("content-length"));
                if !declared {
                    head.push_str(&format!("content-length: {}\r\n", response.body.len()));
                }
                head.push_str("\r\n");
            }
        }
        stream.write_all(head.as_bytes()).await?;
        if head_only {
            continue;
        }
        match response.plan {
            BodyPlan::Whole => stream.write_all(&response.body).await?,
            BodyPlan::Paced { piece, delay } => {
                for part in response.body.chunks(piece.max(1)) {
                    tokio::time::sleep(delay).await;
                    stream.write_all(part).await?;
                    stream.flush().await?;
                }
            }
            BodyPlan::StallAfter { sent } => {
                stream.write_all(&response.body[..sent]).await?;
                stream.flush().await?;
                // Silence until the client hangs up.
                let mut sink = [0u8; 1024];
                loop {
                    match stream.read(&mut sink).await {
                        Ok(0) | Err(_) => return Ok(()),
                        Ok(_) => {}
                    }
                }
            }
            BodyPlan::CloseAfter { sent } => {
                stream.write_all(&response.body[..sent]).await?;
                stream.flush().await?;
                return Ok(());
            }
            BodyPlan::Chunked => {
                if !response.body.is_empty() {
                    stream
                        .write_all(format!("{:x}\r\n", response.body.len()).as_bytes())
                        .await?;
                    stream.write_all(&response.body).await?;
                    stream.write_all(b"\r\n").await?;
                }
                stream.write_all(b"0\r\n\r\n").await?;
            }
        }
        stream.flush().await?;
    }
    Ok(())
}
