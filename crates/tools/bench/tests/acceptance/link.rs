//! A link between two processes that a scenario can cut, as `tc` cuts a network path: a TCP
//! relay on a localhost port of its own in front of the real listener. A cut closes every
//! connection it carries and refuses new ones until the link is restored.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use crate::steps::Ctx;

/// One link.
#[derive(Debug, Clone)]
pub struct Link {
    /// Where the link listens.
    pub address: SocketAddr,
    target: Arc<Mutex<SocketAddr>>,
    cut: Arc<AtomicBool>,
    carried: Arc<Mutex<Vec<tokio::task::AbortHandle>>>,
    /// Until when a connection waits before it is relayed, as `tc` delays a path.
    held_until: Arc<Mutex<Option<tokio::time::Instant>>>,
    /// Requests are relayed and their answers dropped, as `tc` drops a path's way back.
    drop_answers: Arc<AtomicBool>,
    /// What each connection relayed while answers were dropped, with when it began.
    dropped: Arc<Mutex<Vec<Relayed>>>,
}

/// What one connection relayed, with when it began.
type Relayed = (std::time::Instant, Vec<u8>);

impl Link {
    /// A link on `runtime` from a fresh localhost port to `target`.
    pub fn start(runtime: &tokio::runtime::Runtime, target: SocketAddr) -> Result<Link, String> {
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .ctx("a link binds its port")?;
        let address = listener.local_addr().ctx("a link's address")?;
        let link = Link {
            address,
            target: Arc::new(Mutex::new(target)),
            cut: Arc::new(AtomicBool::new(false)),
            carried: Arc::new(Mutex::new(Vec::new())),
            held_until: Arc::new(Mutex::new(None)),
            drop_answers: Arc::new(AtomicBool::new(false)),
            dropped: Arc::new(Mutex::new(Vec::new())),
        };
        let serving = link.clone();
        runtime.spawn(async move {
            while let Ok((mut inbound, _)) = listener.accept().await {
                if serving.cut.load(Ordering::SeqCst) {
                    drop(inbound);
                    continue;
                }
                let target = *serving.target.lock();
                let held_until = *serving.held_until.lock();
                let drop_answers = serving.drop_answers.load(Ordering::SeqCst);
                let dropped = Arc::clone(&serving.dropped);
                let relay = tokio::spawn(async move {
                    if let Some(until) = held_until {
                        tokio::time::sleep_until(until).await;
                    }
                    if drop_answers {
                        if let Ok(outbound) = tokio::net::TcpStream::connect(target).await {
                            let (mut from, _to_client) = inbound.into_split();
                            let (mut answers, mut to) = outbound.into_split();
                            let sink = tokio::spawn(async move {
                                let _ = tokio::io::copy(&mut answers, &mut tokio::io::sink()).await;
                            });
                            let index = {
                                let mut dropped = dropped.lock();
                                dropped.push((std::time::Instant::now(), Vec::new()));
                                dropped.len() - 1
                            };
                            let mut buffer = vec![0u8; 16 * 1024];
                            loop {
                                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                                let read = match from.read(&mut buffer).await {
                                    Ok(0) | Err(_) => break,
                                    Ok(read) => read,
                                };
                                if let Some((_, kept)) = dropped.lock().get_mut(index) {
                                    kept.extend_from_slice(&buffer[..read]);
                                }
                                if to.write_all(&buffer[..read]).await.is_err() {
                                    break;
                                }
                            }
                            sink.abort();
                        }
                        return;
                    }
                    if let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
                let mut carried = serving.carried.lock();
                carried.retain(|handle| !handle.is_finished());
                carried.push(relay.abort_handle());
            }
        });
        Ok(link)
    }

    /// Points the link at another listener.
    pub fn retarget(&self, target: SocketAddr) {
        *self.target.lock() = target;
    }

    /// Cuts the link: what it carries closes, and it refuses what comes until restored.
    pub fn cut(&self) {
        self.cut.store(true, Ordering::SeqCst);
        for handle in self.carried.lock().drain(..) {
            handle.abort();
        }
    }

    /// Delays the link for `delay`: what it carries closes, and every connection made until
    /// then waits that long before anything it sent is relayed.
    pub fn delay(&self, delay: std::time::Duration) {
        *self.held_until.lock() = Some(tokio::time::Instant::now() + delay);
        for handle in self.carried.lock().drain(..) {
            handle.abort();
        }
    }

    /// Relays requests and drops their answers, or stops doing so; what the link carries
    /// closes either way.
    pub fn drop_answers(&self, drop: bool) {
        self.drop_answers.store(drop, Ordering::SeqCst);
        for handle in self.carried.lock().drain(..) {
            handle.abort();
        }
    }

    /// The JSON bodies of the requests to `path` relayed while answers were dropped, each with
    /// when its connection began.
    pub fn dropped_requests(&self, path: &str) -> Vec<(std::time::Instant, serde_json::Value)> {
        let line = format!(" {path} HTTP/1.1\r\n");
        let mut found = Vec::new();
        for (at, bytes) in self.dropped.lock().iter() {
            let text = String::from_utf8_lossy(bytes);
            let mut rest: &str = &text;
            while let Some(start) = rest.find(&line) {
                rest = &rest[start..];
                let Some(end) = rest.find("\r\n\r\n") else {
                    break;
                };
                let head = rest[..end].to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|header| header.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                let body = rest.get(end + 4..end + 4 + length).unwrap_or("");
                if let Ok(value) = serde_json::from_str(body) {
                    found.push((*at, value));
                }
                rest = &rest[end..];
            }
        }
        found
    }

    /// Restores the link.
    pub fn restore(&self) {
        self.cut.store(false, Ordering::SeqCst);
    }
}
