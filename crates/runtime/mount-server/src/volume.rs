//! A session's volume: the namespace of its store's prefix, held in memory, and its cache.
//!
//! - **The namespace** is built from one listing at the start: each key a file, each directory
//!   implied by the keys under it or kept by a marker (`dir/`). A node's ID is its file ID, its
//!   place in a listing and the tail of its handle; the handle's head is the session's cookie.
//!   A server that starts again for the session has the same cookie and gives each node the ID it
//!   had ([`crate::nodes`]), so a client's mount, its open files and its listings go on. The
//!   handles of another session, and those of before a crash of the host, are stale.
//! - **The cache** holds whole files: a read of a file it lacks fetches the object first. A write
//!   lands in the cache before the guest is answered (`FILE_SYNC`: the server holds it) and makes
//!   the file owed to the store; the write-back uploads an owed file once it has been quiet for
//!   [`WRITE_BACK_DELAY`] or owed for [`WRITE_BACK_LATEST`], and every owed file, delete and
//!   marker at the stop. Clean files leave the cache, least recently used first, past its bound;
//!   an owed one never does. While the owed files alone pass the bound, or the disk is almost
//!   full, a write waits, and the guest is told to ask again (`NFS3ERR_JUKEBOX`).
//! - **The journal** ([`crate::journal`]) names what the cache owes the store. A call whose
//!   entry cannot be written fails. A daemon that starts again adopts the cache by it; after a
//!   crash of the host, or where it is damaged, the cache is set aside and none of it is sent.
//!   So a write that was answered outlives the daemon at once, and the host once it is stored.
//! - **Other writers**: a write names the object it replaces, so it never lands over another
//!   writer's. The file that meets one keeps its bytes under a name of its own
//!   (`<name>.conflict-<session>`), and the other writer's object keeps the name.
//! - **A rename** stores the file under its new key before the object under the old key, the one
//!   whole copy until then, is deleted or replaced.
//! - A file is never longer than the store takes ([`MAX_FILE_BYTES`]): a sparse one past that
//!   would hold up the write-back of every other file and never be stored.
//! - The store keeps no mode or owner: a file is `0666` and a directory `0777`, owned by root,
//!   until a `SETATTR` changes them for the session's life. No symlink, hard link or device is
//!   made (`NFS3ERR_NOTSUPP`). A key that is no path (`a//b`, a name that is not UTF-8 or is
//!   longer than [`MAX_NAME`]) is not shown.

mod refresh;
mod state;
mod write_back;

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{StreamExt, TryStreamExt, stream};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::sync::{Notify, Semaphore};

use crate::error::{FileSnafu, MountServerError, Result};
use crate::journal::{self, Entries, Found, Journal};
use crate::manifest::{remove_file, remove_tree, set_aside};
use crate::nodes::{self, Nodes, NodesLog};
use crate::store::{MAX_FILE_BYTES, Store, Versioned};
use state::State;
pub use state::{Before, valid_name};
pub use write_back::Flushed;

/// The root's node ID.
pub const ROOT: u64 = 1;

/// How long an owed file stays quiet before the write-back uploads it.
pub const WRITE_BACK_DELAY: Duration = Duration::from_secs(2);

/// The longest an owed file waits for its upload while it is written on and on.
pub const WRITE_BACK_LATEST: Duration = Duration::from_secs(60);

/// The cache's bound where the session names none.
pub const DEFAULT_CACHE_BYTES: u64 = 10 << 30;

/// How long a call waits for room in the cache before the guest is told to ask again.
const ROOM_WAIT: Duration = Duration::from_secs(3);

/// How long a disk may be almost full before a write fails for it.
const FULL_AFTER: Duration = Duration::from_secs(300);

/// The free space the node keeps on the cache's disk: a twentieth of it, 10 GiB at most.
const KEPT_FREE_MOST: u64 = 10 << 30;

/// How long a look at the disk's free space holds.
const DISK_LOOK: Duration = Duration::from_millis(200);

/// How often a fetch starts over where another writer keeps replacing the object.
const FETCH_TRIES: usize = 4;

/// The files a rename fetches at once.
const FETCHES_AT_ONCE: usize = 8;

/// The most files and directories of a volume: all of them are in the memory of the one process
/// that serves every tenant's.
pub const MAX_NODES: usize = 1_000_000;

/// The mode of a file the store holds, where the session names none.
pub const FILE_MODE: u32 = 0o666;

/// The mode of a directory the store holds.
pub const DIR_MODE: u32 = 0o777;

/// The longest name.
pub const MAX_NAME: usize = 255;

/// The length of a handle: the session's cookie, then the node ID.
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
    TooSmall = 10_005,
    ServerFault = 10_006,
    Jukebox = 10_008,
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

    /// The first time after this one.
    fn next(self) -> Time {
        match self.nanos {
            999_999_999.. => Time {
                seconds: self.seconds.saturating_add(1),
                nanos: 0,
            },
            nanos => Time {
                seconds: self.seconds,
                nanos: nanos + 1,
            },
        }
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

/// The settings of a volume.
#[derive(Clone, Debug)]
pub struct VolumeSettings {
    /// The session's cache directory.
    pub cache: PathBuf,
    /// Where a cache that cannot be trusted is set aside.
    pub lost: PathBuf,
    /// The host's boot: a cache of another one is not trusted.
    pub boot: String,
    pub read_only: bool,
    /// Nobody else writes the volume: its store is not listed again.
    pub exclusive: bool,
    /// The most bytes of files the cache keeps; `None` takes [`DEFAULT_CACHE_BYTES`].
    pub cache_max_bytes: Option<u64>,
    /// The mode of a file the store holds, which keeps none.
    pub file_mode: u32,
    /// The free space kept on the cache's disk; `None` takes a twentieth of it, 10 GiB at most.
    pub keep_free_bytes: Option<u64>,
    /// The cookie of the session's server before this one, whose handles clients may hold.
    pub cookie: Option<u64>,
    /// The file system ID the attributes carry.
    pub fsid: u64,
    /// What a file that met another writer's names this server by.
    pub session: String,
    /// The uploads in flight of every volume of the daemon.
    pub uploads: Arc<Semaphore>,
}

impl VolumeSettings {
    /// The settings of a writable volume whose cache is at `cache`, with every bound its default.
    pub fn new(cache: PathBuf, lost: PathBuf) -> Self {
        VolumeSettings {
            cache,
            lost,
            boot: String::new(),
            read_only: false,
            exclusive: false,
            cache_max_bytes: None,
            file_mode: FILE_MODE,
            keep_free_bytes: None,
            cookie: None,
            fsid: 0,
            session: String::new(),
            uploads: Arc::new(Semaphore::new(1)),
        }
    }
}

/// What an opening found of an earlier server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inherited {
    /// The cache owed the store changes, and the volume took them over.
    pub adopted: bool,
    /// The cache could not be trusted and lies here now: what it owed the store is not sent.
    pub set_aside: Option<PathBuf>,
}

/// The free space of the cache's disk.
#[derive(Debug, Default)]
struct Disk {
    looked: Option<Instant>,
    /// Since when it is below what is kept free.
    full_since: Option<Instant>,
}

/// A session's volume.
pub struct Volume {
    store: RwLock<Store>,
    cache: PathBuf,
    read_only: bool,
    exclusive: bool,
    /// A client asked something since the store was listed last.
    asked: AtomicBool,
    cache_max: u64,
    keep_free: Option<u64>,
    /// The head of every handle, and the verifier of writes and listings.
    cookie: u64,
    fsid: u64,
    session: String,
    state: Mutex<State>,
    /// Both taken under the state's lock alone.
    journal: Mutex<Journal>,
    nodes: Mutex<NodesLog>,
    disk: Mutex<Disk>,
    fetching: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<()>>>>,
    flushing: tokio::sync::Mutex<()>,
    refreshing: tokio::sync::Mutex<()>,
    uploads: Arc<Semaphore>,
    /// Rung when the store took a change: a write that waits for room looks again.
    progress: Notify,
}

impl std::fmt::Debug for Volume {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Volume")
            .field("cache", &self.cache)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
    }
}

/// A file whose cache file stays while a call works on it.
struct Pinned<'a> {
    volume: &'a Volume,
    id: u64,
}

/// A read of a file that the cache holds while this lives.
pub(crate) struct Reading<'a> {
    _pinned: Pinned<'a>,
    file: fs::File,
    offset: u64,
    /// How many bytes it reads.
    pub(crate) length: u32,
    /// Whether the file ends with them.
    pub(crate) eof: bool,
}

impl Reading<'_> {
    /// Fills `data`, of its length. The cache file holds zeros past what was written to it, as
    /// `data` does.
    pub(crate) fn fill(&self, data: &mut [u8]) -> Answer<()> {
        let mut done = 0usize;
        while done < data.len() {
            let at = self.offset + done as u64;
            match self.file.read_at(&mut data[done..], at) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(error) => return Err(io_status(&error)),
            }
        }
        Ok(())
    }
}

impl Drop for Pinned<'_> {
    fn drop(&mut self) {
        if let Some(node) = self.volume.state.lock().nodes.get_mut(&self.id) {
            node.pins -= 1;
        }
    }
}

fn io_status(error: &std::io::Error) -> Status {
    match rustix::io::Errno::from_io_error(error) {
        Some(rustix::io::Errno::NOSPC | rustix::io::Errno::DQUOT) => Status::NoSpc,
        _ => Status::Io,
    }
}

fn status_of(error: &MountServerError) -> Status {
    match error {
        MountServerError::File { error, .. } => io_status(error),
        // The guest's client asks again by itself: a store that is away for a while is a store
        // that is slow.
        error if error.is_transient() => Status::Jukebox,
        _ => Status::Io,
    }
}

/// A number no other call answers.
fn unique(session: &str) -> u64 {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let digest = Sha256::new()
        .chain_update(session)
        .chain_update(std::process::id().to_be_bytes())
        .chain_update(now.as_nanos().to_be_bytes())
        .chain_update(CALLS.fetch_add(1, Ordering::Relaxed).to_be_bytes())
        .finalize();
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(head)
}

impl Volume {
    /// Opens the volume of `store`: lists it, then lays over the namespace what the cache's
    /// journal says the store is owed (a daemon that restarted adopts it).
    pub async fn open(store: Store, settings: VolumeSettings) -> Result<(Volume, Inherited)> {
        let mut inherited = Inherited::default();
        let mut cookie = settings.cookie;
        let mut kept = match nodes::read(&settings.cache, &settings.boot)? {
            nodes::Found::Whole(kept) => kept,
            nodes::Found::Distrusted(why) => {
                tracing::warn!(session = %settings.session, %why, "what a cache kept of its nodes cannot be trusted: every handle of theirs is stale");
                cookie = None;
                Nodes::new()
            }
        };
        let entries = match journal::read(&settings.cache, &settings.boot)? {
            Found::Whole(entries) => entries,
            Found::Distrusted(why) => {
                let to = set_aside(&settings.cache, &settings.lost)?;
                tracing::error!(session = %settings.session, %why, to = %to.display(), "a cache's journal cannot be trusted: the cache is set aside, and what it owed the store is not sent");
                inherited.set_aside = Some(to);
                cookie = None;
                Entries::new()
            }
        };
        // Without a client that holds a handle, nothing is to find its node again.
        if cookie.is_none() {
            kept = Nodes::new();
            remove_file(&settings.cache.join(nodes::FILE))?;
        }
        let blobs = settings.cache.join("blobs");
        inherited.adopted = !entries.is_empty();
        if !inherited.adopted {
            remove_tree(&blobs)?;
            remove_file(&settings.cache.join(journal::FILE))?;
        }
        fs::create_dir_all(&blobs).context(FileSnafu {
            what: "make",
            path: &blobs,
        })?;
        let listed = store.list(MAX_NODES).await?;
        let journal = journal::open(&settings.cache, &settings.boot);
        let nodes = nodes::open(&settings.cache, &settings.boot);
        let seed = unique(&settings.session);
        let volume = Volume {
            store: RwLock::new(store),
            cache: settings.cache,
            read_only: settings.read_only,
            exclusive: settings.exclusive,
            asked: AtomicBool::new(false),
            cache_max: settings.cache_max_bytes.unwrap_or(DEFAULT_CACHE_BYTES),
            keep_free: settings.keep_free_bytes,
            cookie: cookie.unwrap_or_else(|| unique(&settings.session)),
            fsid: settings.fsid,
            session: settings.session,
            state: Mutex::new(State::new(settings.file_mode, seed, kept)),
            journal: Mutex::new(journal),
            nodes: Mutex::new(nodes),
            disk: Mutex::new(Disk::default()),
            fetching: Mutex::new(HashMap::new()),
            flushing: tokio::sync::Mutex::new(()),
            refreshing: tokio::sync::Mutex::new(()),
            uploads: settings.uploads,
            progress: Notify::new(),
        };
        {
            let mut state = volume.state.lock();
            let mut hidden = 0u64;
            for object in &listed {
                hidden += u64::from(!state.add_listed(object));
            }
            if hidden > 0 {
                tracing::warn!(session = %volume.session, hidden, "the store holds keys that are no paths: they are not served");
            }
            let length = |blob: u64| fs::metadata(volume.blob_path(blob)).ok().map(|m| m.len());
            for key in state.adopt(&entries, length) {
                tracing::error!(session = %volume.session, %key, "an owed file's cache file is gone");
            }
            state.opened();
            state.unsaved.extend(entries.into_keys());
            volume.record(&mut state)?;
            // Cache files that no node names are an earlier server's.
            let kept: std::collections::BTreeSet<String> = state
                .nodes
                .values()
                .filter_map(|node| node.blob.map(|blob| blob.to_string()))
                .collect();
            for entry in fs::read_dir(&blobs).into_iter().flatten().flatten() {
                if !kept.contains(entry.file_name().to_string_lossy().as_ref()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok((volume, inherited))
    }

    /// The store, with the credential it was given last.
    fn store(&self) -> Store {
        self.store
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Has every request from now on go to `store`: the same one, with a new credential.
    pub fn replace_store(&self, store: Store) {
        *self.store.write().unwrap_or_else(PoisonError::into_inner) = store;
        let mut state = self.state.lock();
        // What the old credential was refused is due at once.
        for node in state.nodes.values_mut() {
            node.retry = Default::default();
        }
        state
            .deletes
            .values_mut()
            .for_each(|doomed| doomed.retry = Default::default());
        state
            .markers
            .values_mut()
            .for_each(|retry| *retry = Default::default());
    }

    fn blob_path(&self, blob: u64) -> PathBuf {
        self.cache.join("blobs").join(blob.to_string())
    }

    /// Writes what the journal and the log of the nodes do not say yet, then removes the cache
    /// files no node has. The call that changed it fails where that fails.
    fn record(&self, state: &mut State) -> Result<()> {
        if !state.unsaved.is_empty() {
            if let Some(touched) = &mut state.touched {
                touched.extend(state.unsaved.iter().cloned());
            }
            let changed: Vec<_> = state
                .unsaved
                .iter()
                .map(|key| (key.clone(), state.entry_of(key)))
                .collect();
            self.journal
                .lock()
                .record(&changed, state.owed(), || state.entries())?;
            state.unsaved.clear();
        }
        if !state.is_logged() {
            let lines = state.node_lines();
            self.nodes
                .lock()
                .record(&lines, state.logged, || state.all_node_lines())?;
            state.node_lines_written();
        }
        for blob in state.unlinked.drain(..) {
            let _ = fs::remove_file(self.blob_path(blob));
        }
        Ok(())
    }

    fn save(&self, state: &mut State) -> Answer<()> {
        self.record(state).map_err(|error| {
            tracing::error!(session = %self.session, error = %error.chain(), "the cache's journal is not written");
            status_of(&error)
        })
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
    /// `STALE` where it is another session's or its node is gone.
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

    /// The head of every handle, which the session's next server is told.
    pub fn cookie(&self) -> u64 {
        self.cookie
    }

    /// The write verifier, and the one of every listing: what a write was answered, and an
    /// entry's cookie, hold for the session's life.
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

    /// A client asks something of the volume.
    pub fn is_asked(&self) {
        self.asked.store(true, Ordering::Relaxed);
    }

    /// Whether the store is to be listed again: others may have written it, and a client asked
    /// something since the last time.
    pub fn is_due(&self) -> bool {
        !self.exclusive && self.asked.swap(false, Ordering::Relaxed)
    }

    /// The attributes of `id`.
    pub fn attributes(&self, id: u64) -> Answer<Attributes> {
        self.change_of(id).map(|(_, attributes)| attributes)
    }

    /// The attributes of `id`, where it is.
    pub fn attributes_if(&self, id: u64) -> Option<Attributes> {
        self.attributes(id).ok()
    }

    /// The attributes of `id`, and what it was before its last change. A client that knew it as
    /// that keeps what it cached of it over its own change.
    pub fn change_of(&self, id: u64) -> Answer<(Option<Before>, Attributes)> {
        let state = self.state.lock();
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok((node.before, node.attributes(id)))
    }

    /// The `ACCESS` bits of `wanted` that `caller`, who is in `groups` too, has on `id`.
    pub fn access(&self, id: u64, caller: Caller, groups: &[u32], wanted: u32) -> Answer<u32> {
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
        } else if caller.gid == attributes.gid || groups.contains(&attributes.gid) {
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
    /// `count`; and whether the listing ended. An entry's cookie is its ID, so a listing in parts
    /// neither skips nor repeats one that stays, whatever is removed, made or renamed between
    /// them. The order says nothing of the names.
    pub fn read_dir(&self, dir: u64, cookie: u64, count: usize) -> Answer<(Vec<DirEntry>, bool)> {
        let state = self.state.lock();
        let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        let entry = |cookie: u64, id: u64, name: &str| {
            let attributes = state.nodes.get(&id)?.attributes(id);
            Some(DirEntry {
                id,
                name: name.to_owned(),
                cookie,
                attributes,
            })
        };
        let dots = [(1, dir, "."), (2, node.parent, "..")];
        let dots = dots.into_iter().filter(|(at, ..)| *at > cookie);
        let own = node
            .listed
            .range(cookie.saturating_add(1)..)
            .filter_map(|id| Some((*id, *id, state.nodes.get(id)?.name.as_str())));
        let mut left = dots
            .chain(own)
            .filter_map(|(at, id, name)| entry(at, id, name));
        let entries: Vec<DirEntry> = left.by_ref().take(count).collect();
        let ended = entries.len() < count || left.next().is_none();
        Ok((entries, ended))
    }

    /// Up to `count` bytes of file `id` at `offset`, and whether they end the file.
    pub(crate) async fn reading(&self, id: u64, offset: u64, count: u32) -> Answer<Reading<'_>> {
        let pinned = self.pinned(id).await?;
        let (file, size) = {
            let mut state = self.state.lock();
            state.used(id);
            let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
            node.atime = Time::now();
            let blob = node.blob.ok_or(Status::Io)?;
            let file = fs::File::open(self.blob_path(blob)).map_err(|e| io_status(&e))?;
            (file, node.size)
        };
        let left = size.saturating_sub(offset);
        let length = u32::try_from(left).map_or(count, |left| left.min(count));
        Ok(Reading {
            _pinned: pinned,
            file,
            offset,
            length,
            eof: u64::from(length) == left,
        })
    }

    /// Has the cache hold file `id`, which stays in it while the answer lives: fetched where the
    /// cache lacks it.
    async fn pinned(&self, id: u64) -> Answer<Pinned<'_>> {
        if let Some(pinned) = self.pin(id)? {
            return Ok(pinned);
        }
        let lock = Arc::clone(
            self.fetching
                .lock()
                .entry(id)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        );
        let _held = lock.lock().await;
        let mut fetched = Ok(None);
        for _ in 0..FETCH_TRIES {
            fetched = match self.pin(id) {
                Ok(None) => self.fetch(id).await,
                settled => settled,
            };
            if !matches!(fetched, Ok(None)) {
                break;
            }
        }
        self.fetching.lock().remove(&id);
        fetched?.ok_or(Status::Io)
    }

    /// Pins file `id` where the cache holds it.
    fn pin(&self, id: u64) -> Answer<Option<Pinned<'_>>> {
        let mut state = self.state.lock();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if node.kind == Kind::Dir {
            return Err(Status::IsDir);
        }
        if node.blob.is_none() && node.stored {
            return Ok(None);
        }
        if node.blob.is_none() {
            // A file the store never held is as long as it is told, and empty.
            let size = node.size;
            self.hold_empty(&mut state, id, size)?;
        }
        if let Some(node) = state.nodes.get_mut(&id) {
            node.pins += 1;
        }
        Ok(Some(Pinned { volume: self, id }))
    }

    /// Gives node `id` a cache file of `size` zeros.
    fn hold_empty(&self, state: &mut State, id: u64, size: u64) -> Answer<()> {
        let blob = state.new_blob();
        let made = fs::File::create(self.blob_path(blob)).and_then(|file| file.set_len(size));
        made.map_err(|e| io_status(&e))?;
        state.hold(id, blob, 0);
        Ok(())
    }

    /// Fetches the version of file `id` that the namespace shows, and pins it; `None` where
    /// another one took its place meanwhile.
    async fn fetch(&self, id: u64) -> Answer<Option<Pinned<'_>>> {
        self.room(false).await?;
        let (key, size, etag, blob) = {
            let mut state = self.state.lock();
            let key = state.key_of(id).ok_or(Status::Stale)?;
            let blob = state.new_blob();
            let node = state.nodes.get(&id).ok_or(Status::Stale)?;
            (key, node.size, node.etag.clone(), blob)
        };
        let path = self.blob_path(blob);
        let store = self.store();
        let fetched = store.get_into(&key, size, etag.as_deref(), &path).await;
        if !matches!(fetched, Ok(Versioned::Done(()))) {
            let _ = fs::remove_file(&path);
        }
        match fetched {
            Ok(Versioned::Done(())) => {}
            Ok(Versioned::Changed(object)) => {
                self.take_version(id, &key, object);
                return Ok(None);
            }
            Err(error) => {
                tracing::warn!(session = %self.session, %key, error = %error.chain(), "a fetch from the store failed");
                return Err(status_of(&error));
            }
        }
        let mut state = self.state.lock();
        let shown = |node: &state::Node| {
            node.blob.is_none() && node.stored && node.size == size && node.etag == etag
        };
        if !state.nodes.get(&id).is_some_and(shown) {
            let _ = fs::remove_file(&path);
            return Ok(None);
        }
        state.hold(id, blob, size);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.pins += 1;
        }
        self.evict(&mut state, self.cache_max);
        Ok(Some(Pinned { volume: self, id }))
    }

    /// Takes in that another writer replaced the object of `id`, or removed it.
    fn take_version(&self, id: u64, key: &str, object: Option<crate::store::StoredObject>) {
        let mut state = self.state.lock();
        let now = state.now();
        if state.key_of(id).as_deref() != Some(key) {
            return;
        }
        let Some(node) = state.nodes.get_mut(&id).filter(|node| node.blob.is_none()) else {
            return;
        };
        match object {
            Some(object) => node.shows(&object, now),
            None => {
                let parent = node.parent;
                state.unlink(id);
                state.touch_dir(parent, now);
            }
        }
    }

    // ---- the cache's room

    /// Drops clean files from the cache, least recently used first, while it holds more than
    /// `most` bytes. An owed file stays, and so does one a call works on, and one larger than a
    /// quarter of the bound that is being written: it would be fetched again for its next write.
    fn evict(&self, state: &mut State, most: u64) {
        if state.cached <= most {
            return;
        }
        let mut excess = state.cached - most;
        let mut dropped = Vec::new();
        for id in state.clean.values() {
            let Some(node) = state.nodes.get(id) else {
                continue;
            };
            let growing = most > 0
                && node.held > self.cache_max / 4
                && node
                    .written
                    .is_some_and(|at| at.elapsed() < WRITE_BACK_LATEST);
            if node.pins > 0 || growing {
                continue;
            }
            dropped.push(*id);
            excess = excess.saturating_sub(node.held);
            if excess == 0 {
                break;
            }
        }
        for id in dropped {
            state.drop_blob(id);
        }
        let _ = self.save(state);
    }

    /// Waits until the cache has room for more bytes: the disk has more free space than the node
    /// keeps, and for bytes `owed` to the store, those that are owed are below the bound.
    async fn room(&self, owed: bool) -> Answer<()> {
        let until = Instant::now() + ROOM_WAIT;
        loop {
            let progress = self.progress.notified();
            let mut progress = std::pin::pin!(progress);
            progress.as_mut().enable();
            let Some(status) = self.pressure(owed) else {
                return Ok(());
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(status);
            }
            let _ = tokio::time::timeout(left.min(DISK_LOOK), progress).await;
        }
    }

    /// Why the cache takes no more bytes now.
    fn pressure(&self, owed: bool) -> Option<Status> {
        if owed && self.state.lock().owed_bytes >= self.cache_max {
            return Some(Status::Jukebox);
        }
        if !self.disk_is_full(DISK_LOOK) {
            return None;
        }
        self.evict(&mut self.state.lock(), 0);
        if !self.disk_is_full(Duration::ZERO) {
            return None;
        }
        let since = self.disk.lock().full_since;
        Some(match since {
            Some(at) if at.elapsed() >= FULL_AFTER => Status::NoSpc,
            _ => Status::Jukebox,
        })
    }

    /// Whether the cache's disk has less free space than is kept, as a look of at most `age` ago
    /// saw it.
    fn disk_is_full(&self, age: Duration) -> bool {
        let mut disk = self.disk.lock();
        if disk.looked.is_some_and(|at| at.elapsed() < age) {
            return disk.full_since.is_some();
        }
        disk.looked = Some(Instant::now());
        let full = rustix::fs::statvfs(&self.cache).is_ok_and(|disk| {
            let kept = (disk.f_blocks * disk.f_frsize / 20).min(KEPT_FREE_MOST);
            disk.f_bavail * disk.f_frsize < self.keep_free.unwrap_or(kept)
        });
        if !full {
            disk.full_since = None;
        } else if disk.full_since.is_none() {
            tracing::warn!(session = %self.session, "the cache's disk is almost full: writes wait");
            disk.full_since = Some(Instant::now());
        }
        full
    }

    // ---- writes

    fn writable(&self) -> Answer<()> {
        if self.read_only {
            Err(Status::Rofs)
        } else {
            Ok(())
        }
    }

    /// Writes `data` at `offset` of file `id`; answers its attributes after.
    pub async fn write(&self, id: u64, offset: u64, data: &[u8]) -> Answer<Attributes> {
        self.writable()?;
        let end = offset.checked_add(data.len() as u64).ok_or(Status::FBig)?;
        if end > MAX_FILE_BYTES {
            return Err(Status::FBig);
        }
        self.room(true).await?;
        let _pinned = self.pinned(id).await?;
        let mut state = self.state.lock();
        let now = state.now();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if data.is_empty() {
            return Ok(node.attributes(id));
        }
        let blob = node.blob.ok_or(Status::Io)?;
        let file = fs::OpenOptions::new()
            .write(true)
            .open(self.blob_path(blob))
            .map_err(|e| io_status(&e))?;
        let written = file.write_all_at(data, offset);
        if written.is_err() {
            // Nothing of a write that failed shows once the file grows over its place.
            let _ = file.set_len(node.size);
        } else {
            node.change(now);
            node.size = node.size.max(end);
        }
        let held = (node.held + data.len() as u64).min(node.size);
        state.set_held(id, held);
        state.owe(id, Some(Instant::now()));
        self.save(&mut state)?;
        written.map_err(|e| io_status(&e))?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(node.attributes(id))
    }

    /// Sets attributes of `id`; a size other than the file's truncates or extends it. Where
    /// `guard` names a change time, it is still the node's.
    pub async fn set_attributes(
        &self,
        id: u64,
        set: SetAttributes,
        guard: Option<Time>,
    ) -> Answer<Attributes> {
        let changes = set != SetAttributes::default();
        if changes {
            self.writable()?;
        }
        let mut _pinned = None;
        if let Some(size) = set.size {
            if self.attributes(id)?.kind == Kind::Dir {
                return Err(Status::IsDir);
            }
            if size > MAX_FILE_BYTES {
                return Err(Status::FBig);
            }
            // A file truncated to nothing needs none of its bytes.
            if size > 0 {
                _pinned = Some(self.pinned(id).await?);
            }
        }
        let mut state = self.state.lock();
        let now = state.now();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if guard.is_some_and(|ctime| ctime != node.ctime) {
            return Err(Status::NotSync);
        }
        if let Some(size) = set.size
            && size != node.size
        {
            match node.blob {
                Some(blob) => {
                    let opened = fs::OpenOptions::new()
                        .write(true)
                        .open(self.blob_path(blob));
                    let cut = opened.and_then(|file| file.set_len(size));
                    cut.map_err(|e| io_status(&e))?;
                }
                None if size == 0 => self.hold_empty(&mut state, id, 0)?,
                None => return Err(Status::Io),
            }
            if let Some(node) = state.nodes.get_mut(&id) {
                node.change(now);
                node.size = size;
                let held = node.held.min(size);
                state.set_held(id, held);
            }
            state.owe(id, Some(Instant::now()));
        } else if changes {
            let mtime = node.mtime;
            node.change(now);
            node.mtime = mtime;
        }
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if let Some(mode) = set.mode {
            node.mode = mode & 0o7777;
        }
        node.uid = set.uid.unwrap_or(node.uid);
        node.gid = set.gid.unwrap_or(node.gid);
        for (set, at) in [(set.atime, &mut node.atime), (set.mtime, &mut node.mtime)] {
            match set {
                SetTime::Keep => {}
                SetTime::ServerNow => *at = now,
                SetTime::Client(time) => *at = time,
            }
        }
        if set.mode.is_some() || set.uid.is_some() || set.gid.is_some() {
            state.relog(id);
        }
        self.save(&mut state)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(node.attributes(id))
    }

    fn check_name(name: &str) -> Answer<()> {
        if name.len() > MAX_NAME {
            return Err(Status::NameTooLong);
        }
        if !valid_name(name) || !state::is_listable(name) {
            return Err(Status::Inval);
        }
        Ok(())
    }

    /// Whether the volume takes one more file or directory.
    fn check_count(state: &State) -> Answer<()> {
        if state.nodes.len() < MAX_NODES {
            Ok(())
        } else {
            Err(Status::NoSpc)
        }
    }

    /// Whether the store takes the key of `name` in `dir`.
    fn check_key(&self, state: &State, dir: u64, name: &str) -> Answer<()> {
        let path = state.path_of(dir).ok_or(Status::Stale)?;
        if self.store().takes(&format!("{path}/{name}/")) {
            Ok(())
        } else {
            Err(Status::NameTooLong)
        }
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
            let mut state = self.state.lock();
            let parent = state.nodes.get(&dir).ok_or(Status::Stale)?;
            if parent.kind != Kind::Dir {
                return Err(Status::NotDir);
            }
            match parent.children.get(name) {
                Some(id) => *id,
                None => return self.create_new(&mut state, dir, name, how, caller),
            }
        };
        let (kind, verifier) = {
            let state = self.state.lock();
            let node = state.nodes.get(&existing).ok_or(Status::Stale)?;
            (node.kind, node.verifier)
        };
        match how {
            CreateHow::Exclusive(want) if verifier == Some(want) => Ok(existing),
            CreateHow::Guarded(_) | CreateHow::Exclusive(_) => Err(Status::Exist),
            CreateHow::Unchecked(_) if kind == Kind::Dir => Err(Status::IsDir),
            CreateHow::Unchecked(set) => {
                if set.size.is_some() {
                    let only = SetAttributes {
                        size: set.size,
                        ..SetAttributes::default()
                    };
                    self.set_attributes(existing, only, None).await?;
                }
                Ok(existing)
            }
        }
    }

    fn create_new(
        &self,
        state: &mut State,
        dir: u64,
        name: &str,
        how: CreateHow,
        caller: Caller,
    ) -> Answer<u64> {
        Volume::check_count(state)?;
        self.check_key(state, dir, name)?;
        let now = state.now();
        let id = state.insert_new(dir, name, Kind::File, now);
        if let Err(status) = self.hold_empty(state, id, 0) {
            state.unlink(id);
            return Err(status);
        }
        if let Some(node) = state.nodes.get_mut(&id) {
            let mut set = SetAttributes::default();
            match how {
                CreateHow::Unchecked(given) | CreateHow::Guarded(given) => set = given,
                CreateHow::Exclusive(verifier) => node.verifier = Some(verifier),
            }
            node.apply_new(caller, &set);
        }
        state.take_key(id);
        state.touch_dir(dir, now);
        state.owe(id, Some(Instant::now()));
        self.save(state)?;
        Ok(id)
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
        Volume::check_count(&state)?;
        self.check_key(&state, dir, name)?;
        let now = state.now();
        let id = state.insert_new(dir, name, Kind::Dir, now);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.apply_new(caller, &set);
        }
        state.take_key(id);
        state.keep_if_emptied(id);
        state.touch_dir(dir, now);
        self.save(&mut state)?;
        Ok(id)
    }

    fn child(state: &State, dir: u64, name: &str) -> Answer<u64> {
        let dir = state.nodes.get(&dir).ok_or(Status::Stale)?;
        dir.children.get(name).copied().ok_or(Status::NoEnt)
    }

    /// Removes file `name` from `dir`.
    pub fn remove(&self, dir: u64, name: &str) -> Answer<()> {
        self.writable()?;
        let mut state = self.state.lock();
        let id = Volume::child(&state, dir, name)?;
        if state.nodes.get(&id).ok_or(Status::Stale)?.kind == Kind::Dir {
            return Err(Status::IsDir);
        }
        self.remove_node(&mut state, dir, id)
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
        let id = Volume::child(&state, dir, name)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        if !node.children.is_empty() {
            return Err(Status::NotEmpty);
        }
        self.remove_node(&mut state, dir, id)
    }

    fn remove_node(&self, state: &mut State, dir: u64, id: u64) -> Answer<()> {
        state.leave_key(id, None);
        state.unlink(id);
        let now = state.now();
        state.touch_dir(dir, now);
        state.keep_if_emptied(dir);
        self.save(state)
    }

    /// Renames `from_dir/from` to `to_dir/to`, replacing a file or an empty directory there.
    /// The store has no rename: every file under the name is uploaded again under its new key
    /// (fetched first where the cache lacks it), and then its old key is deleted.
    pub async fn rename(&self, from_dir: u64, from: &str, to_dir: u64, to: &str) -> Answer<()> {
        self.writable()?;
        Volume::check_name(to)?;
        if matches!(from, "." | "..") {
            return Err(Status::Inval);
        }
        // Every file that moves stays in the cache until it moved.
        let mut pins: HashMap<u64, Pinned<'_>> = HashMap::new();
        for _ in 0..3 {
            let lacking: Vec<u64> = {
                let state = self.state.lock();
                let id = Volume::child(&state, from_dir, from)?;
                let is_file = |id: &u64| state.nodes.get(id).is_some_and(|n| n.kind == Kind::File);
                let mut files = state.subtree(id);
                files.retain(|id| is_file(id) && !pins.contains_key(id));
                files
            };
            let fetched: Vec<(u64, Pinned<'_>)> = stream::iter(lacking)
                .map(|id| async move { self.pinned(id).await.map(|pinned| (id, pinned)) })
                .buffer_unordered(FETCHES_AT_ONCE)
                // One that went meanwhile does not move.
                .filter(|fetched| std::future::ready(!matches!(fetched, Err(Status::Stale))))
                .try_collect()
                .await?;
            pins.extend(fetched);
            if self.rename_cached(from_dir, from, to_dir, to)? {
                return Ok(());
            }
        }
        Err(Status::Jukebox)
    }

    /// The rename once every file under the name is cached; `false` where one came since.
    fn rename_cached(&self, from_dir: u64, from: &str, to_dir: u64, to: &str) -> Answer<bool> {
        let mut state = self.state.lock();
        let id = Volume::child(&state, from_dir, from)?;
        let target_dir = state.nodes.get(&to_dir).ok_or(Status::Stale)?;
        if target_dir.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        let replaced = target_dir.children.get(to).copied();
        let kind = state.nodes.get(&id).ok_or(Status::Stale)?.kind;
        if kind == Kind::Dir && state.is_within(to_dir, id) {
            return Err(Status::Inval);
        }
        if replaced == Some(id) {
            return Ok(true);
        }
        if let Some(target) = replaced.and_then(|id| state.nodes.get(&id)) {
            match (kind, target.kind) {
                (Kind::File, Kind::Dir) => return Err(Status::IsDir),
                (Kind::Dir, Kind::File) => return Err(Status::NotDir),
                (Kind::Dir, Kind::Dir) if !target.children.is_empty() => {
                    return Err(Status::NotEmpty);
                }
                _ => {}
            }
        }
        let moving = state.subtree(id);
        let lacks = |id: &u64| {
            let node = state.nodes.get(id);
            node.is_some_and(|node| node.kind == Kind::File && node.blob.is_none())
        };
        if moving.iter().any(lacks) {
            return Ok(false);
        }
        self.check_keys(&state, &moving, id, to_dir, to)?;
        if let Some(target) = replaced {
            state.leave_key(target, None);
            state.unlink(target);
        }
        // The old keys. A file its client removed while it holds it open goes from the store at
        // once: nothing is to outlive the client.
        let removed = to.starts_with(".nfs");
        let mut kept = Vec::new();
        for id in &moving {
            let key = state.key_of(*id).ok_or(Status::Stale)?;
            let node = state.nodes.get(id).ok_or(Status::Stale)?;
            let is_file = node.kind == Kind::File;
            if is_file || node.stored || state.markers.contains_key(&key) {
                kept.push((*id, is_file));
            }
            state.leave_key(*id, (is_file && !removed).then_some(*id));
        }
        let now = state.now();
        state.detach(id);
        state.attach(id, to_dir, to);
        if let Some(node) = state.nodes.get_mut(&id) {
            let mtime = node.mtime;
            node.change(now);
            node.mtime = mtime;
        }
        state.touch_dir(from_dir, now);
        if to_dir != from_dir {
            state.touch_dir(to_dir, now);
        }
        // The new keys.
        for (id, is_file) in kept {
            state.take_key(id);
            if is_file {
                // Moved, not written: no quiet spell to wait out.
                state.owe(id, None);
            } else if state.nodes.get(&id).is_some_and(|dir| !dir.stored)
                && let Some(marker) = state.key_of(id)
            {
                state.markers.insert(marker, Default::default());
            }
        }
        state.keep_if_emptied(from_dir);
        self.save(&mut state)?;
        Ok(true)
    }

    /// Whether the store takes the new key of everything that moves with `id`.
    fn check_keys(
        &self,
        state: &State,
        moving: &[u64],
        id: u64,
        to_dir: u64,
        to: &str,
    ) -> Answer<()> {
        self.check_key(state, to_dir, to)?;
        let length = |id: u64| {
            state
                .path_of(id)
                .map(|path| path.len())
                .ok_or(Status::Stale)
        };
        let old = length(id)?;
        let mut longest = 0;
        for id in moving {
            longest = longest.max(length(*id)? - old);
        }
        // The name at the new place, and what is below it.
        self.check_key(state, to_dir, &format!("{to}{}", "x".repeat(longest)))
    }

    /// The bytes the cache holds.
    pub fn cached_bytes(&self) -> u64 {
        self.state.lock().cached
    }

    /// The cache's directory.
    pub fn cache_dir(&self) -> &Path {
        &self.cache
    }
}

impl state::Node {
    fn apply_new(&mut self, caller: Caller, set: &SetAttributes) {
        self.uid = set.uid.unwrap_or(caller.uid);
        self.gid = set.gid.unwrap_or(caller.gid);
        if let Some(mode) = set.mode {
            self.mode = mode & 0o7777;
        }
        if let SetTime::Client(at) = set.atime {
            self.atime = at;
        }
        if let SetTime::Client(at) = set.mtime {
            self.mtime = at;
        }
    }
}

#[cfg(test)]
#[path = "volume.test.rs"]
mod tests;
