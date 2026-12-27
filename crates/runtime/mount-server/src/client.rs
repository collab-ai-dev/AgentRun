//! The node's client of the daemon, over its control socket, one blocking call at a time.
//!
//! The first call that finds no daemon answering starts one (`<server> mount-server --dir
//! <dir>`, in a process group of its own, its output appended to `daemon.log`) and waits until
//! it answers; a daemon that runs is adopted as it is, so a restarted node finds every session
//! its daemon serves. The node never stops the daemon.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{AnswerSnafu, InvalidSnafu, MessageSnafu, Result, UnreachableSnafu};
use crate::manifest::Layout;
use crate::protocol::{
    MAX_LINE_BYTES, PROTOCOL_VERSION, Request, Response, SessionName, SessionState, StartSession,
    encode,
};

/// How long a daemon the client started has to answer.
pub const START_BOUND: Duration = Duration::from_secs(10);

/// The bound on one call other than a session's start.
pub const CALL_BOUND: Duration = Duration::from_secs(60);

/// The subcommand of the node's binary that runs the daemon.
pub const SUBCOMMAND: &str = "mount-server";

/// The daemon as it answered `hello`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DaemonIdentity {
    pub pid: u32,
    pub start_time: u64,
}

/// The node's client of one mount server directory.
#[derive(Debug)]
pub struct Client {
    layout: Layout,
    server: PathBuf,
    starting: Mutex<()>,
}

impl Client {
    /// The client of the daemon of `dir`, started from `server` where none answers.
    pub fn new(dir: impl Into<PathBuf>, server: impl Into<PathBuf>) -> Self {
        Client {
            layout: Layout::new(dir),
            server: server.into(),
            starting: Mutex::new(()),
        }
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        self.layout.dir()
    }

    /// One call, without starting a daemon.
    pub fn call(&self, request: &Request, bound: Duration) -> Result<Response> {
        let socket = self.layout.socket();
        let unreachable = |reason: String| UnreachableSnafu { reason }.build();
        let mut stream = UnixStream::connect(&socket)
            .map_err(|error| unreachable(format!("{}: {error}", socket.display())))?;
        let bound = bound.max(Duration::from_millis(1));
        let _ = stream.set_read_timeout(Some(bound));
        let _ = stream.set_write_timeout(Some(bound));
        let line = encode(request)?;
        stream
            .write_all(&line)
            .map_err(|error| unreachable(format!("a send: {error}")))?;
        let mut reader = BufReader::new(std::io::Read::take(
            stream,
            u64::try_from(MAX_LINE_BYTES).unwrap_or(u64::MAX),
        ));
        let mut answer = Vec::new();
        reader
            .read_until(b'\n', &mut answer)
            .map_err(|error| unreachable(format!("an answer: {error}")))?;
        if answer.last() != Some(&b'\n') {
            return UnreachableSnafu {
                reason: "the daemon closed the call unanswered",
            }
            .fail();
        }
        serde_json::from_slice(&answer).context(MessageSnafu)
    }

    /// Who the daemon is, where one answers.
    pub fn hello(&self) -> Result<DaemonIdentity> {
        match self.call(&Request::Hello, Duration::from_secs(5))? {
            Response::Hello {
                pid,
                start_time,
                version,
            } if version == PROTOCOL_VERSION => Ok(DaemonIdentity { pid, start_time }),
            other => unexpected(&other),
        }
    }

    /// The daemon that answers, started where none does.
    pub fn ensure(&self) -> Result<DaemonIdentity> {
        if let Ok(identity) = self.hello() {
            return Ok(identity);
        }
        let _one = self.starting.lock();
        if let Ok(identity) = self.hello() {
            return Ok(identity);
        }
        self.spawn()?;
        let deadline = Instant::now() + START_BOUND;
        loop {
            match self.hello() {
                Ok(identity) => return Ok(identity),
                Err(error) if Instant::now() >= deadline => {
                    return UnreachableSnafu {
                        reason: format!(
                            "the daemon started from {} did not answer: {error}",
                            self.server.display()
                        ),
                    }
                    .fail();
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn spawn(&self) -> Result<()> {
        self.layout.make()?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.layout.log())
            .map_err(|error| {
                UnreachableSnafu {
                    reason: format!("the daemon's log: {error}"),
                }
                .build()
            })?;
        let err = log.try_clone().map_err(|error| {
            UnreachableSnafu {
                reason: format!("the daemon's log: {error}"),
            }
            .build()
        })?;
        let mut child = Command::new(&self.server)
            .arg(SUBCOMMAND)
            .arg("--dir")
            .arg(self.layout.dir())
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(err)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .process_group(0)
            .spawn()
            .map_err(|error| {
                UnreachableSnafu {
                    reason: format!("{} does not start: {error}", self.server.display()),
                }
                .build()
            })?;
        // The daemon outlives this process's interest in it; a thread reaps it should it end.
        let _ = std::thread::Builder::new()
            .name("mount-server-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            });
        Ok(())
    }

    /// Starts a session's server (the daemon too, where none answers); answers its port and
    /// whether its cache was adopted.
    pub fn start(&self, start: StartSession, bound: Duration) -> Result<(u16, bool)> {
        self.ensure()?;
        match self.call(&Request::Start(start), bound)? {
            Response::Started { port, adopted } if port != 0 => Ok((port, adopted)),
            other => unexpected(&other),
        }
    }

    /// Whether a daemon listens: its socket exists and takes a connection. A daemon that died
    /// leaves its socket's file, which refuses every connection.
    fn listening(&self) -> bool {
        match UnixStream::connect(self.layout.socket()) {
            Ok(_) => true,
            Err(error) => !matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ),
        }
    }

    /// Where a session stands; no daemon listening serves nothing, since every server runs in
    /// the daemon.
    pub fn status(&self, session: &SessionName) -> Result<SessionState> {
        match self.call(
            &Request::Status {
                session: session.clone(),
            },
            CALL_BOUND,
        ) {
            Ok(Response::Status(state)) => Ok(state),
            Ok(other) => unexpected(&other),
            Err(_) if !self.listening() => Ok(SessionState::Absent),
            Err(error) => Err(error),
        }
    }

    /// Stops a session's server once it sent the store what it owes; answers what it sent.
    pub fn stop(&self, session: &SessionName) -> Result<u64> {
        let answer = match self.call(
            &Request::Stop {
                session: session.clone(),
            },
            CALL_BOUND,
        ) {
            Ok(answer) => answer,
            Err(error) => {
                // A daemon that is not running holds no server, but maybe a session's journal.
                self.ensure()?;
                let _ = error;
                self.call(
                    &Request::Stop {
                        session: session.clone(),
                    },
                    CALL_BOUND,
                )?
            }
        };
        match answer {
            Response::Stopped { uploaded } => Ok(uploaded),
            other => unexpected(&other),
        }
    }
}

fn unexpected<T>(response: &Response) -> Result<T> {
    match response {
        Response::Error { message, fault } => AnswerSnafu {
            message: message.clone(),
            fault: *fault,
        }
        .fail(),
        other => InvalidSnafu {
            what: "the mount server's answer",
            reason: format!("{other:?}"),
        }
        .fail(),
    }
}

/// Whether an NFS server answers a `NULL` call on loopback `port` within `bound`.
pub fn probe(port: u16, bound: Duration) -> bool {
    use std::io::Read;
    let address = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&address, bound) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(bound));
    let _ = stream.set_write_timeout(Some(bound));
    let call = crate::rpc::call(0x4e55_4c4c, crate::nfs::NFS_PROGRAM, 3, 0, 0, 0, &[]);
    if stream.write_all(&call).is_err() {
        return false;
    }
    let mut reader = crate::rpc::RecordReader::default();
    let mut buf = [0u8; 512];
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return false,
            Ok(n) => reader.push(&buf[..n]),
        }
        match reader.next_record() {
            Ok(Some(record)) => {
                return crate::rpc::reply_body(&record).is_some_and(|(xid, _)| xid == 0x4e55_4c4c);
            }
            Ok(None) => {}
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
