//! Reading request bodies: at most the route's limit, in a bounded time, and out of a memory whose
//! bytes are counted, those of the calls that wait for a thread included.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode, header};
use http_body_util::{BodyExt, LengthLimitError, Limited};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The most a route's body holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// The route takes no body; one that is sent is not read.
    Nothing,
    /// One record.
    Record,
    /// A policy, an operation with its plan and children, or a list of names.
    Document,
    /// A manifest or an artifact's object names and copies.
    Commit,
    /// What a collection round names.
    Round,
}

impl Size {
    /// The bytes.
    pub const fn bytes(self) -> usize {
        match self {
            Size::Nothing => 0,
            Size::Record => 64 << 10,
            Size::Document => 1 << 20,
            Size::Commit => 8 << 20,
            Size::Round => 32 << 20,
        }
    }
}

/// The bytes of bodies a process holds at once.
const MEMORY: usize = 256 << 20;

/// What the memory is counted in.
const STEP: usize = 1 << 10;

/// How long a body may take to arrive.
const ARRIVES: Duration = Duration::from_secs(10);

/// The memory the process reads bodies into.
#[derive(Clone, Debug)]
pub struct BodyMemory(Arc<Semaphore>);

impl Default for BodyMemory {
    fn default() -> Self {
        BodyMemory(Arc::new(Semaphore::new(MEMORY / STEP)))
    }
}

/// A body, and its part of the memory while it is held.
#[derive(Debug)]
pub struct Held {
    pub bytes: Bytes,
    _part: Option<OwnedSemaphorePermit>,
}

/// Why a body was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// It is longer than its route takes.
    TooLarge,
    /// The memory is taken.
    Full,
    /// It did not arrive in its time.
    Late,
    /// It broke off.
    Broken,
}

impl Unread {
    /// The status and the message of the answer.
    pub fn answer(self, size: Size) -> (StatusCode, String) {
        match self {
            Unread::TooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("the body is longer than {} bytes", size.bytes()),
            ),
            Unread::Full => (
                StatusCode::SERVICE_UNAVAILABLE,
                "the store holds as many request bodies as it may".to_owned(),
            ),
            Unread::Late => (
                StatusCode::REQUEST_TIMEOUT,
                "the body did not arrive in its time".to_owned(),
            ),
            Unread::Broken => (StatusCode::BAD_REQUEST, "the body broke off".to_owned()),
        }
    }
}

impl BodyMemory {
    /// Reads a body of `size`. One that states its length takes that much of the memory, and one
    /// that does not what its route allows.
    pub async fn read(
        &self,
        headers: &HeaderMap,
        body: axum::body::Body,
        size: Size,
    ) -> Result<Held, Unread> {
        if size == Size::Nothing {
            return Ok(Held {
                bytes: Bytes::new(),
                _part: None,
            });
        }
        let stated = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok());
        if stated.is_some_and(|stated| stated > size.bytes()) {
            return Err(Unread::TooLarge);
        }
        let steps = stated.unwrap_or(size.bytes()).div_ceil(STEP).max(1);
        let steps = u32::try_from(steps).unwrap_or(u32::MAX);
        let part = Arc::clone(&self.0)
            .try_acquire_many_owned(steps)
            .map_err(|_| Unread::Full)?;
        let read = Limited::new(body, size.bytes()).collect();
        match tokio::time::timeout(ARRIVES, read).await {
            Ok(Ok(whole)) => Ok(Held {
                bytes: whole.to_bytes(),
                _part: Some(part),
            }),
            Ok(Err(error)) if error.is::<LengthLimitError>() => Err(Unread::TooLarge),
            Ok(Err(_)) => Err(Unread::Broken),
            Err(_) => Err(Unread::Late),
        }
    }
}

#[cfg(test)]
#[path = "body.test.rs"]
mod tests;
