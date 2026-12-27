//! The socket calls.

use std::borrow::Cow;
use std::ops::Deref;

use agentrun_aspace_sys::abi::{IO_MAX_BYTES, IO_MAX_RANGES};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::addr::{self, UnixAddr};
use super::cmsg::{self, Builder, SendControl};
use super::consts::*;
use super::create::{Kind, check_socket, check_socketpair, split_type};
use super::netlink;
use super::options::{self, NEEDS_ADMIN};
use super::socket::{Identity, Socket, Timeout, UnixHalf};
use super::tokens::{FileToken, Key, half_of, socket_of};
use super::unix::{ListenKey, Listener};
use super::{InMsg, NetNamespace, OutMsg, namespace_of};
use crate::context::ThreadContext;
use crate::fs::fd::{self as fds, FileKind, OpenFile, OpenFileInit};
use crate::fs::types::FileId;
use crate::io::ready::{ReadyWait, look_at};
use crate::io::user::Ranges;
use crate::platform::{Errno, Host, HostFd, POLLERR, POLLIN, POLLOUT, SysResult, monotonic_ns};
use crate::refusal::RefusalKind;
use crate::signals::{self, SI_USER, SIGPIPE, SigInfo};
use crate::task::cred::{CAP_SETGID, CAP_SETUID, CAP_SYS_ADMIN, CAP_SYS_RESOURCE};
use crate::task::rlimit::RLIMIT_NOFILE;

const O_RDWR: u32 = 2;
const O_NONBLOCK: u32 = 0o4000;
const S_IFMT: u32 = 0o170000;
const S_IFSOCK: u32 = 0o140000;
const S_IFIFO: u32 = 0o010000;
const S_IFREG: u32 = 0o100000;
const S_IFDIR: u32 = 0o040000;
const S_IFLNK: u32 = 0o120000;
/// The status a received file keeps of its sender's: the access mode, `O_APPEND`, `O_DIRECT`,
/// `O_NOATIME` and `O_PATH`.
const RECEIVED_STATUS: u32 = 0o3 | 0o2000 | 0o40000 | 0o1000000 | 0o10000000;
/// The top of the user half.
const USER_TOP: u64 = 0x7fff_ffff_f000;

// ---- Memory.

fn read_mem(ctx: &ThreadContext, addr: u64, len: usize) -> SysResult<Vec<u8>> {
    let mut buf = vec![0u8; len];
    read_into(ctx, addr, &mut buf)?;
    Ok(buf)
}

/// Fills `buf` from `addr`: from the switcher's copy of the call's arguments when it holds them,
/// else by a read of the space.
fn read_into(ctx: &ThreadContext, addr: u64, buf: &mut [u8]) -> SysResult<()> {
    if addr
        .checked_add(buf.len() as u64)
        .is_none_or(|e| e > USER_TOP)
    {
        return Err(Errno::EFAULT);
    }
    if !buf.is_empty() && !ctx.space.copied_bytes(addr, buf) {
        ctx.space.read(addr, buf)?;
    }
    Ok(())
}

fn write_mem(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if addr
        .checked_add(bytes.len() as u64)
        .is_none_or(|e| e > USER_TOP)
    {
        return Err(Errno::EFAULT);
    }
    if bytes.is_empty() {
        return Ok(());
    }
    ctx.space.write(addr, bytes)
}

/// Writes an answer that lands at the thread's return, checked as [`write_mem`] checks it.
fn land_mem(ctx: &ThreadContext, addr: u64, bytes: &[u8]) -> SysResult<()> {
    if addr
        .checked_add(bytes.len() as u64)
        .is_none_or(|e| e > USER_TOP)
    {
        return Err(Errno::EFAULT);
    }
    crate::io::user::land(ctx, addr, bytes)
}

fn read_i32(ctx: &ThreadContext, addr: u64) -> SysResult<i32> {
    let mut b = [0u8; 4];
    read_into(ctx, addr, &mut b)?;
    Ok(i32::from_le_bytes(b))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

// ---- The socket of a call.

/// A socket's record: the sentry's, or one made at the call for a socket the sentry did not make
/// (a descriptor a spawn attached).
enum Sock<'a> {
    Own(&'a Socket),
    Foreign(Box<Socket>),
}

impl Deref for Sock<'_> {
    type Target = Socket;

    fn deref(&self) -> &Socket {
        match self {
            Sock::Own(s) => s,
            Sock::Foreign(s) => s,
        }
    }
}

/// The socket at `fd`: a number not held `EBADF`; a descriptor that holds no socket of the guest
/// kernel `ENOTSOCK`.
fn lookup(ctx: &mut ThreadContext, fd: i32) -> SysResult<(Arc<OpenFile>, i32)> {
    let file = fds::file(ctx, fd)?;
    let raw = raw_socket(&file)?;
    Ok((file, raw))
}

/// The guest kernel's number of an open socket; `ENOTSOCK` for any other file.
fn raw_socket(file: &OpenFile) -> SysResult<i32> {
    if file.kind != FileKind::Socket || file.is_path() {
        return Err(Errno::ENOTSOCK);
    }
    file.raw().ok_or(Errno::ENOTSOCK)
}

fn sock<'a>(ctx: &ThreadContext, file: &'a OpenFile, raw: i32) -> Sock<'a> {
    if let Some(s) = socket_of(file) {
        return Sock::Own(s);
    }
    let host = ctx.host();
    let opt = |name: i32| {
        let mut v = [0u8; 4];
        host.net_getsockopt(raw, SOL_SOCKET, name, &mut v)
            .map_or(0, |_| i32::from_le_bytes(v))
    };
    let kind = Kind {
        family: opt(SO_DOMAIN),
        ty: opt(SO_TYPE),
        protocol: opt(SO_PROTOCOL),
        uevent: false,
    };
    Sock::Foreign(Box::new(Socket::new(
        kind,
        Arc::clone(&ctx.kernel.net.first),
        None,
        false,
    )))
}

fn nonblocking(file: &OpenFile) -> bool {
    file.status() & O_NONBLOCK != 0
}

/// The caller as a peer: its table ID and effective IDs.
fn peer_identity(ctx: &ThreadContext) -> Identity {
    let c = ctx.creds();
    Identity {
        pid: ctx.process.id(),
        uid: c.euid,
        gid: c.egid,
    }
}

/// The caller as a sender: its table ID and real IDs.
fn sender_identity(ctx: &ThreadContext) -> Identity {
    let c = ctx.creds();
    Identity {
        pid: ctx.process.id(),
        uid: c.ruid,
        gid: c.rgid,
    }
}

/// The record of a new socket and its open file; a Unix half records its file.
fn new_file(real: HostFd, socket: Socket, flags: i32) -> Arc<OpenFile> {
    let half = socket.half.clone();
    let status = O_RDWR
        | if flags & SOCK_NONBLOCK != 0 {
            O_NONBLOCK
        } else {
            0
        };
    let file = OpenFile::new(OpenFileInit {
        kind: FileKind::Socket,
        status,
        real: Some(real),
        path: None,
        mount: 0,
        id: FileId::default(),
        object: Some(Arc::new(socket)),
    });
    if let Some(h) = half {
        let _ = h.file.set(Arc::downgrade(&file));
    }
    file
}

fn registered(
    ctx: &ThreadContext,
    kind: Kind,
    ns: Arc<NetNamespace>,
    half: Option<Arc<UnixHalf>>,
) -> Socket {
    Socket::new(kind, ns, half, true).with_registry(&ctx.kernel.net.listeners)
}

// ---- Waits.

/// Whose the `POLLERR` of a socket is: true for an error of the socket itself, which the next
/// call answers once, false for an entry of its error queue alone, which is the program's to read
/// and ends no call. Asked after a look that saw it.
fn error_is_the_sockets(ctx: &ThreadContext, s: &Socket, raw: i32) -> bool {
    if !s.kind.is_tcp() {
        return true;
    }
    let host = ctx.host();
    // The count takes the socket's lock: what was under way when the look was made is done.
    let _ = host.io_fionread(raw);
    let mut state = [0u8; 1];
    let closed = host
        .net_getsockopt(raw, IPPROTO_TCP, TCP_INFO, &mut state)
        .is_ok()
        && state[0] == TCP_CLOSE;
    if closed {
        return true;
    }
    if s.refusal_queued.load(Ordering::Acquire) {
        return false;
    }
    // An open connection has an error of its own only where the program asked for ICMP reports.
    [(IPPROTO_IP, IP_RECVERR), (IPPROTO_IPV6, IPV6_RECVERR)]
        .into_iter()
        .any(|(level, name)| {
            let mut asked = [0u8; 4];
            host.net_getsockopt(raw, level, name, &mut asked).is_ok() && asked != [0; 4]
        })
}

/// Whether a socket has an error now: one poll that does not wait, and where that says so a look
/// at whose it is. A socket with no record of the sentry's is taken at the poll's word.
pub(crate) fn reports_error(ctx: &ThreadContext, s: Option<&Socket>, raw: i32) -> bool {
    look_at(ctx, raw, POLLOUT) & POLLERR != 0 && s.is_none_or(|s| error_is_the_sockets(ctx, s, raw))
}

/// Whether a TCP receive that has a part of what it wants receives again: where bytes wait or the
/// stream has ended, since neither can take the socket's error, which the guest kernel tells
/// once. Where that error waits, or the wait ends, the part is the answer and the error the next
/// call's.
fn stream_goes_on(ctx: &ThreadContext, s: &Socket, raw: i32, ready: &mut ReadyWait) -> bool {
    loop {
        let found = ready.found();
        if found != 0 && found & POLLERR == 0 {
            return true;
        }
        // The guest kernel hands bytes out before the error.
        if ctx.host().io_fionread(raw).is_ok_and(|bytes| bytes != 0) {
            return true;
        }
        if found & POLLERR != 0 && error_is_the_sockets(ctx, s, raw) {
            return false;
        }
        // Readable with no byte and no error: the end.
        if found & POLLIN != 0 {
            return true;
        }
        if ready.wait(ctx, raw, || s.rcvtimeo()).is_err() {
            return false;
        }
    }
}

/// `SIGPIPE` to the calling thread.
fn raise_sigpipe(ctx: &ThreadContext) {
    let info = SigInfo {
        signo: SIGPIPE,
        code: SI_USER,
        pid: ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0),
        uid: ctx.creds().ruid,
        ..SigInfo::default()
    };
    let _ = signals::send_thread(&ctx.kernel, &ctx.process, &ctx.thread, info, false);
}

// ---- socket, socketpair.

/// `socket`.
pub fn socket(ctx: &mut ThreadContext) -> SysResult<u64> {
    let family = ctx.arg_i32(0);
    let ty = ctx.arg_i32(1);
    let protocol = ctx.arg_i32(2);
    let ns = namespace_of(&ctx.kernel, &ctx.thread);
    let creds = ctx.creds();
    let kind = check_socket(family, ty, protocol, || {
        ns.in_ping_range(creds.egid) || creds.groups.iter().any(|&g| ns.in_ping_range(g))
    })?;
    let (_, flags) = split_type(ty)?;
    let host = Arc::clone(ctx.host());
    let real = if kind.family == AF_UNIX {
        HostFd::new(
            host.net_socket(AF_UNIX, kind.ty, kind.protocol)?,
            Arc::clone(&host),
        )
    } else {
        ns.socket(&host, kind.family, kind.ty, kind.protocol)?
    };
    let half = (kind.family == AF_UNIX).then(|| UnixHalf::new(false));
    let file = new_file(real, registered(ctx, kind, ns, half), flags);
    let fd = fds::install(ctx, file, 0, flags & SOCK_CLOEXEC != 0)?;
    Ok(fd as u64)
}

/// `socketpair`.
pub fn socketpair(ctx: &mut ThreadContext) -> SysResult<u64> {
    let family = ctx.arg_i32(0);
    let ty = ctx.arg_i32(1);
    let protocol = ctx.arg_i32(2);
    let sv = ctx.arg(3);
    let kind = check_socketpair(family, ty, protocol)?;
    let (_, flags) = split_type(ty)?;
    let host = Arc::clone(ctx.host());
    let (a, b) = host.net_socketpair(AF_UNIX, kind.ty, kind.protocol)?;
    let (a, b) = (
        HostFd::new(a, Arc::clone(&host)),
        HostFd::new(b, Arc::clone(&host)),
    );
    let me = peer_identity(ctx);
    let (ha, hb) = (UnixHalf::new(false), UnixHalf::new(false));
    UnixHalf::pair(&ha, &hb);
    ha.set_peer(Some(me));
    hb.set_peer(Some(me));
    let ns = namespace_of(&ctx.kernel, &ctx.thread);
    let fa = new_file(a, registered(ctx, kind, Arc::clone(&ns), Some(ha)), flags);
    let fb = new_file(b, registered(ctx, kind, ns, Some(hb)), flags);
    let cloexec = flags & SOCK_CLOEXEC != 0;
    let na = fds::install(ctx, Arc::clone(&fa), 0, cloexec)?;
    let nb = match fds::install(ctx, Arc::clone(&fb), 0, cloexec) {
        Ok(n) => n,
        Err(e) => {
            take_back(ctx, na, &fa);
            return Err(e);
        }
    };
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&na.to_le_bytes());
    out[4..].copy_from_slice(&nb.to_le_bytes());
    if let Err(e) = write_mem(ctx, sv, &out) {
        take_back(ctx, na, &fa);
        take_back(ctx, nb, &fb);
        return Err(e);
    }
    Ok(0)
}

/// Takes a number back while it still holds the file this call put there.
fn take_back(ctx: &mut ThreadContext, fd: i32, file: &Arc<OpenFile>) {
    let table = fds::table(ctx);
    let entry = table.remove_if(fd, file);
    drop(entry);
}

// ---- Addresses.

/// Reads a call's address once: above 128 bytes `EINVAL` before it is read.
fn read_addr(ctx: &ThreadContext, addr: u64, len: i64) -> SysResult<Vec<u8>> {
    let len = addr::check_len(len)?;
    read_mem(ctx, addr, len)
}

/// The guest's form of a Unix address of a connect or a send, the key of its listener, and the
/// descriptor the guest's path names (held until the guest's call is made): a path resolves in
/// the view and goes to the guest as `/proc/self/fd/<socket>`.
fn unix_target(
    ctx: &mut ThreadContext,
    s: &Socket,
    a: &[u8],
) -> SysResult<(Vec<u8>, Option<ListenKey>, Option<HostFd>)> {
    match addr::parse_unix(a, false)? {
        UnixAddr::Abstract(name) => {
            let guest = addr::guest_abstract(&name, s.ns.id(), s.ns.is_made())?;
            Ok((guest.clone(), Some(ListenKey::Abstract(guest)), None))
        }
        UnixAddr::Path(p) => {
            let (fd, id) = crate::fs::names::unix_socket_path(ctx, &p)?;
            let guest = format!("/proc/self/fd/{}", fd.raw()).into_bytes();
            Ok((
                addr::path_address(&guest),
                Some(ListenKey::Inode(id.dev, id.ino)),
                Some(fd),
            ))
        }
        UnixAddr::Autobind => Err(Errno::EINVAL),
    }
}

/// The address a tenant sees of a guest address of `s`: a path the guest bound for a tenant's
/// name shows that name.
fn tenant_addr(ctx: &ThreadContext, s: &Socket, guest: &[u8]) -> Vec<u8> {
    tenant_addr_of(ctx, s, guest).into_owned()
}

/// [`tenant_addr`], borrowing the guest's name wherever the tenant sees it as it is: every family
/// but Unix, and an unnamed Unix socket.
fn tenant_addr_of<'a>(ctx: &ThreadContext, s: &Socket, guest: &'a [u8]) -> Cow<'a, [u8]> {
    if s.kind.family != AF_UNIX || guest.len() <= 2 {
        return Cow::Borrowed(guest);
    }
    Cow::Owned(tenant_addr_unix(ctx, s, guest))
}

/// The Unix branch of [`tenant_addr`].
fn tenant_addr_unix(ctx: &ThreadContext, s: &Socket, guest: &[u8]) -> Vec<u8> {
    if guest.len() > 2 && guest[2] != 0 {
        let path = &guest[2..];
        let path = path.strip_suffix(&[0]).unwrap_or(path);
        if let Some(given) = ctx.kernel.net.listeners.given(path) {
            return addr::path_address(&given);
        }
    }
    addr::tenant_address(guest, s.ns.id())
}

/// Writes a name cut to the caller's length, then the full length.
fn put_name(ctx: &ThreadContext, addr: u64, len_addr: u64, len: i32, name: &[u8]) -> SysResult<()> {
    let n = name.len().min(len.max(0) as usize);
    write_mem(ctx, addr, &name[..n])?;
    write_mem(ctx, len_addr, &(name.len() as i32).to_le_bytes())
}

/// [`put_name`] for an answer that lands at the thread's return: where the space defers it, a
/// fault surfaces only after the handler returned. A landing write is therefore only for a call
/// with nothing to undo, a pure query (`getsockname`, `getpeername`); a call that made something
/// it must take back on a fault (`accept`'s new descriptor) writes at once with [`put_name`],
/// before it installs anything. Checking the range and then landing would not do: the application
/// may unmap it in between.
fn land_name(
    ctx: &ThreadContext,
    addr: u64,
    len_addr: u64,
    len: i32,
    name: &[u8],
) -> SysResult<()> {
    let n = name.len().min(len.max(0) as usize);
    land_mem(ctx, addr, &name[..n])?;
    land_mem(ctx, len_addr, &(name.len() as i32).to_le_bytes())
}

// ---- bind, listen.

/// `bind`.
pub fn bind(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let (file, raw) = lookup(ctx, fd)?;
    let a = read_addr(ctx, ctx.arg(1), i64::from(ctx.arg_i32(2)))?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    match s.kind.family {
        AF_UNIX => bind_unix(ctx, &s, raw, &a),
        AF_NETLINK => bind_netlink(ctx, &s, raw, &a),
        AF_INET | AF_INET6 if s.ns.is_made() => bind_ip_made(ctx, &file, &s, raw, &a),
        _ => host.net_bind(raw, &a).map(|()| 0),
    }
}

fn register_listener(ctx: &ThreadContext, s: &Socket, key: ListenKey) {
    let Some(half) = &s.half else {
        return;
    };
    let l = Listener::new(peer_identity(ctx), half);
    ctx.kernel
        .net
        .listeners
        .register(key.clone(), Arc::clone(&l));
    let old = s.state.lock().listener.replace((key, l));
    if let Some((k, l)) = old {
        ctx.kernel.net.listeners.forget(&k, &l);
    }
}

fn bind_unix(ctx: &mut ThreadContext, s: &Socket, raw: i32, a: &[u8]) -> SysResult<u64> {
    let host = Arc::clone(ctx.host());
    match addr::parse_unix(a, true)? {
        UnixAddr::Autobind if s.ns.is_made() => {
            for _ in 0..1024 {
                let n = ctx.kernel.net.autobind.fetch_add(1, Ordering::Relaxed);
                let name = addr::autobind_name(s.ns.id(), n);
                match host.net_bind(raw, &name) {
                    Ok(()) => {
                        register_listener(ctx, s, ListenKey::Abstract(name));
                        return Ok(0);
                    }
                    Err(e) if e == Errno::EADDRINUSE => {}
                    Err(e) => return Err(e),
                }
            }
            Err(Errno::ENOSPC)
        }
        UnixAddr::Autobind => host.net_bind(raw, a).map(|()| 0),
        UnixAddr::Abstract(name) => {
            let guest = addr::guest_abstract(&name, s.ns.id(), s.ns.is_made())?;
            host.net_bind(raw, &guest)?;
            register_listener(ctx, s, ListenKey::Abstract(guest));
            Ok(0)
        }
        UnixAddr::Path(p) => {
            // The name is made in the view: the guest binds `/proc/self/fd/<dir>/<name>`. A name
            // too long for the guest's room binds a random short name in the directory, renamed
            // to the given one after the bind.
            let (dir, name) = crate::fs::names::unix_bind_path(ctx, &p)?;
            let prefix = format!("/proc/self/fd/{}/", dir.raw()).into_bytes();
            let mut full = prefix.clone();
            full.extend_from_slice(&name);
            let short = if full.len() >= addr::PATH_MAX_GUEST {
                let mut r = [0u8; 8];
                host.io_random(&mut r)?;
                Some(format!("{SHORT_NAME}{:016x}", u64::from_le_bytes(r)).into_bytes())
            } else {
                None
            };
            let guest = match &short {
                Some(n) => [prefix.as_slice(), n.as_slice()].concat(),
                None => full.clone(),
            };
            // The bound file takes the socket's own mode (a `fchmod` of the socket changed it)
            // less the umask, as the kernel makes it.
            let umask = ctx.thread.fs.context.get().umask();
            let own = match host.net_file_stat(raw) {
                Ok(st) if st.mode & 0o7777 != 0 => st.mode & 0o7777,
                _ => 0o777,
            };
            if umask & own != 0 {
                host.net_set_mode(raw, own & !umask)?;
            }
            let bound = host.net_bind(raw, &addr::path_address(&guest));
            if umask & own != 0 {
                let _ = host.net_set_mode(raw, own);
            }
            bound?;
            if let Some(n) = &short {
                rename_short(&host, dir.raw(), n, &name)?;
            }
            if let Ok((d, i)) = host.net_unix_key(&full) {
                register_listener(ctx, s, ListenKey::Inode(d, i));
            }
            ctx.kernel.net.listeners.add_path(guest.clone(), p.clone());
            let mut st = s.state.lock();
            st.bound = Some(p);
            st.guest_path = Some(guest);
            // The directory's number stays taken while the socket lives, so the path the guest
            // bound names this socket alone.
            st.guest_dir = Some(dir);
            Ok(0)
        }
    }
}

/// The prefix of the short name of a bind whose name is too long for the guest's room.
pub const SHORT_NAME: &str = ".agentrun-sentry-";
/// `RENAME_NOREPLACE`.
const RENAME_NOREPLACE: u32 = 1;

/// Renames a bind's short name to the given one with `RENAME_NOREPLACE`, or a plain rename on a
/// filesystem without the flag (`EINVAL`). A failed rename removes the short name; `EEXIST`
/// answers `EADDRINUSE`.
fn rename_short(host: &Arc<dyn Host>, dir: i32, short: &[u8], name: &[u8]) -> SysResult<()> {
    let r = match host.rename_at(dir, short, dir, name, RENAME_NOREPLACE) {
        Err(e) if e == Errno::EINVAL => host.rename_at(dir, short, dir, name, 0),
        r => r,
    };
    r.map_err(|e| {
        let _ = host.unlink_at(dir, short, 0);
        if e == Errno::EEXIST {
            Errno::EADDRINUSE
        } else {
            e
        }
    })
}

fn bind_netlink(ctx: &mut ThreadContext, s: &Socket, raw: i32, a: &[u8]) -> SysResult<u64> {
    let host = Arc::clone(ctx.host());
    let pid = ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0) as u32;
    if s.kind.uevent {
        if a.len() < netlink::ADDR_SIZE || u16::from_le_bytes([a[0], a[1]]) != netlink::AF_NETLINK {
            return Err(Errno::EINVAL);
        }
        let port = u32::from_le_bytes([a[4], a[5], a[6], a[7]]);
        let groups = u32::from_le_bytes([a[8], a[9], a[10], a[11]]);
        bind_port(&host, s, raw, port, 0, pid)?;
        s.state.lock().uevent_groups = groups;
        return Ok(0);
    }
    let (port, groups) = match netlink::check_route_bind(a) {
        Err(e) if e == Errno::EPERM => return Err(ctx.refuse(RefusalKind::RouteGroup, e)),
        r => r?,
    };
    bind_port(&host, s, raw, port, groups, pid)?;
    Ok(0)
}

/// A netlink bind: port 0 on a socket without a port takes the caller's PID, or 0 (the guest
/// picks) on `EADDRINUSE`.
fn bind_port(
    host: &Arc<dyn Host>,
    s: &Socket,
    raw: i32,
    port: u32,
    groups: u32,
    pid: u32,
) -> SysResult<()> {
    let has_port = s.state.lock().has_port;
    if port == 0 && !has_port {
        match host.net_bind(raw, &netlink::address(pid, groups)) {
            Err(e) if e == Errno::EADDRINUSE => host.net_bind(raw, &netlink::address(0, groups))?,
            r => r?,
        }
    } else {
        host.net_bind(raw, &netlink::address(port, groups))?;
    }
    s.state.lock().has_port = true;
    Ok(())
}

/// A netlink socket without a port takes the caller's PID before a connect or a send.
fn ensure_port(ctx: &ThreadContext, s: &Socket, raw: i32) -> SysResult<()> {
    if s.state.lock().has_port {
        return Ok(());
    }
    let host = Arc::clone(ctx.host());
    let mut name = host.net_getsockname(raw)?;
    name.resize(netlink::ADDR_SIZE, 0);
    if u32::from_le_bytes([name[4], name[5], name[6], name[7]]) != 0 {
        s.state.lock().has_port = true;
        return Ok(());
    }
    let pid = ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0) as u32;
    bind_port(&host, s, raw, 0, 0, pid)
}

fn bind_ip_made(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    s: &Socket,
    raw: i32,
    a: &[u8],
) -> SysResult<u64> {
    let host = Arc::clone(ctx.host());
    let mut v = [0u8; 4];
    let reuse = host
        .net_getsockopt(raw, SOL_SOCKET, SO_REUSEPORT, &mut v)
        .is_ok_and(|_| i32::from_le_bytes(v) != 0);
    let (port, ip) = match s.kind.family {
        AF_INET if a.len() >= 8 => (u16::from_be_bytes([a[2], a[3]]), a[4..8].to_vec()),
        AF_INET6 if a.len() >= 24 => (u16::from_be_bytes([a[2], a[3]]), a[8..24].to_vec()),
        _ => (0, Vec::new()),
    };
    if !reuse || port == 0 {
        return host.net_bind(raw, a).map(|()| 0);
    }
    let owner = ctx.creds().fsuid;
    s.ns.bind_shared(
        super::netns::PortBind {
            family: s.kind.family,
            ty: s.kind.ty,
            addr: &ip,
            port,
            owner,
        },
        file,
        || host.net_bind(raw, a),
    )
    .map(|()| 0)
}

/// `listen`.
pub fn listen(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let backlog = ctx.arg_i32(1);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    ctx.host().net_listen(raw, backlog)?;
    if let Some(half) = &s.half {
        let me = peer_identity(ctx);
        if let Some((_, l)) = &s.state.lock().listener {
            *l.owner.lock() = me;
        }
        half.set_peer(Some(me));
    }
    Ok(0)
}

// ---- connect, accept.

/// `connect`.
pub fn connect(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let (file, raw) = lookup(ctx, fd)?;
    let a = read_addr(ctx, ctx.arg(1), i64::from(ctx.arg_i32(2)))?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    match s.kind.family {
        AF_UNIX => connect_unix(ctx, &s, raw, &a),
        AF_NETLINK => {
            if a.len() < netlink::ADDR_SIZE {
                return Err(Errno::EINVAL);
            }
            // A device-event socket's destination: its family, then a port or groups, which
            // need `CAP_NET_ADMIN`.
            if s.kind.uevent {
                netlink::check_uevent_dest(&a)?;
            }
            ensure_port(ctx, &s, raw)?;
            host.net_connect(raw, &a).map(|()| 0)
        }
        _ => {
            let blocking = !nonblocking(&file);
            let mut ready = ReadyWait::of_socket(POLLOUT);
            let mut waited = false;
            let answer = loop {
                match host.net_connect(raw, &a) {
                    Err(e) if blocking && (e == Errno::EINPROGRESS || e == Errno::EALREADY) => {
                        match ready.wait(ctx, raw, || s.sndtimeo()) {
                            Err(e) if e == Errno::EAGAIN => break Err(Errno::EINPROGRESS),
                            r => r?,
                        }
                        waited = true;
                    }
                    Err(e) if waited && e == Errno::EISCONN => break Ok(0),
                    r => break r.map(|()| 0),
                }
            };
            // The error is taken: what the socket still reports is the report behind it.
            if answer.is_err() && s.kind.is_tcp() && look_at(ctx, raw, POLLOUT) & POLLERR != 0 {
                s.refusal_queued.store(true, Ordering::Release);
            }
            answer
        }
    }
}

fn connect_unix(ctx: &mut ThreadContext, s: &Socket, raw: i32, a: &[u8]) -> SysResult<u64> {
    let host = Arc::clone(ctx.host());
    if a.len() >= 2
        && u16::from_le_bytes([a[0], a[1]]) == AF_UNSPEC as u16
        && s.kind.ty == SOCK_DGRAM
    {
        host.net_connect(raw, a)?;
        if let Some(h) = &s.half {
            *h.paired.lock() = std::sync::Weak::new();
            h.set_peer(None);
        }
        return Ok(0);
    }
    let (guest, key, _held) = unix_target(ctx, s, a)?;
    let listener = key.and_then(|k| ctx.kernel.net.listeners.find(&k));
    let (Some(half), Some(l)) = (&s.half, listener) else {
        return host.net_connect(raw, &guest).map(|()| 0);
    };
    if s.kind.ty == SOCK_DGRAM {
        host.net_connect(raw, &guest)?;
        if let Some(lh) = l.half.upgrade() {
            *half.paired.lock() = Arc::downgrade(&lh);
        }
        half.set_peer(Some(l.owner()));
        return Ok(0);
    }
    let me = peer_identity(ctx);
    let mut q = l.queue();
    host.net_connect(raw, &guest)?;
    // The server half takes credentials until its accept, as an embryo socket does.
    let server = UnixHalf::new(false);
    server.set_passcred(true, &ctx.kernel.net.passcred_ends);
    UnixHalf::pair(&server, half);
    q.push_back((me, server));
    drop(q);
    half.set_peer(Some(l.owner()));
    Ok(0)
}

/// `accept`.
pub fn accept(ctx: &mut ThreadContext) -> SysResult<u64> {
    accept_with(ctx, 0)
}

/// `accept4`.
pub fn accept4(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_i32(3);
    accept_with(ctx, flags)
}

fn accept_with(ctx: &mut ThreadContext, flags: i32) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let addr_ptr = ctx.arg(1);
    let len_ptr = ctx.arg(2);
    let file = fds::file(ctx, fd)?;
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return Err(Errno::EINVAL);
    }
    // The number comes before the connection: a full table leaves the connection in the queue.
    let number = fds::hold_number(ctx)?;
    let raw = raw_socket(&file)?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    let listener = s.state.lock().listener.as_ref().map(|(_, l)| Arc::clone(l));
    let mut ready = ReadyWait::of_socket(POLLIN);
    let (newfd, peer_addr, taken) = loop {
        let got = match &listener {
            Some(l) => {
                let mut q = l.queue();
                host.net_accept(raw).map(|(fd, a)| (fd, a, q.pop_front()))
            }
            None => host.net_accept(raw).map(|(fd, a)| (fd, a, None)),
        };
        match got {
            Err(e) if e == Errno::EAGAIN && !nonblocking(&file) => {
                ready.wait(ctx, raw, || s.rcvtimeo())?;
            }
            r => break r?,
        }
    };
    let real = HostFd::new(newfd, Arc::clone(&host));
    let half = s.half.as_ref().map(|lh| {
        let h = taken
            .as_ref()
            .map_or_else(|| UnixHalf::new(false), |(_, h)| Arc::clone(h));
        h.set_passcred(
            lh.passcred.load(Ordering::Acquire),
            &ctx.kernel.net.passcred_ends,
        );
        if let Some((id, _)) = &taken {
            h.set_peer(Some(*id));
        }
        h
    });
    let new = registered(ctx, s.kind, Arc::clone(&s.ns), half);
    // The connection shows its listener's name, in `/proc/net/unix` too.
    let (bound, guest_path) = {
        let st = s.state.lock();
        (st.bound.clone(), st.guest_path.clone())
    };
    if let (Some(given), Some(guest)) = (&bound, &guest_path) {
        ctx.kernel
            .net
            .listeners
            .add_path(guest.clone(), given.clone());
    }
    {
        let mut st = new.state.lock();
        st.bound = bound;
        st.guest_path = guest_path;
    }
    let shown = tenant_addr(ctx, &s, &peer_addr);
    drop(s);
    // The peer's name is written now, before the install, as Linux copies it before
    // `fd_install`: on a fault the accepted descriptor closes as `real` drops, its number goes
    // back, and the call answers `EFAULT`. A write that landed at the thread's return would
    // fault only after the number was installed, leaving it to no one.
    if addr_ptr != 0 {
        let len = read_i32(ctx, len_ptr)?;
        if len < 0 {
            return Err(Errno::EINVAL);
        }
        put_name(ctx, addr_ptr, len_ptr, len, &shown)?;
    }
    let file = new_file(real, new, flags);
    let n = fds::install_held(ctx, number, file, flags & SOCK_CLOEXEC != 0)?;
    Ok(n as u64)
}

// ---- Names.

fn name_call(ctx: &mut ThreadContext, peer: bool) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let addr_ptr = ctx.arg(1);
    let len_ptr = ctx.arg(2);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let mut room = [0u8; 128];
    let n = ctx.host().net_name_into(raw, peer, &mut room)?;
    let guest = &room[..n];
    let len = read_i32(ctx, len_ptr)?;
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let mut shown = tenant_addr_of(ctx, &s, guest);
    // A socket's own name is the one its tenant gave.
    if !peer
        && s.kind.family == AF_UNIX
        && guest.len() > 2
        && guest[2] != 0
        && let Some(given) = s.state.lock().bound.clone()
    {
        shown = Cow::Owned(addr::path_address(&given));
    }
    if s.kind.uevent && !peer && shown.len() >= netlink::ADDR_SIZE {
        let groups = s.state.lock().uevent_groups;
        shown.to_mut()[8..12].copy_from_slice(&groups.to_le_bytes());
    }
    land_name(ctx, addr_ptr, len_ptr, len, &shown)?;
    Ok(0)
}

/// `getsockname`.
pub fn getsockname(ctx: &mut ThreadContext) -> SysResult<u64> {
    name_call(ctx, false)
}

/// `getpeername`.
pub fn getpeername(ctx: &mut ThreadContext) -> SysResult<u64> {
    name_call(ctx, true)
}

// ---- Options.

/// The error of an option off the table: `EOPNOTSUPP` at a level other than `SOL_SOCKET` on a
/// Unix socket, else `ENOPROTOOPT`.
fn off_table(s: &Socket, level: i32) -> Errno {
    if s.kind.family == AF_UNIX && level != SOL_SOCKET {
        Errno::EOPNOTSUPP
    } else {
        Errno::ENOPROTOOPT
    }
}

/// [`off_table`] for `getsockopt`: an IPv4 socket hands a level of no protocol of its own to the
/// IP layer, whose read refuses it with `EOPNOTSUPP` (its write with `ENOPROTOOPT`).
fn off_table_read(s: &Socket, level: i32) -> Errno {
    if s.kind.family != AF_INET6 && s.kind.is_ip() && !level_applies(s, level) {
        return Errno::EOPNOTSUPP;
    }
    off_table(s, level)
}

/// Whether a level is the socket's own (an option of another protocol's level answers as off
/// the table).
fn level_applies(s: &Socket, level: i32) -> bool {
    match level {
        SOL_SOCKET => true,
        IPPROTO_IP => s.kind.is_ip(),
        IPPROTO_IPV6 => s.kind.family == AF_INET6,
        IPPROTO_TCP => s.kind.is_tcp(),
        _ => true,
    }
}

/// `setsockopt`.
pub fn setsockopt(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let level = ctx.arg_i32(1);
    let name = ctx.arg_i32(2);
    let val = ctx.arg(3);
    let len = ctx.arg_i32(4);
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let len = len as usize;
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    // 2. A device-event socket's memberships are the sentry's.
    if s.kind.uevent
        && level == SOL_NETLINK
        && (name == NETLINK_ADD_MEMBERSHIP || name == NETLINK_DROP_MEMBERSHIP)
    {
        let v = read_mem(ctx, val, len.min(4))?;
        let group = netlink::check_uevent_group(&v)?;
        let mut st = s.state.lock();
        if name == NETLINK_ADD_MEMBERSHIP {
            st.uevent_groups |= 1 << (group - 1);
        } else {
            st.uevent_groups &= !(1 << (group - 1));
        }
        return Ok(0);
    }
    // 3. The options that need CAP_NET_ADMIN.
    if NEEDS_ADMIN.contains(&(level, name)) {
        return admin_option(ctx, &s, level, name, val, len);
    }
    // 4. A route socket's membership.
    if s.kind.is_netlink()
        && !s.kind.uevent
        && level == SOL_NETLINK
        && name == NETLINK_ADD_MEMBERSHIP
    {
        let v = read_mem(ctx, val, len.min(4))?;
        let group = match netlink::check_route_group(&v) {
            Err(e) if e == Errno::EPERM => return Err(ctx.refuse(RefusalKind::RouteGroup, e)),
            r => r?,
        };
        host.net_setsockopt(raw, level, name, &group.to_le_bytes())?;
        return Ok(0);
    }
    // 5. TCP_ULP.
    if level == IPPROTO_TCP && name == TCP_ULP && s.kind.is_tcp() {
        return Err(Errno::ENOENT);
    }
    // 6. Socket filters.
    if level == SOL_SOCKET && (name == SO_ATTACH_FILTER || name == SO_ATTACH_REUSEPORT_CBPF) {
        if name == SO_ATTACH_REUSEPORT_CBPF && s.kind.uevent {
            return Err(ctx.refuse(RefusalKind::ReuseportFilter, Errno::ENOPROTOOPT));
        }
        if name == SO_ATTACH_FILTER && !s.kind.uevent {
            let e = if s.kind.is_tcp() {
                Errno::EPERM
            } else {
                Errno::ENOPROTOOPT
            };
            return Err(ctx.refuse(RefusalKind::SocketFilter, e));
        }
        if len < 16 {
            return Err(Errno::EINVAL);
        }
        let prog = read_mem(ctx, val, 16)?;
        let count = u16::from_le_bytes([prog[0], prog[1]]) as usize;
        if !(1..=4096).contains(&count) {
            return Err(Errno::EINVAL);
        }
        read_mem(ctx, u64_at(&prog, 8), count * 8)?;
        if s.kind.uevent {
            s.state.lock().uevent_filter = true;
            return Ok(0);
        }
        // A reuseport filter is taken and has no effect: the guest keeps its own spread.
        ctx.no_effect(RefusalKind::ReuseportFilter);
        return Ok(0);
    }
    // 7. A device-event socket's detach.
    if s.kind.uevent && level == SOL_SOCKET && name == SO_DETACH_FILTER {
        if len < 4 {
            return Err(Errno::EINVAL);
        }
        let mut st = s.state.lock();
        return if std::mem::take(&mut st.uevent_filter) {
            Ok(0)
        } else {
            Err(Errno::ENOENT)
        };
    }
    // 8. Off the table.
    let Some(size) = options::size_of(level, name).filter(|_| level_applies(&s, level)) else {
        return Err(off_table(&s, level));
    };
    // 9. The bytes, cut to the option's size, go to the guest.
    let n = len.min(size);
    let mut small = [0u8; 64];
    let mut large = Vec::new();
    let v: &mut [u8] = if n <= small.len() {
        &mut small[..n]
    } else {
        large.resize(n, 0);
        &mut large
    };
    read_into(ctx, val, v)?;
    let v: &[u8] = v;
    if level == SOL_SOCKET && (name == SO_RCVTIMEO || name == SO_SNDTIMEO) {
        let t = parse_timeout(v)?;
        host.net_setsockopt(raw, level, name, v)?;
        let mut st = s.state.lock();
        if name == SO_RCVTIMEO {
            st.rcvtimeo = t;
        } else {
            st.sndtimeo = t;
        }
        return Ok(0);
    }
    host.net_setsockopt(raw, level, name, v)?;
    if level == SOL_SOCKET
        && name == SO_PASSCRED
        && let Some(h) = &s.half
    {
        let on = v.len() >= 4 && i32::from_le_bytes([v[0], v[1], v[2], v[3]]) != 0;
        h.set_passcred(on, &ctx.kernel.net.passcred_ends);
    }
    Ok(0)
}

/// `SO_RCVTIMEO` and `SO_SNDTIMEO`: fewer than 16 bytes `EINVAL`; microseconds outside 0 to
/// 999,999 `EDOM`; `{0, 0}` none; a negative second count expires at once.
pub fn parse_timeout(v: &[u8]) -> SysResult<Option<Timeout>> {
    if v.len() < 16 {
        return Err(Errno::EINVAL);
    }
    let sec = u64_at(v, 0) as i64;
    let usec = u64_at(v, 8) as i64;
    if !(0..1_000_000).contains(&usec) {
        return Err(Errno::EDOM);
    }
    if sec < 0 {
        return Ok(Some(Timeout::Now));
    }
    if sec == 0 && usec == 0 {
        return Ok(None);
    }
    Ok(Some(Timeout::After(
        (sec as u64)
            .saturating_mul(1_000_000_000)
            .saturating_add(usec as u64 * 1000),
    )))
}

/// An option that needs `CAP_NET_ADMIN`: `EPERM` after the checks the kernel makes first.
fn admin_option(
    ctx: &ThreadContext,
    s: &Socket,
    level: i32,
    name: i32,
    val: u64,
    len: usize,
) -> SysResult<u64> {
    match level {
        SOL_SOCKET => {
            if len < 4 {
                return Err(Errno::EINVAL);
            }
            let v = read_mem(ctx, val, 4)?;
            if name == SO_PREFER_BUSY_POLL && v == [0; 4] {
                return Ok(0);
            }
            Err(Errno::EPERM)
        }
        IPPROTO_TCP => {
            if !s.kind.is_tcp() {
                return Err(off_table(s, level));
            }
            if len < 4 {
                return Err(Errno::EINVAL);
            }
            read_mem(ctx, val, 4)?;
            Err(Errno::EPERM)
        }
        IPPROTO_IPV6 if name == 54 || name == 59 => {
            if s.kind.family != AF_INET6 {
                return Err(off_table(s, level));
            }
            if len != 0 && (len < 2 || !len.is_multiple_of(8) || len > 8 * 255) {
                return Err(Errno::EINVAL);
            }
            Err(Errno::EPERM)
        }
        _ => {
            if !level_applies(s, level) {
                return Err(off_table(s, level));
            }
            Err(Errno::EPERM)
        }
    }
}

/// `getsockopt`.
pub fn getsockopt(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let level = ctx.arg_i32(1);
    let name = ctx.arg_i32(2);
    let val = ctx.arg(3);
    let len_ptr = ctx.arg(4);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let len = read_i32(ctx, len_ptr)?;
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let len = len as usize;
    // 2. SO_PEERCRED: the sentry's record.
    if level == SOL_SOCKET && name == SO_PEERCRED {
        let cred = peercred(ctx, &s);
        let n = len.min(12);
        land_mem(ctx, val, &cred[..n])?;
        land_mem(ctx, len_ptr, &(n as i32).to_le_bytes())?;
        return Ok(0);
    }
    // 3. A device-event socket's protocol and memberships.
    if s.kind.uevent && level == SOL_SOCKET && name == SO_PROTOCOL {
        let v = NETLINK_KOBJECT_UEVENT.to_le_bytes();
        let n = len.min(4);
        land_mem(ctx, val, &v[..n])?;
        land_mem(ctx, len_ptr, &(n as i32).to_le_bytes())?;
        return Ok(0);
    }
    if s.kind.uevent && level == SOL_NETLINK && name == NETLINK_LIST_MEMBERSHIPS {
        let groups = s.state.lock().uevent_groups;
        let need: i32 = if groups == 0 { 0 } else { 4 };
        if need > 0 && len >= 4 {
            land_mem(ctx, val, &groups.to_le_bytes())?;
        }
        land_mem(ctx, len_ptr, &need.to_le_bytes())?;
        return Ok(0);
    }
    // 4. Off the table.
    let Some(size) = options::size_of(level, name).filter(|_| level_applies(&s, level)) else {
        return Err(off_table_read(&s, level));
    };
    // 5. The guest, with a buffer of min(size, length).
    let mut buf = vec![0u8; size.min(len)];
    let answered = ctx.host().net_getsockopt(raw, level, name, &mut buf)?;
    let wrote = answered.min(buf.len());
    let wrote = if level == SOL_NETLINK && name == NETLINK_LIST_MEMBERSHIPS {
        wrote & !3
    } else {
        wrote
    };
    land_mem(ctx, val, &buf[..wrote])?;
    land_mem(ctx, len_ptr, &(answered as i32).to_le_bytes())?;
    Ok(0)
}

/// `SO_PEERCRED`: the recorded peer as the reader sees it, `{0, -1, -1}` with no peer.
fn peercred(ctx: &ThreadContext, s: &Socket) -> [u8; 12] {
    let mut out = [0u8; 12];
    let peer = s.half.as_ref().and_then(|h| h.peer());
    match peer {
        Some(id) => {
            let pid = if id.pid == 1 {
                0
            } else {
                ctx.process.pidns().local_id(id.pid).unwrap_or(0)
            };
            let (uid, gid) = crate::proc::userns::ids_for(&ctx.thread, id.uid, id.gid);
            out[..4].copy_from_slice(&pid.to_le_bytes());
            out[4..8].copy_from_slice(&uid.to_le_bytes());
            out[8..].copy_from_slice(&gid.to_le_bytes());
        }
        None => {
            out[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
            out[8..].copy_from_slice(&u32::MAX.to_le_bytes());
        }
    }
    out
}

// ---- shutdown.

/// `shutdown`: a datagram socket shut for reading marks itself before the guest call, and
/// unmarks on a guest error other than `ENOTCONN`.
pub fn shutdown(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let how = ctx.arg_i32(1);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let mark = s.kind.ty == SOCK_DGRAM && (how == SHUT_RD || how == SHUT_RDWR);
    let was = mark && s.shut_read.swap(true, Ordering::AcqRel);
    match ctx.host().net_shutdown(raw, how) {
        Err(e) if mark && e != Errno::ENOTCONN => {
            s.shut_read.store(was, Ordering::Release);
            Err(e)
        }
        r => r.map(|()| 0),
    }
}

// ---- Send.

/// One message to send, read from the application.
struct Outgoing {
    name: Option<Vec<u8>>,
    /// The ranges, each (address, length).
    iov: Ranges,
    total: u64,
    control: Vec<u8>,
    /// Bytes the sentry already holds (a transfer from another file), in place of the ranges.
    bytes: Option<Vec<u8>>,
}

impl Outgoing {
    /// At most `max` bytes of the message from byte `skip` on.
    fn piece(&self, ctx: &ThreadContext, skip: u64, max: u64) -> SysResult<Vec<u8>> {
        let max = max.min(self.total.saturating_sub(skip));
        if let Some(b) = &self.bytes {
            let from = (skip as usize).min(b.len());
            let to = (from + max as usize).min(b.len());
            return Ok(b[from..to].to_vec());
        }
        gather_window(ctx, &self.iov, skip, max)
    }
}

/// Reads and checks an array of ranges: more than 1,024 `EMSGSIZE`; a negative length `EINVAL`;
/// a segment outside the user half `EFAULT`; the total stops at `2^31 - 4,096`.
fn read_iov(ctx: &ThreadContext, addr: u64, count: u64) -> SysResult<(Ranges, u64)> {
    if count > MAX_IOV as u64 {
        return Err(Errno::EMSGSIZE);
    }
    let n = count as usize * 16;
    // A few ranges are read on the stack.
    let mut small = [0u8; 64];
    let mut large = Vec::new();
    let raw: &mut [u8] = if n <= small.len() {
        &mut small[..n]
    } else {
        large.resize(n, 0);
        &mut large
    };
    read_into(ctx, addr, raw)?;
    let mut out = if count == 1 {
        Ranges::One([(0, 0)])
    } else {
        Ranges::Many(Vec::with_capacity(count as usize))
    };
    let mut total: u64 = 0;
    for (i, c) in raw.chunks_exact(16).enumerate() {
        let base = u64_at(c, 0);
        let len = u64_at(c, 8);
        if (len as i64) < 0 {
            return Err(Errno::EINVAL);
        }
        if base.checked_add(len).is_none_or(|e| e > USER_TOP) {
            return Err(Errno::EFAULT);
        }
        let take = len.min(MAX_RW_COUNT - total);
        total += take;
        match &mut out {
            Ranges::One(one) if i == 0 => one[0] = (base, take),
            Ranges::Many(many) => many.push((base, take)),
            Ranges::One(_) => {}
        }
    }
    Ok((out, total))
}

/// The ranges from byte `skip` on: at most `max` bytes and `IO_MAX_RANGES` ranges, empty pieces
/// left out; one range is held in place.
fn window_of(iov: &[(u64, u64)], mut skip: u64, max: u64) -> Ranges {
    let mut out = Ranges::One([(0, 0)]);
    let mut count = 0usize;
    let mut left = max;
    for &(base, len) in iov {
        if left == 0 || count >= IO_MAX_RANGES {
            break;
        }
        if skip >= len {
            skip -= len;
            continue;
        }
        let take = (len - skip).min(left);
        let piece = (base + skip, take);
        skip = 0;
        left -= take;
        match &mut out {
            Ranges::One(one) if count == 0 => one[0] = piece,
            Ranges::One(one) => out = Ranges::Many(vec![one[0], piece]),
            Ranges::Many(many) => many.push(piece),
        }
        count += 1;
    }
    if count == 0 {
        return Ranges::default();
    }
    out
}

/// Reads a message header: the name (a negative length with a name `EINVAL`, past 128 cut), the
/// ranges and the control.
fn read_header(ctx: &ThreadContext, hdr: u64, send: bool) -> SysResult<(Outgoing, [u8; 56])> {
    let mut h = [0u8; 56];
    read_into(ctx, hdr, &mut h)?;
    let name_ptr = u64_at(&h, 0);
    let namelen = i32::from_le_bytes([h[8], h[9], h[10], h[11]]);
    if name_ptr != 0 && namelen < 0 {
        return Err(Errno::EINVAL);
    }
    let namelen = (namelen.max(0) as usize).min(MAX_ADDR);
    let (iov, total) = read_iov(ctx, u64_at(&h, 16), u64_at(&h, 24))?;
    let control_ptr = u64_at(&h, 32);
    let controllen = u64_at(&h, 40);
    let control = if send {
        if controllen > MAX_CONTROL as u64 {
            return Err(Errno::ENOBUFS);
        }
        if control_ptr == 0 {
            Vec::new()
        } else {
            read_mem(ctx, control_ptr, controllen as usize)?
        }
    } else {
        Vec::new()
    };
    let name = if send && name_ptr != 0 {
        Some(read_mem(ctx, name_ptr, namelen)?)
    } else {
        None
    };
    Ok((
        Outgoing {
            name,
            iov,
            total,
            control,
            bytes: None,
        },
        h,
    ))
}

/// At most `max` bytes of the ranges from byte `skip` on, read in one copy.
fn gather_window(
    ctx: &ThreadContext,
    iov: &[(u64, u64)],
    mut skip: u64,
    max: u64,
) -> SysResult<Vec<u8>> {
    let mut data = Vec::with_capacity(max as usize);
    for &(base, len) in iov {
        if data.len() as u64 >= max {
            break;
        }
        if skip >= len {
            skip -= len;
            continue;
        }
        let take = (len - skip).min(max - data.len() as u64);
        data.extend_from_slice(&read_mem(ctx, base + skip, take as usize)?);
        skip = 0;
    }
    Ok(data)
}

/// A send's piece of a byte stream: at most 1 MiB.
pub const SEND_PIECE: u64 = 1 << 20;

/// The answer of a send whose bytes fault before any went: the guest checks the length of an
/// ICMP echo or an IPv4 UDP datagram before it reads them (above 65,535 bytes `EMSGSIZE`, an echo
/// below 8 bytes `EINVAL`); any other `EFAULT`.
fn fault_answer(s: &Socket, total: u64) -> Errno {
    let dgram = s.kind.ty == SOCK_DGRAM && s.kind.is_ip();
    let icmp = dgram && (s.kind.protocol == IPPROTO_ICMP || s.kind.protocol == IPPROTO_ICMPV6);
    let udp4 = dgram && !icmp && s.kind.family == AF_INET;
    if (icmp || udp4) && total > 65_535 {
        Errno::EMSGSIZE
    } else if icmp && total < 8 {
        Errno::EINVAL
    } else {
        Errno::EFAULT
    }
}

/// Whether a write of `total` bytes to `file` is an ICMP echo or an IPv4 UDP datagram longer than
/// the guest takes (`EMSGSIZE` before any byte is read).
pub fn write_too_long(file: &OpenFile, total: u64) -> bool {
    socket_of(file).is_some_and(|s| too_long(s, total))
}

fn too_long(s: &Socket, total: u64) -> bool {
    total > 65_535 && fault_answer(s, total) == Errno::EMSGSIZE
}

/// The named credentials' checks: unmapped IDs `EINVAL`; another PID needs `CAP_SYS_ADMIN`; a uid
/// other than the real, effective or saved needs `CAP_SETUID`, a gid `CAP_SETGID` (`EPERM`);
/// then another PID that names no process `ESRCH`.
fn check_creds(ctx: &ThreadContext, (pid, uid, gid): (i32, u32, u32)) -> SysResult<Identity> {
    if uid == u32::MAX || gid == u32::MAX {
        return Err(Errno::EINVAL);
    }
    let c = ctx.creds();
    // The IDs name users of the sender's user namespace.
    let uid = crate::task::userns::to_kernel_uid(&c.userns, uid).ok_or(Errno::EINVAL)?;
    let gid = crate::task::userns::to_kernel_gid(&c.userns, gid).ok_or(Errno::EINVAL)?;
    let own = ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0);
    if pid != own && !c.capable_over(&ctx.process.pidns().owner(), CAP_SYS_ADMIN) {
        return Err(Errno::EPERM);
    }
    if uid != c.ruid && uid != c.euid && uid != c.suid && !c.has_own(CAP_SETUID) {
        return Err(Errno::EPERM);
    }
    if gid != c.rgid && gid != c.egid && gid != c.sgid && !c.has_own(CAP_SETGID) {
        return Err(Errno::EPERM);
    }
    let global = if pid == own {
        ctx.process.id()
    } else {
        let g = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
        if ctx.kernel.table.lock().process(g).is_none() {
            return Err(Errno::ESRCH);
        }
        g
    };
    Ok(Identity {
        pid: global,
        uid,
        gid,
    })
}

/// The Unix half a send reaches in the sentry: the address's listener with a live half, or the
/// socket's paired half.
fn destination(ctx: &ThreadContext, s: &Socket, key: Option<&ListenKey>) -> Option<Arc<UnixHalf>> {
    if let Some(k) = key {
        return ctx
            .kernel
            .net
            .listeners
            .find(k)
            .and_then(|l| l.half.upgrade());
    }
    s.half.as_ref().and_then(|h| h.paired())
}

/// Turns the tenant's descriptors into real ones: a file token for a peer in the sentry, else
/// the real descriptor, whose description a process outside the sentry may then share (the file
/// is marked so). Answers the real descriptors and the tokens made, to take back if the send does
/// not go through.
fn carry_rights(
    ctx: &mut ThreadContext,
    rights: &[i32],
    to: Option<&Arc<UnixHalf>>,
) -> SysResult<(Vec<HostFd>, Vec<Key>)> {
    if rights.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let files: Vec<Arc<OpenFile>> = rights
        .iter()
        .map(|&fd| fds::file(ctx, fd))
        .collect::<SysResult<_>>()?;
    let host = Arc::clone(ctx.host());
    let mut out = Vec::with_capacity(files.len());
    let mut made = Vec::new();
    let Some(queue) = to else {
        for f in &files {
            out.push(f.real.clone().ok_or(Errno::EBADF)?);
        }
        for f in &files {
            f.share_out();
        }
        return Ok((out, made));
    };
    let creds = ctx.creds();
    let unlimited = creds.has(CAP_SYS_RESOURCE) || creds.has(CAP_SYS_ADMIN);
    let limit = ctx.process.state.lock().rlimits.get(RLIMIT_NOFILE).soft;
    for f in files {
        let over = |n: u64| !unlimited && n > limit;
        let need_look = ctx.kernel.net.look.load(Ordering::Acquire)
            || over(ctx.kernel.net.flight.lock().count(creds.ruid));
        if need_look {
            super::look(&ctx.kernel);
        }
        if over(ctx.kernel.net.flight.lock().count(creds.ruid)) {
            take_tokens(ctx, &made);
            return Err(Errno::ETOOMANYREFS);
        }
        let (r, w) = match host.pipe2(false) {
            Ok(p) => p,
            Err(e) => {
                take_tokens(ctx, &made);
                return Err(e);
            }
        };
        let (r, w) = (
            HostFd::new(r, Arc::clone(&host)),
            HostFd::new(w, Arc::clone(&host)),
        );
        let key = match host.net_file_key(w.raw()) {
            Ok(k) => k,
            Err(e) => {
                take_tokens(ctx, &made);
                return Err(e);
            }
        };
        ctx.kernel.net.flight.lock().add(
            key,
            FileToken {
                file: f,
                read_end: r,
                uid: creds.ruid,
                queue: Arc::downgrade(queue),
            },
        );
        made.push(key);
        out.push(w);
    }
    Ok((out, made))
}

fn take_tokens(ctx: &ThreadContext, keys: &[Key]) {
    let taken: Vec<FileToken> = {
        let mut flight = ctx.kernel.net.flight.lock();
        keys.iter().filter_map(|k| flight.take(*k)).collect()
    };
    drop(taken);
}

/// Sends one message: answers the bytes that went. A byte stream goes in pieces of at most
/// 1 MiB read from the process's pages, the address and the control with the first; any other
/// message goes in one copy of at most 8 MiB (`sendto` cuts a longer one there, the other sends
/// answer `EMSGSIZE`).
fn send_one(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    raw: i32,
    out: Outgoing,
    flags: i32,
    is_sendto: bool,
) -> SysResult<u64> {
    if flags & !SEND_FLAGS != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let s = sock(ctx, file, raw);
    if s.kind.family == AF_UNIX && flags & MSG_OOB != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    // The address.
    let mut key = None;
    let mut _held = None;
    let name = match (&out.name, s.kind.family) {
        (None, _) => None,
        (Some(n), AF_UNIX) if is_sendto && s.kind.is_unix_connected() => {
            Some(n.get(..2.min(n.len())).unwrap_or(&[]).to_vec())
        }
        (Some(n), AF_UNIX) => {
            let (guest, k, held) = unix_target(ctx, &s, n)?;
            key = k;
            _held = held;
            Some(guest)
        }
        (Some(n), _) => Some(n.clone()),
    };
    let control = cmsg::parse_send(&out.control)?;
    // A device-event socket drops every send.
    if s.kind.uevent {
        if let Some(n) = &out.name {
            netlink::check_uevent_dest(n)?;
        }
        return Ok(out.total);
    }
    let stream = s.kind.is_unix_stream() || s.kind.is_tcp();
    let mut total = out.total;
    if !stream && total > MAX_COPY as u64 {
        if !is_sendto || s.kind.is_netlink() {
            return Err(Errno::EMSGSIZE);
        }
        total = MAX_COPY as u64;
    }
    let netlink = s.kind.is_netlink();
    // A send the space can make from the application's pages copies nothing in.
    let direct = out.bytes.is_none()
        && !netlink
        && total <= IO_MAX_BYTES
        && out.iov.iter().filter(|r| r.1 > 0).count() <= IO_MAX_RANGES;
    let first_len = if stream { total.min(SEND_PIECE) } else { total };
    let mut piece = if direct {
        Vec::new()
    } else {
        match out.piece(ctx, 0, first_len) {
            Ok(p) => p,
            Err(e) if e == Errno::EFAULT => return Err(fault_answer(&s, total)),
            Err(e) => return Err(e),
        }
    };
    if netlink {
        return send_netlink(ctx, &s, raw, name.as_deref(), &piece, flags);
    }
    // The receiving half matters only to rights, named credentials and a receiver's
    // `SO_PASSCRED`.
    let to = if s.kind.family == AF_UNIX
        && s.made
        && (!control.rights.is_empty()
            || control.creds.is_some()
            || ctx.kernel.net.passcred_ends.load(Ordering::Acquire) > 0)
    {
        destination(ctx, &s, key.as_ref())
    } else {
        None
    };
    let (control_bytes, _held_rights, tokens) = build_control(ctx, &s, &control, to.as_ref())?;
    // A stream part with a credential token records its length at the receiving end, in the
    // stream's order: the record goes first, and its length when the send ends.
    let token_sent = s.kind.family == AF_UNIX
        && (control.creds.is_some()
            || (ctx.kernel.net.passcred_ends.load(Ordering::Acquire) > 0
                && to
                    .as_ref()
                    .is_some_and(|h| h.passcred.load(Ordering::Acquire))));
    let token_part = match (&to, stream, token_sent) {
        (Some(h), true, true) => {
            let len = Arc::new(AtomicU64::new(0));
            h.token_parts.lock().push_back(Arc::clone(&len));
            Some((Arc::clone(h), len))
        }
        _ => None,
    };
    let blocking = !nonblocking(file) && flags & MSG_DONTWAIT == 0;
    let guest_flags = (flags & !(MSG_NOSIGNAL | MSG_DONTWAIT)) | MSG_DONTWAIT | MSG_NOSIGNAL;
    let mut ready = ReadyWait::of_socket(POLLOUT);
    let mut sent = 0u64;
    let mut at = 0usize;
    // The error of the send the enter already made answers the first send: a socket reports a
    // connection error once.
    let mut standing = ctx.carry.standing_error.take();
    let result = loop {
        let name_now = if sent == 0 { name.as_deref() } else { None };
        let control_now: &[u8] = if sent == 0 { &control_bytes } else { &[] };
        let answer = if let Some(e) = standing.take() {
            Err(e)
        } else if direct {
            let window = window_of(&out.iov, sent, total - sent);
            let by_space = ctx.space.net_send(
                raw,
                &window,
                name_now.unwrap_or(&[]),
                control_now,
                guest_flags,
            );
            match by_space {
                Some(r) => r.map(|n| n as usize),
                // The space has no such request: copy the piece in.
                None => match out.piece(ctx, sent, total - sent) {
                    Ok(p) => {
                        let msg = OutMsg {
                            name: name_now,
                            data: &p,
                            control: control_now,
                            flags: guest_flags,
                        };
                        ctx.host().net_sendmsg(raw, &msg)
                    }
                    Err(e) if e == Errno::EFAULT && sent == 0 => Err(fault_answer(&s, total)),
                    Err(e) => Err(e),
                },
            }
        } else {
            let msg = OutMsg {
                name: name_now,
                data: &piece[at..],
                control: control_now,
                flags: guest_flags,
            };
            ctx.host().net_sendmsg(raw, &msg)
        };
        match answer {
            Ok(n) => {
                sent += n as u64;
                at += n;
                if sent >= total || !stream || !blocking || n == 0 {
                    break Ok(());
                }
                // A send that moved bytes looks at its socket before it goes on: its error stays
                // for the next call.
                if reports_error(ctx, Some(&s), raw) {
                    break Ok(());
                }
                if crate::io::rw::fatal_pending(ctx) {
                    break Ok(());
                }
                // A Unix stream counts its timeout for each part, TCP for the call.
                if s.kind.is_unix_stream() {
                    ready.restart();
                }
                if !direct && at >= piece.len() {
                    match out.piece(ctx, sent, SEND_PIECE) {
                        Ok(p) if !p.is_empty() => {
                            piece = p;
                            at = 0;
                        }
                        Ok(_) => break Ok(()),
                        Err(e) => break Err(e),
                    }
                }
            }
            // `EINPROGRESS` is a Fast Open connect that has not finished.
            Err(e) if (e == Errno::EAGAIN || e == Errno::EINPROGRESS) && blocking => {
                if let Err(w) = ready.wait(ctx, raw, || s.sndtimeo()) {
                    break Err(w);
                }
                // A send that moved bytes and then waited for room looks again: an error that
                // came in the wait (a reset) stays for the next call.
                if sent > 0 && reports_error(ctx, Some(&s), raw) {
                    break Ok(());
                }
            }
            // The guest reads the pages before it checks the length: the sentry answers the
            // length check first, as with its own copy.
            Err(e) if e == Errno::EFAULT && sent == 0 => break Err(fault_answer(&s, total)),
            Err(e) => break Err(e),
        }
    };
    if let Some((h, len)) = token_part {
        if sent > 0 {
            len.store(sent, Ordering::Release);
        } else {
            // Nothing went: the part is no part.
            h.token_parts.lock().retain(|p| !Arc::ptr_eq(p, &len));
        }
    }
    match result {
        Ok(()) => Ok(sent),
        Err(_) if sent > 0 => Ok(sent),
        Err(e) => {
            take_tokens(ctx, &tokens);
            if e == Errno::EPIPE && flags & MSG_NOSIGNAL == 0 {
                raise_sigpipe(ctx);
            }
            Err(e)
        }
    }
}

type GuestControl = (Vec<u8>, Vec<HostFd>, Vec<Key>);

/// The control the guest takes: the listed messages as given, every descriptor in one
/// `SCM_RIGHTS` message, and a credential token last where the send names credentials or its end
/// has `SO_PASSCRED`. Credentials never reach the guest.
fn build_control(
    ctx: &mut ThreadContext,
    s: &Socket,
    control: &SendControl,
    to: Option<&Arc<UnixHalf>>,
) -> SysResult<GuestControl> {
    let named = match control.creds {
        Some(c) => Some(check_creds(ctx, c)?),
        None => None,
    };
    let (mut real, tokens) = carry_rights(ctx, &control.rights, to)?;
    let wants_token = s.kind.family == AF_UNIX
        && (named.is_some()
            || (ctx.kernel.net.passcred_ends.load(Ordering::Acquire) > 0
                && to.is_some_and(|h| h.passcred.load(Ordering::Acquire))));
    if wants_token {
        let id = named.unwrap_or_else(|| sender_identity(ctx));
        let host = Arc::clone(ctx.host());
        match ctx.kernel.net.creds.lock().token(&host, id) {
            Ok(t) => real.push(t),
            Err(e) => {
                take_tokens(ctx, &tokens);
                return Err(e);
            }
        }
    }
    let mut out = Vec::new();
    for (l, t, d) in &control.other {
        cmsg::push(&mut out, *l, *t, d);
    }
    if !real.is_empty() {
        let fds: Vec<u8> = real.iter().flat_map(|f| f.raw().to_le_bytes()).collect();
        cmsg::push(&mut out, SOL_SOCKET, SCM_RIGHTS, &fds);
    }
    Ok((out, real, tokens))
}

/// A send to a route socket: copied and written anew.
fn send_netlink(
    ctx: &mut ThreadContext,
    s: &Socket,
    raw: i32,
    name: Option<&[u8]>,
    data: &[u8],
    flags: i32,
) -> SysResult<u64> {
    let host = Arc::clone(ctx.host());
    if data.len() > netlink::SMALL_SEND {
        let mut v = [0u8; 4];
        host.net_getsockopt(raw, SOL_SOCKET, SO_SNDBUF, &mut v)?;
        let sndbuf = i32::from_le_bytes(v).max(0) as usize;
        if data.len() > sndbuf.saturating_sub(32) {
            return Err(Errno::EMSGSIZE);
        }
    }
    ensure_port(ctx, s, raw)?;
    let bytes = match s
        .ns
        .is_made()
        .then(|| netlink::loopback_noop(data))
        .flatten()
    {
        Some(noop) => noop,
        None => {
            let r = netlink::rewrite(data);
            if r.reads_refused > 0 {
                let _ = ctx.refuse(RefusalKind::RouteRead, Errno::EOPNOTSUPP);
            }
            if r.changes_refused > 0 {
                let _ = ctx.refuse(RefusalKind::RouteChange, Errno::EPERM);
            }
            r.bytes
        }
    };
    let msg = OutMsg {
        name,
        data: &bytes,
        control: &[],
        flags: (flags & !MSG_NOSIGNAL) | MSG_DONTWAIT | MSG_NOSIGNAL,
    };
    host.net_sendmsg(raw, &msg)?;
    Ok(data.len() as u64)
}

/// `sendto`: the buffer's range (`EFAULT`), the descriptor, then the address.
pub fn sendto(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let buf = ctx.arg(1);
    let len = ctx.arg(2).min(MAX_RW_COUNT);
    let flags = ctx.arg_i32(3);
    let addr_ptr = ctx.arg(4);
    let addr_len = ctx.arg_i32(5);
    if buf.checked_add(len).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    let (file, raw) = lookup(ctx, fd)?;
    // A send with no address whose bytes the sentry need not see is the guest's, at the enter.
    if addr_ptr == 0
        && let Some(guest_flags) = sendto_is_guests(&file, len, flags)
        && crate::io::carry::sendto(ctx, &file, buf, len, guest_flags)
    {
        return Ok(0);
    }
    let name = if addr_ptr == 0 {
        None
    } else {
        Some(read_addr(ctx, addr_ptr, i64::from(addr_len))?)
    };
    let out = Outgoing {
        name,
        iov: Ranges::One([(buf, len)]),
        total: len,
        control: Vec::new(),
        bytes: None,
    };
    send_one(ctx, &file, raw, out, flags, true)
}

/// `sendmsg`.
pub fn sendmsg(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let hdr = ctx.arg(1);
    let flags = ctx.arg_i32(2);
    if flags & MSG_CMSG_COMPAT != 0 {
        return Err(Errno::EINVAL);
    }
    let (file, raw) = lookup(ctx, fd)?;
    let (out, _) = read_header(ctx, hdr, true)?;
    send_one(ctx, &file, raw, out, flags, false)
}

/// `sendmmsg`: one message at a time; an error after the first answers the count.
pub fn sendmmsg(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let vec = ctx.arg(1);
    let count = ctx.arg_u32(2).min(MAX_MMSG);
    let flags = ctx.arg_i32(3);
    if flags & MSG_CMSG_COMPAT != 0 {
        return Err(Errno::EINVAL);
    }
    let (file, raw) = lookup(ctx, fd)?;
    let mut done = 0u64;
    for i in 0..u64::from(count) {
        let hdr = vec + i * 64;
        let r = read_header(ctx, hdr, true)
            .and_then(|(out, _)| send_one(ctx, &file, raw, out, flags, false))
            .and_then(|n| write_mem(ctx, hdr + 56, &(n as u32).to_le_bytes()));
        match r {
            Ok(()) => done += 1,
            Err(e) if done == 0 => return Err(e),
            Err(_) => break,
        }
    }
    Ok(done)
}

// ---- Writes.

/// Whether a `write` to this socket must go through the sentry's send: a netlink socket (every
/// send is written anew; a device-event socket drops it), or a Unix socket whose end or peer has
/// `SO_PASSCRED` (the send carries a credential token).
pub fn write_needs_send(file: &OpenFile) -> bool {
    socket_of(file).is_some_and(needs_send)
}

fn needs_send(s: &Socket) -> bool {
    if s.kind.is_netlink() {
        return true;
    }
    s.half
        .as_ref()
        .is_some_and(|h| h.passcred.load(Ordering::Acquire) || h.paired_passcred())
}

/// Whether a write (or a read) of `total` bytes in `ranges` vectors must go as one message
/// through the sentry's copy: a socket that is no byte stream, past what one request of the guest
/// moves, so the message is neither split nor cut.
pub fn write_is_one_message(file: &OpenFile, total: u64, ranges: usize) -> bool {
    socket_of(file).is_some_and(|s| one_message(s, total, ranges))
}

fn one_message(s: &Socket, total: u64, ranges: usize) -> bool {
    let stream = s.kind.is_unix_stream() || s.kind.is_tcp();
    !stream && (total > IO_MAX_BYTES || ranges > IO_MAX_RANGES)
}

/// Whether a blocking `write` to this socket may go to the guest as a `sendto`: a socket whose
/// bytes the sentry need not see, within what the guest takes, as one request, and whose write
/// ends no record. One lookup answers the four looks.
pub fn blocking_write_goes_as_send(file: &OpenFile, total: u64) -> bool {
    socket_of(file).is_some_and(|s| {
        !needs_send(s) && !too_long(s, total) && !one_message(s, total, 1) && as_write(s)
    })
}

/// Whether a write of `total` bytes in `ranges` vectors is the guest's as it is: no socket of the
/// sentry's, or one the sentry need not see, within what the guest takes in one request.
pub fn write_is_guests(file: &OpenFile, total: u64, ranges: usize) -> bool {
    socket_of(file)
        .is_none_or(|s| !needs_send(s) && !too_long(s, total) && !one_message(s, total, ranges))
}

/// Whether a socket's blocking `write` may go as a `sendto`: every socket but a Unix socket that
/// is no byte stream, whose `write` ends a record.
pub fn sends_as_write(file: &OpenFile) -> bool {
    socket_of(file).is_some_and(as_write)
}

fn as_write(s: &Socket) -> bool {
    s.kind.family != AF_UNIX || s.kind.is_unix_stream()
}

/// Whether a socket's read is the guest's as it is: every socket of the sentry's but a datagram
/// socket shut for reading, whose blocking wait the sentry ends with 0.
pub fn read_is_guests(file: &OpenFile) -> bool {
    socket_of(file)
        .is_some_and(|s| !(s.kind.ty == SOCK_DGRAM && s.shut_read.load(Ordering::Acquire)))
}

/// The flags a `sendto` of `total` bytes with no address goes to the guest with at the enter, or
/// `None` where the sentry serves it: no bytes; a flag the sentry refuses; out-of-band data on a
/// Unix socket; a device-event socket; a blocking send; a message past the copy; a send the
/// sentry must see; or one past the length the guest takes.
pub fn sendto_is_guests(file: &OpenFile, total: u64, flags: i32) -> Option<u64> {
    let s = socket_of(file)?;
    let blocking = !nonblocking(file) && flags & MSG_DONTWAIT == 0;
    let stream = s.kind.is_unix_stream() || s.kind.is_tcp();
    let refused = total == 0
        || flags & !SEND_FLAGS != 0
        || (s.kind.family == AF_UNIX && flags & MSG_OOB != 0)
        || s.kind.uevent
        || blocking
        || (!stream && total > MAX_COPY as u64)
        || needs_send(s)
        || too_long(s, total);
    (!refused).then_some((flags | MSG_DONTWAIT | MSG_NOSIGNAL) as u32 as u64)
}

/// The flags a `recvfrom` with no address goes to the guest with at the enter, and whether its
/// `EAGAIN` is the application's; `None` where the sentry serves it: a flag but `MSG_DONTWAIT`
/// and `MSG_NOSIGNAL`, a read that is not the guest's, or parts that carry a sender. A waiting
/// receive's `EAGAIN` comes back to wait in the sentry.
pub fn recvfrom_is_guests(file: &OpenFile, flags: i32) -> Option<(u64, bool)> {
    if flags & !(MSG_DONTWAIT | MSG_NOSIGNAL) != 0 {
        return None;
    }
    let s = socket_of(file)?;
    if s.kind.ty == SOCK_DGRAM && s.shut_read.load(Ordering::Acquire) {
        return None;
    }
    if needs_send(s) {
        return None;
    }
    let passes = nonblocking(file) || flags & MSG_DONTWAIT != 0;
    Some((MSG_DONTWAIT as u32 as u64, passes))
}

/// A `write` (`writev` included, with the ranges of the application's pages that hold the bytes)
/// served as a send with no flags.
pub fn write_as_send(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    ranges: Ranges,
) -> SysResult<u64> {
    let raw = file.raw().ok_or(Errno::EBADF)?;
    let total = ranges.iter().map(|r| r.1).sum::<u64>().min(MAX_RW_COUNT);
    let out = Outgoing {
        name: None,
        iov: ranges,
        total,
        control: Vec::new(),
        bytes: None,
    };
    send_one(ctx, file, raw, out, 0, false)
}

/// A `read` (`readv` included) of a message that one request of the guest would cut: a socket
/// that is no byte stream, read into the sentry's buffer of at most 8 MiB and scattered to the
/// ranges.
pub fn read_as_recv(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    ranges: &[(u64, u64)],
    total: u64,
) -> SysResult<u64> {
    let raw = file.raw().ok_or(Errno::EBADF)?;
    let (mut inc, data) = recv_one(ctx, file, raw, total, 0, 0)?;
    inc.drop_files(ctx);
    scatter(ctx, ranges, &data)?;
    Ok(data.len() as u64)
}

/// Bytes the sentry holds (`sendfile` and `splice` into the socket) sent with no flags.
pub fn send_bytes(ctx: &mut ThreadContext, file: &Arc<OpenFile>, data: &[u8]) -> SysResult<u64> {
    let raw = file.raw().ok_or(Errno::EBADF)?;
    let out = Outgoing {
        name: None,
        iov: Ranges::default(),
        total: data.len() as u64,
        control: Vec::new(),
        bytes: Some(data.to_vec()),
    };
    send_one(ctx, file, raw, out, 0, false)
}

// ---- Receive.

/// The numbers a receive installed, each with its file.
type Installed = Vec<(i32, Arc<OpenFile>)>;

/// What a receive took from the guest, its descriptors not yet installed: they are installed
/// only after the data reached the process.
struct Incoming {
    count: usize,
    /// The bytes that landed in the application's pages, before the bytes the sentry holds.
    landed: usize,
    name: Vec<u8>,
    flags: i32,
    /// The message carried credentials: the identity `SCM_CREDENTIALS` shows.
    creds: Option<Option<Identity>>,
    files: Vec<Arc<OpenFile>>,
    other: Vec<(i32, i32, Vec<u8>)>,
}

impl Incoming {
    /// The control the process takes, built within `room` as the kernel cuts it: credentials
    /// first, then the descriptors installed (those beyond the room closed), then the rest.
    /// Answers the control, its flags, and the numbers installed with their files.
    fn control(
        &mut self,
        ctx: &mut ThreadContext,
        room: usize,
        cloexec: bool,
    ) -> (Vec<u8>, i32, Installed) {
        let mut builder = Builder::new(room);
        if let Some(id) = self.creds {
            builder.put(SOL_SOCKET, SCM_CREDENTIALS, &creds_bytes(ctx, id));
        }
        let files = std::mem::take(&mut self.files);
        let installed = install_rights(ctx, files, cloexec, &mut builder);
        for (l, t, d) in &self.other {
            builder.put(*l, *t, d);
        }
        (builder.out, builder.flags, installed)
    }

    /// Closes the message's descriptors (a data buffer that faults): a Unix socket among them
    /// may leave a token to drop.
    fn drop_files(&mut self, ctx: &ThreadContext) {
        if !self.files.is_empty() {
            self.files.clear();
            ctx.kernel.net.look.store(true, Ordering::Release);
        }
    }
}

/// The descriptors a receive carried: the sender a last credential token names, and the open
/// files (a file token's own open file, or a real descriptor that passed the open type check).
fn rights_in(
    ctx: &mut ThreadContext,
    received: &cmsg::Received,
    peek: bool,
) -> SysResult<(Option<Identity>, Vec<Arc<OpenFile>>)> {
    let host = Arc::clone(ctx.host());
    let mut reals: Vec<HostFd> = received
        .rights
        .iter()
        .map(|&fd| HostFd::new(fd, Arc::clone(&host)))
        .collect();
    let mut sender = None;
    if let Some(last) = reals.last()
        && let Ok(key) = host.net_file_key(last.raw())
        && let Some(id) = ctx.kernel.net.creds.lock().sender(key)
    {
        sender = Some(id);
        reals.pop();
    }
    let mut files: Vec<Arc<OpenFile>> = Vec::with_capacity(reals.len());
    let mut refused = None;
    for real in reals {
        let stat = host.net_file_stat(real.raw()).unwrap_or_default();
        let key = (stat.dev, stat.ino);
        let token = if peek {
            ctx.kernel.net.flight.lock().peek(key)
        } else {
            let t = ctx.kernel.net.flight.lock().take(key);
            t.map(|t| Arc::clone(&t.file))
        };
        if let Some(f) = token {
            files.push(f);
            continue;
        }
        if refused.is_some() {
            continue;
        }
        match received_file(ctx, real, stat.mode) {
            Ok(f) => files.push(f),
            Err(e) => refused = Some(e),
        }
    }
    if let Some(e) = refused {
        return Err(e);
    }
    Ok((sender, files))
}

/// Installs the received files that fit the room: the process gets the files installed before a
/// failed install, the rest are closed, and the message is cut. Answers the numbers installed.
fn install_rights(
    ctx: &mut ThreadContext,
    files: Vec<Arc<OpenFile>>,
    cloexec: bool,
    builder: &mut Builder,
) -> Installed {
    let room = builder.rights_room();
    let mut installed = Vec::new();
    let mut cut = files.len() > room;
    for f in files.into_iter().take(room) {
        match fds::install(ctx, Arc::clone(&f), 0, cloexec) {
            Ok(n) => installed.push((n, f)),
            Err(_) => {
                cut = true;
                break;
            }
        }
    }
    let numbers: Vec<i32> = installed.iter().map(|(n, _)| *n).collect();
    builder.put_rights(&numbers, cut);
    if cut {
        ctx.kernel.net.look.store(true, Ordering::Release);
    }
    installed
}

/// Takes back the numbers a receive installed, each while it still holds the file the receive
/// put there.
fn take_back_all(ctx: &mut ThreadContext, installed: &[(i32, Arc<OpenFile>)]) {
    for (n, f) in installed {
        take_back(ctx, *n, f);
    }
}

/// A real descriptor a message carried in: it must pass the open type check (a regular file, a
/// directory, a link, a FIFO or a socket; else `EPERM`); a socket must be a kind `socket` makes
/// (`EPERM`, counted); a socket or FIFO is set non-blocking in the guest. The open file keeps the
/// status its sender opened it with, never `O_NONBLOCK`, and shares its description with that
/// sender outside the sentry.
fn received_file(ctx: &mut ThreadContext, real: HostFd, mode: u32) -> SysResult<Arc<OpenFile>> {
    let host = Arc::clone(ctx.host());
    let kind = match mode & S_IFMT {
        S_IFSOCK => FileKind::Socket,
        S_IFIFO => FileKind::Fifo,
        S_IFREG => FileKind::Regular,
        S_IFDIR => FileKind::Directory,
        S_IFLNK => FileKind::Symlink,
        _ => return Err(Errno::EPERM),
    };
    let status = match host.net_file_status(real.raw()) {
        Ok(fl) => fl & RECEIVED_STATUS,
        Err(_) => O_RDWR,
    };
    let mut object: Option<Arc<dyn crate::fs::fd::FileObject>> = None;
    if kind == FileKind::Socket {
        let opt = |name: i32| {
            let mut v = [0u8; 4];
            host.net_getsockopt(real.raw(), SOL_SOCKET, name, &mut v)
                .map_or(-1, |_| i32::from_le_bytes(v))
        };
        let (family, ty, protocol) = (opt(SO_DOMAIN), opt(SO_TYPE), opt(SO_PROTOCOL));
        let ok = match family {
            AF_UNIX => true,
            AF_INET | AF_INET6 => {
                (ty == SOCK_STREAM && protocol == IPPROTO_TCP)
                    || (ty == SOCK_DGRAM
                        && (protocol == IPPROTO_UDP
                            || protocol == IPPROTO_ICMP
                            || protocol == IPPROTO_ICMPV6))
            }
            AF_NETLINK => protocol == NETLINK_ROUTE && route_groups_ok(&host, real.raw()),
            _ => false,
        };
        if !ok {
            return Err(ctx.refuse(RefusalKind::ReceivedSocket, Errno::EPERM));
        }
        let kind = Kind {
            family,
            ty,
            protocol,
            uevent: false,
        };
        let ns = Arc::clone(&ctx.kernel.net.first);
        let half = (family == AF_UNIX).then(|| UnixHalf::new(false));
        object = Some(Arc::new(registered(ctx, kind, ns, half)));
    }
    if kind == FileKind::Socket || kind == FileKind::Fifo {
        host.net_set_nonblock(real.raw())?;
    }
    let file = OpenFile::new(OpenFileInit {
        kind,
        status,
        real: Some(real),
        path: None,
        mount: 0,
        id: FileId::default(),
        object,
    });
    if let Some(h) = half_of(&file) {
        let _ = h.file.set(Arc::downgrade(&file));
    }
    file.share_out();
    Ok(file)
}

/// A route socket joined only to the listed groups.
fn route_groups_ok(host: &Arc<dyn Host>, raw: i32) -> bool {
    let mut v = [0u8; 8];
    let Ok(n) = host.net_getsockopt(raw, SOL_NETLINK, NETLINK_LIST_MEMBERSHIPS, &mut v) else {
        return false;
    };
    let words = n.min(8) / 4;
    (0..words).all(|i| {
        let w = u32::from_le_bytes([v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]]);
        if i == 0 {
            w & !netlink::GROUP_MASK == 0
        } else {
            w == 0
        }
    })
}

/// The longest stream read that reads on past a credential token: one request.
const READ_ON_MAX: usize = 1 << 20;
/// The control a look at the next part of a stream takes.
const READ_ON_CONTROL: usize = 64;

/// Receives one message into the sentry's buffer; its descriptors are not installed yet.
fn recv_one(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    raw: i32,
    want: u64,
    control_room: usize,
    flags: i32,
) -> SysResult<(Incoming, Vec<u8>)> {
    recv_into(ctx, file, raw, want, control_room, flags, None)
}

/// One receive of at most `max` bytes: into the application's ranges `into` from byte `moved` on
/// where they are given and the space offers the request, else into the sentry's buffer.
/// Answers the guest's count, the message, and the bytes that landed in the pages.
fn recv_part(
    ctx: &ThreadContext,
    raw: i32,
    into: Option<&[(u64, u64)]>,
    moved: usize,
    max: usize,
    room: usize,
    flags: i32,
) -> SysResult<(usize, InMsg, usize)> {
    if let Some(into) = into {
        let window = window_of(into, moved as u64, max as u64);
        let room_of_window: u64 = window.iter().map(|r| r.1).sum();
        let mut name = [0u8; MAX_ADDR];
        let mut small = [0u8; 256];
        let mut large = Vec::new();
        let control: &mut [u8] = if room <= small.len() {
            &mut small[..room]
        } else {
            large.resize(room, 0);
            &mut large
        };
        if let Some(r) = ctx.space.net_recv(raw, &window, &mut name, control, flags) {
            let got = r?;
            let n = got.bytes as usize;
            let msg = InMsg {
                data: Vec::new(),
                name: name[..(got.name_len as usize).min(MAX_ADDR)].to_vec(),
                control: control[..(got.control_len as usize).min(control.len())].to_vec(),
                flags: got.msg_flags,
            };
            return Ok((n, msg, (got.bytes.min(room_of_window)) as usize));
        }
    }
    let (n, m) = ctx.host().net_recvmsg(raw, max, room, flags)?;
    Ok((n, m, 0))
}

/// Receives one message; its descriptors are not installed yet. With `into`, the bytes go
/// straight to the application's ranges where the space offers it (counted in `landed`). The
/// error of the receive the enter already made answers the first receive.
fn recv_into(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    raw: i32,
    want: u64,
    control_room: usize,
    flags: i32,
    into: Option<&[(u64, u64)]>,
) -> SysResult<(Incoming, Vec<u8>)> {
    if flags & !RECV_FLAGS != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let s = sock(ctx, file, raw);
    if s.kind.family == AF_UNIX && flags & MSG_OOB != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let blocking = !nonblocking(file) && flags & (MSG_DONTWAIT | MSG_ERRQUEUE | MSG_OOB) == 0;
    let guest_flags =
        (flags & !(MSG_NOSIGNAL | MSG_WAITALL | MSG_WAITFORONE | MSG_CMSG_CLOEXEC)) | MSG_DONTWAIT;
    let want = want.min(MAX_COPY as u64) as usize;
    let guest_room = if control_room > 0 {
        control_room + cmsg::TOKEN_ROOM
    } else {
        0
    };
    let guest_room = if s.kind.family == AF_UNIX {
        guest_room.max(cmsg::TOKEN_ROOM)
    } else {
        guest_room
    };
    // A receive that takes nothing would be given the same bytes again: it answers those there are.
    let stream_all = flags & MSG_WAITALL != 0
        && flags & MSG_PEEK == 0
        && blocking
        && (s.kind.is_unix_stream() || s.kind.is_tcp());
    // The pages take the bytes when the request fits the space's one request.
    let direct = into.filter(|r| {
        want as u64 <= IO_MAX_BYTES && r.iter().filter(|r| r.1 > 0).count() <= IO_MAX_RANGES
    });
    let mut data = Vec::new();
    let mut landed = 0usize;
    let mut first: Option<(usize, InMsg)> = None;
    let mut standing = ctx.carry.standing_error.take();
    let mut ready = ReadyWait::of_socket(POLLIN);
    loop {
        let moved = data.len() + landed;
        let got = match standing.take() {
            Some(e) => Err(e),
            None => recv_part(
                ctx,
                raw,
                direct,
                moved,
                want - moved,
                guest_room,
                guest_flags,
            ),
        };
        match got {
            Ok((n, m, l)) => {
                let end = n == 0 || (m.data.is_empty() && l == 0);
                data.extend_from_slice(&m.data);
                landed += l;
                if first.is_none() {
                    first = Some((n, m));
                }
                if !stream_all || end || data.len() + landed >= want {
                    break;
                }
                ready.took();
                if s.kind.is_tcp() && !stream_goes_on(ctx, &s, raw, &mut ready) {
                    break;
                }
            }
            Err(e) if e == Errno::EAGAIN && blocking => {
                if s.kind.ty == SOCK_DGRAM && s.shut_read.load(Ordering::Acquire) {
                    break;
                }
                if first.is_some() && s.kind.is_tcp() {
                    // Another receive took the bytes this one was told of.
                    ready.took();
                    if !stream_goes_on(ctx, &s, raw, &mut ready) {
                        break;
                    }
                } else if let Err(w) = ready.wait(ctx, raw, || s.rcvtimeo()) {
                    if first.is_some() {
                        break;
                    }
                    return Err(w);
                }
            }
            Err(e) => {
                if first.is_some() {
                    break;
                }
                return Err(e);
            }
        }
    }
    let Some((n, m)) = first else {
        return Ok((
            Incoming {
                count: 0,
                landed: 0,
                name: Vec::new(),
                flags: 0,
                creds: None,
                files: Vec::new(),
                other: Vec::new(),
            },
            Vec::new(),
        ));
    };
    let mut count = if stream_all { data.len() + landed } else { n };
    let received = cmsg::parse_received(&m.control);
    let peek = flags & MSG_PEEK != 0;
    if m.flags & MSG_CTRUNC != 0 && s.kind.family == AF_UNIX {
        ctx.kernel.net.look.store(true, Ordering::Release);
    }
    let (token_sender, files) = rights_in(ctx, &received, peek)?;
    // A stream read whose part came with a credential token reads on while the next part has
    // the same sender (any sender for a reader without `SO_PASSCRED`) and no descriptor: the
    // guest stops at each part that carries one, where Linux reads on.
    if let (Some(sender), Some(half)) = (token_sender, &s.half)
        && !peek
        && s.kind.is_unix_stream()
        && want <= READ_ON_MAX
    {
        // The token's part: its length, as its sender recorded it (unknown: none recorded).
        let part_len = |h: &UnixHalf| {
            h.token_parts
                .lock()
                .pop_front()
                .map_or(u64::MAX, |l| l.load(Ordering::Acquire))
        };
        let mut left = part_len(half).saturating_sub(n as u64);
        let any = !half.passcred.load(Ordering::Acquire);
        while data.len() + landed < want {
            if !next_part_from(ctx, raw, sender, any) {
                break;
            }
            let moved = data.len() + landed;
            let Ok((k, more, l)) = recv_part(
                ctx,
                raw,
                direct,
                moved,
                want - moved,
                cmsg::TOKEN_ROOM,
                MSG_DONTWAIT,
            ) else {
                break;
            };
            let more_rights = cmsg::parse_received(&more.control);
            let (more_token, more_files) = rights_in(ctx, &more_rights, false)?;
            drop(more_files);
            landed += l;
            if k == 0 || (more.data.is_empty() && l == 0) {
                break;
            }
            // Another part with a token starts; bytes with none are the rest of the last.
            left = if more_token.is_some() {
                part_len(half).saturating_sub(k as u64)
            } else {
                left.saturating_sub(k as u64)
            };
            data.extend_from_slice(&more.data);
            count = data.len() + landed;
        }
        // The rest of the part, still unread, keeps its sender.
        *half.unread_sender.lock() = (left > 0).then_some((sender, left));
    }
    // A part the guest shows with PID 0 carried no identity: it is no rest of a part that came
    // with a token, whose guest credentials name the sentry.
    // A part with no token: the rest of a token's part keeps its sender for its length; else a
    // part the guest shows with PID 0 carried no identity, and any other is the peer's.
    let rest_sender = match (&s.half, token_sender) {
        (Some(h), None) if !peek && s.kind.is_unix_stream() => {
            let mut u = h.unread_sender.lock();
            let sender = u.map(|(id, _)| id);
            if let Some((id, left)) = *u {
                let left = left.saturating_sub(count as u64);
                *u = (left > 0).then_some((id, left));
            }
            sender
        }
        (Some(h), None) => h.unread_sender.lock().map(|(id, _)| id),
        _ => None,
    };
    let creds = received.creds.map(|(pid, _, _)| {
        token_sender.or(rest_sender).or_else(|| {
            if pid == 0 {
                None
            } else {
                s.half.as_ref().and_then(|h| h.peer())
            }
        })
    });
    let name = tenant_addr(ctx, &s, &m.name);
    Ok((
        Incoming {
            count,
            landed,
            name,
            flags: m.flags,
            creds,
            files,
            other: received.other,
        },
        data,
    ))
}

/// Whether the next part of a stream comes from `sender` (any sender where `any`) with no
/// descriptor but its credential token: a peek of 1 byte and 64 bytes of control. The
/// descriptors a peek carries close at once.
fn next_part_from(ctx: &ThreadContext, raw: i32, sender: Identity, any: bool) -> bool {
    let host = Arc::clone(ctx.host());
    let Ok((n, m)) = host.net_recvmsg(raw, 1, READ_ON_CONTROL, MSG_PEEK | MSG_DONTWAIT) else {
        return false;
    };
    let got = cmsg::parse_received(&m.control);
    let reals: Vec<HostFd> = got
        .rights
        .iter()
        .map(|&fd| HostFd::new(fd, Arc::clone(&host)))
        .collect();
    if n == 0 || m.flags & MSG_CTRUNC != 0 {
        return false;
    }
    match reals.as_slice() {
        [] => any,
        [one] => {
            let Ok(key) = host.net_file_key(one.raw()) else {
                return false;
            };
            match ctx.kernel.net.creds.lock().sender(key) {
                Some(id) => any || id == sender,
                None => false,
            }
        }
        _ => false,
    }
}

/// `SCM_CREDENTIALS` as the reader sees the sender; nobody is PID 0 with IDs 65,534.
fn creds_bytes(ctx: &ThreadContext, id: Option<Identity>) -> [u8; 12] {
    let mut out = [0u8; 12];
    let (pid, uid, gid) = match id {
        Some(i) => {
            let (uid, gid) = crate::proc::userns::ids_for(&ctx.thread, i.uid, i.gid);
            (ctx.process.pidns().local_id(i.pid).unwrap_or(0), uid, gid)
        }
        None => (0, 65_534, 65_534),
    };
    out[..4].copy_from_slice(&pid.to_le_bytes());
    out[4..8].copy_from_slice(&uid.to_le_bytes());
    out[8..].copy_from_slice(&gid.to_le_bytes());
    out
}

fn scatter(ctx: &ThreadContext, iov: &[(u64, u64)], data: &[u8]) -> SysResult<()> {
    scatter_at(ctx, iov, 0, data)
}

/// Writes `data` to the ranges from byte `skip` on: the bytes that did not land there already.
fn scatter_at(
    ctx: &ThreadContext,
    iov: &[(u64, u64)],
    mut skip: usize,
    data: &[u8],
) -> SysResult<()> {
    let mut at = 0usize;
    for &(base, len) in iov {
        if at >= data.len() {
            break;
        }
        let len = len as usize;
        if skip >= len {
            skip -= len;
            continue;
        }
        let n = (len - skip).min(data.len() - at);
        write_mem(ctx, base + skip as u64, &data[at..at + n])?;
        at += n;
        skip = 0;
    }
    Ok(())
}

/// `recvfrom`: the buffer's range, the descriptor, the receive; the address length is read after
/// it.
pub fn recvfrom(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let buf = ctx.arg(1);
    let len = ctx.arg(2).min(MAX_RW_COUNT);
    let flags = ctx.arg_i32(3);
    let addr_ptr = ctx.arg(4);
    let len_ptr = ctx.arg(5);
    if buf.checked_add(len).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    let (file, raw) = lookup(ctx, fd)?;
    if flags & MSG_WAITFORONE != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    // A receive with no address whose parts carry no sender is the guest's, at the enter.
    if addr_ptr == 0
        && len > 0
        && let Some((guest_flags, passes)) = recvfrom_is_guests(&file, flags)
        && crate::io::carry::recvfrom(ctx, &file, buf, len, guest_flags, passes)
    {
        return Ok(0);
    }
    let into = [(buf, len)];
    let (mut inc, data) = recv_into(ctx, &file, raw, len, 0, flags, Some(&into))?;
    // No room for control: the message's descriptors close.
    inc.drop_files(ctx);
    let room = (len as usize).saturating_sub(inc.landed);
    scatter_at(ctx, &into, inc.landed, &data[..data.len().min(room)])?;
    if addr_ptr != 0 {
        let l = read_i32(ctx, len_ptr)?;
        if l < 0 {
            return Err(Errno::EINVAL);
        }
        put_name(ctx, addr_ptr, len_ptr, l, &inc.name)?;
    }
    Ok(inc.count as u64)
}

/// One `recvmsg` of a header at `hdr`. The data reaches the process before any descriptor is
/// installed: a data buffer that faults closes the message's descriptors and answers the fault.
/// A control buffer that faults takes back every descriptor installed, sets `MSG_CTRUNC` and a
/// control length of 0, and answers the data.
fn recvmsg_at(
    ctx: &mut ThreadContext,
    file: &Arc<OpenFile>,
    raw: i32,
    hdr: u64,
    flags: i32,
    last: bool,
) -> SysResult<u64> {
    let (out, h) = read_header(ctx, hdr, false)?;
    let control_ptr = u64_at(&h, 32);
    let room = if control_ptr == 0 {
        0
    } else {
        (u64_at(&h, 40) as usize).min(MAX_CONTROL)
    };
    let (mut inc, data) = recv_into(ctx, file, raw, out.total, room, flags, Some(&out.iov))?;
    if let Err(e) = scatter_at(ctx, &out.iov, inc.landed, &data) {
        inc.drop_files(ctx);
        return Err(e);
    }
    let (control, cflags, installed) = inc.control(ctx, room, flags & MSG_CMSG_CLOEXEC != 0);
    // The guest echoes the `MSG_CMSG_CLOEXEC` the sentry always asks; the tenant sees its own.
    let msg_flags = (inc.flags & !MSG_CMSG_CLOEXEC) | cflags | (flags & MSG_CMSG_CLOEXEC);
    let name_ptr = u64_at(&h, 0);
    let namelen = i32::from_le_bytes([h[8], h[9], h[10], h[11]]).max(0) as usize;
    // The name's length is written only with the name, as Linux writes it.
    let name_len = (inc.name.len().min(MAX_ADDR) as i32).to_le_bytes();
    if name_ptr != 0 {
        let n = inc.name.len().min(namelen.min(MAX_ADDR));
        write_mem(ctx, name_ptr, &inc.name[..n])?;
        if !last {
            write_mem(ctx, hdr + 8, &name_len)?;
        }
    }
    if control_ptr != 0 && write_mem(ctx, control_ptr, &control).is_err() {
        if name_ptr != 0 && last {
            write_mem(ctx, hdr + 8, &name_len)?;
        }
        let had = !installed.is_empty();
        take_back_all(ctx, &installed);
        if had {
            ctx.kernel.net.look.store(true, Ordering::Release);
        }
        let shown = if had {
            msg_flags | MSG_CTRUNC
        } else {
            msg_flags
        };
        write_mem(ctx, hdr + 40, &0u64.to_le_bytes())?;
        write_mem(ctx, hdr + 48, &shown.to_le_bytes())?;
        return Ok(inc.count as u64);
    }
    // The control's length and the flags lie side by side: one write of 12 bytes.
    let mut tail = [0u8; 12];
    tail[..8].copy_from_slice(&(control.len() as u64).to_le_bytes());
    tail[8..].copy_from_slice(&msg_flags.to_le_bytes());
    if last {
        if name_ptr != 0 {
            land_mem(ctx, hdr + 8, &name_len)?;
        }
        land_mem(ctx, hdr + 40, &tail)?;
    } else {
        write_mem(ctx, hdr + 40, &tail)?;
    }
    Ok(inc.count as u64)
}

/// `recvmsg`.
pub fn recvmsg(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let hdr = ctx.arg(1);
    let flags = ctx.arg_i32(2);
    if flags & MSG_CMSG_COMPAT != 0 {
        return Err(Errno::EINVAL);
    }
    let (file, raw) = lookup(ctx, fd)?;
    if flags & MSG_WAITFORONE != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    recvmsg_at(ctx, &file, raw, hdr, flags, true)
}

/// `recvmmsg`: `MSG_CMSG_COMPAT`, then the timeout's errors, then the descriptor; one message at
/// a time; `MSG_WAITFORONE` adds `MSG_DONTWAIT` after the first; the timeout is checked after
/// each message.
pub fn recvmmsg(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let vec = ctx.arg(1);
    let count = ctx.arg_u32(2).min(MAX_MMSG);
    let mut flags = ctx.arg_i32(3);
    let timeout_ptr = ctx.arg(4);
    if flags & MSG_CMSG_COMPAT != 0 {
        return Err(Errno::EINVAL);
    }
    let end = if timeout_ptr == 0 {
        None
    } else {
        let t = read_mem(ctx, timeout_ptr, 16)?;
        let (sec, nsec) = (u64_at(&t, 0) as i64, u64_at(&t, 8) as i64);
        if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
            return Err(Errno::EINVAL);
        }
        Some(monotonic_ns(&**ctx.host()) + sec as u64 * 1_000_000_000 + nsec as u64)
    };
    let (file, raw) = lookup(ctx, fd)?;
    let mut done = 0u64;
    for i in 0..u64::from(count) {
        let hdr = vec + i * 64;
        let r = recvmsg_at(ctx, &file, raw, hdr, flags & !MSG_WAITFORONE, false)
            .and_then(|n| write_mem(ctx, hdr + 56, &(n as u32).to_le_bytes()));
        match r {
            Ok(()) => done += 1,
            Err(e) if done == 0 => return Err(e),
            Err(_) => break,
        }
        if flags & MSG_WAITFORONE != 0 {
            flags |= MSG_DONTWAIT;
        }
        if end.is_some_and(|e| monotonic_ns(&**ctx.host()) >= e) {
            break;
        }
    }
    Ok(done)
}
