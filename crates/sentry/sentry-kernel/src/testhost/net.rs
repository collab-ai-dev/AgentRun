//! The test host's part of the network subsystem: a small socket world in memory.
//!
//! - **Objects**: sockets (Unix, IP and netlink, all served alike: names, listen queues,
//!   connections, datagrams and stream bytes, options), credential tokens, and any other
//!   descriptor a message carries (a pipe end, an eventfd), known by its first number.
//! - **Numbers** of the world start at 10,000; the System V memfds at 3,000.
//! - **Closes** are read from the host's log: an object whose last number closed, held by no
//!   message, ends; a socket's end hangs up its peer, a pipe write end's end hangs up its read end
//!   (`POLLHUP`).
//! - **Readiness** follows each socket's queue through the host's ready map.
//! - **Room and errors**: a stream socket may have a room (the bytes its sends still take, none at
//!   0), a pending error its next send answers once, and the reset that error leaves, after which
//!   every send answers `EPIPE`.
//! - **Scripts** make the next call of a name fail, and the log keeps what the world was asked.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use super::{FD_PIPES, HostLog, TestHost, locked};
use crate::net::{FileStat, HostNet, InMsg, OutMsg};
use crate::platform::{Errno, POLLERR, POLLHUP, POLLIN, POLLOUT, SysResult};

/// The first memfd of a System V segment.
pub const FD_IPC_MEMFD: i32 = 3000;
/// The first number of the socket world.
pub const FD_NET: i32 = 10_000;
/// Numbers from here that the world does not make stat as character devices.
pub const FD_DEVICES: i32 = 9_000;
/// The PID the guest's own credentials name: the sentry's.
pub const SENTRY_PID: i32 = 77;

const S_IFSOCK: u32 = 0o140000;
const S_IFIFO: u32 = 0o010000;
const S_IFREG: u32 = 0o100000;
const S_IFCHR: u32 = 0o020000;

/// What the world was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetCall {
    Socket(i32, i32, i32, i32),
    Bind(i32, Vec<u8>),
    Connect(i32, Vec<u8>),
    Listen(i32),
    Send(i32, Vec<u8>, Vec<u8>, i32),
    Setsockopt(i32, i32, i32, Vec<u8>),
    SetMode(i32, u32),
    SetNonblock(i32),
    Shutdown(i32, i32),
    HelperSocket(i32, i32, i32, i32),
    Ioctl(i32, u32),
    /// An accept of the listener at the first number that made the second.
    Accept(i32, i32),
}

#[derive(Clone, Debug, Default)]
struct Message {
    data: Vec<u8>,
    from: Vec<u8>,
    objs: Vec<u64>,
    creds: bool,
}

#[derive(Debug, Default)]
struct Sock {
    family: i32,
    ty: i32,
    protocol: i32,
    opts: HashMap<(i32, i32), Vec<u8>>,
    name: Option<Vec<u8>>,
    listening: bool,
    /// The connections a Unix listener's queue holds beside one, as `listen` was told.
    longest: usize,
    backlog: VecDeque<u64>,
    /// The place of the urgent byte in the bytes that wait.
    urgent: Option<usize>,
    peer: Option<u64>,
    rx: VecDeque<Message>,
    shut_rd: bool,
    shut_wr: bool,
    hung_up: bool,
    /// The bytes the socket's sends still take; `None` takes every send whole.
    room: Option<usize>,
    /// The datagrams that may wait here; one more answers its sender `EAGAIN`, unless the two are
    /// connected to each other.
    queue: Option<usize>,
    /// The error the next send, or the next receive that finds no byte, answers once, shown as
    /// `POLLERR` until then.
    error: Option<Errno>,
    /// An entry of the error queue that nobody reads: `POLLERR`, and no call answers it.
    report: bool,
    /// The connection was reset by the error a call answered: every later send answers `EPIPE`.
    reset: bool,
}

#[derive(Debug)]
enum Kind {
    Sock(Box<Sock>),
    Token,
    /// A descriptor the world does not make, by its first number.
    Other(i32),
}

#[derive(Debug)]
struct Obj {
    kind: Kind,
    /// Numbers and messages that hold it.
    refs: usize,
}

#[derive(Debug, Default)]
struct World {
    next_fd: i32,
    next_obj: u64,
    fds: HashMap<i32, u64>,
    objs: HashMap<u64, Obj>,
    names: HashMap<Vec<u8>, u64>,
    closes_seen: usize,
    helpers: usize,
    autobind: u32,
}

/// The network subsystem's scripts.
#[derive(Debug, Default)]
pub struct NetScript {
    /// The memfds made for segments: (number, name, size).
    pub memfds: Mutex<Vec<(i32, Vec<u8>, u64)>>,
    world: Mutex<World>,
    calls: Mutex<Vec<NetCall>>,
    fails: Mutex<Vec<(&'static str, Errno)>>,
    /// The changes of each number's socket, as an edge-triggered interest counts them.
    changes: Mutex<HashMap<i32, u64>>,
    /// The receives asked of each number.
    receives: Mutex<HashMap<i32, usize>>,
}

impl NetScript {
    /// What the world was asked.
    pub fn calls(&self) -> Vec<NetCall> {
        locked(&self.calls).clone()
    }

    /// The next call of `name` answers `errno`.
    pub fn fail(&self, name: &'static str, errno: Errno) {
        locked(&self.fails).push((name, errno));
    }

    /// How often number `fd` was asked for bytes: a call that turns beside its socket asks without
    /// end.
    pub fn receives(&self, fd: i32) -> usize {
        locked(&self.receives).get(&fd).copied().unwrap_or(0)
    }

    /// The changes of number `fd`'s socket so far.
    pub(super) fn changes_of(&self, fd: i32) -> u64 {
        locked(&self.changes).get(&fd).copied().unwrap_or(0)
    }

    fn failing(&self, name: &str) -> SysResult<()> {
        let mut f = locked(&self.fails);
        if let Some(i) = f.iter().position(|(n, _)| *n == name) {
            return Err(f.remove(i).1);
        }
        Ok(())
    }

    fn changed(&self, fd: i32) {
        *locked(&self.changes).entry(fd).or_default() += 1;
    }

    fn call(&self, c: NetCall) {
        locked(&self.calls).push(c);
    }

    /// The last send: data, control and flags.
    pub fn last_send(&self) -> Option<(Vec<u8>, Vec<u8>, i32)> {
        locked(&self.calls).iter().rev().find_map(|c| match c {
            NetCall::Send(_, d, c, f) => Some((d.clone(), c.clone(), *f)),
            _ => None,
        })
    }

    /// Every option set: number, level, option, value.
    pub fn options_set(&self) -> Vec<(i32, i32, i32, Vec<u8>)> {
        locked(&self.calls)
            .iter()
            .filter_map(|c| match c {
                NetCall::Setsockopt(fd, l, n, v) => Some((*fd, *l, *n, v.clone())),
                _ => None,
            })
            .collect()
    }

    /// Every bind: number and address.
    pub fn binds(&self) -> Vec<(i32, Vec<u8>)> {
        locked(&self.calls)
            .iter()
            .filter_map(|c| match c {
                NetCall::Bind(fd, a) => Some((*fd, a.clone())),
                _ => None,
            })
            .collect()
    }

    /// Every connect: number and address.
    pub fn connects(&self) -> Vec<(i32, Vec<u8>)> {
        locked(&self.calls)
            .iter()
            .filter_map(|c| match c {
                NetCall::Connect(fd, a) => Some((*fd, a.clone())),
                _ => None,
            })
            .collect()
    }

    /// The sockets helpers made: family, type, protocol.
    pub fn helper_sockets(&self) -> Vec<(i32, i32, i32)> {
        locked(&self.calls)
            .iter()
            .filter_map(|c| match c {
                NetCall::HelperSocket(_, f, t, p) => Some((*f, *t, *p)),
                _ => None,
            })
            .collect()
    }

    /// Every accept: the listener's number and the number it made.
    pub fn accepts(&self) -> Vec<(i32, i32)> {
        locked(&self.calls)
            .iter()
            .filter_map(|c| match c {
                NetCall::Accept(l, n) => Some((*l, *n)),
                _ => None,
            })
            .collect()
    }

    /// The live objects of the world.
    pub fn objects(&self) -> usize {
        locked(&self.world).objs.len()
    }

    /// The numbers of the world that are open.
    pub fn open_numbers(&self) -> usize {
        locked(&self.world).fds.len()
    }
}

impl World {
    fn new_obj(&mut self, kind: Kind) -> u64 {
        self.next_obj += 1;
        self.objs.insert(self.next_obj, Obj { kind, refs: 0 });
        self.next_obj
    }

    fn new_fd(&mut self, obj: u64) -> i32 {
        if self.next_fd == 0 {
            self.next_fd = FD_NET;
        }
        let fd = self.next_fd;
        self.next_fd += 1;
        self.fds.insert(fd, obj);
        if let Some(o) = self.objs.get_mut(&obj) {
            o.refs += 1;
        }
        fd
    }

    /// The object of a number; a number the world does not know becomes an object of its own.
    fn obj_of(&mut self, fd: i32) -> u64 {
        if let Some(&o) = self.fds.get(&fd) {
            return o;
        }
        let o = self.new_obj(Kind::Other(fd));
        self.fds.insert(fd, o);
        if let Some(obj) = self.objs.get_mut(&o) {
            obj.refs += 1;
        }
        o
    }

    fn sock(&mut self, fd: i32) -> SysResult<&mut Sock> {
        let o = *self.fds.get(&fd).ok_or(Errno::EBADF)?;
        self.sock_obj(o)
    }

    fn sock_obj(&mut self, o: u64) -> SysResult<&mut Sock> {
        match self.objs.get_mut(&o).map(|x| &mut x.kind) {
            Some(Kind::Sock(s)) => Ok(s),
            Some(_) => Err(Errno::ENOTSOCK),
            None => Err(Errno::EBADF),
        }
    }

    /// Drops one hold of an object; answers the read ends that hang up.
    fn unref(&mut self, o: u64, hangups: &mut Vec<i32>) {
        let Some(obj) = self.objs.get_mut(&o) else {
            return;
        };
        obj.refs -= 1;
        if obj.refs > 0 {
            return;
        }
        let Some(obj) = self.objs.remove(&o) else {
            return;
        };
        match obj.kind {
            Kind::Sock(s) => {
                if let Some(n) = &s.name
                    && self.names.get(n) == Some(&o)
                {
                    self.names.remove(n);
                }
                if let Some(p) = s.peer
                    && let Ok(ps) = self.sock_obj(p)
                {
                    ps.hung_up = true;
                }
                for m in s.rx {
                    for x in m.objs {
                        self.unref(x, hangups);
                    }
                }
                for b in s.backlog {
                    self.unref(b, hangups);
                }
            }
            Kind::Other(fd) if (FD_PIPES..FD_NET).contains(&fd) && (fd - FD_PIPES) % 2 == 1 => {
                hangups.push(fd - 1);
            }
            _ => {}
        }
    }

    fn numbers_of(&self, o: u64) -> Vec<i32> {
        self.fds
            .iter()
            .filter(|&(_, &x)| x == o)
            .map(|(&f, _)| f)
            .collect()
    }

    /// Whether the socket `to` takes no datagram of the socket `from` now.
    fn full(&self, to: u64, from: u64) -> bool {
        matches!(
            self.objs.get(&to),
            Some(Obj { kind: Kind::Sock(s), .. })
                if s.peer != Some(from) && s.queue.is_some_and(|most| s.rx.len() >= most)
        )
    }

    /// The readiness of every number of a socket.
    fn readiness(&self, o: u64) -> Vec<(i32, i16)> {
        let Some(Obj {
            kind: Kind::Sock(s),
            ..
        }) = self.objs.get(&o)
        else {
            return Vec::new();
        };
        let peer_full = s.ty == 2 && s.peer.is_some_and(|p| self.full(p, o));
        let mut r = if s.room == Some(0) || peer_full {
            0
        } else {
            POLLOUT
        };
        // A TCP stream shows bytes from its low mark on.
        let low = match (s.family, s.ty, s.opts.get(&(1, 18))) {
            (2 | 10, 1, Some(mark)) => usize::from(mark[0]),
            _ => 0,
        };
        let waiting: usize = s.rx.iter().map(|m| m.data.len()).sum();
        let readable = !s.rx.is_empty() && waiting >= low;
        if readable || !s.backlog.is_empty() || s.hung_up || s.shut_rd {
            r |= POLLIN;
        }
        if s.hung_up {
            r |= POLLHUP;
        }
        if s.error.is_some() || s.report {
            r |= POLLERR;
        }
        if s.reset {
            r |= POLLOUT | POLLHUP;
        }
        self.numbers_of(o).into_iter().map(|f| (f, r)).collect()
    }
}

impl TestHost {
    /// Applies the closes the host logged since the last look.
    fn sync_closes(&self, w: &mut World) -> Vec<i32> {
        let log = self.log();
        let mut hangups = Vec::new();
        for entry in log.iter().skip(w.closes_seen) {
            if let HostLog::Close(fd) = entry
                && let Some(o) = w.fds.remove(fd)
            {
                w.unref(o, &mut hangups);
            }
        }
        w.closes_seen = log.len();
        hangups
    }

    /// A close the host logged of a socket's number: applied to the world at once, so a waiter
    /// on the socket's peer sees its hang-up with no later call of the world.
    pub(super) fn net_closed(&self, fd: i32) {
        let known = locked(&self.net.world).fds.contains_key(&fd);
        if known {
            let _ = self.with_world(|_| Ok(()));
        }
    }

    /// Runs `f` on the world, then publishes every socket's readiness **under the world's
    /// lock**: two calls that publish their snapshots after the lock would race, and an older
    /// snapshot (a receive's "nothing to read") could land after a newer one (a send's data)
    /// and leave a waiter polling a socket that reads as empty for ever.
    fn with_world<T>(&self, f: impl FnOnce(&mut World) -> SysResult<T>) -> SysResult<T> {
        let mut w = locked(&self.net.world);
        let hangups = self.sync_closes(&mut w);
        let out = f(&mut w);
        let ready: Vec<(i32, i16)> = w
            .objs
            .keys()
            .copied()
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|o| w.readiness(o))
            .collect();
        for (fd, r) in ready {
            self.set_ready(fd, r);
        }
        for fd in hangups {
            self.set_ready(fd, POLLHUP);
        }
        drop(w);
        out
    }

    /// Gives socket number `fd` a room: its sends take at most `room` bytes more in all, and a
    /// send at a room of 0 answers `EAGAIN` (no `POLLOUT`); `None` takes every send whole.
    pub fn set_room(&self, fd: i32, room: Option<usize>) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.room = room;
            Ok(())
        })
    }

    /// The type of socket number `fd`.
    pub fn socket_type(&self, fd: i32) -> Option<i32> {
        self.with_world(|w| w.sock(fd).map(|s| s.ty)).ok()
    }

    /// Puts the urgent byte of socket number `fd` behind `at` of the bytes that wait.
    pub fn set_urgent(&self, fd: i32, at: usize) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.urgent = Some(at);
            Ok(())
        })
    }

    /// Lets at most `queue` datagrams wait at socket number `fd`. A sender that names it finds it
    /// full (`EAGAIN`) and stays writable itself; a socket connected to it does not.
    pub fn set_queue(&self, fd: i32, queue: Option<usize>) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.queue = queue;
            Ok(())
        })
    }

    /// Plants `errno` as socket number `fd`'s pending error: it shows `POLLERR`, and its next send
    /// answers it once and leaves the connection reset.
    pub fn plant_error(&self, fd: i32, errno: Errno) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.error = Some(errno);
            Ok(())
        })
    }

    /// Leaves an entry in socket number `fd`'s error queue: it shows `POLLERR` from now on, and no
    /// call answers it.
    pub fn plant_report(&self, fd: i32) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.report = true;
            Ok(())
        })?;
        self.net.changed(fd);
        Ok(())
    }

    /// Gives socket number `fd` the bytes `data`, as its peer's send would.
    pub fn deliver(&self, fd: i32, data: &[u8]) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.rx.push_back(Message {
                data: data.to_vec(),
                ..Message::default()
            });
            Ok(())
        })?;
        self.net.changed(fd);
        Ok(())
    }

    /// Lets socket number `fd` take every send whole from now on: a change of it.
    pub fn make_room(&self, fd: i32) -> SysResult<()> {
        self.set_room(fd, None)?;
        self.net.changed(fd);
        Ok(())
    }

    /// Ends the stream that socket number `fd` receives, as its peer's close would.
    pub fn end_stream(&self, fd: i32) -> SysResult<()> {
        self.with_world(|w| {
            w.sock(fd)?.shut_rd = true;
            Ok(())
        })?;
        self.net.changed(fd);
        Ok(())
    }

    /// The bytes that wait on socket number `fd`: a datagram socket counts its first alone.
    pub(super) fn waiting_bytes(&self, fd: i32) -> Option<usize> {
        let mut w = locked(&self.net.world);
        let s = w.sock(fd).ok()?;
        let parts = if s.ty == 1 { usize::MAX } else { 1 };
        Some(s.rx.iter().take(parts).map(|m| m.data.len()).sum())
    }

    fn make_socket(&self, family: i32, ty: i32, protocol: i32) -> SysResult<i32> {
        self.with_world(|w| {
            let o = w.new_obj(Kind::Sock(Box::new(Sock {
                family,
                ty,
                protocol,
                ..Sock::default()
            })));
            Ok(w.new_fd(o))
        })
    }
}

/// The directory number and the name of a Unix address `/proc/self/fd/<dir>/<name>`.
fn fd_path(addr: &[u8]) -> Option<(i32, &[u8])> {
    let path = addr.get(2..)?;
    let path = path.split(|&b| b == 0).next()?;
    let rest = path.strip_prefix(b"/proc/self/fd/")?;
    let slash = rest.iter().position(|&b| b == b'/')?;
    let dir = std::str::from_utf8(&rest[..slash]).ok()?.parse().ok()?;
    Some((dir, &rest[slash + 1..]))
}

fn family_only(family: i32) -> Vec<u8> {
    (family as u16).to_le_bytes().to_vec()
}

fn push_cmsg(out: &mut Vec<u8>, level: i32, ty: i32, data: &[u8]) {
    out.extend_from_slice(&((16 + data.len()) as u64).to_le_bytes());
    out.extend_from_slice(&level.to_le_bytes());
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(data);
    let pad = (8 - data.len() % 8) % 8;
    out.resize(out.len() + pad, 0);
}

fn rights_of(control: &[u8]) -> Vec<i32> {
    let mut out = Vec::new();
    let mut at = 0;
    while control.len() >= at + 16 {
        let len = u64::from_le_bytes(control[at..at + 8].try_into().unwrap_or([0; 8])) as usize;
        if len < 16 || at + len > control.len() {
            break;
        }
        let level = i32::from_le_bytes(control[at + 8..at + 12].try_into().unwrap_or([0; 4]));
        let ty = i32::from_le_bytes(control[at + 12..at + 16].try_into().unwrap_or([0; 4]));
        if level == 1 && ty == 1 {
            for c in control[at + 16..at + len].chunks_exact(4) {
                out.push(i32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            }
        }
        at += (len + 7) & !7;
    }
    out
}

impl HostNet for TestHost {
    fn ipc_memfd(&self, name: &[u8], size: u64) -> SysResult<i32> {
        let mut m = locked(&self.net.memfds);
        let fd = FD_IPC_MEMFD + m.len() as i32;
        m.push((fd, name.to_vec(), size));
        Ok(fd)
    }

    fn net_socket(&self, family: i32, ty: i32, protocol: i32) -> SysResult<i32> {
        self.net.failing("socket")?;
        let fd = self.make_socket(family, ty, protocol)?;
        self.net.call(NetCall::Socket(fd, family, ty, protocol));
        Ok(fd)
    }

    fn net_socketpair(&self, family: i32, ty: i32, protocol: i32) -> SysResult<(i32, i32)> {
        self.net.failing("socketpair")?;
        self.with_world(|w| {
            let mk = |w: &mut World| {
                w.new_obj(Kind::Sock(Box::new(Sock {
                    family,
                    ty,
                    protocol,
                    ..Sock::default()
                })))
            };
            let (a, b) = (mk(w), mk(w));
            w.sock_obj(a)?.peer = Some(b);
            w.sock_obj(b)?.peer = Some(a);
            Ok((w.new_fd(a), w.new_fd(b)))
        })
    }

    fn net_bind(&self, fd: i32, addr: &[u8]) -> SysResult<()> {
        self.net.call(NetCall::Bind(fd, addr.to_vec()));
        self.net.failing("bind")?;
        self.with_world(|w| {
            let o = *w.fds.get(&fd).ok_or(Errno::EBADF)?;
            let family = w.sock_obj(o)?.family;
            let mut name = addr.to_vec();
            if family == 1 && name.len() == 2 {
                w.autobind += 1;
                name = vec![1, 0, 0];
                name.extend_from_slice(format!("{:05x}", w.autobind).as_bytes());
            }
            if matches!(family, 2 | 10) && name.len() >= 4 && name[2..4] == [0, 0] {
                w.autobind += 1;
                name[2..4].copy_from_slice(&(40_000 + w.autobind as u16).to_be_bytes());
            }
            let s = w.sock_obj(o)?;
            if s.name.is_some() && family != 16 {
                return Err(Errno::EINVAL);
            }
            // The guest sees one owner of every socket: two that share a port may both have it.
            let shares = |s: &Sock| s.opts.get(&(1, 15)).is_some_and(|v| v[0] != 0);
            let sharing = shares(s);
            if family != 16
                && let Some(&held) = w.names.get(&name)
                && !(sharing && shares(w.sock_obj(held)?))
            {
                return Err(Errno::EADDRINUSE);
            }
            w.sock_obj(o)?.name = Some(name.clone());
            w.names.insert(name, o);
            Ok(())
        })?;
        if let Some((dir, file)) = fd_path(addr) {
            let _ = crate::fs::HostFs::mknod_at(self, dir, file, S_IFSOCK | 0o777, 0);
        }
        Ok(())
    }

    fn net_listen(&self, fd: i32, backlog: i32) -> SysResult<()> {
        self.net.call(NetCall::Listen(fd));
        self.with_world(|w| {
            let s = w.sock(fd)?;
            (s.listening, s.longest) = (true, backlog.max(0) as usize);
            Ok(())
        })
    }

    fn net_accept(&self, fd: i32) -> SysResult<(i32, Vec<u8>)> {
        let (n, addr) = self.with_world(|w| {
            let s = w.sock(fd)?;
            if !s.listening {
                return Err(Errno::EINVAL);
            }
            let server = s.backlog.pop_front().ok_or(Errno::EAGAIN)?;
            let family = s.family;
            let peer = w.sock_obj(server)?.peer;
            let addr = peer
                .and_then(|p| w.sock_obj(p).ok().and_then(|c| c.name.clone()))
                .unwrap_or_else(|| family_only(family));
            let n = w.new_fd(server);
            if let Some(o) = w.objs.get_mut(&server) {
                o.refs -= 1;
            }
            Ok((n, addr))
        })?;
        self.net.call(NetCall::Accept(fd, n));
        Ok((n, addr))
    }

    fn net_connect(&self, fd: i32, addr: &[u8]) -> SysResult<()> {
        self.net.call(NetCall::Connect(fd, addr.to_vec()));
        self.net.failing("connect")?;
        self.with_world(|w| {
            let client = *w.fds.get(&fd).ok_or(Errno::EBADF)?;
            let c = w.sock_obj(client)?;
            let (family, ty, protocol, connected) = (c.family, c.ty, c.protocol, c.peer.is_some());
            if family == 16 {
                return Ok(());
            }
            if addr.len() >= 2 && addr[..2] == [0, 0] {
                w.sock_obj(client)?.peer = None;
                return Ok(());
            }
            let target = *w.names.get(addr).ok_or(Errno::ECONNREFUSED)?;
            if ty == 2 {
                w.sock_obj(client)?.peer = Some(target);
                return Ok(());
            }
            if connected {
                return Err(Errno::EISCONN);
            }
            let listener = w.sock_obj(target)?;
            if !listener.listening || listener.shut_rd {
                return Err(Errno::ECONNREFUSED);
            }
            if family == 1 && listener.backlog.len() > listener.longest {
                return Err(Errno::EAGAIN);
            }
            let listener_name = w.sock_obj(target)?.name.clone();
            let server = w.new_obj(Kind::Sock(Box::new(Sock {
                family,
                ty,
                protocol,
                peer: Some(client),
                name: listener_name,
                ..Sock::default()
            })));
            if let Some(o) = w.objs.get_mut(&server) {
                o.refs += 1;
            }
            w.sock_obj(target)?.backlog.push_back(server);
            w.sock_obj(client)?.peer = Some(server);
            Ok(())
        })
    }

    fn net_sendmsg(&self, fd: i32, msg: &OutMsg<'_>) -> SysResult<usize> {
        self.net.call(NetCall::Send(
            fd,
            msg.data.to_vec(),
            msg.control.to_vec(),
            msg.flags,
        ));
        self.net.failing("send")?;
        self.with_world(|w| {
            let me = *w.fds.get(&fd).ok_or(Errno::EBADF)?;
            let s = w.sock_obj(me)?;
            if let Some(e) = s.error.take() {
                s.reset = true;
                return Err(e);
            }
            if s.reset || s.shut_wr {
                return Err(Errno::EPIPE);
            }
            let take = match s.room {
                Some(0) => return Err(Errno::EAGAIN),
                Some(room) => room.min(msg.data.len()),
                None => msg.data.len(),
            };
            let (ty, family, peer, from) = (
                s.ty,
                s.family,
                s.peer,
                s.name.clone().unwrap_or_else(|| family_only(s.family)),
            );
            if family == 16 {
                return Ok(msg.data.len());
            }
            let to = match msg.name {
                Some(n) if n.len() > 2 && ty == 2 => *w.names.get(n).ok_or(Errno::ECONNREFUSED)?,
                _ => peer.ok_or(Errno::ENOTCONN)?,
            };
            if !w.objs.contains_key(&to) {
                return Err(Errno::EPIPE);
            }
            if w.sock_obj(me)?.hung_up && ty != 2 {
                return Err(Errno::EPIPE);
            }
            if ty == 2 && w.full(to, me) {
                return Err(Errno::EAGAIN);
            }
            let fds = rights_of(msg.control);
            let mut objs = Vec::with_capacity(fds.len());
            for f in fds {
                let o = w.obj_of(f);
                if let Some(x) = w.objs.get_mut(&o) {
                    x.refs += 1;
                }
                objs.push(o);
            }
            let dest = w.sock_obj(to)?;
            let creds = dest
                .opts
                .get(&(1, 16))
                .is_some_and(|v| v.iter().any(|&b| b != 0));
            dest.rx.push_back(Message {
                data: msg.data[..take].to_vec(),
                from,
                objs,
                creds,
            });
            let s = w.sock_obj(me)?;
            if let Some(room) = s.room.as_mut() {
                *room -= take;
            }
            Ok(take)
        })
    }

    fn net_recvmsg(
        &self,
        fd: i32,
        len: usize,
        control: usize,
        flags: i32,
    ) -> SysResult<(usize, InMsg)> {
        *locked(&self.net.receives).entry(fd).or_default() += 1;
        self.net.failing("recv")?;
        let peek = flags & 0x2 != 0;
        self.with_world(|w| {
            let me = *w.fds.get(&fd).ok_or(Errno::EBADF)?;
            let s = w.sock_obj(me)?;
            let stream = s.ty == 1;
            let Some(front) = s.rx.front().cloned() else {
                if let Some(e) = s.error.take() {
                    s.reset = true;
                    return Err(e);
                }
                if s.reset || s.hung_up || s.shut_rd {
                    return Ok((0, InMsg::default()));
                }
                return Err(Errno::EAGAIN);
            };
            let mut m = InMsg {
                name: front.from.clone(),
                ..InMsg::default()
            };
            let (count, data, rest) = if stream {
                // A receive ends before the urgent byte, and one that starts there passes it.
                let mark = s.urgent.take().filter(|&at| at > 0);
                let n = front.data.len().min(len).min(mark.unwrap_or(len));
                s.urgent = mark.map(|at| at - n);
                (n, front.data[..n].to_vec(), front.data[n..].to_vec())
            } else {
                let n = front.data.len().min(len);
                if n < front.data.len() {
                    m.flags |= 0x20;
                }
                let count = if flags & 0x20 != 0 {
                    front.data.len()
                } else {
                    n
                };
                (count, front.data[..n].to_vec(), Vec::new())
            };
            m.data = data;
            if !peek {
                let s = w.sock_obj(me)?;
                if stream && !rest.is_empty() {
                    // The rest of a part keeps its credentials; its descriptors went.
                    if let Some(f) = s.rx.front_mut() {
                        f.data = rest;
                        f.objs.clear();
                    }
                } else {
                    s.rx.pop_front();
                }
            }
            // The control: the sentry's own credentials, then the rights that fit.
            let mut out = Vec::new();
            if front.creds && control >= 32 {
                let mut c = SENTRY_PID.to_le_bytes().to_vec();
                c.extend_from_slice(&0u32.to_le_bytes());
                c.extend_from_slice(&0u32.to_le_bytes());
                push_cmsg(&mut out, 1, 2, &c);
            }
            if !front.objs.is_empty() {
                let room = control.saturating_sub(out.len() + 16) / 4;
                let mut fds = Vec::new();
                let mut hangups = Vec::new();
                for (i, &o) in front.objs.iter().enumerate() {
                    if i < room {
                        fds.push(w.new_fd(o));
                    } else {
                        m.flags |= 0x8;
                    }
                    if !peek {
                        w.unref(o, &mut hangups);
                    }
                }
                if !fds.is_empty() {
                    let d: Vec<u8> = fds.iter().flat_map(|f| f.to_le_bytes()).collect();
                    push_cmsg(&mut out, 1, 1, &d);
                }
            }
            m.control = out;
            Ok((count, m))
        })
    }

    fn net_shutdown(&self, fd: i32, how: i32) -> SysResult<()> {
        self.net.call(NetCall::Shutdown(fd, how));
        self.with_world(|w| {
            let s = w.sock(fd)?;
            if how == 0 || how == 2 {
                s.shut_rd = true;
            }
            if how == 1 || how == 2 {
                s.shut_wr = true;
            }
            let (peer, ty) = (s.peer, s.ty);
            if peer.is_none() && s.family != 1 {
                return Err(Errno::ENOTCONN);
            }
            if (how == 1 || how == 2)
                && ty != 2
                && let Some(p) = peer
                && let Ok(ps) = w.sock_obj(p)
            {
                ps.hung_up = true;
            }
            Ok(())
        })
    }

    fn net_getsockopt(&self, fd: i32, level: i32, name: i32, value: &mut [u8]) -> SysResult<usize> {
        self.with_world(|w| {
            let s = w.sock(fd)?;
            let int = |v: i32| v.to_le_bytes().to_vec();
            let v = match (level, name) {
                (1, 3) => int(s.ty),
                (1, 39) => int(s.family),
                (1, 38) => int(s.protocol),
                (1, 30) => int(i32::from(s.listening)),
                (1, 7) => s.opts.get(&(1, 7)).cloned().unwrap_or_else(|| int(212_992)),
                // The state of `TCP_INFO`: closed by an error, or open.
                (6, 11) => vec![if s.error.is_some() || s.reset { 7 } else { 1 }],
                (270, 9) => s.opts.get(&(270, 9)).cloned().unwrap_or_default(),
                _ => s
                    .opts
                    .get(&(level, name))
                    .cloned()
                    .unwrap_or_else(|| int(0)),
            };
            let n = v.len().min(value.len());
            value[..n].copy_from_slice(&v[..n]);
            Ok(v.len())
        })
    }

    fn net_setsockopt(&self, fd: i32, level: i32, name: i32, value: &[u8]) -> SysResult<()> {
        self.net
            .call(NetCall::Setsockopt(fd, level, name, value.to_vec()));
        self.net.failing("setsockopt")?;
        self.with_world(|w| {
            let s = w.sock(fd)?;
            if level == 270 && name == 1 {
                let g = u32::from_le_bytes(value.try_into().unwrap_or([0; 4]));
                let e = s.opts.entry((270, 9)).or_insert_with(|| vec![0; 4]);
                let mut cur = u32::from_le_bytes(e[..4].try_into().unwrap_or([0; 4]));
                cur |= 1 << (g - 1);
                e[..4].copy_from_slice(&cur.to_le_bytes());
            } else {
                s.opts.insert((level, name), value.to_vec());
            }
            Ok(())
        })
    }

    fn net_getsockname(&self, fd: i32) -> SysResult<Vec<u8>> {
        self.with_world(|w| {
            let s = w.sock(fd)?;
            Ok(s.name.clone().unwrap_or_else(|| {
                if s.family == 16 {
                    vec![16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
                } else {
                    family_only(s.family)
                }
            }))
        })
    }

    fn net_getpeername(&self, fd: i32) -> SysResult<Vec<u8>> {
        self.with_world(|w| {
            let s = w.sock(fd)?;
            let family = s.family;
            let p = s.peer.ok_or(Errno::ENOTCONN)?;
            let ps = w.sock_obj(p)?;
            Ok(ps.name.clone().unwrap_or_else(|| family_only(family)))
        })
    }

    fn net_set_mode(&self, fd: i32, mode: u32) -> SysResult<()> {
        self.net.call(NetCall::SetMode(fd, mode));
        Ok(())
    }

    fn net_unix_key(&self, path: &[u8]) -> SysResult<(u64, u64)> {
        self.with_world(|w| {
            let mut name = 1u16.to_le_bytes().to_vec();
            name.extend_from_slice(path);
            name.push(0);
            let o = w.names.get(&name).ok_or(Errno::ENOENT)?;
            Ok((1, *o))
        })
    }

    fn net_file_stat(&self, fd: i32) -> SysResult<FileStat> {
        self.with_world(|w| {
            let o = w.obj_of(fd);
            let mode = match &w.objs.get(&o).map(|x| &x.kind) {
                Some(Kind::Sock(_)) => S_IFSOCK,
                Some(Kind::Other(f)) if (FD_DEVICES..FD_DEVICES + 100).contains(f) => S_IFCHR,
                Some(Kind::Other(f)) if (FD_PIPES..FD_NET).contains(f) => S_IFIFO,
                _ => S_IFREG,
            };
            Ok(FileStat {
                mode,
                dev: 1,
                ino: o,
            })
        })
    }

    fn net_set_nonblock(&self, fd: i32) -> SysResult<()> {
        self.net.call(NetCall::SetNonblock(fd));
        Ok(())
    }

    /// A pipe's write end is write-only and appends, its read end read-only; both are
    /// non-blocking, as every descriptor the sentry holds; anything else reads and writes.
    fn net_file_status(&self, fd: i32) -> SysResult<u32> {
        self.with_world(|w| {
            let o = w.obj_of(fd);
            Ok(match w.objs.get(&o).map(|x| &x.kind) {
                Some(Kind::Other(f))
                    if (FD_PIPES..FD_NET).contains(f) && (f - FD_PIPES) % 2 == 1 =>
                {
                    0o4000 | 0o2000 | 1
                }
                Some(Kind::Other(f)) if (FD_PIPES..FD_NET).contains(f) => 0o4000,
                _ => 0o4002,
            })
        })
    }

    fn net_token(&self) -> SysResult<i32> {
        self.with_world(|w| {
            let o = w.new_obj(Kind::Token);
            Ok(w.new_fd(o))
        })
    }

    fn net_netns_make(&self) -> SysResult<i32> {
        self.net.failing("netns_make")?;
        self.with_world(|w| {
            if w.helpers >= 64 {
                return Err(Errno::ENOSPC);
            }
            w.helpers += 1;
            let o = w.new_obj(Kind::Token);
            Ok(w.new_fd(o))
        })
    }

    fn net_netns_socket(
        &self,
        channel: i32,
        family: i32,
        ty: i32,
        protocol: i32,
    ) -> SysResult<i32> {
        self.net.failing("netns_socket")?;
        if family == 1 {
            return Err(Errno::EAFNOSUPPORT);
        }
        let fd = self.make_socket(family, ty, protocol)?;
        self.net
            .call(NetCall::HelperSocket(channel, family, ty, protocol));
        Ok(fd)
    }

    /// The device reads answer device index 1 for `SIOCGIFINDEX` and leave other requests'
    /// arguments as they came; each is recorded.
    fn net_ioctl(&self, fd: i32, request: u32, arg: &mut [u8]) -> SysResult<()> {
        self.net.call(NetCall::Ioctl(fd, request));
        if request == 0x8905 {
            let at = self.with_world(|w| Ok(w.sock(fd)?.urgent == Some(0)))?;
            arg[..4].copy_from_slice(&i32::from(at).to_ne_bytes());
        }
        if request == 0x8933 && arg.len() >= 20 {
            arg[16..20].copy_from_slice(&1i32.to_ne_bytes());
        }
        Ok(())
    }

    /// One record of 40 bytes, the name `lo`.
    fn net_ifconf(&self, fd: i32, buf: Option<&mut [u8]>) -> SysResult<usize> {
        self.net.call(NetCall::Ioctl(fd, 0x8912));
        let Some(b) = buf else {
            return Ok(40);
        };
        if b.len() < 40 {
            return Ok(0);
        }
        b[..2].copy_from_slice(b"lo");
        Ok(40)
    }
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;
