//! The wait of a blocking call until a real descriptor is ready.
//!
//! A `poll` reports `POLLERR` for as long as an entry waits in a socket's error queue, and that
//! entry is the program's: the sentry never takes it. A call that took any answer of the poll as
//! "try again" would turn beside it, trying and polling, until a byte came. So where `POLLERR` is
//! all a poll tells, the call tries once more (an error of the socket itself looks the same, and
//! the try takes it), and from then on sleeps on an `epoll` of its own, which tells a change and
//! no state.

use crate::context::ThreadContext;
use crate::fs::fd::{FileKind, OpenFile};
use crate::net::Timeout;
use crate::net::tokens::socket_of;
use crate::platform::{
    Errno, HostFd, POLLHUP, POLLIN, POLLNVAL, PollEntry, SysResult, monotonic_ns,
};
use crate::wait::{Deadline, WaitEnd, Watch};

const EPOLL_CTL_ADD: u32 = 1;
const EPOLLET: u32 = 1 << 31;

thread_local! {
    /// The poll list of the thread's blocking waits, kept between them.
    static WAIT_LIST: std::cell::Cell<Vec<PollEntry>> = const { std::cell::Cell::new(Vec::new()) };
}

/// The kept list's room: eight entries make 64 bytes, an allocation on a line of its own, which
/// no other thread's small allocation shares.
const WAIT_LIST_ROOM: usize = 8;

/// Sleeps until real descriptor `fd` reports one of `events`, or `POLLERR`, `POLLHUP` or
/// `POLLNVAL`, which the answer holds whatever `events` asked.
pub(super) fn sleep_on(
    ctx: &ThreadContext,
    fd: i32,
    events: i16,
    deadline: Option<Deadline>,
) -> Result<i16, WaitEnd> {
    // The thread's kept list: a nested wait, if one ever came, would take an empty one.
    let mut fds = WAIT_LIST.take();
    fds.clear();
    fds.reserve(WAIT_LIST_ROOM);
    fds.push(PollEntry {
        fd,
        events,
        revents: 0,
    });
    let answer =
        ctx.thread
            .block_until(ctx.kernel.host(), deadline, Watch::Fds(&mut fds), |seen| {
                seen.first().map(|e| e.revents).filter(|&r| r != 0)
            });
    WAIT_LIST.set(fds);
    answer
}

/// What `fd` reports now: one poll that does not wait.
pub(crate) fn look_at(ctx: &ThreadContext, fd: i32, events: i16) -> i16 {
    let mut entry = [PollEntry {
        fd,
        events,
        revents: 0,
    }];
    match ctx.kernel.host().poll(&mut entry, Some(0)) {
        Ok(_) => entry[0].revents,
        Err(_) => 0,
    }
}

/// The receive or send timeout of an open file's socket, by what is waited for.
pub(crate) fn timeout_of(file: &OpenFile, events: i16) -> Option<Timeout> {
    let socket = socket_of(file)?;
    if events & POLLIN != 0 {
        socket.rcvtimeo()
    } else {
        socket.sndtimeo()
    }
}

/// When the waits of a call end, settled at the first.
#[derive(Clone, Copy, Debug)]
enum End {
    Never,
    /// A timeout that expired before it began.
    Now,
    At(Deadline),
}

#[derive(Debug)]
enum Sleep {
    /// A poll of the descriptor.
    Poll,
    /// `POLLERR` was all the last poll told: the next wait makes the `epoll`.
    MakeEpoll,
    /// The call's own `epoll`, which holds the descriptor, edge-triggered.
    Epoll(HostFd),
}

/// The waits of one blocking call on one side of one descriptor.
#[derive(Debug)]
pub(crate) struct ReadyWait {
    events: i16,
    /// A socket: `POLLERR` may be an entry of its error queue.
    socket: bool,
    end: Option<End>,
    found: i16,
    sleep: Sleep,
}

impl ReadyWait {
    /// The waits of a call on a socket for `events` (`POLLIN` or `POLLOUT`).
    pub fn of_socket(events: i16) -> ReadyWait {
        ReadyWait {
            events,
            socket: true,
            end: None,
            found: 0,
            sleep: Sleep::Poll,
        }
    }

    /// The waits of a call on `file` for `events`.
    pub fn of(file: &OpenFile, events: i16) -> ReadyWait {
        ReadyWait {
            socket: file.kind == FileKind::Socket,
            ..ReadyWait::of_socket(events)
        }
    }

    /// Waits for the same event of another socket, whose room is what this call lacks, within the
    /// time of the call.
    pub fn wait_beside(
        &mut self,
        ctx: &ThreadContext,
        fd: i32,
        timeout: impl FnOnce() -> Option<Timeout>,
    ) -> SysResult<()> {
        let mut beside = ReadyWait::of_socket(self.events);
        beside.end = self.end;
        let answer = beside.wait(ctx, fd, timeout);
        self.end = beside.end;
        answer
    }

    /// What the last wait saw; 0 before the first, and after [`ReadyWait::took`].
    pub fn found(&self) -> i16 {
        self.found
    }

    /// The call moved bytes: what the last wait saw is old.
    pub fn took(&mut self) {
        self.found = 0;
    }

    /// The timeout counts anew from the next wait.
    pub fn restart(&mut self) {
        self.end = None;
    }

    /// Whether `seen` lets the call go on: what it waits for, or an end.
    fn wakes(&self, seen: i16) -> bool {
        seen & (self.events | POLLHUP | POLLNVAL) != 0
    }

    /// Waits until the call may try again. `timeout` is read at the first wait of the call, and
    /// all of them end with it: `EAGAIN`. An interrupt answers `EINTR` where there is a timeout
    /// and `ERESTARTSYS` where there is none.
    pub fn wait(
        &mut self,
        ctx: &ThreadContext,
        fd: i32,
        timeout: impl FnOnce() -> Option<Timeout>,
    ) -> SysResult<()> {
        let end = *self.end.get_or_insert_with(|| match timeout() {
            None => End::Never,
            Some(Timeout::Now) => End::Now,
            Some(Timeout::After(ns)) => End::At(Deadline {
                at_ns: monotonic_ns(&**ctx.kernel.host()).saturating_add(ns),
                slack: false,
            }),
        });
        let deadline = match end {
            End::Never => None,
            End::Now => return Err(Errno::EAGAIN),
            End::At(deadline) => Some(deadline),
        };
        let answer = |ended: WaitEnd| match ended {
            WaitEnd::Interrupted if deadline.is_some() => Errno::EINTR,
            WaitEnd::Interrupted => Errno::ERESTARTSYS,
            WaitEnd::Timeout => Errno::EAGAIN,
            WaitEnd::Error(e) => e,
        };
        match &self.sleep {
            Sleep::Poll => {
                self.found = sleep_on(ctx, fd, self.events, deadline).map_err(answer)?;
                if self.socket && !self.wakes(self.found) {
                    self.sleep = Sleep::MakeEpoll;
                }
            }
            Sleep::MakeEpoll => {
                // The last try found nothing, so the entry is the program's. The first take
                // tells the state of now and does not wait: the call tries once more, since a
                // byte may have come before the interest was there.
                let own = self.own_epoll(ctx, fd)?;
                self.found = take(ctx, &own)?;
                self.sleep = Sleep::Epoll(own);
            }
            Sleep::Epoll(own) => {
                // A change is told once: a datagram that came together with another shows here.
                let now = look_at(ctx, fd, self.events);
                self.found = if self.wakes(now) {
                    now
                } else {
                    sleep_on(ctx, own.raw(), POLLIN, deadline).map_err(answer)?;
                    take(ctx, own)?
                };
            }
        }
        Ok(())
    }

    fn own_epoll(&self, ctx: &ThreadContext, fd: i32) -> SysResult<HostFd> {
        let host = ctx.kernel.host();
        let refused = |_| Errno::ENOMEM;
        let own = HostFd::new(
            host.epoll_create().map_err(refused)?,
            std::sync::Arc::clone(host),
        );
        let events = u32::from(self.events as u16) | EPOLLET;
        host.epoll_ctl(own.raw(), EPOLL_CTL_ADD, fd, events, 0)
            .map_err(refused)?;
        Ok(own)
    }
}

/// The events `own` tells now; none where nothing changed.
fn take(ctx: &ThreadContext, own: &HostFd) -> SysResult<i16> {
    let mut out = Vec::with_capacity(1);
    ctx.kernel.host().epoll_take(own.raw(), &mut out, 1)?;
    Ok(out.first().map_or(0, |(events, _)| *events as i16))
}

#[cfg(test)]
#[path = "ready.test.rs"]
mod tests;
