//! The daemon: one process under the node's mount server directory serves every live mount of
//! the node, each session as an NFS server on a loopback port of its own.
//!
//! - **Start**: the daemon holds `daemon.lock` (a second daemon of the directory refuses to
//!   start), writes its manifest, and answers on `control.sock` (mode 0600 in a 0700 directory;
//!   on Linux a peer of another uid is refused). It knows each session a manifest names as
//!   stopped: a session's cache and journal outlive a daemon that died.
//! - **A session's start** opens its volume (adopting the cache's journal where one is owed),
//!   binds its port (the manifest's port again where it is free), then **writes the session's
//!   manifest: the commit point**. A daemon that dies before it answers leaves the manifest, and
//!   a node asking the status finds the server running or, after a restart, stopped.
//! - **A session's stop** closes the port and every connection, so no write lands after it,
//!   then sends the store everything owed. Only then are the manifest and the cache removed: a
//!   stop whose upload fails keeps the volume, and the credential, in memory for the next stop,
//!   and a daemon that dies first leaves the journal for the next start of the session.
//! - **Shutdown** stops serving and sends what is owed, keeping each manifest.
//! - **After a crash of the host** no cache is trusted ([`crate::journal`]): the daemon's start
//!   sets aside each one that owed its store something, where an operator finds it, and forgets
//!   its session.

use std::collections::{BTreeSet, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::error::{ConflictSnafu, FileSnafu, IoSnafu, MountServerError, Result};
use crate::journal::{self, Found};
use crate::manifest::{
    DaemonManifest, LOST_KEPT, Layout, SessionManifest, process_start_time, read_json, remove_file,
    remove_tree, set_aside, set_mode, sweep_lost, write_json,
};
use crate::nfs::DataPlaces;
use crate::protocol::{
    Fault, MAX_LINE_BYTES, Owing, PROTOCOL_VERSION, Request, Response, Secret, SessionName,
    SessionState, StartSession, encode, scrub,
};
use crate::replay::Replays;
use crate::rpc::RecordReader;
use crate::store::Store;
use crate::volume::{FILE_MODE, Inherited, Volume, VolumeSettings};

/// How often a server's write-back looks for quiet owed files.
pub const WRITE_BACK_TICK: Duration = Duration::from_secs(1);

/// How often a server that is asked something lists its store again for what other writers
/// changed: within it, and the guest's attribute cache (at most 60 s on a cached mount), a
/// change of another node shows.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30);

/// The most calls one NFS connection has in flight. Most of them wait: a read of a file that is
/// not cached waits for its fetch, and what asks for a name or an attribute goes past it.
pub const CALLS_PER_CONNECTION: usize = 256;

/// The most calls of one NFS connection whose data is in memory, 1 MiB each.
pub const DATA_CALLS_PER_CONNECTION: usize = 16;

/// The largest call record that carries no data.
const SMALL_CALL_BYTES: usize = 64 << 10;

/// The uploads the daemon has in flight for all its sessions.
pub const UPLOADS_AT_ONCE: usize = 16;

/// How long a daemon that serves no session waits for the next one. Then it ends: the next start
/// runs the server its node has by then.
const IDLE_END: Duration = Duration::from_secs(600);

/// How often the daemon looks at its log and whether it is still of use.
const LOOK_EVERY: Duration = Duration::from_secs(60);

/// The most bytes of the daemon's log before it begins again; the one before it is kept.
const LOG_MAX_BYTES: u64 = 16 << 20;

/// How long a stop waits for its connections to end.
pub const DRAIN_BOUND: Duration = Duration::from_secs(5);

struct Server {
    manifest: SessionManifest,
    volume: Arc<Volume>,
    replays: Replays,
    credential: Mutex<Option<Secret>>,
    stop: CancellationToken,
    tasks: TaskTracker,
    /// Whether the port still serves; a stop whose upload failed holds the volume unserved.
    serving: Mutex<bool>,
    /// The operations of the starts it answered, one but for a start that was sent again: the
    /// stops of these alone end it.
    starts: Mutex<BTreeSet<String>>,
}

/// The daemon's state.
pub struct Daemon {
    layout: Layout,
    servers: Mutex<HashMap<SessionName, Arc<Server>>>,
    locks: Mutex<HashMap<SessionName, Arc<tokio::sync::Mutex<()>>>>,
    start_time: u64,
    /// The host's boot: a cache of another one is not trusted.
    boot: String,
    uploads: Arc<Semaphore>,
    /// The calls at work, and when the last one that serves a session came or ended.
    calls: Mutex<(usize, Instant)>,
    _lock: std::fs::File,
}

impl std::fmt::Debug for Daemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Daemon")
            .field("dir", &self.layout.dir())
            .finish_non_exhaustive()
    }
}

fn cookie_of(session: &SessionName) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let digest = Sha256::new()
        .chain_update(session.as_str())
        .chain_update(std::process::id().to_be_bytes())
        .chain_update(now.to_be_bytes())
        .finalize();
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(head)
}

fn fsid_of(session: &SessionName) -> u64 {
    let digest = Sha256::digest(session.as_str().as_bytes());
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(head)
}

impl Daemon {
    /// Takes the directory: its lock, its manifest. A directory another daemon holds refuses.
    pub fn open(dir: &Path) -> Result<Daemon> {
        let layout = Layout::new(dir);
        layout.make()?;
        let path = layout.lock();
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .context(FileSnafu {
                what: "open",
                path: &path,
            })?;
        if rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive).is_err() {
            return ConflictSnafu {
                what: format!("the mount server directory {}", dir.display()),
                reason: "another daemon serves it",
            }
            .fail();
        }
        let start_time = process_start_time(std::process::id());
        write_json(
            &layout.daemon(),
            &DaemonManifest {
                pid: std::process::id(),
                start_time,
                version: PROTOCOL_VERSION,
            },
        )?;
        let daemon = Daemon {
            layout,
            servers: Mutex::new(HashMap::new()),
            locks: Mutex::new(HashMap::new()),
            start_time,
            boot: journal::boot_id(),
            uploads: Arc::new(Semaphore::new(UPLOADS_AT_ONCE)),
            calls: Mutex::new((0, Instant::now())),
            _lock: lock,
        };
        daemon.sweep()?;
        Ok(daemon)
    }

    /// Clears away what no start will take up: each cache whose journal cannot be trusted, or
    /// that no manifest names.
    fn sweep(&self) -> Result<()> {
        sweep_lost(&self.layout.lost(), LOST_KEPT);
        let caches = self.layout.dir().join("cache");
        for entry in std::fs::read_dir(&caches).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let session = SessionName::parse(&name).ok();
            let named = session
                .as_ref()
                .is_some_and(|session| self.layout.session(session).exists());
            let owes = match journal::read(&entry.path(), &self.boot)? {
                Found::Owes(_) if named => continue,
                Found::Owes(entries) => !entries.is_empty(),
                Found::Distrusted(_) => true,
            };
            if owes {
                let to = set_aside(&entry.path(), &self.layout.lost())?;
                tracing::error!(session = %name, to = %to.display(), "a cache that no server can take up is set aside: what it owed its store is not sent");
            } else {
                remove_tree(&entry.path())?;
            }
            if let Some(session) = session {
                remove_file(&self.layout.session(&session))?;
            }
        }
        Ok(())
    }

    /// The directory's layout.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Serves the control socket until `shutdown` or until no session needed it for
    /// [`IDLE_END`], then stops serving every session and sends the store what each owes.
    pub async fn serve(self: Arc<Self>, shutdown: CancellationToken) -> Result<()> {
        let socket = self.layout.socket();
        remove_file(&socket)?;
        let listener = UnixListener::bind(&socket).context(FileSnafu {
            what: "listen on",
            path: &socket,
        })?;
        set_mode(&socket, 0o600)?;
        tracing::info!(dir = %self.layout.dir().display(), "the mount server serves");
        let mut look = tokio::time::interval(LOOK_EVERY);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = look.tick() => {
                    let log = self.layout.log();
                    tokio::task::spawn_blocking(move || {
                        if let Err(error) = begin_log_again(&log, LOG_MAX_BYTES) {
                            tracing::warn!(%error, "the mount server's log is not begun again");
                        }
                    });
                    if self.is_idle(IDLE_END) {
                        tracing::info!("the mount server serves no session and ends");
                        // Whoever connects from now on finds nobody and starts the next one.
                        drop(listener);
                        remove_file(&socket)?;
                        break;
                    }
                }
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    if !peer_is_ours(&stream) {
                        tracing::warn!("a control connection of another account is refused");
                        continue;
                    }
                    let daemon = Arc::clone(&self);
                    tokio::spawn(async move { daemon.control(stream).await });
                }
            }
        }
        self.shut_down().await;
        Ok(())
    }

    /// Whether no session was served and nobody asked for one for `bound`.
    fn is_idle(&self, bound: Duration) -> bool {
        let (at_work, last) = *self.calls.lock();
        at_work == 0 && last.elapsed() >= bound && self.servers.lock().is_empty()
    }

    async fn shut_down(&self) {
        let servers: Vec<Arc<Server>> = self.servers.lock().values().cloned().collect();
        let ends = servers.iter().map(|server| async move {
            server.stop.cancel();
            server.tasks.close();
            let _ = tokio::time::timeout(DRAIN_BOUND, server.tasks.wait()).await;
            let flushed = server.volume.flush(true).await;
            if flushed.owed > 0 {
                tracing::error!(session = %server.manifest.session, owed = flushed.owed, "a session still owes the store at shutdown; its journal keeps it");
            }
        });
        futures_util::future::join_all(ends).await;
    }

    async fn control(&self, stream: UnixStream) {
        let (read, mut write) = stream.into_split();
        let mut reader = BufReader::new(read);
        loop {
            let mut line = Vec::new();
            let limit = u64::try_from(MAX_LINE_BYTES).unwrap_or(u64::MAX);
            match (&mut reader).take(limit).read_until(b'\n', &mut line).await {
                Ok(0) | Err(_) => return,
                Ok(_) if line.last() != Some(&b'\n') => return,
                Ok(_) => {}
            }
            let response = match serde_json::from_slice::<Request>(&line) {
                Ok(request) => self.answer(request).await,
                Err(error) => Response::Error {
                    message: format!("a request that does not parse: {error}"),
                    fault: Fault::Host,
                },
            };
            let Ok(bytes) = encode(&response) else { return };
            if write.write_all(&bytes).await.is_err() {
                return;
            }
        }
    }

    /// Answers one request.
    pub async fn answer(&self, request: Request) -> Response {
        // To ask what is owed is no use of the daemon: its node asks that for as long as it runs.
        if request == Request::Stats {
            let servers: Vec<Arc<Server>> = self.servers.lock().values().cloned().collect();
            let owing = servers.iter().map(|server| server.volume.owing());
            return Response::Stats(owing.fold(Owing::default(), Owing::and));
        }
        let _at_work = AtWork::begin(&self.calls);
        self.serve_call(request).await
    }

    async fn serve_call(&self, request: Request) -> Response {
        match request {
            Request::Stats => Response::Stats(Owing::default()),
            Request::Hello => Response::Hello {
                pid: std::process::id(),
                start_time: self.start_time,
                version: PROTOCOL_VERSION,
            },
            Request::Status { session } => Response::Status(self.status(&session)),
            Request::Start(start) => {
                let lock = self.lock_of(&start.session);
                let _held = lock.lock().await;
                let credential = start.credential.clone();
                let session = start.session.clone();
                match self.start(start).await {
                    Ok((port, inherited)) => Response::Started {
                        port,
                        adopted: inherited.adopted,
                        set_aside: inherited.set_aside.is_some(),
                    },
                    Err(error) => {
                        let message = scrub(&error.chain(), credential.as_ref());
                        tracing::warn!(%session, fault = ?error.fault(), %message, "a live mount server does not start");
                        Response::Error {
                            message,
                            fault: error.fault(),
                        }
                    }
                }
            }
            Request::Flush { session } => Response::Flushed {
                owed: self.flush(&session).await,
            },
            Request::Stop { session, operation } => {
                let lock = self.lock_of(&session);
                let stopped = {
                    let _held = lock.lock().await;
                    self.stop(&session, &operation).await
                };
                drop(lock);
                // The locks of the sessions that nobody works on are not kept.
                self.locks
                    .lock()
                    .retain(|_, lock| Arc::strong_count(lock) > 1);
                stopped
            }
        }
    }

    fn lock_of(&self, session: &SessionName) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(
            self.locks
                .lock()
                .entry(session.clone())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    fn status(&self, session: &SessionName) -> SessionState {
        // Looked at first: a start that ends in between has its server in the map by then.
        let changing = {
            let locks = self.locks.lock();
            locks
                .get(session)
                .is_some_and(|lock| lock.try_lock().is_err())
        };
        if changing && !self.servers.lock().contains_key(session) {
            return SessionState::Changing;
        }
        self.settled_status(session)
    }

    /// Where a session stands, a start or a stop at work on it left out.
    fn settled_status(&self, session: &SessionName) -> SessionState {
        if let Some(server) = self.servers.lock().get(session).cloned() {
            return if *server.serving.lock() {
                SessionState::Running {
                    port: server.manifest.port,
                }
            } else {
                SessionState::Stopped {
                    pending: server.volume.owed(),
                }
            };
        }
        match read_json::<SessionManifest>(&self.layout.session(session)) {
            Ok(Some(_)) => SessionState::Stopped {
                // One that does not read owes what no one can tell.
                pending: match journal::read(&self.layout.cache(session), &self.boot) {
                    Ok(Found::Owes(entries)) => entries.len() as u64,
                    Ok(Found::Distrusted(_)) | Err(_) => 1,
                },
            },
            _ => SessionState::Absent,
        }
    }

    async fn start(&self, start: StartSession) -> Result<(u16, Inherited)> {
        let existing = self.servers.lock().get(&start.session).cloned();
        if let Some(server) = existing {
            let same = server.manifest.store == start.store
                && server.manifest.read_only == start.read_only;
            if !same {
                return ConflictSnafu {
                    what: format!("session {}", start.session),
                    reason: "it serves another store",
                }
                .fail();
            }
            // The credential may be another than the server began with: that one may have ended.
            let store = Store::open(&start.store, start.credential.as_ref())?;
            server.volume.replace_store(store);
            server.credential.lock().clone_from(&start.credential);
            if *server.serving.lock() {
                server.starts.lock().insert(start.operation);
                return Ok((server.manifest.port, Inherited::default()));
            }
            // A stop that failed held it: it serves again.
            self.servers.lock().remove(&start.session);
            let (port, _) = self
                .launch(&start, Arc::clone(&server.volume), server.manifest.port)
                .await?;
            let adopted = Inherited {
                adopted: true,
                set_aside: None,
            };
            return Ok((port, adopted));
        }
        let hint = read_json::<SessionManifest>(&self.layout.session(&start.session))
            .ok()
            .flatten()
            .filter(|manifest| manifest.store == start.store)
            .map_or(0, |manifest| manifest.port);
        let store = Store::open(&start.store, start.credential.as_ref())?;
        let (volume, inherited) = Volume::open(
            store,
            VolumeSettings {
                boot: self.boot.clone(),
                read_only: start.read_only,
                exclusive: start.exclusive,
                cache_max_bytes: start.cache_max_bytes,
                file_mode: start.file_mode.unwrap_or(FILE_MODE),
                cookie: cookie_of(&start.session),
                fsid: fsid_of(&start.session),
                session: start.session.to_string(),
                uploads: Arc::clone(&self.uploads),
                ..VolumeSettings::new(self.layout.cache(&start.session), self.layout.lost())
            },
        )
        .await?;
        let (port, _) = self.launch(&start, Arc::new(volume), hint).await?;
        Ok((port, inherited))
    }

    async fn launch(
        &self,
        start: &StartSession,
        volume: Arc<Volume>,
        hint: u16,
    ) -> Result<(u16, Arc<Server>)> {
        let listener = match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, hint))).await
        {
            Ok(listener) => listener,
            Err(_) if hint != 0 => TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                .await
                .context(IoSnafu {
                    what: "listen on a loopback port",
                })?,
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "listen on a loopback port",
                });
            }
        };
        let port = listener
            .local_addr()
            .context(IoSnafu {
                what: "read the server's port",
            })?
            .port();
        let manifest = SessionManifest {
            session: start.session.clone(),
            port,
            store: start.store.clone(),
            read_only: start.read_only,
            cache_max_bytes: start.cache_max_bytes,
        };
        // The commit point: from here the session is the daemon's.
        write_json(&self.layout.session(&start.session), &manifest)?;
        let server = Arc::new(Server {
            manifest,
            volume,
            replays: Replays::default(),
            credential: Mutex::new(start.credential.clone()),
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
            serving: Mutex::new(true),
            starts: Mutex::new(BTreeSet::from([start.operation.clone()])),
        });
        self.servers
            .lock()
            .insert(start.session.clone(), Arc::clone(&server));
        let serving = Arc::clone(&server);
        server.tasks.spawn(accept_loop(serving, listener));
        let flushing = Arc::clone(&server);
        tokio::spawn(write_back(flushing));
        tokio::spawn(refresh(Arc::clone(&server)));
        tracing::info!(session = %start.session, port, "a live mount server serves");
        Ok((port, server))
    }

    /// Has the session's server send the store everything it holds; answers what it still owes. A
    /// session without a server owes what its cache says.
    async fn flush(&self, session: &SessionName) -> u64 {
        let server = self.servers.lock().get(session).cloned();
        match server {
            Some(server) => server.volume.flush(true).await.owed,
            None => match self.settled_status(session) {
                SessionState::Stopped { pending } => pending,
                SessionState::Running { .. } | SessionState::Changing | SessionState::Absent => 0,
            },
        }
    }

    async fn stop(&self, session: &SessionName, operation: &str) -> Response {
        let server = self.servers.lock().get(session).cloned();
        let Some(server) = server else {
            let manifest = read_json::<SessionManifest>(&self.layout.session(session))
                .ok()
                .flatten();
            let nothing = Response::Stopped {
                uploaded: 0,
                conflicts: 0,
            };
            if manifest.is_none() {
                return nothing;
            }
            let cache = self.layout.cache(session);
            let ended = journal::read(&cache, &self.boot).and_then(|found| {
                match found {
                    Found::Owes(entries) if !entries.is_empty() => {
                        return Ok(Response::Owes {
                            changes: entries.len() as u64,
                        });
                    }
                    Found::Owes(_) => {}
                    Found::Distrusted(why) => {
                        let to = set_aside(&cache, &self.layout.lost())?;
                        tracing::error!(%session, %why, to = %to.display(), "a cache's journal cannot be trusted: the cache is set aside, and what it owed the store is not sent");
                    }
                }
                self.forget(session)?;
                Ok(nothing)
            });
            return ended.unwrap_or_else(|error| failure(session, &error));
        };
        if !server.starts.lock().contains(operation) {
            return Response::Error {
                message: format!(
                    "session {session} serves a later start than the one of operation {operation}"
                ),
                fault: Fault::Host,
            };
        }
        *server.serving.lock() = false;
        server.stop.cancel();
        server.tasks.close();
        if tokio::time::timeout(DRAIN_BOUND, server.tasks.wait())
            .await
            .is_err()
        {
            tracing::warn!(%session, "a connection outlived the stop's bound");
        }
        let flushed = server.volume.flush(true).await;
        if flushed.owed > 0 {
            return Response::Error {
                message: scrub(
                    &format!(
                        "session {session} still owes the store {} changes; a stop again sends them",
                        flushed.owed
                    ),
                    server.credential.lock().as_ref(),
                ),
                fault: if flushed.refused {
                    Fault::Request
                } else {
                    Fault::Host
                },
            };
        }
        self.servers.lock().remove(session);
        match self.forget(session) {
            Ok(()) => {
                let conflicts = server.volume.conflicts();
                tracing::info!(%session, uploaded = flushed.sent, conflicts, "a live mount server stopped");
                Response::Stopped {
                    uploaded: flushed.sent,
                    conflicts,
                }
            }
            Err(error) => failure(session, &error),
        }
    }

    fn forget(&self, session: &SessionName) -> Result<()> {
        remove_tree(&self.layout.cache(session))?;
        remove_file(&self.layout.session(session))
    }
}

/// A call at work, from its beginning to its end or to where it is given up.
struct AtWork<'a>(&'a Mutex<(usize, Instant)>);

impl<'a> AtWork<'a> {
    fn begin(calls: &'a Mutex<(usize, Instant)>) -> Self {
        let mut held = calls.lock();
        *held = (held.0 + 1, Instant::now());
        AtWork(calls)
    }
}

impl Drop for AtWork<'_> {
    fn drop(&mut self) {
        let mut held = self.0.lock();
        *held = (held.0.saturating_sub(1), Instant::now());
    }
}

/// Begins the log at `path` again where it is longer than `max`: what it held is beside it as
/// `<name>.1`. The daemon and its node write at the log's end, wherever that is.
fn begin_log_again(path: &Path, max: u64) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > max => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let mut before = path.as_os_str().to_owned();
    before.push(".1");
    std::fs::copy(path, &before)?;
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .set_len(0)
}

/// The answer of a stop that failed.
fn failure(session: &SessionName, error: &MountServerError) -> Response {
    let message = error.chain();
    tracing::warn!(%session, %message, "a live mount server does not stop");
    Response::Error {
        message,
        fault: error.fault(),
    }
}

#[cfg(target_os = "linux")]
fn peer_is_ours(stream: &UnixStream) -> bool {
    rustix::net::sockopt::socket_peercred(stream)
        .is_ok_and(|peer| peer.uid == rustix::process::geteuid())
}

// Elsewhere the directory's mode alone keeps other accounts out.
#[cfg(not(target_os = "linux"))]
fn peer_is_ours(_stream: &UnixStream) -> bool {
    true
}

async fn accept_loop(server: Arc<Server>, listener: TcpListener) {
    loop {
        tokio::select! {
            () = server.stop.cancelled() => return,
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else { continue };
                let _ = stream.set_nodelay(true);
                let serving = Arc::clone(&server);
                server.tasks.spawn(connection(serving, stream));
            }
        }
    }
}

async fn connection(server: Arc<Server>, stream: TcpStream) {
    let (mut read, write) = stream.into_split();
    let write = Arc::new(tokio::sync::Mutex::new(write));
    let calls = Arc::new(Semaphore::new(CALLS_PER_CONNECTION));
    let places = DataPlaces::new(DATA_CALLS_PER_CONNECTION);
    let mut records = RecordReader::default();
    loop {
        tokio::select! {
            () = server.stop.cancelled() => return,
            read = read.read_buf(records.room()) => match read {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            },
        }
        loop {
            let record = match records.next_record() {
                Ok(Some(record)) => record,
                Ok(None) => break,
                Err(_) => return,
            };
            let Ok(permit) = Arc::clone(&calls).acquire_owned().await else {
                return;
            };
            let mut held = None;
            if record.len() > SMALL_CALL_BYTES {
                held = places.take().await;
            }
            let places = places.clone();
            let server = Arc::clone(&server);
            let write = Arc::clone(&write);
            let tasks = server.tasks.clone();
            tasks.spawn(async move {
                let _permit = permit;
                if server.stop.is_cancelled() {
                    return;
                }
                let work = crate::nfs::dispatch(&server.volume, &record, &places, &mut held);
                if let Some(reply) = server.replays.answer(&record, work).await {
                    let _ = write.lock().await.write_all(&reply).await;
                }
            });
        }
    }
}

async fn write_back(server: Arc<Server>) {
    loop {
        tokio::select! {
            () = server.stop.cancelled() => return,
            () = tokio::time::sleep(WRITE_BACK_TICK) => {
                server.volume.flush(false).await;
            }
        }
    }
}

/// Lists the store again for what other writers changed, no more often than each
/// [`REFRESH_INTERVAL`] and only while a client asks something. It is a task of its own: the
/// listing of a large prefix takes a while, and holds up no upload.
async fn refresh(server: Arc<Server>) {
    let mut listed = tokio::time::Instant::now();
    loop {
        tokio::select! {
            () = server.stop.cancelled() => return,
            () = tokio::time::sleep(WRITE_BACK_TICK) => {
                if listed.elapsed() < REFRESH_INTERVAL || !server.volume.is_due() {
                    continue;
                }
                listed = tokio::time::Instant::now();
                let refreshed = tokio::select! {
                    () = server.stop.cancelled() => return,
                    refreshed = server.volume.refresh() => refreshed,
                };
                if let Err(error) = refreshed {
                    tracing::warn!(session = %server.manifest.session, error = %error.chain(), "the store's listing failed");
                }
            }
        }
    }
}

/// Runs the daemon of `dir` on a runtime of its own until `shutdown`.
pub fn run(dir: &Path, shutdown: CancellationToken) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 4)))
        .thread_name("mount-server")
        .enable_all()
        .build()
        .context(IoSnafu {
            what: "start the mount server's runtime",
        })?;
    let daemon = Arc::new(Daemon::open(dir)?);
    runtime.block_on(async move {
        let signals = shutdown.clone();
        tokio::spawn(async move {
            let mut term =
                match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                    Ok(term) => term,
                    Err(_) => return,
                };
            tokio::select! {
                _ = term.recv() => signals.cancel(),
                _ = tokio::signal::ctrl_c() => signals.cancel(),
                () = signals.cancelled() => {}
            }
        });
        daemon.serve(shutdown).await
    })
}

#[cfg(test)]
#[path = "daemon.test.rs"]
mod tests;
