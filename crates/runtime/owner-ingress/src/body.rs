//! The response body every answer of owner ingress takes, and the body of a guest's answer that
//! holds its session.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body_util::BodyExt;
use http_body_util::combinators::BoxBody;
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use tokio_util::sync::WaitForCancellationFutureOwned;

use crate::sdk::SdkFlight;
use crate::session::SessionPermit;

/// The error a relayed body ends with.
pub type BodyError = Box<dyn std::error::Error + Send + Sync>;

/// Every response body of owner ingress.
pub type Body = BoxBody<Bytes, BodyError>;

/// A whole body of these bytes.
pub fn full(bytes: impl Into<Bytes>) -> Body {
    http_body_util::Full::new(bytes.into())
        .map_err(|never| match never {})
        .boxed()
}

/// An empty body.
pub fn empty() -> Body {
    full(Bytes::new())
}

/// The run ended while its session's body was still flowing.
#[derive(Debug)]
pub(crate) struct RunEnded;

impl std::fmt::Display for RunEnded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the run the session was bound to ended")
    }
}

impl std::error::Error for RunEnded {}

/// A guest's response body that holds its session until it ends, and ends at once when the run
/// it was bound to ends.
pub(crate) struct SessionBody<B> {
    inner: B,
    ended: Pin<Box<WaitForCancellationFutureOwned>>,
    _permit: SessionPermit,
    _flight: Option<SdkFlight>,
}

impl<B> SessionBody<B> {
    pub(crate) fn new(inner: B, permit: SessionPermit, flight: Option<SdkFlight>) -> Self {
        let ended = Box::pin(permit.ended().cancelled_owned());
        SessionBody {
            inner,
            ended,
            _permit: permit,
            _flight: flight,
        }
    }
}

impl<B> HttpBody for SessionBody<B>
where
    B: HttpBody<Data = Bytes> + Unpin,
    B::Error: Into<BodyError>,
{
    type Data = Bytes;
    type Error = BodyError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BodyError>>> {
        if self.ended.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Some(Err(Box::new(RunEnded))));
        }
        Pin::new(&mut self.inner)
            .poll_frame(cx)
            .map(|frame| frame.map(|result| result.map_err(Into::into)))
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

impl<B> std::fmt::Debug for SessionBody<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionBody").finish_non_exhaustive()
    }
}
