//! The runtime's side of the control channel: a client that numbers its requests from 1, passes
//! over replies with another ID, and queues the events that arrive before its reply.

use std::collections::VecDeque;
use std::os::fd::BorrowedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use agentrun_sentry_control::{
    ControlClient, Error as ControlError, Event, Incoming, Reply, Request,
};

use crate::error::{Error, errno_text, io, sentry, system_text};

/// The longest path a socket address holds.
const SUN_PATH: usize = 107;

/// A connection to a container's sentry.
#[derive(Debug)]
pub struct Channel {
    client: ControlClient,
    events: VecDeque<Event>,
}

/// The message of a failed exchange.
pub fn control_error(e: &ControlError) -> Error {
    match e {
        ControlError::Closed { .. } => sentry("the sentry closed the control connection"),
        ControlError::Io { error, .. } => sentry(system_text(error)),
        other => sentry(other.to_string()),
    }
}

impl Channel {
    /// Connects to the socket at `path` and says `Hello`.
    pub fn connect(path: &Path) -> Result<Channel, Error> {
        let stream = connect(path)?;
        Channel::hello(stream)
    }

    /// Says `Hello` on a connected stream.
    pub fn hello(stream: UnixStream) -> Result<Channel, Error> {
        let client = ControlClient::hello(stream).map_err(|e| control_error(&e))?;
        Ok(Channel {
            client,
            events: VecDeque::new(),
        })
    }

    /// Sends a request with its descriptors and waits for its reply; events that come first are
    /// queued.
    pub fn call(&mut self, request: &Request, fds: &[BorrowedFd<'_>]) -> Result<Reply, Error> {
        let id = self
            .client
            .send(request, fds)
            .map_err(|e| control_error(&e))?;
        loop {
            match self.client.read_incoming().map_err(|e| control_error(&e))? {
                Incoming::Reply { id: got, reply } if got == id => return Ok(reply),
                Incoming::Reply { .. } => {}
                Incoming::Event(event) => self.events.push_back(event),
            }
        }
    }

    /// Sends a request and requires `Done`.
    pub fn done(&mut self, request: &Request) -> Result<(), Error> {
        match self.call(request, &[])? {
            Reply::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// The next event: a queued one first. Replies are passed over.
    pub fn next_event(&mut self) -> Result<Event, Error> {
        if let Some(e) = self.events.pop_front() {
            return Ok(e);
        }
        loop {
            match self.client.read_incoming().map_err(|e| control_error(&e))? {
                Incoming::Event(event) => return Ok(event),
                Incoming::Reply { .. } => {}
            }
        }
    }
}

/// The error of a reply that is not the one due.
pub fn unexpected(reply: &Reply) -> Error {
    match reply {
        Reply::Failed { errno } => sentry(errno_text(*errno)),
        other => sentry(format!(
            "it answered a reply of kind {} where another was due",
            other.kind()
        )),
    }
}

/// A socket path short enough for an address: the path itself, or, on Linux, the name below
/// `/proc/self/fd/<dir>` with the directory held open.
struct Address {
    path: PathBuf,
    _dir: Option<std::os::fd::OwnedFd>,
}

fn address(path: &Path) -> Result<Address, Error> {
    if path.as_os_str().len() <= SUN_PATH {
        return Ok(Address {
            path: path.to_path_buf(),
            _dir: None,
        });
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            let dir = crate::place::open_root(parent)?;
            let short = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name);
            return Ok(Address {
                path: short,
                _dir: Some(dir),
            });
        }
    }
    Ok(Address {
        path: path.to_path_buf(),
        _dir: None,
    })
}

/// Connects to a socket path of any length.
pub fn connect(path: &Path) -> Result<UnixStream, Error> {
    let a = address(path)?;
    UnixStream::connect(&a.path).map_err(|e| io(format!("connect {}", path.display()), e))
}

/// Binds a listening socket at a path of any length.
pub fn bind(path: &Path) -> Result<UnixListener, Error> {
    let a = address(path)?;
    UnixListener::bind(&a.path).map_err(|e| io(format!("bind {}", path.display()), e))
}
