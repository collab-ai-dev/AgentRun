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
    MAX_LINE_BYTES, Owing, PROTOCOL_VERSION, Request, Response, SessionName, SessionState,
    StartSession, encode,
};

/// How long a daemon the client started has to answer.
pub const START_BOUND: Duration = Duration::from_secs(10);

/// The bound on one call other than a session's start.
pub const CALL_BOUND: Duration = Duration::from_secs(60);

/// The subcommand of the node's binary that runs the daemon.
pub const SUBCOMMAND: &str = "mount-server";

/// How long a daemon that did not start counts as away.
const AWAY: Duration = Duration::from_secs(60);

/// The longest one `hello` waits.
const HELLO_BOUND: Duration = Duration::from_secs(5);

/// What a session's stop did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The session is gone, after it sent the store this many files and markers.
    Sent(u64),
    /// No server runs and the session's cache owes the store this many changes: a start of the
    /// session with its credential adopts them, and a stop then sends them.
    Owes(u64),
}

/// What a wait for the daemon's end saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watched {
    /// It served all the while.
    Serves,
    /// It ended.
    Ended,
    /// None answers.
    Absent,
}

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
    /// The cgroup of the daemon; none leaves it in this process's.
    group: Option<PathBuf>,
    starting: Mutex<()>,
    /// When a daemon was started last and did not answer; none once one did.
    failed: Mutex<Option<Instant>>,
}

impl Client {
    /// The client of the daemon of `dir`, started from `server` where none answers.
    pub fn new(dir: impl Into<PathBuf>, server: impl Into<PathBuf>) -> Self {
        Client {
            layout: Layout::new(dir),
            server: server.into(),
            group: None,
            starting: Mutex::new(()),
            failed: Mutex::new(None),
        }
    }

    /// Has a daemon that this client starts run in the cgroup at `group`, so what it and its
    /// files take of memory is not this process's.
    #[must_use]
    pub fn in_group(mut self, group: Option<PathBuf>) -> Self {
        self.group = group;
        self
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
        self.hello_within(HELLO_BOUND)
    }

    fn hello_within(&self, bound: Duration) -> Result<DaemonIdentity> {
        match self.call(&Request::Hello, bound.min(HELLO_BOUND))? {
            Response::Hello {
                pid,
                start_time,
                version,
            } if version == PROTOCOL_VERSION => Ok(DaemonIdentity { pid, start_time }),
            other => unexpected(&other),
        }
    }

    /// Waits for the daemon's end, at most `bound`, and starts none: a connection that asks
    /// nothing ends with it.
    pub fn await_end(&self, bound: Duration) -> Watched {
        let Ok(mut stream) = UnixStream::connect(self.layout.socket()) else {
            return Watched::Absent;
        };
        let _ = stream.set_read_timeout(Some(bound.max(Duration::from_millis(1))));
        match std::io::Read::read(&mut stream, &mut [0u8; 1]) {
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                Watched::Serves
            }
            _ => Watched::Ended,
        }
    }

    /// The daemon that answers, started where none does.
    pub fn ensure(&self) -> Result<DaemonIdentity> {
        self.ensure_by(Instant::now() + START_BOUND + HELLO_BOUND * 2)
    }

    /// Whether the host just failed to run the daemon: a session is better started elsewhere.
    /// It says so for a minute, after which the next start tries again.
    pub fn is_away(&self) -> bool {
        self.failed.lock().is_some_and(|at| at.elapsed() < AWAY)
    }

    /// [`Client::ensure`] that ends by `deadline`.
    fn ensure_by(&self, deadline: Instant) -> Result<DaemonIdentity> {
        if let Ok(identity) = self.hello_within(until(deadline)) {
            return Ok(identity);
        }
        let Some(_one) = self.starting.try_lock_until(deadline) else {
            return UnreachableSnafu {
                reason: "another call still starts the daemon",
            }
            .fail();
        };
        if let Ok(identity) = self.hello_within(until(deadline)) {
            return Ok(identity);
        }
        if Instant::now() >= deadline {
            return UnreachableSnafu {
                reason: "the call's time ended before the daemon answered",
            }
            .fail();
        }
        if let Err(error) = self.spawn() {
            *self.failed.lock() = Some(Instant::now());
            return Err(error);
        }
        let due = Instant::now() + START_BOUND;
        let deadline = deadline.min(due);
        loop {
            match self.hello_within(until(deadline)) {
                Ok(identity) => {
                    *self.failed.lock() = None;
                    return Ok(identity);
                }
                Err(error) if Instant::now() >= deadline => {
                    // A caller with less time than a daemon has to answer proves nothing.
                    if Instant::now() >= due {
                        *self.failed.lock() = Some(Instant::now());
                    }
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
        if let Some(group) = &self.group {
            let procs = group.join("cgroup.procs");
            if let Err(error) = std::fs::write(&procs, child.id().to_string()) {
                tracing::warn!(
                    group = %group.display(),
                    %error,
                    "the mount server runs within the node process's memory limit"
                );
            }
        }
        // The daemon outlives this process's interest in it; a thread reaps it should it end.
        let _ = std::thread::Builder::new()
            .name("mount-server-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            });
        Ok(())
    }

    /// Starts a session's server (the daemon too, where none answers) within `bound`; answers its
    /// port and whether its cache was adopted.
    pub fn start(&self, start: StartSession, bound: Duration) -> Result<(u16, bool)> {
        let deadline = Instant::now() + bound;
        self.ensure_by(deadline)?;
        let session = start.session.clone();
        match self.call(&Request::Start(start), until(deadline))? {
            Response::Started {
                port,
                adopted,
                set_aside,
            } if port != 0 => {
                if set_aside {
                    tracing::error!(%session, "a live mount's cache could not be trusted and is set aside: what it owed the store is not sent");
                }
                Ok((port, adopted))
            }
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

    /// What the servers of the daemon owe their stores; none where no daemon answers.
    pub fn owing(&self) -> Option<Owing> {
        match self.call(&Request::Stats, CALL_BOUND) {
            Ok(Response::Stats(owing)) => Some(owing),
            _ => None,
        }
    }

    /// Has a session's server send the store everything it holds, by `deadline`, and serve on;
    /// answers the changes the store still lacks. The daemon goes on with a flush whose caller
    /// gave up.
    pub fn flush(&self, session: &SessionName, deadline: Instant) -> Result<u64> {
        let request = Request::Flush {
            session: session.clone(),
        };
        match self.call(&request, until(deadline))? {
            Response::Flushed { owed } => Ok(owed),
            other => unexpected(&other),
        }
    }

    /// Stops the server that `operation` started for a session, once it sent the store what it
    /// owes. The call, and a second one to a daemon it had to start, end by `deadline`; the
    /// daemon goes on with a stop whose caller gave up.
    pub fn stop(
        &self,
        session: &SessionName,
        operation: &str,
        deadline: Instant,
    ) -> Result<Stopped> {
        let request = Request::Stop {
            session: session.clone(),
            operation: operation.to_owned(),
        };
        let answer = match self.call(&request, until(deadline)) {
            Ok(answer) => answer,
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(_) => {
                // A daemon that is not running holds no server, but maybe a session's journal.
                self.ensure_by(deadline)?;
                self.call(&request, until(deadline))?
            }
        };
        match answer {
            Response::Stopped {
                uploaded,
                conflicts,
            } => {
                if conflicts > 0 {
                    tracing::warn!(%session, conflicts, "another writer replaced files of a live mount while they were written here: both versions are stored");
                }
                Ok(Stopped::Sent(uploaded))
            }
            Response::Owes { changes } => Ok(Stopped::Owes(changes)),
            other => unexpected(&other),
        }
    }
}

/// The time left until `deadline`.
fn until(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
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
