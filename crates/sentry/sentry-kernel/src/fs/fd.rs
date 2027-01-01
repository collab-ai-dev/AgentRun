//! Descriptors: the open file, a process's table of open files, the thread's descriptor cache,
//! the descriptors a spawn attaches, and the end of a descriptor with the last-close rule.
//!
//! **The table.** Numbers below 4,096 live in a dense array that ends at its last taken slot;
//! numbers from 4,096 up in an ordered map. Allocation starts at `max(min, all_taken_below)`.
//! Sixteen change counts (stripe `fd & 15`) count every change that takes a file out of a number;
//! an insert into a free number counts nothing, so no cache ever holds a free number.
//!
//! **The cache.** Each thread's context keeps four slots of `(fd, weak open file, count seen)`. A
//! hit needs the same stripe count and takes no lock; a miss takes the table lock and remembers
//! the entry; an install puts its new number in the opener's cache.

use std::any::Any;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use super::slots::{self, Ask, OpenNaming, TableSlots};
use super::types::{
    FileId, O_ACCMODE, O_APPEND, O_CLOEXEC, O_CREAT, O_DIRECT, O_DIRECTORY, O_EXCL, O_LARGEFILE,
    O_NOATIME, O_NOCTTY, O_NOFOLLOW, O_PATH, O_TRUNC, Stat,
};
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, Naming, Space, SysResult};
use crate::task::Process;

/// The kind of an attached descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachedKind {
    /// A pipe file, non-blocking.
    Pipe,
    /// A socket file, non-blocking.
    Socket,
    /// Anything else: a regular file.
    File,
}

/// A descriptor the control channel received for a spawn.
#[derive(Clone, Debug)]
pub struct Attached {
    /// The number it becomes.
    pub target: i32,
    pub fd: HostFd,
    /// The status its sender opened it with: the access mode, `O_APPEND`, `O_DIRECT` and
    /// `O_NOATIME`.
    pub status: u32,
    pub kind: AttachedKind,
}

/// `fs.nr_open` at the start, 2^20.
pub const NR_OPEN: i32 = 1 << 20;
/// The most `fs.nr_open` may become, and so the bound of every table's numbers; below it the soft
/// `RLIMIT_NOFILE`, which `fs.nr_open` bounds when it is set, decides.
pub const NR_OPEN_MAX: i32 = 2_147_483_584;
/// Numbers below this live in the dense array.
pub const DENSE: i32 = 4096;
/// The change counts of a table.
pub const STRIPES: usize = 16;
/// The slots of a thread's descriptor cache.
pub const CACHE_SLOTS: usize = 4;

/// The kind of an open file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Regular,
    Directory,
    /// A link, opened `O_PATH | O_NOFOLLOW`.
    Symlink,
    Fifo,
    Socket,
    Pipe,
    EventFd,
    TimerFd,
    Inotify,
    MemFd,
    Epoll,
    SignalFd,
    PidFd,
    /// A file of a sentry tree, `/proc/<pid>/mem` among them.
    Pseudo,
    PseudoDir,
    Device,
    Terminal,
    Namespace,
    MessageQueue,
    FsContext,
    /// A path-only object of a sentry tree, or an anonymous object an `O_PATH` open through
    /// `/proc/<pid>/fd` named.
    PathOnly,
    Aio,
}

impl FileKind {
    /// The kind of a real file of type `kind` (the `S_IFMT` bits).
    pub fn of_type(kind: u32) -> FileKind {
        match kind {
            super::types::S_IFDIR => FileKind::Directory,
            super::types::S_IFLNK => FileKind::Symlink,
            super::types::S_IFIFO => FileKind::Fifo,
            super::types::S_IFSOCK => FileKind::Socket,
            _ => FileKind::Regular,
        }
    }

    /// Whether `F_GETFL` adds `O_LARGEFILE`: every file an open made, but no pipe, socket,
    /// eventfd, timerfd, inotify, `epoll`, signalfd or pidfd.
    pub fn shows_largefile(self) -> bool {
        !matches!(
            self,
            FileKind::Pipe
                | FileKind::Socket
                | FileKind::EventFd
                | FileKind::TimerFd
                | FileKind::Inotify
                | FileKind::Epoll
                | FileKind::SignalFd
                | FileKind::PidFd
        )
    }
}

/// What another subsystem keeps in an open file of its own kind: a pipe's ends, an `epoll`'s
/// interest table, a pseudo file's node. The files subsystem keeps it and asks it for a stat.
pub trait FileObject: Send + Sync + fmt::Debug {
    fn as_any(&self) -> &dyn Any;

    /// The object as its open file keeps it typed: a socket, or a sentry file of the I/O calls;
    /// [`Typed::None`] for every other object. Asked once, when the file is made.
    fn typed(self: Arc<Self>) -> Typed {
        Typed::None
    }

    /// The stat of a file with no real descriptor; an anonymous inode by default.
    fn stat(&self) -> SysResult<Stat> {
        Ok(Stat {
            mode: 0o600,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        })
    }

    /// The next `getdents64` records, at most `count` bytes of them, of a directory the sentry
    /// serves itself (the object keeps its own offset); `None` for a file that is no such
    /// directory.
    fn dirents(&self, _ctx: &ThreadContext, _count: usize) -> Option<SysResult<Vec<u8>>> {
        None
    }
}

/// What a filesystem owes at the close of a file, as an open file remembers it.
const FLUSH_UNREAD: u8 = 0;
const FLUSH_NONE: u8 = 1;
const FLUSH_OWED: u8 = 2;

/// What makes an open file.
#[derive(Debug)]
pub struct OpenFileInit {
    pub kind: FileKind,
    /// The status flags the tenant sees.
    pub status: u32,
    pub real: Option<HostFd>,
    /// The view path its open resolved.
    pub path: Option<Arc<[u8]>>,
    /// The view mount its open went through, 0 for none.
    pub mount: u64,
    pub id: FileId,
    pub object: Option<Arc<dyn FileObject>>,
}

/// An open file's object as the looks of every read and write ask it: a `match`, with no call
/// through a vtable.
#[derive(Debug, Clone, Default)]
pub enum Typed {
    /// No object, or one of neither kind.
    #[default]
    None,
    Socket(Arc<crate::net::Socket>),
    Io(Arc<crate::io::file::IoObject>),
}

/// The sentry's open file description.
pub struct OpenFile {
    pub kind: FileKind,
    status: AtomicU32,
    /// The real descriptor, for a real file.
    pub real: Option<HostFd>,
    /// The view path its open resolved.
    pub path: Option<Arc<[u8]>>,
    /// The ID of the view mount its open went through, 0 for a file no open of a view mount made.
    pub mount: u64,
    /// The type, device and inode its open recorded.
    pub id: FileId,
    /// Another subsystem's part.
    pub object: Option<Arc<dyn FileObject>>,
    /// The same part, typed: set by the one constructor, so it always agrees with `object`.
    typed: Typed,
    flush: AtomicU8,
    /// The count of calls toward the pages of numbers ([`OpenFile::direct_turn`]).
    direct: AtomicU8,
    /// The credential ID of the first installer, 0 before the first install.
    opener: AtomicU64,
    /// Set by the record-lock code while the file may hold a POSIX lock: the removal of a number
    /// then releases the table's locks on it.
    pub posix_locked: AtomicBool,
    /// Set when the real description is shared with a process outside the sentry ([`OpenFile::share_out`]).
    shared_out: AtomicBool,
    /// Set by the record-lock code at the file's first OFD lock or sentry `flock`: its last drop
    /// ends them.
    pub lock_end: std::sync::OnceLock<crate::io::locks::FileLockEnd>,
    /// Set when a detaching unmount moved the file's place to a detached place: the file's path
    /// there, and the place's pin, which the file keeps until its last drop.
    pub detached: std::sync::OnceLock<(Arc<[u8]>, Arc<super::view::Pin>)>,
    /// Set by the open of a real file through a view mount: its hold on that mount, which reads
    /// the mount's `noexec` and counts the file as a writer of the mount when it is open for
    /// writing.
    pub through: Option<super::view::Through>,
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        if let Some(end) = self.lock_end.get() {
            end.end();
        }
    }
}

impl OpenFile {
    pub fn new(init: OpenFileInit) -> Arc<OpenFile> {
        OpenFile::new_through(init, None)
    }

    /// A file whose open went through a view mount, holding it from its making.
    pub fn new_through(init: OpenFileInit, through: Option<super::view::Through>) -> Arc<OpenFile> {
        let typed = init
            .object
            .as_ref()
            .map_or(Typed::None, |o| Arc::clone(o).typed());
        Arc::new(OpenFile {
            kind: init.kind,
            status: AtomicU32::new(init.status),
            real: init.real,
            path: init.path,
            mount: init.mount,
            id: init.id,
            object: init.object,
            typed,
            flush: AtomicU8::new(FLUSH_UNREAD),
            direct: AtomicU8::new(0),
            opener: AtomicU64::new(0),
            posix_locked: AtomicBool::new(false),
            shared_out: AtomicBool::new(false),
            lock_end: std::sync::OnceLock::new(),
            detached: std::sync::OnceLock::new(),
            through,
        })
    }

    /// The file with the view path and mount its open went through, in place of the path its
    /// maker gave it; a file another holder shares already stays as it is.
    pub fn at_view_path(self: Arc<Self>, path: Arc<[u8]>, mount: u64) -> Arc<OpenFile> {
        match Arc::try_unwrap(self) {
            Ok(mut f) => {
                f.path = Some(path);
                f.mount = mount;
                Arc::new(f)
            }
            Err(shared) => shared,
        }
    }

    /// The file of a tree with the view mount that showed it, so its link shows the place through
    /// that mount; a file another holder shares already stays as it is.
    pub fn through_mount(self: Arc<Self>, mount: u64) -> Arc<OpenFile> {
        match Arc::try_unwrap(self) {
            Ok(mut f) => {
                f.mount = mount;
                Arc::new(f)
            }
            Err(shared) => shared,
        }
    }

    /// The file's socket, when it is a socket of the sentry's.
    pub fn socket(&self) -> Option<&crate::net::Socket> {
        match &self.typed {
            Typed::Socket(s) => Some(s),
            _ => None,
        }
    }

    /// The file's sentry object of the I/O calls, when it has one.
    pub fn io_object(&self) -> Option<&crate::io::file::IoObject> {
        match &self.typed {
            Typed::Io(o) => Some(o),
            _ => None,
        }
    }

    /// The view path of the file now: its detached path once a detaching unmount moved it.
    pub fn view_path(&self) -> Option<Arc<[u8]>> {
        match self.detached.get() {
            Some((path, _)) => Some(Arc::clone(path)),
            None => self.path.clone(),
        }
    }

    /// The status flags the tenant sees.
    pub fn status(&self) -> u32 {
        self.status.load(Ordering::Relaxed)
    }

    pub fn set_status(&self, status: u32) {
        self.status.store(status, Ordering::Relaxed);
    }

    /// Marks the real description shared with a process outside the sentry: a send carried it to
    /// a peer the sentry does not hold, or a receive brought it from one. That process may change
    /// the flags the guest keeps (`O_APPEND`, `O_DIRECT`, `O_NOATIME`), so from then on `F_GETFL`
    /// reads them from the real descriptor and `F_SETFL` always sets them there.
    pub fn share_out(&self) {
        self.shared_out.store(true, Ordering::Release);
    }

    /// Whether the real description is shared with a process outside the sentry.
    pub fn shared_out(&self) -> bool {
        self.shared_out.load(Ordering::Acquire)
    }

    /// What `F_GETFL` answers.
    pub fn getfl(&self) -> u32 {
        let s = self.status();
        if s & O_PATH == 0 && self.kind.shows_largefile() {
            s | O_LARGEFILE
        } else {
            s
        }
    }

    /// Whether this is an `O_PATH` file.
    pub fn is_path(&self) -> bool {
        self.status() & O_PATH != 0
    }

    /// The raw real descriptor.
    pub fn raw(&self) -> Option<i32> {
        self.real.as_ref().map(HostFd::raw)
    }

    /// Whether it is open for reading: not `O_PATH`, access mode read or read-write.
    pub fn readable(&self) -> bool {
        let s = self.status();
        s & O_PATH == 0 && matches!(s & O_ACCMODE, 0 | 2)
    }

    /// Whether it is open for writing.
    pub fn writable(&self) -> bool {
        let s = self.status();
        s & O_PATH == 0 && matches!(s & O_ACCMODE, 1 | 2)
    }

    /// The credential ID of the first installer.
    pub fn opener(&self) -> u64 {
        self.opener.load(Ordering::Acquire)
    }

    /// Records the opener at the first install.
    pub fn record_opener(&self, id: u64) {
        let _ = self
            .opener
            .compare_exchange(0, id, Ordering::AcqRel, Ordering::Acquire);
    }

    /// The direct count at a call that may ask for a slot: calls 1 to 7 only count; the 8th asks
    /// `ask` once (whether the file's filesystem may serve answers) and keeps the answer, so later
    /// calls ask nothing. Relaxed: racing threads may lose a count, which delays the slot by a
    /// call.
    pub fn direct_turn(&self, ask: impl FnOnce() -> bool) -> bool {
        match self.direct.load(Ordering::Relaxed) {
            slots::DIRECT_YES => true,
            slots::DIRECT_NEVER => false,
            n if n + 1 < slots::DIRECT_ASK_AT => {
                self.direct.store(n + 1, Ordering::Relaxed);
                false
            }
            _ => self.direct_now(ask),
        }
    }

    /// The direct count's answer now: asked once with `ask` and kept, whatever the count.
    pub fn direct_now(&self, ask: impl FnOnce() -> bool) -> bool {
        match self.direct.load(Ordering::Relaxed) {
            slots::DIRECT_YES => true,
            slots::DIRECT_NEVER => false,
            _ => {
                let yes = ask();
                self.direct.store(
                    if yes {
                        slots::DIRECT_YES
                    } else {
                        slots::DIRECT_NEVER
                    },
                    Ordering::Relaxed,
                );
                yes
            }
        }
    }

    /// The file's device where its open's stat named one: the host asks no stat to learn it.
    pub fn known_dev(&self) -> Option<u64> {
        (self.id.dev != 0).then_some(self.id.dev)
    }

    /// Whether its filesystem flushes at each close, asked once and kept.
    fn owes_flush(&self, host: &dyn Host, fd: i32) -> bool {
        match self.flush.load(Ordering::Relaxed) {
            FLUSH_NONE => false,
            FLUSH_OWED => true,
            _ => {
                let owed = host.flushes_at_close(fd, self.known_dev());
                self.flush.store(
                    if owed { FLUSH_OWED } else { FLUSH_NONE },
                    Ordering::Relaxed,
                );
                owed
            }
        }
    }
}

impl fmt::Debug for OpenFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenFile")
            .field("kind", &self.kind)
            .field("status", &self.status())
            .field("real", &self.raw())
            .field("mount", &self.mount)
            .finish_non_exhaustive()
    }
}

/// The status an open leaves: for `O_PATH` only `O_PATH | O_DIRECTORY | O_NOFOLLOW`, else the
/// flags less `O_CREAT`, `O_EXCL`, `O_NOCTTY`, `O_TRUNC` and `O_CLOEXEC`.
pub fn open_status(flags: u32) -> u32 {
    if flags & O_PATH != 0 {
        flags & (O_PATH | O_DIRECTORY | O_NOFOLLOW)
    } else {
        flags & !(O_CREAT | O_EXCL | O_NOCTTY | O_TRUNC | O_CLOEXEC)
    }
}

/// One number of a table.
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: Arc<OpenFile>,
    pub cloexec: bool,
    /// The pages of numbers name this entry: its number's slot names its file or a sink.
    named: bool,
}

impl Entry {
    fn new(file: Arc<OpenFile>, cloexec: bool) -> Entry {
        Entry {
            file,
            cloexec,
            named: false,
        }
    }

    /// Whether the pages of numbers name this entry.
    pub fn named(&self) -> bool {
        self.named
    }
}

#[derive(Debug, Default)]
struct Entries {
    dense: Vec<Option<Entry>>,
    sparse: BTreeMap<i32, Entry>,
    /// Every number below it is taken or held.
    taken_below: i32,
    /// The numbers that calls hold for a file they have yet to get; nearly always none.
    held: Vec<i32>,
    /// The pages of numbers the table writes and its entries' slots.
    slots: TableSlots,
}

impl Drop for Entries {
    /// The end of a table clears every slot it wrote: the address space can outlive the table.
    fn drop(&mut self) {
        self.clear_slots();
    }
}

impl Entries {
    /// A copy: the same open files, no pages, no flag set; naming off where `off`. A number that a
    /// call holds is free in it.
    fn copied(&self, off: bool) -> Entries {
        let clean = |e: &Entry| Entry::new(Arc::clone(&e.file), e.cloexec);
        Entries {
            dense: self.dense.iter().map(|e| e.as_ref().map(clean)).collect(),
            sparse: self.sparse.iter().map(|(&n, e)| (n, clean(e))).collect(),
            taken_below: self
                .held
                .iter()
                .fold(self.taken_below, |low, &n| low.min(n)),
            held: Vec::new(),
            slots: TableSlots {
                off,
                ..TableSlots::default()
            },
        }
    }

    /// Rule 1 of the slot store: before an entry leaves its number, a set flag is cleared, the
    /// count lowered and the slot cleared.
    fn unname(&mut self, n: i32) {
        let named = match self.get_mut(n) {
            Some(e) if e.named => {
                e.named = false;
                true
            }
            _ => false,
        };
        if named {
            self.slots.unnamed(n);
        }
    }

    /// Clears every slot the table wrote.
    fn clear_slots(&mut self) {
        if self.slots.named == 0 {
            return;
        }
        let mut cleared = Vec::with_capacity(self.slots.named);
        for (i, e) in self.dense.iter_mut().enumerate() {
            if let Some(e) = e
                && e.named
            {
                e.named = false;
                cleared.push(i as i32);
            }
        }
        for (&n, e) in &mut self.sparse {
            if e.named {
                e.named = false;
                cleared.push(n);
            }
        }
        for n in cleared {
            self.slots.unnamed(n);
        }
    }

    /// Steps 5 and 6 of a call's ask, under the table's lock: names `n` when it still holds
    /// `file`, the table may name, and the pages of the caller's space are the table's.
    fn name(&mut self, n: i32, file: &Arc<OpenFile>, ask: &Ask<'_>) -> bool {
        if self.slots.off || !ask.map_alone() {
            return false;
        }
        let named = match self.get(n) {
            Some(e) if Arc::ptr_eq(&e.file, file) => e.named,
            _ => return false,
        };
        if !self.ready(ask.space, ask.units) {
            return false;
        }
        named || self.write(n, ask.real)
    }

    /// The pages of the caller's space, by the table's record: a recorded space that is alive
    /// and another clears every slot and turns naming off; one that ended clears its slots, lets
    /// the pages go and starts the units again; a table with no pages adds `units` and takes the
    /// pages of `space` at [`slots::TAKE_UNITS`].
    fn ready(&mut self, space: &Arc<dyn Space>, units: u8) -> bool {
        if let Some(pages) = &self.slots.pages {
            if pages.ended() {
                self.clear_slots();
                self.slots.forget_pages();
            } else if self.slots.space != space.id() {
                self.clear_slots();
                self.slots.off = true;
                return false;
            }
        }
        if self.slots.pages.is_none() {
            self.slots.units = self.slots.units.saturating_add(units);
            if self.slots.units < slots::TAKE_UNITS {
                return false;
            }
            let Some(pages) = space.numbers() else {
                return false;
            };
            self.slots.pages = Some(pages);
            self.slots.space = space.id();
        }
        true
    }

    /// Writes the slot of `n` (real descriptor `real`, or a sink for `None`); on "no page" maps
    /// the page of `n` once and writes again. On success the entry's flag is set.
    fn write(&mut self, n: i32, real: Option<i32>) -> bool {
        // The pages are borrowed: a named install writes no count of their own.
        let naming = {
            let Some(pages) = self.slots.pages.as_ref() else {
                return false;
            };
            let name = || match real {
                Some(r) => pages.name_file(n, r),
                None => pages.name_sink(n),
            };
            let mut naming = name();
            if naming == Naming::NoPage && pages.more(n) {
                naming = name();
            }
            naming
        };
        if naming != Naming::Named {
            return false;
        }
        match self.get_mut(n) {
            Some(e) => {
                e.named = true;
                self.slots.named += 1;
                true
            }
            None => {
                if let Some(pages) = self.slots.pages.as_ref() {
                    pages.clear(n);
                }
                false
            }
        }
    }

    fn get(&self, n: i32) -> Option<&Entry> {
        if n < DENSE {
            self.dense.get(n as usize).and_then(Option::as_ref)
        } else {
            self.sparse.get(&n)
        }
    }

    fn get_mut(&mut self, n: i32) -> Option<&mut Entry> {
        if n < DENSE {
            self.dense.get_mut(n as usize).and_then(Option::as_mut)
        } else {
            self.sparse.get_mut(&n)
        }
    }

    /// The first number from `from` that holds no file and that no call holds.
    fn first_free(&self, from: i32) -> i32 {
        let mut n = self.first_empty(from);
        while self.held.contains(&n) {
            n = self.first_empty(n + 1);
        }
        n
    }

    /// The first number from `from` that holds no file.
    fn first_empty(&self, from: i32) -> i32 {
        let mut n = from;
        while n < DENSE {
            match self.dense.get(n as usize) {
                Some(Some(_)) => n += 1,
                _ => return n,
            }
        }
        for &k in self.sparse.range(n..).map(|(k, _)| k) {
            if k != n {
                return n;
            }
            n += 1;
        }
        n
    }

    /// Puts `entry` at `n`; answers the entry it replaced, its slot cleared first.
    fn put(&mut self, n: i32, entry: Entry) -> Option<Entry> {
        self.unname(n);
        if n < DENSE {
            let i = n as usize;
            if self.dense.len() <= i {
                self.dense.resize_with(i + 1, || None);
            }
            self.dense[i].replace(entry)
        } else {
            self.sparse.insert(n, entry)
        }
    }

    /// Takes the entry at `n`: trailing empties go, and an array with capacity above 64 and
    /// length below a quarter of it shrinks to twice its length.
    fn take(&mut self, n: i32) -> Option<Entry> {
        self.unname(n);
        let old = if n < DENSE {
            let i = n as usize;
            let old = self.dense.get_mut(i).and_then(Option::take);
            if old.is_some() {
                // The last slot taken: one scan back finds the new end.
                if i + 1 == self.dense.len() {
                    let end = self.dense[..i]
                        .iter()
                        .rposition(Option::is_some)
                        .map_or(0, |j| j + 1);
                    self.dense.truncate(end);
                }
                let cap = self.dense.capacity();
                if cap > 64 && self.dense.len() < cap / 4 {
                    self.dense.shrink_to((self.dense.len() * 2).max(64));
                }
            }
            old
        } else {
            self.sparse.remove(&n)
        };
        if old.is_some() && n < self.taken_below {
            self.taken_below = n;
        }
        old
    }

    fn last(&self) -> Option<i32> {
        if let Some((&k, _)) = self.sparse.last_key_value() {
            return Some(k);
        }
        self.dense
            .iter()
            .rposition(Option::is_some)
            .map(|i| i as i32)
    }

    fn numbers(&self) -> Vec<i32> {
        let mut v: Vec<i32> = self
            .dense
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_some())
            .map(|(i, _)| i as i32)
            .collect();
        v.extend(self.sparse.keys().copied());
        v
    }

    fn count(&self) -> usize {
        self.dense.iter().filter(|e| e.is_some()).count() + self.sparse.len()
    }
}

static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);

/// A descriptor table, shared by `CLONE_FILES`. It is the owner of its POSIX locks.
pub struct FdTable {
    entries: Lock<Entries>,
    stripes: [AtomicU64; STRIPES],
    owner: u64,
    /// The threads whose table it is; other references (a cache, a `/proc` reader) do not count.
    users: AtomicUsize,
}

impl Default for FdTable {
    fn default() -> FdTable {
        FdTable::with_entries(Entries::default())
    }
}

impl fmt::Debug for FdTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FdTable")
            .field("owner", &self.owner)
            .field("len", &self.len())
            .finish()
    }
}

impl FdTable {
    fn with_entries(entries: Entries) -> FdTable {
        FdTable {
            entries: Lock::new(entries),
            stripes: std::array::from_fn(|_| AtomicU64::new(0)),
            owner: NEXT_OWNER.fetch_add(1, Ordering::Relaxed),
            users: AtomicUsize::new(1),
        }
    }

    /// One more thread shares the table (`CLONE_FILES`).
    pub fn joined(&self) {
        self.users.fetch_add(1, Ordering::AcqRel);
    }

    /// A thread whose table it was leaves it: answers whether it was the last.
    pub fn left(&self) -> bool {
        self.users.fetch_sub(1, Ordering::AcqRel) == 1
    }

    /// A table whose numbers hold the attached descriptors. A target below 0 or past
    /// [`NR_OPEN_MAX`], or a number named twice, answers `EINVAL`.
    pub fn from_attached(attached: Vec<Attached>) -> SysResult<FdTable> {
        let mut e = Entries::default();
        for a in attached {
            if a.target < 0 || a.target >= NR_OPEN_MAX || e.get(a.target).is_some() {
                return Err(Errno::EINVAL);
            }
            let kind = match a.kind {
                AttachedKind::Pipe => FileKind::Pipe,
                AttachedKind::Socket => FileKind::Socket,
                AttachedKind::File => FileKind::Regular,
            };
            let file = OpenFile::new(OpenFileInit {
                kind,
                status: a.status & (O_ACCMODE | O_APPEND | O_DIRECT | O_NOATIME),
                real: Some(a.fd),
                path: None,
                mount: 0,
                id: FileId::default(),
                object: None,
            });
            e.put(a.target, Entry::new(file, false));
        }
        let mut n = 0;
        while e.get(n).is_some() {
            n += 1;
        }
        e.taken_below = n;
        Ok(FdTable::with_entries(e))
    }

    /// The owner of the table's POSIX locks.
    pub fn owner(&self) -> u64 {
        self.owner
    }

    /// The change count of `fd`'s stripe.
    pub fn stripe(&self, fd: i32) -> u64 {
        self.stripes[(fd as usize) & (STRIPES - 1)].load(Ordering::Acquire)
    }

    fn bump(&self, fd: i32) {
        self.stripes[(fd as usize) & (STRIPES - 1)].fetch_add(1, Ordering::Release);
    }

    /// The entry at `fd`.
    #[track_caller]
    pub fn entry(&self, fd: i32) -> Option<Entry> {
        if fd < 0 {
            return None;
        }
        self.entries.lock().get(fd).cloned()
    }

    /// The file at `fd`.
    #[track_caller]
    pub fn get(&self, fd: i32) -> Option<Arc<OpenFile>> {
        self.entry(fd).map(|e| e.file)
    }

    /// The file at `fd` and its stripe count, read under one hold of the lock.
    #[track_caller]
    fn get_seen(&self, fd: i32) -> Option<(Arc<OpenFile>, u64)> {
        let e = self.entries.lock();
        let file = e.get(fd)?.file.clone();
        Some((file, self.stripe(fd)))
    }

    /// Installs `file` at the first free number from `min`; at or above `limit` (the soft
    /// `RLIMIT_NOFILE`) or [`NR_OPEN_MAX`] it answers `EMFILE`. Answers the number and its stripe
    /// count.
    #[track_caller]
    pub fn insert(
        &self,
        file: Arc<OpenFile>,
        min: i32,
        cloexec: bool,
        limit: u64,
    ) -> SysResult<(i32, u64)> {
        let mut e = self.entries.lock();
        let at_mark = min <= e.taken_below;
        let n = e.first_free(min.max(e.taken_below));
        if u64::try_from(n).map_or(true, |n| n >= limit) || n >= NR_OPEN_MAX {
            return Err(Errno::EMFILE);
        }
        e.put(n, Entry::new(file, cloexec));
        if at_mark {
            e.taken_below = n + 1;
        }
        Ok((n, self.stripe(n)))
    }

    /// [`FdTable::insert`] by an open of a regular real file (`real`), and step 3 of the open's
    /// naming under the same hold of the lock: naming off answers nothing; a table with no pages
    /// adds [`slots::OPEN_UNITS`] and answers "due" at [`slots::TAKE_UNITS`]; a table whose
    /// recorded space is not `space`, or ended, answers "due"; without `direct` "bound";
    /// otherwise the number is named: "entered", or nothing.
    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub fn insert_naming(
        &self,
        file: Arc<OpenFile>,
        min: i32,
        cloexec: bool,
        limit: u64,
        space: &Arc<dyn Space>,
        real: i32,
        direct: bool,
    ) -> SysResult<(i32, u64, OpenNaming)> {
        let mut e = self.entries.lock();
        let at_mark = min <= e.taken_below;
        let n = e.first_free(min.max(e.taken_below));
        if u64::try_from(n).map_or(true, |n| n >= limit) || n >= NR_OPEN_MAX {
            return Err(Errno::EMFILE);
        }
        e.put(n, Entry::new(file, cloexec));
        if at_mark {
            e.taken_below = n + 1;
        }
        let naming = if e.slots.off || e.slots.shared() {
            OpenNaming::Nothing
        } else {
            let recorded = e
                .slots
                .pages
                .as_ref()
                .map(|p| !p.ended() && e.slots.space == space.id());
            match recorded {
                None => {
                    e.slots.units = e.slots.units.saturating_add(slots::OPEN_UNITS);
                    if e.slots.units >= slots::TAKE_UNITS {
                        OpenNaming::Due
                    } else {
                        OpenNaming::Nothing
                    }
                }
                Some(false) => OpenNaming::Due,
                Some(true) if !direct => OpenNaming::Bound,
                Some(true) if e.write(n, Some(real)) => OpenNaming::Entered,
                Some(true) => OpenNaming::Nothing,
            }
        };
        Ok((n, self.stripe(n), naming))
    }

    /// Steps 5 and 6 of an ask for the slot of `fd`, which must still hold `file`.
    #[track_caller]
    pub fn name(&self, fd: i32, file: &Arc<OpenFile>, ask: &Ask<'_>) -> bool {
        self.entries.lock().name(fd, file, ask)
    }

    /// Clears every slot the table wrote; with `off`, naming is off until an exec.
    #[track_caller]
    pub fn clear_slots(&self, off: bool) {
        let mut e = self.entries.lock();
        e.clear_slots();
        if off {
            e.slots.off = true;
        }
    }

    /// A clone that shares the address map but not this table: every slot is cleared, and the
    /// table names nothing at an open while another holder keeps `map`.
    #[track_caller]
    pub fn map_shared(&self, map: slots::MapRef) {
        let mut e = self.entries.lock();
        e.clear_slots();
        e.slots.sharer = Some(map);
    }

    /// An exec: every slot cleared, the pages let go, naming on again, the units at 0.
    #[track_caller]
    pub fn reset_slots(&self) {
        let mut e = self.entries.lock();
        e.clear_slots();
        e.slots = TableSlots::default();
    }

    /// The entries the pages name now, and whether naming is off.
    #[track_caller]
    pub fn slots_state(&self) -> (usize, bool) {
        let e = self.entries.lock();
        (e.slots.named, e.slots.off)
    }

    /// Whether a number from `min` below `limit` (and [`NR_OPEN_MAX`]) is free now: a call that must
    /// not make an object it could not install asks first.
    #[track_caller]
    pub fn has_free(&self, min: i32, limit: u64) -> bool {
        let e = self.entries.lock();
        let n = e.first_free(min.max(e.taken_below));
        u64::try_from(n).is_ok_and(|n| n < limit) && n < NR_OPEN_MAX
    }

    /// Holds the lowest free number below `limit` (and [`NR_OPEN_MAX`]) for a call that installs
    /// its file later; else `EMFILE`. Until [`FdTable::fill`] or [`FdTable::let_go`] no other call
    /// is given the number, and it names no file.
    #[track_caller]
    fn hold(&self, limit: u64) -> SysResult<i32> {
        let mut e = self.entries.lock();
        let n = e.first_free(e.taken_below);
        if u64::try_from(n).map_or(true, |n| n >= limit) || n >= NR_OPEN_MAX {
            return Err(Errno::EMFILE);
        }
        e.held.push(n);
        e.taken_below = n + 1;
        Ok(n)
    }

    /// Puts `file` at the held number `n`; answers its stripe count.
    #[track_caller]
    fn fill(&self, n: i32, file: Arc<OpenFile>, cloexec: bool) -> u64 {
        let mut e = self.entries.lock();
        e.held.retain(|&held| held != n);
        e.put(n, Entry::new(file, cloexec));
        self.stripe(n)
    }

    /// Gives the held number `n` back.
    #[track_caller]
    fn let_go(&self, n: i32) {
        let mut e = self.entries.lock();
        e.held.retain(|&held| held != n);
        e.taken_below = e.taken_below.min(n);
    }

    /// Puts `file` at `fd` (`dup2`, `dup3`); answers the entry it replaced, to end with the lock
    /// released. A replace counts a change. A number that a call holds answers `EBUSY`.
    #[track_caller]
    pub fn set(&self, fd: i32, file: Arc<OpenFile>, cloexec: bool) -> SysResult<Option<Entry>> {
        let mut e = self.entries.lock();
        if e.held.contains(&fd) {
            return Err(Errno::EBUSY);
        }
        let old = e.put(fd, Entry::new(file, cloexec));
        if old.is_some() {
            self.bump(fd);
        }
        Ok(old)
    }

    /// Takes the file out of `fd`; answers the entry, to end with the lock released.
    #[track_caller]
    pub fn remove(&self, fd: i32) -> Option<Entry> {
        if fd < 0 {
            return None;
        }
        let old = self.entries.lock().take(fd);
        if old.is_some() {
            self.bump(fd);
        }
        old
    }

    /// Takes the entry at `fd` only while it still holds `file`: a call that installed and then
    /// failed takes its number back so.
    #[track_caller]
    pub fn remove_if(&self, fd: i32, file: &Arc<OpenFile>) -> Option<Entry> {
        let mut e = self.entries.lock();
        if !e.get(fd).is_some_and(|x| Arc::ptr_eq(&x.file, file)) {
            return None;
        }
        let old = e.take(fd);
        drop(e);
        self.bump(fd);
        old
    }

    /// Takes every number from `first` to `last`.
    #[track_caller]
    pub fn remove_range(&self, first: i32, last: i32) -> Vec<(i32, Entry)> {
        let mut e = self.entries.lock();
        let numbers: Vec<i32> = e
            .numbers()
            .into_iter()
            .filter(|&n| n >= first && n <= last)
            .collect();
        let mut out = Vec::with_capacity(numbers.len());
        for n in numbers {
            if let Some(old) = e.take(n) {
                self.bump(n);
                out.push((n, old));
            }
        }
        out
    }

    /// Marks every number from `first` to `last` close-on-exec; counts no change.
    #[track_caller]
    pub fn cloexec_range(&self, first: i32, last: i32) {
        let mut e = self.entries.lock();
        for n in e.numbers() {
            if n >= first
                && n <= last
                && let Some(x) = e.get_mut(n)
            {
                x.cloexec = true;
            }
        }
    }

    /// The close-on-exec mark of `fd`; `EBADF` when free.
    #[track_caller]
    pub fn cloexec(&self, fd: i32) -> SysResult<bool> {
        if fd < 0 {
            return Err(Errno::EBADF);
        }
        self.entries
            .lock()
            .get(fd)
            .map(|e| e.cloexec)
            .ok_or(Errno::EBADF)
    }

    /// Sets the close-on-exec mark of `fd`; counts no change.
    #[track_caller]
    pub fn set_cloexec(&self, fd: i32, cloexec: bool) -> SysResult<()> {
        if fd < 0 {
            return Err(Errno::EBADF);
        }
        let mut e = self.entries.lock();
        let x = e.get_mut(fd).ok_or(Errno::EBADF)?;
        x.cloexec = cloexec;
        Ok(())
    }

    /// Takes every close-on-exec entry out, for an exec; the caller ends them with the lock
    /// released.
    #[track_caller]
    pub fn take_cloexec(&self) -> Vec<(i32, Entry)> {
        let mut e = self.entries.lock();
        let numbers: Vec<i32> = e
            .numbers()
            .into_iter()
            .filter(|&n| e.get(n).is_some_and(|x| x.cloexec))
            .collect();
        let mut out = Vec::with_capacity(numbers.len());
        for n in numbers {
            if let Some(old) = e.take(n) {
                self.bump(n);
                out.push((n, old));
            }
        }
        out
    }

    /// Takes every entry out, for the table's end.
    #[track_caller]
    pub fn take_all(&self) -> Vec<(i32, Entry)> {
        let mut e = self.entries.lock();
        let numbers = e.numbers();
        let mut out = Vec::with_capacity(numbers.len());
        for n in numbers {
            if let Some(old) = e.take(n) {
                self.bump(n);
                out.push((n, old));
            }
        }
        out
    }

    /// A copy sharing the open files, with fresh change counts and a new lock owner; it holds no
    /// pages and no slot.
    #[track_caller]
    pub fn copy(&self) -> FdTable {
        let e = self.entries.lock().copied(false);
        FdTable::with_entries(e)
    }

    /// [`FdTable::copy`] with naming off until an exec.
    #[track_caller]
    pub fn copy_off(&self) -> FdTable {
        let e = self.entries.lock().copied(true);
        FdTable::with_entries(e)
    }

    /// The numbers in use, ascending.
    #[track_caller]
    pub fn numbers(&self) -> Vec<i32> {
        self.entries.lock().numbers()
    }

    /// The numbers in use.
    #[track_caller]
    pub fn len(&self) -> usize {
        self.entries.lock().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `FDSize`: 64 while the highest number is below 64, else
    /// `max(next_power_of_two(last + 1), 256)`.
    #[track_caller]
    pub fn fd_size(&self) -> u32 {
        match self.entries.lock().last() {
            Some(last) if last >= 64 => (last as u32 + 1).next_power_of_two().max(256),
            _ => 64,
        }
    }

    /// The dense array's length and capacity, for the tests of its shrink.
    #[cfg(test)]
    pub(crate) fn dense_shape(&self) -> (usize, usize) {
        let e = self.entries.lock();
        (e.dense.len(), e.dense.capacity())
    }

    /// The "all taken below" mark, for the tests.
    #[cfg(test)]
    pub(crate) fn taken_below(&self) -> i32 {
        self.entries.lock().taken_below
    }
}

/// One slot of a thread's descriptor cache.
#[derive(Debug)]
struct CacheSlot {
    fd: i32,
    file: Weak<OpenFile>,
    seen: u64,
}

impl Default for CacheSlot {
    fn default() -> CacheSlot {
        CacheSlot {
            fd: -1,
            file: Weak::new(),
            seen: 0,
        }
    }
}

/// A thread's descriptor cache and its table.
#[derive(Debug, Default)]
pub struct Cache {
    table: Option<Arc<FdTable>>,
    slots: [CacheSlot; CACHE_SLOTS],
    next: usize,
}

impl Cache {
    /// Forgets everything: the table and every slot.
    pub fn clear(&mut self) {
        *self = Cache::default();
    }

    fn remember(&mut self, fd: i32, file: &Arc<OpenFile>, seen: u64) {
        self.remember_weak(fd, Arc::downgrade(file), seen);
    }

    fn remember_weak(&mut self, fd: i32, file: Weak<OpenFile>, seen: u64) {
        let i = match self.slots.iter().position(|s| s.fd == fd) {
            Some(i) => i,
            None => {
                let i = self.next;
                self.next = (self.next + 1) % CACHE_SLOTS;
                i
            }
        };
        self.slots[i] = CacheSlot { fd, file, seen };
    }

    fn forget(&mut self, fd: i32) {
        for s in &mut self.slots {
            if s.fd == fd {
                *s = CacheSlot::default();
            }
        }
    }
}

/// The calling thread's table.
pub fn table(ctx: &mut ThreadContext) -> Arc<FdTable> {
    Arc::clone(cached_table(ctx))
}

fn cached_table(ctx: &mut ThreadContext) -> &Arc<FdTable> {
    let cache = &mut ctx.fs.cache;
    cache.table.get_or_insert_with(|| ctx.thread.fs.files.get())
}

/// The calling thread's table borrowed from the cache, for a use that ends before the context is
/// needed again: no count of the table is written.
pub fn table_ref(ctx: &mut ThreadContext) -> &FdTable {
    cached_table(ctx)
}

/// The files at `fds`: up to [`CACHE_SLOTS`] numbers through [`file`] and the cache; more under
/// one hold of the table's lock, which leaves the cache as it was. A negative number or one not
/// held gives `None`.
pub fn files(ctx: &mut ThreadContext, fds: &[i32]) -> Vec<Option<Arc<OpenFile>>> {
    if fds.len() <= CACHE_SLOTS {
        return fds.iter().map(|&fd| file(ctx, fd).ok()).collect();
    }
    let table = cached_table(ctx);
    let entries = table.entries.lock();
    fds.iter()
        .map(|&fd| {
            (fd >= 0)
                .then(|| entries.get(fd).map(|e| Arc::clone(&e.file)))
                .flatten()
        })
        .collect()
}

/// The file at `fd` of the calling thread's table: from the cache when the stripe counts no
/// change since, else under the table lock.
pub fn file(ctx: &mut ThreadContext, fd: i32) -> SysResult<Arc<OpenFile>> {
    if fd < 0 {
        return Err(Errno::EBADF);
    }
    // The hit takes no lock and writes no count the table's other users share.
    let thread = &ctx.thread;
    let cache = &mut ctx.fs.cache;
    let table = cache.table.get_or_insert_with(|| thread.fs.files.get());
    let seen = table.stripe(fd);
    for s in &cache.slots {
        if s.fd == fd
            && s.seen == seen
            && let Some(f) = s.file.upgrade()
        {
            return Ok(f);
        }
    }
    let (file, seen) = table.get_seen(fd).ok_or(Errno::EBADF)?;
    cache.remember(fd, &file, seen);
    Ok(file)
}

/// Installs `file` at the first free number from `min` within the soft `RLIMIT_NOFILE`, records
/// its opener at the first install, and puts the number in the opener's cache.
pub fn install(
    ctx: &mut ThreadContext,
    file: Arc<OpenFile>,
    min: i32,
    cloexec: bool,
) -> SysResult<i32> {
    let limit = ctx.process.nofile_limit();
    file.record_opener(ctx.thread.creds.id());
    let thread = &ctx.thread;
    let cache = &mut ctx.fs.cache;
    let table = cache.table.get_or_insert_with(|| thread.fs.files.get());
    // The caller's reference moves into the table; the cache keeps a weak one.
    let weak = Arc::downgrade(&file);
    let (n, seen) = table.insert(file, min, cloexec, limit)?;
    cache.remember_weak(n, weak, seen);
    Ok(n)
}

/// [`install`] of a regular real file an open made, with the open's naming under the same hold
/// of the table's lock ([`FdTable::insert_naming`]).
pub fn install_naming(
    ctx: &mut ThreadContext,
    file: Arc<OpenFile>,
    cloexec: bool,
    real: i32,
    direct: bool,
) -> SysResult<(i32, OpenNaming)> {
    let limit = ctx.process.nofile_limit();
    file.record_opener(ctx.thread.creds.id());
    let thread = &ctx.thread;
    let cache = &mut ctx.fs.cache;
    let table = cache.table.get_or_insert_with(|| thread.fs.files.get());
    let weak = Arc::downgrade(&file);
    let (n, seen, naming) =
        table.insert_naming(file, 0, cloexec, limit, &ctx.space, real, direct)?;
    cache.remember_weak(n, weak, seen);
    Ok((n, naming))
}

/// A number that a call holds in its table before it takes what it will install there, so that a
/// full table answers before anything is taken. It goes back at the drop.
#[derive(Debug)]
pub struct HeldNumber {
    table: Arc<FdTable>,
    number: Option<i32>,
}

impl Drop for HeldNumber {
    fn drop(&mut self) {
        if let Some(n) = self.number.take() {
            self.table.let_go(n);
        }
    }
}

/// Holds the lowest free number of the calling thread's table within the soft `RLIMIT_NOFILE`;
/// else `EMFILE`.
pub fn hold_number(ctx: &mut ThreadContext) -> SysResult<HeldNumber> {
    let limit = ctx.process.nofile_limit();
    let table = Arc::clone(cached_table(ctx));
    let number = Some(table.hold(limit)?);
    Ok(HeldNumber { table, number })
}

/// [`install`] at a held number.
pub fn install_held(
    ctx: &mut ThreadContext,
    mut held: HeldNumber,
    file: Arc<OpenFile>,
    cloexec: bool,
) -> SysResult<i32> {
    let n = held.number.take().ok_or(Errno::EBADF)?;
    file.record_opener(ctx.thread.creds.id());
    let weak = Arc::downgrade(&file);
    let seen = held.table.fill(n, file, cloexec);
    if Arc::ptr_eq(cached_table(ctx), &held.table) {
        ctx.fs.cache.remember_weak(n, weak, seen);
    }
    Ok(n)
}

/// Whether the calling thread's table has a free number below the soft `RLIMIT_NOFILE`.
pub fn number_free(ctx: &mut ThreadContext) -> bool {
    let limit = ctx.process.nofile_limit();
    cached_table(ctx).has_free(0, limit)
}

/// Replaces the calling thread's table (an unshare, an exec): the cache forgets the old one, and
/// the old reference goes back to the caller, to drop with no lock held. The caller looked at the
/// table's users before it copied; when every other user left since, the caller is the last and
/// the old table ends here, its POSIX locks with it.
pub fn replace_table(ctx: &mut ThreadContext, table: Arc<FdTable>) -> Arc<FdTable> {
    ctx.fs.cache.clear();
    let old = ctx.thread.fs.files.replace(table);
    if old.left() {
        end_table(&ctx.kernel, &ctx.process, &old, false);
    }
    old
}

/// The end of a table its last user left, whatever other references remain (a cache, a `/proc`
/// reader, the cache of a thread ended in its place): every entry ends with no lock held, then
/// the table's POSIX locks go. The close of a socket waits for the bytes it still has to send
/// where the program asked for that, but not at the end of a thread (`ending`).
pub fn end_table(kernel: &Kernel, process: &Process, table: &FdTable, ending: bool) {
    for (_, entry) in table.take_all() {
        if ending && entry.file.kind == FileKind::Socket && Arc::strong_count(&entry.file) == 1 {
            crate::net::closes_at_once(kernel, &entry.file);
        }
        release_locks(kernel, table.owner(), &entry.file);
        end_dropped(kernel, process, entry.file);
    }
    table_ended(kernel, table.owner());
}

/// Whether another thread or process shares the calling thread's table: its count of users, not
/// of references, which a cache or a `/proc` reader also holds.
pub fn table_shared(ctx: &mut ThreadContext) -> bool {
    cached_table(ctx).users.load(Ordering::Acquire) > 1
}

/// The end of a descriptor table: its POSIX locks go.
pub fn table_ended(kernel: &Kernel, owner: u64) {
    kernel.io.locks.release_owner(&**kernel.host(), owner);
}

/// Releases the table's POSIX locks on a file whose number went: a file the record-lock code
/// marked, or any regular file, since a close of any descriptor of a file drops the locks the
/// process holds on it (the table answers at once where the owner holds none).
pub fn release_locks(kernel: &Kernel, owner: u64, file: &OpenFile) {
    let regular = file.real.is_some() && matches!(file.kind, FileKind::Regular | FileKind::MemFd);
    if (regular || file.posix_locked.load(Ordering::Acquire))
        && kernel.io.locks.made()
        && let Some(release) = kernel.fs.lock_release.get()
    {
        release(kernel, owner, file);
    }
}

/// Takes `fd` out of the calling thread's table and forgets it in the cache.
fn take_number(ctx: &mut ThreadContext, fd: i32) -> SysResult<Arc<OpenFile>> {
    let table = cached_table(ctx);
    let entry = table.remove(fd).ok_or(Errno::EBADF)?;
    let owner = table.owner();
    ctx.fs.cache.forget(fd);
    release_locks(&ctx.kernel, owner, &entry.file);
    Ok(entry.file)
}

/// `close`: the number goes whatever the answer; the answer is the last close's, or the flush's.
pub fn close(ctx: &mut ThreadContext, fd: i32) -> SysResult<u64> {
    let file = take_number(ctx, fd)?;
    end_closed(&ctx.kernel, &ctx.process, file).map(|()| 0)
}

/// The end of one descriptor of `file` by `process` that a `close` answers: the process's
/// message-queue registration on it ends; a socket ends through the network subsystem (a look
/// at the files in flight at once where its tokens ask); any other file through
/// [`end_file`].
pub fn end_closed(kernel: &Kernel, process: &Process, file: Arc<OpenFile>) -> SysResult<()> {
    ended_hooks(kernel, process, &file);
    if file.kind == FileKind::Socket {
        crate::net::file_ended(kernel, file);
        return Ok(());
    }
    end_file(&**kernel.host(), file)
}

/// What every end of a descriptor tells the other subsystems: the process's message-queue
/// registration on the file ends, and a file with `O_ASYNC` counts as possibly ended, so the
/// next look drops the watcher's dead entries.
fn ended_hooks(kernel: &Kernel, process: &Process, file: &OpenFile) {
    crate::ipc::mq::descriptor_ended(process, file);
    if file.status() & super::types::O_ASYNC != 0 {
        kernel.io.asyncio.file_ended();
    }
}

/// Any other end of a descriptor of `file` by `process` (`dup2` or `dup3` over it,
/// `close_range`, close-on-exec, the end of its table): the same, answering nobody; a socket
/// sets the look flag of the files in flight.
pub fn end_dropped(kernel: &Kernel, process: &Process, file: Arc<OpenFile>) {
    ended_hooks(kernel, process, &file);
    if file.kind == FileKind::Socket {
        crate::net::descriptor_dropped(kernel, file);
        return;
    }
    end_quietly(&**kernel.host(), file);
}

/// The end of one descriptor of `file` that a `close` answers. A file that is not a real regular
/// file, or that is `O_PATH`, drops and answers 0. Another holder by the counts: the explicit
/// flush where the filesystem flushes at each close. Else the closer takes its own reference of
/// the real file, drops the entry, and decides the last owner in one step: the sole owner of a
/// number no thread holds closes it on its own thread and answers what the guest's close
/// answered; any other closer flushes where owed.
pub fn end_file(host: &dyn Host, file: Arc<OpenFile>) -> SysResult<()> {
    let real = match &file.real {
        Some(real) if file.kind == FileKind::Regular && !file.is_path() => real,
        _ => return Ok(()),
    };
    // The look, borrowed: another number, a call in flight, a mapping or a shared real file
    // holds it, and a close of such a file clones nothing.
    if Arc::strong_count(&file) > 1 || real.owners() > 1 || real.holds() > 0 {
        let fd = real.raw();
        let answer = if file.owes_flush(host, fd) {
            host.flush(fd)
        } else {
            Ok(())
        };
        drop(file);
        return answer;
    }
    // The decision, in one step after the entry's drop.
    let real = real.clone();
    let owed = file.flush.load(Ordering::Relaxed);
    let dev = file.known_dev();
    drop(file);
    match real.into_last() {
        Ok(last) if last.holds() == 0 => {
            let fd = last.raw();
            let _ = host.close_answer(fd);
            drop(last);
            host.close_answer(fd)
        }
        Ok(last) => {
            let answer = flush_by(host, owed, last.raw(), dev);
            drop(last);
            answer
        }
        Err(real) => {
            let answer = flush_by(host, owed, real.raw(), dev);
            drop(real);
            answer
        }
    }
}

fn flush_by(host: &dyn Host, owed: u8, fd: i32, dev: Option<u64>) -> SysResult<()> {
    let owes = match owed {
        FLUSH_NONE => false,
        FLUSH_OWED => true,
        _ => host.flushes_at_close(fd, dev),
    };
    if owes { host.flush(fd) } else { Ok(()) }
}

/// The end of a descriptor that answers nobody (a `dup2` over it, `close_range`, an exec, the
/// table's end): the same flush where one is owed, its error ignored.
pub fn end_quietly(host: &dyn Host, file: Arc<OpenFile>) {
    let _ = end_file(host, file);
}

#[cfg(test)]
#[path = "fd.test.rs"]
mod tests;
