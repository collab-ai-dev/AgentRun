//! The file watches of a Linux guest, over inotify.
//!
//! - **What is watched**: the path that the request names, with a link at its end followed. The
//!   watch stands in the directory that holds it, so a file that an editor replaces and a directory
//!   that is made again stay watched. A directory is watched with its entries, and with `recursive`
//!   every directory below it, through no link.
//! - **The record**: the names in each watched directory, [`ENTRIES_MOST`] at most in one watch. A
//!   larger tree is refused. Past the bound in a tree that grew, an entry is told and not kept, and
//!   a new directory is not looked into.
//! - **New directories**: watched first and read then, so what came into one meanwhile is told once:
//!   the kernel's event of an entry that the record has is not told again.
//! - **Lost events**: where the kernel's queue overflowed, the tree is read again and compared with
//!   the record. What was told before may be told again there.
//! - **What leaves with its directory** is told by the directory's own event.
//! - **Not seen**: a write through a shared mapping, and a filesystem that is mounted in the tree
//!   after the watch began.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::io;
use std::mem::MaybeUninit;
use std::ops::Bound;
use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::sync::Arc;

use agentrun_agent_core::files::io_refusal;
use agentrun_agent_core::{FileChange, FileWatcher};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{FileWatchRequest, WatchEventKind};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::fs::{AtFlags, Dir, Mode, OFlags, ResolveFlags, StatxFlags};
use rustix::io::Errno;
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;
use tokio::task::JoinHandle;

use crate::spawn::register;
use crate::within::{Places, absolute, resolve};

/// The entries that one watch keeps.
pub const ENTRIES_MOST: usize = 65_536;

/// The bytes of events that one read takes: some four thousand of the smallest.
const READ_BYTES: usize = 64 << 10;

/// The reads that one step makes before it tells what they said.
const READS_MOST: usize = 4;

/// What is told of a watched directory and its entries.
const TOLD: WatchFlags = WatchFlags::CREATE
    .union(WatchFlags::DELETE)
    .union(WatchFlags::MODIFY)
    .union(WatchFlags::MOVED_FROM)
    .union(WatchFlags::MOVED_TO)
    .union(WatchFlags::DELETE_SELF)
    .union(WatchFlags::MOVE_SELF)
    .union(WatchFlags::ONLYDIR)
    .union(WatchFlags::EXCL_UNLINK);

/// A path below the directory that the watch stands in, without a slash at either end; empty for
/// that directory itself.
type Below = Vec<u8>;

/// A file as the record knows it: another one where any of these differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    inode: u64,
    size: u64,
    modified: (i64, u32),
}

/// An entry of a watched directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    is_dir: bool,
    /// None for one that only an event told of: whether it changed since is not known.
    mark: Option<Mark>,
}

/// A watched directory.
#[derive(Debug, Default)]
struct Watched {
    path: Below,
    entries: HashMap<Vec<u8>, Entry>,
}

/// One event of the kernel's queue.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    wd: i32,
    flags: ReadFlags,
    name: Option<Vec<u8>>,
}

/// What one step tells. Writes to one file that follow each other are told once.
#[derive(Debug, Default)]
struct Told {
    changes: Vec<FileChange>,
    modified: HashSet<String>,
}

impl Told {
    fn tell(&mut self, kind: WatchEventKind, path: String) {
        if kind != WatchEventKind::Modified {
            self.modified.remove(&path);
        } else if !self.modified.insert(path.clone()) {
            return;
        }
        self.changes.push(FileChange { kind, path });
    }
}

/// The watched tree and its record.
#[derive(Debug)]
struct Tree {
    inotify: Arc<AsyncFd<OwnedFd>>,
    /// The root that every path is resolved within.
    within: String,
    /// The directory the watch stands in, below `within`, and its device and inode.
    stands_in: String,
    identity: (u32, u32, u64),
    /// The name that is watched in it; none where the watch is of the root, which has no parent.
    name: Option<Vec<u8>>,
    /// The path as the request names it, without a slash at its end.
    asked: String,
    is_recursive: bool,
    most: usize,
    watched: HashMap<i32, Watched>,
    by_path: BTreeMap<Below, i32>,
    entries: usize,
    /// Whether something was not kept, or a directory not watched, for a bound.
    is_partial: bool,
    /// The directory that it stands in is gone: nothing more is told.
    is_over: bool,
}

/// Why a directory could not be taken into the watch.
enum Missed {
    /// It is gone again, or is no directory any more.
    Gone,
    /// More than the watch may keep.
    TooMany,
    /// An error of the system.
    Failed(io::Error),
}

impl From<Errno> for Missed {
    fn from(error: Errno) -> Missed {
        match error {
            Errno::NOENT | Errno::NOTDIR | Errno::LOOP | Errno::STALE => Missed::Gone,
            error => Missed::Failed(error.into()),
        }
    }
}

/// Watches what `request` names where its path lands. Blocks; called on the runtime.
pub fn watch(
    places: &Places,
    request: &FileWatchRequest,
) -> Result<Box<dyn FileWatcher>, AgentError> {
    let tree = Tree::start(places, request, ENTRIES_MOST)?;
    let inotify = Arc::clone(&tree.inotify);
    Ok(Box::new(Watcher {
        inotify,
        tree: Some(tree),
        running: None,
    }))
}

/// A step that reads directories, whose disks may keep it waiting.
type Step = JoinHandle<(Tree, io::Result<(Vec<FileChange>, bool)>)>;

struct Watcher {
    inotify: Arc<AsyncFd<OwnedFd>>,
    /// Away while a step runs.
    tree: Option<Tree>,
    /// The step that runs, which outlives a caller that gave its wait up.
    running: Option<Step>,
}

impl FileWatcher for Watcher {
    fn next(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Vec<FileChange>>> + Send + '_>> {
        Box::pin(async move {
            loop {
                let mut ready = None;
                if self.running.is_none() {
                    ready = Some(self.inotify.readable().await?);
                    let Some(mut tree) = self.tree.take() else {
                        return Err(io::Error::other("a step of the watch broke off"));
                    };
                    self.running = Some(tokio::task::spawn_blocking(move || {
                        let step = tree.step();
                        (tree, step)
                    }));
                }
                let Some(running) = &mut self.running else {
                    continue;
                };
                let ended = running.await;
                self.running = None;
                let (tree, step) = ended.map_err(io::Error::other)?;
                self.tree = Some(tree);
                let (changes, is_drained) = step?;
                if let Some(ready) = ready.as_mut().filter(|_| is_drained) {
                    ready.clear_ready();
                }
                if !changes.is_empty() {
                    return Ok(changes);
                }
            }
        })
    }
}

/// Reads what the queue holds, `most` reads of it at most; whether it is empty.
fn read(inotify: &OwnedFd, most: usize) -> io::Result<(Vec<Seen>, bool)> {
    let mut buffer = vec![MaybeUninit::uninit(); READ_BYTES];
    let mut events = inotify::Reader::new(inotify, &mut buffer);
    let mut seen = Vec::new();
    let mut reads = 0;
    loop {
        if events.is_buffer_empty() {
            if reads == most {
                return Ok((seen, false));
            }
            reads += 1;
        }
        match events.next() {
            Ok(event) => seen.push(Seen {
                wd: event.wd(),
                flags: event.events(),
                name: event.file_name().map(|name| name.to_bytes().to_vec()),
            }),
            Err(Errno::AGAIN) => return Ok((seen, true)),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// Whether `error` says that the system's bound on inotify watches is reached.
fn is_used_up(error: &io::Error) -> bool {
    Errno::from_io_error(error) == Some(Errno::NOSPC)
}

/// `name` in the directory `dir`.
fn below(dir: &[u8], name: &[u8]) -> Below {
    if dir.is_empty() {
        return name.to_vec();
    }
    [dir, b"/", name].concat()
}

/// What `name` is in the open directory `dir`, no link followed.
fn entry(dir: &OwnedFd, name: &[u8]) -> Result<Entry, Errno> {
    let found = rustix::fs::statx(
        dir,
        name,
        AtFlags::SYMLINK_NOFOLLOW,
        StatxFlags::BASIC_STATS,
    )?;
    let is_dir = rustix::fs::FileType::from_raw_mode(found.stx_mode.into()).is_dir();
    let mark = Mark {
        inode: found.stx_ino,
        size: found.stx_size,
        modified: (found.stx_mtime.tv_sec, found.stx_mtime.tv_nsec),
    };
    Ok(Entry {
        is_dir,
        mark: Some(mark),
    })
}

fn identity(dir: &OwnedFd) -> Result<(u32, u32, u64), Errno> {
    let found = rustix::fs::statx(dir, "", AtFlags::EMPTY_PATH, StatxFlags::INO)?;
    Ok((found.stx_dev_major, found.stx_dev_minor, found.stx_ino))
}

impl Tree {
    /// Watches what `request` names and records what is there; a tree of more than `most` entries
    /// is refused.
    fn start(places: &Places, request: &FileWatchRequest, most: usize) -> Result<Tree, AgentError> {
        let path = request.path.as_str();
        absolute(path)?;
        let refuse = |error: io::Error| io_refusal(&error, path);
        let within = places.tree_path().unwrap_or("/").to_owned();
        let asked = path.trim_end_matches('/').to_owned();
        let landed = resolve::landed(&within, if asked.is_empty() { "/" } else { &asked });
        let landed = landed.map_err(refuse)?;
        let landed = landed.trim_end_matches('/');
        let (stands_in, name) = match landed.rsplit_once('/') {
            Some((_, "." | "..")) => {
                return Err(agentrun_agent_core::invalid(
                    "a watch names a file or a directory",
                ));
            }
            Some((parent, name)) => (parent.to_owned(), Some(name.as_bytes().to_vec())),
            None => (String::new(), None),
        };
        let flags = OFlags::PATH | OFlags::DIRECTORY;
        let dir = resolve::open(&within, &stands_in, flags, Mode::empty()).map_err(refuse)?;
        let identity = identity(&dir).map_err(|error| refuse(error.into()))?;
        if let Some(name) = &name {
            entry(&dir, name).map_err(|error| refuse(error.into()))?;
        }
        drop(dir);
        let inotify = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)
            .map_err(io::Error::from)
            .and_then(|inotify| register(inotify, Interest::READABLE))
            .map_err(|error| {
                agentrun_agent_core::exhausted(format!("cannot start a file watch: {error}"))
            })?;
        let mut tree = Tree {
            inotify: Arc::new(inotify),
            within,
            stands_in,
            identity,
            name,
            asked,
            is_recursive: request.recursive.unwrap_or(false),
            most,
            watched: HashMap::new(),
            by_path: BTreeMap::new(),
            entries: 0,
            is_partial: false,
            is_over: false,
        };
        match tree.look_into(Below::new(), None) {
            Ok(()) => Ok(tree),
            Err(Missed::Gone) => Err(agentrun_agent_core::not_found(format!(
                "{path}: no such file or directory"
            ))),
            Err(Missed::TooMany) => Err(agentrun_agent_core::invalid(format!(
                "{path}: more than {most} entries to watch"
            ))),
            Err(Missed::Failed(error)) if is_used_up(&error) => Err(
                agentrun_agent_core::exhausted("the guest's inotify watches are used up"),
            ),
            Err(Missed::Failed(error)) => Err(refuse(error)),
        }
    }

    /// Takes what the kernel's queue holds: the changes, and whether the queue is empty.
    fn step(&mut self) -> io::Result<(Vec<FileChange>, bool)> {
        let (seen, is_drained) = read(self.inotify.get_ref(), READS_MOST)?;
        let mut told = Told::default();
        for seen in seen {
            self.take(seen, &mut told);
        }
        Ok((told.changes, is_drained))
    }

    fn take(&mut self, seen: Seen, told: &mut Told) {
        if self.is_over {
            return;
        }
        if seen.flags.contains(ReadFlags::QUEUE_OVERFLOW) {
            return self.compare(told);
        }
        // Else of a directory that is watched no more.
        let Some(dir) = self.watched.get(&seen.wd) else {
            return;
        };
        let stands = dir.path.is_empty();
        let gone = ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT;
        if seen.flags.intersects(gone | ReadFlags::IGNORED) {
            if stands {
                self.end(told);
            } else if seen.flags.contains(ReadFlags::UNMOUNT) {
                // What the mount covered is there again.
                self.compare(told);
            } else if seen.flags.contains(ReadFlags::IGNORED) {
                let path = dir.path.clone();
                self.forget(&path);
            }
            return;
        }
        let Some(name) = seen.name else {
            return;
        };
        if stands && self.name.as_ref().is_some_and(|watched| *watched != name) {
            return;
        }
        let path = below(&dir.path, &name);
        let is_dir = seen.flags.contains(ReadFlags::ISDIR);
        if seen.flags.contains(ReadFlags::CREATE) {
            self.came(seen.wd, name, path, is_dir, false, told);
        } else if seen.flags.contains(ReadFlags::MOVED_TO) {
            self.came(seen.wd, name, path, is_dir, true, told);
        } else if seen.flags.contains(ReadFlags::DELETE) {
            self.left(seen.wd, &name, &path, WatchEventKind::Removed, told);
        } else if seen.flags.contains(ReadFlags::MOVED_FROM) {
            self.left(seen.wd, &name, &path, WatchEventKind::Renamed, told);
        } else if seen.flags.contains(ReadFlags::MODIFY)
            && (self.is_partial || dir.entries.contains_key(&name))
        {
            told.tell(WatchEventKind::Modified, self.told_as(&path));
        }
    }

    /// An entry was made, or moved here.
    fn came(
        &mut self,
        wd: i32,
        name: Vec<u8>,
        path: Below,
        is_dir: bool,
        was_moved: bool,
        told: &mut Told,
    ) {
        let known = (self.watched.get(&wd)).and_then(|dir| dir.entries.get(&name).copied());
        if let Some(known) = known {
            // The look into the directory found it before its event was read. One that was moved
            // over it is another file.
            let is_told = !was_moved
                || known.mark.is_some_and(|mark| {
                    self.entry_at(&path)
                        .is_some_and(|now| now.mark.is_some_and(|now| now.inode == mark.inode))
                });
            if is_told {
                return;
            }
            self.forget(&path);
        }
        let is_kept = self.keep(wd, name, Entry { is_dir, mark: None });
        told.tell(WatchEventKind::Created, self.told_as(&path));
        if is_dir && is_kept && self.looks_into(&path) {
            self.look_into_live(path, told);
        }
    }

    /// An entry was removed, or moved away.
    fn left(&mut self, wd: i32, name: &[u8], path: &[u8], kind: WatchEventKind, told: &mut Told) {
        let known = (self.watched.get_mut(&wd)).and_then(|dir| dir.entries.remove(name));
        if known.is_some() {
            self.entries -= 1;
        } else if !self.is_partial {
            // The comparison with the record told it.
            return;
        }
        self.forget(path);
        told.tell(kind, self.told_as(path));
    }

    /// Takes `entry` into the record; whether it had room.
    fn keep(&mut self, wd: i32, name: Vec<u8>, entry: Entry) -> bool {
        let Some(dir) = self.watched.get_mut(&wd) else {
            return false;
        };
        if let Some(known) = dir.entries.get_mut(&name) {
            *known = entry;
            return true;
        }
        if self.entries >= self.most {
            self.missed(&format!("it has more than {} entries", self.most));
            return false;
        }
        dir.entries.insert(name, entry);
        self.entries += 1;
        true
    }

    /// A part of the tree is not watched, which the agent's log says once.
    fn missed(&mut self, why: &str) {
        if !self.is_partial {
            let asked = &self.asked;
            crate::log::line(&format!("a part of {asked}/ is not watched: {why}"));
        }
        self.is_partial = true;
    }

    /// Whether the directory `path` is watched with its entries.
    fn looks_into(&self, path: &[u8]) -> bool {
        self.is_recursive || (self.name.is_some() && !path.contains(&b'/'))
    }

    /// What the client is told of `path`.
    fn told_as(&self, path: &[u8]) -> String {
        match &self.name {
            None => format!("/{}", String::from_utf8_lossy(path)),
            Some(name) => {
                let rest = path.get(name.len()..).unwrap_or_default();
                format!("{}{}", self.asked, String::from_utf8_lossy(rest))
            }
        }
    }

    /// Forgets the directory `path` and every one below it.
    fn forget(&mut self, path: &[u8]) {
        let mut first = path.to_vec();
        first.push(b'/');
        let mut last = path.to_vec();
        last.push(b'/' + 1);
        let range = (Bound::Included(first), Bound::Excluded(last));
        let mut gone: Vec<Below> = (self.by_path.range(range))
            .map(|(path, _)| path.clone())
            .collect();
        gone.push(path.to_vec());
        for path in gone {
            if let Some(wd) = self.by_path.remove(&path) {
                self.unwatch(wd);
            }
        }
    }

    fn unwatch(&mut self, wd: i32) {
        if let Some(dir) = self.watched.remove(&wd) {
            self.entries -= dir.entries.len();
        }
        // The kernel may have taken it away with the directory.
        let _ = inotify::remove_watch(self.inotify.get_ref(), wd);
    }

    /// The directory that the watch stands in is gone, and what is watched with it.
    fn end(&mut self, told: &mut Told) {
        let is_there = self.watched.values().any(|dir| !dir.entries.is_empty());
        if is_there && let Some(name) = self.name.clone() {
            told.tell(WatchEventKind::Removed, self.told_as(&name));
        }
        for wd in std::mem::take(&mut self.by_path).into_values() {
            self.unwatch(wd);
        }
        self.is_over = true;
    }

    /// Opens the directory `path`, no link followed below the one that the watch stands in.
    fn open(&self, path: &[u8]) -> Result<OwnedFd, Missed> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY;
        let stands_in = resolve::open(&self.within, &self.stands_in, flags, Mode::empty())
            .map_err(|error| match Errno::from_io_error(&error) {
                Some(error) => error.into(),
                None => Missed::Failed(error),
            })?;
        if identity(&stands_in)? != self.identity {
            return Err(Missed::Gone);
        }
        if path.is_empty() {
            return Ok(stands_in);
        }
        let resolve = ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS;
        let flags = flags | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        Ok(rustix::fs::openat2(
            &stands_in,
            path,
            flags,
            Mode::empty(),
            resolve,
        )?)
    }

    /// What is at `path` now.
    fn entry_at(&self, path: &[u8]) -> Option<Entry> {
        let (dir, name) = match path.iter().rposition(|byte| *byte == b'/') {
            Some(at) => (path.get(..at)?, path.get(at + 1..)?),
            None => (&b""[..], path),
        };
        entry(&self.open(dir).ok()?, name).ok()
    }

    /// Reads the tree again and tells how it differs from the record.
    fn compare(&mut self, told: &mut Told) {
        if let Err(Missed::Gone) = self.open(b"") {
            return self.end(told);
        }
        self.look_into_live(Below::new(), told);
    }

    /// Takes the directory `path` of a watch that runs into it: what it cannot take is not told.
    fn look_into_live(&mut self, path: Below, told: &mut Told) {
        match self.look_into(path, Some(told)) {
            // An event tells it.
            Ok(()) | Err(Missed::Gone) => {}
            Err(Missed::TooMany) => self.missed("it grew past its bound"),
            Err(Missed::Failed(error)) => self.missed(&error.to_string()),
        }
    }

    /// Watches the directory `path` and those below it that the watch is of, and records their
    /// entries. With `told`, tells how each differs from what the record had, which is nothing of a
    /// new directory, and passes over what cannot be read.
    fn look_into(&mut self, path: Below, mut told: Option<&mut Told>) -> Result<(), Missed> {
        let mut left = vec![path];
        while let Some(path) = left.pop() {
            let looked = self.look_at(&path, told.as_deref_mut(), &mut left);
            match (looked, told.is_some()) {
                (Ok(()), _) => {}
                (Err(Missed::Failed(error)), true) => self.missed(&error.to_string()),
                (Err(missed), _) if path.is_empty() || Some(&path) == self.name.as_ref() => {
                    return Err(missed);
                }
                // One below the directory that the request names went while it was read.
                (Err(Missed::Gone), _) => {}
                (Err(Missed::Failed(error)), _) if !is_used_up(&error) => {
                    self.missed(&error.to_string());
                }
                (Err(missed), _) => return Err(missed),
            }
        }
        Ok(())
    }

    /// Watches the one directory `path` and records its entries; the directories among them that
    /// the watch is of come to `left`.
    fn look_at(
        &mut self,
        path: &Below,
        mut told: Option<&mut Told>,
        left: &mut Vec<Below>,
    ) -> Result<(), Missed> {
        let dir = self.open(path)?;
        // Watched before it is read: what comes after the read has its event.
        let wd = inotify::add_watch(self.inotify.get_ref(), resolve::through(&dir), TOLD)?;
        if !self.watch_as(wd, path) {
            return Ok(());
        }
        let now = self.entries_of(&dir, path)?;
        let known: Vec<(Vec<u8>, Entry)> = match self.watched.get(&wd) {
            Some(watched) => (watched.entries.iter())
                .map(|(name, entry)| (name.clone(), *entry))
                .collect(),
            None => Vec::new(),
        };
        for (name, was) in known {
            let is_same = now.get(&name).is_some_and(|now| now.is_dir == was.is_dir);
            if !is_same && let Some(told) = told.as_deref_mut() {
                let gone = below(path, &name);
                self.left(wd, &name, &gone, WatchEventKind::Removed, told);
            }
        }
        for (name, entry) in now {
            let at = below(path, &name);
            let known = (self.watched.get(&wd)).and_then(|dir| dir.entries.get(&name).copied());
            let is_kept = self.keep(wd, name, entry);
            match &mut told {
                Some(told) => match known {
                    None => told.tell(WatchEventKind::Created, self.told_as(&at)),
                    Some(known) if !entry.is_dir && known.mark != entry.mark => {
                        told.tell(WatchEventKind::Modified, self.told_as(&at));
                    }
                    Some(_) => {}
                },
                None if !is_kept => return Err(Missed::TooMany),
                None => {}
            }
            if entry.is_dir && is_kept && self.looks_into(&at) {
                left.push(at);
            }
        }
        Ok(())
    }

    /// Files the kernel's watch `wd` under `path`. The record of a directory that was made again
    /// there goes over to the new one; one that is known under another path was moved here, or is
    /// mounted in both places, and is told of under this path from here on. False for the
    /// directory that the watch stands in, mounted below itself: it stays where it is.
    fn watch_as(&mut self, wd: i32, path: &Below) -> bool {
        if !path.is_empty() && self.by_path.get(&b""[..]) == Some(&wd) {
            return false;
        }
        let before = self.by_path.insert(path.clone(), wd);
        if before == Some(wd) {
            return true;
        }
        if let Some(elsewhere) = self.watched.remove(&wd) {
            self.entries -= elsewhere.entries.len();
            self.by_path.remove(&elsewhere.path);
        }
        let record = before.and_then(|before| {
            let _ = inotify::remove_watch(self.inotify.get_ref(), before);
            self.watched.remove(&before)
        });
        let record = record.unwrap_or_else(|| Watched {
            path: path.clone(),
            entries: HashMap::new(),
        });
        self.watched.insert(wd, record);
        true
    }

    /// The entries of the open directory `dir` at `path` that the watch is of, by their names.
    fn entries_of(&self, dir: &OwnedFd, path: &[u8]) -> Result<BTreeMap<Vec<u8>, Entry>, Missed> {
        let mut found = BTreeMap::new();
        if path.is_empty()
            && let Some(name) = &self.name
        {
            if let Ok(entry) = entry(dir, name) {
                found.insert(name.clone(), entry);
            }
            return Ok(found);
        }
        for listed in Dir::read_from(dir)? {
            let listed = listed?;
            let name = listed.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            // One that went meanwhile has its event.
            if let Ok(entry) = entry(dir, name) {
                found.insert(name.to_vec(), entry);
            }
            // A directory that alone passes the bound is not read to its end.
            if found.len() > self.most {
                break;
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
#[path = "file_watch.test.rs"]
mod tests;
