//! The API client: HTTP/1.1 over the VMM's Unix socket, run on the calling thread, with the
//! descriptors a request lends sent as `SCM_RIGHTS` on its first bytes.
//!
//! The driver's calls block (the node runs each on a blocking thread of its runtime), and each
//! exchange runs on its calling thread: it connects, sends the request in one `sendmsg` that
//! carries the lent descriptors (the rest of a long request follows in plain writes), and reads
//! the answer by its `Content-Length`, or to the close where none is named. A send and each read
//! wait at most what is left of the call's bound; a signal that interrupts one (a stop's, or a
//! debugger's) is no failure, and the step is taken again. An answer in chunks, with a status
//! outside 100-599 or with two lengths is refused. A call from the one thread of a
//! current-thread runtime is still refused.
//!
//! [`ApiConnection`] keeps its connection across calls, so a restore's calls before its guest
//! runs share one; a call that fails, an answer that closes its connection, or one followed by
//! bytes no call asked for, closes it, and the next call opens another. [`ApiClient::call`] makes a connection of its own.

use std::io::{self, IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bytes::Bytes;
use parking_lot::Mutex;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use serde::de::DeserializeOwned;
use snafu::ResultExt;
use tokio::runtime::{Handle, RuntimeFlavor};

use super::call::ApiCall;
use super::model::FaultBody;
use crate::error::{
    ConnectSnafu, ExchangeSnafu, JsonSnafu, NoAnswerSnafu, OnRuntimeThreadSnafu, Result,
};

/// The longest answer read: a longer one is no answer.
const MAX_ANSWER_BYTES: usize = 64 << 20;
/// The least a send or a read waits, however little of the bound is left.
const MIN_WAIT: Duration = Duration::from_millis(1);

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
}

impl ApiClient {
    /// A client of the socket at `socket`.
    pub fn new(socket: PathBuf) -> Self {
        ApiClient { socket }
    }

    /// The socket's path.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The same client after the socket moved to `socket`.
    pub fn moved_to(&self, socket: PathBuf) -> Self {
        ApiClient { socket }
    }

    /// A connection for calls sent one after another, opened by the first.
    pub fn connection(&self) -> ApiConnection {
        ApiConnection::new(self.socket.clone())
    }

    /// Sends `call`, lending `fds`, over a connection of its own and waits at most `bound` for
    /// the answer. An answer that is not a success is a [`crate::error::FirecrackerError::Fault`] with its
    /// `fault_message`.
    pub fn call(&self, call: &ApiCall, fds: &[BorrowedFd<'_>], bound: Duration) -> Result<Answer> {
        self.connection().call(call, fds, bound)
    }

    /// Sends `call` and decodes its answer's body.
    pub fn get<T: DeserializeOwned>(&self, call: &ApiCall, bound: Duration) -> Result<T> {
        let answer = self.call(call, &[], bound)?;
        serde_json::from_slice(&answer.body).context(JsonSnafu {
            what: "the VMM's answer",
        })
    }
}

/// Calls sent one after another over one connection, opened by the first.
#[derive(Debug)]
pub struct ApiConnection {
    socket: PathBuf,
    stream: Mutex<Option<UnixStream>>,
}

impl ApiConnection {
    /// A connection to the socket at `socket`, opened by its first call.
    pub fn new(socket: PathBuf) -> Self {
        ApiConnection {
            socket,
            stream: Mutex::new(None),
        }
    }

    /// The socket's path.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Whether a connection is open now.
    pub fn is_open(&self) -> bool {
        self.stream.lock().is_some()
    }

    /// Sends `call`, lending `fds`, over the connection and waits at most `bound` for the
    /// answer. A kept connection that did not carry the call (the VMM closed it) gives way to
    /// a connection of the call's own.
    pub fn call(&self, call: &ApiCall, fds: &[BorrowedFd<'_>], bound: Duration) -> Result<Answer> {
        let name = call.name();
        if Handle::try_current()
            .is_ok_and(|current| current.runtime_flavor() == RuntimeFlavor::CurrentThread)
        {
            return OnRuntimeThreadSnafu { call: name }.fail();
        }
        let deadline = Instant::now() + bound;
        let body = call.body().context(JsonSnafu {
            what: "a request body",
        })?;
        let request = request_bytes(call, body.as_deref());
        let mut kept = self.stream.lock();
        let (stream, reused) = match kept.take() {
            Some(stream) => (stream, true),
            None => (self.connect(name)?, false),
        };
        let exchanged = match exchange(&stream, &request, fds, deadline) {
            Err(Failed::NotSent(_)) if reused => {
                let fresh = self.connect(name)?;
                exchange(&fresh, &request, fds, deadline).map(|done| (done, fresh))
            }
            other => other.map(|done| (done, stream)),
        };
        match exchanged {
            Ok((read, stream)) => {
                if read.keep {
                    *kept = Some(stream);
                }
                answer_of(name, read.status, read.body)
            }
            Err(Failed::TimedOut) => NoAnswerSnafu {
                call: name,
                waited: bound,
            }
            .fail(),
            Err(Failed::NotSent(error) | Failed::Io(error)) => {
                Err(error).context(ExchangeSnafu { call: name })
            }
        }
    }

    fn connect(&self, name: &'static str) -> Result<UnixStream> {
        UnixStream::connect(&self.socket).context(ConnectSnafu {
            call: name,
            path: self.socket.clone(),
        })
    }
}

/// How an exchange failed.
#[derive(Debug)]
enum Failed {
    /// No byte of the request left: the connection did not carry it.
    NotSent(io::Error),
    /// The bound passed.
    TimedOut,
    /// The send or the answer failed, or the answer is not HTTP.
    Io(io::Error),
}

impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Failed::TimedOut,
            _ => Failed::Io(error),
        }
    }
}

/// An answer read whole.
#[derive(Debug)]
struct Received {
    status: u16,
    body: Bytes,
    /// Whether the connection may carry the next call.
    keep: bool,
}

/// The request's bytes: its head and its body.
fn request_bytes(call: &ApiCall, body: Option<&[u8]>) -> Vec<u8> {
    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: localhost\r\nAccept: application/json\r\n",
        call.method(),
        call.path()
    );
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
    }
    let body = body.unwrap_or_default();
    request.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// What is left of the bound, at least [`MIN_WAIT`].
fn left(deadline: Instant) -> Duration {
    deadline
        .saturating_duration_since(Instant::now())
        .max(MIN_WAIT)
}

/// Bounds the stream's next write or read by what is left of the call. A socket whose peer
/// already closed may refuse a timeout (`EINVAL` on macOS); its next read or write then answers
/// at once, so the refusal is let pass.
fn bound(stream: &UnixStream, write: bool, deadline: Instant) -> io::Result<()> {
    let wait = Some(left(deadline));
    let set = if write {
        stream.set_write_timeout(wait)
    } else {
        stream.set_read_timeout(wait)
    };
    match set {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()),
        other => other,
    }
}

/// Reads what the stream has, taking the read again where a signal interrupted it.
fn read_some(
    mut stream: &UnixStream,
    chunk: &mut [u8],
    deadline: Instant,
) -> std::result::Result<usize, Failed> {
    loop {
        bound(stream, false, deadline)?;
        match stream.read(chunk) {
            Ok(got) => return Ok(got),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// One exchange over `stream`: the request with its descriptors, then the whole answer.
fn exchange(
    stream: &UnixStream,
    request: &[u8],
    fds: &[BorrowedFd<'_>],
    deadline: Instant,
) -> std::result::Result<Received, Failed> {
    send(stream, request, fds, deadline)?;
    read_answer(stream, deadline)
}

fn send(
    mut stream: &UnixStream,
    request: &[u8],
    fds: &[BorrowedFd<'_>],
    deadline: Instant,
) -> std::result::Result<(), Failed> {
    let sent = loop {
        bound(stream, true, deadline)?;
        let first = if fds.is_empty() {
            stream.write(request)
        } else {
            send_with_fds(stream, request, fds)
        };
        match first {
            Ok(sent) => break sent,
            // An interrupted first send sent nothing: it is sent again whole.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                ) =>
            {
                return Err(Failed::NotSent(error));
            }
            Err(error) => return Err(error.into()),
        }
    };
    let mut rest = &request[sent..];
    while !rest.is_empty() {
        bound(stream, true, deadline)?;
        match stream.write(rest) {
            Ok(0) => return Err(Failed::Io(io::ErrorKind::WriteZero.into())),
            Ok(wrote) => rest = &rest[wrote..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Reads one answer: the head, then the body by its `Content-Length`, or to the close where
/// none is named.
fn read_answer(stream: &UnixStream, deadline: Instant) -> std::result::Result<Received, Failed> {
    let not_http = |what: &str| Failed::Io(io::Error::new(io::ErrorKind::InvalidData, what));
    let mut bytes: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(end) = find(&bytes, b"\r\n\r\n") {
            break end;
        }
        if bytes.len() > MAX_ANSWER_BYTES {
            return Err(not_http("an answer past the bound"));
        }
        let got = read_some(stream, &mut chunk, deadline)?;
        if got == 0 {
            return Err(not_http("the connection closed before an answer"));
        }
        bytes.extend_from_slice(&chunk[..got]);
    };
    let head = std::str::from_utf8(&bytes[..head_end]).map_err(|_| not_http("not HTTP"))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut words = status_line.splitn(3, ' ');
    let version = words.next().unwrap_or_default();
    if !version.starts_with("HTTP/1.") {
        return Err(not_http("not HTTP"));
    }
    let status: u16 = words
        .next()
        .and_then(|code| code.parse().ok())
        .filter(|code| (100..600).contains(code))
        .ok_or_else(|| not_http("not HTTP"))?;
    let mut length: Option<usize> = None;
    let mut close = version == "HTTP/1.0";
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let name = name.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let named: usize = value
                .parse()
                .map_err(|_| not_http("a bad Content-Length"))?;
            if length.is_some_and(|first| first != named) {
                return Err(not_http("an answer with two lengths"));
            }
            length = Some(named);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(not_http("an answer in chunks"));
        } else if name.eq_ignore_ascii_case("connection") {
            close = value.eq_ignore_ascii_case("close");
        }
    }
    let mut body = bytes.split_off(head_end + 4);
    // An answer that carries no body by its status names none.
    let length = if status == 204 || status == 304 || (100..200).contains(&status) {
        Some(length.unwrap_or(0))
    } else {
        length
    };
    let keep = match length {
        Some(length) => {
            if length > MAX_ANSWER_BYTES {
                return Err(not_http("an answer past the bound"));
            }
            while body.len() < length {
                let got = read_some(stream, &mut chunk, deadline)?;
                if got == 0 {
                    return Err(not_http("the connection closed before the whole body"));
                }
                body.extend_from_slice(&chunk[..got]);
            }
            // Bytes past the answer were never asked for: the connection is not reused.
            let exact = body.len() == length;
            body.truncate(length);
            !close && exact
        }
        None => loop {
            if body.len() > MAX_ANSWER_BYTES {
                return Err(not_http("an answer past the bound"));
            }
            let got = read_some(stream, &mut chunk, deadline)?;
            if got == 0 {
                break false;
            }
            body.extend_from_slice(&chunk[..got]);
        },
    };
    Ok(Received {
        status,
        body: Bytes::from(body),
        keep,
    })
}

/// A success, or the fault of an error answer.
fn answer_of(name: &'static str, status: u16, body: Bytes) -> Result<Answer> {
    if (200..300).contains(&status) {
        return Ok(Answer { status, body });
    }
    let fault = match serde_json::from_slice::<FaultBody>(&body) {
        Ok(fault) => fault.fault_message,
        Err(_) => String::from_utf8_lossy(&body).into_owned(),
    };
    Err(crate::error::FaultSnafu {
        call: name,
        status,
        fault,
    }
    .build())
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn send_with_fds(stream: &UnixStream, buf: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<usize> {
    let mut space = vec![MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(fds.len()))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !control.push(SendAncillaryMessage::ScmRights(fds)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the descriptors do not fit their control message",
        ));
    }
    loop {
        // An interrupted `sendmsg` sent nothing: the descriptors go again with the bytes.
        match rustix::net::sendmsg(stream, &[IoSlice::new(buf)], &mut control, no_signal()) {
            Err(rustix::io::Errno::INTR) => {}
            other => return other.map_err(io::Error::from),
        }
    }
}

/// A send to a VMM that went away answers `EPIPE` rather than raising `SIGPIPE`.
#[cfg(target_os = "linux")]
fn no_signal() -> SendFlags {
    SendFlags::NOSIGNAL
}

/// macOS has no per-send flag; the Rust runtime ignores `SIGPIPE`, so a send answers `EPIPE`.
#[cfg(not(target_os = "linux"))]
fn no_signal() -> SendFlags {
    SendFlags::empty()
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
