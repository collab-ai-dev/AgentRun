//! The API client: HTTP/1.1 over the VMM's Unix socket, one connection a request, with the
//! descriptors a request lends sent as `SCM_RIGHTS` on its first bytes.
//!
//! The driver's calls block (the node runs each on a blocking thread of its runtime); the
//! client runs each exchange as a task of the node's async runtime and waits for its answer, and
//! never starts a runtime of its own. A call from the one thread of a current-thread runtime is
//! refused: that thread alone could run the exchange it would wait for.

use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use bytes::Bytes;
use http::header::{ACCEPT, CONTENT_TYPE, HOST};
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use serde::de::DeserializeOwned;
use snafu::ResultExt;
use tokio::io::{AsyncRead, AsyncWrite, Interest, ReadBuf};
use tokio::net::UnixStream;
use tokio::runtime::{Handle, RuntimeFlavor};

use super::call::ApiCall;
use super::model::FaultBody;
use crate::error::{
    ConnectSnafu, ExchangeSnafu, FirecrackerError, JsonSnafu, NoAnswerSnafu, OnRuntimeThreadSnafu,
    RequestSnafu, Result,
};

/// The VMM's answer to a request that succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Bytes,
}

/// A client of one VMM's API socket.
#[derive(Clone, Debug)]
pub struct ApiClient {
    socket: PathBuf,
    runtime: Handle,
}

impl ApiClient {
    /// A client of the socket at `socket`, whose exchanges run on `runtime`.
    pub fn new(socket: PathBuf, runtime: Handle) -> Self {
        ApiClient { socket, runtime }
    }

    /// The socket's path.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The same client after the socket moved to `socket`.
    pub fn moved_to(&self, socket: PathBuf) -> Self {
        ApiClient {
            socket,
            runtime: self.runtime.clone(),
        }
    }

    /// Sends `call`, lending `fds`, and waits at most `bound` for the answer. An answer that is
    /// not a success is a [`FirecrackerError::Fault`] with its `fault_message`.
    pub fn call(&self, call: &ApiCall, fds: &[BorrowedFd<'_>], bound: Duration) -> Result<Answer> {
        if Handle::try_current()
            .is_ok_and(|current| current.runtime_flavor() == RuntimeFlavor::CurrentThread)
        {
            return OnRuntimeThreadSnafu { call: call.name() }.fail();
        }
        // The request's own copies close with the request.
        let owned = fds
            .iter()
            .map(|fd| fd.try_clone_to_owned())
            .collect::<io::Result<Vec<OwnedFd>>>()
            .map_err(|error| FirecrackerError::host("a lent descriptor cannot be copied", error))?;
        let name = call.name();
        let socket = self.socket.clone();
        let request = call.clone();
        // The exchange is a task of the runtime; this thread (a blocking thread of the runtime,
        // or one of its own) waits for its answer.
        let (answered, answer) = std::sync::mpsc::sync_channel(1);
        self.runtime.spawn(async move {
            let exchange = send(&socket, &request, owned);
            let _ = answered.send(tokio::time::timeout(bound, exchange).await);
        });
        match answer.recv() {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) | Err(_) => NoAnswerSnafu {
                call: name,
                waited: bound,
            }
            .fail(),
        }
    }

    /// Sends `call` and decodes its answer's body.
    pub fn get<T: DeserializeOwned>(&self, call: &ApiCall, bound: Duration) -> Result<T> {
        let answer = self.call(call, &[], bound)?;
        serde_json::from_slice(&answer.body).context(JsonSnafu {
            what: "the VMM's answer",
        })
    }
}

/// One exchange: connect, send the request with its descriptors, read the whole answer.
pub async fn send(socket: &Path, call: &ApiCall, fds: Vec<OwnedFd>) -> Result<Answer> {
    let name = call.name();
    let body = call.body().context(JsonSnafu {
        what: "a request body",
    })?;
    let stream = UnixStream::connect(socket).await.context(ConnectSnafu {
        call: name,
        path: socket.to_path_buf(),
    })?;
    let io = TokioIo::new(FdStream { stream, fds });
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .context(ExchangeSnafu { call: name })?;
    let mut request = http::Request::builder()
        .method(call.method())
        .uri(call.path())
        .header(HOST, "localhost")
        .header(ACCEPT, "application/json");
    if body.is_some() {
        request = request.header(CONTENT_TYPE, "application/json");
    }
    let request = request
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .context(RequestSnafu { call: name })?;
    let exchange = async move {
        let response = sender
            .send_request(request)
            .await
            .context(ExchangeSnafu { call: name })?;
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .context(ExchangeSnafu { call: name })?
            .to_bytes();
        Ok::<_, FirecrackerError>((status, body))
    };
    // The connection ends once the exchange drops its sender, or when the VMM closes it; the
    // exchange's own result decides.
    let (answer, _ended) = tokio::join!(exchange, connection);
    let (status, body) = answer?;
    if status.is_success() {
        return Ok(Answer {
            status: status.as_u16(),
            body,
        });
    }
    let fault = match serde_json::from_slice::<FaultBody>(&body) {
        Ok(fault) => fault.fault_message,
        Err(_) => String::from_utf8_lossy(&body).into_owned(),
    };
    Err(crate::error::FaultSnafu {
        call: name,
        status: status.as_u16(),
        fault,
    }
    .build())
}

/// A Unix stream whose first write carries the request's descriptors as `SCM_RIGHTS`.
struct FdStream {
    stream: UnixStream,
    fds: Vec<OwnedFd>,
}

impl AsyncRead for FdStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for FdStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if this.fds.is_empty() || buf.is_empty() {
            return Pin::new(&mut this.stream).poll_write(cx, buf);
        }
        loop {
            ready!(this.stream.poll_write_ready(cx))?;
            let sent = this.stream.try_io(Interest::WRITABLE, || {
                send_with_fds(&this.stream, buf, &this.fds)
            });
            match sent {
                Ok(written) => {
                    // The kernel holds its own references now; the request's copies close.
                    this.fds.clear();
                    return Poll::Ready(Ok(written));
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Err(error) => return Poll::Ready(Err(error)),
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }
}

fn send_with_fds(stream: &UnixStream, buf: &[u8], fds: &[OwnedFd]) -> io::Result<usize> {
    let borrowed: Vec<BorrowedFd<'_>> = fds.iter().map(AsFd::as_fd).collect();
    let mut space =
        vec![MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(borrowed.len()))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(&borrowed)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the descriptors do not fit their control message",
        ));
    }
    rustix::net::sendmsg(
        stream,
        &[IoSlice::new(buf)],
        &mut control,
        SendFlags::empty(),
    )
    .map_err(io::Error::from)
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
