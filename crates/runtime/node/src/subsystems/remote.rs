//! The control process's side of the remote channel, and the seams it serves: the fetch of a
//! checkpoint's closure the node does not hold ([`RemoteStore`]) and publication steps
//! ([`Publication`]).
//!
//! Every exchange is one connection to `<run_dir>/remote.sock`: one request frame, then one
//! answer frame. Background work answers `accepted` at once and its outcome later on the same
//! connection. An answer is due within 5 s; a request with a caller's deadline waits 5 s past
//! it; a cancel 30 s. A remote process that misses its bound is treated as down: the call fails
//! retryably. The client is synchronous: the engine's calls run on blocking threads.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ObjectDigest, SandboxId, TenantId};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use ahash::AHashMap;
use parking_lot::Mutex;
use prost::Message;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use snafu::ResultExt as _;

use crate::error::{EngineError, RemoteVersionSnafu};
use crate::subsystems::{CancelFlag, Publication};

/// The bound of an answer.
pub const ANSWER_BOUND: Duration = Duration::from_secs(5);
/// The bound of a cancel's answer.
pub const CANCEL_BOUND: Duration = Duration::from_secs(30);
/// How long past a caller's deadline the client waits for the remote process's reason.
pub const PAST_DEADLINE: Duration = Duration::from_secs(5);
/// The longest the client waits for an answer: a deadline is read at most a day ahead.
pub const LONGEST_WAIT: Duration = Duration::from_secs(24 * 3_600);
/// What a wait for a fetch's outcome looks at while it waits.
#[derive(Clone, Copy, Debug, Default)]
struct Watched<'a> {
    /// The wait ends once it is set.
    cancel: Option<&'a CancelFlag>,
    /// The remote process is told once a start waits for the files.
    purpose: Option<&'a FetchPurpose>,
}

impl Watched<'_> {
    /// Whether anything may change while the wait lasts.
    fn changes(&self) -> bool {
        self.cancel.is_some() || self.purpose.is_some()
    }
}

/// How long a caller's cancel, or a start that comes to wait, goes unseen by a wait for an
/// outcome.
const CANCEL_POLL: Duration = Duration::from_millis(100);
/// How long a wait for an answer goes on after the remote process is judged hung or down.
pub(crate) const HEALTH_POLL: Duration = Duration::from_millis(500);
/// How long a connect waits. The service manager keeps the socket of a process that is gone, and
/// a connect to it stays queued; once the queue is full, one more waits for the next process.
#[cfg(target_os = "linux")]
const CONNECT_BOUND: Duration = Duration::from_secs(1);
/// The bound of a publication step's outcome where the caller names none. The step goes on without
/// its caller, so nothing is won by asking again sooner: what ends the wait before is the end of the
/// process, its judgement, or a cancel.
pub const STEP_BOUND: Duration = LONGEST_WAIT;

/// The objects of disk versions go to the origin by the remote process, which has its credentials
/// and its share of the network, and which knows how far the upload of a key got.
impl crate::versions::VersionOrigin for RemoteChannel {
    fn send(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        digest: &str,
        bound: Duration,
    ) -> Result<(), crate::versions::SendRefused> {
        self.store_file(key, path, size, digest, bound)
            .map(drop)
            .map_err(|error| crate::versions::SendRefused {
                operator: matches!(
                    error,
                    EngineError::RemoteRefused {
                        retryable: false,
                        ..
                    }
                ),
                reason: error.to_string(),
            })
    }

    fn let_go(&self, keys: &[String]) {
        // No upload ID: what the process remembers of the key.
        let uploads = keys
            .iter()
            .map(|key| (key.clone(), String::new()))
            .collect();
        if let Err(error) = self.abort_uploads(uploads) {
            tracing::debug!(%error, "uploads that nobody goes on with stay open; the remote process ends them in a day");
        }
    }
}

/// One file of a closure the node fetches: the object's digest and size, and its name in the
/// checkpoint directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    /// The object's content digest, as the origin names it, or the key of its physical copy
    /// there (`objects/<name>.<copy>`): the origin is read only at a copy.
    pub digest: String,
    /// The object's size in bytes.
    pub size: u64,
    /// The file's name in the checkpoint directory.
    pub name: String,
    /// The digest that a peer which holds the object is found by; none reads the origin alone.
    pub source: Option<ObjectDigest>,
}

/// An object of the durable origin, as whoever names it states it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatedObject {
    /// Its key.
    pub key: String,
    /// The digest of its bytes.
    pub digest: ObjectDigest,
    /// Its size in bytes.
    pub size: u64,
}

/// A read of a publication root through the remote process.
#[derive(Clone, Copy, Debug)]
pub struct RootRead<'a> {
    /// The artifact the root must bind.
    pub artifact: &'a ArtifactId,
    /// The manifest's content digest the root must bind (`sha256:<hex>`).
    pub manifest: &'a str,
    /// The root: a durable location (`origin://<origin>/<root key>`) or a root copy's key.
    pub root: &'a str,
    /// The tenant the read is for.
    pub tenant: &'a TenantId,
    /// The disk chain's document the root must name, where the reader knows it.
    pub rootfs_chain: Option<&'a str>,
    /// When the read gives up, Unix milliseconds.
    pub deadline_unix_ms: u64,
}

/// Where the node reads objects it does not hold: the remote process's fetches from the
/// durable origin.
/// Why files are fetched: a start (or another caller) waits for them, or only later starts need
/// them, which wait behind what running guests and starts read. A start that comes to need the
/// files of a fetch for later starts says so here ([`FetchPurpose::start_waits_now`]), and the
/// fetch goes on as its own would.
#[derive(Clone, Debug)]
pub struct FetchPurpose {
    start_waits: Arc<AtomicBool>,
}

impl FetchPurpose {
    /// A start waits for the files.
    pub fn start_waits() -> Self {
        FetchPurpose {
            start_waits: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Only later starts need the files.
    pub fn later_starts() -> Self {
        FetchPurpose {
            start_waits: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A start waits for the files by now.
    pub fn start_waits_now(&self) {
        self.start_waits.store(true, Ordering::Release);
    }

    /// Whether a start waits for the files.
    pub fn is_waited(&self) -> bool {
        self.start_waits.load(Ordering::Acquire)
    }
}

pub trait RemoteStore: Send + Sync {
    /// Fetches `files` into the directory `into` before `deadline_unix_ms`, reading for
    /// `reader` and for what `purpose` says while it runs; answers the bytes fetched. At the deadline the fetch stops and is refused
    /// retryably. A fetch that is refused leaves in `into` only whole files.
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
    ) -> Result<u64, BoxError>;

    /// [`RemoteStore::fetch`] that ends early once `cancel` is set: what it began is given up,
    /// and the caller removes the directory it fetched into.
    fn fetch_unless(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
        cancel: &CancelFlag,
    ) -> Result<u64, BoxError> {
        if cancel.is_cancelled() {
            return Err(BoxError::new(given_up("a fetch")));
        }
        self.fetch(files, into, deadline_unix_ms, reader, purpose)
    }

    /// Imports a closure from one named peer, before its deadline; answers how it ended.
    fn import_peer(
        &self,
        _import: &agentrun_node_channel::records::peer::PeerImport,
    ) -> Result<agentrun_node_channel::records::peer::PeerImported, BoxError> {
        Err(BoxError::new(EngineError::RemoteRefused {
            what: "a peer import".to_owned(),
            reason: "this node dials no peer".to_owned(),
            retryable: false,
            location: snafu::location!(),
        }))
    }

    /// Fences one peer import for good: a late outcome of it is never taken, and its files are
    /// left to the node. A busy writer makes it retryable.
    fn cancel_peer_import(
        &self,
        _cancel: &agentrun_node_channel::records::peer::CancelPeerImport,
    ) -> Result<(), BoxError> {
        Err(no_peer("a peer import's cancel"))
    }

    /// Fetches one document whole from one named peer, before its deadline.
    fn fetch_peer_document(
        &self,
        _fetch: &agentrun_node_channel::records::peer::PeerDocumentFetch,
    ) -> Result<Vec<u8>, BoxError> {
        Err(no_peer("a peer's document"))
    }

    /// Fetches into the hydration store the objects of one chain that one named peer holds and
    /// the store lacks, before its deadline; answers what the store holds of them.
    fn fetch_peer_objects(
        &self,
        _fetch: &agentrun_node_channel::records::peer::PeerObjectsFetch,
    ) -> Result<agentrun_node_channel::records::peer::PeerFetched, BoxError> {
        Err(no_peer("a peer's objects"))
    }

    /// Decodes a memory chain whose objects the job's roots hold whole into the job's output
    /// file, holes where a page reads as zero; answers how it ended.
    fn flatten(
        &self,
        _job: &agentrun_node_channel::records::jobs::FlattenJob,
    ) -> Result<agentrun_node_channel::records::jobs::FlattenOutcome, BoxError> {
        Err(BoxError::new(EngineError::RemoteRefused {
            what: "a flatten".to_owned(),
            reason: "this node runs no remote process".to_owned(),
            retryable: false,
            location: snafu::location!(),
        }))
    }

    /// Whether a remote process serves flattens now: a node that runs none decodes nothing.
    fn flattens(&self) -> bool {
        false
    }

    /// Stops the flatten `key` if one runs, and answers once it ended.
    fn cancel_flatten(&self, _key: &str) -> Result<(), BoxError> {
        Ok(())
    }

    /// Fills the objects of `job` into the node's hydration store; answers what became of each.
    fn fill(
        &self,
        _job: &agentrun_node_channel::records::jobs::HydrationJob,
    ) -> Result<agentrun_node_channel::records::jobs::HydratorOutcome, BoxError> {
        Err(BoxError::new(EngineError::RemoteRefused {
            what: "a fill".to_owned(),
            reason: "this node runs no remote process".to_owned(),
            retryable: false,
            location: snafu::location!(),
        }))
    }

    /// Whether a remote process serves fills now: a node that runs none hydrates nothing.
    fn fills(&self) -> bool {
        false
    }

    /// Stops the fill of the job `key` if one runs.
    fn cancel_fill(&self, _key: &str) -> Result<(), BoxError> {
        Ok(())
    }

    /// Whether the durable origin answers, before `deadline_unix_ms`, that it does not hold
    /// `object`, or holds other bytes under its key. A store that cannot tell says it does.
    fn lacks(&self, _object: &StatedObject, _deadline_unix_ms: u64) -> Result<bool, BoxError> {
        Ok(false)
    }

    /// Withdraws ranges a hot fill brought into the sparse cache; answers the bytes handed
    /// back. A node that runs no remote process holds none.
    fn forget(
        &self,
        _ranges: &agentrun_node_channel::records::jobs::ForgetRanges,
    ) -> Result<u64, BoxError> {
        Ok(0)
    }
}

fn no_peer(what: &str) -> BoxError {
    BoxError::new(EngineError::RemoteRefused {
        what: what.to_owned(),
        reason: "this node dials no peer".to_owned(),
        retryable: false,
        location: snafu::location!(),
    })
}

/// A node with no remote process: it holds every checkpoint it restores.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRemote;

impl RemoteStore for NoRemote {
    fn fetch(
        &self,
        _files: &[RemoteFile],
        _into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        _purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        Err(BoxError::new(EngineError::RemoteRefused {
            what: "a fetch".to_owned(),
            reason: "this node runs no remote process".to_owned(),
            retryable: false,
            location: snafu::location!(),
        }))
    }
}

/// The remote channel's client.
#[derive(Clone, Debug)]
pub struct RemoteChannel {
    socket: PathBuf,
    /// The judgement of the process by its beats, where the node watches it.
    health: Option<std::sync::Arc<crate::subsystems::RemoteHealth>>,
}

fn refused(what: &str, reason: impl Into<String>, retryable: bool) -> EngineError {
    EngineError::RemoteRefused {
        what: what.to_owned(),
        reason: reason.into(),
        retryable,
        location: snafu::location!(),
    }
}

/// An exchange its caller gave up.
fn given_up(what: &str) -> EngineError {
    refused(what, "its caller gave it up", false)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Connects to `socket`, waiting at most [`CONNECT_BOUND`] for a place in its queue.
#[cfg(target_os = "linux")]
fn connect_to(socket: &Path) -> std::io::Result<UnixStream> {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketFlags, SocketType, sockopt};
    let address = SocketAddrUnix::new(socket)?;
    let fd = rustix::net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;
    // The timeout of a send bounds a connect as well.
    sockopt::set_socket_timeout(&fd, sockopt::Timeout::Send, Some(CONNECT_BOUND))?;
    loop {
        match rustix::net::connect(&fd, &address) {
            Ok(()) => return Ok(UnixStream::from(fd)),
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::AGAIN) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "nobody takes the connections queued at its socket",
                ));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Connects to `socket`: this system refuses a connect that finds the queue full.
#[cfg(not(target_os = "linux"))]
fn connect_to(socket: &Path) -> std::io::Result<UnixStream> {
    UnixStream::connect(socket)
}

impl RemoteChannel {
    /// The client of the channel at `socket` (`<run_dir>/remote.sock`).
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        RemoteChannel {
            socket: socket.into(),
            health: None,
        }
    }

    /// The same channel, refusing every exchange at once while `health` judges the process's
    /// backings withdrawn.
    #[must_use]
    pub fn with_health(mut self, health: std::sync::Arc<crate::subsystems::RemoteHealth>) -> Self {
        self.health = Some(health);
        self
    }

    /// The judgement of the process by its beats, where the node watches it.
    pub fn health(&self) -> Option<&crate::subsystems::RemoteHealth> {
        self.health.as_deref()
    }

    /// Admits an exchange `what`: refused, retryably, while the process's backings are
    /// withdrawn (hung or down), so nothing waits on a process that does not answer.
    pub(crate) fn admit(&self, what: &str) -> Result<(), EngineError> {
        if let Some(health) = &self.health {
            let (judged, reason) = health.judged();
            if judged.withdrawn() {
                return Err(refused(
                    what,
                    format!("the remote process's backings are withdrawn: {reason}"),
                    true,
                ));
            }
        }
        Ok(())
    }

    /// The channel's socket.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Connects for the exchange `what`, whatever the judgement of the process, and checks who
    /// answers: a specification goes only to this node's own account or to root, and so does the
    /// trust in the device that comes back.
    pub(crate) fn dial(&self, what: &str) -> Result<UnixStream, EngineError> {
        let stream = connect_to(&self.socket)
            .map_err(|error| refused(what, format!("the remote process is down: {error}"), true))?;
        #[cfg(target_os = "linux")]
        {
            let uid = agentrun_net::channel::frames::peer_uid(&stream)
                .map_err(|error| refused(what, error.to_string(), true))?;
            if uid != 0 && uid != rustix::process::geteuid().as_raw() {
                let path = self.socket.display();
                return Err(refused(
                    what,
                    format!("the account {uid} answers at {path}"),
                    true,
                ));
            }
        }
        Ok(stream)
    }

    pub(crate) fn connect(&self, what: &str) -> Result<UnixStream, EngineError> {
        self.admit(what)?;
        self.dial(what)
    }

    /// The answer on `stream`, awaited until `until`, unless the process is judged hung or down
    /// before, or `watched` says that the caller gave it up. The caller closes the connection of an
    /// answer it gave up, which ends a fetch on the other side.
    fn read_answer(
        &self,
        stream: &mut UnixStream,
        what: &str,
        until: Instant,
        watched: Watched<'_>,
    ) -> Result<wire::Answer, EngineError> {
        use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
        let mut header = [0u8; FRAME_HEADER_BYTES];
        let mut read = 0;
        // A start may have come since the request was made.
        let mut said = watched.purpose.is_none();
        let slice = if watched.changes() {
            CANCEL_POLL
        } else {
            HEALTH_POLL
        };
        while read < header.len() {
            if watched.cancel.is_some_and(CancelFlag::is_cancelled) {
                return Err(given_up(what));
            }
            if !said && watched.purpose.is_some_and(FetchPurpose::is_waited) {
                said = true;
                Self::say_waited(stream, what)?;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(refused(what, "the remote process missed its bound", true));
            }
            // A peer that closed after its answer makes some systems refuse the option; what it
            // sent is read all the same, and a closed connection reads as its end.
            let _ = stream.set_read_timeout(Some(left.min(slice)));
            match stream.read(&mut header[read..]) {
                Ok(0) => {
                    return Err(refused(what, "the remote process did not answer", true));
                }
                Ok(some) => read += some,
                Err(error) if error.kind() == Interrupted => {}
                Err(error) if matches!(error.kind(), TimedOut | WouldBlock) => self.admit(what)?,
                Err(error) => {
                    return Err(refused(
                        what,
                        format!("the remote process did not answer: {error}"),
                        true,
                    ));
                }
            }
        }
        // The body follows its header at once.
        let _ = stream.set_read_timeout(Some(ANSWER_BOUND));
        Self::read_body(stream, what, header)
    }

    /// Says on the connection of a fetch that runs that a start waits for it by now.
    fn say_waited(stream: &mut UnixStream, what: &str) -> Result<(), EngineError> {
        let frame = encode_frame(&wire::Request {
            version: Some(ContractVersion::REMOTE.into()),
            request: Some(wire::request::Request::FetchWaited(wire::FetchWaited {})),
        })
        .map_err(|error| refused(what, error.to_string(), false))?;
        stream
            .write_all(&frame)
            .map_err(|error| refused(what, format!("the request was not sent: {error}"), true))
    }

    fn read_body(
        stream: &mut UnixStream,
        what: &str,
        header: [u8; FRAME_HEADER_BYTES],
    ) -> Result<wire::Answer, EngineError> {
        let length =
            frame_length(header).map_err(|error| refused(what, error.to_string(), false))?;
        let mut body = vec![0u8; length];
        stream
            .read_exact(&mut body)
            .map_err(|error| refused(what, format!("the answer was cut short: {error}"), true))?;
        let answer = wire::Answer::decode(body.as_slice()).map_err(|error| {
            refused(
                what,
                format!("an answer that does not decode: {error}"),
                false,
            )
        })?;
        ContractVersion::REMOTE
            .admit(answer.version.map(ContractVersion::from))
            .map_err(|error| refused(what, error.to_string(), false))?;
        Ok(answer)
    }

    /// One exchange: the request, then its answer within `bound`; an `accepted` answer is
    /// followed by the outcome within `outcome_bound`.
    pub fn exchange(
        &self,
        what: &str,
        request: wire::request::Request,
        bound: Duration,
        outcome_bound: Duration,
    ) -> Result<wire::answer::Answer, EngineError> {
        self.exchange_unless(what, request, bound, outcome_bound, Watched::default())
    }

    /// [`RemoteChannel::exchange`] whose wait for the outcome looks at `watched` meanwhile.
    fn exchange_unless(
        &self,
        what: &str,
        request: wire::request::Request,
        bound: Duration,
        outcome_bound: Duration,
        watched: Watched<'_>,
    ) -> Result<wire::answer::Answer, EngineError> {
        let mut stream = self.connect(what)?;
        let frame = encode_frame(&wire::Request {
            version: Some(ContractVersion::REMOTE.into()),
            request: Some(request),
        })
        .map_err(|error| refused(what, error.to_string(), false))?;
        stream
            .set_write_timeout(Some(bound))
            .map_err(|error| refused(what, error.to_string(), true))?;
        stream
            .write_all(&frame)
            .map_err(|error| refused(what, format!("the request was not sent: {error}"), true))?;
        // A deadline is clamped to at most a day ahead, as the remote process reads one.
        let until = Instant::now() + bound.min(LONGEST_WAIT);
        let mut answer = self.read_answer(&mut stream, what, until, Watched::default())?;
        if matches!(answer.answer, Some(wire::answer::Answer::Accepted(_))) {
            let until = Instant::now() + outcome_bound.min(LONGEST_WAIT);
            answer = self.read_answer(&mut stream, what, until, watched)?;
        }
        match answer.answer {
            Some(wire::answer::Answer::Refused(refusal)) => {
                Err(refused(what, refusal.reason, refusal.retryable))
            }
            Some(wire::answer::Answer::Unsupported(unsupported)) => {
                Err(refused(what, unsupported.reason, false))
            }
            Some(answer) => Ok(answer),
            None => Err(refused(what, "an answer with no member", false)),
        }
    }

    /// Who answers, and whether it serves yet.
    pub fn hello(&self) -> Result<wire::Status, EngineError> {
        match self.exchange(
            "hello",
            wire::request::Request::Hello(wire::Hello {}),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )? {
            wire::answer::Answer::Hello(status) => Ok(status),
            other => Err(refused("hello", format!("answered {other:?}"), false)),
        }
    }

    /// Fetches objects from the durable origin into files, before `deadline_unix_ms`, for what
    /// `purpose` says while it runs.
    pub fn fetch_files(
        &self,
        files: Vec<wire::FetchInto>,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
        cancel: Option<&CancelFlag>,
    ) -> Result<u64, EngineError> {
        let left = Duration::from_millis(deadline_unix_ms.saturating_sub(now_unix_ms()));
        let asked = if purpose.is_waited() {
            wire::FetchPurpose::StartWaits
        } else {
            wire::FetchPurpose::LaterStarts
        };
        let watched = Watched {
            cancel,
            // A start that waits from the beginning has nothing more to say.
            purpose: (asked == wire::FetchPurpose::LaterStarts).then_some(purpose),
        };
        match self.exchange_unless(
            "a fetch",
            wire::request::Request::FetchFiles(wire::FetchFiles {
                files,
                deadline_unix_millis: deadline_unix_ms,
                reader: reader.map(|tenant| tenant.to_string()),
                purpose: asked.into(),
            }),
            ANSWER_BOUND,
            left + PAST_DEADLINE,
            watched,
        )? {
            wire::answer::Answer::Fetched(fetched) => Ok(fetched.bytes),
            other => Err(refused("a fetch", format!("answered {other:?}"), false)),
        }
    }

    /// Stores the file at `path`, `size` bytes, as the physical copy that `key` names. The remote
    /// process checks the bytes it sends against a content name, so nobody hashes them before.
    pub fn store_copy(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        bound: Duration,
    ) -> Result<u64, EngineError> {
        self.store_file(key, path, size, "", bound)
    }

    /// Stores the file at `path` (`size` bytes whose SHA-256 is `digest`, `sha256:<hex>`) in
    /// the durable origin under `key`, within `bound`; answers the bytes sent.
    pub fn store_file(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        digest: &str,
        bound: Duration,
    ) -> Result<u64, EngineError> {
        use std::os::unix::ffi::OsStrExt as _;
        match self.exchange(
            "a store",
            wire::request::Request::Store(wire::Store {
                objects: vec![wire::StoreObject {
                    key: key.to_owned(),
                    source: Some(wire::store_object::Source::File(wire::StoreFile {
                        path: path.as_os_str().as_bytes().to_vec(),
                        size,
                        digest: digest.to_owned(),
                    })),
                }],
            }),
            ANSWER_BOUND,
            bound,
        )? {
            wire::answer::Answer::Stored(stored) => Ok(stored.sent_bytes),
            other => Err(refused("a store", format!("answered {other:?}"), false)),
        }
    }

    /// Fetches and validates the publication root `root` (a durable location or a root copy's
    /// key) that must bind `artifact` and its manifest `manifest`, read for `tenant`, before
    /// `deadline_unix_ms`; answers the stored root's bytes.
    pub fn read_root(&self, read: RootRead<'_>) -> Result<Vec<u8>, EngineError> {
        let left = Duration::from_millis(read.deadline_unix_ms.saturating_sub(now_unix_ms()));
        match self.exchange(
            "a root's read",
            wire::request::Request::ReadRoot(wire::ReadRoot {
                artifact: read.artifact.to_string(),
                manifest: read.manifest.to_owned(),
                root: read.root.to_owned(),
                tenant: read.tenant.to_string(),
                rootfs_chain: read.rootfs_chain.map(str::to_owned),
                deadline_unix_millis: read.deadline_unix_ms,
            }),
            left + PAST_DEADLINE,
            left + PAST_DEADLINE,
        )? {
            wire::answer::Answer::Document(document) => Ok(document.data),
            other => Err(refused(
                "a root's read",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Fetches the document at `key` of the durable origin whole, before `deadline_unix_ms`.
    pub fn fetch_document(&self, key: &str, deadline_unix_ms: u64) -> Result<Vec<u8>, EngineError> {
        let left = Duration::from_millis(deadline_unix_ms.saturating_sub(now_unix_ms()));
        match self.exchange(
            "a document's fetch",
            wire::request::Request::FetchDocument(wire::FetchDocument {
                key: key.to_owned(),
                deadline_unix_millis: deadline_unix_ms,
            }),
            left + PAST_DEADLINE,
            left + PAST_DEADLINE,
        )? {
            wire::answer::Answer::Document(document) => Ok(document.data),
            other => Err(refused(
                "a document's fetch",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Whether each of `objects` at the durable origin holds the bytes its digest names, read
    /// whole before `deadline_unix_ms`.
    pub fn verify_objects(
        &self,
        objects: &[StatedObject],
        deadline_unix_ms: u64,
    ) -> Result<Vec<bool>, EngineError> {
        const WHAT: &str = "the check of stored objects";
        let left = Duration::from_millis(deadline_unix_ms.saturating_sub(now_unix_ms()));
        match self.exchange(
            WHAT,
            wire::request::Request::VerifyObjects(wire::VerifyObjects {
                objects: objects
                    .iter()
                    .map(|object| wire::VerifyObject {
                        key: object.key.clone(),
                        digest: object.digest.to_string(),
                        size: object.size,
                    })
                    .collect(),
                deadline_unix_millis: deadline_unix_ms,
            }),
            left + PAST_DEADLINE,
            left + PAST_DEADLINE,
        )? {
            wire::answer::Answer::Verified(verified) if verified.holds.len() == objects.len() => {
                Ok(verified.holds)
            }
            other => Err(refused(WHAT, format!("answered {other:?}"), false)),
        }
    }

    /// Carries out one publication step under the job's fence; answers its outcome record.
    pub fn publish(
        &self,
        fence: u64,
        step: &serde_json::Value,
    ) -> Result<serde_json::Value, EngineError> {
        let step = serde_json::to_vec(step).map_err(|error| EngineError::Record {
            what: "a publication step",
            error,
            location: snafu::location!(),
        })?;
        match self.exchange(
            "a publication step",
            wire::request::Request::Publish(wire::Publish { fence, step }),
            ANSWER_BOUND,
            STEP_BOUND,
        )? {
            wire::answer::Answer::Published(record) => serde_json::from_slice(&record.json)
                .map_err(|error| EngineError::Record {
                    what: "a publication outcome",
                    error,
                    location: snafu::location!(),
                }),
            other => Err(refused(
                "a publication step",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Stops whatever step of the job runs under `fence` or below.
    pub fn cancel_publication(&self, artifact: ArtifactId, fence: u64) -> Result<(), EngineError> {
        self.exchange(
            "a publication's cancel",
            wire::request::Request::CancelPublication(wire::PublicationJob {
                artifact_id: artifact.to_string(),
                fence,
            }),
            CANCEL_BOUND,
            CANCEL_BOUND,
        )
        .map(drop)
    }

    /// Forgets the outcome of the job's last step, which the node recorded.
    pub fn acknowledge_publication(
        &self,
        artifact: ArtifactId,
        fence: u64,
    ) -> Result<(), EngineError> {
        self.exchange(
            "a publication's acknowledgement",
            wire::request::Request::AcknowledgePublication(wire::PublicationJob {
                artifact_id: artifact.to_string(),
                fence,
            }),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )
        .map(drop)
    }
}

/// The bound of an open's or a close's answer: an open may close a backing an earlier control
/// process opened first, and a device's stop waits for the kernel.
pub const OPEN_BOUND: Duration = Duration::from_secs(60);
/// The bound of a stock release's answer: the driver deletes one device at a time.
pub const RELEASE_BOUND: Duration = Duration::from_secs(10 * 60);
/// The bound of a memory backing's flush: the remote process's own bound and a second.
pub const FLUSH_BOUND: Duration = Duration::from_secs(31);
/// The bound of background work's outcome that carries no deadline of its own (a fill, a
/// flatten): as with [`STEP_BOUND`], the work goes on without its caller.
pub const BACKGROUND_BOUND: Duration = LONGEST_WAIT;

/// Which store a fill fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillTarget {
    /// The node's hydration store.
    Hydration,
    /// The publication store: complete disk inputs a publication keeps.
    Publication,
}

impl FillTarget {
    fn wire(self) -> i32 {
        match self {
            FillTarget::Hydration => wire::FillStore::Hydration as i32,
            FillTarget::Publication => wire::FillStore::Publication as i32,
        }
    }
}

/// What forgetting ranges of the sparse cache came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
    /// Chunks whose records were withdrawn.
    pub withdrawn_chunks: u64,
    /// Bytes handed back to the filesystem.
    pub reclaimed_bytes: u64,
}

/// What a store of objects in the durable origin came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoredObjects {
    /// Objects stored.
    pub objects: u64,
    /// Bytes sent.
    pub sent_bytes: u64,
    /// Bytes the origin held already.
    pub present_bytes: u64,
}

fn decode_record<T: serde::de::DeserializeOwned>(
    what: &str,
    record: &wire::Record,
) -> Result<T, EngineError> {
    serde_json::from_slice(&record.json).map_err(|error| {
        refused(
            what,
            format!("a record that does not decode: {error}"),
            false,
        )
    })
}

fn encode_record<T: serde::Serialize>(what: &str, value: &T) -> Result<Vec<u8>, EngineError> {
    serde_json::to_vec(value).map_err(|error| refused(what, error.to_string(), false))
}

fn deadline_left(deadline_unix_ms: u64) -> Duration {
    Duration::from_millis(deadline_unix_ms.saturating_sub(now_unix_ms())) + PAST_DEADLINE
}

impl RemoteChannel {
    /// Every backing whose records the remote process holds.
    pub fn list(&self) -> Result<Vec<wire::BackingSummary>, EngineError> {
        match self.exchange(
            "a list of backings",
            wire::request::Request::List(wire::List {}),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )? {
            wire::answer::Answer::Listed(listed) => Ok(listed.backings),
            other => Err(refused(
                "a list of backings",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Stops one execution's backing of `kind` and removes its records; `backing` names the one
    /// the caller means, so one that has since replaced it is left alone.
    pub fn close(
        &self,
        kind: wire::BackingKind,
        sandbox: SandboxId,
        execution: u64,
        backing: Option<u64>,
    ) -> Result<(), EngineError> {
        self.exchange(
            "a backing's close",
            wire::request::Request::Close(wire::Close {
                kind: kind as i32,
                sandbox: sandbox.to_string(),
                execution,
                backing,
            }),
            OPEN_BOUND,
            OPEN_BOUND,
        )
        .map(drop)
    }

    /// Makes one execution's backing of `kind` publish its read record now.
    pub fn flush_reads(
        &self,
        kind: wire::BackingKind,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<(), EngineError> {
        self.exchange(
            "a backing's flush",
            wire::request::Request::FlushMemory(wire::FlushMemory {
                sandbox: sandbox.to_string(),
                execution,
                kind: kind as i32,
            }),
            FLUSH_BOUND,
            FLUSH_BOUND,
        )
        .map(drop)
    }

    /// Fills `job`'s objects into `target`; answers what became of them.
    pub fn fill(
        &self,
        job: &agentrun_node_channel::records::jobs::HydrationJob,
        target: FillTarget,
    ) -> Result<agentrun_node_channel::records::jobs::HydratorOutcome, EngineError> {
        let job = encode_record("a fill", job)?;
        match self.exchange(
            "a fill",
            wire::request::Request::Fill(wire::Fill {
                job,
                store: target.wire(),
            }),
            ANSWER_BOUND,
            BACKGROUND_BOUND,
        )? {
            wire::answer::Answer::Filled(record) => decode_record("a fill's outcome", &record),
            other => Err(refused("a fill", format!("answered {other:?}"), false)),
        }
    }

    /// Stops the fill of the job `key` into `target`, if one runs.
    pub fn cancel_fill(&self, key: &str, target: FillTarget) -> Result<(), EngineError> {
        self.exchange(
            "a fill's cancel",
            wire::request::Request::CancelFill(wire::CancelFill {
                key: key.to_owned(),
                store: target.wire(),
            }),
            CANCEL_BOUND,
            CANCEL_BOUND,
        )
        .map(drop)
    }

    /// Withdraws ranges a hot fill brought into the sparse cache.
    pub fn forget(
        &self,
        ranges: &agentrun_node_channel::records::jobs::ForgetRanges,
    ) -> Result<Forgotten, EngineError> {
        let ranges = encode_record("a forget", ranges)?;
        match self.exchange(
            "a forget",
            wire::request::Request::Forget(wire::Forget { ranges }),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )? {
            wire::answer::Answer::Forgotten(forgotten) => Ok(Forgotten {
                withdrawn_chunks: forgotten.withdrawn_chunks,
                reclaimed_bytes: forgotten.reclaimed_bytes,
            }),
            other => Err(refused("a forget", format!("answered {other:?}"), false)),
        }
    }

    /// Decodes a memory chain the node holds whole into a file; answers how it ended.
    pub fn flatten(
        &self,
        job: &agentrun_node_channel::records::jobs::FlattenJob,
    ) -> Result<agentrun_node_channel::records::jobs::FlattenOutcome, EngineError> {
        let job = encode_record("a flatten", job)?;
        match self.exchange(
            "a flatten",
            wire::request::Request::Flatten(wire::Flatten { job }),
            ANSWER_BOUND,
            BACKGROUND_BOUND,
        )? {
            wire::answer::Answer::Flattened(record) => {
                decode_record("a flatten's outcome", &record)
            }
            other => Err(refused("a flatten", format!("answered {other:?}"), false)),
        }
    }

    /// Stops the flatten `key`, or every one, and answers once none of them runs.
    pub fn cancel_flatten(&self, key: Option<&str>) -> Result<(), EngineError> {
        self.exchange(
            "a flatten's cancel",
            wire::request::Request::CancelFlatten(wire::CancelFlatten {
                key: key.map(str::to_owned),
            }),
            CANCEL_BOUND,
            CANCEL_BOUND,
        )
        .map(drop)
    }

    /// Stores bytes the control process holds in the durable origin under `key`, within
    /// `bound`.
    pub fn store_bytes(
        &self,
        key: &str,
        data: Vec<u8>,
        digest: &str,
        bound: Duration,
    ) -> Result<StoredObjects, EngineError> {
        match self.exchange(
            "a store",
            wire::request::Request::Store(wire::Store {
                objects: vec![wire::StoreObject {
                    key: key.to_owned(),
                    source: Some(wire::store_object::Source::Bytes(wire::StoreBytes {
                        data,
                        digest: digest.to_owned(),
                    })),
                }],
            }),
            ANSWER_BOUND,
            bound,
        )? {
            wire::answer::Answer::Stored(stored) => Ok(StoredObjects {
                objects: stored.objects,
                sent_bytes: stored.sent_bytes,
                present_bytes: stored.present_bytes,
            }),
            other => Err(refused("a store", format!("answered {other:?}"), false)),
        }
    }

    /// Gives up the uploads a publication job left open: each key and its upload ID.
    pub fn abort_uploads(
        &self,
        uploads: std::collections::BTreeMap<String, String>,
    ) -> Result<(), EngineError> {
        self.exchange(
            "an abort of uploads",
            wire::request::Request::AbortUploads(wire::AbortUploads {
                uploads: uploads.into_iter().collect(),
            }),
            CANCEL_BOUND,
            CANCEL_BOUND,
        )
        .map(drop)
    }

    /// States the manifests this node holds, or one step of change to them; answers where the
    /// index stands.
    pub fn held_manifests(
        &self,
        update: wire::HeldManifests,
    ) -> Result<wire::HeldPosition, EngineError> {
        match self.exchange(
            "the held manifests",
            wire::request::Request::HeldManifests(update),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )? {
            wire::answer::Answer::HeldAt(position) => Ok(position),
            other => Err(refused(
                "the held manifests",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Imports a closure from one named peer; answers how the import ended.
    pub fn import_peer(
        &self,
        import: &agentrun_node_channel::records::peer::PeerImport,
    ) -> Result<agentrun_node_channel::records::peer::PeerImported, EngineError> {
        let left = deadline_left(import.deadline_unix_millis);
        let json = encode_record("a peer import", import)?;
        match self.exchange(
            "a peer import",
            wire::request::Request::ImportPeer(wire::Record { json }),
            ANSWER_BOUND,
            left,
        )? {
            wire::answer::Answer::PeerImported(record) => {
                decode_record("a peer import's outcome", &record)
            }
            other => Err(refused(
                "a peer import",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Fences one peer import: a late outcome of it is never taken.
    pub fn cancel_peer_import(
        &self,
        cancel: &agentrun_node_channel::records::peer::CancelPeerImport,
    ) -> Result<(), EngineError> {
        let json = encode_record("a peer import's cancel", cancel)?;
        self.exchange(
            "a peer import's cancel",
            wire::request::Request::CancelPeerImport(wire::Record { json }),
            CANCEL_BOUND,
            CANCEL_BOUND,
        )
        .map(drop)
    }

    /// Names the peers that hold what a restore is about to read, until the seed expires.
    pub fn seed_peers(
        &self,
        seed: &agentrun_node_channel::records::peer::PeerSeed,
    ) -> Result<(), EngineError> {
        let json = encode_record("a seed of peers", seed)?;
        self.exchange(
            "a seed of peers",
            wire::request::Request::SeedPeers(wire::Record { json }),
            ANSWER_BOUND,
            ANSWER_BOUND,
        )
        .map(drop)
    }

    /// Fetches one document whole from one named peer.
    pub fn fetch_peer_document(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerDocumentFetch,
    ) -> Result<Vec<u8>, EngineError> {
        let left = deadline_left(fetch.deadline_unix_millis);
        let json = encode_record("a peer's document", fetch)?;
        match self.exchange(
            "a peer's document",
            wire::request::Request::FetchPeerDocument(wire::Record { json }),
            left,
            left,
        )? {
            wire::answer::Answer::Document(document) => Ok(document.data),
            other => Err(refused(
                "a peer's document",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Fetches whole objects one named peer holds into the hydration store.
    pub fn fetch_peer_objects(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerObjectsFetch,
    ) -> Result<agentrun_node_channel::records::peer::PeerFetched, EngineError> {
        let left = deadline_left(fetch.deadline_unix_millis);
        let json = encode_record("a peer's objects", fetch)?;
        match self.exchange(
            "a peer's objects",
            wire::request::Request::FetchPeerObjects(wire::Record { json }),
            ANSWER_BOUND,
            left,
        )? {
            wire::answer::Answer::PeerFetched(record) => {
                decode_record("a peer fetch's outcome", &record)
            }
            other => Err(refused(
                "a peer's objects",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// Deletes every device kept ahead of demand, with its record, and keeps none until the
    /// remote process restarts: a teardown. Answers the devices deleted.
    pub fn release_stock(&self) -> Result<u64, EngineError> {
        match self.exchange(
            "a release of the device stock",
            wire::request::Request::ReleaseStock(wire::ReleaseStock {}),
            RELEASE_BOUND,
            RELEASE_BOUND,
        )? {
            wire::answer::Answer::StockReleased(released) => Ok(released.devices),
            other => Err(refused(
                "a release of the device stock",
                format!("answered {other:?}"),
                false,
            )),
        }
    }

    /// A watch of the remote process: a beat every 500 ms until the watch is dropped. A watch
    /// is what judges the process, so it is dialed whatever the judgement.
    pub fn watch(&self) -> Result<RemoteWatch, EngineError> {
        let mut stream = self.dial("a watch")?;
        let frame = encode_frame(&wire::Request {
            version: Some(ContractVersion::REMOTE.into()),
            request: Some(wire::request::Request::Watch(wire::Watch {})),
        })
        .map_err(|error| refused("a watch", error.to_string(), false))?;
        stream
            .set_write_timeout(Some(ANSWER_BOUND))
            .map_err(|error| refused("a watch", error.to_string(), true))?;
        stream.write_all(&frame).map_err(|error| {
            refused(
                "a watch",
                format!("the request was not sent: {error}"),
                true,
            )
        })?;
        Ok(RemoteWatch {
            stream,
            read: Vec::new(),
            process: None,
            is_named: false,
        })
    }
}

/// A watch of the remote process: its beats, each its status, and its end, which the connection
/// does not tell while a child of the process or a stopped thread holds it open.
#[derive(Debug)]
pub struct RemoteWatch {
    stream: UnixStream,
    /// What was read of frames not yet whole.
    read: Vec<u8>,
    /// The process (a `pidfd`), once a beat named it and this process sees it.
    process: Option<OwnedFd>,
    /// A beat named it.
    is_named: bool,
}

/// What a wait on a watch ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Woken {
    /// The connection has bytes, or its end.
    Readable,
    /// The process ended, and its connection has nothing left to read.
    Ended,
    Late,
}

impl RemoteWatch {
    /// The next beat, within `bound`: a remote process that misses it is down.
    pub fn next(&mut self, bound: Duration) -> Result<wire::Status, EngineError> {
        self.beat_within(bound)?
            .ok_or_else(|| refused("a watch", "the remote process missed its beat", true))
    }

    /// The next beat read within `bound`, none where none came; an error at once when the process
    /// or its connection ends. A beat cut across reads loses nothing: what was read stays for the
    /// next call.
    pub fn beat_within(&mut self, bound: Duration) -> Result<Option<wire::Status>, EngineError> {
        let until = Instant::now() + bound;
        loop {
            if let Some(answer) = self.whole_frame()? {
                return match answer.answer {
                    Some(wire::answer::Answer::Beat(status)) => {
                        if !std::mem::replace(&mut self.is_named, true) {
                            self.process = process_of(&status);
                        }
                        Ok(Some(status))
                    }
                    Some(wire::answer::Answer::Refused(refusal)) => {
                        Err(refused("a watch", refusal.reason, refusal.retryable))
                    }
                    other => Err(refused("a watch", format!("answered {other:?}"), false)),
                };
            }
            match self.wait(until)? {
                Woken::Readable => {}
                Woken::Ended => return Err(refused("a watch", "the remote process ended", true)),
                Woken::Late => return Ok(None),
            }
            let mut chunk = [0u8; 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    return Err(refused(
                        "a watch",
                        "the remote process ended the watch",
                        true,
                    ));
                }
                Ok(read) => self.read.extend_from_slice(&chunk[..read]),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    return Err(refused(
                        "a watch",
                        format!("the watch failed: {error}"),
                        true,
                    ));
                }
            }
        }
    }

    /// Waits until `until` for the connection or the process's end.
    fn wait(&self, until: Instant) -> Result<Woken, EngineError> {
        let mut waited = vec![PollFd::new(&self.stream, PollFlags::IN)];
        if let Some(process) = &self.process {
            waited.push(PollFd::new(process, PollFlags::IN));
        }
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let left = Timespec::try_from(left)
                .map_err(|error| refused("a watch", error.to_string(), false))?;
            return match poll(&mut waited, Some(&left)) {
                Ok(0) => Ok(Woken::Late),
                Ok(_) if waited[0].revents().is_empty() => Ok(Woken::Ended),
                Ok(_) => Ok(Woken::Readable),
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => Err(refused(
                    "a watch",
                    format!("the wait for a beat failed: {error}"),
                    true,
                )),
            };
        }
    }

    /// The first whole frame read, decoded; none until one is whole.
    fn whole_frame(&mut self) -> Result<Option<wire::Answer>, EngineError> {
        let Some(header) = self
            .read
            .get(..FRAME_HEADER_BYTES)
            .and_then(|header| <[u8; FRAME_HEADER_BYTES]>::try_from(header).ok())
        else {
            return Ok(None);
        };
        let length =
            frame_length(header).map_err(|error| refused("a watch", error.to_string(), false))?;
        let end = FRAME_HEADER_BYTES.saturating_add(length);
        let Some(body) = self.read.get(FRAME_HEADER_BYTES..end) else {
            return Ok(None);
        };
        let answer = wire::Answer::decode(body).map_err(|error| {
            refused(
                "a watch",
                format!("an answer that does not decode: {error}"),
                false,
            )
        })?;
        self.read.drain(..end);
        ContractVersion::REMOTE
            .admit(answer.version.map(ContractVersion::from))
            .context(RemoteVersionSnafu)?;
        Ok(Some(answer))
    }
}

/// The process whose beat is `status`; none where this process sees no such one, as from another
/// PID namespace: then its connection alone tells its end.
#[cfg(target_os = "linux")]
fn process_of(status: &wire::Status) -> Option<OwnedFd> {
    use agentrun_vmm_driver::discovery::{HostView as _, ProcFs};
    use rustix::process::{Pid, PidfdFlags, pidfd_open};

    let pid = u32::try_from(status.pid).ok()?;
    let held = pidfd_open(Pid::from_raw(status.pid)?, PidfdFlags::empty()).ok()?;
    // Read once the process is held, so that it is the start of that one.
    (ProcFs.start_ticks(pid)? == status.start_time).then_some(held)
}

/// A system without `pidfd`: the connection alone tells the process's end.
#[cfg(not(target_os = "linux"))]
fn process_of(_status: &wire::Status) -> Option<OwnedFd> {
    None
}

fn fetches_into(files: &[RemoteFile], into: &Path) -> Vec<wire::FetchInto> {
    files
        .iter()
        .map(|file| wire::FetchInto {
            digest: file.digest.clone(),
            size: file.size,
            path: into.join(&file.name).into_os_string().into_encoded_bytes(),
            source: file.source.map(|digest| digest.as_bytes().to_vec()),
        })
        .collect()
}

impl RemoteStore for RemoteChannel {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        let files = fetches_into(files, into);
        self.fetch_files(files, deadline_unix_ms, reader, purpose, None)
            .map_err(BoxError::new)
    }

    fn fetch_unless(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
        purpose: &FetchPurpose,
        cancel: &CancelFlag,
    ) -> Result<u64, BoxError> {
        let files = fetches_into(files, into);
        self.fetch_files(files, deadline_unix_ms, reader, purpose, Some(cancel))
            .map_err(BoxError::new)
    }

    fn import_peer(
        &self,
        import: &agentrun_node_channel::records::peer::PeerImport,
    ) -> Result<agentrun_node_channel::records::peer::PeerImported, BoxError> {
        RemoteChannel::import_peer(self, import).map_err(BoxError::new)
    }

    fn cancel_peer_import(
        &self,
        cancel: &agentrun_node_channel::records::peer::CancelPeerImport,
    ) -> Result<(), BoxError> {
        RemoteChannel::cancel_peer_import(self, cancel).map_err(BoxError::new)
    }

    fn fetch_peer_document(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerDocumentFetch,
    ) -> Result<Vec<u8>, BoxError> {
        RemoteChannel::fetch_peer_document(self, fetch).map_err(BoxError::new)
    }

    fn fetch_peer_objects(
        &self,
        fetch: &agentrun_node_channel::records::peer::PeerObjectsFetch,
    ) -> Result<agentrun_node_channel::records::peer::PeerFetched, BoxError> {
        RemoteChannel::fetch_peer_objects(self, fetch).map_err(BoxError::new)
    }

    fn flatten(
        &self,
        job: &agentrun_node_channel::records::jobs::FlattenJob,
    ) -> Result<agentrun_node_channel::records::jobs::FlattenOutcome, BoxError> {
        RemoteChannel::flatten(self, job).map_err(BoxError::new)
    }

    fn flattens(&self) -> bool {
        self.socket.exists()
    }

    fn cancel_flatten(&self, key: &str) -> Result<(), BoxError> {
        RemoteChannel::cancel_flatten(self, Some(key)).map_err(BoxError::new)
    }

    fn fill(
        &self,
        job: &agentrun_node_channel::records::jobs::HydrationJob,
    ) -> Result<agentrun_node_channel::records::jobs::HydratorOutcome, BoxError> {
        RemoteChannel::fill(self, job, FillTarget::Hydration).map_err(BoxError::new)
    }

    fn fills(&self) -> bool {
        self.socket.exists()
    }

    fn cancel_fill(&self, key: &str) -> Result<(), BoxError> {
        RemoteChannel::cancel_fill(self, key, FillTarget::Hydration).map_err(BoxError::new)
    }

    fn lacks(&self, object: &StatedObject, deadline_unix_ms: u64) -> Result<bool, BoxError> {
        self.verify_objects(std::slice::from_ref(object), deadline_unix_ms)
            .map(|holds| holds == [false])
            .map_err(BoxError::new)
    }

    fn forget(
        &self,
        ranges: &agentrun_node_channel::records::jobs::ForgetRanges,
    ) -> Result<u64, BoxError> {
        RemoteChannel::forget(self, ranges)
            .map(|forgotten| forgotten.reclaimed_bytes)
            .map_err(BoxError::new)
    }
}

/// How long a handoff's generation step is asked again while the remote process answers a
/// retryable refusal.
pub const GENERATION_RETRY_MOST: Duration = Duration::from_secs(10);

/// Publication through the remote process: each job a sandbox runs is tracked by its artifact
/// and fence, so a kill or a resume stops it.
#[derive(Debug)]
pub struct RemotePublication {
    channel: RemoteChannel,
    jobs: Mutex<AHashMap<SandboxId, Vec<(ArtifactId, u64)>>>,
    rounds: Option<super::RoundEncoder>,
}

impl RemotePublication {
    /// Publication over `channel`.
    pub fn new(channel: RemoteChannel) -> Self {
        RemotePublication {
            channel,
            jobs: Mutex::new(AHashMap::new()),
            rounds: None,
        }
    }

    /// The publication carries a running handoff's rounds, which the remote process encodes
    /// into the node's publication store as `rounds` orders them.
    pub fn with_rounds(mut self, rounds: super::RoundEncoder) -> Self {
        self.rounds = Some(rounds);
        self
    }

    /// Has the remote process carry out a running handoff's `round` or `stop` step, asked again
    /// while it answers that a later ask may pass (it restarts, or a reclaim holds its store), for
    /// at most [`GENERATION_RETRY_MOST`] and until `given_up` is raised: the step encodes by
    /// content, so a second ask answers what the first would have.
    fn generation(
        &self,
        fence: u64,
        step: &agentrun_publication::PublicationStep,
        given_up: &agentrun_publication::Stop,
    ) -> Result<
        (
            agentrun_identity::ChainIdentity,
            Option<agentrun_identity::ContentDigest>,
            Option<agentrun_publication::ChainBase>,
        ),
        BoxError,
    > {
        use agentrun_error::ErrorExt as _;
        use agentrun_publication::{FailureClass, PublicationOutcome};
        let value = serde_json::to_value(step).map_err(|error| {
            BoxError::new(EngineError::Record {
                what: "a handoff's generation step",
                error,
                location: snafu::location!(),
            })
        })?;
        let until = Instant::now() + GENERATION_RETRY_MOST;
        let refused = |reason: String, retryable: bool| EngineError::RemoteRefused {
            what: "a handoff's generation step".to_owned(),
            reason,
            retryable,
            location: snafu::location!(),
        };
        let ask = || -> Result<_, EngineError> {
            let answer = self.channel.publish(fence, &value)?;
            match serde_json::from_value::<PublicationOutcome>(answer) {
                Ok(PublicationOutcome::Generation {
                    memory_chain,
                    rootfs_chain,
                    rootfs_base,
                }) => Ok((memory_chain, rootfs_chain, rootfs_base)),
                Ok(PublicationOutcome::Failed { class, reason, .. }) => {
                    Err(refused(reason, class == FailureClass::Retryable))
                }
                Ok(other) => Err(refused(format!("answered {other:?}"), false)),
                Err(error) => Err(refused(
                    format!("an outcome that does not decode: {error}"),
                    false,
                )),
            }
        };
        let mut pause = Duration::from_millis(100);
        loop {
            match ask() {
                Err(error)
                    if error.is_retryable()
                        && !given_up.is_stopped()
                        && Instant::now() + pause < until =>
                {
                    tracing::debug!(%error, "a handoff's generation step is asked again");
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_secs(1));
                }
                answer => return answer.map_err(BoxError::new),
            }
        }
    }

    /// The jobs of `sandbox` in flight.
    pub fn jobs(&self, sandbox: &SandboxId) -> Vec<(ArtifactId, u64)> {
        self.jobs.lock().get(sandbox).cloned().unwrap_or_default()
    }
}

impl Publication for RemotePublication {
    fn encodes_rounds(&self) -> bool {
        self.rounds.is_some()
    }

    fn holds_chain(&self, chain: agentrun_identity::ChainIdentity) -> bool {
        self.rounds
            .as_ref()
            .is_some_and(|rounds| rounds.holds(chain))
    }

    fn encode_round(
        &self,
        round: &super::RoundEncode<'_>,
    ) -> Result<super::EncodedRound, BoxError> {
        let Some(rounds) = &self.rounds else {
            return Err(BoxError::new(crate::error::EngineError::Unsupported {
                what: "a round's encode on a node that encodes no round".to_owned(),
                location: snafu::location!(),
            }));
        };
        let step = agentrun_publication::PublicationStep::Round(Box::new(rounds.order(round)));
        let (memory_chain, rootfs_chain, rootfs_base) =
            self.generation(u64::from(round.round), &step, round.given_up)?;
        Ok(super::EncodedRound {
            memory_chain: agentrun_identity::ContentDigest::from_bytes(*memory_chain.as_bytes()),
            rootfs_chain,
            rootfs_base,
        })
    }

    fn encode_stop(
        &self,
        stop: &super::StopEncode<'_>,
    ) -> Result<agentrun_identity::ChainIdentity, BoxError> {
        let Some(rounds) = &self.rounds else {
            return Err(BoxError::new(crate::error::EngineError::Unsupported {
                what: "a stop's encode on a node that encodes no round".to_owned(),
                location: snafu::location!(),
            }));
        };
        let step = agentrun_publication::PublicationStep::Stop(Box::new(rounds.stop_order(stop)));
        // A stopped guest waits for it: only its deadline ends the ask.
        self.generation(0, &step, &agentrun_publication::Stop::new())
            .map(|(chain, ..)| chain)
    }

    fn stop(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let jobs = self.jobs.lock().remove(&sandbox).unwrap_or_default();
        for (artifact, fence) in jobs {
            self.channel
                .cancel_publication(artifact, fence)
                .map_err(BoxError::new)?;
        }
        Ok(())
    }

    fn publish(
        &self,
        sandbox: SandboxId,
        artifact: ArtifactId,
        fence: u64,
        step: &serde_json::Value,
    ) -> Result<serde_json::Value, BoxError> {
        self.jobs
            .lock()
            .entry(sandbox)
            .or_default()
            .push((artifact, fence));
        let outcome = self.channel.publish(fence, step);
        if let Some(jobs) = self.jobs.lock().get_mut(&sandbox) {
            jobs.retain(|job| *job != (artifact, fence));
        }
        outcome.map_err(BoxError::new)
    }

    fn acknowledge(&self, artifact: ArtifactId, fence: u64) -> Result<(), BoxError> {
        self.channel
            .acknowledge_publication(artifact, fence)
            .map_err(BoxError::new)
    }

    fn cancel(&self, artifact: ArtifactId, fence: u64) -> Result<(), BoxError> {
        self.channel
            .cancel_publication(artifact, fence)
            .map_err(BoxError::new)
    }

    fn abort_uploads(
        &self,
        uploads: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), BoxError> {
        self.channel
            .abort_uploads(uploads.clone())
            .map_err(BoxError::new)
    }
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
