//! Pseudo-terminals: devpts instances and their numbering, the two sides of a terminal as open
//! files, job control, the controlling terminal and the terminal `ioctl` requests.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::fs::types::{S_IFCHR, Stat, make_dev};
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    FileRef, O_ACCMODE, O_APPEND, O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_PATH, POLLRDNORM, POLLWRNORM,
    PollSource, SentryFile, SentryKind, Sink, install, nonblocking, object_as, sentry_file,
};
use crate::io::sig::raise_group;
use crate::io::user::{land, read, read_i32};
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Errno, HostFd, POLLHUP, POLLIN, POLLOUT, POLLPRI, PollEntry, SysResult};
use crate::pseudo::tty::{ICANON, Side, TOSTOP, Terminal, Termios, VMIN, VTIME};
use crate::signals::{SIGCONT, SIGHUP, SIGTTIN, SIGTTOU, SIGWINCH};
use crate::task::cred::CAP_SYS_ADMIN;
use crate::task::pending::bit;
use crate::wait::{Deadline, WaitEnd, Watch};

// Terminal requests (x86_64).
pub const TCGETS: u32 = 0x5401;
pub const TCSETS: u32 = 0x5402;
pub const TCSETSW: u32 = 0x5403;
pub const TCSETSF: u32 = 0x5404;
pub const TCSBRK: u32 = 0x5409;
pub const TCXONC: u32 = 0x540A;
pub const TCFLSH: u32 = 0x540B;
pub const TIOCSCTTY: u32 = 0x540E;
pub const TIOCGPGRP: u32 = 0x540F;
pub const TIOCSPGRP: u32 = 0x5410;
pub const TIOCOUTQ: u32 = 0x5411;
pub const TIOCSTI: u32 = 0x5412;
pub const TIOCGWINSZ: u32 = 0x5413;
pub const TIOCSWINSZ: u32 = 0x5414;
pub const FIONREAD: u32 = 0x541B;
pub const TIOCPKT: u32 = 0x5420;
pub const TIOCNOTTY: u32 = 0x5422;
pub const TCSBRKP: u32 = 0x5425;
pub const TIOCGSID: u32 = 0x5429;
pub const TCGETS2: u32 = 0x802C_542A;
pub const TCSETS2: u32 = 0x402C_542B;
pub const TCSETSW2: u32 = 0x402C_542C;
pub const TCSETSF2: u32 = 0x402C_542D;
pub const TIOCGPTN: u32 = 0x8004_5430;
pub const TIOCSPTLCK: u32 = 0x4004_5431;
pub const TIOCGPTLCK: u32 = 0x8004_5439;
pub const TIOCGPTPEER: u32 = 0x5441;

/// The pts major and the device of terminal `n`.
pub const PTS_MAJOR: u32 = 136;
/// A terminal writer's retry while its room mirror says nothing: 10 ms.
pub const WRITER_RETRY_NS: u64 = 10_000_000;
/// The most terminals of an instance.
pub const MAX_TERMINALS: u32 = 1 << 20;

/// The hang-ups the masters' last closes queued: foreground groups that get `SIGHUP` and
/// `SIGCONT` at the end of some thread's call.
#[derive(Debug)]
pub struct Hangups {
    groups: Lock<Vec<i32>>,
    queued: AtomicU64,
}

impl Default for Hangups {
    fn default() -> Hangups {
        Hangups {
            groups: Lock::with_class(Vec::new(), "pseudo::pty hangups"),
            queued: AtomicU64::new(0),
        }
    }
}

impl Hangups {
    #[track_caller]
    fn queue(&self, pgid: i32) {
        self.groups.lock().push(pgid);
        self.queued.fetch_add(1, Ordering::Release);
    }

    /// Sends the queued hang-ups, holding no lock; one load while none is queued.
    #[inline]
    pub fn deliver(&self, kernel: &Kernel) {
        if self.queued.load(Ordering::Acquire) == 0 {
            return;
        }
        self.deliver_queued(kernel);
    }

    #[cold]
    #[inline(never)]
    fn deliver_queued(&self, kernel: &Kernel) {
        let groups = std::mem::take(&mut *self.groups.lock());
        self.queued.fetch_sub(groups.len() as u64, Ordering::AcqRel);
        for pgid in groups {
            raise_group(kernel, pgid, SIGHUP);
            raise_group(kernel, pgid, SIGCONT);
        }
    }
}

/// The options of a devpts instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub ptmxmode: u32,
    pub mode: u32,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub max: u32,
}

impl Options {
    /// The first instance's: `ptmx` 0666, nodes 0620 of group 5.
    pub fn first() -> Options {
        Options {
            ptmxmode: 0o666,
            mode: 0o620,
            uid: None,
            gid: Some(5),
            max: MAX_TERMINALS,
        }
    }

    /// The defaults of a new instance: `ptmx` 0, nodes 0600.
    pub fn new_instance() -> Options {
        Options {
            ptmxmode: 0,
            mode: 0o600,
            uid: None,
            gid: None,
            max: MAX_TERMINALS,
        }
    }

    /// Parses a mount's options: `ptmxmode`, `mode` (octal), `uid`, `gid`, `max` (at most 2^20),
    /// `newinstance`; any other `EINVAL`.
    pub fn parse(text: &[u8]) -> SysResult<Options> {
        let mut o = Options::new_instance();
        for opt in text.split(|&b| b == b',').filter(|o| !o.is_empty()) {
            let (key, value) = match opt.iter().position(|&b| b == b'=') {
                Some(i) => (&opt[..i], Some(&opt[i + 1..])),
                None => (opt, None),
            };
            let num = |radix: u32| -> SysResult<u64> {
                let v = value.ok_or(Errno::EINVAL)?;
                let s = std::str::from_utf8(v).map_err(|_| Errno::EINVAL)?;
                u64::from_str_radix(s, radix).map_err(|_| Errno::EINVAL)
            };
            match key {
                b"newinstance" if value.is_none() => {}
                b"ptmxmode" => o.ptmxmode = (num(8)? & 0o7777) as u32,
                b"mode" => o.mode = (num(8)? & 0o7777) as u32,
                b"uid" => o.uid = Some(u32::try_from(num(10)?).map_err(|_| Errno::EINVAL)?),
                b"gid" => o.gid = Some(u32::try_from(num(10)?).map_err(|_| Errno::EINVAL)?),
                b"max" => {
                    let m = num(10)?;
                    if m > u64::from(MAX_TERMINALS) {
                        return Err(Errno::EINVAL);
                    }
                    o.max = m as u32;
                }
                _ => return Err(Errno::EINVAL),
            }
        }
        Ok(o)
    }
}

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(0);

/// A devpts instance: its options and its terminals by index.
#[derive(Debug)]
pub struct Devpts {
    id: u64,
    /// The instance's number: 0 the first, else the one its mount was given.
    number: u32,
    pub options: Options,
    terminals: Lock<BTreeMap<u32, Arc<Terminal>>>,
    hangups: Arc<Hangups>,
}

impl Devpts {
    pub fn new(number: u32, options: Options, hangups: Arc<Hangups>) -> Arc<Devpts> {
        Arc::new(Devpts {
            id: NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed),
            number,
            options,
            terminals: Lock::with_class(BTreeMap::new(), "pseudo::pty terminals"),
            hangups,
        })
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The instance's number, which names its tree and its device.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// The live nodes: a node exists while its master is open.
    #[track_caller]
    pub fn indexes(&self) -> Vec<u32> {
        self.terminals
            .lock()
            .iter()
            .filter(|(_, t)| !t.lock().master_closed)
            .map(|(i, _)| *i)
            .collect()
    }

    /// The terminal of index `n` whose master is open.
    #[track_caller]
    pub fn terminal(&self, n: u32) -> Option<Arc<Terminal>> {
        let t = self.terminals.lock().get(&n).cloned()?;
        let open = !t.lock().master_closed;
        open.then_some(t)
    }

    /// A new terminal at the lowest free index, after the terminals nothing holds are dropped:
    /// `ENOSPC` past `max`.
    pub fn allocate(
        &self,
        host: &Arc<dyn crate::platform::Host>,
        owner: (u32, u32),
    ) -> SysResult<Arc<Terminal>> {
        let mut terminals = self.terminals.lock();
        terminals.retain(|_, t| !t.idle());
        let mut n = 0u32;
        while terminals.contains_key(&n) {
            n += 1;
        }
        if n >= self.options.max {
            return Err(Errno::ENOSPC);
        }
        let uid = self.options.uid.unwrap_or(owner.0);
        let gid = self.options.gid.unwrap_or(owner.1);
        let t = Terminal::new(host, self.id, n, (uid, gid, self.options.mode))?;
        terminals.insert(n, Arc::clone(&t));
        Ok(t)
    }

    /// The hang-up queue.
    pub fn hangups(&self) -> &Arc<Hangups> {
        &self.hangups
    }
}

/// The device of terminal `n`.
pub fn pts_dev(n: u32) -> u64 {
    make_dev(PTS_MAJOR + (n >> 8), n & 0xff)
}

/// One open file's side of a terminal.
#[derive(Debug)]
pub struct PtySide {
    pub terminal: Arc<Terminal>,
    pub side: Side,
    devpts: Weak<Devpts>,
}

impl PtySide {
    /// Opens a side: its count goes up, and the open file's end takes it down.
    pub fn open(terminal: Arc<Terminal>, side: Side, devpts: &Arc<Devpts>) -> Arc<PtySide> {
        terminal.opened(side);
        Arc::new(PtySide {
            terminal,
            side,
            devpts: Arc::downgrade(devpts),
        })
    }
}

/// The calling process's controlling terminal.
pub fn controlling(ctx: &ThreadContext) -> Option<Arc<Terminal>> {
    ctx.process.state.lock().pseudo.tty.clone()
}

/// Whether `t` is the caller's controlling terminal.
fn is_controlling(ctx: &ThreadContext, t: &Arc<Terminal>) -> bool {
    controlling(ctx).is_some_and(|c| Arc::ptr_eq(&c, t))
}

/// Whether process group `pgid` is orphaned: no live member has a parent in another group of the
/// same session (a parent that is the sentry's process 1 counts for nothing).
pub fn orphaned(kernel: &Kernel, pgid: i32) -> bool {
    let init = kernel.init();
    for p in crate::io::sig::group_members(kernel, pgid) {
        let (parent, sid) = {
            let s = p.state.lock();
            (s.parent.upgrade(), s.sid)
        };
        let Some(parent) = parent else {
            continue;
        };
        if Arc::ptr_eq(&parent, init) {
            continue;
        }
        let (ppgid, psid) = {
            let s = parent.state.lock();
            (s.pgid, s.sid)
        };
        if ppgid != pgid && psid == sid {
            return false;
        }
    }
    true
}

/// What job control lets a call do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Go,
    Signal,
    Refuse,
}

/// Job control on the caller's controlling terminal, when its foreground group is set and is
/// not the caller's: a read raises `SIGTTIN` (`EIO` when the signal is ignored or blocked, or
/// the group is orphaned); a change raises `SIGTTOU` (it goes on when the signal is ignored or
/// blocked; `EIO` for an orphaned group).
fn job_control(ctx: &ThreadContext, t: &Arc<Terminal>, read: bool) -> SysResult<()> {
    if !is_controlling(ctx, t) {
        return Ok(());
    }
    let fg = t.foreground();
    let pgid = ctx.process.state.lock().pgid;
    if fg <= 0 || fg == pgid {
        return Ok(());
    }
    let signo = if read { SIGTTIN } else { SIGTTOU };
    let blocked = ctx.thread.signals.blocked.load(Ordering::SeqCst) & bit(signo) != 0;
    let ignored = blocked
        || crate::signals::action_of(&ctx.process, signo).handler == crate::signals::SIG_IGN;
    let job = match (read, ignored) {
        (true, true) => Job::Refuse,
        (false, true) => Job::Go,
        _ if orphaned(&ctx.kernel, pgid) => Job::Refuse,
        _ => Job::Signal,
    };
    match job {
        Job::Go => Ok(()),
        Job::Refuse => Err(Errno::EIO),
        Job::Signal => {
            raise_group(&ctx.kernel, pgid, signo);
            Err(Errno::ERESTARTSYS)
        }
    }
}

/// Waits on one mirror until it is readable, the deadline passes, or an interrupt.
fn wait_mirror(ctx: &ThreadContext, fd: i32, deadline: Option<Deadline>) -> Result<(), WaitEnd> {
    let mut set = vec![PollEntry {
        fd,
        events: POLLIN,
        revents: 0,
    }];
    ctx.thread
        .block_until(ctx.kernel.host(), deadline, Watch::Fds(&mut set), |seen| {
            seen.iter().any(|e| e.revents != 0).then_some(())
        })
}

fn now(ctx: &ThreadContext) -> u64 {
    crate::platform::monotonic_ns(&**ctx.kernel.host())
}

impl PtySide {
    fn slave_read(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
    ) -> SysResult<usize> {
        let t = &self.terminal;
        job_control(ctx, t, true)?;
        if count == 0 {
            return Ok(0);
        }
        let (mirror, _) = t.mirrors_of(Side::Slave);
        let termios = t.lock().termios;
        if termios.lflag & ICANON != 0 {
            loop {
                if let Some(n) = t.slave_take(sink, count)? {
                    return Ok(n);
                }
                if t.lock().master_closed {
                    return Ok(0);
                }
                if nonblocking(file) {
                    return Err(Errno::EAGAIN);
                }
                match wait_mirror(ctx, mirror, None) {
                    Ok(()) | Err(WaitEnd::Timeout) => {}
                    Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTSYS),
                    Err(WaitEnd::Error(e)) => return Err(e),
                }
            }
        }
        // Non-canonical: `VMIN` and `VTIME` as the kernel serves them.
        let vmin = usize::from(termios.cc[VMIN]);
        let tick = u64::from(termios.cc[VTIME]) * 100_000_000;
        let need = vmin.max(1).min(count);
        let mut deadline = (vmin == 0).then(|| now(ctx) + tick);
        let mut got = 0usize;
        loop {
            if let Some(n) = t.slave_take(sink, count - got)? {
                got += n;
            }
            if t.lock().master_closed || got >= need {
                return Ok(got);
            }
            if got > 0 && tick > 0 {
                deadline = Some(now(ctx) + tick);
            }
            if t.lock().slave_ready() {
                continue;
            }
            if nonblocking(file) {
                return if got > 0 { Ok(got) } else { Err(Errno::EAGAIN) };
            }
            if deadline.is_some_and(|d| now(ctx) >= d) {
                return Ok(got);
            }
            let d = deadline.map(|at_ns| Deadline {
                at_ns,
                slack: false,
            });
            match wait_mirror(ctx, mirror, d) {
                Ok(()) => {}
                Err(WaitEnd::Timeout) => return Ok(got),
                Err(WaitEnd::Interrupted) => {
                    return if got > 0 {
                        Ok(got)
                    } else {
                        Err(Errno::ERESTARTSYS)
                    };
                }
                Err(WaitEnd::Error(e)) => return Err(e),
            }
        }
    }

    fn master_read(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
    ) -> SysResult<usize> {
        let t = &self.terminal;
        let (mirror, _) = t.mirrors_of(Side::Master);
        loop {
            match t.master_read(sink, count) {
                Err(e) if e == Errno::EAGAIN && !nonblocking(file) => {}
                other => return other,
            }
            match wait_mirror(ctx, mirror, None) {
                Ok(()) | Err(WaitEnd::Timeout) => {}
                Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTSYS),
                Err(WaitEnd::Error(e)) => return Err(e),
            }
        }
    }

    fn master_write(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        data: &[u8],
    ) -> SysResult<usize> {
        let t = &self.terminal;
        let (_, room) = t.mirrors_of(Side::Master);
        let mut done = 0;
        loop {
            let (n, signals) = t.master_write(&data[done..]);
            done += n;
            let fg = t.live_foreground();
            for signo in signals {
                raise_group(&ctx.kernel, fg, signo);
            }
            if done == data.len() {
                return Ok(done);
            }
            if nonblocking(file) {
                return if done > 0 {
                    Ok(done)
                } else {
                    Err(Errno::EAGAIN)
                };
            }
            let d = Deadline {
                at_ns: now(ctx) + WRITER_RETRY_NS,
                slack: false,
            };
            match wait_mirror(ctx, room, Some(d)) {
                Ok(()) | Err(WaitEnd::Timeout) => {}
                Err(WaitEnd::Interrupted) => {
                    return if done > 0 {
                        Ok(done)
                    } else {
                        Err(Errno::ERESTARTSYS)
                    };
                }
                Err(WaitEnd::Error(e)) => return Err(e),
            }
        }
    }

    fn slave_write(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        data: &[u8],
    ) -> SysResult<usize> {
        let t = &self.terminal;
        if t.lock().termios.lflag & TOSTOP != 0 {
            job_control(ctx, t, false)?;
        }
        let (_, room) = t.mirrors_of(Side::Slave);
        let mut done = 0;
        loop {
            done += t.slave_write(&data[done..])?;
            if done == data.len() {
                return Ok(done);
            }
            if nonblocking(file) {
                return if done > 0 {
                    Ok(done)
                } else {
                    Err(Errno::EAGAIN)
                };
            }
            match wait_mirror(ctx, room, None) {
                Ok(()) | Err(WaitEnd::Timeout) => {}
                Err(WaitEnd::Interrupted) => {
                    return if done > 0 {
                        Ok(done)
                    } else {
                        Err(Errno::ERESTARTSYS)
                    };
                }
                Err(WaitEnd::Error(e)) => return Err(e),
            }
        }
    }
}

impl SentryFile for PtySide {
    fn kind(&self) -> SentryKind {
        match self.side {
            Side::Master => SentryKind::Master,
            Side::Slave => SentryKind::Slave,
        }
    }

    fn read(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        match self.side {
            Side::Master => self.master_read(ctx, file, sink, count),
            Side::Slave => self.slave_read(ctx, file, sink, count),
        }
    }

    fn write(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        data: &[u8],
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        match self.side {
            Side::Master => self.master_write(ctx, file, data),
            Side::Slave => self.slave_write(ctx, file, data),
        }
    }

    fn poll_source(&self) -> PollSource {
        let (read, room) = self.terminal.mirrors_of(self.side);
        PollSource::Terminal { read, room }
    }

    fn ready(&self, events: i16) -> Option<i16> {
        let s = self.terminal.lock();
        let mut r = 0;
        match self.side {
            Side::Slave => {
                if s.slave_ready() || s.master_closed {
                    r |= POLLIN;
                }
                if s.output_room() && !s.master_closed {
                    r |= POLLOUT;
                }
                if s.master_closed {
                    r |= POLLHUP;
                }
            }
            Side::Master => {
                if !s.output.is_empty() {
                    r |= POLLIN;
                }
                if s.packet && s.status != 0 {
                    r |= (POLLPRI | POLLIN | POLLRDNORM) & events;
                }
                if s.flip.len() < crate::pseudo::tty::FLIP_MAX {
                    r |= POLLOUT;
                }
                if s.slave_closed && s.output.is_empty() {
                    r |= POLLHUP | ((POLLOUT | POLLWRNORM) & events);
                }
            }
        }
        Some(r)
    }

    fn ioctl(
        &self,
        ctx: &mut ThreadContext,
        file: &FileRef,
        request: u32,
        arg: u64,
    ) -> SysResult<u64> {
        ioctl(ctx, self, file, request, arg)
    }

    fn gives_splice(&self) -> bool {
        true
    }

    fn takes_splice(&self) -> bool {
        true
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        match self.side {
            Side::Master => b"/dev/ptmx".to_vec(),
            Side::Slave => format!("/dev/pts/{}", self.terminal.index()).into_bytes(),
        }
    }

    fn stat(&self) -> SysResult<Stat> {
        let (uid, gid, mode) = *self.terminal.node.lock();
        // The node's identity, as a stat of the path the file's link names answers it.
        Ok(match self.side {
            Side::Master => {
                let (dev, ino) = super::trees::ptmx_identity();
                Stat {
                    dev,
                    ino,
                    nlink: 1,
                    mode: S_IFCHR | 0o666,
                    rdev: make_dev(5, 2),
                    blksize: 4096,
                    ..Stat::default()
                }
            }
            Side::Slave => {
                let instance = self.devpts.upgrade().map_or(0, |d| d.number());
                let (dev, ino) = super::trees::pts_identity(instance, self.terminal.index());
                Stat {
                    dev,
                    ino,
                    nlink: 1,
                    mode: S_IFCHR | mode,
                    uid,
                    gid,
                    rdev: pts_dev(self.terminal.index()),
                    blksize: 1024,
                    ..Stat::default()
                }
            }
        })
    }

    fn released(&self) {
        if self.terminal.closed(self.side) {
            let fg = self.terminal.live_foreground();
            if fg > 0
                && let Some(d) = self.devpts.upgrade()
            {
                d.hangups().queue(fg);
            }
        }
    }
}

/// The status of a terminal side's open file: the access mode, `O_APPEND` and `O_NONBLOCK`.
fn side_status(flags: u32) -> u32 {
    flags & (O_ACCMODE | O_APPEND | O_NONBLOCK)
}

/// Opens `/dev/ptmx` of `devpts`: a new terminal, locked, its master side's open file.
pub fn open_master(
    ctx: &mut ThreadContext,
    devpts: &Arc<Devpts>,
    flags: u32,
) -> SysResult<FileRef> {
    let creds = ctx.creds();
    let t = devpts.allocate(ctx.kernel.host(), (creds.fsuid, creds.fsgid))?;
    let side = PtySide::open(t, Side::Master, devpts);
    Ok(sentry_file(
        FileKind::Terminal,
        side_status(flags),
        side,
        Some(Arc::from(&b"/dev/ptmx"[..])),
    ))
}

/// Opens a slave: `EIO` while the terminal is locked. Without `O_NOCTTY` it becomes the
/// controlling terminal of a session leader that has none, when no session holds it and the
/// open's access mode reads.
pub fn open_slave(
    ctx: &mut ThreadContext,
    devpts: &Arc<Devpts>,
    t: &Arc<Terminal>,
    flags: u32,
) -> SysResult<FileRef> {
    if t.is_locked() {
        return Err(Errno::EIO);
    }
    let side = PtySide::open(Arc::clone(t), Side::Slave, devpts);
    let path = format!("/dev/pts/{}", t.index()).into_bytes();
    let file = sentry_file(
        FileKind::Terminal,
        side_status(flags),
        side,
        Some(Arc::from(path.as_slice())),
    );
    if flags & O_NOCTTY == 0 && file.readable() {
        take_controlling(ctx, t, false);
    }
    Ok(file)
}

/// Makes `t` the controlling terminal of the caller's session when the caller leads a session
/// that has none and no session holds `t` (or `steal`). Answers whether it did.
fn take_controlling(ctx: &ThreadContext, t: &Arc<Terminal>, steal: bool) -> bool {
    let pid = ctx.process.id();
    let (sid, pgid, has) = {
        let s = ctx.process.state.lock();
        (s.sid, s.pgid, s.pseudo.tty.is_some())
    };
    if sid != pid || has {
        return false;
    }
    let holder = t.session();
    if holder != 0 && holder != sid && !steal {
        return false;
    }
    if holder != 0 && holder != sid {
        drop_session(&ctx.kernel, holder, t);
    }
    t.set_session(sid);
    t.set_foreground(pgid);
    ctx.process.state.lock().pseudo.tty = Some(Arc::clone(t));
    true
}

/// The end of session leader `sid` that holds `t`: every process of the session loses it, and
/// the terminal keeps no session and no foreground group.
pub fn leave_session(kernel: &Kernel, sid: i32, t: &Arc<Terminal>) {
    drop_session(kernel, sid, t);
    t.set_session(0);
    t.set_foreground(0);
}

/// Every process of session `sid` loses `t` as its controlling terminal.
fn drop_session(kernel: &Kernel, sid: i32, t: &Arc<Terminal>) {
    let all: Vec<_> = kernel.table.lock().processes().cloned().collect();
    for p in all {
        let mut s = p.state.lock();
        if s.sid == sid && s.pseudo.tty.as_ref().is_some_and(|c| Arc::ptr_eq(c, t)) {
            s.pseudo.tty = None;
        }
    }
}

/// Step 8 of a spawn: a terminal of (rows, columns) in the first devpts instance, unlocked, the
/// process's controlling terminal, and the process its session's foreground group.
pub fn make_spawn_terminal(
    kernel: &Kernel,
    process: &Arc<crate::task::Process>,
    devpts: &Arc<Devpts>,
    size: (u16, u16),
) -> SysResult<Arc<Terminal>> {
    let creds = process.credentials();
    let t = devpts.allocate(kernel.host(), (creds.fsuid, creds.fsgid))?;
    t.set_locked(false);
    t.change(|s| s.winsize = [size.0, size.1, 0, 0]);
    let mut s = process.state.lock();
    t.set_session(s.sid);
    t.set_foreground(s.pgid);
    s.pseudo.tty = Some(Arc::clone(&t));
    Ok(t)
}

/// Step 8 of a spawn with a terminal: the terminal of [`make_spawn_terminal`], its slave as
/// descriptors 0, 1 and 2 of `files` (read-write), and the agent's input and output pipes kept
/// for the pump.
pub fn make_spawn_terminal_files(
    kernel: &Kernel,
    process: &Arc<crate::task::Process>,
    files: &crate::fs::FdTable,
    size: (u16, u16),
    pipes: Option<(HostFd, HostFd)>,
) -> SysResult<Arc<Terminal>> {
    let devpts = &kernel.pseudo.devpts;
    let t = make_spawn_terminal(kernel, process, devpts, size)?;
    let side = PtySide::open(Arc::clone(&t), Side::Slave, devpts);
    let path = format!("/dev/pts/{}", t.index()).into_bytes();
    let slave = sentry_file(
        FileKind::Terminal,
        crate::io::file::O_RDWR,
        side,
        Some(Arc::from(path.as_slice())),
    );
    for n in 0..3 {
        drop(files.set(n, Arc::clone(&slave), false));
    }
    *t.agent_pipes.lock() = pipes;
    Ok(t)
}

/// Starts the pump of a spawned terminal on a sentry thread of its own, once.
pub fn start_pump(kernel: &Arc<Kernel>, t: &Arc<Terminal>) -> SysResult<()> {
    let Some((input, output)) = t.agent_pipes.lock().take() else {
        return Ok(());
    };
    let k = Arc::clone(kernel);
    let term = Arc::clone(t);
    kernel
        .host()
        .spawn(Box::new(move || pump(&k, &term, &input, &output)))
}

/// The bytes the pump moves in one read.
const PUMP_CHUNK: usize = 4096;

/// The terminal pump: it moves the agent's input pipe into the terminal as master writes,
/// holding the bytes the terminal has not taken and reading no more until there is room (the
/// signals the line discipline makes go to the live foreground group); it moves the master's
/// output to the output pipe, waiting for `POLLOUT`. It ends when the master reads empty (the
/// slave closed and no output waits) or a write fails; then the pipes close and the master's
/// end hangs the terminal up.
pub fn pump(kernel: &Arc<Kernel>, t: &Arc<Terminal>, input: &HostFd, output: &HostFd) {
    let host = Arc::clone(kernel.host());
    let master = sentry_file(
        FileKind::Terminal,
        crate::io::file::O_RDWR,
        PtySide::open(Arc::clone(t), Side::Master, &kernel.pseudo.devpts),
        None,
    );
    let (mread, mroom) = t.mirrors_of(Side::Master);
    let mut inbuf: Vec<u8> = Vec::new();
    let mut outbuf: Vec<u8> = Vec::new();
    let mut input_open = true;
    loop {
        if !inbuf.is_empty() {
            let (n, signals) = t.master_write(&inbuf);
            inbuf.drain(..n);
            let fg = t.live_foreground();
            for signo in signals {
                raise_group(kernel, fg, signo);
            }
        }
        if inbuf.is_empty() && input_open {
            let mut b = vec![0u8; PUMP_CHUNK];
            match host.io_read(input.raw(), &mut b, None) {
                Ok(0) => input_open = false,
                Ok(n) => {
                    inbuf.extend_from_slice(&b[..n]);
                    continue;
                }
                Err(e) if e == Errno::EAGAIN || e == Errno::EINTR => {}
                Err(_) => input_open = false,
            }
        }
        if outbuf.is_empty() {
            let mut sink = crate::io::file::BufSink {
                buf: &mut outbuf,
                limit: 65_536,
            };
            match t.master_read(&mut sink, 65_536) {
                Ok(_) => {}
                Err(e) if e == Errno::EAGAIN => {}
                Err(_) => break,
            }
        }
        if !outbuf.is_empty() {
            match host.io_write(output.raw(), &outbuf, None) {
                Ok(n) => {
                    outbuf.drain(..n);
                    continue;
                }
                Err(e) if e == Errno::EAGAIN || e == Errno::EINTR => {}
                Err(_) => break,
            }
        }
        let mut fds = Vec::with_capacity(3);
        if input_open && inbuf.is_empty() {
            fds.push(PollEntry {
                fd: input.raw(),
                events: POLLIN,
                revents: 0,
            });
        }
        if !inbuf.is_empty() {
            fds.push(PollEntry {
                fd: mroom,
                events: POLLIN,
                revents: 0,
            });
        }
        fds.push(if outbuf.is_empty() {
            PollEntry {
                fd: mread,
                events: POLLIN,
                revents: 0,
            }
        } else {
            PollEntry {
                fd: output.raw(),
                events: POLLOUT,
                revents: 0,
            }
        });
        if let Err(e) = host.poll(&mut fds, None)
            && e != Errno::EINTR
        {
            break;
        }
    }
    drop(master);
    crate::pseudo::deliver_hangups(kernel);
}

fn put_i32(ctx: &ThreadContext, arg: u64, v: i32) -> SysResult<u64> {
    land(ctx, arg, &v.to_ne_bytes())?;
    Ok(0)
}

/// The terminal requests.
fn ioctl(
    ctx: &mut ThreadContext,
    side: &PtySide,
    file: &FileRef,
    request: u32,
    arg: u64,
) -> SysResult<u64> {
    let t = &side.terminal;
    let slave = side.side == Side::Slave;
    // A slave whose master closed answers every request `EIO` (`TIOCSPGRP` `ENOTTY`).
    if slave && t.lock().master_closed {
        return Err(if request == TIOCSPGRP {
            Errno::ENOTTY
        } else {
            Errno::EIO
        });
    }
    match request {
        TCGETS | TCGETS2 => {
            let termios = t.lock().termios;
            land(ctx, arg, &termios.to_bytes(request == TCGETS2))?;
            Ok(0)
        }
        TCSETS | TCSETSW | TCSETSF | TCSETS2 | TCSETSW2 | TCSETSF2 => {
            job_control(ctx, t, false)?;
            let two = matches!(request, TCSETS2 | TCSETSW2 | TCSETSF2);
            let mut b = vec![0u8; if two { 44 } else { 36 }];
            read(ctx, arg, &mut b)?;
            let keep = t.lock().termios;
            let new = Termios::from_bytes(&b, &keep);
            t.set_termios(new, matches!(request, TCSETSF | TCSETSF2));
            Ok(0)
        }
        TIOCGWINSZ => {
            let w = t.lock().winsize;
            let mut b = [0u8; 8];
            for (i, v) in w.iter().enumerate() {
                b[i * 2..i * 2 + 2].copy_from_slice(&v.to_ne_bytes());
            }
            land(ctx, arg, &b)?;
            Ok(0)
        }
        TIOCSWINSZ => {
            let mut b = [0u8; 8];
            read(ctx, arg, &mut b)?;
            let w = [
                u16::from_ne_bytes([b[0], b[1]]),
                u16::from_ne_bytes([b[2], b[3]]),
                u16::from_ne_bytes([b[4], b[5]]),
                u16::from_ne_bytes([b[6], b[7]]),
            ];
            let changed = t.change(|s| std::mem::replace(&mut s.winsize, w) != w);
            if changed {
                raise_group(&ctx.kernel, t.live_foreground(), SIGWINCH);
            }
            Ok(0)
        }
        TIOCGPGRP | TIOCGSID => {
            if slave && !is_controlling(ctx, t) {
                return Err(Errno::ENOTTY);
            }
            let v = if request == TIOCGPGRP {
                t.foreground()
            } else {
                t.session()
            };
            if request == TIOCGSID && v == 0 {
                return Err(Errno::ENOTTY);
            }
            // As the caller's namespace shows it: an interactive shell compares it with its own
            // group, and stops itself until the two are equal.
            let shown = crate::proc::ids::local(ctx, v);
            put_i32(ctx, arg, shown)
        }
        TIOCSPGRP => {
            match job_control(ctx, t, false) {
                Err(e) if e == Errno::EIO => return Err(Errno::ENOTTY),
                Err(e) => return Err(e),
                Ok(()) => {}
            }
            let pgid = read_i32(ctx, arg)?;
            if pgid < 0 {
                return Err(Errno::EINVAL);
            }
            let sid = ctx.process.state.lock().sid;
            if !is_controlling(ctx, t) || t.session() != sid {
                return Err(Errno::ENOTTY);
            }
            // The group as the caller's namespace names it.
            let pgid = ctx.process.pidns().global_id(pgid).ok_or(Errno::ESRCH)?;
            let members = crate::io::sig::group_members(&ctx.kernel, pgid);
            if members.is_empty() {
                return Err(Errno::ESRCH);
            }
            if !members.iter().any(|p| p.state.lock().sid == sid) {
                return Err(Errno::EPERM);
            }
            t.set_foreground(pgid);
            Ok(0)
        }
        TIOCSCTTY => {
            let pid = ctx.process.id();
            let (sid, has) = {
                let s = ctx.process.state.lock();
                (s.sid, s.pseudo.tty.clone())
            };
            if let Some(c) = &has
                && Arc::ptr_eq(c, t)
                && sid == pid
            {
                return Ok(0);
            }
            if sid != pid || has.is_some() {
                return Err(Errno::EPERM);
            }
            let admin = ctx.creds().has(CAP_SYS_ADMIN);
            if !file.readable() && !admin {
                return Err(Errno::EPERM);
            }
            let holder = t.session();
            let steal = holder != 0 && holder != sid;
            if steal && !(arg as i32 == 1 && admin) {
                return Err(Errno::EPERM);
            }
            take_controlling(ctx, t, steal);
            Ok(0)
        }
        TIOCNOTTY => {
            if !slave || !is_controlling(ctx, t) {
                return Err(Errno::ENOTTY);
            }
            let (pid, sid) = (ctx.process.id(), ctx.process.state.lock().sid);
            if sid == pid {
                let fg = t.live_foreground();
                raise_group(&ctx.kernel, fg, SIGHUP);
                raise_group(&ctx.kernel, fg, SIGCONT);
                drop_session(&ctx.kernel, sid, t);
                t.set_session(0);
                t.set_foreground(0);
            } else {
                ctx.process.state.lock().pseudo.tty = None;
            }
            Ok(0)
        }
        TIOCPKT => {
            if slave {
                return Err(Errno::ENOTTY);
            }
            let on = read_i32(ctx, arg)? != 0;
            t.change(|s| {
                s.packet = on;
                s.status = 0;
            });
            Ok(0)
        }
        TIOCGPTN => {
            if slave {
                return Err(Errno::ENOTTY);
            }
            put_i32(ctx, arg, t.index() as i32)
        }
        TIOCSPTLCK => {
            if slave {
                return Err(Errno::ENOTTY);
            }
            t.set_locked(read_i32(ctx, arg)? != 0);
            Ok(0)
        }
        TIOCGPTLCK => {
            if slave {
                return Err(Errno::ENOTTY);
            }
            put_i32(ctx, arg, i32::from(t.is_locked()))
        }
        TIOCGPTPEER => {
            if slave {
                return Err(Errno::EIO);
            }
            let flags = arg as u32;
            if flags & O_PATH != 0 || flags >> 23 != 0 {
                return Err(Errno::EINVAL);
            }
            if t.is_locked() {
                return Err(Errno::EIO);
            }
            let Some(devpts) = side.devpts.upgrade() else {
                return Err(Errno::EIO);
            };
            if !crate::fs::fd::number_free(ctx) {
                return Err(Errno::EMFILE);
            }
            let peer = open_slave(ctx, &devpts, t, flags)?;
            let n = install(ctx, &peer, flags & O_CLOEXEC != 0)?;
            Ok(n as u64)
        }
        TIOCOUTQ => put_i32(ctx, arg, 0),
        FIONREAD => {
            let n = {
                let s = t.lock();
                if slave {
                    s.ready_count()
                } else {
                    s.output.len()
                }
            };
            put_i32(ctx, arg, n as i32)
        }
        TCFLSH => {
            if slave {
                job_control(ctx, t, false)?;
            }
            t.flush(side.side, arg as u32)?;
            Ok(0)
        }
        TCSBRK | TCSBRKP => {
            if slave {
                job_control(ctx, t, false)?;
            }
            Ok(0)
        }
        TCXONC => Err(Errno::ENOTTY),
        TIOCSTI => Err(Errno::EPERM),
        _ => Err(Errno::ENOTTY),
    }
}

/// The terminal of an open file and its side.
pub fn side_of(file: &OpenFile) -> Option<&PtySide> {
    object_as::<PtySide>(file)
}

/// `/dev/tty`: a new slave of the caller's controlling terminal; `ENXIO` with none.
pub fn open_tty(ctx: &mut ThreadContext, devpts: &Arc<Devpts>, flags: u32) -> SysResult<FileRef> {
    let Some(t) = controlling(ctx) else {
        return Err(Errno::ENXIO);
    };
    let side = PtySide::open(Arc::clone(&t), Side::Slave, devpts);
    let path = format!("/dev/pts/{}", t.index()).into_bytes();
    Ok(sentry_file(
        FileKind::Terminal,
        side_status(flags),
        side,
        Some(Arc::from(path.as_slice())),
    ))
}

#[cfg(test)]
#[path = "pty.test.rs"]
mod tests;
