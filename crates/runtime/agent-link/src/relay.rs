//! The byte copy of a relay: both ways at once, with half-close, until both directions end or
//! no byte moves either way for the idle bound. The copy adds no work per byte beyond the
//! reads and writes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use snafu::ResultExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::Instant;

use crate::error::{Error, IoSnafu};

/// How a relay copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRelay {
    /// The relay ends after this long with no byte either way.
    pub idle: Duration,
    /// The copy buffer of each direction.
    pub buffer_bytes: usize,
}

impl Default for ByteRelay {
    fn default() -> Self {
        ByteRelay {
            idle: Duration::from_secs(610),
            buffer_bytes: 64 << 10,
        }
    }
}

/// How a relay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayEnd {
    /// Bytes copied from the first stream to the second.
    pub forward: u64,
    /// Bytes copied from the second stream to the first.
    pub backward: u64,
    /// Whether it ended for idleness rather than both ends closing.
    pub idle: bool,
}

impl ByteRelay {
    /// Copies between `a` and `b` until both directions end (each end's close is passed on as
    /// a half-close of the other) or the relay is idle.
    pub async fn run<A, B>(&self, a: A, b: B) -> Result<RelayEnd, Error>
    where
        A: AsyncRead + AsyncWrite,
        B: AsyncRead + AsyncWrite,
    {
        let start = Instant::now();
        let last = AtomicU64::new(0);
        let forward = AtomicU64::new(0);
        let backward = AtomicU64::new(0);
        let (mut a_read, mut a_write) = tokio::io::split(a);
        let (mut b_read, mut b_write) = tokio::io::split(b);
        let buffer = self.buffer_bytes.max(1);
        let both = async {
            tokio::try_join!(
                copy(&mut a_read, &mut b_write, buffer, start, &last, &forward),
                copy(&mut b_read, &mut a_write, buffer, start, &last, &backward),
            )
        };
        let idle = async {
            loop {
                let quiet_since = start + Duration::from_millis(last.load(Ordering::Relaxed));
                let until = quiet_since + self.idle;
                if Instant::now() >= until {
                    return;
                }
                tokio::time::sleep_until(until).await;
            }
        };
        let idle = tokio::select! {
            copied = both => {
                copied.context(IoSnafu)?;
                false
            }
            () = idle => true,
        };
        Ok(RelayEnd {
            forward: forward.load(Ordering::Relaxed),
            backward: backward.load(Ordering::Relaxed),
            idle,
        })
    }
}

async fn copy<R, W>(
    reader: &mut R,
    writer: &mut W,
    buffer: usize,
    start: Instant,
    last: &AtomicU64,
    total: &AtomicU64,
) -> std::io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; buffer];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            writer.shutdown().await?;
            return Ok(());
        }
        writer.write_all(&buf[..n]).await?;
        total.fetch_add(n as u64, Ordering::Relaxed);
        let elapsed = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        last.store(elapsed, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "relay.test.rs"]
mod tests;
