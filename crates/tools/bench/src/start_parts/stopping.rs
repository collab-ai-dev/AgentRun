//! An HTTP origin on this host some of whose answers stop amid their bodies: the connection stays
//! open and no byte comes any more, until whoever asked closes it.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_bench::levels::error::Result;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;

use crate::cell::Named;

/// The longest head of a request.
const MAX_HEAD: usize = 16 << 10;

/// The origin. Every name holds the same bytes.
#[derive(Debug)]
pub struct Stopping {
    content: Bytes,
    /// How long an answer takes until its first byte.
    delay: Duration,
    /// One answer in so many stops...
    one_in: u64,
    /// ...after this many bytes, or halfway through a shorter body.
    after: usize,
    requests: AtomicU64,
}

impl Stopping {
    /// Serves `content` on `runtime`, one answer in `one_in` only up to `after` bytes; answers the
    /// origin and where it listens.
    pub fn serve(
        runtime: &Handle,
        content: Bytes,
        delay: Duration,
        (one_in, after): (u64, usize),
    ) -> Result<(Arc<Stopping>, SocketAddr)> {
        let listener = runtime
            .block_on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))
            .named("the origin's port")?;
        let address = listener.local_addr().named("the origin's port")?;
        let origin = Arc::new(Stopping {
            content,
            delay,
            one_in,
            after,
            requests: AtomicU64::new(0),
        });
        let serving = Arc::clone(&origin);
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let origin = Arc::clone(&serving);
                // A connection that breaks is the asker's to notice.
                tokio::spawn(async move { origin.connection(stream).await.ok() });
            }
        });
        Ok((origin, address))
    }

    /// The requests that came.
    pub fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    async fn connection(&self, mut stream: TcpStream) -> std::io::Result<()> {
        stream.set_nodelay(true)?;
        let mut head = Vec::new();
        loop {
            let end = loop {
                if let Some(at) = head.windows(4).position(|four| four == b"\r\n\r\n") {
                    break at + 4;
                }
                if head.len() > MAX_HEAD || stream.read_buf(&mut head).await? == 0 {
                    return Ok(());
                }
            };
            let asked = range_of(&head[..end]).filter(|(_, last)| *last < self.content.len());
            head.drain(..end);
            let Some((first, last)) = asked else {
                return stream
                    .write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\ncontent-length: 0\r\n\r\n")
                    .await;
            };
            let number = self.requests.fetch_add(1, Ordering::Relaxed) + 1;
            tokio::time::sleep(self.delay).await;
            let body = &self.content[first..=last];
            let answer = format!(
                "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {first}-{last}/{}\r\n\
                 content-length: {}\r\n\r\n",
                self.content.len(),
                body.len()
            );
            stream.write_all(answer.as_bytes()).await?;
            if number.is_multiple_of(self.one_in) {
                let sent = self.after.min(body.len() / 2);
                stream.write_all(&body[..sent]).await?;
                // Nothing more is sent: the next read ends as the asker closes.
                while stream.read_buf(&mut head).await? > 0 {
                    head.clear();
                }
                return Ok(());
            }
            stream.write_all(body).await?;
        }
    }
}

/// The first and the last byte that the request `head` asks for.
fn range_of(head: &[u8]) -> Option<(usize, usize)> {
    let head = std::str::from_utf8(head).ok()?;
    let (_, range) = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("range"))?;
    let (first, last) = range.trim().strip_prefix("bytes=")?.split_once('-')?;
    let (first, last) = (first.parse().ok()?, last.parse().ok()?);
    (first <= last).then_some((first, last))
}

#[cfg(test)]
#[path = "stopping.test.rs"]
mod tests;
