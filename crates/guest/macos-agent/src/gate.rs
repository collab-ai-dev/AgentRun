//! The agent port's gate: until the service holds a binding, a connection's handshake is
//! answered with `HelloAck` and an error in place of `Ready`, and the connection is closed. Once
//! bound, the connection goes to the agent core with the bytes the gate read put back in front.

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_guest_wire::operations::{ErrorFrame, GuestFrame, HelloAck, HostFrame};
use agentrun_guest_wire::{AgentError, GuestWireVersion, decode_control, encode_control};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::service::Service;

/// A stream with bytes already read from it put back in front.
#[derive(Debug)]
pub struct Prefixed<T> {
    prefix: Vec<u8>,
    at: usize,
    inner: T,
}

impl<T> Prefixed<T> {
    /// `inner`, read from `prefix` first.
    pub fn new(prefix: Vec<u8>, inner: T) -> Prefixed<T> {
        Prefixed {
            prefix,
            at: 0,
            inner,
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Prefixed<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.at < this.prefix.len() {
            let take = (this.prefix.len() - this.at).min(buf.remaining());
            buf.put_slice(&this.prefix[this.at..this.at + take]);
            this.at += take;
            if this.at == this.prefix.len() {
                this.prefix = Vec::new();
                this.at = 0;
            }
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Prefixed<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, data)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        slices: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, slices)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// The error in place of `Ready` while the service holds no binding: retryable, as the node
/// binds the service and connects again.
pub fn unbound() -> AgentError {
    AgentError {
        code: agentrun_guest_wire::AgentErrorCode::Internal,
        message: "the service holds no binding yet: the node binds it on the management port"
            .to_string(),
        retryable: true,
    }
}

/// How long an unbound service waits for a connection's first frame: as long as the agent waits
/// for a hello.
const FIRST_FRAME: Duration = Duration::from_secs(10);

/// The first frame of `stream`, its header in front, and whether its length is one the wire has;
/// `None` where the peer ended or fell silent before. Its bytes take room as they come.
async fn first_frame<T: AsyncRead + Unpin>(stream: &mut T) -> Option<(Vec<u8>, bool)> {
    let read = async {
        let mut header = [0u8; agentrun_guest_wire::FRAME_HEADER_BYTES];
        stream.read_exact(&mut header).await.ok()?;
        let mut frame = header.to_vec();
        let Ok(length) = agentrun_guest_wire::payload_length(header) else {
            return Some((frame, false));
        };
        let mut payload = stream.take(length as u64);
        let read = payload.read_to_end(&mut frame).await.ok()?;
        (read == length).then_some((frame, true))
    };
    tokio::time::timeout(FIRST_FRAME, read).await.ok()?
}

/// Passes a bound service's connection on; reads an unbound one's first frame and passes it on
/// where the service was bound meanwhile, else answers it with the error and closes it.
pub async fn admit<T>(mut stream: T, service: &Service, build: &str) -> Option<Prefixed<T>>
where
    T: AsyncRead + AsyncWrite + Unpin,
{
    if service.bound() {
        return Some(Prefixed::new(Vec::new(), stream));
    }
    let (frame, whole) = first_frame(&mut stream).await?;
    if service.bound() {
        return Some(Prefixed::new(frame, stream));
    }
    let hello = whole
        && matches!(
            decode_control::<HostFrame>(&frame[agentrun_guest_wire::FRAME_HEADER_BYTES..]),
            Ok(HostFrame::Hello(_))
        );
    let mut answer = Vec::new();
    if hello
        && let Ok(ack) = encode_control(&GuestFrame::HelloAck(HelloAck {
            wire: GuestWireVersion::CURRENT,
            agent: build.to_string(),
        }))
    {
        answer.extend(ack);
    }
    if let Ok(error) = encode_control(&GuestFrame::Error(ErrorFrame {
        request_id: None,
        error: unbound(),
    })) {
        answer.extend(error);
    }
    let _ = stream.write_all(&answer).await;
    let _ = stream.shutdown().await;
    None
}

#[cfg(test)]
#[path = "gate.test.rs"]
mod tests;
