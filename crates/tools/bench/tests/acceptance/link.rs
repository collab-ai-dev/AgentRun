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
}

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
                            let _ = tokio::io::copy(&mut from, &mut to).await;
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

    /// Restores the link.
    pub fn restore(&self) {
        self.cut.store(false, Ordering::SeqCst);
    }
}
