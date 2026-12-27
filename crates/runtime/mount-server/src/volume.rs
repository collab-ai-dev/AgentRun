//! A session's volume: the namespace of its store's prefix, held in memory, and its cache.
//!
//! - **The namespace** is built from one listing at the start: each key a file, each directory
//!   implied by the keys under it or kept by a marker (`dir/`). A node's ID is its file ID and
//!   the tail of its handle; the handle's head is the server's cookie, so a handle of an earlier
//!   server is stale (a remount generation mounts again after every restore).
//! - **The cache** holds whole files: a read of a file it lacks fetches the object first. A write
//!   lands in the cache before the guest is answered (`FILE_SYNC`: the server holds it) and makes
//!   the file owed to the store; the write-back uploads an owed file once it has been quiet for
//!   [`WRITE_BACK_DELAY`], and every owed file, delete and marker at the stop. Clean files leave
//!   the cache, least recently used first, past `cache_max_bytes`; an owed one never does.
//! - **The journal** (`journal.json` in the cache) lists what the cache owes the store: each
//!   owed file's cache file, each key to delete, each marker to store. It is rewritten whenever
//!   that changes, so a daemon that restarts adopts it: the files owed are served from the cache
//!   and uploaded, the deletes and markers sent.
//! - A file is never longer than the store takes ([`MAX_FILE_BYTES`]): a sparse one past that
//!   would hold up the write-back of every other file and never be stored.
//! - The store keeps no mode or owner: a file is `0666` and a directory `0777`, owned by root,
//!   until a `SETATTR` changes them for the server's life. No symlink, hard link or device is
//!   made (`NFS3ERR_NOTSUPP`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;

use crate::error::{FileSnafu, Result};
use crate::manifest::{Journal, read_json, remove_tree, write_json};
use crate::protocol::Fault;
use crate::store::{MAX_FILE_BYTES, Store, StoredObject};
use snafu::ResultExt;

/// The root's node ID.
pub const ROOT: u64 = 1;

/// How long an owed file stays quiet before the write-back uploads it.
pub const WRITE_BACK_DELAY: Duration = Duration::from_secs(2);

/// The mode of a file the store holds.
pub const FILE_MODE: u32 = 0o666;

/// The mode of a directory the store holds.
pub const DIR_MODE: u32 = 0o777;

/// The longest name.
pub const MAX_NAME: usize = 255;

/// The length of a handle: the server's cookie, then the node ID.
pub const HANDLE_BYTES: usize = 16;

/// An NFSv3 status other than `NFS3_OK`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Perm = 1,
    NoEnt = 2,
    Io = 5,
    Access = 13,
    Exist = 17,
    NotDir = 20,
    IsDir = 21,
    Inval = 22,
    FBig = 27,
    NoSpc = 28,
    Rofs = 30,
    NameTooLong = 63,
    NotEmpty = 66,
    Stale = 70,
    BadHandle = 10_001,
    NotSync = 10_002,
    BadCookie = 10_003,
    NotSupp = 10_004,
    TooSmall = 10_005,
    ServerFault = 10_006,
}

/// What a call answers: the value, or the status of its failure.
pub type Answer<T> = std::result::Result<T, Status>;

/// A node's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Dir,
}

/// A time as NFSv3 carries it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Time {
    pub seconds: u32,
    pub nanos: u32,
}

impl Time {
    /// The time of `at`.
    pub fn of(at: SystemTime) -> Time {
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
        Time {
            seconds: u32::try_from(since.as_secs()).unwrap_or(u32::MAX),
            nanos: since.subsec_nanos(),
        }
    }

    /// Now.
    pub fn now() -> Time {
        Time::of(SystemTime::now())
    }
}

/// A node's attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Attributes {
    pub kind: Kind,
    pub mode: u32,
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
    pub size: u64,
    pub fileid: u64,
    pub atime: Time,
    pub mtime: Time,
    pub ctime: Time,
}

/// How a `SETATTR`, `CREATE` or `MKDIR` sets a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SetTime {
    #[default]
    Keep,
    ServerNow,
    Client(Time),
}

/// The attributes a call sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SetAttributes {
    pub mode: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub size: Option<u64>,
    pub atime: SetTime,
    pub mtime: SetTime,
}

/// Who calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Caller {
    pub uid: u32,
    pub gid: u32,
}

/// How a `CREATE` treats a name that exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateHow {
    Unchecked(SetAttributes),
    Guarded(SetAttributes),
    Exclusive([u8; 8]),
}

/// One entry of a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub id: u64,
    pub name: String,
    pub cookie: u64,
    pub attributes: Attributes,
}

#[derive(Debug)]
struct Node {
    parent: u64,
    name: String,
    kind: Kind,
    children: BTreeMap<String, u64>,
    size: u64,
    mode: u32,
    uid: u32,
    gid: u32,
    atime: Time,
    mtime: Time,
    ctime: Time,
    /// The store holds the file, or the directory's marker, under the node's key.
    stored: bool,
    /// The cache file holding the whole file.
    blob: Option<u64>,
    /// The write generation the store lacks; 0 where the store has the file as the cache does.
    owed: u64,
    /// The last write.
    written: Option<Instant>,
    /// The last use, for the cache's eviction.
    used: u64,
    /// An exclusive create's verifier.
    verifier: Option<[u8; 8]>,
}

impl Node {
    fn new(parent: u64, name: &str, kind: Kind, at: Time) -> Node {
        Node {
            parent,
            name: name.to_owned(),
            kind,
            children: BTreeMap::new(),
            size: 0,
            mode: if kind == Kind::Dir {
                DIR_MODE
            } else {
                FILE_MODE
            },
            uid: 0,
            gid: 0,
            atime: at,
            mtime: at,
            ctime: at,
            stored: false,
            blob: None,
            owed: 0,
            written: None,
            used: 0,
            verifier: None,
        }
    }
}

#[derive(Debug, Default)]
struct State {
    nodes: HashMap<u64, Node>,
    next_id: u64,
    next_blob: u64,
    cached: u64,
    tick: u64,
    generation: u64,
    deletes: BTreeSet<String>,
    markers: BTreeSet<String>,
    journal: Journal,
}

/// What a write-back pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flushed {
    /// Files uploaded, keys deleted and markers stored.
    pub sent: u64,
    /// What the cache still owes the store.
    pub owed: u64,
    /// Whether the store refused a change for the session's credential or bucket: no later pass
    /// with the same ones sends it.
    pub refused: bool,
}

/// A session's volume.
pub struct Volume {
    store: Store,
    cache: PathBuf,
    read_only: bool,
    cache_max: u64,
    cookie: u64,
    fsid: u64,
    state: Mutex<State>,
    fetching: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>,
    flushing: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Volume {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Volume")
            .field("cache", &self.cache)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

/// The settings of a volume.
#[derive(Clone, Debug)]
pub struct VolumeSettings {
    /// The session's cache directory.
    pub cache: PathBuf,
    pub read_only: bool,
    /// The most bytes of clean files the cache keeps; `None` keeps every one.
    pub cache_max_bytes: Option<u64>,
    /// The head of every handle and the write verifier: a new server's differs.
    pub cookie: u64,
    /// The file system ID the attributes carry.
    pub fsid: u64,
}

fn io_status(error: &std::io::Error) -> Status {
    match error.raw_os_error() {
        Some(28) => Status::NoSpc,
        _ => Status::Io,
    }
}

impl Volume {
    /// Opens the volume of `store`: lists it, then lays over the namespace what the cache's
    /// journal says the store is owed (a daemon that restarted adopts it). Answers whether a
    /// journal was adopted.
    pub async fn open(store: Store, settings: VolumeSettings) -> Result<(Volume, bool)> {
        let blobs = settings.cache.join("blobs");
        let journal: Journal = read_json(&settings.cache.join(Journal::FILE))?.unwrap_or_default();
        let adopted = !journal.is_empty();
        if !adopted {
            remove_tree(&settings.cache)?;
        }
        fs::create_dir_all(&blobs).context(FileSnafu {
            what: "make",
            path: &blobs,
        })?;
        let listed = store.list().await?;
        let volume = Volume {
            store,
            cache: settings.cache,
            read_only: settings.read_only,
            cache_max: settings.cache_max_bytes.unwrap_or(u64::MAX),
            cookie: settings.cookie,
            fsid: settings.fsid,
            state: Mutex::new(State::default()),
            fetching: Mutex::new(HashMap::new()),
            flushing: tokio::sync::Mutex::new(()),
        };
        {
            let mut state = volume.state.lock();
            let now = Time::now();
            let mut root = Node::new(ROOT, "", Kind::Dir, now);
            root.stored = true;
            state.nodes.insert(ROOT, root);
            state.next_id = ROOT + 1;
            for object in &listed {
                Volume::add_listed(&mut state, object);
            }
            volume.adopt(&mut state, &journal);
            volume.save_journal(&mut state);
        }
        // Cache files no journal entry names are an earlier server's.
        if let Ok(entries) = fs::read_dir(&blobs) {
            let kept: BTreeSet<String> = journal.uploads.values().map(u64::to_string).collect();
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !kept.contains(&name) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok((volume, adopted))
    }

    fn add_listed(state: &mut State, object: &StoredObject) {
        let at = object.modified.map_or_else(Time::now, Time::of);
        let (dirs, file) = match object.key.strip_suffix('/') {
            Some(dir) => (dir, None),
            None => match object.key.rsplit_once('/') {
                Some((dirs, file)) => (dirs, Some(file)),
                None => ("", Some(object.key.as_str())),
            },
        };
        let Some(parent) = Volume::make_dirs(state, dirs, at) else {
            tracing::warn!(key = %object.key, "a key under a file is not served");
            return;
        };
        match file {
            None => {
                if let Some(node) = state.nodes.get_mut(&parent) {
                    node.stored = true;
                }
            }
            Some(name) if valid_name(name) => {
                if state
                    .nodes
                    .get(&parent)
                    .is_some_and(|dir| dir.children.contains_key(name))
                {
                    tracing::warn!(key = %object.key, "a key that names a directory is not served");
                    return;
                }
                let id = Volume::insert(state, parent, name, Kind::File, at);
                if let Some(node) = state.nodes.get_mut(&id) {
                    node.size = object.size;
                    node.stored = true;
                }
            }
            Some(_) => tracing::warn!(key = %object.key, "a key with an unservable name"),
        }
    }

    /// The directory at `path` (`a/b`), made where missing; `None` where a file is in the way.
    fn make_dirs(state: &mut State, path: &str, at: Time) -> Option<u64> {
        let mut at_id = ROOT;
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            if !valid_name(segment) {
                return None;
            }
            let existing = state.nodes.get(&at_id)?.children.get(segment).copied();
            at_id = match existing {
                Some(id) if state.nodes.get(&id)?.kind == Kind::Dir => id,
                Some(_) => return None,
                None => Volume::insert(state, at_id, segment, Kind::Dir, at),
            };
        }
        Some(at_id)
    }

    fn insert(state: &mut State, parent: u64, name: &str, kind: Kind, at: Time) -> u64 {
        let id = state.next_id;
        state.next_id += 1;
        state.nodes.insert(id, Node::new(parent, name, kind, at));
        if let Some(dir) = state.nodes.get_mut(&parent) {
            dir.children.insert(name.to_owned(), id);
        }
        id
    }

    fn adopt(&self, state: &mut State, journal: &Journal) {
        let now = Time::now();
        for key in &journal.deletes {
            if let Some(id) = Volume::find(state, key) {
                Volume::unlink(state, id);
            }
            state.deletes.insert(key.clone());
        }
        for key in &journal.markers {
            let path = key.trim_end_matches('/');
            if Volume::make_dirs(state, path, now).is_some() {
                state.markers.insert(key.clone());
            }
        }
        for (key, blob) in &journal.uploads {
            let path = self.cache.join("blobs").join(blob.to_string());
            let Ok(meta) = fs::metadata(&path) else {
                tracing::warn!(%key, "an owed file's cache file is gone");
                continue;
            };
            let (dirs, name) = key.rsplit_once('/').unwrap_or(("", key.as_str()));
            let Some(parent) = Volume::make_dirs(state, dirs, now) else {
                continue;
            };
            let existing = state
                .nodes
                .get(&parent)
                .and_then(|dir| dir.children.get(name).copied());
            let id = match existing {
                Some(id) if state.nodes.get(&id).is_some_and(|n| n.kind == Kind::File) => id,
                Some(_) => continue,
                None => Volume::insert(state, parent, name, Kind::File, now),
            };
            state.next_blob = state.next_blob.max(blob + 1);
            state.generation += 1;
            let generation = state.generation;
            if let Some(node) = state.nodes.get_mut(&id) {
                node.blob = Some(*blob);
                node.size = meta.len();
                node.owed = generation;
                node.written = None;
            }
            state.cached += meta.len();
            state.deletes.remove(key);
        }
    }

    // ---- paths and keys

    fn key_of(state: &State, id: u64) -> Option<String> {
        let mut parts = Vec::new();
        let mut at = id;
        while at != ROOT {
            let node = state.nodes.get(&at)?;
            parts.push(node.name.as_str());
            at = node.parent;
        }
        parts.reverse();
        Some(parts.join("/"))
    }

    fn find(state: &State, key: &str) -> Option<u64> {
        let mut at = ROOT;
        for segment in key
            .trim_end_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
        {
            at = *state.nodes.get(&at)?.children.get(segment)?;
        }
        Some(at)
    }

    fn unlink(state: &mut State, id: u64) {
        let Some(node) = state.nodes.remove(&id) else {
            return;
        };
        if let Some(parent) = state.nodes.get_mut(&node.parent) {
            parent.children.remove(&node.name);
        }
        for child in node.children.values() {
            Volume::unlink(state, *child);
        }
        if node.blob.is_some() {
            state.cached = state.cached.saturating_sub(node.size);
        }
    }

    fn blob_path(&self, blob: u64) -> PathBuf {
        self.cache.join("blobs").join(blob.to_string())
    }

    fn save_journal(&self, state: &mut State) {
        let mut journal = Journal {
            uploads: BTreeMap::new(),
            deletes: state.deletes.clone(),
            markers: state.markers.clone(),
        };
        for (id, node) in &state.nodes {
            if node.owed != 0
                && let (Some(blob), Some(key)) = (node.blob, Volume::key_of(state, *id))
            {
                journal.uploads.insert(key, blob);
            }
        }
        if journal == state.journal {
            return;
        }
        let path = self.cache.join(Journal::FILE);
        let written = if journal.is_empty() {
            crate::manifest::remove_file(&path)
        } else {
            write_json(&path, &journal)
        };
        match written {
            Ok(()) => state.journal = journal,
            Err(error) => tracing::error!(%error, "the cache's journal is not written"),
        }
    }

    // ---- handles and attributes

    /// The handle of node `id`.
    pub fn handle(&self, id: u64) -> [u8; HANDLE_BYTES] {
        let mut handle = [0u8; HANDLE_BYTES];
        handle[..8].copy_from_slice(&self.cookie.to_be_bytes());
        handle[8..].copy_from_slice(&id.to_be_bytes());
        handle
    }

    /// The node a handle names: `BADHANDLE` where it is not one of this server's shape,
    /// `STALE` where it is an earlier server's or its node is gone.
    pub fn node_of(&self, handle: &[u8]) -> Answer<u64> {
        let Ok(handle) = <[u8; HANDLE_BYTES]>::try_from(handle) else {
            return Err(Status::BadHandle);
        };
        let (cookie, id) = handle.split_at(8);
        let cookie = u64::from_be_bytes(cookie.try_into().map_err(|_| Status::BadHandle)?);
        let id = u64::from_be_bytes(id.try_into().map_err(|_| Status::BadHandle)?);
        if cookie != self.cookie || !self.state.lock().nodes.contains_key(&id) {
            return Err(Status::Stale);
        }
        Ok(id)
    }

    /// The write verifier.
    pub fn verifier(&self) -> [u8; 8] {
        self.cookie.to_be_bytes()
    }

    /// The file system ID.
    pub fn fsid(&self) -> u64 {
        self.fsid
    }

    /// Whether every write is refused.
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    fn attributes_of(state: &State, id: u64, node: &Node) -> Attributes {
        let nlink = match node.kind {
            Kind::File => 1,
            Kind::Dir => {
                2 + node
                    .children
                    .values()
                    .filter(|c| state.nodes.get(c).is_some_and(|n| n.kind == Kind::Dir))
                    .count() as u32
            }
        };
        Attributes {
            kind: node.kind,
            mode: node.mode,
            nlink,
            uid: node.uid,
            gid: node.gid,
            size: if node.kind == Kind::Dir {
                4096
            } else {
                node.size
            },
            fileid: id,
            atime: node.atime,
            mtime: node.mtime,
            ctime: node.ctime,
        }
    }

    /// The attributes of `id`.
    pub fn attributes(&self, id: u64) -> Answer<Attributes> {
        let state = self.state.lock();
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(Volume::attributes_of(&state, id, node))
    }

    /// The attributes of `id`, where it is.
    pub fn attributes_if(&self, id: u64) -> Option<Attributes> {
        self.attributes(id).ok()
    }

    /// The `ACCESS` bits of `wanted` that `caller` has on `id`.
    pub fn access(&self, id: u64, caller: Caller, wanted: u32) -> Answer<u32> {
        const READ: u32 = 0x01;
        const LOOKUP: u32 = 0x02;
        const MODIFY: u32 = 0x04;
        const EXTEND: u32 = 0x08;
        const DELETE: u32 = 0x10;
        const EXECUTE: u32 = 0x20;
        let attributes = self.attributes(id)?;
        let bits = if caller.uid == 0 {
            0o7
        } else if caller.uid == attributes.uid {
            (attributes.mode >> 6) & 0o7
        } else if caller.gid == attributes.gid {
            (attributes.mode >> 3) & 0o7
        } else {
            attributes.mode & 0o7
        };
        let mut granted = 0;
        if bits & 0o4 != 0 {
            granted |= READ;
        }
        if bits & 0o2 != 0 && !self.read_only {
            granted |= MODIFY | EXTEND | DELETE;
        }
        let executable = attributes.mode & 0o111 != 0;
        if bits & 0o1 != 0 || (caller.uid == 0 && (attributes.kind == Kind::Dir || executable)) {
            granted |= if attributes.kind == Kind::Dir {
                LOOKUP
            } else {
                EXECUTE
            };
        }
        Ok(granted & wanted)
    }

    // ---- reads

    /// The node `name` in directory `dir`.
    pub fn lookup(&self, dir: u64, name: &str) -> Answer<u64> {
        let state = self.state.lock();
        let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        match name {
            "." => Ok(dir),
            ".." => Ok(node.parent),
            _ => node.children.get(name).copied().ok_or(Status::NoEnt),
        }
    }

    /// The entries of `dir` after `cookie` (0 from the start; `.` is 1 and `..` 2), at most
    /// `count`; and whether the listing ended.
    pub fn read_dir(&self, dir: u64, cookie: u64, count: usize) -> Answer<(Vec<DirEntry>, bool)> {
        let state = self.state.lock();
        let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        let mut all: Vec<(u64, &str)> = vec![(dir, "."), (node.parent, "..")];
        all.extend(node.children.iter().map(|(name, id)| (*id, name.as_str())));
        let start = usize::try_from(cookie).unwrap_or(usize::MAX);
        if start > all.len() {
            return Err(Status::BadCookie);
        }
        let mut entries = Vec::new();
        for (index, (id, name)) in all.iter().enumerate().skip(start) {
            if entries.len() == count {
                return Ok((entries, false));
            }
            let Some(child) = state.nodes.get(id) else {
                continue;
            };
            entries.push(DirEntry {
                id: *id,
                name: (*name).to_owned(),
                cookie: index as u64 + 1,
                attributes: Volume::attributes_of(&state, *id, child),
            });
        }
        Ok((entries, true))
    }

    /// Up to `count` bytes of file `id` at `offset`, and whether they end the file.
    pub async fn read(&self, id: u64, offset: u64, count: u32) -> Answer<(Vec<u8>, bool)> {
        let mut opened = None;
        // Another read's fetch may push this file out of the cache between the fetch and the
        // open: fetch it again.
        for _ in 0..3 {
            self.ensure_cached(id).await?;
            let mut state = self.state.lock();
            state.tick += 1;
            let tick = state.tick;
            let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
            if node.kind == Kind::Dir {
                return Err(Status::IsDir);
            }
            node.used = tick;
            node.atime = Time::now();
            let size = node.size;
            if let Some(blob) = node.blob {
                let file = fs::File::open(self.blob_path(blob)).map_err(|e| io_status(&e))?;
                opened = Some((file, size));
                break;
            }
        }
        let (file, size) = opened.ok_or(Status::Io)?;
        if offset >= size {
            return Ok((Vec::new(), true));
        }
        let length = u64::from(count).min(size - offset);
        let mut buf = vec![0u8; usize::try_from(length).map_err(|_| Status::Inval)?];
        let mut done = 0usize;
        while done < buf.len() {
            match file.read_at(&mut buf[done..], offset + done as u64) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(error) => return Err(io_status(&error)),
            }
        }
        // The cache file holds zeros past what was written to it.
        Ok((buf, offset + length >= size))
    }

    /// Fetches a file the cache lacks.
    async fn ensure_cached(&self, id: u64) -> Answer<()> {
        let (key, size) = {
            let mut state = self.state.lock();
            let node = state.nodes.get(&id).ok_or(Status::Stale)?;
            if node.kind == Kind::Dir {
                return Err(Status::IsDir);
            }
            if node.blob.is_some() {
                return Ok(());
            }
            if !node.stored {
                // Nothing to fetch: a file the store never held is empty.
                let size = node.size;
                let blob = state.next_blob;
                state.next_blob += 1;
                let file = fs::File::create(self.blob_path(blob)).map_err(|e| io_status(&e))?;
                file.set_len(size).map_err(|e| io_status(&e))?;
                if let Some(node) = state.nodes.get_mut(&id) {
                    node.blob = Some(blob);
                }
                state.cached += size;
                return Ok(());
            }
            (Volume::key_of(&state, id).ok_or(Status::Stale)?, node.size)
        };
        let lock = Arc::clone(
            self.fetching
                .lock()
                .entry(id)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        );
        let _held = lock.lock().await;
        if self
            .state
            .lock()
            .nodes
            .get(&id)
            .is_some_and(|n| n.blob.is_some())
        {
            return Ok(());
        }
        let blob = {
            let mut state = self.state.lock();
            state.next_blob += 1;
            state.next_blob - 1
        };
        let path = self.blob_path(blob);
        let fetched = self.store.get_into(&key, size, &path).await;
        self.fetching.lock().remove(&id);
        if let Err(error) = fetched {
            tracing::warn!(%key, %error, "a fetch from the store failed");
            let _ = fs::remove_file(&path);
            return Err(Status::Io);
        }
        let mut state = self.state.lock();
        state.tick += 1;
        let tick = state.tick;
        match state.nodes.get_mut(&id) {
            Some(node) if node.blob.is_none() => {
                node.blob = Some(blob);
                node.used = tick;
                state.cached += size;
                self.evict(&mut state, Some(id));
                Ok(())
            }
            _ => {
                let _ = fs::remove_file(&path);
                Ok(())
            }
        }
    }

    /// Drops clean files from the cache, least recently used first, while it holds more than
    /// its bound. An owed file stays, and so does `keep` (the file a call is reading): a file
    /// larger than the bound is served from the cache past it.
    fn evict(&self, state: &mut State, keep: Option<u64>) {
        if state.cached <= self.cache_max {
            return;
        }
        let mut clean: Vec<(u64, u64)> = state
            .nodes
            .iter()
            .filter(|(id, n)| n.blob.is_some() && n.owed == 0 && n.stored && Some(**id) != keep)
            .map(|(id, n)| (n.used, *id))
            .collect();
        clean.sort_unstable();
        for (_, id) in clean {
            if state.cached <= self.cache_max {
                break;
            }
            let Some(node) = state.nodes.get_mut(&id) else {
                continue;
            };
            if let Some(blob) = node.blob.take() {
                let size = node.size;
                let _ = fs::remove_file(self.blob_path(blob));
                state.cached = state.cached.saturating_sub(size);
            }
        }
    }

    // ---- writes

    fn writable(&self) -> Answer<()> {
        if self.read_only {
            Err(Status::Rofs)
        } else {
            Ok(())
        }
    }

    fn owe(&self, state: &mut State, id: u64) {
        state.generation += 1;
        let generation = state.generation;
        let mut first = false;
        if let Some(node) = state.nodes.get_mut(&id) {
            first = node.owed == 0;
            node.owed = generation;
            node.written = Some(Instant::now());
        }
        // The journal names each owed file once: only a file's first write since the store had
        // it changes what the journal holds (a rename rewrites it itself).
        if first {
            if let Some(key) = Volume::key_of(state, id) {
                state.deletes.remove(&key);
            }
            self.save_journal(state);
        }
    }

    /// Writes `data` at `offset` of file `id`; answers its attributes after.
    pub async fn write(&self, id: u64, offset: u64, data: &[u8]) -> Answer<Attributes> {
        self.writable()?;
        self.ensure_cached(id).await?;
        let end = offset.checked_add(data.len() as u64).ok_or(Status::FBig)?;
        let mut state = self.state.lock();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if node.kind == Kind::Dir {
            return Err(Status::IsDir);
        }
        if node.size.max(end) > MAX_FILE_BYTES {
            return Err(Status::FBig);
        }
        let blob = node.blob.ok_or(Status::Io)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .open(self.blob_path(blob))
            .map_err(|e| io_status(&e))?;
        file.write_all_at(data, offset).map_err(|e| io_status(&e))?;
        let grown = end.saturating_sub(node.size);
        node.size = node.size.max(end);
        let now = Time::now();
        node.mtime = now;
        node.ctime = now;
        state.cached += grown;
        self.owe(&mut state, id);
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(Volume::attributes_of(&state, id, node))
    }

    /// Sets attributes of `id`; a size other than the file's truncates or extends it.
    pub async fn set_attributes(&self, id: u64, set: SetAttributes) -> Answer<Attributes> {
        let changes = set.mode.is_some()
            || set.uid.is_some()
            || set.gid.is_some()
            || set.size.is_some()
            || set.atime != SetTime::Keep
            || set.mtime != SetTime::Keep;
        if changes {
            self.writable()?;
        }
        if let Some(size) = set.size {
            let kind = self.attributes(id)?.kind;
            if kind == Kind::Dir {
                return Err(Status::IsDir);
            }
            if size > MAX_FILE_BYTES {
                return Err(Status::FBig);
            }
            if size > 0 {
                self.ensure_cached(id).await?;
            }
        }
        let mut state = self.state.lock();
        let blob_path = |blob| self.blob_path(blob);
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        let now = Time::now();
        let mut owed = false;
        let mut grown: i128 = 0;
        if let Some(size) = set.size
            && size != node.size
        {
            match node.blob {
                Some(blob) => {
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .open(blob_path(blob))
                        .map_err(|e| io_status(&e))?;
                    file.set_len(size).map_err(|e| io_status(&e))?;
                    grown = i128::from(size) - i128::from(node.size);
                }
                None => {
                    // A file truncated to nothing needs none of its bytes.
                    node.stored_truncate();
                }
            }
            node.size = size;
            node.mtime = now;
            owed = true;
        }
        if let Some(mode) = set.mode {
            node.mode = mode & 0o7777;
        }
        if let Some(uid) = set.uid {
            node.uid = uid;
        }
        if let Some(gid) = set.gid {
            node.gid = gid;
        }
        match set.atime {
            SetTime::Keep => {}
            SetTime::ServerNow => node.atime = now,
            SetTime::Client(at) => node.atime = at,
        }
        match set.mtime {
            SetTime::Keep => {}
            SetTime::ServerNow => node.mtime = now,
            SetTime::Client(at) => node.mtime = at,
        }
        if changes {
            node.ctime = now;
        }
        if grown > 0 {
            state.cached += u64::try_from(grown).unwrap_or(0);
        } else if grown < 0 {
            state.cached = state
                .cached
                .saturating_sub(u64::try_from(-grown).unwrap_or(0));
        }
        if owed {
            if state.nodes.get(&id).is_some_and(|n| n.blob.is_none()) {
                // Truncated to nothing: an empty cache file holds it.
                let blob = state.next_blob;
                state.next_blob += 1;
                fs::File::create(self.blob_path(blob)).map_err(|e| io_status(&e))?;
                if let Some(node) = state.nodes.get_mut(&id) {
                    node.blob = Some(blob);
                }
            }
            self.owe(&mut state, id);
        }
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(Volume::attributes_of(&state, id, node))
    }

    fn check_name(name: &str) -> Answer<()> {
        if name.len() > MAX_NAME {
            return Err(Status::NameTooLong);
        }
        if !valid_name(name) {
            return Err(Status::Inval);
        }
        Ok(())
    }

    fn apply_new(node: &mut Node, caller: Caller, set: &SetAttributes, now: Time) {
        node.uid = set.uid.unwrap_or(caller.uid);
        node.gid = set.gid.unwrap_or(caller.gid);
        if let Some(mode) = set.mode {
            node.mode = mode & 0o7777;
        }
        if let SetTime::Client(at) = set.atime {
            node.atime = at;
        }
        if let SetTime::Client(at) = set.mtime {
            node.mtime = at;
        }
        let _ = now;
    }

    /// Creates file `name` in `dir`.
    pub async fn create(
        &self,
        dir: u64,
        name: &str,
        how: CreateHow,
        caller: Caller,
    ) -> Answer<u64> {
        self.writable()?;
        Volume::check_name(name)?;
        let existing = {
            let state = self.state.lock();
            let parent = state.nodes.get(&dir).ok_or(Status::Stale)?;
            if parent.kind != Kind::Dir {
                return Err(Status::NotDir);
            }
            parent.children.get(name).copied()
        };
        if let Some(id) = existing {
            let (kind, verifier) = {
                let state = self.state.lock();
                let node = state.nodes.get(&id).ok_or(Status::Stale)?;
                (node.kind, node.verifier)
            };
            return match how {
                CreateHow::Guarded(_) => Err(Status::Exist),
                CreateHow::Exclusive(want) if verifier == Some(want) => Ok(id),
                CreateHow::Exclusive(_) => Err(Status::Exist),
                CreateHow::Unchecked(_) if kind == Kind::Dir => Err(Status::IsDir),
                CreateHow::Unchecked(set) => {
                    if set.size.is_some() {
                        self.set_attributes(
                            id,
                            SetAttributes {
                                size: set.size,
                                ..SetAttributes::default()
                            },
                        )
                        .await?;
                    }
                    Ok(id)
                }
            };
        }
        let mut state = self.state.lock();
        if state
            .nodes
            .get(&dir)
            .is_none_or(|parent| parent.children.contains_key(name))
        {
            return Err(Status::Exist);
        }
        let now = Time::now();
        let blob = state.next_blob;
        state.next_blob += 1;
        fs::File::create(self.blob_path(blob)).map_err(|e| io_status(&e))?;
        let id = Volume::insert(&mut state, dir, name, Kind::File, now);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.blob = Some(blob);
            match how {
                CreateHow::Unchecked(set) | CreateHow::Guarded(set) => {
                    Volume::apply_new(node, caller, &set, now);
                }
                CreateHow::Exclusive(verifier) => {
                    node.uid = caller.uid;
                    node.gid = caller.gid;
                    node.verifier = Some(verifier);
                }
            }
        }
        Volume::touch_dir(&mut state, dir, now);
        self.owe(&mut state, id);
        Ok(id)
    }

    fn touch_dir(state: &mut State, dir: u64, now: Time) {
        if let Some(parent) = state.nodes.get_mut(&dir) {
            parent.mtime = now;
            parent.ctime = now;
        }
    }

    /// Makes directory `name` in `dir`.
    pub fn mkdir(&self, dir: u64, name: &str, set: SetAttributes, caller: Caller) -> Answer<u64> {
        self.writable()?;
        Volume::check_name(name)?;
        let mut state = self.state.lock();
        let parent = state.nodes.get(&dir).ok_or(Status::Stale)?;
        if parent.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        if parent.children.contains_key(name) {
            return Err(Status::Exist);
        }
        let now = Time::now();
        let id = Volume::insert(&mut state, dir, name, Kind::Dir, now);
        if let Some(node) = state.nodes.get_mut(&id) {
            Volume::apply_new(node, caller, &set, now);
        }
        Volume::touch_dir(&mut state, dir, now);
        if let Some(key) = Volume::key_of(&state, id) {
            let marker = format!("{key}/");
            state.deletes.remove(&marker);
            state.markers.insert(marker);
        }
        self.save_journal(&mut state);
        Ok(id)
    }

    /// After a directory lost its last entry: one the store implied by its keys alone gets a
    /// marker, so it stays.
    fn keep_if_emptied(state: &mut State, dir: u64) {
        if dir == ROOT {
            return;
        }
        let Some(node) = state.nodes.get(&dir) else {
            return;
        };
        if node.children.is_empty()
            && !node.stored
            && let Some(key) = Volume::key_of(state, dir)
        {
            let marker = format!("{key}/");
            if !state.markers.contains(&marker) {
                state.deletes.remove(&marker);
                state.markers.insert(marker);
            }
        }
    }

    /// Removes file `name` from `dir`.
    pub fn remove(&self, dir: u64, name: &str) -> Answer<()> {
        self.writable()?;
        let mut state = self.state.lock();
        let id = *state
            .nodes
            .get(&dir)
            .ok_or(Status::Stale)?
            .children
            .get(name)
            .ok_or(Status::NoEnt)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        if node.kind == Kind::Dir {
            return Err(Status::IsDir);
        }
        let key = Volume::key_of(&state, id).ok_or(Status::Stale)?;
        let (stored, blob) = (node.stored, node.blob);
        Volume::unlink(&mut state, id);
        if let Some(blob) = blob {
            let _ = fs::remove_file(self.blob_path(blob));
        }
        if stored {
            state.deletes.insert(key);
        }
        Volume::touch_dir(&mut state, dir, Time::now());
        Volume::keep_if_emptied(&mut state, dir);
        self.save_journal(&mut state);
        Ok(())
    }

    /// Removes empty directory `name` from `dir`.
    pub fn rmdir(&self, dir: u64, name: &str) -> Answer<()> {
        self.writable()?;
        if name == "." {
            return Err(Status::Inval);
        }
        if name == ".." {
            return Err(Status::NotEmpty);
        }
        let mut state = self.state.lock();
        let id = *state
            .nodes
            .get(&dir)
            .ok_or(Status::Stale)?
            .children
            .get(name)
            .ok_or(Status::NoEnt)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        if !node.children.is_empty() {
            return Err(Status::NotEmpty);
        }
        let stored = node.stored;
        let marker = format!("{}/", Volume::key_of(&state, id).ok_or(Status::Stale)?);
        Volume::unlink(&mut state, id);
        state.markers.remove(&marker);
        if stored {
            state.deletes.insert(marker);
        }
        Volume::touch_dir(&mut state, dir, Time::now());
        Volume::keep_if_emptied(&mut state, dir);
        self.save_journal(&mut state);
        Ok(())
    }

    fn subtree(state: &State, id: u64, out: &mut Vec<u64>) {
        out.push(id);
        if let Some(node) = state.nodes.get(&id) {
            for child in node.children.values() {
                Volume::subtree(state, *child, out);
            }
        }
    }

    fn is_within(state: &State, mut id: u64, ancestor: u64) -> bool {
        loop {
            if id == ancestor {
                return true;
            }
            if id == ROOT {
                return false;
            }
            match state.nodes.get(&id) {
                Some(node) => id = node.parent,
                None => return false,
            }
        }
    }

    /// Renames `from_dir/from` to `to_dir/to`, replacing a file or an empty directory there.
    /// The store has no rename: every file under the name is uploaded again under its new key
    /// (fetched first where the cache lacks it) and its old key deleted.
    pub async fn rename(&self, from_dir: u64, from: &str, to_dir: u64, to: &str) -> Answer<()> {
        self.writable()?;
        Volume::check_name(to)?;
        if matches!(from, "." | "..") {
            return Err(Status::Inval);
        }
        for _ in 0..3 {
            let files: Vec<u64> = {
                let state = self.state.lock();
                let id = *state
                    .nodes
                    .get(&from_dir)
                    .ok_or(Status::Stale)?
                    .children
                    .get(from)
                    .ok_or(Status::NoEnt)?;
                let mut all = Vec::new();
                Volume::subtree(&state, id, &mut all);
                all.into_iter()
                    .filter(|n| {
                        state
                            .nodes
                            .get(n)
                            .is_some_and(|n| n.kind == Kind::File && n.blob.is_none())
                    })
                    .collect()
            };
            for file in &files {
                self.ensure_cached(*file).await?;
            }
            if let Some(done) = self.rename_cached(from_dir, from, to_dir, to)? {
                return Ok(done);
            }
        }
        Err(Status::Io)
    }

    /// The rename once every file under the name is cached; `None` where one left the cache
    /// since.
    fn rename_cached(
        &self,
        from_dir: u64,
        from: &str,
        to_dir: u64,
        to: &str,
    ) -> Answer<Option<()>> {
        let mut state = self.state.lock();
        let id = *state
            .nodes
            .get(&from_dir)
            .ok_or(Status::Stale)?
            .children
            .get(from)
            .ok_or(Status::NoEnt)?;
        let target_dir = state.nodes.get(&to_dir).ok_or(Status::Stale)?;
        if target_dir.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        let kind = state.nodes.get(&id).ok_or(Status::Stale)?.kind;
        if kind == Kind::Dir && Volume::is_within(&state, to_dir, id) {
            return Err(Status::Inval);
        }
        let mut subtree = Vec::new();
        Volume::subtree(&state, id, &mut subtree);
        if subtree.iter().any(|n| {
            state
                .nodes
                .get(n)
                .is_some_and(|n| n.kind == Kind::File && n.blob.is_none())
        }) {
            return Ok(None);
        }
        // What is at the target goes first.
        if let Some(existing) = target_dir.children.get(to).copied() {
            if existing == id {
                return Ok(Some(()));
            }
            let target = state.nodes.get(&existing).ok_or(Status::Stale)?;
            match (kind, target.kind) {
                (Kind::File, Kind::Dir) => return Err(Status::IsDir),
                (Kind::Dir, Kind::File) => return Err(Status::NotDir),
                (Kind::Dir, Kind::Dir) if !target.children.is_empty() => {
                    return Err(Status::NotEmpty);
                }
                _ => {}
            }
            let key = Volume::key_of(&state, existing).ok_or(Status::Stale)?;
            let (stored, blob, target_kind) = (target.stored, target.blob, target.kind);
            Volume::unlink(&mut state, existing);
            if let Some(blob) = blob {
                let _ = fs::remove_file(self.blob_path(blob));
            }
            let key = if target_kind == Kind::Dir {
                let marker = format!("{key}/");
                state.markers.remove(&marker);
                marker
            } else {
                key
            };
            if stored {
                state.deletes.insert(key);
            }
        }
        // The old keys.
        let mut old: Vec<(u64, String, Kind, bool, bool)> = Vec::new();
        for n in &subtree {
            let node = state.nodes.get(n).ok_or(Status::Stale)?;
            let key = Volume::key_of(&state, *n).ok_or(Status::Stale)?;
            let key = if node.kind == Kind::Dir {
                format!("{key}/")
            } else {
                key
            };
            let marked = state.markers.contains(&key);
            old.push((*n, key, node.kind, node.stored, marked));
        }
        // The move.
        let now = Time::now();
        if let Some(parent) = state.nodes.get_mut(&from_dir) {
            parent.children.remove(from);
        }
        if let Some(parent) = state.nodes.get_mut(&to_dir) {
            parent.children.insert(to.to_owned(), id);
        }
        if let Some(node) = state.nodes.get_mut(&id) {
            node.parent = to_dir;
            node.name = to.to_owned();
            node.ctime = now;
        }
        Volume::touch_dir(&mut state, from_dir, now);
        Volume::touch_dir(&mut state, to_dir, now);
        // The new keys.
        for (n, old_key, kind, stored, marked) in old {
            if stored {
                state.deletes.insert(old_key.clone());
            }
            state.markers.remove(&old_key);
            if let Some(node) = state.nodes.get_mut(&n) {
                node.stored = false;
            }
            match kind {
                Kind::File => {
                    state.generation += 1;
                    let generation = state.generation;
                    if let Some(node) = state.nodes.get_mut(&n) {
                        node.owed = generation;
                        // Moved, not written: no quiet spell to wait out.
                        node.written = None;
                    }
                    if let Some(key) = Volume::key_of(&state, n) {
                        state.deletes.remove(&key);
                    }
                }
                Kind::Dir if stored || marked => {
                    if let Some(key) = Volume::key_of(&state, n) {
                        let marker = format!("{key}/");
                        state.deletes.remove(&marker);
                        state.markers.insert(marker);
                    }
                }
                Kind::Dir => {}
            }
        }
        Volume::keep_if_emptied(&mut state, from_dir);
        self.save_journal(&mut state);
        Ok(Some(()))
    }

    // ---- the namespace's refresh

    /// Lists the store again and takes in what other writers changed: a key that appeared, a
    /// file of another size or time (its cached bytes dropped), a key that went. Nothing this
    /// server owes the store, or holds to delete, is touched. Answers how many nodes changed.
    pub async fn refresh(&self) -> Result<u64> {
        let listed = self.store.list().await?;
        let mut state = self.state.lock();
        let mut changed = 0u64;
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for object in &listed {
            seen.insert(object.key.clone());
            if state.deletes.contains(&object.key) {
                continue;
            }
            match Volume::find(&state, &object.key) {
                None => {
                    Volume::add_listed(&mut state, object);
                    changed += 1;
                }
                Some(id) => {
                    let blob_path = |blob| self.blob_path(blob);
                    let Some(node) = state.nodes.get_mut(&id) else {
                        continue;
                    };
                    if object.key.ends_with('/') || node.kind == Kind::Dir {
                        node.stored = true;
                        continue;
                    }
                    let modified = object.modified.map(Time::of);
                    let differs = node.size != object.size
                        || modified.is_some_and(|at| node.stored && at != node.mtime);
                    if node.owed == 0 && differs {
                        let dropped = node.blob.take().map(|blob| {
                            let _ = fs::remove_file(blob_path(blob));
                            node.size
                        });
                        node.size = object.size;
                        if let Some(at) = modified {
                            node.mtime = at;
                            node.ctime = at;
                        }
                        node.stored = true;
                        if let Some(size) = dropped {
                            state.cached = state.cached.saturating_sub(size);
                        }
                        changed += 1;
                    }
                }
            }
        }
        // What went from the store: clean files it held, then directories left with nothing.
        let gone: Vec<u64> = state
            .nodes
            .iter()
            .filter(|(id, n)| {
                **id != ROOT
                    && n.kind == Kind::File
                    && n.stored
                    && n.owed == 0
                    && Volume::key_of(&state, **id).is_some_and(|key| !seen.contains(&key))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            if let Some(blob) = state.nodes.get(&id).and_then(|n| n.blob) {
                let _ = fs::remove_file(self.blob_path(blob));
            }
            Volume::unlink(&mut state, id);
            changed += 1;
        }
        loop {
            let empty: Vec<u64> = state
                .nodes
                .iter()
                .filter(|(id, n)| **id != ROOT && n.kind == Kind::Dir && n.children.is_empty())
                .filter_map(|(id, _)| {
                    let key = format!("{}/", Volume::key_of(&state, *id)?);
                    let kept = state.markers.contains(&key)
                        || seen.iter().any(|listed| listed.starts_with(&key));
                    (!kept).then_some(*id)
                })
                .collect();
            if empty.is_empty() {
                break;
            }
            for id in empty {
                Volume::unlink(&mut state, id);
                changed += 1;
            }
        }
        Ok(changed)
    }

    // ---- the write-back

    /// What the cache owes the store.
    pub fn owed(&self) -> u64 {
        let state = self.state.lock();
        state.deletes.len() as u64
            + state.markers.len() as u64
            + state.nodes.values().filter(|n| n.owed != 0).count() as u64
    }

    /// One write-back pass: the deletes, the markers, then each owed file quiet for
    /// [`WRITE_BACK_DELAY`] (every one where `all`, or where the cache is past its bound).
    /// A failure leaves what it did not send owed, for the next pass.
    pub async fn flush(&self, all: bool) -> Flushed {
        let _one = self.flushing.lock().await;
        let mut sent = 0u64;
        let mut refused = false;
        let deletes: Vec<String> = self.state.lock().deletes.iter().cloned().collect();
        for key in deletes {
            match self.store.delete(&key).await {
                Ok(()) => {
                    let mut state = self.state.lock();
                    state.deletes.remove(&key);
                    self.save_journal(&mut state);
                    sent += 1;
                }
                Err(error) => {
                    refused |= error.fault() == Fault::Request;
                    tracing::warn!(%key, %error, "a delete from the store failed");
                }
            }
        }
        let markers: Vec<String> = self.state.lock().markers.iter().cloned().collect();
        for key in markers {
            match self.store.put(&key, bytes::Bytes::new()).await {
                Ok(()) => {
                    let mut state = self.state.lock();
                    if state.markers.remove(&key)
                        && let Some(id) = Volume::find(&state, &key)
                        && let Some(node) = state.nodes.get_mut(&id)
                    {
                        node.stored = true;
                    }
                    self.save_journal(&mut state);
                    sent += 1;
                }
                Err(error) => {
                    refused |= error.fault() == Fault::Request;
                    tracing::warn!(%key, %error, "a marker's put failed");
                }
            }
        }
        let uploads: Vec<(u64, String, u64, PathBuf)> = {
            let state = self.state.lock();
            let pressed = state.cached > self.cache_max;
            state
                .nodes
                .iter()
                .filter(|(_, n)| {
                    n.owed != 0
                        && n.blob.is_some()
                        && (all
                            || pressed
                            || n.written.is_none_or(|at| at.elapsed() >= WRITE_BACK_DELAY))
                })
                .filter_map(|(id, n)| {
                    let key = Volume::key_of(&state, *id)?;
                    Some((*id, key, n.owed, self.blob_path(n.blob?)))
                })
                .collect()
        };
        for (id, key, generation, path) in uploads {
            match self.store.put_file(&key, &path).await {
                Ok(_) => {
                    sent += 1;
                    let mut state = self.state.lock();
                    let now_key = Volume::key_of(&state, id);
                    match state.nodes.get_mut(&id) {
                        Some(node) if now_key.as_deref() == Some(key.as_str()) => {
                            node.stored = true;
                            if node.owed == generation {
                                node.owed = 0;
                            }
                        }
                        _ => {
                            // Renamed or removed while it went up: the key is no one's now,
                            // unless a file owed to the store took it.
                            let taken = Volume::find(&state, &key)
                                .and_then(|n| state.nodes.get(&n))
                                .is_some_and(|n| n.kind == Kind::File && n.owed != 0);
                            if !taken {
                                state.deletes.insert(key.clone());
                            }
                        }
                    }
                    self.evict(&mut state, None);
                    self.save_journal(&mut state);
                }
                Err(error) => {
                    refused |= error.fault() == Fault::Request;
                    tracing::warn!(%key, %error, "an upload to the store failed");
                }
            }
        }
        Flushed {
            sent,
            owed: self.owed(),
            refused,
        }
    }

    /// The bytes the cache holds.
    pub fn cached_bytes(&self) -> u64 {
        self.state.lock().cached
    }

    /// Removes the cache: the session ended with nothing owed.
    pub fn remove_cache(&self) -> Result<()> {
        remove_tree(&self.cache)
    }

    /// The cache's directory.
    pub fn cache_dir(&self) -> &Path {
        &self.cache
    }
}

impl Node {
    /// A stored file truncated to nothing before the cache held it.
    fn stored_truncate(&mut self) {
        self.size = 0;
    }
}

/// Whether `name` is a name the store's keys can carry.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= MAX_NAME
        && !name.bytes().any(|b| b == b'/' || b == 0)
}

#[cfg(test)]
#[path = "volume.test.rs"]
mod tests;
