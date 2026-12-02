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
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, SandboxId, TenantId};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use ahash::AHashMap;
use parking_lot::Mutex;
use prost::Message;

use crate::error::EngineError;
use crate::subsystems::Publication;

/// The bound of an answer.
pub const ANSWER_BOUND: Duration = Duration::from_secs(5);
/// The bound of a cancel's answer.
pub const CANCEL_BOUND: Duration = Duration::from_secs(30);
/// How long past a caller's deadline the client waits for the remote process's reason.
pub const PAST_DEADLINE: Duration = Duration::from_secs(5);
/// The longest the client waits for an answer: a deadline is read at most a day ahead.
pub const LONGEST_WAIT: Duration = Duration::from_secs(24 * 3_600);
/// The bound of a publication step's outcome where the caller names none.
pub const STEP_BOUND: Duration = Duration::from_secs(30 * 60);

/// One file of a closure the node fetches: the object's digest and size, and its name in the
/// checkpoint directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    /// The object's content digest, as the origin names it.
    pub digest: String,
    /// The object's size in bytes.
    pub size: u64,
    /// The file's name in the checkpoint directory.
    pub name: String,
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
pub trait RemoteStore: Send + Sync {
    /// Fetches `files` into the directory `into` before `deadline_unix_ms`, reading for
    /// `reader`; answers the bytes fetched. At the deadline the fetch stops, removes what it
    /// began and is refused retryably.
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
    ) -> Result<u64, BoxError>;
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
}

fn refused(what: &str, reason: impl Into<String>, retryable: bool) -> EngineError {
    EngineError::RemoteRefused {
        what: what.to_owned(),
        reason: reason.into(),
        retryable,
        location: snafu::location!(),
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl RemoteChannel {
    /// The client of the channel at `socket` (`<run_dir>/remote.sock`).
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        RemoteChannel {
            socket: socket.into(),
        }
    }

    /// The channel's socket.
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    fn connect(&self, what: &str) -> Result<UnixStream, EngineError> {
        UnixStream::connect(&self.socket)
            .map_err(|error| refused(what, format!("the remote process is down: {error}"), true))
    }

    fn read_answer(
        stream: &mut UnixStream,
        what: &str,
        until: Instant,
    ) -> Result<wire::Answer, EngineError> {
        // A deadline is clamped to at most a day ahead, as the remote process reads one.
        let left = until
            .saturating_duration_since(Instant::now())
            .min(LONGEST_WAIT);
        if left.is_zero() {
            return Err(refused(what, "the remote process missed its bound", true));
        }
        // A peer that closed after its answer makes some systems refuse the option; what it
        // sent is read all the same, and a closed connection reads as its end.
        let _ = stream.set_read_timeout(Some(left));
        let mut header = [0u8; FRAME_HEADER_BYTES];
        stream.read_exact(&mut header).map_err(|error| {
            refused(
                what,
                format!("the remote process did not answer: {error}"),
                true,
            )
        })?;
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
        let mut answer = Self::read_answer(&mut stream, what, Instant::now() + bound)?;
        if matches!(answer.answer, Some(wire::answer::Answer::Accepted(_))) {
            let until = Instant::now() + outcome_bound.min(LONGEST_WAIT);
            answer = Self::read_answer(&mut stream, what, until)?;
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

    /// Fetches objects from the durable origin into files, before `deadline_unix_ms`.
    pub fn fetch_files(
        &self,
        files: Vec<wire::FetchInto>,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
    ) -> Result<u64, EngineError> {
        let left = Duration::from_millis(deadline_unix_ms.saturating_sub(now_unix_ms()));
        match self.exchange(
            "a fetch",
            wire::request::Request::FetchFiles(wire::FetchFiles {
                files,
                deadline_unix_millis: deadline_unix_ms,
                reader: reader.map(|tenant| tenant.to_string()),
            }),
            ANSWER_BOUND,
            left + PAST_DEADLINE,
        )? {
            wire::answer::Answer::Fetched(fetched) => Ok(fetched.bytes),
            other => Err(refused("a fetch", format!("answered {other:?}"), false)),
        }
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

impl RemoteStore for RemoteChannel {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        deadline_unix_ms: u64,
        reader: Option<TenantId>,
    ) -> Result<u64, BoxError> {
        let files = files
            .iter()
            .map(|file| wire::FetchInto {
                digest: file.digest.clone(),
                size: file.size,
                path: into.join(&file.name).into_os_string().into_encoded_bytes(),
                source: None,
            })
            .collect();
        self.fetch_files(files, deadline_unix_ms, reader)
            .map_err(BoxError::new)
    }
}

/// Publication through the remote process: each job a sandbox runs is tracked by its artifact
/// and fence, so a kill or a resume stops it.
#[derive(Debug)]
pub struct RemotePublication {
    channel: RemoteChannel,
    jobs: Mutex<AHashMap<SandboxId, Vec<(ArtifactId, u64)>>>,
}

impl RemotePublication {
    /// Publication over `channel`.
    pub fn new(channel: RemoteChannel) -> Self {
        RemotePublication {
            channel,
            jobs: Mutex::new(AHashMap::new()),
        }
    }

    /// The jobs of `sandbox` in flight.
    pub fn jobs(&self, sandbox: &SandboxId) -> Vec<(ArtifactId, u64)> {
        self.jobs.lock().get(sandbox).cloned().unwrap_or_default()
    }
}

impl Publication for RemotePublication {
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
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
