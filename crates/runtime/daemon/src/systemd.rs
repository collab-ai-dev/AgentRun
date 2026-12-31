//! The service manager's side of each process, written by hand: a notify message is one datagram
//! on `$NOTIFY_SOCKET` (`READY=1`, `STATUS=…`, `WATCHDOG=1`, `STOPPING=1`, `MAINPID=…`), a
//! descriptor handed to the unit's store is the same datagram with `FDSTORE=1`, `FDNAME=…` and the
//! descriptor as `SCM_RIGHTS`, a message is heard once the service manager closed the descriptor
//! that `BARRIER=1` brought it, the watchdog's period is `$WATCHDOG_USEC` for `$WATCHDOG_PID`, and
//! the descriptors a start inherits are `$LISTEN_FDS` from 3 on, named by `$LISTEN_FDNAMES`, for
//! `$LISTEN_PID`.
//!
//! A process reads these once at its start. It never changes its environment (another thread
//! could read it meanwhile); instead no child it starts inherits them: a VMM starts with an empty
//! environment, and every program the binary starts has [`INHERITED_VARIABLES`] removed.

use std::ffi::OsStr;
use std::io::{self, Read as _};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd, RawFd};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rustix::net::{
    SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketAddrUnix, sendmsg_addr,
};

/// The variables the service manager sets for a process, which no child inherits.
pub const INHERITED_VARIABLES: &[&str] = &[
    "NOTIFY_SOCKET",
    "WATCHDOG_USEC",
    "WATCHDOG_PID",
    "LISTEN_PID",
    "LISTEN_FDS",
    "LISTEN_FDNAMES",
];

/// The first descriptor the service manager passes.
pub const LISTEN_FDS_START: RawFd = 3;

/// How long a process waits at most for the service manager to take its messages.
const HEARD_BOUND: Duration = Duration::from_secs(5);

/// Where the service manager listens for notify messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyAddress {
    /// A socket in the filesystem.
    Path(PathBuf),
    /// A Linux abstract socket (`@name`).
    Abstract(Vec<u8>),
}

impl NotifyAddress {
    /// The address `$NOTIFY_SOCKET` names; none where it is unset or empty.
    pub fn parse(value: &OsStr) -> Option<NotifyAddress> {
        let bytes = value.as_encoded_bytes();
        if bytes.is_empty() {
            return None;
        }
        match bytes.strip_prefix(b"@") {
            Some(name) => Some(NotifyAddress::Abstract(name.to_vec())),
            None => Some(NotifyAddress::Path(PathBuf::from(value))),
        }
    }

    fn socket_address(&self) -> io::Result<SocketAddrUnix> {
        match self {
            NotifyAddress::Path(path) => Ok(SocketAddrUnix::new(path.as_path())?),
            NotifyAddress::Abstract(name) => abstract_address(name),
        }
    }
}

#[cfg(target_os = "linux")]
fn abstract_address(name: &[u8]) -> io::Result<SocketAddrUnix> {
    Ok(SocketAddrUnix::new_abstract_name(name)?)
}

#[cfg(not(target_os = "linux"))]
fn abstract_address(_name: &[u8]) -> io::Result<SocketAddrUnix> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "an abstract notify socket needs Linux",
    ))
}

/// One assignment of a notify message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// `READY=1`: the process serves.
    Ready,
    /// `STOPPING=1`: the process began its stop.
    Stopping,
    /// `WATCHDOG=1`: the process makes progress.
    Watchdog,
    /// `STATUS=…`: one line of what the process does.
    Status(String),
    /// `MAINPID=…`: another process is now the unit's main process.
    MainPid(u32),
    /// `EXTEND_TIMEOUT_USEC=…`: the start or stop needs this much longer.
    ExtendTimeout(Duration),
    /// `FDSTOREREMOVE=1`: the unit's store closes the descriptors of this name.
    Forget(String),
}

impl Notice {
    /// The assignment's text.
    pub fn line(&self) -> String {
        match self {
            Notice::Ready => "READY=1".to_owned(),
            Notice::Stopping => "STOPPING=1".to_owned(),
            Notice::Watchdog => "WATCHDOG=1".to_owned(),
            // A status is one line: a newline would start another assignment.
            Notice::Status(text) => format!("STATUS={}", text.replace('\n', " ")),
            Notice::MainPid(pid) => format!("MAINPID={pid}"),
            Notice::ExtendTimeout(by) => format!("EXTEND_TIMEOUT_USEC={}", by.as_micros()),
            Notice::Forget(name) => format!("FDSTOREREMOVE=1\nFDNAME={name}"),
        }
    }
}

/// The datagram of `notices`: one assignment per line.
pub fn message(notices: &[Notice]) -> String {
    notices
        .iter()
        .map(Notice::line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The datagram that hands a descriptor named `name` to the unit's store.
pub fn store_message(name: &str) -> String {
    format!("FDSTORE=1\nFDNAME={name}")
}

/// A sender of notify messages to the service manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notifier {
    address: NotifyAddress,
}

impl Notifier {
    /// A sender to `address`.
    pub fn new(address: NotifyAddress) -> Self {
        Notifier { address }
    }

    /// The address it sends to.
    pub fn address(&self) -> &NotifyAddress {
        &self.address
    }

    /// Sends `notices` as one datagram.
    pub fn send(&self, notices: &[Notice]) -> io::Result<()> {
        self.datagram(message(notices).as_bytes(), &[])
    }

    /// Hands `fd` to the unit's descriptor store under `name`, so the unit keeps it across a
    /// restart of the process.
    pub fn store(&self, name: &str, fd: BorrowedFd<'_>) -> io::Result<()> {
        self.datagram(store_message(name).as_bytes(), &[fd])
    }

    /// Waits until the service manager has taken every message sent before, `bound` at most;
    /// whether it did.
    pub fn heard(&self, bound: Duration) -> io::Result<bool> {
        let (mut ours, theirs) = UnixStream::pair()?;
        ours.set_read_timeout(Some(bound))?;
        self.datagram(b"BARRIER=1", &[theirs.as_fd()])?;
        drop(theirs);
        match ours.read(&mut [0u8; 1]) {
            Ok(_) => Ok(true),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    fn datagram(&self, bytes: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<()> {
        let address = self.address.socket_address()?;
        // A socket of the standard library is made close-on-exec.
        let sender = UnixDatagram::unbound()?;
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !fds.is_empty() && !control.push(SendAncillaryMessage::ScmRights(fds)) {
            return Err(io::Error::other("the descriptors do not fit one message"));
        }
        let sent = sendmsg_addr(
            sender.as_fd(),
            &address,
            &[io::IoSlice::new(bytes)],
            &mut control,
            SendFlags::empty(),
        )?;
        if sent != bytes.len() {
            return Err(io::Error::other("the notify message was cut"));
        }
        Ok(())
    }
}

/// The service manager's watchdog of this process: it must hear `WATCHDOG=1` within `timeout`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watchdog {
    /// The unit's `WatchdogSec`.
    pub timeout: Duration,
}

/// How often a process with no watchdog is asked whether it makes progress.
const UNWATCHED_EVERY: Duration = Duration::from_secs(30);

impl Watchdog {
    /// The watchdog `$WATCHDOG_USEC` names for `$WATCHDOG_PID`; none where it is unset, zero or
    /// another process's. A period that is no number is refused: the service manager would end the
    /// process after a period that the process does not know, with no word of why.
    pub fn parse(
        usec: Option<&str>,
        pid: Option<&str>,
        me: u32,
    ) -> Result<Option<Watchdog>, String> {
        if let Some(pid) = pid
            && pid.trim().parse::<u32>().ok() != Some(me)
        {
            return Ok(None);
        }
        let Some(usec) = usec else {
            return Ok(None);
        };
        let period: u64 = usec.trim().parse().map_err(|_| {
            format!("WATCHDOG_USEC is {usec:?}, which is no number of microseconds")
        })?;
        Ok((period > 0).then(|| Watchdog {
            timeout: Duration::from_micros(period),
        }))
    }

    /// How often to feed it: half its timeout, so one late feed is not a miss.
    pub fn every(&self) -> Duration {
        self.timeout / 2
    }
}

/// The descriptors `$LISTEN_FDS` names for `$LISTEN_PID`, each with its name; none where the
/// variables are another process's. A count without names names each `unknown`.
pub fn parse_listen_fds(
    pid: Option<&str>,
    count: Option<&str>,
    names: Option<&str>,
    me: u32,
) -> Result<Vec<(String, RawFd)>, String> {
    let (Some(pid), Some(count)) = (pid, count) else {
        return Ok(Vec::new());
    };
    if pid.trim().parse::<u32>().ok() != Some(me) {
        return Ok(Vec::new());
    }
    let count: usize = count
        .trim()
        .parse()
        .map_err(|_| format!("LISTEN_FDS {count:?} is not a count"))?;
    let names: Vec<String> = match names {
        Some(names) if !names.is_empty() => names.split(':').map(str::to_owned).collect(),
        _ => vec!["unknown".to_owned(); count],
    };
    if names.len() != count {
        return Err(format!("{count} descriptors with {} names", names.len()));
    }
    let mut named = Vec::with_capacity(count);
    for (index, name) in names.into_iter().enumerate() {
        let fd = RawFd::try_from(index)
            .ok()
            .and_then(|index| LISTEN_FDS_START.checked_add(index))
            .ok_or_else(|| format!("{count} descriptors overflow"))?;
        named.push((name, fd));
    }
    Ok(named)
}

/// The descriptors this process inherited, by name.
#[derive(Debug, Default)]
pub struct Inherited {
    named: Vec<(String, OwnedFd)>,
}

impl Inherited {
    /// Takes the first descriptor named `name`.
    pub fn take(&mut self, name: &str) -> Option<OwnedFd> {
        let at = self.named.iter().position(|(held, _)| held == name)?;
        Some(self.named.remove(at).1)
    }

    /// The names still held.
    pub fn names(&self) -> Vec<&str> {
        self.named.iter().map(|(name, _)| name.as_str()).collect()
    }
}

static ADOPTED: AtomicBool = AtomicBool::new(false);

/// Adopts the descriptors the service manager passed this process, once, each made
/// close-on-exec; a second call adopts none.
fn adopt_listen_fds(named: Vec<(String, RawFd)>) -> Inherited {
    if ADOPTED.swap(true, Ordering::AcqRel) {
        return Inherited::default();
    }
    let named = named
        .into_iter()
        .map(|(name, fd)| {
            let fd = adopt(fd);
            if let Err(error) = rustix::io::fcntl_setfd(&fd, rustix::io::FdFlags::CLOEXEC) {
                tracing::warn!(%error, name, "an inherited descriptor stays inheritable");
            }
            (name, fd)
        })
        .collect();
    Inherited { named }
}

#[allow(unsafe_code)]
fn adopt(fd: RawFd) -> OwnedFd {
    use std::os::fd::FromRawFd;
    // SAFETY: the service manager handed the descriptor to this process alone, named it once in
    // `LISTEN_FDS` for this pid, and the adoption runs once per process (`ADOPTED`), so nothing
    // else owns the number.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

/// What the service manager gave this process at its start.
#[derive(Debug, Default)]
pub struct Manager {
    notifier: Option<Notifier>,
    watchdog: Option<Watchdog>,
    inherited: parking_lot::Mutex<Inherited>,
}

impl Manager {
    /// A process the service manager does not run (a test, a shell).
    pub fn none() -> Manager {
        Manager::default()
    }

    /// A process that notifies `notifier`, with `watchdog`.
    pub fn with(notifier: Option<Notifier>, watchdog: Option<Watchdog>) -> Manager {
        Manager {
            notifier,
            watchdog,
            inherited: parking_lot::Mutex::default(),
        }
    }

    /// Reads the environment once: the notify socket, the watchdog, and (with `adopt`) the
    /// descriptors passed. A process whose inherited descriptors another crate adopts passes
    /// `adopt = false`.
    pub fn from_env(adopt: bool) -> Result<Manager, String> {
        let var = |name: &str| std::env::var(name).ok();
        let me = std::process::id();
        let notifier = std::env::var_os("NOTIFY_SOCKET")
            .as_deref()
            .and_then(NotifyAddress::parse)
            .map(Notifier::new);
        let watchdog = Watchdog::parse(
            var("WATCHDOG_USEC").as_deref(),
            var("WATCHDOG_PID").as_deref(),
            me,
        )?;
        if watchdog.is_some() && notifier.is_none() {
            return Err(
                "WATCHDOG_USEC sets a watchdog and NOTIFY_SOCKET names no socket to feed it at"
                    .to_owned(),
            );
        }
        let inherited = if adopt {
            adopt_listen_fds(parse_listen_fds(
                var("LISTEN_PID").as_deref(),
                var("LISTEN_FDS").as_deref(),
                var("LISTEN_FDNAMES").as_deref(),
                me,
            )?)
        } else {
            Inherited::default()
        };
        Ok(Manager {
            notifier,
            watchdog,
            inherited: parking_lot::Mutex::new(inherited),
        })
    }

    /// The notifier, where the service manager listens.
    pub fn notifier(&self) -> Option<&Notifier> {
        self.notifier.as_ref()
    }

    /// The watchdog, where the unit has one.
    pub fn watchdog(&self) -> Option<Watchdog> {
        self.watchdog
    }

    /// Takes the inherited descriptor named `name`.
    pub fn take_inherited(&self, name: &str) -> Option<OwnedFd> {
        self.inherited.lock().take(name)
    }

    /// The names of the inherited descriptors still held.
    pub fn inherited_names(&self) -> Vec<String> {
        self.inherited
            .lock()
            .names()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// Sends `notices`; a failure is logged, never fatal (the service manager may be gone).
    pub fn notify(&self, notices: &[Notice]) {
        if let Some(notifier) = &self.notifier
            && let Err(error) = notifier.send(notices)
        {
            tracing::warn!(%error, message = message(notices), "the service manager was not told");
        }
    }

    /// `READY=1` with a status line.
    pub fn ready(&self, status: &str) {
        self.notify(&[Notice::Ready, Notice::Status(status.to_owned())]);
    }

    /// A status line.
    pub fn status(&self, status: &str) {
        self.notify(&[Notice::Status(status.to_owned())]);
    }

    /// `STOPPING=1` with a status line.
    pub fn stopping(&self, status: &str) {
        self.notify(&[Notice::Stopping, Notice::Status(status.to_owned())]);
    }

    /// Hands `fd` to the unit's store under `name`; a failure is logged (the next start binds a
    /// new one).
    pub fn store(&self, name: &str, fd: BorrowedFd<'_>) {
        if let Some(notifier) = &self.notifier
            && let Err(error) = notifier.store(name, fd)
        {
            tracing::warn!(%error, name, "the descriptor store did not take a listener");
        }
    }

    /// Closes what the unit's store keeps under `name`, and waits until the service manager has
    /// taken that.
    pub fn forget(&self, name: &str) {
        self.notify(&[Notice::Forget(name.to_owned())]);
        self.heard();
    }

    /// Waits until the service manager has taken what it was told, [`HEARD_BOUND`] at most.
    pub fn heard(&self) {
        match self.notifier.as_ref().map(|it| it.heard(HEARD_BOUND)) {
            None | Some(Ok(true)) => {}
            Some(Ok(false)) => tracing::warn!("the service manager is slow to take its messages"),
            Some(Err(error)) => tracing::warn!(%error, "the service manager was not waited for"),
        }
    }

    /// Feeds the watchdog every half period while `alive` answers `true`, until `stop`; a
    /// failing verdict starves it, and the service manager aborts and restarts the process.
    /// Nothing where the unit has no watchdog.
    pub async fn feed_watchdog(
        &self,
        alive: impl Fn() -> bool,
        stop: tokio_util::sync::CancellationToken,
    ) {
        let fed = self.notifier.clone().zip(self.watchdog);
        self.watch(fed, alive, stop, UNWATCHED_EVERY).await;
    }

    /// Asks `alive` at half the watchdog's period and feeds it while the answer is yes. Without a
    /// watchdog it asks every `unwatched`, and only the log hears the answer.
    async fn watch(
        &self,
        fed: Option<(Notifier, Watchdog)>,
        alive: impl Fn() -> bool,
        stop: tokio_util::sync::CancellationToken,
        unwatched: Duration,
    ) {
        let every = fed
            .as_ref()
            .map_or(unwatched, |(_, watchdog)| watchdog.every());
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut starving = false;
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = stop.cancelled() => return,
            }
            if alive() {
                if starving {
                    tracing::info!("the process makes progress again");
                    starving = false;
                }
                if let Some((notifier, _)) = &fed
                    && let Err(error) = notifier.send(&[Notice::Watchdog])
                {
                    tracing::warn!(%error, "the watchdog was not fed");
                }
            } else if !starving {
                tracing::error!(
                    watched = fed.is_some(),
                    "the process makes no progress; a watchdog, where there is one, starves"
                );
                starving = true;
            }
        }
    }
}

impl agentrun_owner_ingress::Unit for Manager {
    fn main_process(&self, pid: u32) {
        self.notify(&[Notice::MainPid(pid), Notice::Ready]);
        self.heard();
    }

    fn keep(&self, name: &str, fd: BorrowedFd<'_>) {
        self.store(name, fd);
    }

    fn forget(&self, name: &str) {
        Manager::forget(self, name);
    }
}

/// Removes [`INHERITED_VARIABLES`] from a command's environment.
pub fn without_inherited(command: &mut std::process::Command) -> &mut std::process::Command {
    for name in INHERITED_VARIABLES {
        command.env_remove(name);
    }
    command
}

#[cfg(test)]
#[path = "systemd.test.rs"]
mod tests;
