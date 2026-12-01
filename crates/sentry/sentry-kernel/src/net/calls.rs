//! The socket calls.

use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::Ordering;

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
use crate::platform::{
    Errno, Host, HostFd, POLLERR, POLLIN, POLLOUT, PollEntry, SysResult, monotonic_ns,
};
use crate::refusal::RefusalKind;
use crate::signals::{self, SI_USER, SIGPIPE, SigInfo};
use crate::task::cred::{CAP_SETGID, CAP_SETUID, CAP_SYS_ADMIN, CAP_SYS_RESOURCE};
use crate::task::rlimit::RLIMIT_NOFILE;
use crate::wait::{Deadline, WaitEnd, Watch};

const O_RDWR: u32 = 2;
const O_NONBLOCK: u32 = 0o4000;
const S_IFMT: u32 = 0o170000;
const S_IFSOCK: u32 = 0o140000;
const S_IFIFO: u32 = 0o010000;
const S_IFREG: u32 = 0o100000;
/// The top of the user half.
const USER_TOP: u64 = 0x7fff_ffff_f000;

// ---- Memory.

fn read_mem(ctx: &ThreadContext, addr: u64, len: usize) -> SysResult<Vec<u8>> {
    if addr.checked_add(len as u64).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    let mut buf = vec![0u8; len];
    if len > 0 && !ctx.space.copied_bytes(addr, &mut buf) {
        ctx.space.read(addr, &mut buf)?;
    }
    Ok(buf)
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

fn read_i32(ctx: &ThreadContext, addr: u64) -> SysResult<i32> {
    let b = read_mem(ctx, addr, 4)?;
    Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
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
    if file.kind != FileKind::Socket || file.is_path() {
        return Err(Errno::ENOTSOCK);
    }
    let raw = file.raw().ok_or(Errno::ENOTSOCK)?;
    Ok((file, raw))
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
    let c = ctx.thread.creds.get();
    Identity {
        pid: ctx.process.id(),
        uid: c.euid,
        gid: c.egid,
    }
}

/// The caller as a sender: its table ID and real IDs.
fn sender_identity(ctx: &ThreadContext) -> Identity {
    let c = ctx.thread.creds.get();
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

/// A blocking wait on one poll entry of a socket: with no timeout an interrupt answers
/// `ERESTARTSYS`; with one it answers `EINTR`, and expiry `EAGAIN`.
fn wait_for(
    ctx: &ThreadContext,
    raw: i32,
    events: i16,
    timeout: Option<Timeout>,
) -> SysResult<i16> {
    let deadline = match timeout {
        None => None,
        Some(Timeout::Now) => return Err(Errno::EAGAIN),
        Some(Timeout::After(ns)) => Some(Deadline {
            at_ns: monotonic_ns(&**ctx.host()).saturating_add(ns),
            slack: false,
        }),
    };
    let mut fds = vec![PollEntry {
        fd: raw,
        events,
        revents: 0,
    }];
    let host = Arc::clone(ctx.host());
    let got = ctx
        .thread
        .block_until(&host, deadline, Watch::Fds(&mut fds), |seen| {
            seen.first().map(|e| e.revents).filter(|&r| r != 0)
        });
    match got {
        Ok(r) => Ok(r),
        Err(WaitEnd::Interrupted) if timeout.is_some() => Err(Errno::EINTR),
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
        Err(WaitEnd::Timeout) => Err(Errno::EAGAIN),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

/// `SIGPIPE` to the calling thread.
fn raise_sigpipe(ctx: &ThreadContext) {
    let info = SigInfo {
        signo: SIGPIPE,
        code: SI_USER,
        pid: ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0),
        uid: ctx.thread.creds.get().ruid,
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
    let creds = ctx.thread.creds.get();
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
    if s.kind.family != AF_UNIX {
        return guest.to_vec();
    }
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

// ---- bind, listen.

/// `bind`.
pub fn bind(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let a = read_addr(ctx, ctx.arg(1), i64::from(ctx.arg_i32(2)))?;
    let (file, raw) = lookup(ctx, fd)?;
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
            // The name is made in the view: the guest binds `/proc/self/fd/<dir>/<name>`.
            let (dir, name) = crate::fs::names::unix_bind_path(ctx, &p)?;
            let mut guest = format!("/proc/self/fd/{}/", dir.raw()).into_bytes();
            guest.extend_from_slice(&name);
            if guest.len() >= addr::PATH_MAX_GUEST {
                return Err(Errno::ENAMETOOLONG);
            }
            let umask = ctx.thread.fs.context.get().umask();
            if umask != 0 {
                host.net_set_mode(raw, 0o777 & !umask)?;
            }
            let bound = host.net_bind(raw, &addr::path_address(&guest));
            if umask != 0 {
                let _ = host.net_set_mode(raw, 0o777);
            }
            bound?;
            if let Ok((d, i)) = host.net_unix_key(&guest) {
                register_listener(ctx, s, ListenKey::Inode(d, i));
            }
            ctx.kernel.net.listeners.add_path(guest.clone(), p.clone());
            let mut st = s.state.lock();
            st.bound = Some(p);
            st.guest_path = Some(guest);
            Ok(0)
        }
    }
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
    let owner = ctx.thread.creds.get().fsuid;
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
    let a = read_addr(ctx, ctx.arg(1), i64::from(ctx.arg_i32(2)))?;
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    match s.kind.family {
        AF_UNIX => connect_unix(ctx, &s, raw, &a),
        AF_NETLINK => {
            if a.len() < netlink::ADDR_SIZE {
                return Err(Errno::EINVAL);
            }
            ensure_port(ctx, &s, raw)?;
            host.net_connect(raw, &a).map(|()| 0)
        }
        _ => {
            let blocking = !nonblocking(&file);
            match host.net_connect(raw, &a) {
                Err(e) if blocking && (e == Errno::EINPROGRESS || e == Errno::EALREADY) => {
                    match wait_for(ctx, raw, POLLOUT, s.sndtimeo()) {
                        Err(e) if e == Errno::EAGAIN => return Err(Errno::EINPROGRESS),
                        r => r?,
                    };
                    match host.net_connect(raw, &a) {
                        Err(e) if e == Errno::EISCONN => Ok(0),
                        r => r.map(|()| 0),
                    }
                }
                r => r.map(|()| 0),
            }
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
    let server = UnixHalf::new(true);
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
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return Err(Errno::EINVAL);
    }
    accept_with(ctx, flags)
}

fn accept_with(ctx: &mut ThreadContext, flags: i32) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let addr_ptr = ctx.arg(1);
    let len_ptr = ctx.arg(2);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    let listener = s.state.lock().listener.as_ref().map(|(_, l)| Arc::clone(l));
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
                wait_for(ctx, raw, POLLIN, s.rcvtimeo())?;
            }
            r => break r?,
        }
    };
    let real = HostFd::new(newfd, Arc::clone(&host));
    let half = s.half.as_ref().map(|lh| {
        let h = taken
            .as_ref()
            .map_or_else(|| UnixHalf::new(false), |(_, h)| Arc::clone(h));
        h.passcred
            .store(lh.passcred.load(Ordering::Relaxed), Ordering::Relaxed);
        if let Some((id, _)) = &taken {
            h.set_peer(Some(*id));
        }
        h
    });
    let new = registered(ctx, s.kind, Arc::clone(&s.ns), half);
    new.state.lock().bound = s.state.lock().bound.clone();
    let shown = tenant_addr(ctx, &s, &peer_addr);
    drop(s);
    if addr_ptr != 0 {
        let len = read_i32(ctx, len_ptr)?;
        if len < 0 {
            return Err(Errno::EINVAL);
        }
        put_name(ctx, addr_ptr, len_ptr, len, &shown)?;
    }
    let file = new_file(real, new, flags);
    let n = fds::install(ctx, file, 0, flags & SOCK_CLOEXEC != 0)?;
    Ok(n as u64)
}

// ---- Names.

fn name_call(ctx: &mut ThreadContext, peer: bool) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let addr_ptr = ctx.arg(1);
    let len_ptr = ctx.arg(2);
    let (file, raw) = lookup(ctx, fd)?;
    let s = sock(ctx, &file, raw);
    let host = Arc::clone(ctx.host());
    let guest = if peer {
        host.net_getpeername(raw)?
    } else {
        host.net_getsockname(raw)?
    };
    let len = read_i32(ctx, len_ptr)?;
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let mut shown = tenant_addr(ctx, &s, &guest);
    // A socket's own name is the one its tenant gave.
    if !peer
        && s.kind.family == AF_UNIX
        && guest.len() > 2
        && guest[2] != 0
        && let Some(given) = s.state.lock().bound.clone()
    {
        shown = addr::path_address(&given);
    }
    if s.kind.uevent && !peer && shown.len() >= netlink::ADDR_SIZE {
        let groups = s.state.lock().uevent_groups;
        shown[8..12].copy_from_slice(&groups.to_le_bytes());
    }
    put_name(ctx, addr_ptr, len_ptr, len, &shown)?;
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
        let _ = ctx.refuse(RefusalKind::ReuseportFilter, Errno::EINVAL);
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
    let v = read_mem(ctx, val, len.min(size))?;
    if level == SOL_SOCKET && (name == SO_RCVTIMEO || name == SO_SNDTIMEO) {
        let t = parse_timeout(&v)?;
        host.net_setsockopt(raw, level, name, &v)?;
        let mut st = s.state.lock();
        if name == SO_RCVTIMEO {
            st.rcvtimeo = t;
        } else {
            st.sndtimeo = t;
        }
        return Ok(0);
    }
    host.net_setsockopt(raw, level, name, &v)?;
    if level == SOL_SOCKET
        && name == SO_PASSCRED
        && let Some(h) = &s.half
    {
        let on = v.len() >= 4 && i32::from_le_bytes([v[0], v[1], v[2], v[3]]) != 0;
        let was = h.passcred.swap(on, Ordering::AcqRel);
        if on && !was {
            ctx.kernel.net.passcred_ends.fetch_add(1, Ordering::AcqRel);
        } else if was && !on {
            ctx.kernel.net.passcred_ends.fetch_sub(1, Ordering::AcqRel);
        }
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
        write_mem(ctx, val, &cred[..n])?;
        write_mem(ctx, len_ptr, &(n as i32).to_le_bytes())?;
        return Ok(0);
    }
    // 3. A device-event socket's protocol and memberships.
    if s.kind.uevent && level == SOL_SOCKET && name == SO_PROTOCOL {
        let v = NETLINK_KOBJECT_UEVENT.to_le_bytes();
        let n = len.min(4);
        write_mem(ctx, val, &v[..n])?;
        write_mem(ctx, len_ptr, &(n as i32).to_le_bytes())?;
        return Ok(0);
    }
    if s.kind.uevent && level == SOL_NETLINK && name == NETLINK_LIST_MEMBERSHIPS {
        let groups = s.state.lock().uevent_groups;
        let need: i32 = if groups == 0 { 0 } else { 4 };
        if need > 0 && len >= 4 {
            write_mem(ctx, val, &groups.to_le_bytes())?;
        }
        write_mem(ctx, len_ptr, &need.to_le_bytes())?;
        return Ok(0);
    }
    // 4. Off the table.
    let Some(size) = options::size_of(level, name).filter(|_| level_applies(&s, level)) else {
        return Err(off_table(&s, level));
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
    write_mem(ctx, val, &buf[..wrote])?;
    write_mem(ctx, len_ptr, &(answered as i32).to_le_bytes())?;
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
            out[..4].copy_from_slice(&pid.to_le_bytes());
            out[4..8].copy_from_slice(&id.uid.to_le_bytes());
            out[8..].copy_from_slice(&id.gid.to_le_bytes());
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
    let was = if mark {
        std::mem::replace(&mut s.state.lock().shut_read, true)
    } else {
        false
    };
    match ctx.host().net_shutdown(raw, how) {
        Err(e) if mark && e != Errno::ENOTCONN => {
            s.state.lock().shut_read = was;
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
    iov: Vec<(u64, u64)>,
    total: u64,
    control: Vec<u8>,
}

/// Reads and checks an array of ranges: more than 1,024 `EMSGSIZE`; a negative length `EINVAL`;
/// a segment outside the user half `EFAULT`; the total stops at `2^31 - 4,096`.
fn read_iov(ctx: &ThreadContext, addr: u64, count: u64) -> SysResult<(Vec<(u64, u64)>, u64)> {
    if count > MAX_IOV as u64 {
        return Err(Errno::EMSGSIZE);
    }
    let raw = read_mem(ctx, addr, count as usize * 16)?;
    let mut out = Vec::with_capacity(count as usize);
    let mut total: u64 = 0;
    for c in raw.chunks_exact(16) {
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
        out.push((base, take));
    }
    Ok((out, total))
}

/// Reads a message header: the name (a negative length with a name `EINVAL`, past 128 cut), the
/// ranges and the control.
fn read_header(ctx: &ThreadContext, hdr: u64, send: bool) -> SysResult<(Outgoing, [u8; 56])> {
    let h: [u8; 56] = read_mem(ctx, hdr, 56)?.try_into().unwrap_or([0; 56]);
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
        },
        h,
    ))
}

fn gather(ctx: &ThreadContext, iov: &[(u64, u64)], total: u64) -> SysResult<Vec<u8>> {
    let mut data = Vec::with_capacity(total as usize);
    for &(base, len) in iov {
        data.extend_from_slice(&read_mem(ctx, base, len as usize)?);
    }
    Ok(data)
}

/// The named credentials' checks: unmapped IDs `EINVAL`; another PID needs `CAP_SYS_ADMIN`; a uid
/// other than the real, effective or saved needs `CAP_SETUID`, a gid `CAP_SETGID` (`EPERM`);
/// then another PID that names no process `ESRCH`.
fn check_creds(ctx: &ThreadContext, (pid, uid, gid): (i32, u32, u32)) -> SysResult<Identity> {
    if uid == u32::MAX || gid == u32::MAX {
        return Err(Errno::EINVAL);
    }
    let c = ctx.thread.creds.get();
    let own = ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0);
    if pid != own && !c.has(CAP_SYS_ADMIN) {
        return Err(Errno::EPERM);
    }
    if uid != c.ruid && uid != c.euid && uid != c.suid && !c.has(CAP_SETUID) {
        return Err(Errno::EPERM);
    }
    if gid != c.rgid && gid != c.egid && gid != c.sgid && !c.has(CAP_SETGID) {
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
/// the real descriptor. Answers the real descriptors and the tokens made, to take back if the
/// send does not go through.
fn carry_rights(
    ctx: &mut ThreadContext,
    rights: &[i32],
    to: Option<&Arc<UnixHalf>>,
) -> SysResult<(Vec<HostFd>, Vec<Key>)> {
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
        return Ok((out, made));
    };
    let creds = ctx.thread.creds.get();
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

/// Sends one message: answers the bytes that went.
fn send_one(
    ctx: &mut ThreadContext,
    fd: i32,
    out: Outgoing,
    flags: i32,
    is_sendto: bool,
) -> SysResult<u64> {
    let (file, raw) = lookup(ctx, fd)?;
    if flags & !SEND_FLAGS != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let s = sock(ctx, &file, raw);
    if s.kind.family == AF_UNIX && flags & MSG_OOB != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let host = Arc::clone(ctx.host());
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
    let data = gather(ctx, &out.iov, out.total)?;
    if s.kind.is_netlink() {
        return send_netlink(ctx, &s, raw, name.as_deref(), &data, flags);
    }
    let to = if s.kind.family == AF_UNIX && s.made {
        destination(ctx, &s, key.as_ref())
    } else {
        None
    };
    let guest_control = build_control(ctx, &s, &control, to.as_ref())?;
    let (control_bytes, _held, tokens) = guest_control;
    let blocking = !nonblocking(&file) && flags & MSG_DONTWAIT == 0;
    let msg = OutMsg {
        name: name.as_deref(),
        data: &data,
        control: &control_bytes,
        flags: (flags & !(MSG_NOSIGNAL | MSG_DONTWAIT)) | MSG_DONTWAIT | MSG_NOSIGNAL,
    };
    let mut sent = 0usize;
    let result = loop {
        let piece = OutMsg {
            data: &data[sent..],
            control: if sent == 0 { msg.control } else { &[] },
            name: if sent == 0 { msg.name } else { None },
            ..msg
        };
        match host.net_sendmsg(raw, &piece) {
            Ok(n) => {
                sent += n;
                if sent >= data.len() || (!s.kind.is_unix_stream() && !s.kind.is_tcp()) || !blocking
                {
                    break Ok(());
                }
                // A send that moved bytes looks at its socket before it goes on.
                let mut e = [PollEntry {
                    fd: raw,
                    events: POLLOUT,
                    revents: 0,
                }];
                if host.poll(&mut e, Some(0)).is_ok() && e[0].revents & POLLERR != 0 {
                    break Ok(());
                }
            }
            Err(e) if e == Errno::EAGAIN && blocking => {
                if let Err(w) = wait_for(ctx, raw, POLLOUT, s.sndtimeo()) {
                    break Err(w);
                }
            }
            Err(e) => break Err(e),
        }
    };
    match result {
        Ok(()) => Ok(sent as u64),
        Err(e) if sent > 0 => {
            let _ = e;
            Ok(sent as u64)
        }
        Err(e) => {
            take_tokens(ctx, &tokens);
            if e == Errno::EPIPE && flags & MSG_NOSIGNAL == 0 {
                raise_sigpipe(ctx);
            }
            if e == Errno::EAGAIN && blocking {
                return Err(Errno::EAGAIN);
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
    if data.len() > MAX_COPY {
        return Err(Errno::EMSGSIZE);
    }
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

/// `sendto`.
pub fn sendto(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let buf = ctx.arg(1);
    let len = ctx.arg(2).min(MAX_RW_COUNT);
    let flags = ctx.arg_i32(3);
    let addr_ptr = ctx.arg(4);
    let addr_len = ctx.arg_i32(5);
    let name = if addr_ptr == 0 {
        None
    } else {
        Some(read_addr(ctx, addr_ptr, i64::from(addr_len))?)
    };
    if buf.checked_add(len).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    let out = Outgoing {
        name,
        iov: vec![(buf, len)],
        total: len,
        control: Vec::new(),
    };
    send_one(ctx, fd, out, flags, true)
}

/// `sendmsg`.
pub fn sendmsg(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let hdr = ctx.arg(1);
    let flags = ctx.arg_i32(2);
    if flags & MSG_CMSG_COMPAT != 0 {
        return Err(Errno::EINVAL);
    }
    lookup(ctx, fd)?;
    let (out, _) = read_header(ctx, hdr, true)?;
    send_one(ctx, fd, out, flags, false)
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
    lookup(ctx, fd)?;
    let mut done = 0u64;
    for i in 0..u64::from(count) {
        let hdr = vec + i * 64;
        let r = read_header(ctx, hdr, true)
            .and_then(|(out, _)| send_one(ctx, fd, out, flags, false))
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
    let Some(s) = socket_of(file) else {
        return false;
    };
    if s.kind.is_netlink() {
        return true;
    }
    s.half.as_ref().is_some_and(|h| {
        h.passcred.load(Ordering::Acquire)
            || h.paired()
                .is_some_and(|p| p.passcred.load(Ordering::Acquire))
    })
}

/// A `write` (`writev`, `sendfile` and `splice` into the socket included, with the ranges of
/// the application's pages that hold the bytes) served as a send with no flags.
pub fn write_as_send(ctx: &mut ThreadContext, fd: i32, ranges: Vec<(u64, u64)>) -> SysResult<u64> {
    let total = ranges.iter().map(|r| r.1).sum::<u64>().min(MAX_RW_COUNT);
    let out = Outgoing {
        name: None,
        iov: ranges,
        total,
        control: Vec::new(),
    };
    send_one(ctx, fd, out, 0, false)
}

// ---- Receive.

/// What a receive gave the tenant.
struct Incoming {
    count: usize,
    name: Vec<u8>,
    control: Vec<u8>,
    flags: i32,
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
/// failed install, the rest are closed, and the message is cut.
fn install_rights(
    ctx: &mut ThreadContext,
    files: Vec<Arc<OpenFile>>,
    cloexec: bool,
    builder: &mut Builder,
) {
    let room = builder.rights_room();
    let mut installed = Vec::new();
    let mut cut = files.len() > room;
    for f in files.into_iter().take(room) {
        match fds::install(ctx, f, 0, cloexec) {
            Ok(n) => installed.push(n),
            Err(_) => {
                cut = true;
                break;
            }
        }
    }
    builder.put_rights(&installed, cut);
    if cut {
        ctx.kernel.net.look.store(true, Ordering::Release);
    }
}

/// A real descriptor a message carried in: a socket must be a kind `socket` makes (`EPERM`,
/// counted); a socket or FIFO is set non-blocking in the guest.
fn received_file(ctx: &mut ThreadContext, real: HostFd, mode: u32) -> SysResult<Arc<OpenFile>> {
    let host = Arc::clone(ctx.host());
    let kind = match mode & S_IFMT {
        S_IFSOCK => FileKind::Socket,
        S_IFIFO => FileKind::Fifo,
        S_IFREG => FileKind::Regular,
        other => FileKind::of_type(other),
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
        status: O_RDWR,
        real: Some(real),
        path: None,
        mount: 0,
        id: FileId::default(),
        object,
    });
    if let Some(h) = half_of(&file) {
        let _ = h.file.set(Arc::downgrade(&file));
    }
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

/// Receives one message.
fn recv_one(
    ctx: &mut ThreadContext,
    fd: i32,
    want: u64,
    control_room: usize,
    flags: i32,
) -> SysResult<(Incoming, Vec<u8>)> {
    let (file, raw) = lookup(ctx, fd)?;
    if flags & !RECV_FLAGS != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let s = sock(ctx, &file, raw);
    if s.kind.family == AF_UNIX && flags & MSG_OOB != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    let host = Arc::clone(ctx.host());
    let blocking = !nonblocking(&file) && flags & (MSG_DONTWAIT | MSG_ERRQUEUE | MSG_OOB) == 0;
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
    let stream_all =
        flags & MSG_WAITALL != 0 && blocking && (s.kind.is_unix_stream() || s.kind.is_tcp());
    let mut data = Vec::new();
    let mut first: Option<(usize, InMsg)> = None;
    loop {
        let got = host.net_recvmsg(raw, want - data.len(), guest_room, guest_flags);
        match got {
            Ok((n, m)) => {
                let end = n == 0 || m.data.is_empty();
                data.extend_from_slice(&m.data);
                if first.is_none() {
                    first = Some((n, m));
                }
                if !stream_all || end || data.len() >= want {
                    break;
                }
            }
            Err(e) if e == Errno::EAGAIN && blocking => {
                if s.kind.ty == SOCK_DGRAM && s.state.lock().shut_read {
                    break;
                }
                if let Err(w) = wait_for(ctx, raw, POLLIN, s.rcvtimeo()) {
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
                name: Vec::new(),
                control: Vec::new(),
                flags: 0,
            },
            Vec::new(),
        ));
    };
    let count = if stream_all { data.len() } else { n };
    let received = cmsg::parse_received(&m.control);
    let peek = flags & MSG_PEEK != 0;
    if m.flags & MSG_CTRUNC != 0 && s.kind.family == AF_UNIX {
        ctx.kernel.net.look.store(true, Ordering::Release);
    }
    let (token_sender, files) = rights_in(ctx, &received, peek)?;
    // Credentials come first, then the descriptors, as the kernel builds them.
    let mut builder = Builder::new(control_room);
    if let Some((pid, _, _)) = received.creds {
        let id = token_sender
            .or_else(|| s.half.as_ref().and_then(|h| *h.unread_sender.lock()))
            .or_else(|| {
                if pid == 0 {
                    None
                } else {
                    s.half.as_ref().and_then(|h| h.peer())
                }
            });
        builder.put(SOL_SOCKET, SCM_CREDENTIALS, &creds_bytes(ctx, id));
    }
    install_rights(ctx, files, flags & MSG_CMSG_CLOEXEC != 0, &mut builder);
    for (l, t, d) in &received.other {
        builder.put(*l, *t, d);
    }
    let name = tenant_addr(ctx, &s, &m.name);
    Ok((
        Incoming {
            count,
            name,
            control: builder.out,
            flags: m.flags | builder.flags,
        },
        data,
    ))
}

/// `SCM_CREDENTIALS` as the reader sees the sender; nobody is PID 0 with IDs 65,534.
fn creds_bytes(ctx: &ThreadContext, id: Option<Identity>) -> [u8; 12] {
    let mut out = [0u8; 12];
    let (pid, uid, gid) = match id {
        Some(i) => (
            ctx.process.pidns().local_id(i.pid).unwrap_or(0),
            i.uid,
            i.gid,
        ),
        None => (0, 65_534, 65_534),
    };
    out[..4].copy_from_slice(&pid.to_le_bytes());
    out[4..8].copy_from_slice(&uid.to_le_bytes());
    out[8..].copy_from_slice(&gid.to_le_bytes());
    out
}

fn scatter(ctx: &ThreadContext, iov: &[(u64, u64)], data: &[u8]) -> SysResult<()> {
    let mut at = 0usize;
    for &(base, len) in iov {
        if at >= data.len() {
            break;
        }
        let n = (len as usize).min(data.len() - at);
        write_mem(ctx, base, &data[at..at + n])?;
        at += n;
    }
    Ok(())
}

/// `recvfrom`.
pub fn recvfrom(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let buf = ctx.arg(1);
    let len = ctx.arg(2).min(MAX_RW_COUNT);
    let flags = ctx.arg_i32(3);
    let addr_ptr = ctx.arg(4);
    let len_ptr = ctx.arg(5);
    if flags & MSG_WAITFORONE != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    if buf.checked_add(len).is_none_or(|e| e > USER_TOP) {
        return Err(Errno::EFAULT);
    }
    let (inc, data) = recv_one(ctx, fd, len, 0, flags)?;
    write_mem(ctx, buf, &data[..data.len().min(len as usize)])?;
    if addr_ptr != 0 {
        let l = read_i32(ctx, len_ptr)?;
        if l < 0 {
            return Err(Errno::EINVAL);
        }
        put_name(ctx, addr_ptr, len_ptr, l, &inc.name)?;
    }
    Ok(inc.count as u64)
}

/// One `recvmsg` of a header at `hdr`.
fn recvmsg_at(ctx: &mut ThreadContext, fd: i32, hdr: u64, flags: i32) -> SysResult<u64> {
    let (out, h) = read_header(ctx, hdr, false)?;
    let control_ptr = u64_at(&h, 32);
    let room = if control_ptr == 0 {
        0
    } else {
        (u64_at(&h, 40) as usize).min(MAX_CONTROL)
    };
    let (inc, data) = recv_one(ctx, fd, out.total, room, flags)?;
    scatter(ctx, &out.iov, &data)?;
    let name_ptr = u64_at(&h, 0);
    let namelen = i32::from_le_bytes([h[8], h[9], h[10], h[11]]).max(0) as usize;
    if name_ptr != 0 {
        let n = inc.name.len().min(namelen.min(MAX_ADDR));
        write_mem(ctx, name_ptr, &inc.name[..n])?;
    }
    write_mem(
        ctx,
        hdr + 8,
        &(inc.name.len().min(MAX_ADDR) as i32).to_le_bytes(),
    )?;
    if control_ptr != 0 && write_mem(ctx, control_ptr, &inc.control).is_err() {
        write_mem(ctx, hdr + 40, &0u64.to_le_bytes())?;
        write_mem(ctx, hdr + 48, &(inc.flags | MSG_CTRUNC).to_le_bytes())?;
        return Ok(inc.count as u64);
    }
    write_mem(ctx, hdr + 40, &(inc.control.len() as u64).to_le_bytes())?;
    write_mem(ctx, hdr + 48, &inc.flags.to_le_bytes())?;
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
    if flags & MSG_WAITFORONE != 0 {
        return Err(Errno::EOPNOTSUPP);
    }
    lookup(ctx, fd)?;
    recvmsg_at(ctx, fd, hdr, flags)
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
    lookup(ctx, fd)?;
    let mut done = 0u64;
    for i in 0..u64::from(count) {
        let hdr = vec + i * 64;
        let r = recvmsg_at(ctx, fd, hdr, flags & !MSG_WAITFORONE)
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
