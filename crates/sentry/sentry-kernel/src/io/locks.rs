//! The record-lock table: POSIX and OFD locks, and `flock` of the sentry's own files.
//!
//! The guest kernel sees one owner, the sentry, so only the sentry can make two tenant processes
//! exclude each other. The table has 32 cache-padded shards, made at the first lock, keyed by
//! file: a real file by device and inode, a pseudo file by path, any other object by its
//! address, and a sentry file's `flock` by a key of its own. A POSIX lock's owner is the
//! descriptor table; an OFD lock's (and a sentry `flock`'s) is the open file.
//!
//! Each range of a real descriptor is kept in the guest kernel too, so that a process outside
//! the sentry excludes the tenants and the tenants exclude it; a launcher whose tenant files
//! nothing outside its sentry locks turns that off, and the table alone then answers.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use crate::fs::OpenFile;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, Host, SysResult};
use crate::task::Thread;

/// The shards of the table.
pub const SHARDS: usize = 32;
/// Ranges a shard holds at most: a lock that would grow past it answers `ENOLCK`.
pub const SHARD_RANGES: usize = 16_384;
/// Ranges one owner holds at most over all its files: a quarter of a shard's room.
pub const OWNER_RANGES: usize = SHARD_RANGES / 4;
/// The last offset a lock covers.
pub const OFFSET_MAX: u64 = i64::MAX as u64;
/// Steps of the wait graph a blocking POSIX request walks.
pub const WAIT_STEPS: usize = 10;
/// The mark of an owner that is an open file.
pub const OFD_OWNER: u64 = 1 << 63;

/// What a lock is on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LockKey {
    /// A real file: its device and inode.
    Inode(u64, u64),
    /// A pseudo file: its canonical path.
    Path(Vec<u8>),
    /// Any other object: its address.
    Addr(usize),
    /// A sentry file's `flock`: its path or its address, apart from its record locks.
    Flock(Vec<u8>),
}

impl LockKey {
    /// The key of a file's record locks.
    pub fn of(file: &OpenFile) -> LockKey {
        if file.real.is_some() && file.id.ino != 0 {
            return LockKey::Inode(file.id.dev, file.id.ino);
        }
        if file.real.is_none()
            && let Some(p) = &file.path
        {
            return LockKey::Path(p.to_vec());
        }
        LockKey::Addr(object_addr(file))
    }

    /// The key of a sentry file's `flock`.
    pub fn flock_of(file: &OpenFile) -> LockKey {
        match &file.path {
            Some(p) => LockKey::Flock(p.to_vec()),
            None => LockKey::Flock(object_addr(file).to_le_bytes().to_vec()),
        }
    }

    fn shard(&self) -> usize {
        let mix = match self {
            LockKey::Inode(dev, ino) => ino ^ dev.rotate_left(32),
            LockKey::Path(p) | LockKey::Flock(p) => fnv(p),
            LockKey::Addr(a) => (*a as u64) >> 4,
        };
        (mix.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 59) as usize
    }
}

/// The address that stands for a file with no inode: its object's, else the open file's.
fn object_addr(file: &OpenFile) -> usize {
    match &file.object {
        Some(o) => Arc::as_ptr(o).cast::<u8>() as usize,
        None => std::ptr::from_ref(file) as usize,
    }
}

fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &c in b {
        h ^= u64::from(c);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The owner of an open file's OFD locks and of its sentry `flock`.
pub fn file_owner(file: &OpenFile) -> u64 {
    (std::ptr::from_ref(file) as u64 >> 3) | OFD_OWNER
}

/// One range one owner holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub owner: u64,
    /// First and last offset, both held.
    pub start: u64,
    pub end: u64,
    pub write: bool,
    /// The holder's process (table ID), 0 for an OFD lock.
    pub pid: i32,
}

impl Range {
    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.start <= end && start <= self.end
    }
}

#[derive(Debug, Default)]
struct FileLocks {
    ranges: Vec<Range>,
    waiters: Vec<Arc<Thread>>,
}

#[derive(Debug)]
#[repr(align(128))]
struct Shard {
    files: Lock<FastMap<LockKey, FileLocks>>,
    count: AtomicUsize,
}

impl Default for Shard {
    fn default() -> Shard {
        Shard {
            files: Lock::with_class(fast_map(), "io::locks shard"),
            count: AtomicUsize::new(0),
        }
    }
}

/// A request of a lock or an unlock.
#[derive(Clone, Debug)]
pub struct Request {
    pub key: LockKey,
    pub owner: u64,
    pub start: u64,
    pub end: u64,
    /// `None` unlocks.
    pub write: Option<bool>,
    pub pid: i32,
    /// The real descriptor the guest kernel keeps the same range on, where it has one: a holder
    /// outside the sentry then excludes the tenants too. `None` makes no guest call — a file of
    /// the sentry's own trees, or a release that a close makes (the close drops the guest's
    /// locks of the inode itself).
    pub real: Option<i32>,
}

/// Why a lock was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another owner's range conflicts: that owner.
    Busy(u64),
    /// A holder outside the sentry holds the range: the guest kernel refused it. Nothing wakes
    /// the caller, so a blocking request asks again after a pause.
    Outside,
    Errno(Errno),
}

/// The table, `kernel.io.locks`.
#[derive(Debug)]
pub struct LockTable {
    shards: OnceLock<Box<[Shard]>>,
    /// The ranges of each owner that holds any.
    owners: Lock<FastMap<u64, usize>>,
    /// Which owner each blocked POSIX owner waits for.
    waiting: Lock<FastMap<u64, u64>>,
    /// Whether the guest kernel keeps each range of a real descriptor too, so that a process
    /// outside the sentry excludes the tenants: a launcher turns it off.
    guest: bool,
}

impl Default for LockTable {
    fn default() -> LockTable {
        LockTable::new(true)
    }
}

impl LockTable {
    /// The table; `guest` keeps each range of a real descriptor in the guest kernel as well.
    pub fn new(guest: bool) -> LockTable {
        LockTable {
            shards: OnceLock::new(),
            owners: Lock::with_class(fast_map(), "io::locks owners"),
            waiting: Lock::with_class(fast_map(), "io::locks waiting"),
            guest,
        }
    }

    fn shards(&self) -> &[Shard] {
        self.shards
            .get_or_init(|| (0..SHARDS).map(|_| Shard::default()).collect())
    }

    fn shard(&self, key: &LockKey) -> &Shard {
        &self.shards()[key.shard()]
    }

    /// Whether the table was ever used.
    pub fn made(&self) -> bool {
        self.shards.get().is_some()
    }

    /// The ranges `owner` holds over all its files.
    #[track_caller]
    pub fn held_by(&self, owner: u64) -> usize {
        self.owners.lock().get(&owner).copied().unwrap_or(0)
    }

    /// The first range of another owner over `[start, end]` that conflicts with a lock of
    /// `write` (either side writes).
    #[track_caller]
    pub fn test(
        &self,
        key: &LockKey,
        owner: u64,
        start: u64,
        end: u64,
        write: bool,
    ) -> Option<Range> {
        if !self.made() {
            return None;
        }
        let files = self.shard(key).files.lock();
        files.get(key).and_then(|f| {
            f.ranges
                .iter()
                .find(|r| r.owner != owner && r.overlaps(start, end) && (r.write || write))
                .copied()
        })
    }

    /// A conflicting range of a holder outside the sentry: the guest's `F_GETLK` of the real
    /// descriptor, asked where the table itself is free. Its owner and its pid are 0. A guest
    /// that answers no lock, and a filesystem that holds none, report no holder.
    #[track_caller]
    pub fn outside(
        &self,
        host: &dyn Host,
        real: Option<i32>,
        start: u64,
        end: u64,
        write: bool,
    ) -> Option<Range> {
        let fd = real.filter(|_| self.guest)?;
        let (write, start, end) = host.io_getlk(fd, write, start, end).ok().flatten()?;
        Some(Range {
            owner: 0,
            start,
            end,
            write,
            pid: 0,
        })
    }

    /// Takes or frees a range: a conflict answers the owner that holds it; a lock that grows a
    /// shard past [`SHARD_RANGES`] or its owner past [`OWNER_RANGES`] answers `ENOLCK`. The
    /// owner's ranges join and split; every waiter of the file is woken after a change.
    #[track_caller]
    pub fn set(&self, host: &dyn Host, req: &Request) -> Result<(), Refused> {
        self.set_or_wait(host, req, None)
    }

    /// [`LockTable::set`]; a conflict registers `waiter` under the same hold of the shard's
    /// lock, so no change between the look and the sleep is lost.
    #[track_caller]
    pub fn set_or_wait(
        &self,
        host: &dyn Host,
        req: &Request,
        waiter: Option<&Arc<Thread>>,
    ) -> Result<(), Refused> {
        if req.write.is_none() && !self.made() {
            return Ok(());
        }
        let shard = self.shard(&req.key);
        let woken = {
            let mut files = shard.files.lock();
            let entry = files.entry(req.key.clone()).or_default();
            if let Some(write) = req.write
                && let Some(r) = entry.ranges.iter().find(|r| {
                    r.owner != req.owner && r.overlaps(req.start, req.end) && (r.write || write)
                })
            {
                let blocker = r.owner;
                if let Some(t) = waiter
                    && !entry.waiters.iter().any(|w| Arc::ptr_eq(w, t))
                {
                    entry.waiters.push(Arc::clone(t));
                }
                return Err(Refused::Busy(blocker));
            }
            let (kept, mine): (Vec<Range>, Vec<Range>) =
                entry.ranges.iter().partition(|r| r.owner != req.owner);
            let mut next = cut(&mine, req.start, req.end);
            if let Some(write) = req.write {
                next.push(Range {
                    owner: req.owner,
                    start: req.start,
                    end: req.end,
                    write,
                    pid: req.pid,
                });
                next = join(next);
            }
            let grow = next.len() as isize - mine.len() as isize;
            let full = grow > 0
                && (shard.count.load(Ordering::Relaxed) + grow as usize > SHARD_RANGES
                    || self.held_by(req.owner) + grow as usize > OWNER_RANGES);
            if next == mine || full {
                if entry.ranges.is_empty() && entry.waiters.is_empty() {
                    files.remove(&req.key);
                }
                return if full {
                    Err(Refused::Errno(Errno::ENOLCK))
                } else {
                    // An unlock of nothing, and a lock the owner holds already, make no guest
                    // call.
                    Ok(())
                };
            }
            // The guest kernel keeps the same range of the real descriptor, under the shard's
            // lock, so a holder outside the sentry excludes the tenants as well. A refusal
            // leaves the table as it was.
            if let Some(fd) = req.real.filter(|_| self.guest)
                && let Err(refused) = mirror(host, fd, req, &kept)
            {
                if entry.ranges.is_empty() && entry.waiters.is_empty() {
                    files.remove(&req.key);
                }
                return Err(refused);
            }
            self.count(req.owner, grow);
            if grow >= 0 {
                shard.count.fetch_add(grow as usize, Ordering::Relaxed);
            } else {
                shard.count.fetch_sub((-grow) as usize, Ordering::Relaxed);
            }
            let mut ranges = kept;
            ranges.extend(next);
            entry.ranges = ranges;
            let woken = std::mem::take(&mut entry.waiters);
            if entry.ranges.is_empty() {
                files.remove(&req.key);
            }
            woken
        };
        for t in woken {
            t.wake(host);
        }
        Ok(())
    }

    #[track_caller]
    fn count(&self, owner: u64, grow: isize) {
        if grow == 0 {
            return;
        }
        let mut owners = self.owners.lock();
        let n = owners.entry(owner).or_insert(0);
        *n = (*n as isize + grow).max(0) as usize;
        if *n == 0 {
            owners.remove(&owner);
        }
    }

    /// Registers a waiter of the file before a look, so no change is lost.
    #[track_caller]
    pub fn add_waiter(&self, key: &LockKey, thread: &Arc<Thread>) {
        let mut files = self.shard(key).files.lock();
        let entry = files.entry(key.clone()).or_default();
        if !entry.waiters.iter().any(|t| Arc::ptr_eq(t, thread)) {
            entry.waiters.push(Arc::clone(thread));
        }
    }

    /// Takes a waiter off after its wait.
    #[track_caller]
    pub fn remove_waiter(&self, key: &LockKey, thread: &Arc<Thread>) {
        let mut files = self.shard(key).files.lock();
        if let Some(entry) = files.get_mut(key) {
            entry.waiters.retain(|t| !Arc::ptr_eq(t, thread));
            if entry.ranges.is_empty() && entry.waiters.is_empty() {
                files.remove(key);
            }
        }
    }

    /// Records that `owner` waits for `blocker`, after a walk of the wait graph: a walk of at
    /// most [`WAIT_STEPS`] steps that returns to `owner` answers `EDEADLK`.
    #[track_caller]
    pub fn wait_for(&self, owner: u64, blocker: u64) -> SysResult<()> {
        let mut waiting = self.waiting.lock();
        let mut at = blocker;
        for _ in 0..WAIT_STEPS {
            if at == owner {
                return Err(Errno::EDEADLK);
            }
            match waiting.get(&at) {
                Some(&next) => at = next,
                None => break,
            }
        }
        if at == owner {
            return Err(Errno::EDEADLK);
        }
        waiting.insert(owner, blocker);
        Ok(())
    }

    /// `owner` waits no more.
    #[track_caller]
    pub fn done_waiting(&self, owner: u64) {
        self.waiting.lock().remove(&owner);
    }

    /// Drops every range of `owner` on the file of `key` (a close of a descriptor of it, an OFD
    /// file's last drop).
    pub fn release_on(&self, host: &dyn Host, key: &LockKey, owner: u64) {
        if !self.made() || self.held_by(owner) == 0 {
            return;
        }
        let _ = self.set(
            host,
            &Request {
                key: key.clone(),
                owner,
                start: 0,
                end: OFFSET_MAX,
                write: None,
                pid: 0,
                // The close that releases them drops the guest's locks of the inode itself.
                real: None,
            },
        );
    }

    /// Drops every range of `owner` (the end of a descriptor table).
    pub fn release_owner(&self, host: &dyn Host, owner: u64) {
        if !self.made() || self.held_by(owner) == 0 {
            return;
        }
        for shard in self.shards() {
            let keys: Vec<LockKey> = shard
                .files
                .lock()
                .iter()
                .filter(|(_, f)| f.ranges.iter().any(|r| r.owner == owner))
                .map(|(k, _)| k.clone())
                .collect();
            for k in keys {
                self.release_on(host, &k, owner);
            }
            if self.held_by(owner) == 0 {
                return;
            }
        }
    }
}

/// Keeps the request's range on the real descriptor as well: a lock takes `[start, end]`, an
/// unlock frees only the gaps that no other sentry owner holds, since the guest kernel holds one
/// lock for the whole sentry. `EAGAIN` and `EACCES` of a lock are a holder outside the sentry;
/// every other refusal, and every refusal of an unlock, leaves the table's own lock standing: a
/// filesystem that holds no record lock must not refuse the tenants their exclusion.
fn mirror(host: &dyn Host, fd: i32, req: &Request, others: &[Range]) -> Result<(), Refused> {
    let Some(write) = req.write else {
        for (start, end) in gaps(others, req.start, req.end) {
            let _ = host.io_setlk(fd, None, start, end);
        }
        return Ok(());
    };
    match host.io_setlk(fd, Some(write), req.start, req.end) {
        Err(e) if e == Errno::EAGAIN || e == Errno::EACCES => Err(Refused::Outside),
        _ => Ok(()),
    }
}

/// The parts of `[start, end]` that no range of `others` covers, in order.
fn gaps(others: &[Range], start: u64, end: u64) -> Vec<(u64, u64)> {
    let mut held: Vec<(u64, u64)> = others
        .iter()
        .filter(|r| r.overlaps(start, end))
        .map(|r| (r.start.max(start), r.end.min(end)))
        .collect();
    held.sort_unstable();
    let mut out = Vec::with_capacity(held.len() + 1);
    let mut at = start;
    for (s, e) in held {
        if s > at {
            out.push((at, s - 1));
        }
        at = at.max(e.saturating_add(1));
        if at > end {
            return out;
        }
    }
    out.push((at, end));
    out
}

/// `ranges` less `[start, end]`: each range that crosses an end splits.
fn cut(ranges: &[Range], start: u64, end: u64) -> Vec<Range> {
    let mut out = Vec::with_capacity(ranges.len() + 1);
    for r in ranges {
        if !r.overlaps(start, end) {
            out.push(*r);
            continue;
        }
        if r.start < start {
            out.push(Range {
                end: start - 1,
                ..*r
            });
        }
        if r.end > end {
            out.push(Range {
                start: end + 1,
                ..*r
            });
        }
    }
    out
}

/// One owner's ranges sorted, with touching ranges of one type joined.
fn join(mut ranges: Vec<Range>) -> Vec<Range> {
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<Range> = Vec::with_capacity(ranges.len());
    for r in ranges {
        if let Some(last) = out.last_mut()
            && last.write == r.write
            && last.end.checked_add(1).is_none_or(|e| e >= r.start)
        {
            last.end = last.end.max(r.end);
            continue;
        }
        out.push(r);
    }
    out
}

/// What drops an open file's OFD locks and sentry `flock` at its last drop.
#[derive(Debug)]
pub struct FileLockEnd {
    table: Weak<LockTable>,
    host: Weak<dyn Host>,
    keys: Lock<Vec<LockKey>>,
    owner: u64,
}

impl FileLockEnd {
    pub fn new(table: &Arc<LockTable>, host: &Arc<dyn Host>, owner: u64) -> FileLockEnd {
        FileLockEnd {
            table: Arc::downgrade(table),
            host: Arc::downgrade(host),
            keys: Lock::with_class(Vec::new(), "io::locks file keys"),
            owner,
        }
    }

    /// Remembers a key the file locked.
    #[track_caller]
    pub fn add(&self, key: &LockKey) {
        let mut keys = self.keys.lock();
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }

    /// The file's last drop: its locks go.
    pub fn end(&self) {
        let (Some(table), Some(host)) = (self.table.upgrade(), self.host.upgrade()) else {
            return;
        };
        let keys = std::mem::take(&mut *self.keys.lock());
        for k in keys {
            table.release_on(&*host, &k, self.owner);
        }
    }
}

#[cfg(test)]
#[path = "locks.test.rs"]
mod tests;
