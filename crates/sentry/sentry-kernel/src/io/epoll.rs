//! `epoll`: a real guest `epoll` plus the sentry's interest table.
//!
//! The interest table is keyed by the real descriptor the guest `epoll` watches, which is also the
//! data the guest gives back: a wait looks each event up once. An interest holds its file weakly,
//! the tenant's data and events, the tenant's number, its key and whether its events pass as they
//! are ("plain": not a terminal and not `/dev/random`). A second interest of one real descriptor
//! (the same file under another number, or a second file of one terminal) watches a duplicate,
//! whose number is its key. A terminal's output is watched through its room mirror, in the room
//! table, which is always taken after the interest table.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    O_RDWR, POLLRDNORM, POLLWRNORM, PollSource, SentryFile, SentryKind, install, lookup, object_as,
    poll_source, sentry_file, sentry_kind,
};
use crate::io::sig::{restore_mask, swap_mask};
use crate::io::user::{land, read};
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, HostFd, POLLIN, POLLPRI, PollEntry, SysResult, monotonic_ns};
use crate::sys::{CallTable, nr};
use crate::wait::{Deadline, WaitEnd, Watch};

pub const EPOLL_CTL_ADD: u32 = 1;
pub const EPOLL_CTL_DEL: u32 = 2;
pub const EPOLL_CTL_MOD: u32 = 3;

pub const EPOLLIN: u32 = 0x001;
pub const EPOLLPRI: u32 = 0x002;
pub const EPOLLOUT: u32 = 0x004;
pub const EPOLLERR: u32 = 0x008;
pub const EPOLLHUP: u32 = 0x010;
pub const EPOLLRDNORM: u32 = 0x040;
pub const EPOLLWRNORM: u32 = 0x100;
pub const EPOLLRDHUP: u32 = 0x2000;
pub const EPOLLEXCLUSIVE: u32 = 1 << 28;
pub const EPOLLWAKEUP: u32 = 1 << 29;
pub const EPOLLONESHOT: u32 = 1 << 30;
pub const EPOLLET: u32 = 1 << 31;
/// The flags that pass to the real `epoll` unchanged.
pub const FLAGS: u32 = EPOLLEXCLUSIVE | EPOLLWAKEUP | EPOLLONESHOT | EPOLLET;
/// The bits an `EPOLLEXCLUSIVE` interest may hold.
pub const EXCLUSIVE_OK: u32 =
    EPOLLIN | EPOLLOUT | EPOLLERR | EPOLLHUP | EPOLLWAKEUP | EPOLLET | EPOLLEXCLUSIVE;
/// `EPOLL_CLOEXEC`.
pub const EPOLL_CLOEXEC: u32 = 0o2_000_000;
/// The size of one event as the application sees it: packed `u32` events and `u64` data.
pub const EVENT_SIZE: usize = 12;
/// The per-thread buffers are kept up to this many events.
pub const KEPT_EVENTS: usize = 1024;
/// The records' buffer a wait gives back to the context, up to 1 MiB.
pub const KEPT_RECORDS: usize = 1 << 20;

/// Registers the `epoll` calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::EPOLL_CREATE, sys_epoll_create);
    table.handle(nr::EPOLL_CREATE1, sys_epoll_create1);
    table.handle(nr::EPOLL_CTL, sys_epoll_ctl);
    table.handle(nr::EPOLL_WAIT, sys_epoll_wait);
    table.handle(nr::EPOLL_PWAIT, sys_epoll_pwait);
    table.handle(nr::EPOLL_PWAIT2, sys_epoll_pwait2);
}

/// How an interest's events map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Its events pass as they are.
    Plain,
    /// A signalfd: as `Plain`, but its mirror is tested for staleness first.
    SignalFd,
    /// A terminal side: the key is a read mirror; `room` the room mirror's key, when watched.
    Terminal { room: Option<i32> },
    /// `/dev/random`: the key is its stand-in eventfd.
    Random,
    /// A file with a change source: the key is its watch's eventfd, and a change answers once.
    Change,
}

/// One interest.
#[derive(Debug)]
struct Interest {
    file: Weak<OpenFile>,
    number: i32,
    events: u32,
    data: u64,
    shape: Shape,
    /// The duplicate that carries the key, for a second interest of one real descriptor.
    dup: Option<HostFd>,
    /// The duplicate that carries the room key.
    room_dup: Option<HostFd>,
}

impl Interest {
    fn alive(&self) -> bool {
        self.file.strong_count() > 0
    }
}

/// The interest table, by key.
#[derive(Debug)]
struct Interests {
    map: FastMap<i32, Interest>,
}

/// The room table: a room mirror's key to its interest's key.
#[derive(Debug)]
struct Rooms {
    map: FastMap<i32, i32>,
}

/// An `epoll` of the sentry.
#[derive(Debug)]
pub struct Epoll {
    real: HostFd,
    interests: Lock<Interests>,
    rooms: Lock<Rooms>,
    /// Set before a room mirror joins.
    has_rooms: AtomicBool,
    /// The count of interests, stored under both locks.
    count: AtomicUsize,
}

impl Epoll {
    fn new(real: HostFd) -> Epoll {
        Epoll {
            real,
            interests: Lock::with_class(Interests { map: fast_map() }, "io::epoll interests"),
            rooms: Lock::with_class(Rooms { map: fast_map() }, "io::epoll rooms"),
            has_rooms: AtomicBool::new(false),
            count: AtomicUsize::new(0),
        }
    }

    /// The real `epoll`'s number.
    pub fn raw(&self) -> i32 {
        self.real.raw()
    }

    /// The interests now.
    pub fn len(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SentryFile for Epoll {
    fn kind(&self) -> SentryKind {
        SentryKind::Epoll
    }

    fn poll_source(&self) -> PollSource {
        PollSource::Fd(self.real.raw())
    }
}

/// The `epoll` of an open file.
fn epoll_of(file: &OpenFile) -> Option<&Epoll> {
    if file.kind != FileKind::Epoll {
        return None;
    }
    object_as::<Epoll>(file)
}

fn sys_epoll_create(ctx: &mut ThreadContext) -> SysResult<u64> {
    if ctx.arg_i32(0) <= 0 {
        return Err(Errno::EINVAL);
    }
    create(ctx, 0)
}

fn sys_epoll_create1(ctx: &mut ThreadContext) -> SysResult<u64> {
    let flags = ctx.arg_u32(0);
    if flags & !EPOLL_CLOEXEC != 0 {
        return Err(Errno::EINVAL);
    }
    create(ctx, flags)
}

fn create(ctx: &mut ThreadContext, flags: u32) -> SysResult<u64> {
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.epoll_create()?;
    let epoll = Arc::new(Epoll::new(HostFd::new(raw, host)));
    let file = sentry_file(FileKind::Epoll, O_RDWR, epoll, None);
    let n = install(ctx, &file, flags & EPOLL_CLOEXEC != 0)?;
    Ok(n as u64)
}

/// What a target polls in an `epoll`: its key source and its shape. `EPERM` for a file with
/// nothing to poll (a regular file, a directory, a device but `/dev/random`, a pseudo file).
fn target(ctx: &ThreadContext, file: &OpenFile) -> SysResult<(i32, Shape, Option<i32>)> {
    if matches!(file.kind, FileKind::Regular | FileKind::Directory) {
        return Err(Errno::EPERM);
    }
    if sentry_kind(file) == Some(SentryKind::Device(crate::io::Device::Random)) {
        let stand_in = crate::pseudo::dev::random_stand_in(ctx.kernel.host(), file)?;
        return Ok((stand_in, Shape::Random, None));
    }
    if let Some(fd) = crate::io::file::sentry_of(file)
        .and_then(|o| o.change_watch())
        .and_then(|w| w.eventfd())
    {
        return Ok((fd, Shape::Change, None));
    }
    match poll_source(file) {
        PollSource::Fd(fd) if file.kind == FileKind::SignalFd => Ok((fd, Shape::SignalFd, None)),
        PollSource::Fd(fd) => Ok((fd, Shape::Plain, None)),
        PollSource::Terminal { read, room } => {
            Ok((read, Shape::Terminal { room: None }, Some(room)))
        }
        PollSource::Always(_) => Err(Errno::EPERM),
    }
}

/// The mask the guest watches for an interest of `events`.
fn guest_mask(file: &OpenFile, shape: Shape, events: u32) -> u32 {
    match shape {
        Shape::Plain if file.kind == FileKind::PidFd => events & !(EPOLLOUT | EPOLLWRNORM),
        Shape::Plain | Shape::SignalFd => events,
        Shape::Terminal { .. } => events & !(EPOLLOUT | EPOLLWRNORM),
        Shape::Change => EPOLLIN | (events & FLAGS),
        Shape::Random => {
            let input = if events & (EPOLLIN | EPOLLRDNORM) != 0 {
                EPOLLIN
            } else {
                0
            };
            input | (events & FLAGS)
        }
    }
}

/// Reads the 12-byte event.
fn read_event(ctx: &ThreadContext, addr: u64) -> SysResult<(u32, u64)> {
    let mut b = [0u8; EVENT_SIZE];
    read(ctx, addr, &mut b)?;
    let events = u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    let data = u64::from_ne_bytes(b[4..12].try_into().unwrap_or([0; 8]));
    Ok((events, data))
}

fn sys_epoll_ctl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (epfd, op, fd, ev) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg_i32(2), ctx.arg(3));
    let (events, data) = if op == EPOLL_CTL_DEL {
        (0, 0)
    } else {
        read_event(ctx, ev)?
    };
    let efile = lookup(ctx, epfd)?;
    let tfile = lookup(ctx, fd)?;
    let (key_source, shape, room_source) = target(ctx, &tfile)?;
    let Some(epoll) = epoll_of(&efile) else {
        return Err(Errno::EINVAL);
    };
    if Arc::ptr_eq(&efile, &tfile) {
        return Err(Errno::EINVAL);
    }
    if events & EPOLLEXCLUSIVE != 0 {
        if op == EPOLL_CTL_MOD {
            return Err(Errno::EINVAL);
        }
        if op == EPOLL_CTL_ADD && (tfile.kind == FileKind::Epoll || events & !EXCLUSIVE_OK != 0) {
            return Err(Errno::EINVAL);
        }
    }
    ctl(
        ctx,
        epoll,
        op,
        fd,
        &tfile,
        key_source,
        shape,
        room_source,
        events,
        data,
    )?;
    Ok(0)
}

/// Drops the interests whose file died and the room mirrors whose interest is gone; answers the
/// keys to delete from the real `epoll` and the duplicates to drop, with no lock held.
fn sweep(interests: &mut Interests, rooms: &mut Rooms) -> Vec<(i32, Option<HostFd>)> {
    let dead: Vec<i32> = interests
        .map
        .iter()
        .filter(|(_, i)| !i.alive())
        .map(|(k, _)| *k)
        .collect();
    let mut gone = Vec::new();
    for k in dead {
        if let Some(i) = interests.map.remove(&k) {
            if let Shape::Terminal { room: Some(r) } = i.shape {
                rooms.map.remove(&r);
                gone.push((r, i.room_dup));
            }
            gone.push((k, i.dup));
        }
    }
    rooms.map.retain(|_, k| interests.map.contains_key(k));
    gone
}

#[allow(clippy::too_many_arguments)]
fn ctl(
    ctx: &ThreadContext,
    epoll: &Epoll,
    op: u32,
    number: i32,
    file: &Arc<OpenFile>,
    key_source: i32,
    shape: Shape,
    room_source: Option<i32>,
    events: u32,
    data: u64,
) -> SysResult<()> {
    let host = Arc::clone(ctx.kernel.host());
    let mut interests = epoll.interests.lock();
    let mut rooms = epoll.rooms.lock();
    // 1. Dead interests and their room mirrors go.
    let gone = sweep(&mut interests, &mut rooms);
    for (k, _) in &gone {
        let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, *k, 0, 0);
    }
    // 2. The interest of this (number, file).
    let found = interests
        .map
        .iter()
        .find(|(_, i)| i.number == number && i.file.as_ptr() == Arc::as_ptr(file))
        .map(|(k, _)| *k);
    let terminal_elsewhere = matches!(shape, Shape::Terminal { .. })
        && interests
            .map
            .values()
            .any(|i| i.number != number && i.file.as_ptr() == Arc::as_ptr(file));
    let answer = match (op, found) {
        (EPOLL_CTL_ADD, Some(_)) => Err(Errno::EEXIST),
        (EPOLL_CTL_ADD, None) if terminal_elsewhere => Err(Errno::EEXIST),
        (EPOLL_CTL_ADD, None) => add(
            ctx,
            epoll,
            &mut interests,
            &mut rooms,
            number,
            file,
            key_source,
            shape,
            room_source,
            events,
            data,
        ),
        (EPOLL_CTL_MOD | EPOLL_CTL_DEL, None) => Err(Errno::ENOENT),
        (EPOLL_CTL_MOD, Some(key)) => modify(
            ctx,
            epoll,
            &mut interests,
            &mut rooms,
            key,
            file,
            room_source,
            events,
            data,
        ),
        (EPOLL_CTL_DEL, Some(key)) => {
            let i = interests.map.remove(&key);
            let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, key, 0, 0);
            if let Some(Interest {
                shape: Shape::Terminal { room: Some(r) },
                ..
            }) = &i
            {
                rooms.map.remove(r);
                let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, *r, 0, 0);
            }
            drop(i);
            Ok(())
        }
        _ => Err(Errno::EINVAL),
    };
    epoll.count.store(interests.map.len(), Ordering::Release);
    drop(rooms);
    drop(interests);
    drop(gone);
    answer
}

/// The key of a new interest of `source`: the source itself, or a duplicate when another
/// interest of this `epoll` holds it already.
fn key_for(
    ctx: &ThreadContext,
    interests: &Interests,
    rooms: &Rooms,
    source: i32,
) -> SysResult<(i32, Option<HostFd>)> {
    if !interests.map.contains_key(&source) && !rooms.map.contains_key(&source) {
        return Ok((source, None));
    }
    let host = Arc::clone(ctx.kernel.host());
    let raw = host.io_dup(source)?;
    Ok((raw, Some(HostFd::new(raw, host))))
}

#[allow(clippy::too_many_arguments)]
fn add(
    ctx: &ThreadContext,
    epoll: &Epoll,
    interests: &mut Interests,
    rooms: &mut Rooms,
    number: i32,
    file: &Arc<OpenFile>,
    source: i32,
    shape: Shape,
    room_source: Option<i32>,
    events: u32,
    data: u64,
) -> SysResult<()> {
    let host = Arc::clone(ctx.kernel.host());
    let (key, dup) = key_for(ctx, interests, rooms, source)?;
    host.epoll_ctl(
        epoll.raw(),
        EPOLL_CTL_ADD,
        key,
        guest_mask(file, shape, events),
        key as u64,
    )?;
    let mut interest = Interest {
        file: Arc::downgrade(file),
        number,
        events,
        data,
        shape,
        dup,
        room_dup: None,
    };
    if let (Shape::Terminal { .. }, Some(room)) = (shape, room_source)
        && events & (EPOLLOUT | EPOLLWRNORM) != 0
    {
        epoll.has_rooms.store(true, Ordering::Release);
        let joined = key_for(ctx, interests, rooms, room).and_then(|(rkey, rdup)| {
            host.epoll_ctl(
                epoll.raw(),
                EPOLL_CTL_ADD,
                rkey,
                EPOLLIN | (events & FLAGS),
                rkey as u64,
            )
            .map(|()| (rkey, rdup))
        });
        match joined {
            Ok((rkey, rdup)) => {
                interest.shape = Shape::Terminal { room: Some(rkey) };
                interest.room_dup = rdup;
                rooms.map.insert(rkey, key);
            }
            Err(e) => {
                // A failed room change leaves the `epoll` as it was.
                let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, key, 0, 0);
                return Err(e);
            }
        }
    }
    interests.map.insert(key, interest);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn modify(
    ctx: &ThreadContext,
    epoll: &Epoll,
    interests: &mut Interests,
    rooms: &mut Rooms,
    key: i32,
    file: &Arc<OpenFile>,
    room_source: Option<i32>,
    events: u32,
    data: u64,
) -> SysResult<()> {
    let host = Arc::clone(ctx.kernel.host());
    let Some((shape, old_events)) = interests.map.get(&key).map(|i| (i.shape, i.events)) else {
        return Err(Errno::ENOENT);
    };
    host.epoll_ctl(
        epoll.raw(),
        EPOLL_CTL_MOD,
        key,
        guest_mask(file, shape, events),
        key as u64,
    )?;
    let mut new_shape = shape;
    let mut new_room_dup = None;
    let mut drop_room_dup = false;
    if let (Shape::Terminal { room }, Some(room_source)) = (shape, room_source) {
        let wants = events & (EPOLLOUT | EPOLLWRNORM) != 0;
        let restore = |host: &Arc<dyn crate::platform::Host>| {
            let _ = host.epoll_ctl(
                epoll.raw(),
                EPOLL_CTL_MOD,
                key,
                guest_mask(file, shape, old_events),
                key as u64,
            );
        };
        match (room, wants) {
            (None, true) => {
                epoll.has_rooms.store(true, Ordering::Release);
                let joined =
                    key_for(ctx, interests, rooms, room_source).and_then(|(rkey, rdup)| {
                        host.epoll_ctl(
                            epoll.raw(),
                            EPOLL_CTL_ADD,
                            rkey,
                            EPOLLIN | (events & FLAGS),
                            rkey as u64,
                        )
                        .map(|()| (rkey, rdup))
                    });
                match joined {
                    Ok((rkey, rdup)) => {
                        rooms.map.insert(rkey, key);
                        new_shape = Shape::Terminal { room: Some(rkey) };
                        new_room_dup = rdup;
                    }
                    Err(e) => {
                        restore(&host);
                        return Err(e);
                    }
                }
            }
            (Some(rkey), true) => {
                if let Err(e) = host.epoll_ctl(
                    epoll.raw(),
                    EPOLL_CTL_MOD,
                    rkey,
                    EPOLLIN | (events & FLAGS),
                    rkey as u64,
                ) {
                    restore(&host);
                    return Err(e);
                }
            }
            (Some(rkey), false) => {
                let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, rkey, 0, 0);
                rooms.map.remove(&rkey);
                new_shape = Shape::Terminal { room: None };
                drop_room_dup = true;
            }
            (None, false) => {}
        }
    }
    if let Some(i) = interests.map.get_mut(&key) {
        i.events = events;
        i.data = data;
        i.shape = new_shape;
        if new_room_dup.is_some() {
            i.room_dup = new_room_dup;
        }
        if drop_room_dup {
            i.room_dup = None;
        }
    }
    Ok(())
}

/// Maps the guest's events into 12-byte records, once, in the guest's order; answers the count
/// and the stale keys (of an interest that is gone or whose file died).
fn map_events(
    host: &dyn crate::platform::Host,
    epoll: &Epoll,
    guest: &[(u32, u64)],
    out: &mut Vec<u8>,
) -> (usize, Vec<i32>) {
    out.clear();
    let mut stale = Vec::new();
    let mut count = 0usize;
    let interests = epoll.interests.lock();
    let rooms = epoll
        .has_rooms
        .load(Ordering::Acquire)
        .then(|| epoll.rooms.lock());
    // The record index of each terminal interest's key, for a merge.
    let mut merged: Vec<(i32, usize)> = Vec::new();
    for &(ev, data) in guest {
        let key = data as i32;
        let (i, bits) = if let Some(i) = interests.map.get(&key) {
            if !i.alive() {
                stale.push(key);
                continue;
            }
            let bits = match i.shape {
                // A plain event takes no reference of its file.
                Shape::Plain => ev,
                // A signalfd whose mirror is stale (its signal taken since the mirror was set)
                // reports nothing.
                Shape::SignalFd => {
                    let stale_mirror = i.file.upgrade().is_some_and(|f| {
                        object_as::<crate::signals::SignalFd>(&f).is_some_and(|s| s.stale(host))
                    });
                    if stale_mirror { 0 } else { ev }
                }
                Shape::Terminal { .. } => {
                    let read = (EPOLLIN | EPOLLRDNORM | EPOLLPRI) & i.events;
                    if read & EPOLLIN != 0 || i.events & EPOLLIN != 0 {
                        (read | EPOLLIN) | (ev & (EPOLLERR | EPOLLHUP))
                    } else {
                        ev & (EPOLLERR | EPOLLHUP)
                    }
                }
                Shape::Random => (EPOLLIN | EPOLLRDNORM) & i.events,
                // A change answers once: its events, `EPOLLERR` always among them.
                Shape::Change => {
                    let taken = i.file.upgrade().is_some_and(|f| {
                        crate::io::file::sentry_of(&f)
                            .and_then(|o| o.change_watch())
                            .is_some_and(|w| w.take())
                    });
                    if taken {
                        crate::change::CHANGED as u32 & (i.events | EPOLLERR | EPOLLHUP)
                    } else {
                        0
                    }
                }
            };
            ((key, i), bits)
        } else if let Some(ik) = rooms.as_ref().and_then(|r| r.map.get(&key)).copied() {
            match interests.map.get(&ik) {
                Some(i) if i.alive() => ((ik, i), (EPOLLOUT | EPOLLWRNORM) & i.events),
                _ => {
                    stale.push(key);
                    continue;
                }
            }
        } else {
            stale.push(key);
            continue;
        };
        // The interest was found once.
        let (interest_key, i) = i;
        if bits == 0 {
            continue;
        }
        if let Shape::Terminal { room: Some(_) } = i.shape {
            if let Some(&(_, at)) = merged.iter().find(|(k, _)| *k == interest_key) {
                let off = at * EVENT_SIZE;
                let old = u32::from_ne_bytes([out[off], out[off + 1], out[off + 2], out[off + 3]]);
                out[off..off + 4].copy_from_slice(&(old | bits).to_ne_bytes());
                continue;
            }
            merged.push((interest_key, count));
        }
        out.extend_from_slice(&bits.to_ne_bytes());
        out.extend_from_slice(&i.data.to_ne_bytes());
        count += 1;
    }
    (count, stale)
}

/// Ends the stale keys: removes each dead interest and each room mirror whose interest is gone,
/// and deletes from the real `epoll` every such key no interest still holds.
fn end_stale(ctx: &ThreadContext, epoll: &Epoll, stale: &[i32]) {
    let host = Arc::clone(ctx.kernel.host());
    let mut interests = epoll.interests.lock();
    let mut rooms = epoll.rooms.lock();
    let gone = sweep(&mut interests, &mut rooms);
    for &k in stale {
        if !interests.map.contains_key(&k) && !rooms.map.contains_key(&k) {
            let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, k, 0, 0);
        }
    }
    for (k, _) in &gone {
        let _ = host.epoll_ctl(epoll.raw(), EPOLL_CTL_DEL, *k, 0, 0);
    }
    epoll.count.store(interests.map.len(), Ordering::Release);
    drop(rooms);
    drop(interests);
    drop(gone);
}

/// The body of the waits: `maxevents` checks, the descriptor, the waits and the records.
fn wait(
    ctx: &mut ThreadContext,
    epfd: i32,
    addr: u64,
    maxevents: i32,
    zero: bool,
    deadline: Option<Deadline>,
) -> SysResult<u64> {
    if maxevents <= 0 || maxevents > i32::MAX / EVENT_SIZE as i32 {
        return Err(Errno::EINVAL);
    }
    let file = lookup(ctx, epfd)?;
    let Some(epoll) = epoll_of(&file) else {
        return Err(Errno::EINVAL);
    };
    let capacity = (maxevents as usize).min(epoll.len().max(1));
    // The context's buffers: a wait that finds nothing allocates nothing.
    let mut guest = std::mem::take(&mut ctx.io.epoll_events);
    let mut records = std::mem::take(&mut ctx.buf);
    records.clear();
    let answer = loop {
        // 1. Take the guest's events with no timeout; none: block on the real `epoll`.
        if let Err(e) = ctx
            .kernel
            .host()
            .epoll_take(epoll.raw(), &mut guest, capacity)
        {
            break Err(e);
        }
        if guest.is_empty() && !zero {
            let host = ctx.kernel.host();
            let mut set = vec![PollEntry {
                fd: epoll.raw(),
                events: POLLIN,
                revents: 0,
            }];
            let mut took = Ok(0);
            let r = ctx
                .thread
                .block_until(host, deadline, Watch::Fds(&mut set), |_| {
                    took = host.epoll_take(epoll.raw(), &mut guest, capacity);
                    match &took {
                        Ok(0) => None,
                        _ => Some(()),
                    }
                });
            match r {
                Ok(()) => {
                    if let Err(e) = took {
                        break Err(e);
                    }
                }
                Err(WaitEnd::Interrupted) => break Err(Errno::EINTR),
                Err(WaitEnd::Timeout) => break Ok(0),
                Err(WaitEnd::Error(e)) => break Err(e),
            }
        }
        // 2. Map each event once.
        let (count, stale) = map_events(&**ctx.kernel.host(), epoll, &guest, &mut records);
        // 3. Stale events end their interests.
        if !stale.is_empty() {
            end_stale(ctx, epoll, &stale);
        }
        // 4. Only stale events and a timeout other than 0: wait again.
        if count == 0 && !guest.is_empty() && !zero {
            if ctx.thread.interrupted() {
                break Err(Errno::EINTR);
            }
            if deadline.is_some_and(|d| monotonic_ns(&**ctx.kernel.host()) >= d.at_ns) {
                break Ok(0);
            }
            continue;
        }
        break Ok(count as u64);
    };
    // The answer lands before the buffers go back to the context.
    let landed = match answer {
        Ok(count) if count > 0 => land(ctx, addr, &records).map(|()| count),
        other => other,
    };
    if guest.capacity() <= KEPT_EVENTS {
        guest.clear();
        ctx.io.epoll_events = guest;
    }
    if records.capacity() <= KEPT_RECORDS {
        records.clear();
        ctx.buf = records;
    }
    landed
}

/// An `epoll` wait's deadline: no slack.
fn deadline_ms(ctx: &ThreadContext, timeout: i32) -> (bool, Option<Deadline>) {
    match timeout {
        t if t < 0 => (false, None),
        0 => (true, None),
        t => (
            false,
            Some(Deadline {
                at_ns: monotonic_ns(&**ctx.kernel.host()).saturating_add(t as u64 * 1_000_000),
                slack: false,
            }),
        ),
    }
}

fn sys_epoll_wait(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (epfd, addr, max, timeout) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_i32(2), ctx.arg_i32(3));
    let (zero, deadline) = deadline_ms(ctx, timeout);
    wait(ctx, epfd, addr, max, zero, deadline)
}

/// The masked waits: a signal set size of 8 (`EINVAL`), swapped in without `SIGKILL` and
/// `SIGSTOP` for the wait.
fn masked(
    ctx: &mut ThreadContext,
    mask: u64,
    size: u64,
    zero: bool,
    deadline: Option<Deadline>,
) -> SysResult<u64> {
    let (epfd, addr, max) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_i32(2));
    let mask = if mask == 0 {
        None
    } else {
        if size != 8 {
            return Err(Errno::EINVAL);
        }
        Some(crate::io::user::read_u64(ctx, mask)?)
    };
    let masked = mask.map(|m| swap_mask(ctx, m)).is_some();
    let answer = wait(ctx, epfd, addr, max, zero, deadline);
    if masked {
        restore_mask(ctx, &answer);
    }
    answer
}

fn sys_epoll_pwait(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (timeout, mask, size) = (ctx.arg_i32(3), ctx.arg(4), ctx.arg(5));
    let (zero, deadline) = deadline_ms(ctx, timeout);
    masked(ctx, mask, size, zero, deadline)
}

fn sys_epoll_pwait2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (tsp, mask, size) = (ctx.arg(3), ctx.arg(4), ctx.arg(5));
    let (zero, deadline) = if tsp == 0 {
        (false, None)
    } else {
        match crate::io::poll::read_timespec(ctx, tsp)? {
            0 => (true, None),
            t => (
                false,
                Some(Deadline {
                    at_ns: monotonic_ns(&**ctx.kernel.host()).saturating_add(t),
                    slack: false,
                }),
            ),
        }
    };
    masked(ctx, mask, size, zero, deadline)
}

/// Whether a file is a terminal side's (for the tests of a merge).
pub fn is_terminal(file: &OpenFile) -> bool {
    matches!(
        sentry_kind(file),
        Some(SentryKind::Master | SentryKind::Slave)
    )
}

/// `POLLPRI` and `POLLRDNORM` as `epoll` bits, for the readiness of a sentry object.
pub const fn poll_to_epoll(r: i16) -> u32 {
    let mut e = 0;
    if r & POLLIN != 0 {
        e |= EPOLLIN;
    }
    if r & POLLPRI != 0 {
        e |= EPOLLPRI;
    }
    if r & POLLRDNORM != 0 {
        e |= EPOLLRDNORM;
    }
    if r & POLLWRNORM != 0 {
        e |= EPOLLWRNORM;
    }
    e
}

#[cfg(test)]
#[path = "epoll.test.rs"]
mod tests;
