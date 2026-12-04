//! The request: read whole from standard input within a deadline, at most one byte past its
//! bound (so a longer one is refused by size, not cut), and decoded against its bounds.

use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::MAX_HELPER_REQUEST_BYTES;
use agentrun_desktop_protocol::{AccessibilityRequest, Helper, HelperRequest};
use snafu::ResultExt;

use crate::error::{DeadlineSnafu, ElementSnafu, Error, RequestSnafu, StdinSnafu};

/// How long the helper waits for its whole request.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(5);

/// Reads `input` to its end within `deadline`. A reader thread does the blocking reads; past the
/// deadline it is left behind, and the process's exit ends it.
pub fn read_request<R>(input: R, deadline: Duration) -> Result<Vec<u8>, Error>
where
    R: Read + Send + 'static,
{
    let (done, result) = mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("agentrun-request".to_string())
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = input
                .take(MAX_HELPER_REQUEST_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            let _ = done.send(read);
        });
    reader.context(StdinSnafu)?;
    match result.recv_timeout(deadline) {
        Ok(read) => read.context(StdinSnafu),
        Err(_) => DeadlineSnafu {
            deadline_ms: u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX),
        }
        .fail(),
    }
}

/// Decodes the macOS helper's request: at most 8,192 bytes, its fields within their bounds.
pub fn decode(bytes: &[u8]) -> Result<AccessibilityRequest, Error> {
    match HelperRequest::decode(Helper::MacOs, bytes).context(RequestSnafu)? {
        HelperRequest::MacOs(request) => Ok(request),
        HelperRequest::Windows(_) => ElementSnafu {
            reason: "the request is the Windows helper's",
        }
        .fail(),
    }
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;
