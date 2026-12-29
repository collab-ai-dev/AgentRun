//! One turn of an upload: encode a version, ask the control store whether it would record it,
//! send what is new, and commit.
//!
//! The record comes last, and it decides: a version is durable from the answer of the control
//! store on, and not before. A turn that failed begins again where it failed. What it encoded,
//! that the version fits the quota, and which objects have arrived stay in memory for the next
//! one, so an origin that is away for an hour costs one encode. All of it is forgotten when
//! another version has the turn and when the process ends; then the question before the sending
//! says whether an earlier commit was applied after all, and nothing is sent twice.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_artifact_format::{DiskChainDocument, Frozen, ObjectName};
use agentrun_chains::versions::UPLOAD_DIR;
use agentrun_error::BoxError;
use agentrun_identity::{CopyId, DiskVersionId, ObjectDigest, Uuid};
use agentrun_publication::block_set::BlockSet;
use agentrun_publication::retry::Jitter;
use agentrun_publication::store::PublicationStore;
use agentrun_publication::version::{
    Earlier, EncodeFailure, KnownLayer, VersionDisk, VersionEncoder, VersionPlan, encode_failure,
};
use agentrun_publication::{Compression, PublicationError, Stop};
use parking_lot::Mutex;

use super::record::{
    DurableChain, DurableLayer, UploadRefused, VersionRecord, blocks_name, document_name,
};
use super::schedule::{Failure, Schedule, Turn};
use super::store::{VersionStore, unlink};
use super::uploads::{SentChain, UploadFiles};

/// How long after its sending a commit may be applied.
pub const COMMIT_VALID: Duration = Duration::from_secs(300);

/// The store of an upload's encoded objects, in the upload's own directory.
pub const STAGED_STORE: &str = "store";

/// How often a layer of an earlier version may have no copy at the origin before the chain
/// begins anew. A collector that has condemned it asks this node, which claims it, and then the
/// copy is there again; one that the origin has lost does not come back.
const ABSENT: u32 = 4;

/// How often the objects of one version are stored again under new copies.
const STALE: u32 = 3;

/// The bound of one object's upload, whatever its size.
const SEND_BOUND: Duration = Duration::from_secs(600);

/// The slowest upload that is waited for past [`SEND_BOUND`].
const SEND_BYTES_PER_SEC: u64 = 4 << 20;

/// An object of a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitObject {
    /// Its name.
    pub name: ObjectName,
    /// Its size.
    pub bytes: u64,
    /// The copy of it at the origin; none in the question before the sending.
    pub copy: Option<CopyId>,
    /// Whether this upload stored the copy.
    pub new: bool,
}

/// What the control store is asked to record.
#[derive(Clone, Debug)]
pub struct VersionCommit<'a> {
    /// The version, as its store has it now.
    pub version: &'a VersionRecord,
    /// Its chain document.
    pub document: ObjectDigest,
    /// The document and every layer that it names.
    pub objects: Vec<CommitObject>,
    /// Until when the store may apply it, by the store's clock.
    pub not_after_ms: u64,
    /// Whether the objects are at the origin. Without it nothing is written, and the answer says
    /// whether the version would be recorded.
    pub sent: bool,
}

/// What the control store answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitAnswer {
    /// The version is recorded, with this document: that of an earlier try, where it is another.
    Committed {
        /// The recorded document.
        document: ObjectDigest,
    },
    /// It would be recorded.
    Fits,
    /// The tenant's quota has no room for it.
    OverQuota,
    /// The version was deleted.
    Deleted,
    /// The version's end time has passed.
    Expired,
    /// The commit came after the time until which it may be applied.
    Late {
        /// The store's clock.
        store_time_ms: u64,
    },
    /// This run of the node is not admitted any more.
    Superseded,
    /// These objects have no usable copy where the commit named one.
    StaleCopies(Vec<String>),
    /// The sandbox of the version is another node's.
    Foreign,
}

/// The node's calls to its cell for the versions that are to be durable. An error is no answer:
/// nobody knows then what the cell has.
pub trait VersionAuthority: Send + Sync {
    /// Whether the node has a cell and an origin for versions.
    fn available(&self) -> bool;
    /// Asks for the record of a version.
    fn commit(&self, commit: &VersionCommit<'_>) -> Result<CommitAnswer, BoxError>;
    /// The copy of each of `names` that is at the origin, where one is.
    fn present(&self, names: &[ObjectName]) -> Result<Vec<Option<CopyId>>, BoxError>;
}

/// A node that keeps every version to itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoVersionAuthority;

impl VersionAuthority for NoVersionAuthority {
    fn available(&self) -> bool {
        false
    }

    fn commit(&self, _commit: &VersionCommit<'_>) -> Result<CommitAnswer, BoxError> {
        Err(no_cell())
    }

    fn present(&self, _names: &[ObjectName]) -> Result<Vec<Option<CopyId>>, BoxError> {
        Err(no_cell())
    }
}

fn no_cell() -> BoxError {
    BoxError::new(crate::error::EngineError::invalid(
        "the node records no disk versions at a cell",
    ))
}

/// A send that did not end with the object at the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendRefused {
    /// Whether only an operator ends it.
    pub operator: bool,
    /// Why.
    pub reason: String,
}

/// Where the objects of versions go.
pub trait VersionOrigin: Send + Sync {
    /// Stores the file at `path`, of `size` bytes, under `key`. An upload of the same key that
    /// stopped on its way goes on where it stopped.
    fn send(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        digest: &str,
        bound: Duration,
    ) -> Result<(), SendRefused>;
    /// Gives up what stands open of the uploads of `keys`: nobody sends them again.
    fn let_go(&self, keys: &[String]);
}

/// The room on the disk that an encode writes to.
pub trait Room: Send + Sync {
    /// Reserves `bytes` under `dir` until the answer is dropped; `None` where there is no room.
    fn hold<'a>(&'a self, dir: &Path, bytes: u64) -> Option<Box<dyn std::fmt::Debug + 'a>>;
}

impl Room for crate::ledger::MaintenanceLedger {
    fn hold<'a>(&'a self, dir: &Path, bytes: u64) -> Option<Box<dyn std::fmt::Debug + 'a>> {
        let need = crate::ledger::Need {
            staging: 0,
            output: bytes,
            pins: Vec::new(),
        };
        let charge = self.background(dir, &need).ok()?;
        Some(Box::new(charge))
    }
}

/// What the turns of every store share.
#[derive(Clone, Copy)]
pub struct Uploader<'a> {
    /// The control store.
    pub cell: &'a dyn VersionAuthority,
    /// The origin.
    pub origin: &'a dyn VersionOrigin,
    /// The disk that takes what is encoded.
    pub room: &'a dyn Room,
    /// The wall clock, in Unix milliseconds.
    pub now_ms: &'a (dyn Fn() -> u64 + Sync),
    /// The producer build that the documents name.
    pub producer: &'a str,
    /// How the layers are stored.
    pub compression: Compression,
    /// The stop of this turn.
    pub stop: &'a Stop,
    /// Told which version has the turn, before anything of it is read.
    pub began: &'a (dyn Fn(DiskVersionId) + Sync),
}

impl std::fmt::Debug for Uploader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Uploader")
            .field("producer", &self.producer)
            .field("compression", &self.compression)
            .finish_non_exhaustive()
    }
}

/// How the upload of a version ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It is durable.
    Durable,
    /// The tenant's quota has no room for it: it stays on this node.
    OverQuota,
    /// A file of it is lost or its content is refused: it stays on this node as it is.
    Failed,
    /// It has ended: deleted by its tenant, or past its end time.
    Deleted,
}

/// What a turn did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turned {
    /// The version that had it, and how its upload ended where it did.
    pub version: Option<(DiskVersionId, Option<Ended>)>,
    /// Why it did not get further, and what kind of a failure that is.
    pub failed: Option<(Failure, String)>,
    /// When the store has its next turn; none where no version waits.
    pub next_ms: Option<u64>,
}

/// Why a turn stopped before its version was settled.
#[derive(Debug)]
enum Halt {
    /// It failed.
    Failed(Failure, String),
    /// It was told to stop, or its version does not wait any more.
    Stopped,
}

impl Halt {
    fn wait(why: impl std::fmt::Display) -> Halt {
        Halt::Failed(Failure::Wait, why.to_string())
    }

    fn encode(why: impl std::fmt::Display) -> Halt {
        Halt::Failed(Failure::Encode, why.to_string())
    }
}

/// What one version has at the origin or on its way there.
#[derive(Debug)]
struct Piece {
    name: ObjectName,
    bytes: u64,
    /// The encoded file; none for a layer of an earlier version, which is at the origin.
    file: Option<PathBuf>,
    copy: Option<CopyId>,
    /// Whether this upload stored the copy.
    new: bool,
    arrived: bool,
}

/// An encoded version: what the next turn finds of this one.
#[derive(Debug)]
struct Staged {
    version: DiskVersionId,
    dir: PathBuf,
    document: ObjectDigest,
    sent: SentChain,
    pieces: Vec<Piece>,
    /// The control store said that it would record it.
    fits: bool,
    absent: u32,
    stale: u32,
}

/// The uploads of one store between their turns.
#[derive(Debug, Default)]
pub struct UploadState {
    schedule: Schedule,
    staged: Option<Staged>,
    /// The version whose chain begins anew: a layer of the earlier one is gone.
    anew: Option<DiskVersionId>,
    /// How far the store's clock is ahead of the node's, as its last refusal told.
    ahead_ms: i64,
    jitter: Jitter,
}

impl UploadState {
    /// When an event of the store may have its next turn: now, or at the end of a wait that a
    /// failure set.
    pub fn wake_at(&self, now_ms: u64) -> u64 {
        self.schedule.wake_at(now_ms)
    }

    /// Whether a version is encoded and on its way.
    pub(crate) fn is_staged(&self) -> bool {
        self.staged.is_some()
    }

    /// The turn of `version` failed, for the tests of who keeps this; answers the next one.
    #[cfg(test)]
    pub(crate) fn fail_for_test(
        &mut self,
        version: DiskVersionId,
        failure: Failure,
        now_ms: u64,
    ) -> u64 {
        self.schedule.failed(version, failure, now_ms, 0.5)
    }

    /// One turn for the store: the version whose turn it is goes as far as it gets.
    pub fn turn(&mut self, store: &Mutex<VersionStore>, up: &Uploader<'_>) -> Turned {
        let now = (up.now_ms)();
        let waiting = store.lock().waiting(now);
        let version = match self.schedule.turn(&waiting, now) {
            Turn::Of(version) => version,
            idle => {
                // The staged files of a version that waits still are kept for it.
                self.drop_staged_unless(up, |staged| waiting.contains(&staged));
                return Turned {
                    version: None,
                    failed: None,
                    next_ms: match idle {
                        Turn::At(at) => Some(at),
                        _ => None,
                    },
                };
            }
        };
        self.drop_staged_unless(up, |staged| staged == version);
        (up.began)(version);
        let done = self.advance(store, up, version);
        let gone = store.lock().drain_gone();
        unlink(gone);
        let now = (up.now_ms)();
        let (ended, failed) = match done {
            Ok(ended) => {
                self.schedule.ended(version);
                (Some(ended), None)
            }
            Err(Halt::Failed(failure, reason)) => {
                self.schedule
                    .failed(version, failure, now, self.jitter.draw());
                (None, Some((failure, reason)))
            }
            Err(Halt::Stopped) => (None, None),
        };
        let waiting = store.lock().waiting(now);
        self.drop_staged_unless(up, |staged| waiting.contains(&staged));
        Turned {
            version: Some((version, ended)),
            failed,
            next_ms: match self.schedule.turn(&waiting, now) {
                Turn::Of(_) => Some(now),
                Turn::At(at) => Some(at),
                Turn::Nobody => None,
            },
        }
    }

    /// Lets go of what is staged, for a store that ends or a process that stops.
    pub fn let_go(&mut self, up: &Uploader<'_>) {
        self.drop_staged_unless(up, |_| false);
    }

    fn drop_staged_unless(&mut self, up: &Uploader<'_>, keep: impl FnOnce(DiskVersionId) -> bool) {
        let Some(staged) = self.staged.take() else {
            return;
        };
        if keep(staged.version) {
            self.staged = Some(staged);
            return;
        }
        let open: Vec<String> = staged
            .pieces
            .iter()
            .filter(|piece| !piece.arrived)
            .filter_map(Piece::key)
            .collect();
        if !open.is_empty() {
            up.origin.let_go(&open);
        }
        remove_dir(&staged.dir);
    }

    fn advance(
        &mut self,
        store: &Mutex<VersionStore>,
        up: &Uploader<'_>,
        version: DiskVersionId,
    ) -> Result<Ended, Halt> {
        loop {
            if up.stop.is_stopped() {
                return Err(Halt::Stopped);
            }
            if self.staged.is_none() {
                match encode(store, up, version, self.anew == Some(version))? {
                    Some(staged) => self.staged = Some(staged),
                    None => {
                        let given = store.lock().give_up(version, UploadRefused::Failed);
                        return given.map(|_| Ended::Failed).map_err(Halt::encode);
                    }
                }
                self.schedule.encoded(version);
            }
            let Some(staged) = self.staged.as_mut() else {
                return Err(Halt::Stopped);
            };
            if !staged.fits {
                let Some(record) = store.lock().version(version).cloned() else {
                    return Err(Halt::Stopped);
                };
                let answer = ask(up, staged, &record, false, self.ahead_ms)?;
                if answer == CommitAnswer::Fits {
                    staged.fits = true;
                } else if let Some(ended) = self.settle(store, up, version, answer)? {
                    return Ok(ended);
                } else {
                    continue;
                }
            }
            let Some(staged) = self.staged.as_mut() else {
                continue;
            };
            if !find_present(up, staged)? {
                self.begin_anew(up, version);
                continue;
            }
            let sent = send(up, staged)?;
            if sent {
                self.schedule.sent();
            }
            // Labels, `keep` and the end time are those of now, and from here until the answer
            // no call changes them.
            let Some(record) = store.lock().begin_commit(version) else {
                return Err(Halt::Stopped);
            };
            let Some(staged) = self.staged.as_ref() else {
                continue;
            };
            let answer = ask(up, staged, &record, true, self.ahead_ms)?;
            if answer == CommitAnswer::Fits {
                // It says nothing about this commit: as no answer.
                return Err(Halt::wait(
                    "the cell answered a commit with a question's answer",
                ));
            }
            if let Some(ended) = self.settle(store, up, version, answer)? {
                return Ok(ended);
            }
        }
    }

    /// What an answer of the control store means for the version. `None` where the turn goes on.
    fn settle(
        &mut self,
        store: &Mutex<VersionStore>,
        up: &Uploader<'_>,
        version: DiskVersionId,
        answer: CommitAnswer,
    ) -> Result<Option<Ended>, Halt> {
        let mut store = store.lock();
        // Whatever it says, nobody has to wait for it any more.
        store.commit_ended(version);
        let staged = self.staged.as_ref();
        match answer {
            CommitAnswer::Fits => Ok(None),
            CommitAnswer::Committed { document } => {
                let recorded = match staged.filter(|staged| staged.document == document) {
                    Some(staged) => store.recorded(version, &staged.sent),
                    // An earlier try was recorded: the layer that is staged now is in no record.
                    None => store.recorded_before(version, &document.to_string()),
                };
                recorded
                    .map(|here| Some(if here { Ended::Durable } else { Ended::Deleted }))
                    .map_err(Halt::wait)
            }
            CommitAnswer::OverQuota => store
                .give_up(version, UploadRefused::OverQuota)
                .map(|_| Some(Ended::OverQuota))
                .map_err(Halt::wait),
            CommitAnswer::Foreign => {
                tracing::error!(%version, "the cell says that the sandbox of a disk version is another node's: the version stays here and is not made durable");
                store
                    .give_up(version, UploadRefused::Failed)
                    .map(|_| Some(Ended::Failed))
                    .map_err(Halt::wait)
            }
            CommitAnswer::Deleted | CommitAnswer::Expired => match store.version(version) {
                Some(_) => store
                    .delete(version)
                    .map(|_| Some(Ended::Deleted))
                    .map_err(Halt::wait),
                None => Ok(Some(Ended::Deleted)),
            },
            CommitAnswer::Late { store_time_ms } => {
                let ahead = i128::from(store_time_ms) - i128::from((up.now_ms)());
                self.ahead_ms = i64::try_from(ahead).unwrap_or(0);
                Err(Halt::wait("the commit came too late by the store's clock"))
            }
            CommitAnswer::Superseded => Err(Halt::Failed(
                Failure::Operator,
                "this run of the node is not admitted any more".to_owned(),
            )),
            CommitAnswer::StaleCopies(names) => {
                drop(store);
                let Some(staged) = self.staged.as_mut() else {
                    return Ok(None);
                };
                staged.stale += 1;
                if staged.stale > STALE {
                    return Err(Halt::Failed(
                        Failure::Send,
                        "the copies of its objects were taken again and again".to_owned(),
                    ));
                }
                let mut below = false;
                for name in &names {
                    let piece =
                        (staged.pieces.iter_mut()).find(|piece| piece.name.to_string() == *name);
                    match piece {
                        Some(piece) if piece.file.is_some() => {
                            piece.copy = None;
                            piece.new = false;
                            piece.arrived = false;
                        }
                        _ => below = true,
                    }
                }
                if below || names.is_empty() {
                    self.begin_anew(up, version);
                }
                Ok(None)
            }
        }
    }

    /// The next encode of `version` is of the whole disk: this node has only the block sets of
    /// the layers below, and cannot send them again.
    fn begin_anew(&mut self, up: &Uploader<'_>, version: DiskVersionId) {
        tracing::warn!(%version, "a layer that a disk version stands on is not at the origin: the whole disk is sent");
        self.anew = Some(version);
        self.drop_staged_unless(up, |_| false);
    }
}

impl Piece {
    fn key(&self) -> Option<String> {
        self.copy
            .as_ref()
            .map(|copy| format!("objects/{}.{copy}", self.name))
    }
}

fn ask(
    up: &Uploader<'_>,
    staged: &Staged,
    record: &VersionRecord,
    sent: bool,
    ahead_ms: i64,
) -> Result<CommitAnswer, Halt> {
    let valid = u64::try_from(COMMIT_VALID.as_millis()).unwrap_or(u64::MAX);
    let commit = VersionCommit {
        version: record,
        document: staged.document,
        objects: staged
            .pieces
            .iter()
            .map(|piece| CommitObject {
                name: piece.name,
                bytes: piece.bytes,
                copy: piece.copy.filter(|_| sent),
                new: sent && piece.new,
            })
            .collect(),
        not_after_ms: (up.now_ms)()
            .saturating_add_signed(ahead_ms)
            .saturating_add(valid),
        sent,
    };
    up.cell.commit(&commit).map_err(Halt::wait)
}

/// Finds the copies of what is at the origin already: the layers of the earlier version, and a
/// document that it has too. `false` where a layer is not there any more.
fn find_present(up: &Uploader<'_>, staged: &mut Staged) -> Result<bool, Halt> {
    let asked: Vec<usize> = (staged.pieces.iter().enumerate())
        .filter(|(_, piece)| piece.copy.is_none())
        .filter(|(_, piece)| piece.file.is_none() || matches!(piece.name, ObjectName::Content(_)))
        .map(|(place, _)| place)
        .collect();
    if asked.is_empty() {
        return Ok(true);
    }
    let names: Vec<ObjectName> = asked.iter().map(|at| staged.pieces[*at].name).collect();
    let copies = up.cell.present(&names).map_err(Halt::wait)?;
    if copies.len() != names.len() {
        return Err(Halt::wait(
            "the cell answered for another number of objects",
        ));
    }
    let mut absent = false;
    for (place, copy) in asked.into_iter().zip(copies) {
        let piece = &mut staged.pieces[place];
        match copy {
            Some(copy) => {
                piece.copy = Some(copy);
                piece.new = false;
                piece.arrived = true;
            }
            None => absent |= piece.file.is_none(),
        }
    }
    if !absent {
        return Ok(true);
    }
    staged.absent += 1;
    if staged.absent >= ABSENT {
        return Ok(false);
    }
    Err(Halt::wait(
        "a layer of the earlier version has no copy at the origin now",
    ))
}

/// Sends what has not arrived, the document last. Answers whether anything was sent.
fn send(up: &Uploader<'_>, staged: &mut Staged) -> Result<bool, Halt> {
    let mut sent = false;
    for piece in &mut staged.pieces {
        if up.stop.is_stopped() {
            return Err(Halt::Stopped);
        }
        let Some(file) = piece.file.as_ref().filter(|_| !piece.arrived) else {
            continue;
        };
        piece.copy.get_or_insert_with(CopyId::new_v7);
        piece.new = true;
        let Some(key) = piece.key() else { continue };
        let digest = match &piece.name {
            ObjectName::Content(digest) => digest.to_string(),
            ObjectName::Assigned(_) => String::new(),
        };
        let bound = SEND_BOUND + Duration::from_secs(piece.bytes / SEND_BYTES_PER_SEC);
        up.origin
            .send(&key, file, piece.bytes, &digest, bound)
            .map_err(|refused| {
                let failure = if refused.operator {
                    Failure::Operator
                } else {
                    Failure::Send
                };
                Halt::Failed(failure, refused.reason)
            })?;
        piece.arrived = true;
        sent = true;
    }
    Ok(sent)
}

/// Encodes `version` into a directory of its own under `upload/`. `None` where no try can: a
/// file of it is gone, or its content is refused with nothing below it.
fn encode(
    store: &Mutex<VersionStore>,
    up: &Uploader<'_>,
    version: DiskVersionId,
    whole: bool,
) -> Result<Option<Staged>, Halt> {
    let uploads = store.lock().dir().file(UPLOAD_DIR);
    // What an earlier process staged is of no use: its layer has a name that no record knows.
    clear(&uploads);
    let dir = uploads.join(Uuid::now_v7().to_string());
    let files = dir.join("files");
    // Only these two: `upload/` itself goes when the last version that waits has gone.
    let made = std::fs::create_dir(&dir).and_then(|()| std::fs::create_dir(&files));
    let staged = made.map_err(Halt::encode).and_then(|()| {
        let laid = store.lock().lay_out_upload(version, &files);
        match laid {
            Ok(Some(laid)) => encode_files(up, version, &dir, &laid, whole),
            Ok(None) => Err(Halt::Stopped),
            Err(error) if is_not_there(&error) => {
                tracing::error!(%version, %error, "a file of a disk version is gone: it cannot be made durable");
                Ok(None)
            }
            Err(error) => Err(Halt::encode(error)),
        }
    });
    if !matches!(staged, Ok(Some(_))) {
        remove_dir(&dir);
    }
    // A delete of the version takes `upload/` away under the encode: that is no failure of it.
    if store.lock().version(version).is_none_or(|v| !v.uploading()) {
        return Err(Halt::Stopped);
    }
    staged
}

fn encode_files(
    up: &Uploader<'_>,
    version: DiskVersionId,
    dir: &Path,
    laid: &UploadFiles,
    whole: bool,
) -> Result<Option<Staged>, Halt> {
    let mut earlier = laid.earlier.as_ref().filter(|_| !whole).and_then(|(head, chain)| {
        read_earlier(&laid.dir, head, chain)
            .inspect_err(|reason| {
                tracing::warn!(%version, reason, "the last upload of a disk cannot be read: the whole disk is sent");
            })
            .ok()
    });
    loop {
        let encoded = encode_over(up, version, dir, laid, earlier.as_ref());
        let error = match encoded {
            Ok(staged) => return staged.map(Some),
            Err(error) => error,
        };
        match encode_failure(&error) {
            EncodeFailure::Stopped => return Err(Halt::Stopped),
            EncodeFailure::NoRoom => return Err(Halt::wait(error)),
            EncodeFailure::Failed => return Err(Halt::encode(error)),
            EncodeFailure::Gone | EncodeFailure::Invalid if earlier.is_some() => {
                tracing::warn!(%version, %error, "a disk version cannot be encoded over the one before: the whole disk is sent");
                earlier = None;
            }
            EncodeFailure::Gone | EncodeFailure::Invalid => {
                tracing::error!(%version, %error, "a disk version cannot be encoded: it cannot be made durable");
                return Ok(None);
            }
        }
    }
}

/// The version that the origin has, as the encoder reads it.
struct Before {
    head: String,
    document: Frozen<DiskChainDocument>,
    chain: DurableChain,
    layers: Vec<KnownLayer>,
}

fn read_earlier(files: &Path, head: &str, chain: &DurableChain) -> Result<Before, String> {
    let name = document_name(&chain.document);
    let bytes = std::fs::read(files.join(&name)).map_err(|error| format!("{name}: {error}"))?;
    let document = DiskChainDocument::decode(&bytes).map_err(|error| format!("{name}: {error}"))?;
    let layers = chain
        .layers
        .iter()
        .map(|layer| KnownLayer {
            level: layer.level,
            // A set that cannot be read costs a join, and no upload.
            blocks: layer.blocks.as_ref().and_then(|blocks| {
                let name = blocks_name(blocks);
                let read = std::fs::read(files.join(&name)).map_err(|error| error.to_string());
                read.and_then(|bytes| BlockSet::decode(&bytes).map_err(|error| error.to_string()))
                    .inspect_err(|error| {
                        tracing::warn!(
                            name,
                            error,
                            "which blocks a layer has cannot be read: nothing joins it"
                        );
                    })
                    .ok()
            }),
        })
        .collect();
    Ok(Before {
        head: head.to_owned(),
        document,
        chain: chain.clone(),
        layers,
    })
}

type Encoded = Result<Result<Staged, Halt>, PublicationError>;

fn encode_over(
    up: &Uploader<'_>,
    version: DiskVersionId,
    dir: &Path,
    laid: &UploadFiles,
    before: Option<&Before>,
) -> Encoded {
    let staging = PublicationStore::open(&dir.join(STAGED_STORE))?;
    let disk = VersionDisk {
        dir: &laid.dir,
        head: &laid.head,
        base: &laid.base,
    };
    let earlier = before.map(|before| Earlier {
        document: &before.document,
        head: &before.head,
        layers: &before.layers,
    });
    let plan = VersionPlan::new(&disk, earlier.as_ref(), up.stop)?;
    let Some(_room) = up.room.hold(dir, plan.staged_bound()) else {
        return Ok(Err(Halt::wait(
            "the node's disk has no room for the encoded layer",
        )));
    };
    let encoder = VersionEncoder {
        store: &staging,
        compression: up.compression,
        tenant: version.sandbox().tenant(),
        producer: up.producer,
        stop: up.stop,
    };
    let encoded = encoder.encode(&plan, earlier.as_ref())?;
    // What the store takes over once the version is recorded.
    let document = ObjectDigest::from_bytes(*encoded.document.identity().as_bytes());
    let mut files = vec![(
        document_name(&document.to_string()),
        staging.object_path(&encoded.document_object.name),
    )];
    let mut layers: Vec<DurableLayer> = before
        .map(|before| before.chain.layers[..encoded.kept].to_vec())
        .unwrap_or_default();
    let mut pieces: Vec<Piece> = encoded.document.lowers[..encoded.kept]
        .iter()
        .map(|layer| Piece {
            name: layer.name,
            bytes: layer.encoded_size,
            file: None,
            copy: None,
            new: false,
            arrived: true,
        })
        .collect();
    if let Some(new) = &encoded.layer {
        let set = new.blocks.encode();
        let blocks = ObjectDigest::of_bytes(&set).to_string();
        let path = dir.join(blocks_name(&blocks));
        if let Err(error) = std::fs::write(&path, &set) {
            return Ok(Err(Halt::encode(error)));
        }
        files.push((blocks_name(&blocks), path));
        layers.push(DurableLayer {
            level: new.level,
            blocks: Some(blocks),
        });
        pieces.push(Piece {
            name: new.layer.name,
            bytes: new.layer.encoded_size,
            file: Some(staging.object_path(&new.layer.name)),
            copy: None,
            new: false,
            arrived: false,
        });
    }
    pieces.push(Piece {
        name: encoded.document_object.name,
        bytes: encoded.document_object.size,
        file: Some(staging.object_path(&encoded.document_object.name)),
        copy: None,
        new: false,
        arrived: false,
    });
    // The links have done their work, and would keep the blocks of files that folds replace.
    remove_dir(&laid.dir);
    Ok(Ok(Staged {
        version,
        dir: dir.to_path_buf(),
        document,
        sent: SentChain {
            chain: DurableChain {
                document: document.to_string(),
                layers,
            },
            files,
        },
        pieces,
        fits: false,
        absent: 0,
        stale: 0,
    }))
}

fn is_not_there(error: &super::error::VersionError) -> bool {
    match error {
        super::error::VersionError::Chain { source, .. } => {
            source.raw_os_error().is_some_and(|code| {
                std::io::Error::from_raw_os_error(code).kind() == std::io::ErrorKind::NotFound
            })
        }
        _ => false,
    }
}

fn clear(uploads: &Path) {
    let Ok(entries) = std::fs::read_dir(uploads) else {
        return;
    };
    for entry in entries.flatten() {
        remove_dir(&entry.path());
    }
}

fn remove_dir(dir: &Path) {
    if let Err(error) = std::fs::remove_dir_all(dir)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(dir = %dir.display(), %error, "what an upload staged was not removed; the next encode of its store removes it");
    }
}

#[cfg(test)]
#[path = "turn.test.rs"]
mod tests;
