//! The response body every answer of owner ingress takes.

use bytes::Bytes;
use http_body_util::BodyExt;
use http_body_util::combinators::BoxBody;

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
