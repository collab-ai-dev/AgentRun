//! The hot upgrade: `SIGUSR2` starts a candidate that inherits the listeners and receives the
//! control state, then becomes the unit's main process. This is the one module that starts a
//! process.
//!
//! Candidate and predecessor talk over an inherited socket pair: the candidate sends `P` and
//! waits for the predecessor's `C`, which is followed by the predecessor's routes as one framed
//! `State`; once the candidate serves it sends `R` and waits for `A`, all within 15 s from its
//! start; it then tells the service manager `MAINPID=<its pid>` and `READY=1`. The predecessor
//! stops accepting at the handoff and drains. A candidate past its 15 s is killed, and the
//! predecessor keeps accepting. A successful candidate refuses another upgrade until its
//! predecessor exits, which it sees as the end of the socket pair. The state is the
//! predecessor's own, so a handoff needs no control process, and the candidate feeds the
//! unit's watchdog from its start.
//!
//! The listeners are named descriptors: the service manager's store (`LISTEN_FDS`,
//! `LISTEN_FDNAMES`, for this pid) at a start, or the predecessor's (`AGENTRUN_NET_UPGRADE`) in
//! a candidate.

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsFd, AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{FRAME_HEADER_BYTES, encode_frame, frame_length};
use prost::Message;
use snafu::{ResultExt, ensure};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::{
    ChannelFrameSnafu, HandoffSnafu, InheritedDescriptorsSnafu, Result, UpgradeSnafu,
};

/// The candidate's bound from its start to its readiness.
pub const CANDIDATE_DEADLINE: Duration = Duration::from_secs(15);

/// The environment variable that names a candidate's inherited descriptors:
/// `<name>=<fd>,...`, with the socket pair as `handoff`.
pub const UPGRADE_ENV: &str = "AGENTRUN_NET_UPGRADE";

/// The name of the socket pair's descriptor.
pub const HANDOFF_NAME: &str = "handoff";

/// The first descriptor the service manager passes.
const LISTEN_FDS_START: RawFd = 3;

/// One byte of the handoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handoff {
    /// The candidate started: send the control state.
    Prepared,
    /// The predecessor's control state follows.
    Control,
    /// The candidate serves.
    Ready,
    /// The predecessor stopped accepting.
    Accepted,
}

impl Handoff {
    /// The byte on the socket pair.
    pub const fn byte(self) -> u8 {
        match self {
            Handoff::Prepared => b'P',
            Handoff::Control => b'C',
            Handoff::Ready => b'R',
            Handoff::Accepted => b'A',
        }
    }

    /// The step of a byte.
    pub const fn of(byte: u8) -> Option<Handoff> {
        match byte {
            b'P' => Some(Handoff::Prepared),
            b'C' => Some(Handoff::Control),
            b'R' => Some(Handoff::Ready),
            b'A' => Some(Handoff::Accepted),
            _ => None,
        }
    }
}

async fn expect<S: AsyncRead + Unpin>(stream: &mut S, wanted: Handoff) -> Result<()> {
    let byte = stream.read_u8().await.context(UpgradeSnafu {
        step: "read the handoff",
    })?;
    ensure!(
        Handoff::of(byte) == Some(wanted),
        HandoffSnafu {
            reason: format!("expected {:?}, read byte {byte}", wanted),
        }
    );
    Ok(())
}

async fn send<S: AsyncWrite + Unpin>(stream: &mut S, step: Handoff, extra: &[u8]) -> Result<()> {
    let mut bytes = Vec::with_capacity(1 + extra.len());
    bytes.push(step.byte());
    bytes.extend_from_slice(extra);
    stream.write_all(&bytes).await.context(UpgradeSnafu {
        step: "write the handoff",
    })?;
    stream.flush().await.context(UpgradeSnafu {
        step: "write the handoff",
    })
}

/// The predecessor's side: waits for `P`, sends `C` and `state`, waits for `R`, calls
/// `stop_accepting`, sends `A`. The caller bounds it by the candidate's deadline.
pub async fn hand_off<S, F>(stream: &mut S, state: wire::State, stop_accepting: F) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(),
{
    expect(stream, Handoff::Prepared).await?;
    let frame = encode_frame(&state).context(ChannelFrameSnafu)?;
    send(stream, Handoff::Control, &frame).await?;
    expect(stream, Handoff::Ready).await?;
    stop_accepting();
    send(stream, Handoff::Accepted, &[]).await
}

/// The candidate's side, first half: sends `P`, waits for `C` and reads the predecessor's
/// state.
pub async fn receive_state<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
) -> Result<wire::State> {
    send(stream, Handoff::Prepared, &[]).await?;
    expect(stream, Handoff::Control).await?;
    let mut header = [0u8; FRAME_HEADER_BYTES];
    stream.read_exact(&mut header).await.context(UpgradeSnafu {
        step: "read the control state",
    })?;
    let length = frame_length(header).context(ChannelFrameSnafu)?;
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.context(UpgradeSnafu {
        step: "read the control state",
    })?;
    wire::State::decode(body.as_slice()).map_err(|error| {
        HandoffSnafu {
            reason: format!("the control state does not decode: {error}"),
        }
        .build()
    })
}

/// The candidate's side, second half, once it serves: sends `R` and waits for `A`.
pub async fn confirm_serving<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) -> Result<()> {
    send(stream, Handoff::Ready, &[]).await?;
    expect(stream, Handoff::Accepted).await
}

/// Waits until the predecessor exits: the end of its side of the socket pair.
pub async fn predecessor_exit<S: AsyncRead + Unpin>(stream: &mut S) {
    let mut sink = [0u8; 64];
    while let Ok(read) = stream.read(&mut sink).await {
        if read == 0 {
            break;
        }
    }
}

/// The guard of the rule: at most one active process and one draining predecessor.
#[derive(Debug, Default)]
pub struct UpgradeGuard {
    busy: AtomicBool,
}

impl UpgradeGuard {
    /// A guard that admits an upgrade.
    pub fn new() -> Self {
        UpgradeGuard::default()
    }

    /// A guard of a candidate whose predecessor has not exited yet.
    pub fn held() -> Self {
        UpgradeGuard {
            busy: AtomicBool::new(true),
        }
    }

    /// Takes the right to upgrade; `false` while an upgrade runs or a predecessor drains.
    pub fn try_begin(&self) -> bool {
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Gives the right back: an upgrade failed, or the predecessor exited.
    pub fn release(&self) {
        self.busy.store(false, Ordering::Release);
    }
}

/// Descriptors by name, as a process inherited them.
#[derive(Debug, Default)]
pub struct Inherited {
    descriptors: BTreeMap<String, OwnedFd>,
    /// Whether they came from a predecessor (a candidate) rather than the service manager.
    pub from_predecessor: bool,
}

impl Inherited {
    /// Descriptors as the service manager would hand them, for tests.
    #[cfg(test)]
    pub(crate) fn of(named: impl IntoIterator<Item = (&'static str, OwnedFd)>) -> Self {
        Inherited {
            descriptors: named
                .into_iter()
                .map(|(name, fd)| (name.to_owned(), fd))
                .collect(),
            from_predecessor: false,
        }
    }

    /// Takes the descriptor named `name`.
    pub fn take(&mut self, name: &str) -> Option<OwnedFd> {
        self.descriptors.remove(name)
    }

    /// Whether no descriptor is held.
    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }
}

static ADOPTED: AtomicBool = AtomicBool::new(false);

/// Whether this process is the candidate of a hot upgrade: its predecessor started it.
pub fn is_candidate() -> bool {
    std::env::var_os(UPGRADE_ENV).is_some()
}

/// Adopts the descriptors this process inherited, once: a candidate's from
/// [`UPGRADE_ENV`], else the service manager's for this pid. A second call answers none.
pub fn inherited() -> Result<Inherited> {
    if ADOPTED.swap(true, Ordering::AcqRel) {
        return Ok(Inherited::default());
    }
    if let Ok(text) = std::env::var(UPGRADE_ENV) {
        let named = parse_upgrade_env(&text)?;
        let descriptors = named
            .into_iter()
            .map(|(name, fd)| (name, adopt(fd)))
            .collect();
        return Ok(Inherited {
            descriptors,
            from_predecessor: true,
        });
    }
    let pid = std::env::var("LISTEN_PID").ok();
    if pid.as_deref() != Some(&std::process::id().to_string()) {
        return Ok(Inherited::default());
    }
    let count = std::env::var("LISTEN_FDS").unwrap_or_default();
    let names = std::env::var("LISTEN_FDNAMES").unwrap_or_default();
    let named = parse_listen_fds(&count, &names)?;
    Ok(Inherited {
        descriptors: named
            .into_iter()
            .map(|(name, fd)| (name, adopt(fd)))
            .collect(),
        from_predecessor: false,
    })
}

/// Parses `<name>=<fd>,...`.
pub fn parse_upgrade_env(text: &str) -> Result<Vec<(String, RawFd)>> {
    let mut named = Vec::new();
    for entry in text.split(',').filter(|entry| !entry.is_empty()) {
        let (name, fd) = entry.split_once('=').ok_or_else(|| {
            InheritedDescriptorsSnafu {
                reason: format!("{entry:?} is not name=fd"),
            }
            .build()
        })?;
        let fd: RawFd = fd.parse().ok().filter(|fd| *fd > 2).ok_or_else(|| {
            InheritedDescriptorsSnafu {
                reason: format!("{fd:?} is not a descriptor above 2"),
            }
            .build()
        })?;
        ensure!(
            !name.is_empty() && !named.iter().any(|(other, _)| other == name),
            InheritedDescriptorsSnafu {
                reason: format!("the name {name:?} is empty or repeated"),
            }
        );
        named.push((name.to_owned(), fd));
    }
    Ok(named)
}

/// Parses the service manager's `LISTEN_FDS` and `LISTEN_FDNAMES`.
pub fn parse_listen_fds(count: &str, names: &str) -> Result<Vec<(String, RawFd)>> {
    let count: RawFd = count.parse().map_err(|_| {
        InheritedDescriptorsSnafu {
            reason: format!("LISTEN_FDS {count:?} is not a count"),
        }
        .build()
    })?;
    let names: Vec<&str> = if names.is_empty() {
        Vec::new()
    } else {
        names.split(':').collect()
    };
    ensure!(
        count >= 0 && names.len() == count as usize,
        InheritedDescriptorsSnafu {
            reason: format!("{count} descriptors with {} names", names.len()),
        }
    );
    Ok(names
        .into_iter()
        .enumerate()
        .map(|(index, name)| (name.to_owned(), LISTEN_FDS_START + index as RawFd))
        .collect())
}

#[allow(unsafe_code)]
fn adopt(fd: RawFd) -> OwnedFd {
    use std::os::fd::FromRawFd;
    // SAFETY: the descriptor was handed to this process for it alone, named once in its
    // environment by the service manager or its predecessor, and the adoption runs once
    // (`ADOPTED`), so no other owner of the number exists.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

/// Starts a candidate: this process's executable and arguments, with `descriptors` and the
/// socket pair's other end inherited under their names. Nothing else starts a process.
pub fn spawn_candidate(
    executable: &std::path::Path,
    arguments: &[std::ffi::OsString],
    descriptors: &[(&str, &OwnedFd)],
) -> Result<Child> {
    let mut named = Vec::with_capacity(descriptors.len());
    for (name, fd) in descriptors {
        set_inheritable(fd, true).context(UpgradeSnafu {
            step: "pass a descriptor",
        })?;
        named.push(format!("{name}={}", fd.as_raw_fd()));
    }
    let child = candidate_command(executable, arguments, &named.join(","))
        .spawn()
        .context(UpgradeSnafu {
            step: "start the candidate",
        });
    for (_, fd) in descriptors {
        let _ = set_inheritable(fd, false);
    }
    child
}

/// The command of a candidate that inherits `named` (`<name>=<fd>,...`): this process's
/// environment, less what the service manager set for this process alone. The candidate keeps
/// the notify socket and the watchdog's period, without the pid that names the period this
/// process's: it becomes the unit's main process, and one that read the period as another
/// process's would never feed the watchdog, which then aborts the unit a period after this
/// process's last feed.
fn candidate_command(
    executable: &std::path::Path,
    arguments: &[std::ffi::OsString],
    named: &str,
) -> Command {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .env(UPGRADE_ENV, named)
        .env_remove("WATCHDOG_PID")
        .env_remove("LISTEN_PID")
        .env_remove("LISTEN_FDS")
        .env_remove("LISTEN_FDNAMES");
    command
}

fn set_inheritable(fd: &OwnedFd, inheritable: bool) -> io::Result<()> {
    let flags = if inheritable {
        rustix::io::FdFlags::empty()
    } else {
        rustix::io::FdFlags::CLOEXEC
    };
    rustix::io::fcntl_setfd(fd.as_fd(), flags).map_err(io::Error::from)
}

/// Tells the service manager `state` on `NOTIFY_SOCKET`; nothing where none is set.
pub fn notify(state: &str) -> io::Result<()> {
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let socket = UnixDatagram::unbound()?;
    let bytes = path.as_encoded_bytes();
    if let Some(name) = bytes.strip_prefix(b"@") {
        return send_abstract(&socket, name, state.as_bytes());
    }
    socket.send_to(state.as_bytes(), PathBuf::from(path))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn send_abstract(socket: &UnixDatagram, name: &[u8], bytes: &[u8]) -> io::Result<()> {
    use std::os::linux::net::SocketAddrExt;
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name)?;
    socket.send_to_addr(bytes, &address)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn send_abstract(_: &UnixDatagram, _: &[u8], _: &[u8]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "an abstract notify socket needs Linux",
    ))
}

/// Hands `descriptors` to the service manager's store (`FDSTORE=1`, `FDNAME=<name>`), so the
/// unit keeps the listeners across a restart. Nothing where no notify socket is set.
#[cfg(target_os = "linux")]
pub fn store_descriptors(descriptors: &[(&str, &OwnedFd)]) -> io::Result<()> {
    use std::mem::MaybeUninit;

    use rustix::net::{
        AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketAddrUnix,
        SocketType, sendmsg_addr, socket,
    };

    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let bytes = path.as_encoded_bytes();
    let address = match bytes.strip_prefix(b"@") {
        Some(name) => SocketAddrUnix::new_abstract_name(name)?,
        None => SocketAddrUnix::new(bytes)?,
    };
    let sender = socket(AddressFamily::UNIX, SocketType::DGRAM, None)?;
    for (name, fd) in descriptors {
        let message = format!("FDSTORE=1\nFDNAME={name}");
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let borrowed = [fd.as_fd()];
        if !control.push(SendAncillaryMessage::ScmRights(&borrowed)) {
            return Err(io::Error::other("the descriptor does not fit its message"));
        }
        sendmsg_addr(
            &sender,
            &address,
            &[io::IoSlice::new(message.as_bytes())],
            &mut control,
            SendFlags::empty(),
        )?;
    }
    Ok(())
}

/// Hands descriptors to the service manager's store: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn store_descriptors(_descriptors: &[(&str, &OwnedFd)]) -> io::Result<()> {
    Ok(())
}

/// The candidate's readiness: it is the unit's main process now.
pub fn notify_main_ready() -> io::Result<()> {
    notify(&format!("MAINPID={}\nREADY=1", std::process::id()))
}

#[cfg(test)]
#[path = "upgrade.test.rs"]
mod tests;
