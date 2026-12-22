//! The simulated link of one replica and one node: the node's gRPC service, called in process,
//! behind drawn delays, order, late answers and silence.
//!
//! - A unary call and its reply are messages of their own. A call that left arrives, also where
//!   its caller stopped waiting, as one on a real connection may.
//! - A channel is a line each way. Every frame has the delay it drew, from when it was sent, and
//!   arrives after the frames before it; the delays of a line never add up.
//! - A silent node keeps its connections: what is under way waits for the outage to end. Where
//!   the outage outlasts the detection bound, each side finds its channel broken at that bound.
//! - The frames of a node are encoded on its runtime and decoded on the replica's.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer;
use http::{Request, Response};
use hyper::body::{Body as _, Bytes, Frame};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tonic::Status;
use tonic::body::Body;
use tower::Service;

use crate::clock::CellClock;
use crate::draw::{Span, key, one_of};
use crate::node::MockNode;

/// Frames a line holds: a sender waits past it.
const LINE_FRAMES: usize = 1_024;

/// How long a node that does not answer keeps a call, past any caller's bound.
const NEVER: Duration = Duration::from_secs(60);

/// When a node is silent, in milliseconds of load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Outage {
    pub(crate) from: u64,
    /// When it speaks again; none for never.
    pub(crate) until: Option<u64>,
    /// When its connections are found broken.
    pub(crate) cut: Option<u64>,
}

/// What a link does to a message.
#[derive(Clone, Debug)]
pub(crate) struct Weather {
    pub(crate) seed: u64,
    pub(crate) delay: Span,
    /// Answers that come late, per mille, and how many times their delay.
    pub(crate) late_per_mille: u64,
    pub(crate) late_factor: u64,
}

/// One replica's link to one node.
#[derive(Debug)]
pub(crate) struct Link {
    pub(crate) clock: Arc<CellClock>,
    pub(crate) weather: Arc<Weather>,
    pub(crate) node: u64,
    pub(crate) replica: u64,
    /// Where the node runs.
    pub(crate) runtime: Handle,
    pub(crate) outage: Option<Outage>,
    /// It answers no call; its channel is well.
    pub(crate) mute: bool,
}

impl Link {
    fn draw(&self, message: u64) -> u64 {
        key(&[self.weather.seed, self.node, self.replica, message])
    }

    fn delay(&self, message: u64) -> Duration {
        Duration::from_millis(self.weather.delay.draw(self.draw(message)))
    }

    /// Whether the node is silent now, and until when.
    fn silent(&self) -> Option<Option<u64>> {
        let now = self.clock.load_ms()?;
        let outage = self.outage?;
        (now >= outage.from && outage.until.is_none_or(|until| now < until)).then_some(outage.until)
    }

    /// Waits until the node hears and is heard; `false` where it never is again.
    async fn heard(&self) -> bool {
        while let Some(until) = self.silent() {
            let Some(until) = until else {
                return false;
            };
            tokio::time::sleep_until(self.clock.load_at(until).await).await;
        }
        true
    }

    /// Resolves when a connection that is open now is found broken; never for a node whose
    /// connections last.
    async fn cut(&self) {
        let cut = self
            .outage
            .and_then(|outage| outage.cut)
            .filter(|cut| self.clock.load_ms().is_none_or(|now| now < *cut));
        match cut {
            Some(cut) => tokio::time::sleep_until(self.clock.load_at(cut).await).await,
            None => std::future::pending().await,
        }
    }

    /// A line that carries `body` from `from`, where its frames are made, to `to`.
    fn line(self: &Arc<Self>, body: Body, from: &Handle, to: &Handle) -> Body {
        let (sent, mut line) =
            mpsc::channel::<(Instant, Result<Frame<Bytes>, Status>)>(LINE_FRAMES);
        let link = Arc::clone(self);
        from.spawn(async move {
            let mut body = std::pin::pin!(body);
            loop {
                let frame = tokio::select! {
                    frame = std::future::poll_fn(|cx| body.as_mut().poll_frame(cx)) => frame,
                    () = sent.closed() => return,
                };
                let Some(frame) = frame else { return };
                let arrives = Instant::now() + link.delay(link.clock.number());
                if sent.send((arrives, frame)).await.is_err() {
                    return;
                }
            }
        });
        let (deliver, arrived) = mpsc::channel(LINE_FRAMES);
        let link = Arc::clone(self);
        to.spawn(async move {
            let mut cut = std::pin::pin!(link.cut());
            let carry = async {
                while let Some((arrives, frame)) = line.recv().await {
                    // A frame already past its time follows the one before it at once.
                    if arrives > Instant::now() {
                        tokio::time::sleep_until(arrives).await;
                    }
                    if !link.heard().await {
                        std::future::pending::<()>().await;
                    }
                    if deliver.send(frame).await.is_err() {
                        return;
                    }
                }
            };
            tokio::select! {
                () = carry => {}
                () = deliver.closed() => {}
                () = &mut cut => {
                    let _ = deliver.try_send(Err(Status::unavailable("the connection broke")));
                }
            }
        });
        Body::new(Arrived(arrived))
    }
}

/// The frames that arrived.
struct Arrived(mpsc::Receiver<Result<Frame<Bytes>, Status>>);

impl hyper::body::Body for Arrived {
    type Data = Bytes;
    type Error = Status;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Status>>> {
        self.0.poll_recv(cx)
    }
}

/// The node's service at the replica's end of a link.
#[derive(Clone)]
pub(crate) struct LinkService {
    pub(crate) node: NodePlacementServer<MockNode>,
    pub(crate) link: Arc<Link>,
}

fn no_answer() -> BoxError {
    BoxError::new(
        crate::error::WaitedSnafu {
            what: "an answer",
            within_ms: 0u64,
        }
        .build(),
    )
}

impl Service<Request<Body>> for LinkService {
    type Response = Response<Body>;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Response<Body>, BoxError>> + Send + 'static>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request<Body>) -> Self::Future {
        let link = Arc::clone(&self.link);
        let mut node = self.node.clone();
        let number = link.clock.number();
        if request.uri().path().ends_with("/PlacementChannel") {
            return Box::pin(async move {
                // A dial that gives up leaves nothing: the call is made once the node hears it.
                tokio::time::sleep(link.delay(number)).await;
                if !link.heard().await {
                    return std::future::pending().await;
                }
                let here = Handle::current();
                let request = request.map(|body| link.line(body, &here, &link.runtime));
                let answered = link.runtime.spawn(async move { node.call(request).await });
                match answered.await {
                    Ok(Ok(response)) => {
                        Ok(response.map(|body| link.line(body, &link.runtime, &here)))
                    }
                    Ok(Err(never)) => match never {},
                    Err(_) => Err(no_answer()),
                }
            });
        }
        let (tell, told) = oneshot::channel();
        let runtime = link.runtime.clone();
        runtime.spawn(async move {
            tokio::time::sleep(link.delay(number)).await;
            if link.mute {
                tokio::time::sleep(NEVER).await;
                return;
            }
            if !link.heard().await {
                return;
            }
            let response = node.call(request).await;
            let back = link.clock.number();
            let late = one_of(link.draw(number) ^ 0x4c41, link.weather.late_per_mille);
            let factor = if late { link.weather.late_factor } else { 1 };
            let delay = link.delay(back) * u32::try_from(factor).unwrap_or(u32::MAX);
            tokio::time::sleep(delay).await;
            if link.heard().await {
                let _ = tell.send(response);
            }
        });
        Box::pin(async move {
            match told.await {
                Ok(Ok(response)) => Ok(response),
                Ok(Err(never)) => match never {},
                Err(_) => Err(no_answer()),
            }
        })
    }
}
