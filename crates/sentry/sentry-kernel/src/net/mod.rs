//! Sockets, peer and sender identity, descriptor passing and files in flight, socket options,
//! route netlink, network namespaces and the broker.
//!
//! **Owner: step S7 (sockets, network namespaces and IPC, with `ipc`).** It plugs in at
//! [`register`] (the socket calls), [`HostNet`] (its part of the host: every socket call and the
//! broker) and its parts of the state objects (`kernel.net`: Unix listeners, credential and file
//! tokens; `thread.net`: the network namespace).
//!
//! **Hooks for the process calls** (`clone`, `unshare`, `setns`): [`new_namespace`] makes a
//! namespace (through the maker) before any change; [`namespace_of`] and [`set_namespace`] read
//! and switch a thread's.
//!
//! **Hooks for the descriptor table**: a socket's record is the [`socket::Socket`] file object of
//! its open file. [`file_ended`] is the end of one descriptor of a socket (a `close` takes the
//! look at once when tokens touch it); [`descriptor_dropped`] is any other end (`dup2` over it,
//! `close_range`, close-on-exec, a table's end), which sets the look flag; [`reaped`] runs a look
//! that a flag asks for at the reap of a process.
//!
//! **Hooks for the I/O calls**: a `write` to a socket for which [`calls::write_needs_send`]
//! answers true goes through [`calls::write_as_send`] (a netlink socket's rewrite, a credential
//! token).

pub mod addr;
pub mod calls;
pub mod cmsg;
pub mod consts;
pub mod create;
pub mod features;
pub mod netlink;
pub mod netns;
pub mod options;
pub mod procnet;
pub mod socket;
pub mod tokens;
pub mod unix;
pub mod wire;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub use features::Features;
pub use netns::NetNamespace;
pub use socket::{Identity, Socket, Timeout, UnixHalf};

use crate::fs::fd::OpenFile;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::Thread;

/// Registers the socket calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::SOCKET, calls::socket);
    table.handle(nr::SOCKETPAIR, calls::socketpair);
    table.handle(nr::BIND, calls::bind);
    table.handle(nr::LISTEN, calls::listen);
    table.handle(nr::CONNECT, calls::connect);
    table.handle(nr::ACCEPT, calls::accept);
    table.handle(nr::ACCEPT4, calls::accept4);
    table.handle(nr::GETSOCKNAME, calls::getsockname);
    table.handle(nr::GETPEERNAME, calls::getpeername);
    table.handle(nr::SETSOCKOPT, calls::setsockopt);
    table.handle(nr::GETSOCKOPT, calls::getsockopt);
    table.handle(nr::SHUTDOWN, calls::shutdown);
    table.handle(nr::SENDTO, calls::sendto);
    table.handle(nr::RECVFROM, calls::recvfrom);
    table.handle(nr::SENDMSG, calls::sendmsg);
    table.handle(nr::RECVMSG, calls::recvmsg);
    table.handle(nr::SENDMMSG, calls::sendmmsg);
    table.handle(nr::RECVMMSG, calls::recvmmsg);
}

/// The sentry-wide part, `kernel.net`.
#[derive(Debug)]
pub struct KernelPart {
    /// The first network namespace: the guest's own.
    pub first: Arc<NetNamespace>,
    /// The Unix listeners.
    pub listeners: Arc<unix::Registry>,
    /// The credential tokens.
    pub creds: Lock<tokens::CredTokens>,
    /// The files in flight, under one lock of the sandbox.
    pub flight: Lock<tokens::Flight>,
    /// The look flag: a look may find a token to drop.
    pub look: AtomicBool,
    /// Unix ends with `SO_PASSCRED` in the sentry: each half counts itself while its flag is on.
    pub passcred_ends: Arc<AtomicU32>,
    /// The counter of the autobinds of made namespaces.
    pub autobind: AtomicU32,
    /// The made network namespaces: how many, and each user's.
    pub places: Arc<netns::Places>,
    /// What the start leaves open of the guest's sockets.
    pub features: Features,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>, features: Features) -> SysResult<KernelPart> {
        Ok(KernelPart {
            first: NetNamespace::first(),
            listeners: Arc::new(unix::Registry::default()),
            creds: Lock::new(tokens::CredTokens::new()),
            flight: Lock::with_class(tokens::Flight::new(), "net::flight"),
            look: AtomicBool::new(false),
            passcred_ends: Arc::new(AtomicU32::new(0)),
            autobind: AtomicU32::new(0),
            places: Arc::new(netns::Places::new(features.network_namespaces)),
            features,
        })
    }
}

/// The process's part, `process.net`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.net`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.net`.
#[derive(Debug, Default)]
pub struct ThreadPart {
    /// The thread's network namespace; none is the first.
    ns: Lock<Option<Arc<NetNamespace>>>,
}

/// The context's part, `ctx.net`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// A thread's network namespace.
pub fn namespace_of(kernel: &Kernel, thread: &Thread) -> Arc<NetNamespace> {
    let ns = thread.net.ns.lock().clone();
    ns.unwrap_or_else(|| Arc::clone(&kernel.net.first))
}

/// Switches a thread's network namespace (only the calling thread switches); answers the old
/// reference, to drop with no lock held.
pub fn set_namespace(thread: &Thread, ns: Arc<NetNamespace>) -> Option<Arc<NetNamespace>> {
    thread.net.ns.swap(Some(ns))
}

/// Takes a thread that ended out of its network namespace; answers the reference it held, to drop
/// with no lock held.
pub fn leave_namespace(thread: &Thread) -> Option<Arc<NetNamespace>> {
    thread.net.ns.swap(None)
}

/// A new network namespace through the maker: its helper's channel, or the maker's errno
/// (`ENOSPC` past its helpers, `ENOMEM` when the maker is gone), and `ENOSPC` past as many as the
/// start allows at once: `EINVAL` where it allows none. `user` is the maker's user where
/// it has no `CAP_SYS_ADMIN` over the sandbox: it holds a part of the helpers and no more
/// (`ENOSPC`). Before the answer that there is no place, one look over the files in flight: a
/// message that nobody can receive may hold a namespace.
pub fn new_namespace(kernel: &Kernel, user: Option<u32>) -> SysResult<Arc<NetNamespace>> {
    if kernel.net.places.most() == 0 {
        return Err(Errno::EINVAL);
    }
    let made = make_namespace(kernel, user);
    if made.as_ref().err() != Some(&Errno::ENOSPC) || kernel.net.flight.lock().is_empty() {
        return made;
    }
    look(kernel);
    make_namespace(kernel, user)
}

/// One try to make a network namespace.
fn make_namespace(kernel: &Kernel, user: Option<u32>) -> SysResult<Arc<NetNamespace>> {
    let host = kernel.host();
    let place = kernel.net.places.take(user)?;
    let channel = host.net_netns_make()?;
    let channel = HostFd::new(channel, Arc::clone(host));
    Ok(NetNamespace::made(channel, Some(place)))
}

/// A message the sentry sends to the guest.
#[derive(Clone, Copy, Debug, Default)]
pub struct OutMsg<'a> {
    pub name: Option<&'a [u8]>,
    pub data: &'a [u8],
    /// Control messages as the guest takes them; `SCM_RIGHTS` carries real descriptors.
    pub control: &'a [u8],
    pub flags: i32,
}

/// A message the guest answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InMsg {
    /// The bytes read, at most the length asked.
    pub data: Vec<u8>,
    /// The sender's address.
    pub name: Vec<u8>,
    /// The control messages, within the room asked.
    pub control: Vec<u8>,
    /// The message flags (`MSG_TRUNC`, `MSG_CTRUNC`, `MSG_EOR`, ...).
    pub flags: i32,
}

/// A real descriptor's file type, device and inode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileStat {
    pub mode: u32,
    pub dev: u64,
    pub ino: u64,
}

/// The network part of the host: every socket call, the namespace broker, and the memfds of
/// System V shared memory. Every socket it makes or takes is non-blocking and close-on-exec.
pub trait HostNet {
    /// A memfd of `size` bytes named `name`, close-on-exec, for a System V segment.
    fn ipc_memfd(&self, name: &[u8], size: u64) -> SysResult<i32>;

    /// A socket of the sentry's own network namespace.
    fn net_socket(&self, family: i32, ty: i32, protocol: i32) -> SysResult<i32>;

    fn net_socketpair(&self, family: i32, ty: i32, protocol: i32) -> SysResult<(i32, i32)>;

    fn net_bind(&self, fd: i32, addr: &[u8]) -> SysResult<()>;

    fn net_listen(&self, fd: i32, backlog: i32) -> SysResult<()>;

    /// Takes a connection: the new socket and the peer's address.
    fn net_accept(&self, fd: i32) -> SysResult<(i32, Vec<u8>)>;

    fn net_connect(&self, fd: i32, addr: &[u8]) -> SysResult<()>;

    /// Sends; answers the bytes that went.
    fn net_sendmsg(&self, fd: i32, msg: &OutMsg<'_>) -> SysResult<usize>;

    /// Receives at most `len` bytes and `control` bytes of control; answers the count the guest
    /// answered (above `len` with `MSG_TRUNC`) and the message.
    fn net_recvmsg(
        &self,
        fd: i32,
        len: usize,
        control: usize,
        flags: i32,
    ) -> SysResult<(usize, InMsg)>;

    fn net_shutdown(&self, fd: i32, how: i32) -> SysResult<()>;

    /// Reads an option into `value`; answers the length the guest answered, which may exceed it.
    fn net_getsockopt(&self, fd: i32, level: i32, name: i32, value: &mut [u8]) -> SysResult<usize>;

    fn net_setsockopt(&self, fd: i32, level: i32, name: i32, value: &[u8]) -> SysResult<()>;

    fn net_getsockname(&self, fd: i32) -> SysResult<Vec<u8>>;

    fn net_getpeername(&self, fd: i32) -> SysResult<Vec<u8>>;

    /// The socket's peer name (`peer`) or own name into `out`, with no buffer made; answers its
    /// length, at most 128.
    fn net_name_into(&self, fd: i32, peer: bool, out: &mut [u8; 128]) -> SysResult<usize> {
        let name = if peer {
            self.net_getpeername(fd)?
        } else {
            self.net_getsockname(fd)?
        };
        let n = name.len().min(out.len());
        out[..n].copy_from_slice(&name[..n]);
        Ok(n)
    }

    /// Sets a socket's mode (the mode a path bind gives the socket file, less the umask).
    fn net_set_mode(&self, fd: i32, mode: u32) -> SysResult<()>;

    /// The device and inode of the socket file at a path (an `O_PATH` open of it).
    fn net_unix_key(&self, path: &[u8]) -> SysResult<(u64, u64)>;

    /// The type, device and inode of a descriptor.
    fn net_file_stat(&self, fd: i32) -> SysResult<FileStat>;

    /// The device and inode of a descriptor.
    fn net_file_key(&self, fd: i32) -> SysResult<(u64, u64)> {
        self.net_file_stat(fd).map(|s| (s.dev, s.ino))
    }

    /// Sets `O_NONBLOCK` on a received socket or FIFO.
    fn net_set_nonblock(&self, fd: i32) -> SysResult<()>;

    /// The status flags of a received descriptor (`F_GETFL`), as its sender opened it. A host
    /// that cannot tell answers `ENOSYS`, and the file reads and writes.
    fn net_file_status(&self, _fd: i32) -> SysResult<u32> {
        Err(Errno::ENOSYS)
    }

    /// An empty memfd: a credential token.
    fn net_token(&self) -> SysResult<i32>;

    /// `MAKE` through the maker: the new helper's channel once it is ready.
    fn net_netns_make(&self) -> SysResult<i32>;

    /// A socket of a made namespace from its helper; a failed exchange answers `ENETDOWN`.
    fn net_netns_socket(&self, channel: i32, family: i32, ty: i32, protocol: i32)
    -> SysResult<i32>;

    /// A socket `ioctl` that reads a value: `TIOCOUTQ`, `SIOCATMARK` and `SIOCOUTQNSD` (an `int`), `SIOCGSTAMP` (a `timeval`)
    /// and the network device reads (a 40-byte `ifreq`, passed and taken back whole). A host
    /// that serves none answers `ENOTTY`.
    fn net_ioctl(&self, _fd: i32, _request: u32, _arg: &mut [u8]) -> SysResult<()> {
        Err(Errno::ENOTTY)
    }

    /// `SIOCGIFCONF`: with a buffer, the records that fit in it, answering their length; with
    /// none, the length every record needs.
    fn net_ifconf(&self, _fd: i32, _buf: Option<&mut [u8]>) -> SysResult<usize> {
        Err(Errno::ENOTTY)
    }
}

/// The end of a descriptor of `file` that a `close` answers, in place of its drop: the file
/// drops, and a Unix socket whose token count is above 0 takes a look at once.
pub fn file_ended(kernel: &Kernel, file: Arc<OpenFile>) {
    let touched = tokens::half_of(&file).is_some_and(|h| h.tokens.load(Ordering::Acquire) > 0);
    drop(file);
    if touched {
        look(kernel);
    }
}

/// Lets the last close of `file` end without a wait, its unsent bytes going out behind it, as the
/// kernel closes the sockets of a process that ends. A linger of no time stays: it is a reset.
pub fn closes_at_once(kernel: &Kernel, file: &OpenFile) {
    if let (Some(s), Some(raw)) = (tokens::socket_of(file), file.raw())
        && s.kind.is_tcp()
        && s.lingers.load(Ordering::Acquire)
    {
        let _ = kernel
            .host()
            .net_setsockopt(raw, consts::SOL_SOCKET, consts::SO_LINGER, &[0; 8]);
    }
}

/// Any other end of a descriptor of `file` (the end of a process, close-on-exec, `dup2` over it,
/// `close_range`): the look flag, after the file dropped.
pub fn descriptor_dropped(kernel: &Kernel, file: Arc<OpenFile>) {
    let touched = tokens::half_of(&file).is_some_and(|h| h.tokens.load(Ordering::Acquire) > 0);
    drop(file);
    if touched {
        kernel.net.look.store(true, Ordering::Release);
    }
}

/// The reap of a process: a look when the flag is set.
pub fn reaped(kernel: &Kernel) {
    if kernel.net.look.load(Ordering::Acquire) {
        look(kernel);
    }
}

/// A look over the files in flight: the dropped tokens go with the lock released.
pub fn look(kernel: &Kernel) {
    kernel.net.look.store(false, Ordering::Release);
    let (dropped, again) = kernel.net.flight.lock().look(&**kernel.host());
    if again {
        kernel.net.look.store(true, Ordering::Release);
    }
    drop(dropped);
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
