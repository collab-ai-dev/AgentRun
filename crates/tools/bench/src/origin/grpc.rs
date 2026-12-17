//! A gRPC channel in clear over loopback, for the consumer's placement service: one pooled
//! HTTP/2 client whose requests (`/<service>/<method>`) go to one origin, as a scheduler replica's
//! pooled channel sends them, less the TLS a loopback listener in clear does not take.

use std::error::Error as StdError;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use http::uri::{Authority, PathAndQuery, Scheme};
use http::{Request, Response, Uri};
use hyper::body::Incoming;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioTimer};

/// A cause carried across the channel.
pub type BoxError = Box<dyn StdError + Send + Sync>;

/// The channel a generated client takes.
#[derive(Clone, Debug)]
pub struct CleartextChannel {
    client: Client<HttpConnector, tonic::body::Body>,
    authority: Authority,
}

impl CleartextChannel {
    /// A channel to `address` (`host:port`). It spawns its connection's tasks on the current
    /// runtime.
    pub fn new(address: &str) -> Result<CleartextChannel, String> {
        let authority: Authority = address
            .parse()
            .map_err(|error| format!("{address} is no host:port: {error}"))?;
        if authority.port_u16().is_none() {
            return Err(format!("{address} names no port"));
        }
        let mut connector = HttpConnector::new();
        connector.set_nodelay(true);
        let client = Client::builder(TokioExecutor::new())
            .timer(TokioTimer::new())
            .pool_timer(TokioTimer::new())
            .http2_only(true)
            .build(connector);
        Ok(CleartextChannel { client, authority })
    }

    /// The URI a request of `path` goes to.
    pub fn uri(&self, path: Option<&PathAndQuery>) -> Result<Uri, http::Error> {
        let mut parts = http::uri::Parts::default();
        parts.scheme = Some(Scheme::HTTP);
        parts.authority = Some(self.authority.clone());
        parts.path_and_query = path.cloned();
        Uri::from_parts(parts).map_err(http::Error::from)
    }
}

impl tower::Service<Request<tonic::body::Body>> for CleartextChannel {
    type Response = Response<Incoming>;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, BoxError>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request<tonic::body::Body>) -> Self::Future {
        let (mut parts, body) = request.into_parts();
        match self.uri(parts.uri.path_and_query()) {
            Ok(uri) => {
                parts.uri = uri;
                let answer = self.client.request(Request::from_parts(parts, body));
                Box::pin(async move { answer.await.map_err(BoxError::from) })
            }
            Err(error) => Box::pin(async move { Err(BoxError::from(error)) }),
        }
    }
}

#[cfg(test)]
#[path = "grpc.test.rs"]
mod tests;
