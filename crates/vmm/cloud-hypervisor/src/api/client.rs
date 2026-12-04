//! The client of one VMM's API socket.
//!
//! Each call opens a connection, sends its request in one `sendmsg` that carries the descriptors
//! it lends as `SCM_RIGHTS` (the VMM takes them with the first bytes it reads of the request),
//! reads the answer, and closes. Every call is bounded by its deadline: a connect, a send and
//! each read wait at most what is left of it.

use std::io::{self, IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;

use super::http::{self, Method, Parse, Response};
use crate::error::{
    ApiResult, ChError, ConnectSnafu, DescriptorsSnafu, JsonSnafu, MalformedSnafu, NoAnswerSnafu,
    ReceiveSnafu, SendSnafu, StatusSnafu, TimeoutSnafu,
};

/// The most descriptors one request lends.
pub const MAX_LENT_DESCRIPTORS: usize = 64;

/// The shortest wait a socket timeout is set to: a zero timeout would mean no bound.
const MIN_WAIT: Duration = Duration::from_millis(1);

/// The client of one VMM's API socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiClient {
    socket: PathBuf,
}

impl ApiClient {
    /// A client of the socket at `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        ApiClient {
            socket: socket.into(),
        }
    }

    /// The socket's path.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The same client at another path (the socket was moved).
    pub fn moved(&mut self, socket: impl Into<PathBuf>) {
        self.socket = socket.into();
    }

    /// Sends a request and reads its answer. A non-2xx answer is [`ChError::Status`].
    pub fn call(
        &self,
        method: Method,
        endpoint: &str,
        body: Option<&[u8]>,
        fds: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> ApiResult<Response> {
        if !http::valid_endpoint(endpoint) {
            return MalformedSnafu {
                endpoint,
                reason: "not an endpoint name",
            }
            .fail();
        }
        if fds.len() > MAX_LENT_DESCRIPTORS {
            return DescriptorsSnafu {
                endpoint,
                count: fds.len(),
                max: MAX_LENT_DESCRIPTORS,
            }
            .fail();
        }
        let started = Instant::now();
        let request = http::encode_request(method, endpoint, body);
        let mut stream = UnixStream::connect(&self.socket).context(ConnectSnafu {
            path: self.socket.clone(),
        })?;
        send(&mut stream, endpoint, &request, fds, started, deadline)?;
        let response = receive(&mut stream, endpoint, started, deadline)?;
        if response.success() {
            Ok(response)
        } else {
            StatusSnafu {
                endpoint,
                status: response.status,
                body: response.body_text(),
            }
            .fail()
        }
    }

    /// `PUT` with a JSON body.
    pub fn put<T: Serialize>(
        &self,
        endpoint: &str,
        body: &T,
        fds: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> ApiResult<Response> {
        let bytes = serde_json::to_vec(body).context(JsonSnafu { endpoint })?;
        self.call(Method::Put, endpoint, Some(&bytes), fds, deadline)
    }

    /// `PUT` with no body.
    pub fn put_empty(
        &self,
        endpoint: &str,
        fds: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> ApiResult<Response> {
        self.call(Method::Put, endpoint, None, fds, deadline)
    }

    /// `PUT` with a JSON body whose answer is a JSON body.
    pub fn put_for<T: Serialize, R: DeserializeOwned>(
        &self,
        endpoint: &str,
        body: &T,
        fds: &[BorrowedFd<'_>],
        deadline: Instant,
    ) -> ApiResult<R> {
        let response = self.put(endpoint, body, fds, deadline)?;
        decode(endpoint, &response)
    }

    /// `GET` whose answer is a JSON body.
    pub fn get<R: DeserializeOwned>(&self, endpoint: &str, deadline: Instant) -> ApiResult<R> {
        let response = self.call(Method::Get, endpoint, None, &[], deadline)?;
        decode(endpoint, &response)
    }
}

fn decode<R: DeserializeOwned>(endpoint: &str, response: &Response) -> ApiResult<R> {
    serde_json::from_slice(&response.body).context(JsonSnafu { endpoint })
}

fn remaining(
    started: Instant,
    deadline: Instant,
    endpoint: &str,
    sent: bool,
) -> ApiResult<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return TimeoutSnafu {
            endpoint,
            waited: started.elapsed(),
            sent,
        }
        .fail();
    }
    Ok(left.max(MIN_WAIT))
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn send(
    stream: &mut UnixStream,
    endpoint: &str,
    request: &[u8],
    fds: &[BorrowedFd<'_>],
    started: Instant,
    deadline: Instant,
) -> ApiResult<()> {
    let total = request.len();
    let wait = remaining(started, deadline, endpoint, false)?;
    stream.set_write_timeout(Some(wait)).context(SendSnafu {
        endpoint,
        sent: 0usize,
        total,
    })?;
    let mut sent = if fds.is_empty() {
        0
    } else {
        let mut space =
            vec![MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(fds.len()))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !control.push(SendAncillaryMessage::ScmRights(fds)) {
            return DescriptorsSnafu {
                endpoint,
                count: fds.len(),
                max: MAX_LENT_DESCRIPTORS,
            }
            .fail();
        }
        loop {
            match rustix::net::sendmsg(
                &*stream,
                &[IoSlice::new(request)],
                &mut control,
                send_flags(),
            ) {
                Ok(n) => break n,
                Err(rustix::io::Errno::INTR) => continue,
                Err(errno) => {
                    let error = io::Error::from(errno);
                    if timed_out(&error) {
                        return TimeoutSnafu {
                            endpoint,
                            waited: started.elapsed(),
                            sent: false,
                        }
                        .fail();
                    }
                    return Err(error).context(SendSnafu {
                        endpoint,
                        sent: 0usize,
                        total,
                    });
                }
            }
        }
    };
    while sent < total {
        let wait = remaining(started, deadline, endpoint, sent > 0)?;
        stream.set_write_timeout(Some(wait)).context(SendSnafu {
            endpoint,
            sent,
            total,
        })?;
        match stream.write(&request[sent..]) {
            Ok(0) => {
                return Err(io::Error::from(io::ErrorKind::WriteZero)).context(SendSnafu {
                    endpoint,
                    sent,
                    total,
                });
            }
            Ok(n) => sent += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if timed_out(&error) => {
                return TimeoutSnafu {
                    endpoint,
                    waited: started.elapsed(),
                    sent: sent > 0,
                }
                .fail();
            }
            Err(error) => {
                return Err(error).context(SendSnafu {
                    endpoint,
                    sent,
                    total,
                });
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn send_flags() -> SendFlags {
    SendFlags::NOSIGNAL
}

#[cfg(not(target_os = "linux"))]
fn send_flags() -> SendFlags {
    SendFlags::empty()
}

fn receive(
    stream: &mut UnixStream,
    endpoint: &str,
    started: Instant,
    deadline: Instant,
) -> ApiResult<Response> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 8192];
    loop {
        let wait = remaining(started, deadline, endpoint, true)?;
        stream
            .set_read_timeout(Some(wait))
            .context(ReceiveSnafu { endpoint })?;
        let closed = match stream.read(&mut chunk) {
            Ok(0) => true,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                false
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if timed_out(&error) => {
                return TimeoutSnafu {
                    endpoint,
                    waited: started.elapsed(),
                    sent: true,
                }
                .fail();
            }
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {
                return NoAnswerSnafu { endpoint }.fail();
            }
            Err(error) => return Err(error).context(ReceiveSnafu { endpoint }),
        };
        match http::parse_response(&buf, closed) {
            Parse::Complete { response, .. } => return Ok(response),
            Parse::Incomplete => {}
            Parse::Malformed(_) if closed && buf.is_empty() => {
                return NoAnswerSnafu { endpoint }.fail();
            }
            Parse::Malformed(reason) => return MalformedSnafu { endpoint, reason }.fail(),
        }
    }
}

/// Whether the API socket at `path` accepts a connection now.
pub fn socket_answers(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

/// The error of a call that a caller abandons before sending: the deadline already passed.
pub fn expired(endpoint: &str) -> ChError {
    TimeoutSnafu {
        endpoint,
        waited: Duration::ZERO,
        sent: false,
    }
    .build()
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
