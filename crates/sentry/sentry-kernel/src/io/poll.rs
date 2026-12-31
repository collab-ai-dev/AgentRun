//! `poll`, `ppoll`, `select` and `pselect6`, and the readiness of one file.
//!
//! A **poll source** is a real descriptor, "always ready" for a file with nothing to poll, or a
//! terminal side (its read mirror for input, its room mirror for output). A call polls every
//! source once with no timeout; a ready entry, or a timeout of 0, answers at once. Otherwise it
//! blocks on the sources, the deadline or an interrupt, and collects again. The array (`poll`) or
//! the sets (`select`) land at the thread's return.

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::io::file::{
    FileRef, POLLRDBAND, POLLRDNORM, POLLWRBAND, POLLWRNORM, PollSource, poll_source, sentry_of,
};
use crate::io::sig::{restore_mask, swap_mask};
use crate::io::user::{land, read, read_u64};
use crate::platform::{
    Errno, POLLERR, POLLHUP, POLLIN, POLLNVAL, POLLOUT, POLLPRI, PollEntry, SysResult, monotonic_ns,
};
use crate::sys::{CallTable, nr};
use crate::wait::{Deadline, WaitEnd, Watch};

/// The most entries of a `poll` and numbers of a `select`, whatever `RLIMIT_NOFILE` says.
pub const MAX_ENTRIES: u64 = 1 << 20;
/// A `select` count at most this takes no lock: no table is smaller.
pub const SELECT_SMALL: u64 = 64;
/// The size of a signal set the masked waits take.
pub const SIGSET_SIZE: u64 = 8;

/// Registers the poll calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::POLL, sys_poll);
    table.handle(nr::PPOLL, sys_ppoll);
    table.handle(nr::SELECT, sys_select);
    table.handle(nr::PSELECT6, sys_pselect6);
}

/// One file a wait watches.
#[derive(Debug)]
pub struct Probe {
    /// `None` for an entry that gives no event (a negative number) or `POLLNVAL` (a bad one).
    pub file: Option<FileRef>,
    /// The events asked, with `POLLERR` and `POLLHUP`, which are always reported.
    pub events: i16,
    pub source: PollSource,
    /// The number was not held.
    pub bad: bool,
}

impl Probe {
    /// The probes of `asked` (number, events), the files read in one look at the table: a few
    /// through the descriptor cache, more under one hold of the table's lock, so a long list
    /// does not cycle the cache.
    pub fn of_all(ctx: &mut ThreadContext, asked: &[(i32, i16)]) -> Vec<Probe> {
        let fds: Vec<i32> = asked.iter().map(|&(fd, _)| fd).collect();
        let files = crate::fs::fd::files(ctx, &fds);
        asked
            .iter()
            .zip(files)
            .map(|(&(fd, events), file)| Probe::with(fd, events, file))
            .collect()
    }

    /// A probe of `fd` for `events` with its file: a negative number gives no event, a bad one
    /// `POLLNVAL`; a pidfd drops `POLLOUT` from the asked events.
    fn with(fd: i32, events: i16, file: Option<FileRef>) -> Probe {
        if fd < 0 {
            return Probe {
                file: None,
                events: 0,
                source: PollSource::Always(0),
                bad: false,
            };
        }
        match file {
            Some(file) => {
                let mut events = events | POLLERR | POLLHUP;
                if file.kind == FileKind::PidFd {
                    events &= !(POLLOUT | POLLWRNORM);
                }
                let source = poll_source(&file);
                Probe {
                    file: Some(file),
                    events,
                    source,
                    bad: false,
                }
            }
            None => Probe {
                file: None,
                events: 0,
                source: PollSource::Always(0),
                bad: true,
            },
        }
    }
}

/// Adds the events a terminal or a message queue adds to a ready `POLLIN` and `POLLOUT`.
fn with_norm(r: i16) -> i16 {
    let mut r = r;
    if r & POLLIN != 0 {
        r |= POLLRDNORM;
    }
    if r & POLLOUT != 0 {
        r |= POLLWRNORM;
    }
    r
}

/// Collects the ready events of each probe into `out`, polling every real source once with no
/// timeout; answers the count of entries with events.
pub fn collect(ctx: &ThreadContext, probes: &[Probe], out: &mut Vec<i16>) -> SysResult<usize> {
    out.clear();
    out.resize(probes.len(), 0);
    let mut entries = Vec::with_capacity(probes.len());
    let mut at = Vec::with_capacity(probes.len());
    for (i, p) in probes.iter().enumerate() {
        if p.bad {
            out[i] = POLLNVAL;
            continue;
        }
        let Some(file) = &p.file else {
            continue;
        };
        if let Some(r) = sentry_of(file).and_then(|o| o.ready(p.events)) {
            out[i] = with_norm(r) & p.events;
            continue;
        }
        match p.source {
            PollSource::Always(mask) => out[i] = mask & p.events,
            PollSource::Fd(fd) => {
                at.push(i);
                entries.push(PollEntry {
                    fd,
                    events: p.events,
                    revents: 0,
                });
            }
            PollSource::Terminal { read, room } => {
                // A terminal whose object gave no state: its mirrors say.
                let mut r = 0;
                for (fd, ev) in [(read, POLLIN), (room, POLLOUT)] {
                    if p.events & ev == 0 {
                        continue;
                    }
                    let mut e = [PollEntry {
                        fd,
                        events: POLLIN,
                        revents: 0,
                    }];
                    ctx.kernel.host().poll(&mut e, Some(0))?;
                    if e[0].revents & POLLIN != 0 {
                        r |= ev;
                    }
                }
                out[i] = with_norm(r) & p.events;
            }
        }
    }
    if !entries.is_empty() {
        ctx.kernel.host().poll(&mut entries, Some(0))?;
        for (k, e) in entries.iter().enumerate() {
            let i = at[k];
            let file = probes[i].file.as_ref();
            let queue = file.is_some_and(|f| f.kind == FileKind::MessageQueue);
            // A signalfd whose mirror is stale (its signal taken since) is not ready.
            let stale = e.revents & POLLIN != 0
                && file.is_some_and(|f| {
                    f.kind == FileKind::SignalFd
                        && crate::io::file::object_as::<crate::signals::SignalFd>(f)
                            .is_some_and(|s| s.stale(&**ctx.kernel.host()))
                });
            out[i] = if queue {
                with_norm(e.revents) & probes[i].events
            } else if stale {
                e.revents & !(POLLIN | POLLRDNORM)
            } else {
                e.revents
            };
        }
    }
    Ok(out.iter().filter(|&&r| r != 0).count())
}

/// The real descriptors a blocked wait sleeps on for `probes`.
fn wait_set(probes: &[Probe]) -> Vec<PollEntry> {
    let mut set = Vec::new();
    for p in probes {
        if p.file.is_none() {
            continue;
        }
        match p.source {
            PollSource::Fd(fd) => set.push(PollEntry {
                fd,
                events: p.events,
                revents: 0,
            }),
            PollSource::Terminal { read, room } => {
                if p.events & (POLLIN | POLLPRI | POLLRDNORM) != 0 {
                    set.push(PollEntry {
                        fd: read,
                        events: POLLIN,
                        revents: 0,
                    });
                }
                if p.events & (POLLOUT | POLLWRNORM) != 0 {
                    set.push(PollEntry {
                        fd: room,
                        events: POLLIN,
                        revents: 0,
                    });
                }
            }
            PollSource::Always(_) => {}
        }
    }
    set
}

/// Waits until a probe is ready, the deadline passes or the thread is interrupted. With `zero`
/// (a timeout of 0) the call answers after one look and reads no clock.
pub fn wait(
    ctx: &ThreadContext,
    probes: &[Probe],
    zero: bool,
    deadline: Option<Deadline>,
    out: &mut Vec<i16>,
) -> Result<usize, WaitEnd> {
    let n = collect(ctx, probes, out).map_err(WaitEnd::Error)?;
    if n > 0 || zero {
        return Ok(n);
    }
    let mut set = wait_set(probes);
    let mut looked = false;
    let r = ctx
        .thread
        .block_until(ctx.kernel.host(), deadline, Watch::Fds(&mut set), |_| {
            if !looked {
                looked = true;
                return None;
            }
            match collect(ctx, probes, out) {
                Ok(0) => None,
                Ok(n) => Some(Ok(n)),
                Err(e) => Some(Err(e)),
            }
        });
    match r {
        Ok(Ok(n)) => Ok(n),
        Ok(Err(e)) => Err(WaitEnd::Error(e)),
        Err(WaitEnd::Timeout) => {
            out.iter_mut().for_each(|r| *r = 0);
            Ok(0)
        }
        Err(e) => Err(e),
    }
}

/// A deadline `ns` from now, with the slack form.
fn deadline_in(ctx: &ThreadContext, ns: u64) -> Deadline {
    Deadline {
        at_ns: monotonic_ns(&**ctx.kernel.host()).saturating_add(ns),
        slack: true,
    }
}

/// Reads a timespec: a negative second or a nanosecond outside 0 to 999,999,999 `EINVAL`.
pub fn read_timespec(ctx: &ThreadContext, addr: u64) -> SysResult<u64> {
    let mut b = [0u8; 16];
    read(ctx, addr, &mut b)?;
    let sec = i64::from_ne_bytes(b[..8].try_into().unwrap_or([0; 8]));
    let nsec = i64::from_ne_bytes(b[8..].try_into().unwrap_or([0; 8]));
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return Err(Errno::EINVAL);
    }
    Ok((sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(nsec as u64))
}

/// Writes the time left until `deadline` as a timespec (`usec` false) or a timeval.
/// The end of a timed wait: a count first flushes the deferred answers (a fault answers
/// `EFAULT`), then the time left is written, whose fault turns only `restart` into `EINTR`.
fn finish_timed(
    ctx: &ThreadContext,
    answer: SysResult<u64>,
    addr: u64,
    deadline: Deadline,
    usec: bool,
    restart: Errno,
) -> SysResult<u64> {
    let answer = match answer {
        Ok(n) => ctx
            .space
            .flush_writes()
            .map(|()| n)
            .map_err(|_| Errno::EFAULT),
        e => e,
    };
    if write_left(ctx, addr, deadline, usec).is_err() && answer == Err(restart) {
        return Err(Errno::EINTR);
    }
    answer
}

fn write_left(ctx: &ThreadContext, addr: u64, deadline: Deadline, usec: bool) -> SysResult<()> {
    let now = monotonic_ns(&**ctx.kernel.host());
    let left = deadline.at_ns.saturating_sub(now);
    let sec = (left / 1_000_000_000) as i64;
    let frac = (left % 1_000_000_000) as i64;
    let frac = if usec { frac / 1000 } else { frac };
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&sec.to_ne_bytes());
    b[8..].copy_from_slice(&frac.to_ne_bytes());
    crate::io::user::write(ctx, addr, &b)
}

/// The most entries a poll takes: the smaller of the soft `RLIMIT_NOFILE` and 2^20.
fn max_entries(ctx: &ThreadContext) -> u64 {
    ctx.process.nofile_limit().min(MAX_ENTRIES)
}

fn sys_poll(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fds, nfds, timeout) = (ctx.arg(0), ctx.arg_u32(1), ctx.arg_i32(2));
    let (zero, deadline) = match timeout {
        t if t < 0 => (false, None),
        0 => (true, None),
        t => (false, Some(deadline_in(ctx, t as u64 * 1_000_000))),
    };
    poll_entries(ctx, fds, nfds, zero, deadline, Errno::ERESTART_RESTARTBLOCK)
}

/// The body of `poll` and `ppoll`: reads the array, waits, lands the array.
fn poll_entries(
    ctx: &mut ThreadContext,
    fds: u64,
    nfds: u32,
    zero: bool,
    deadline: Option<Deadline>,
    restart: Errno,
) -> SysResult<u64> {
    if u64::from(nfds) > max_entries(ctx) {
        return Err(Errno::EINVAL);
    }
    let mut raw = vec![0u8; nfds as usize * 8];
    read(ctx, fds, &mut raw)?;
    let mut entries: Vec<PollEntry> = raw
        .chunks_exact(8)
        .map(|c| PollEntry {
            fd: i32::from_ne_bytes([c[0], c[1], c[2], c[3]]),
            events: i16::from_ne_bytes([c[4], c[5]]),
            revents: 0,
        })
        .collect();
    let asked: Vec<(i32, i16)> = entries.iter().map(|e| (e.fd, e.events)).collect();
    let probes = Probe::of_all(ctx, &asked);
    let mut out = Vec::new();
    let n = match wait(ctx, &probes, zero, deadline, &mut out) {
        Ok(n) => n,
        Err(WaitEnd::Interrupted) => {
            if restart == Errno::ERESTART_RESTARTBLOCK {
                let (at, slack) = deadline.map_or((u64::MAX, 0), |d| (d.at_ns, u64::from(d.slack)));
                crate::signals::set_restart(
                    ctx,
                    resume_poll,
                    [fds, u64::from(nfds), at, slack, 0, 0],
                );
            }
            return Err(restart);
        }
        Err(WaitEnd::Timeout) => 0,
        Err(WaitEnd::Error(e)) => return Err(e),
    };
    for (e, r) in entries.iter_mut().zip(&out) {
        e.revents = *r;
    }
    for (c, e) in raw.chunks_exact_mut(8).zip(&entries) {
        c[6..8].copy_from_slice(&e.revents.to_ne_bytes());
    }
    land(ctx, fds, &raw)?;
    Ok(n as u64)
}

/// The restart of an interrupted `poll`, for `restart_syscall`: the same descriptors and the
/// absolute deadline its block holds (`u64::MAX` for none).
fn resume_poll(ctx: &mut ThreadContext, args: [u64; 6]) -> SysResult<u64> {
    let deadline = (args[2] != u64::MAX).then_some(Deadline {
        at_ns: args[2],
        slack: args[3] != 0,
    });
    poll_entries(
        ctx,
        args[0],
        args[1] as u32,
        false,
        deadline,
        Errno::ERESTART_RESTARTBLOCK,
    )
}

/// Reads the signal mask of a masked wait: a size other than 8 `EINVAL`.
fn read_mask(ctx: &ThreadContext, addr: u64, size: u64) -> SysResult<Option<u64>> {
    if addr == 0 {
        return Ok(None);
    }
    if size != SIGSET_SIZE {
        return Err(Errno::EINVAL);
    }
    read_u64(ctx, addr).map(Some)
}

fn sys_ppoll(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fds, nfds, tsp, mask, size) = (
        ctx.arg(0),
        ctx.arg_u32(1),
        ctx.arg(2),
        ctx.arg(3),
        ctx.arg(4),
    );
    let timeout = if tsp == 0 {
        None
    } else {
        Some(read_timespec(ctx, tsp)?)
    };
    let mask = read_mask(ctx, mask, size)?;
    let (zero, deadline) = match timeout {
        None => (false, None),
        Some(0) => (true, None),
        Some(t) => (false, Some(deadline_in(ctx, t))),
    };
    let masked = mask.map(|m| swap_mask(ctx, m)).is_some();
    let answer = poll_entries(ctx, fds, nfds, zero, deadline, Errno::ERESTARTNOHAND);
    if masked {
        restore_mask(ctx, &answer);
    }
    match (deadline, zero) {
        (Some(d), false) => finish_timed(ctx, answer, tsp, d, false, Errno::ERESTARTNOHAND),
        _ => answer,
    }
}

/// The events a `select` set asks: read `IN | HUP | ERR`, write `OUT | ERR`, except `PRI`.
const SELECT_IN: i16 = POLLIN | POLLRDNORM | POLLRDBAND | POLLHUP | POLLERR | POLLNVAL;
const SELECT_OUT: i16 = POLLOUT | POLLWRNORM | POLLWRBAND | POLLERR | POLLNVAL;
const SELECT_EX: i16 = POLLPRI | POLLNVAL;

fn read_set(ctx: &ThreadContext, addr: u64, bytes: usize) -> SysResult<Option<Vec<u8>>> {
    if addr == 0 {
        return Ok(None);
    }
    let mut set = vec![0u8; bytes];
    read(ctx, addr, &mut set)?;
    Ok(Some(set))
}

fn bit(set: &[u8], n: usize) -> bool {
    set[n / 8] & (1 << (n % 8)) != 0
}

/// The body of `select` and `pselect6`.
fn select(
    ctx: &mut ThreadContext,
    nfds: i32,
    sets: [u64; 3],
    zero: bool,
    deadline: Option<Deadline>,
) -> SysResult<u64> {
    if nfds < 0 {
        return Err(Errno::EINVAL);
    }
    let mut n = nfds as u64;
    if n > SELECT_SMALL {
        let capacity = u64::from(crate::fs::fd::table_ref(ctx).fd_size());
        n = n.min(capacity);
    }
    if n > MAX_ENTRIES {
        return Err(Errno::EINVAL);
    }
    let bytes = (n as usize).div_ceil(64) * 8;
    let mut given = [None, None, None];
    for (i, &addr) in sets.iter().enumerate() {
        given[i] = read_set(ctx, addr, bytes)?;
    }
    let mut numbers = Vec::new();
    let mut asked = Vec::new();
    for fd in 0..n as usize {
        let mut events = 0;
        for (i, ev) in [SELECT_IN, SELECT_OUT, SELECT_EX].into_iter().enumerate() {
            if given[i].as_ref().is_some_and(|s| bit(s, fd)) {
                // A number that is none is an answer, never a question.
                events |= ev & !POLLNVAL;
            }
        }
        if events == 0 {
            continue;
        }
        numbers.push((fd, events));
        asked.push((fd as i32, events));
    }
    let probes = Probe::of_all(ctx, &asked);
    if probes.iter().any(|p| p.bad) {
        return Err(Errno::EBADF);
    }
    let mut out = Vec::new();
    match wait(ctx, &probes, zero, deadline, &mut out) {
        Ok(_) | Err(WaitEnd::Timeout) => {}
        Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTNOHAND),
        Err(WaitEnd::Error(e)) => return Err(e),
    }
    let mut results = [vec![0u8; bytes], vec![0u8; bytes], vec![0u8; bytes]];
    let mut count = 0u64;
    for ((fd, events), r) in numbers.iter().zip(&out) {
        let hits = [
            events & SELECT_IN != 0 && r & SELECT_IN != 0,
            events & SELECT_OUT != 0 && r & SELECT_OUT != 0,
            events & SELECT_EX != 0 && r & SELECT_EX != 0,
        ];
        for (i, hit) in hits.into_iter().enumerate() {
            if hit && given[i].as_ref().is_some_and(|s| bit(s, *fd)) {
                results[i][fd / 8] |= 1 << (fd % 8);
                count += 1;
            }
        }
    }
    for (i, &addr) in sets.iter().enumerate() {
        if addr != 0 {
            land(ctx, addr, &results[i])?;
        }
    }
    Ok(count)
}

fn sys_select(ctx: &mut ThreadContext) -> SysResult<u64> {
    let nfds = ctx.arg_i32(0);
    let sets = [ctx.arg(1), ctx.arg(2), ctx.arg(3)];
    let tvp = ctx.arg(4);
    let timeout = if tvp == 0 {
        None
    } else {
        let mut b = [0u8; 16];
        read(ctx, tvp, &mut b)?;
        let sec = i64::from_ne_bytes(b[..8].try_into().unwrap_or([0; 8]));
        let usec = i64::from_ne_bytes(b[8..].try_into().unwrap_or([0; 8]));
        if sec < 0 || usec < 0 {
            return Err(Errno::EINVAL);
        }
        Some(
            (sec as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add((usec as u64).saturating_mul(1000)),
        )
    };
    let (zero, deadline) = match timeout {
        None => (false, None),
        Some(0) => (true, None),
        Some(t) => (false, Some(deadline_in(ctx, t))),
    };
    let answer = select(ctx, nfds, sets, zero, deadline);
    match (deadline, zero) {
        (Some(d), false) => finish_timed(ctx, answer, tvp, d, true, Errno::ERESTARTNOHAND),
        _ => answer,
    }
}

fn sys_pselect6(ctx: &mut ThreadContext) -> SysResult<u64> {
    let nfds = ctx.arg_i32(0);
    let sets = [ctx.arg(1), ctx.arg(2), ctx.arg(3)];
    let (tsp, sig) = (ctx.arg(4), ctx.arg(5));
    let timeout = if tsp == 0 {
        None
    } else {
        Some(read_timespec(ctx, tsp)?)
    };
    let mask = if sig == 0 {
        None
    } else {
        let set = read_u64(ctx, sig)?;
        let size = read_u64(ctx, sig.wrapping_add(8))?;
        read_mask(ctx, set, size)?
    };
    let (zero, deadline) = match timeout {
        None => (false, None),
        Some(0) => (true, None),
        Some(t) => (false, Some(deadline_in(ctx, t))),
    };
    let masked = mask.map(|m| swap_mask(ctx, m)).is_some();
    let answer = select(ctx, nfds, sets, zero, deadline);
    if masked {
        restore_mask(ctx, &answer);
    }
    match (deadline, zero) {
        (Some(d), false) => finish_timed(ctx, answer, tsp, d, false, Errno::ERESTARTNOHAND),
        _ => answer,
    }
}

#[cfg(test)]
#[path = "poll.test.rs"]
mod tests;
