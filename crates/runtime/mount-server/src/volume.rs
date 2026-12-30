//! A session's volume: the namespace of its store's prefix, held in memory, and its cache.
//!
//! - **The namespace** is what the store lists: each key a file, each directory implied by the
//!   keys under it or kept by a marker (`dir/`). A directory is listed at its first use, and
//!   forgotten where memory is short. A node's ID is its file ID and its place in a listing; its
//!   handle has the session's cookie, the ID, and the directory that the node was found in first.
//!   A server that starts again for the session has the same cookie and gives each node the ID it
//!   had ([`crate::nodes`]), so a client's mount, its open files and its listings go on. The
//!   handles of another session, and those of before a crash of the host, are stale.
//! - **The cache** holds files by parts of 1 MiB. A read fetches the parts it lacks, and more
//!   ahead of a client that reads on and on; a write fetches a part that it changes a piece of,
//!   and no other. A file answers one version of its object: where another writer replaces that,
//!   the parts of the old one go. A write lands in the cache before the guest is answered
//!   (`FILE_SYNC`: the server holds it) and makes the file owed to the store; the write-back
//!   uploads an owed file once it has been quiet for [`WRITE_BACK_DELAY`] or owed for
//!   [`WRITE_BACK_LATEST`], and every owed file, delete and marker at the stop. Clean files leave
//!   the cache, least recently used first, past its bound; an owed one never does. While the owed
//!   files alone pass the bound, or the disk is almost full, a write waits, and the guest is told
//!   to ask again (`NFS3ERR_JUKEBOX`).
//! - **The journal** ([`crate::journal`]) names what the cache owes the store. A call whose
//!   entry cannot be written fails. A daemon that starts again adopts the cache by it; after a
//!   crash of the host, or where it is damaged, the cache is set aside and none of it is sent.
//!   So a write that was answered outlives the daemon at once, and the host once it is stored.
//! - **Other writers**: a write names the object it replaces, so it never lands over another
//!   writer's. The file that meets one keeps its bytes under a name of its own
//!   (`<name>.conflict-<session>`), and the other writer's object keeps the name.
//! - **A rename** changes the names alone, and the store follows: it has the file under its new
//!   key before the object under the old key, the one whole copy until then, is deleted or
//!   replaced. The store copies a large file itself.
//! - A file is never longer than the store takes ([`MAX_FILE_BYTES`]): a sparse one past that
//!   would hold up the write-back of every other file and never be stored.
//! - **The mode, the owner and the times** of a file are in its object's metadata
//!   ([`crate::stated`]), those of a directory in its marker's, and a symbolic link is an object
//!   whose metadata say so. They are read at a file's first use. A change of them alone has the
//!   store copy the object onto itself. An object that says none is `0666` and a directory
//!   `0777`, owned by root. Where a volume keeps none of it
//!   ([`VolumeSettings::keep_attributes`]) a change holds until the server ends, and no link is
//!   made.
//! - No hard link or device is made. A key that is no path (`a//b`, a name that is not UTF-8 or is
//!   longer than [`MAX_NAME`]) is not shown.

mod cached;
mod fetch;
mod forget;
mod listing;
mod look;
mod markers;
mod refresh;
mod room;
mod state;
mod write_back;

use std::fs;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snafu::{OptionExt, ResultExt};
use tokio::sync::{Notify, Semaphore};

use crate::error::{DamagedSnafu, FileSnafu, MountServerError, Result};
use crate::journal::{self, Entries, Entry, Found, Journal};
use crate::manifest::{remove_file, remove_tree, set_aside};
use crate::nodes::{self, Nodes, NodesLog};
use crate::stated::MODE_BITS;
use crate::store::{COPY_BYTES, MAX_FILE_BYTES, PART_BYTES, Store};
use cached::{Cached, Grid, Part};
use fetch::Need;
pub use forget::KEPT_NODES;
use listing::Want;
use refresh::Listed;
pub use state::{Before, valid_name};
use state::{Fields, Node, State};
pub use write_back::Flushed;

/// The root's node ID.
pub const ROOT: u64 = 1;

/// How long an owed file stays quiet before the write-back uploads it.
pub const WRITE_BACK_DELAY: Duration = Duration::from_secs(2);

/// The longest an owed file waits for its upload while it is written on and on.
pub const WRITE_BACK_LATEST: Duration = Duration::from_secs(60);

/// The cache's bound where the session names none.
pub const DEFAULT_CACHE_BYTES: u64 = 10 << 30;

/// The most files and directories of a volume that are in use at once, and the most entries of one
/// directory: they are in the memory of the one process that serves every tenant's.
pub const MAX_NODES: usize = 1_000_000;

/// The mode of a file the store holds, where the session names none.
pub const FILE_MODE: u32 = 0o666;

/// The mode of a directory the store holds.
pub const DIR_MODE: u32 = 0o777;

/// The mode of a symbolic link, which nobody checks.
pub const LINK_MODE: u32 = 0o777;

/// The longest name.
pub const MAX_NAME: usize = 255;

/// The longest target of a symbolic link: what Linux takes for a path.
pub const MAX_LINK: usize = 4_095;

/// The end of the name of the map beside a cache file.
const MAP: &str = ".parts";

/// The length of a handle: the session's cookie, the node ID, and the directory whose listing gave
/// the node that ID.
pub const HANDLE_BYTES: usize = 24;

/// An NFSv3 status other than `NFS3_OK`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Perm = 1,
    NoEnt = 2,
    Io = 5,
    Access = 13,
    Exist = 17,
    XDev = 18,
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
    /// A symbolic link. Its target is its content.
    Link,
}

/// A time as NFSv3 carries it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(deny_unknown_fields)]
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
    pub told: Told,
}

/// What of an entry's attributes is known before its object was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    All,
    /// Its kind and its size.
    Kind,
    Nothing,
}

/// The sizes in which a file's bytes go to the store and come from it, and a directory's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    /// What the cache fetches of a file at a time.
    pub part: u64,
    /// The part of an upload, and the largest file that goes up in one request.
    pub upload: u64,
    /// The part of an upload that the store copies.
    pub copy: u64,
    /// The pages of a directory's entries that a client which looks up a name waits for.
    pub names: usize,
    /// The most entries of one directory, and the most nodes of a volume that are in use at once.
    pub nodes: usize,
}

impl Default for Sizes {
    fn default() -> Self {
        Sizes {
            part: Grid::default().0,
            upload: PART_BYTES,
            copy: COPY_BYTES,
            names: listing::NAMES_PAGES,
            nodes: MAX_NODES,
        }
    }
}

impl Sizes {
    fn grid(&self) -> Grid {
        Grid(self.part)
    }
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
    /// The mode of a file whose object says none.
    pub file_mode: u32,
    /// Whether the objects of the store say the mode, the owner and the times of their files, and
    /// which are links.
    pub keep_attributes: bool,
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
    pub sizes: Sizes,
    /// The files and directories that stay in memory while no client asks for them.
    pub kept_nodes: usize,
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
            keep_attributes: true,
            keep_free_bytes: None,
            cookie: None,
            fsid: 0,
            session: String::new(),
            uploads: Arc::new(Semaphore::new(1)),
            sizes: Sizes::default(),
            kept_nodes: KEPT_NODES,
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

/// A session's volume; a clone is the same one.
#[derive(Clone, Debug)]
pub struct Volume(Arc<Shared>);

impl std::ops::Deref for Volume {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}

/// What the calls and the fetches of a volume share.
pub struct Shared {
    store: RwLock<Store>,
    cache: PathBuf,
    read_only: bool,
    exclusive: bool,
    /// A client asked something since the store was listed last.
    asked: AtomicBool,
    cache_max: u64,
    /// The head of every handle, and the verifier of writes and listings.
    cookie: u64,
    fsid: u64,
    session: String,
    /// What the metadata of every upload names this server by.
    mark: String,
    state: Mutex<State>,
    /// Both taken under the state's lock alone.
    journal: Mutex<Journal>,
    nodes: Mutex<NodesLog>,
    disk: Mutex<room::Disk>,
    flushing: tokio::sync::Mutex<()>,
    refreshing: tokio::sync::Mutex<()>,
    uploads: Arc<Semaphore>,
    /// The looks at objects in flight that no call waits for.
    looking: Semaphore,
    sizes: Sizes,
    kept_nodes: usize,
    /// Rung when the store took a change: a write that waits for room looks again.
    progress: Notify,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("cache", &self.cache)
            .field("read_only", &self.read_only)
            .finish_non_exhaustive()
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
    /// Opens the volume of `store`: takes over what the cache's journal says the store is owed (a
    /// daemon that restarted adopts it), and has the store list the first of it, which proves the
    /// endpoint, the bucket and the credential. At most two requests, whatever the store holds.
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
        let asked = Instant::now();
        let first = store.page("", false, None).await?;
        let is_whole = first.next.is_none();
        let page = if is_whole {
            first
        } else {
            store.page("", true, None).await?
        };
        let journal = journal::open(&settings.cache, &settings.boot);
        let nodes = nodes::open(&settings.cache, &settings.boot);
        let seed = unique(&settings.session);
        let mark = write_back::mark_of(&settings.session, unique(&settings.session));
        let keeps = (settings.keep_attributes, store.has_root());
        let grid = settings.sizes.grid();
        let mut state = State::new(settings.file_mode, keeps, grid, seed, kept);
        state.forget_at = settings.kept_nodes;
        let volume = Volume(Arc::new(Shared {
            store: RwLock::new(store),
            cache: settings.cache,
            read_only: settings.read_only,
            exclusive: settings.exclusive,
            asked: AtomicBool::new(false),
            cache_max: settings.cache_max_bytes.unwrap_or(DEFAULT_CACHE_BYTES),
            cookie: cookie.unwrap_or_else(|| unique(&settings.session)),
            fsid: settings.fsid,
            session: settings.session,
            mark,
            state: Mutex::new(state),
            journal: Mutex::new(journal),
            nodes: Mutex::new(nodes),
            disk: Mutex::new(room::Disk {
                keep_free: settings.keep_free_bytes,
                ..room::Disk::default()
            }),
            flushing: tokio::sync::Mutex::new(()),
            refreshing: tokio::sync::Mutex::new(()),
            uploads: settings.uploads,
            looking: Semaphore::new(look::LOOKS),
            sizes: settings.sizes,
            kept_nodes: settings.kept_nodes,
            progress: Notify::new(),
        }));
        {
            let mut state = volume.state.lock();
            for key in state.adopt(&entries, |entry| volume.find_blob(entry)) {
                tracing::error!(session = %volume.session, %key, "an owed file's cache file is gone");
            }
            state.unsaved.extend(entries.into_keys());
            volume.record(&mut state)?;
            // Cache files that no node names are an earlier server's.
            let nodes = state.nodes.values();
            let kept: std::collections::BTreeSet<String> = nodes
                .filter_map(|node| node.cached.as_ref().map(|cached| cached.id.to_string()))
                .collect();
            for entry in fs::read_dir(&blobs).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !kept.contains(name.trim_end_matches(MAP)) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let is_all = page.next.is_none();
        let listed = {
            let running = volume.begin();
            Listed::whole(ROOT, String::new(), running.turn, asked, page)
        };
        if is_all {
            volume.merge(listed.of(is_whole)).await?;
        } else {
            // Its entries are more than one page: the first use of it asks for the others.
            volume.state.lock().take_root(&listed);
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
        state.away = None;
        for node in state.nodes.values_mut() {
            node.retry = Default::default();
        }
        state
            .deletes
            .values_mut()
            .for_each(|doomed| doomed.retry = Default::default());
        state
            .markers
            .retries_mut()
            .for_each(|retry| *retry = Default::default());
    }

    fn blob_path(&self, blob: u64) -> PathBuf {
        self.cache.join("blobs").join(blob.to_string())
    }

    /// The map beside a cache file.
    fn map_path(&self, blob: u64) -> PathBuf {
        self.cache.join("blobs").join(format!("{blob}{MAP}"))
    }

    /// What the cache has of the upload `entry`.
    fn find_blob(&self, entry: &Entry) -> Option<state::Found> {
        let Entry::Upload { blob, from, .. } = entry else {
            return None;
        };
        let file = fs::metadata(self.blob_path(*blob)).ok();
        let written = file.as_ref().and_then(|file| file.modified().ok());
        let length = file.map(|file| file.len());
        // Without a cache file, no byte of it was needed yet.
        let size = length.or(from.as_ref().map(|from| from.limit))?;
        let mut cached = match from {
            None => Cached::new(*blob, self.sizes.grid(), size, Part::Own),
            Some(from) => {
                // One that has no map yet has no byte that a client was told of.
                let map = fs::read(self.map_path(*blob)).unwrap_or_default();
                Cached::read_map(*blob, self.sizes.grid(), size, from.limit, &map)
            }
        };
        cached.made = length.is_some();
        cached.mapped = cached.made && from.is_some() && self.map_path(*blob).exists();
        Some(state::Found {
            cached,
            size,
            written: written.map(Time::of),
        })
    }

    /// Writes what the journal and the log of the nodes do not say yet, then removes the cache
    /// files no node has. The call that changed it fails where that fails.
    fn record(&self, state: &mut State) -> Result<()> {
        if !state.unsaved.is_empty() {
            if !state.running.is_empty() {
                let turn = state.turn;
                let changed = state.unsaved.iter().cloned();
                state.touched.extend(changed.map(|key| (key, turn)));
            }
            self.write_maps(state)?;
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
            let _ = fs::remove_file(self.map_path(blob));
        }
        Ok(())
    }

    /// Writes the map of each owed file that lacks parts and has none yet: the journal names it
    /// next.
    fn write_maps(&self, state: &mut State) -> Result<()> {
        let unsaved = state.unsaved.iter().filter_map(|key| state.file_at(key));
        for id in unsaved.collect::<Vec<_>>() {
            let node = state.nodes.get_mut(&id).filter(|node| node.owed != 0);
            if let Some(cached) = node.and_then(|node| node.cached.as_mut())
                && cached.made
                && !cached.mapped
                && !cached.is_whole()
            {
                self.write_map(cached)?;
            }
        }
        Ok(())
    }

    /// Writes the map of `cached` anew: there is an old one or a new one at any time.
    fn write_map(&self, cached: &mut Cached) -> Result<()> {
        let path = self.map_path(cached.id);
        let new = path.with_extension("new");
        fs::write(&new, cached.map())
            .and_then(|()| fs::rename(&new, &path))
            .context(FileSnafu {
                what: "write",
                path,
            })?;
        cached.mapped = true;
        Ok(())
    }

    /// Has the map of `cached`, where it has one, say that the cache holds `parts`: their bytes
    /// are there by now.
    fn map_parts(&self, cached: &Cached, parts: Range<usize>) -> Result<()> {
        if !cached.mapped || parts.is_empty() {
            return Ok(());
        }
        let path = self.map_path(cached.id);
        let map = fs::OpenOptions::new().write(true).open(&path);
        map.and_then(|map| map.write_all_at(&vec![b'1'; parts.len()], parts.start as u64))
            .context(FileSnafu {
                what: "write",
                path,
            })
    }

    /// The cache file of `node`, to write: made where it is not there, as long as the file.
    fn blob_file(&self, node: &mut Node) -> Result<fs::File> {
        let cached = node.cached.as_mut().context(DamagedSnafu {
            what: "a file's cache",
            reason: "it has no place",
        })?;
        let path = self.blob_path(cached.id);
        let mut open = fs::OpenOptions::new();
        let open = open.write(true).create(!cached.made);
        let is_new = !cached.made;
        let file = open.open(&path).and_then(|file| {
            if is_new {
                file.set_len(node.size)?;
            }
            Ok(file)
        });
        let file = file.context(FileSnafu { what: "open", path })?;
        cached.made = true;
        // The journal said that the file has none.
        if is_new && node.owed != 0 && node.base.is_some() {
            self.write_map(cached)?;
        }
        Ok(file)
    }

    /// What a failure of the cache's files is to a client.
    fn answered<T>(&self, done: Result<T>) -> Answer<T> {
        done.map_err(|error| {
            tracing::error!(session = %self.session, error = %error.chain(), "the cache's files are not written");
            status_of(&error)
        })
    }

    fn save(&self, state: &mut State) -> Answer<()> {
        self.answered(self.record(state))
    }

    // ---- handles and attributes

    /// The handle of node `id`.
    pub fn handle(&self, id: u64) -> [u8; HANDLE_BYTES] {
        let home = self.state.lock().nodes.get(&id).map_or(0, |node| node.home);
        let mut handle = [0u8; HANDLE_BYTES];
        let numbers = [self.cookie, id, home];
        for (bytes, number) in handle.chunks_exact_mut(8).zip(numbers) {
            bytes.copy_from_slice(&number.to_be_bytes());
        }
        handle
    }

    /// Records that a client is given the handles of `ids`: the next server of the session finds
    /// each directory of them again.
    pub fn hand(&self, ids: impl IntoIterator<Item = u64>) {
        let mut state = self.state.lock();
        for id in ids {
            state.hand(id);
        }
        // Without the line a handle is stale after a restart, and good until then.
        let _ = self.save(&mut state);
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

    /// Whether the objects of the store say the mode, the owner and the times of their files.
    pub fn keeps_attributes(&self) -> bool {
        self.state.lock().keeps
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

    /// The attributes of `id`, where it is and this server knows them.
    pub fn attributes_if(&self, id: u64) -> Option<Attributes> {
        self.change_if(id).map(|(_, attributes)| attributes)
    }

    fn change_of(&self, id: u64) -> Answer<(Option<Before>, Attributes)> {
        let state = self.state.lock();
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok((node.before, node.attributes(id)))
    }

    /// The attributes of `id`, and what it was before its last change, where this server knows
    /// them. A client that knew it as that keeps what it cached of it over its own change.
    pub fn change_if(&self, id: u64) -> Option<(Option<Before>, Attributes)> {
        let state = self.state.lock();
        let node = state.nodes.get(&id).filter(|node| node.is_known())?;
        Some((node.before, node.attributes(id)))
    }

    /// Whether `id` is a file with bytes to read and to write.
    pub(crate) fn is_file(&self, id: u64) -> Answer<()> {
        match self.attributes(id)?.kind {
            Kind::File => Ok(()),
            Kind::Dir => Err(Status::IsDir),
            Kind::Link => Err(Status::Inval),
        }
    }

    /// The `ACCESS` bits of `wanted` that `caller`, who is in `groups` too, has on `id`.
    pub async fn access(
        &self,
        id: u64,
        caller: Caller,
        groups: &[u32],
        wanted: u32,
    ) -> Answer<u32> {
        const READ: u32 = 0x01;
        const LOOKUP: u32 = 0x02;
        const MODIFY: u32 = 0x04;
        const EXTEND: u32 = 0x08;
        const DELETE: u32 = 0x10;
        const EXECUTE: u32 = 0x20;
        let attributes = self.asked(id).await?;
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

    /// The node `name` in directory `dir`, as far as this server knows it.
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
    pub async fn read_dir(
        &self,
        dir: u64,
        cookie: u64,
        count: usize,
    ) -> Answer<(Vec<DirEntry>, bool)> {
        self.list(dir, Want::All).await?;
        let state = self.state.lock();
        let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
        if !node.is_listed() {
            // It was forgotten since.
            return Err(Status::Jukebox);
        }
        let entry = |cookie: u64, id: u64, name: &str| {
            let node = state.nodes.get(&id)?;
            Some(DirEntry {
                id,
                name: name.to_owned(),
                cookie,
                attributes: node.attributes(id),
                told: if node.is_known() {
                    Told::All
                } else if node.has_sure_kind() {
                    Told::Kind
                } else {
                    Told::Nothing
                },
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

    /// The target of link `id`.
    pub async fn read_link(&self, id: u64) -> Answer<Vec<u8>> {
        let attributes = self.asked(id).await?;
        if attributes.kind != Kind::Link {
            return Err(Status::Inval);
        }
        let read = self.reading(id, 0, MAX_LINK as u32).await?;
        let mut target = vec![0; read.length as usize];
        read.fill(&mut target)?;
        Ok(target)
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
        self.is_file(id)?;
        self.room(true).await?;
        let need = Need::Write { offset, end };
        let written = self.with(id, &need, |state| self.write_held(state, id, offset, data));
        written.await.map_err(|lack| lack.status)
    }

    /// The write, once the cache has the rest of the parts that it changes.
    fn write_held(
        &self,
        state: &mut State,
        id: u64,
        offset: u64,
        data: &[u8],
    ) -> Answer<Attributes> {
        let now = state.now();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if data.is_empty() {
            return Ok(node.attributes(id));
        }
        let file = self.answered(self.blob_file(node))?;
        let written = file.write_all_at(data, offset);
        let parts = self.sizes.grid().over(offset, data.len() as u64);
        if written.is_err() {
            // Nothing of a write that failed shows once the file grows over its place.
            let _ = file.set_len(node.size);
        } else {
            // The journal is not to give the file the time of before this write.
            let had_time = node.set.has(Fields::MTIME);
            node.change(now);
            node.size = node.size.max(offset + data.len() as u64);
            if had_time {
                let key = state.key_of(id);
                state.unsaved.extend(key);
            }
        }
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        let mut there = parts.clone();
        if let Some(cached) = &mut node.cached {
            if written.is_ok() {
                // The parts between the end of the file and the write are zeros.
                there.start = there.start.min(cached.count());
                cached.resize(node.size);
                cached.set(parts, Part::Own);
            } else {
                // A part that is still to come takes no harm.
                let held = parts
                    .clone()
                    .filter(|at| cached.part(*at) != Some(Part::Missing));
                for at in held.collect::<Vec<_>>() {
                    cached.set(at..at + 1, Part::Own);
                }
            }
        }
        state.add_held(id, data.len() as u64);
        state.owe(id, Some(Instant::now()));
        self.save(state)?;
        written.map_err(|e| io_status(&e))?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        if let Some(cached) = &node.cached {
            self.answered(self.map_parts(cached, there))?;
        }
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
        if let Some(size) = set.size {
            self.is_file(id)?;
            if size > MAX_FILE_BYTES {
                return Err(Status::FBig);
            }
        }
        self.look(id).await.map_err(|lack| lack.status)?;
        let mut state = self.state.lock();
        let now = state.now();
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        if guard.is_some_and(|ctime| ctime != node.ctime) {
            return Err(Status::NotSync);
        }
        if let Some(size) = set.size
            && size != node.size
        {
            self.resize(&mut state, id, size, now)?;
        } else if changes {
            node.restate(now);
        }
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        let mut fields = Fields::default();
        let numbers = [
            (
                set.mode.map(|mode| mode & MODE_BITS),
                &mut node.mode,
                Fields::MODE,
            ),
            (set.uid, &mut node.uid, Fields::UID),
            (set.gid, &mut node.gid, Fields::GID),
        ];
        for (new, at, field) in numbers {
            if let Some(new) = new.filter(|new| new != at) {
                *at = new;
                fields.add(field);
            }
        }
        let times = [
            (set.atime, &mut node.atime, Fields::ATIME),
            (set.mtime, &mut node.mtime, Fields::MTIME),
        ];
        for (new, at, field) in times {
            *at = match new {
                SetTime::Keep => continue,
                SetTime::ServerNow => now,
                SetTime::Client(time) => time,
            };
            fields.add(field);
        }
        if !fields.is_empty() {
            self.owe_stated(&mut state, id, fields);
        }
        self.save(&mut state)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        Ok(node.attributes(id))
    }

    /// Cuts file `id` to `size` bytes, or has it grow to them by zeros. It needs none of the bytes
    /// that the cache lacks.
    fn resize(&self, state: &mut State, id: u64, size: u64, now: Time) -> Answer<()> {
        state.place_in_cache(id);
        let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
        let file = self.answered(self.blob_file(node))?;
        file.set_len(size).map_err(|e| io_status(&e))?;
        node.change(now);
        node.size = size;
        if let Some(cached) = &mut node.cached {
            let count = cached.count();
            cached.resize(size);
            self.answered(self.map_parts(cached, count..cached.count().max(count)))?;
        }
        if let Some(base) = &mut node.base {
            base.limit = base.limit.min(size);
        }
        node.base = node.base.take().filter(|base| base.limit > 0);
        state.add_held(id, 0);
        state.owe(id, Some(Instant::now()));
        state.unsaved.extend(state.key_of(id));
        Ok(())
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
    fn check_count(&self, state: &State) -> Answer<()> {
        if state.nodes.len() < self.sizes.nodes {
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
        let known = self.know(dir, name).await?;
        let existing = {
            let mut state = self.state.lock();
            if !state.nodes.get(&dir).ok_or(Status::Stale)?.is_dir() {
                return Err(Status::NotDir);
            }
            match Volume::child_since(&state, dir, name, known)? {
                Some(id) => id,
                None => {
                    let mut set = SetAttributes::default();
                    let mut verifier = None;
                    match how {
                        CreateHow::Unchecked(given) | CreateHow::Guarded(given) => set = given,
                        CreateHow::Exclusive(given) => verifier = Some(given),
                    }
                    let id = self.make(&mut state, dir, name, None, (caller, &set))?;
                    if let Some(node) = state.nodes.get_mut(&id) {
                        node.verifier = verifier;
                    }
                    return Ok(id);
                }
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
            CreateHow::Unchecked(_) if kind == Kind::Link => Err(Status::Exist),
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

    /// Makes symbolic link `name` in `dir`, to `target`.
    pub async fn symlink(
        &self,
        dir: u64,
        name: &str,
        target: &[u8],
        set: SetAttributes,
        caller: Caller,
    ) -> Answer<u64> {
        self.writable()?;
        Volume::check_name(name)?;
        if target.len() > MAX_LINK {
            return Err(Status::NameTooLong);
        }
        if target.is_empty() {
            return Err(Status::Inval);
        }
        if !self.keeps_attributes() {
            return Err(Status::Perm);
        }
        let known = self.know(dir, name).await?;
        let mut state = self.state.lock();
        if !state.nodes.get(&dir).ok_or(Status::Stale)?.is_dir() {
            return Err(Status::NotDir);
        }
        if Volume::child_since(&state, dir, name, known)?.is_some() {
            return Err(Status::Exist);
        }
        self.make(&mut state, dir, name, Some(target), (caller, &set))
    }

    /// Makes an empty file `name` in `dir`, or a link to `target`.
    fn make(
        &self,
        state: &mut State,
        dir: u64,
        name: &str,
        target: Option<&[u8]>,
        (caller, set): (Caller, &SetAttributes),
    ) -> Answer<u64> {
        self.check_count(state)?;
        self.check_key(state, dir, name)?;
        let now = state.now();
        let kind = if target.is_some() {
            Kind::Link
        } else {
            Kind::File
        };
        let target = target.unwrap_or_default();
        let id = state.insert_new(dir, name, kind, now);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.size = target.len() as u64;
            node.apply_new(caller, set);
        }
        state.place_in_cache(id);
        let made = state.nodes.get_mut(&id).map(|node| {
            let file = self.blob_file(node)?;
            file.write_all_at(target, 0).context(FileSnafu {
                what: "write",
                path: &self.cache,
            })
        });
        if let Some(Err(error)) = made {
            state.unlink(id);
            return self.answered(Err(error));
        }
        state.set_held(id, target.len() as u64);
        state.take_key(id);
        state.touch_dir(dir, now);
        state.owe(id, Some(Instant::now()));
        self.save(state)?;
        Ok(id)
    }

    /// Makes directory `name` in `dir`.
    pub async fn mkdir(
        &self,
        dir: u64,
        name: &str,
        set: SetAttributes,
        caller: Caller,
    ) -> Answer<u64> {
        self.writable()?;
        Volume::check_name(name)?;
        let known = self.know(dir, name).await?;
        let mut state = self.state.lock();
        if !state.nodes.get(&dir).ok_or(Status::Stale)?.is_dir() {
            return Err(Status::NotDir);
        }
        if Volume::child_since(&state, dir, name, known)?.is_some() {
            return Err(Status::Exist);
        }
        self.check_count(&state)?;
        self.check_key(&state, dir, name)?;
        let now = state.now();
        let id = state.insert_new(dir, name, Kind::Dir, now);
        let turn = state.turn;
        state.set_listed(id, Some((Instant::now(), turn)));
        if let Some(node) = state.nodes.get_mut(&id) {
            node.apply_new(caller, &set);
        }
        // Whatever marker the store has there says nothing of this directory.
        state.mark(id);
        state.touch_dir(dir, now);
        self.save(&mut state)?;
        Ok(id)
    }

    /// Has this server know whether `id`, where it is a directory, is empty.
    async fn know_empty(&self, id: u64) -> Answer<()> {
        match self.list(id, Want::All).await {
            Ok(_) | Err(Status::NotDir) => Ok(()),
            Err(status) => Err(status),
        }
    }

    /// The node `name` in `dir`, which was there before the call waited for the store. Where it is
    /// not any more it was removed or only forgotten: the client asks again, and is told which.
    fn child(state: &State, dir: u64, name: &str) -> Answer<u64> {
        let dir = state.nodes.get(&dir).ok_or(Status::Stale)?;
        dir.children.get(name).copied().ok_or(Status::Jukebox)
    }

    /// The node `name` in `dir`, or none, for a call that takes the name where it is free:
    /// `known` is what [`Volume::know`] said of it. A name that was only forgotten since is not
    /// free ([`Volume::child`]).
    fn child_since(state: &State, dir: u64, name: &str, known: Option<u64>) -> Answer<Option<u64>> {
        if known.is_some() {
            return Volume::child(state, dir, name).map(Some);
        }
        let dir = state.nodes.get(&dir).ok_or(Status::Stale)?;
        Ok(dir.children.get(name).copied())
    }

    /// Removes file `name` from `dir`.
    pub async fn remove(&self, dir: u64, name: &str) -> Answer<()> {
        self.writable()?;
        self.know(dir, name).await?.ok_or(Status::NoEnt)?;
        self.know_last(dir).await?;
        let mut state = self.state.lock();
        let id = Volume::child(&state, dir, name)?;
        if state.nodes.get(&id).ok_or(Status::Stale)?.is_dir() {
            return Err(Status::IsDir);
        }
        self.remove_node(&mut state, dir, id)
    }

    /// Removes empty directory `name` from `dir`.
    pub async fn rmdir(&self, dir: u64, name: &str) -> Answer<()> {
        self.writable()?;
        if name == "." {
            return Err(Status::Inval);
        }
        if name == ".." {
            return Err(Status::NotEmpty);
        }
        let id = self.know(dir, name).await?.ok_or(Status::NoEnt)?;
        self.know_empty(id).await?;
        self.know_last(dir).await?;
        let mut state = self.state.lock();
        let id = Volume::child(&state, dir, name)?;
        let node = state.nodes.get(&id).ok_or(Status::Stale)?;
        if node.kind != Kind::Dir {
            return Err(Status::NotDir);
        }
        if !node.children.is_empty() {
            return Err(Status::NotEmpty);
        }
        if !node.is_listed() {
            // It was forgotten since.
            return Err(Status::Jukebox);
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

    /// Renames `from_dir/from` to `to_dir/to`, replacing a file or an empty directory there. It
    /// moves names alone: the store has no rename, and the write-back has it copy each file.
    pub async fn rename(&self, from_dir: u64, from: &str, to_dir: u64, to: &str) -> Answer<()> {
        self.writable()?;
        Volume::check_name(to)?;
        if matches!(from, "." | "..") {
            return Err(Status::Inval);
        }
        let id = self.know(from_dir, from).await?.ok_or(Status::NoEnt)?;
        let known = self.know(to_dir, to).await?;
        if self.attributes(id)?.kind == Kind::Dir {
            if let Some(replaced) = known.filter(|known| *known != id) {
                self.know_empty(replaced).await?;
            }
            self.list_below(id).await?;
        }
        self.know_last(from_dir).await?;
        let mut state = self.state.lock();
        let id = Volume::child(&state, from_dir, from)?;
        if !state.nodes.get(&to_dir).ok_or(Status::Stale)?.is_dir() {
            return Err(Status::NotDir);
        }
        // What is there may be none that this can replace.
        let replaced = Volume::child_since(&state, to_dir, to, known)?;
        let is_dir = state.nodes.get(&id).ok_or(Status::Stale)?.is_dir();
        if is_dir && state.is_within(to_dir, id) {
            return Err(Status::Inval);
        }
        if replaced == Some(id) {
            return Ok(());
        }
        if let Some(target) = replaced.and_then(|id| state.nodes.get(&id)) {
            match (is_dir, target.is_dir()) {
                (false, true) => return Err(Status::IsDir),
                (true, false) => return Err(Status::NotDir),
                (true, true) if !target.children.is_empty() => return Err(Status::NotEmpty),
                // It was forgotten since.
                (true, true) if !target.is_listed() => return Err(Status::Jukebox),
                _ => {}
            }
        }
        let list = state.nodes.get(&id).and_then(|node| node.list.as_ref());
        if list.is_some_and(|list| list.unlisted != 0) {
            // Something of it was forgotten since.
            return Err(Status::Jukebox);
        }
        let moving = state.subtree(id);
        self.check_keys(&state, &moving, id, to_dir, to)?;
        if let Some(target) = replaced {
            state.leave_key(target, None);
            state.unlink(target);
        }
        // The old keys. A file its client removed while it holds it open goes from the store at
        // once where the cache has all of it: nothing is to outlive the client.
        let removed = state::is_held_open(to);
        let mut kept = Vec::new();
        for id in &moving {
            let key = state.key_of(*id).ok_or(Status::Stale)?;
            let node = state.nodes.get(id).ok_or(Status::Stale)?;
            let is_file = !node.is_dir();
            if is_file || node.stored || state.markers.contains_key(&key) {
                kept.push((*id, is_file));
            }
            let is_whole = node.cached.as_ref().is_some_and(Cached::is_whole);
            if is_file && removed && is_whole {
                state.leave_key(*id, None);
                if let Some(node) = state.nodes.get_mut(id) {
                    node.base = None;
                }
            } else {
                state.leave_key(*id, is_file.then_some(*id));
            }
        }
        let now = state.now();
        state.detach(id);
        state.attach(id, to_dir, to);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.restate(now);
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
            } else {
                state.mark(id);
            }
        }
        state.keep_if_emptied(from_dir);
        self.save(&mut state)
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
        if let Some(mode) = set.mode.filter(|_| self.kind != Kind::Link) {
            self.mode = mode & MODE_BITS;
        }
        if let SetTime::Client(at) = set.atime {
            self.atime = at;
            self.set.add(Fields::ATIME);
        }
        if let SetTime::Client(at) = set.mtime {
            self.mtime = at;
            self.set.add(Fields::MTIME);
        }
    }
}

#[cfg(test)]
#[path = "volume.test.rs"]
mod tests;
