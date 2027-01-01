//! Durable publication jobs: a checkpoint the node holds made durable in its origin, one job per
//! artifact, each a row of the node database (`publication_intents`) that survives a restart.
//!
//! A job runs two steps through the remote process, `encode` then `send`, each under the job's
//! fence. The row records the step owed and its fence before the step is ordered, and the step's
//! outcome before the remote process is told to forget it: a step ordered again under the same
//! fence (a lost answer, a restart) is answered the outcome the remote process recorded, and a
//! step tried again after a failure runs under the next fence, so it runs anew. A retryable
//! failure waits the retry time, jittered over half to one and a half of it; a blocked one waits
//! for an operator, asked again every reprobe time and at once after a restart; a terminal one
//! ends the job `failed`. At most `publication.concurrent_jobs` jobs run at once; a job that waits
//! out a retry holds no turn, and an ensure is never refused for want of one.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_identity::{ArtifactId, OperationId, SandboxId};
use agentrun_node_store::{BodyCodec, NodeTxn, NodeView, PublicationIntentRow, WriterUse};
use agentrun_publication::retry::{Jitter, RetryPolicy};
use agentrun_publication::{
    ArtifactRow, CopyRepair, DiskPlan, EncodeOrder, EncodedContent, FailureClass, LayoutEntry,
    PublicationOutcome, PublicationStep, SendOrder, SentCopy, StepClass, StepKind,
};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine, Wake};
use crate::entry::create::load_checkpoint;
use crate::entry::served_hold::{Beneath, HeldMemory, HeldServed, hold_served};
use crate::error::{EngineError, RecordSnafu, Result, StoreSnafu};
use crate::kp;
use crate::metrics::{HandoffPhase, METRICS, PublishedBase};

/// The table a job's record is encoded for.
const TABLE: &str = "publication_intents";

/// What a publication publishes, and so who readies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublicationKind {
    /// A snapshot: the fork coordinator readies it from the job's status.
    Snapshot,
    /// A fork with `publish`.
    Fork,
    /// A template.
    Template,
    /// An archive: the node commits it itself.
    Archive,
    /// A replica round.
    Replica,
}

/// A job's phase, as its row's phase column names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobPhase {
    /// The `encode` step is owed.
    Encoding,
    /// The `send` step is owed.
    Sending,
    /// A failure no wait mends: an operator is asked, again from time to time.
    Blocked,
    /// Every object and the root are stored: the artifact waits for its readiness.
    Published,
    /// The readiness was acknowledged: the job ended.
    Ready,
    /// A terminal failure ended the job.
    Failed,
    /// The job was cancelled.
    Cancelled,
}

impl JobPhase {
    /// Every phase.
    pub const ALL: [JobPhase; 7] = [
        JobPhase::Encoding,
        JobPhase::Sending,
        JobPhase::Blocked,
        JobPhase::Published,
        JobPhase::Ready,
        JobPhase::Failed,
        JobPhase::Cancelled,
    ];

    /// The phases of a job the node still owes work: the schedule turns them.
    pub const OWED: [JobPhase; 3] = [JobPhase::Encoding, JobPhase::Sending, JobPhase::Blocked];

    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            JobPhase::Encoding => "encoding",
            JobPhase::Sending => "sending",
            JobPhase::Blocked => "blocked",
            JobPhase::Published => "published",
            JobPhase::Ready => "ready",
            JobPhase::Failed => "failed",
            JobPhase::Cancelled => "cancelled",
        }
    }

    /// The phase a text names; an unknown text reads as blocked, so an operator looks at it.
    pub fn read(text: &str) -> JobPhase {
        JobPhase::ALL
            .into_iter()
            .find(|phase| phase.as_str() == text)
            .unwrap_or(JobPhase::Blocked)
    }

    /// Whether the job ended.
    pub const fn is_ended(self) -> bool {
        matches!(
            self,
            JobPhase::Ready | JobPhase::Failed | JobPhase::Cancelled
        )
    }
}

/// An order to publish a checkpoint the node holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationOrder {
    /// The checkpoint.
    pub artifact_id: ArtifactId,
    /// The operation that publishes it.
    pub operation_id: OperationId,
    /// What the publication is for.
    pub kind: PublicationKind,
    /// The `encode` step's order, with its plans settled.
    pub encode: EncodeOrder,
}

impl PublicationOrder {
    /// The order of a checkpoint's closure published as it lies: no plan settled ahead, the
    /// steps in the background class.
    pub fn as_it_lies(
        artifact_id: ArtifactId,
        operation_id: OperationId,
        kind: PublicationKind,
    ) -> Self {
        PublicationOrder {
            artifact_id,
            operation_id,
            kind,
            encode: EncodeOrder {
                artifact_id,
                operation_id,
                artifact: None,
                memory: None,
                disk: None,
                written_drives: Vec::new(),
                tools: None,
                class: agentrun_publication::StepClass::Background,
            },
        }
    }
}

/// A job as the node reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationStatus {
    /// The checkpoint.
    pub artifact_id: ArtifactId,
    /// What the publication is for.
    pub kind: PublicationKind,
    /// The operation that publishes it.
    pub operation_id: OperationId,
    /// The phase.
    pub phase: JobPhase,
    /// The fence the next step runs under.
    pub fence: u64,
    /// Failed attempts of the step owed.
    pub attempt: u32,
    /// When the step owed is due, Unix milliseconds; 0 at once.
    pub next_at_ms: i64,
    /// The last failure.
    pub reason: Option<String>,
    /// What `encode` answered.
    pub content: Option<EncodedContent>,
    /// The root's durable location, once sent.
    pub location: Option<String>,
    /// Every copy the root binds, once sent to an origin; none for a root held here.
    pub copies: Vec<SentCopy>,
    /// The image of each toolkit the root names, at the copy its build stored, once the root is
    /// sent to an origin. The publication neither encodes nor sends it, and what commits the root
    /// reaches it: the image outlives its toolkit.
    pub toolkits: Vec<SentCopy>,
    /// A handoff's canonical root, kept for the node's peers: its publication went to no origin.
    pub held_root: Option<String>,
    /// When the job ended.
    pub ended_at_ms: Option<i64>,
}

/// A job's record: the row's body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JobRecord {
    kind: PublicationKind,
    operation_id: OperationId,
    sandbox_id: SandboxId,
    directory: String,
    fence: u64,
    #[serde(default)]
    attempt: u32,
    #[serde(default)]
    next_at_ms: i64,
    /// The step a blocked job owes.
    step: StepKind,
    encode: EncodeOrder,
    #[serde(default)]
    encoded: Option<EncodedContent>,
    /// The uploads a failed send left open, which the next send resumes.
    #[serde(default)]
    uploads: BTreeMap<String, String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    copies: Vec<SentCopy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_root: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    /// When the job was blocked: a job blocked before this process started is due at once.
    #[serde(default)]
    blocked_at_ms: Option<i64>,
    /// The publication store's files of the job were taken (a landed publication evicted, a
    /// handoff's export reclaimed, an ended job before its row goes): the record names nothing
    /// the node holds, and its manifest is not held.
    #[serde(default, skip_serializing_if = "is_false")]
    reclaimed: bool,
    /// What the last commit of the sent root was refused for: the send owed stores new copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repair: Option<CopyRepair>,
    /// The objects that the last send named and the origin holds no copy of: the next one stores
    /// them, once the node holds them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lost: Vec<agentrun_publication::GrantedCopy>,
    /// How many commits of this attempt were refused so.
    #[serde(default, skip_serializing_if = "is_zero")]
    repairs: u32,
    /// A send found nothing of what the encode laid out, and the encode was owed once more: a
    /// second such send ends the job.
    #[serde(default, skip_serializing_if = "is_false")]
    encoded_again: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// A job read from its row.
#[derive(Clone, Debug)]
struct Job {
    artifact_id: ArtifactId,
    phase: JobPhase,
    ended_at_ms: Option<i64>,
    record: JobRecord,
}

impl PublicationStatus {
    /// Every copy the commit of the root binds: what the publication sent, then the images of its
    /// toolkits.
    pub fn bound_copies(&self) -> impl Iterator<Item = &SentCopy> {
        self.copies.iter().chain(&self.toolkits)
    }

    /// How many objects the commit of the root reaches, once encoded.
    pub fn object_count(&self) -> Option<u64> {
        let content = self.content.as_ref()?;
        Some(content.objects + self.toolkits.len() as u64)
    }
}

impl JobRecord {
    /// The job owes its encode again, at once: nothing that the encode before answered stands.
    fn owe_encode(&mut self) {
        self.step = StepKind::Encode;
        self.encoded = None;
        self.repair = None;
        self.copies.clear();
        self.uploads.clear();
        self.attempt = 0;
        self.next_at_ms = 0;
        self.reason = None;
    }

    /// The objects that the job's disk stands on and its memory lies over and its closure does not
    /// carry, each at the copy the origin holds.
    fn referenced(&self) -> impl Iterator<Item = &agentrun_publication::GrantedCopy> {
        let disk: &[_] = match &self.encode.disk {
            Some(DiskPlan::Local(local)) => local.referenced(),
            _ => &[],
        };
        let memory = self.encode.memory.as_ref();
        disk.iter()
            .chain(memory.map_or(&[][..], |memory| memory.referenced()))
    }

    /// Whether the job hands its closure to the node's peers, who import it from this node, and
    /// sends the origin nothing.
    fn is_for_peers<D: Driver + 'static>(&self, core: &Core<D>) -> bool {
        is_for_peers(core, self.kind, self.encode.class)
    }

    /// Has the closure carry the image of its disk's base from the next encode on; false where it
    /// does already, or has no such image.
    fn carry_base(&mut self) -> bool {
        match &mut self.encode.disk {
            Some(DiskPlan::Local(local)) => local.carry_base(),
            _ => false,
        }
    }

    /// The image of each toolkit the checkpoint's guest mounts, at the copy its start named. One
    /// with no copy is in no origin: only the nodes that hold it serve it.
    fn toolkit_copies(&self) -> Vec<SentCopy> {
        let stated = self.encode.artifact.as_ref();
        let Some(text) = stated.and_then(|row| row.toolkits.as_deref()) else {
            return Vec::new();
        };
        let start = match serde_json::from_str::<crate::entry::toolkits::ToolkitStart>(text) {
            Ok(start) => start,
            Err(error) => {
                // The order was made from a value of this type, and the root carries the same text.
                tracing::error!(directory = self.directory, %error, "the toolkits of a publication do not read: its commit leaves their images out");
                return Vec::new();
            }
        };
        let copies = start.images().into_iter().filter_map(|image| {
            Some(SentCopy {
                name: agentrun_artifact_format::ObjectName::parse(&image.digest).ok()?,
                copy: agentrun_identity::CopyId::parse(image.copy.as_deref()?).ok()?,
                size: image.size_bytes,
                new: false,
            })
        });
        copies.collect()
    }
}

impl Job {
    /// A new job of `order` over `checkpoint`: it owes its encode.
    fn ordered(order: PublicationOrder, checkpoint: crate::engine::CheckpointRecord) -> Job {
        Job {
            artifact_id: order.artifact_id,
            phase: JobPhase::Encoding,
            ended_at_ms: None,
            record: JobRecord {
                kind: order.kind,
                operation_id: order.operation_id,
                sandbox_id: checkpoint.sandbox_id,
                directory: checkpoint.directory,
                fence: 1,
                attempt: 0,
                next_at_ms: 0,
                step: StepKind::Encode,
                encode: order.encode,
                encoded: None,
                uploads: BTreeMap::new(),
                location: None,
                copies: Vec::new(),
                held_root: None,
                reason: None,
                blocked_at_ms: None,
                reclaimed: false,
                repair: None,
                lost: Vec::new(),
                repairs: 0,
                encoded_again: false,
            },
        }
    }

    /// Whether the node still owes the job work: a phase no build knows is one an operator looks
    /// at.
    fn owes(&self) -> bool {
        JobPhase::OWED.contains(&self.phase)
    }

    fn of(row: &PublicationIntentRow) -> Result<Job> {
        let record: JobRecord = row.body.decode(TABLE).context(StoreSnafu)?;
        Ok(Job {
            artifact_id: row.artifact_id,
            phase: JobPhase::read(&row.phase),
            ended_at_ms: row.ended_at_ms,
            record,
        })
    }

    fn row(&self, now_ms: i64) -> Result<PublicationIntentRow> {
        Ok(PublicationIntentRow {
            artifact_id: self.artifact_id,
            phase: self.phase.as_str().to_owned(),
            updated_at_ms: now_ms,
            ended_at_ms: self.ended_at_ms,
            body: BodyCodec::json(TABLE, &self.record).context(StoreSnafu)?,
        })
    }

    fn status(&self) -> PublicationStatus {
        let record = &self.record;
        PublicationStatus {
            artifact_id: self.artifact_id,
            kind: record.kind,
            operation_id: record.operation_id,
            phase: self.phase,
            fence: record.fence,
            attempt: record.attempt,
            next_at_ms: record.next_at_ms,
            reason: record.reason.clone(),
            content: record.encoded.clone(),
            location: record.location.clone(),
            // A held root went to no origin: the copies its record keeps are the export's, which
            // no transition binds.
            copies: match record.held_root {
                Some(_) => Vec::new(),
                None => record.copies.clone(),
            },
            toolkits: match record.location {
                Some(_) => record.toolkit_copies(),
                None => Vec::new(),
            },
            held_root: record.held_root.clone(),
            ended_at_ms: self.ended_at_ms,
        }
    }

    /// Whether the schedule turns the job now.
    fn due(&self, now_ms: i64, started_ms: i64) -> bool {
        match self.phase {
            JobPhase::Encoding | JobPhase::Sending => self.record.next_at_ms <= now_ms,
            JobPhase::Blocked => {
                self.record.next_at_ms <= now_ms
                    || self
                        .record
                        .blocked_at_ms
                        .is_none_or(|blocked| blocked < started_ms)
            }
            _ => false,
        }
    }
}

/// The repairs of one attempt. Each answers a condemnation of its own, and a new copy is too
/// young to be condemned: a second one says already that something else is wrong.
const MAX_REPAIRS: u32 = 3;

/// The turns of the handoffs' jobs: the moves of an evacuation.
const HANDOFF_PUBLICATIONS: usize = 16;

/// The turns of the jobs that run, and the jitter of their retries.
#[derive(Debug)]
pub(crate) struct JobTurns {
    turning: Arc<Mutex<AHashMap<ArtifactId, StepClass>>>,
    /// Whether a due job found no turn since the last one was given back.
    waiting: Arc<AtomicBool>,
    /// The schedule's wake-up: a job is due.
    pub(crate) wake: Arc<Wake<ArtifactId>>,
    jitter: Mutex<Jitter>,
}

impl JobTurns {
    pub(crate) fn new() -> Self {
        JobTurns {
            turning: Arc::new(Mutex::new(AHashMap::new())),
            waiting: Arc::new(AtomicBool::new(false)),
            wake: Arc::new(Wake::new()),
            jitter: Mutex::new(Jitter::new()),
        }
    }

    /// Takes a turn of `artifact`'s job of `class`: none where it turns already or every turn of
    /// its class is taken. The background jobs share `turns`; a handoff takes one of
    /// [`HANDOFF_PUBLICATIONS`] nothing else takes, since its guest is stopped while it waits.
    fn claim(&self, artifact: ArtifactId, class: StepClass, turns: usize) -> Option<Turn> {
        let most = match class {
            StepClass::Handoff => HANDOFF_PUBLICATIONS,
            StepClass::Background => turns.max(1),
        };
        let mut turning = self.turning.lock();
        if turning.contains_key(&artifact) {
            return None;
        }
        if turning.values().filter(|of| **of == class).count() >= most {
            self.waiting.store(true, Ordering::SeqCst);
            return None;
        }
        turning.insert(artifact, class);
        Some(Turn {
            artifact,
            turning: Arc::clone(&self.turning),
            waiting: Arc::clone(&self.waiting),
            wake: Arc::clone(&self.wake),
        })
    }

    /// The jobs that hold a turn now.
    #[cfg(test)]
    pub(crate) fn running(&self) -> usize {
        self.turning.lock().len()
    }

    fn draw(&self) -> f64 {
        self.jitter.lock().draw()
    }
}

/// A turn held: given back when dropped.
#[derive(Debug)]
struct Turn {
    artifact: ArtifactId,
    turning: Arc<Mutex<AHashMap<ArtifactId, StepClass>>>,
    waiting: Arc<AtomicBool>,
    wake: Arc<Wake<ArtifactId>>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.turning.lock().remove(&self.artifact);
        // A job that found no turn takes this one now, not at the schedule's next tick.
        if self.waiting.swap(false, Ordering::SeqCst) {
            self.wake.nudge();
        }
    }
}

/// What a step's answer moves the job to.
enum Next {
    /// The step's outcome: the job moves on.
    Outcome(PublicationOutcome),
    /// The remote process did not carry the step out.
    Unanswered { retryable: bool, reason: String },
}

fn read_job<D: Driver + 'static>(core: &Core<D>, artifact: &ArtifactId) -> Result<Option<Job>> {
    core.store
        .node()
        .read(|view| view.publication_intent(artifact))
        .context(StoreSnafu)?
        .map(|row| Job::of(&row))
        .transpose()
}

/// One write of the node database for a job, at a commit point of its operation.
fn write_job<D: Driver + 'static, R>(
    core: &Core<D>,
    operation: &OperationId,
    body: impl FnOnce(&mut NodeTxn<'_>) -> agentrun_node_store::Result<R>,
) -> Result<R> {
    core.check_alive()?;
    kp::before_commit(operation);
    let written = core
        .store
        .node()
        .write(WriterUse::Publications, body)
        .context(StoreSnafu)?;
    kp::after_commit(operation);
    Ok(written)
}

/// Moves the job from `from` to what `job` holds now; false where its stored phase moved on.
fn swap<D: Driver + 'static>(core: &Core<D>, from: JobPhase, job: &Job) -> Result<bool> {
    let row = job.row(core.now_ms())?;
    let moved = write_job(core, &job.record.operation_id, |txn| {
        txn.swap_publication_intent(from.as_str(), &row)
    })?;
    if moved && job.phase != from {
        match job.record.kind {
            PublicationKind::Archive => core.archive_tasks.wake.notify(job.record.sandbox_id),
            PublicationKind::Replica => {
                core.replica_tasks.tasks.wake.notify(job.record.sandbox_id);
            }
            _ => {}
        }
        if from.is_ended() {
            core.jobs.wake.nudge();
        }
    }
    Ok(moved)
}

fn outcome_of(value: serde_json::Value) -> Next {
    match serde_json::from_value::<PublicationOutcome>(value) {
        Ok(outcome) => Next::Outcome(outcome),
        Err(error) => Next::Unanswered {
            retryable: false,
            reason: format!("an outcome that does not decode: {error}"),
        },
    }
}

/// The media type of the checkpoint manifest a closure carries.
const MANIFEST_MEDIA_TYPE: &str = "application/json";

/// The media type of every other file of a closure.
const BLOB_MEDIA_TYPE: &str = "application/octet-stream";

/// The closure of a sealed checkpoint as it lies: every regular file of its directory a blob,
/// and the backend's checkpoint manifest (else the directory's one JSON file) stored as its
/// canonical bytes. Memory and disk are published as the closure holds them.
pub(crate) fn closure_row<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
) -> Result<ArtifactRow> {
    let directory = std::path::PathBuf::from(&checkpoint.directory);
    // The seal's layout, which the publication checks the closure against: a file that changed
    // since then fails the publication for good.
    let layout = match &checkpoint.layout {
        Some(layout) => layout.clone(),
        None => closure_files(&directory)?,
    };
    let manifest_file = core
        .driver
        .checkpoint_manifest_file()
        .filter(|file| layout.iter().any(|(name, _)| name == file))
        .map(str::to_owned)
        .or_else(|| {
            // What the node writes beside a closure is not its manifest.
            let beside = [
                crate::subsystems::SERVED_CLOSURE,
                crate::entry::carried_scratch::SCRATCH_DISKS,
                crate::entry::carried_start::GUEST_START,
            ];
            let mut json = (layout.iter())
                .filter(|(name, _)| name.ends_with(".json") && !beside.contains(&name.as_str()));
            match (json.next(), json.next()) {
                (Some((name, _)), None) => Some(name.clone()),
                _ => None,
            }
        })
        .ok_or_else(|| EngineError::ArtifactUnavailable {
            what: format!(
                "checkpoint {} names no checkpoint manifest",
                checkpoint.directory
            ),
            location: snafu::location!(),
        })?;
    let layout = layout
        .into_iter()
        .map(|(name, size)| LayoutEntry {
            media_type: if name == manifest_file {
                MANIFEST_MEDIA_TYPE
            } else {
                BLOB_MEDIA_TYPE
            }
            .to_owned(),
            name,
            size,
        })
        .collect();
    Ok(ArtifactRow {
        kind: agentrun_artifact_format::ArtifactKind::Snapshot,
        parent: None,
        template: checkpoint.template.clone().unwrap_or_default(),
        agent_version: agentrun_artifact_format::AgentVersion {
            major: checkpoint.agent_wire,
            minor: 0,
        },
        checkpoint: directory,
        manifest_file,
        layout,
        memory_chain: None,
        // The root carries the checkpoint's toolkits for a restore on another node.
        toolkits: checkpoint
            .toolkits
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| EngineError::invalid(format!("a checkpoint's toolkits: {error}")))?,
        // A startup build's image-reads document is named before the encode.
        image_reads: None,
    })
}

/// The files of a closure directory: each `/`-separated relative name and its length, by name.
pub(crate) fn closure_files(directory: &std::path::Path) -> Result<Vec<(String, u64)>> {
    let directory = directory.to_path_buf();
    let mut layout = Vec::new();
    let mut pending = vec![directory.clone()];
    while let Some(dir) = pending.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|error| EngineError::Io {
            what: "list a checkpoint's files",
            path: dir.clone(),
            error,
            location: snafu::location!(),
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| EngineError::Io {
                what: "list a checkpoint's files",
                path: dir.clone(),
                error,
                location: snafu::location!(),
            })?;
            let path = entry.path();
            let meta = std::fs::metadata(&path).map_err(|error| EngineError::Io {
                what: "read a checkpoint file's size",
                path: path.clone(),
                error,
                location: snafu::location!(),
            })?;
            if meta.is_dir() {
                pending.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let Ok(relative) = path.strip_prefix(&directory) else {
                continue;
            };
            let name = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            layout.push((name, meta.len()));
        }
    }
    layout.sort();
    Ok(layout)
}

/// The memory's encode plan of a checkpoint whose memory the backend holds whole as one image:
/// the chain its startup build recorded its first reads over, where the store still holds it
/// whole, else the image encoded as a seed under the node's memory compression. None leaves the
/// memory a blob of the closure.
fn memory_plan<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
    artifact: ArtifactId,
) -> Result<Option<agentrun_publication::MemoryPlan>> {
    let directory = std::path::Path::new(&checkpoint.directory);
    let layout = match core.driver.memory_image(directory) {
        Ok(Some(layout)) => layout,
        Ok(None) => return Ok(None),
        Err(error) => {
            tracing::warn!(checkpoint = %checkpoint.directory, %error, "a checkpoint's memory is published as a blob");
            return Ok(None);
        }
    };
    if let Some(chain) = recorded_chain(core, artifact) {
        return Ok(Some(agentrun_publication::MemoryPlan::Sealed {
            file: layout.image,
            chain,
            referenced: Vec::new(),
        }));
    }
    Ok(Some(agentrun_publication::MemoryPlan::Encode {
        file: layout.image.clone(),
        image: agentrun_publication::MemoryImage {
            image: layout.image,
            state: layout.state,
            page_size: layout.page_size,
            regions: layout
                .regions
                .iter()
                .map(|(guest_base, len)| agentrun_artifact_format::Region {
                    guest_base: *guest_base,
                    len: *len,
                })
                .collect(),
            backend: layout.backend,
            snapshot_format: layout.snapshot_format,
            cpu_template: checkpoint.cpu_template.clone(),
            compression: core.settings.memory_object_compression,
        },
    }))
}

/// The chain whose prefetch list is the recorded order of `artifact`, where its startup build
/// recorded one and the publication store holds it whole; a chain gone is encoded again, with no
/// order.
fn recorded_chain<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
) -> Option<agentrun_identity::ChainIdentity> {
    let chain = recorded_of(core, artifact)?;
    let store = crate::entry::maintenance::publication_store(&core.settings).ok()?;
    match agentrun_publication::memory::sealed_chain(&store, chain, artifact) {
        Ok(_) => Some(chain),
        Err(error) => {
            tracing::warn!(%artifact, %chain, %error, "a recorded chain is not held whole: the image is encoded again");
            None
        }
    }
}

/// The chain the startup build of `artifact` recorded its first reads over, as the node's store
/// names it: a seed the node encoded from the checkpoint's own image, its order the prefetch list.
fn recorded_of<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
) -> Option<agentrun_identity::ChainIdentity> {
    let text = core
        .store
        .node()
        .read(|view| view.metadata(&crate::entry::recorder::recorded_key(artifact)))
        .ok()??;
    agentrun_identity::ChainIdentity::parse(&text).ok()
}

/// The image-reads document the startup build of `artifact` wrote into the publication store, as
/// the node's store names it; none where the build recorded no image.
fn image_reads_of<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
) -> Option<agentrun_publication::store::StoredObject> {
    let text = core
        .store
        .node()
        .read(|view| view.metadata(&crate::entry::recorder::image_reads_key(artifact)))
        .ok()??;
    let (name, size) = crate::entry::recorder::parse_image_reads(&text)?;
    Some(agentrun_publication::store::StoredObject {
        name,
        size,
        media_type: crate::entry::recorder::IMAGE_READS_MEDIA_TYPE.to_owned(),
    })
}

/// Whether a publication of `kind` in `class` hands its closure to the node's peers.
fn is_for_peers<D: Driver + 'static>(
    core: &Core<D>,
    kind: PublicationKind,
    class: StepClass,
) -> bool {
    kind == PublicationKind::Archive
        && class == StepClass::Handoff
        && core.archives.handoffs_to_peers()
}

/// The served closure a checkpoint's layers lie over, with what `beneath` asks of it held in the
/// publication store: none for a checkpoint over no served device.
fn served_closure<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
    artifact: ArtifactId,
    beneath: Beneath,
) -> Result<Option<HeldServed>> {
    let closure = crate::entry::served_hold::served_by::<D>(&checkpoint.directory)?;
    closure
        .map(|closure| hold_served(core, &closure, beneath, artifact.tenant(), u64::MAX))
        .transpose()
}

/// The memory's encode plan of a checkpoint whose hold keeps memory layers over a served memory
/// device: the layers encoded here as one generation over the chain the device served, which the
/// publication takes as a sealed chain standing for `memory.base`, the hole the seal stood. None
/// where the hold keeps no memory layers.
fn served_memory_plan<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
    artifact: ArtifactId,
    served: HeldMemory,
) -> Result<
    Option<(
        agentrun_publication::MemoryPlan,
        agentrun_identity::ChainIdentity,
    )>,
> {
    let HeldMemory {
        chain: parent,
        referenced,
    } = served;
    let unavailable = |what: String| EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    };
    let Some(chains) = checkpoint
        .disk_chain
        .clone()
        .and_then(|value| serde_json::from_value::<crate::subsystems::HeldChains>(value).ok())
    else {
        return Ok(None);
    };
    let Some(head) = &chains.memory else {
        return Ok(None);
    };
    let directory = std::path::Path::new(&checkpoint.directory);
    let layout = core
        .driver
        .memory_layers_layout(directory)
        .map_err(|error| unavailable(format!("the memory layout of {artifact}: {error}")))?
        .ok_or_else(|| unavailable(format!("{artifact} states no layout of its memory layers")))?;
    let base = directory.join(crate::subsystems::MEMORY_BASE);
    let holds = core.hold_root(&chains.hold).holds().join(&chains.hold);
    let regions: Vec<agentrun_artifact_format::Region> = layout
        .regions
        .iter()
        .map(|(guest_base, len)| agentrun_artifact_format::Region {
            guest_base: *guest_base,
            len: *len,
        })
        .collect();
    let producer = format!("agentrun-node {}", env!("CARGO_PKG_VERSION"));
    let store = crate::entry::maintenance::publication_store(&core.settings)?;
    let encoded = agentrun_publication::memory::encode_layers_over(
        &store,
        &agentrun_publication::memory::LayersOver {
            parent,
            dir: &holds,
            head,
            base: &base,
            beneath: None,
            regions: &regions,
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: layout.backend,
                snapshot_format: layout.snapshot_format,
                cpu_template: checkpoint.cpu_template.clone(),
            },
            state: &directory.join(&layout.state),
            compression: core.settings.memory_object_compression,
            subject: artifact,
            producer: &producer,
        },
        &agentrun_publication::Stop::new(),
    )
    .map_err(|error| {
        unavailable(format!(
            "the memory layers of {artifact} over the served chain {parent}: {error}"
        ))
    })?;
    let mut chain = encoded.identity();
    // The device's first reads, kept at the seal, are the chain's prefetch list.
    if let Some(prefetch) = kept_memory_reads(&holds.join(crate::subsystems::MEMORY_READS)) {
        match agentrun_publication::memory::with_prefetch(&store, chain, prefetch) {
            Ok(recorded) => chain = recorded.identity(),
            Err(error) => {
                tracing::warn!(%artifact, %error, "a kept memory read record is not the chain's prefetch list");
            }
        }
    }
    tracing::info!(%artifact, %parent, %chain, "a checkpoint's memory layers are encoded over the chain its device served");
    Ok(Some((
        agentrun_publication::MemoryPlan::Sealed {
            file: crate::subsystems::MEMORY_BASE.to_owned(),
            chain,
            referenced,
        },
        chain,
    )))
}

/// The page runs of the memory read record kept at `path`, at most the prefetch list's bound;
/// none where no record is kept, or it is empty or does not read.
pub(crate) fn kept_memory_reads(
    path: &std::path::Path,
) -> Option<Vec<agentrun_artifact_format::PageRun>> {
    let bytes = std::fs::read(path).ok()?;
    let record: agentrun_node_channel::records::backing::MemoryReadRecord =
        match serde_json::from_slice(&bytes) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "a kept memory read record does not read");
                return None;
            }
        };
    let runs: Vec<agentrun_artifact_format::PageRun> = record
        .runs
        .iter()
        .take(agentrun_artifact_format::MAX_MEMORY_PREFETCH)
        .map(|[first_page, pages]| agentrun_artifact_format::PageRun {
            first_page: *first_page,
            pages: *pages,
        })
        .collect();
    (!runs.is_empty()).then_some(runs)
}

/// The memory's encode plan of a checkpoint whose hold keeps memory layers over a base that is a
/// file of this node: the layers encoded here as one generation over the chain the base is the
/// image of, which the publication takes as a sealed chain standing for the base file. None where
/// the hold keeps no memory layers. Layers that no plan takes are refused: the base alone is not
/// the guest's memory.
fn lineage_plan<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
    artifact: ArtifactId,
) -> Result<
    Option<(
        agentrun_publication::MemoryPlan,
        agentrun_identity::ChainIdentity,
    )>,
> {
    let directory = std::path::Path::new(&checkpoint.directory);
    let Some(held) = core.assembly.held_memory(directory) else {
        return Ok(None);
    };
    let unavailable = |what: String| EngineError::ArtifactUnavailable {
        what: format!("the memory layers of {artifact}: {what}"),
        location: snafu::location!(),
    };
    let layout = core
        .driver
        .memory_layers_layout(directory)
        .map_err(|error| unavailable(error.to_string()))?
        .ok_or_else(|| unavailable("the checkpoint states no layout of them".to_owned()))?;
    let newest = held.layers.first();
    let dir = newest.and_then(|layer| layer.parent());
    let head = newest.and_then(|layer| layer.file_name()?.to_str());
    let file = (held.base.strip_prefix(directory).ok()).and_then(|name| name.to_str());
    let is_file = std::fs::metadata(&held.base).is_ok_and(|meta| meta.is_file());
    let (Some(dir), Some(head), Some(file), true) = (dir, head, file, is_file) else {
        return Err(unavailable(format!(
            "they lie over {}, which is no file of the checkpoint",
            held.base.display()
        )));
    };
    let regions: Vec<agentrun_artifact_format::Region> = layout
        .regions
        .iter()
        .map(|(guest_base, len)| agentrun_artifact_format::Region {
            guest_base: *guest_base,
            len: *len,
        })
        .collect();
    let vmm = agentrun_artifact_format::VmmIdentity {
        backend: layout.backend,
        snapshot_format: layout.snapshot_format,
        cpu_template: checkpoint.cpu_template.clone(),
    };
    let state = directory.join(&layout.state);
    let producer = format!("agentrun-node {}", env!("CARGO_PKG_VERSION"));
    let compression = core.settings.memory_object_compression;
    let store = crate::entry::maintenance::publication_store(&core.settings)?;
    let base = agentrun_publication::memory::SeedInput {
        image: &held.base,
        state: &state,
        regions: &regions,
        vmm: vmm.clone(),
        compression,
        subject: artifact,
        producer: &producer,
    };
    let parent = crate::entry::memory_bases::chain_of(core, &store, &base)
        .map_err(|error| unavailable(format!("the chain of their base: {error}")))?;
    let encoded = agentrun_publication::memory::encode_layers_over(
        &store,
        &agentrun_publication::memory::LayersOver {
            parent,
            dir,
            head,
            base: &held.base,
            beneath: Some(&held.base),
            regions: &regions,
            vmm,
            state: &state,
            compression,
            subject: artifact,
            producer: &producer,
        },
        &agentrun_publication::Stop::new(),
    )
    .map_err(|error| unavailable(error.to_string()))?;
    let chain = encoded.identity();
    tracing::info!(%artifact, %parent, %chain, "a checkpoint's memory layers are encoded over the chain of their base");
    Ok(Some((
        agentrun_publication::MemoryPlan::Sealed {
            file: file.to_owned(),
            chain,
            referenced: Vec::new(),
        },
        chain,
    )))
}

impl<D: Driver + 'static> Engine<D> {
    /// The memory's encode plan of a running handoff's held capture taken after rounds: its
    /// diff encoded by the publisher that encoded the rounds as the last generation of their
    /// chain, which the pending encode names, and taken by the publication as a sealed chain
    /// standing for the diff file. None
    /// where no encode over a chain is owed.
    fn over_rounds_plan(
        &self,
        checkpoint: &crate::engine::CheckpointRecord,
        artifact: ArtifactId,
    ) -> Result<
        Option<(
            agentrun_publication::MemoryPlan,
            agentrun_identity::ChainIdentity,
        )>,
    > {
        let core = &self.core;
        let Some(parent) = self.pending_parent(artifact)? else {
            return Ok(None);
        };
        let directory = std::path::Path::new(&checkpoint.directory);
        let unavailable = |what: String| EngineError::ArtifactUnavailable {
            what,
            location: snafu::location!(),
        };
        // The capture holds only the pages written since the last round: without the rounds'
        // chain its memory is not whole, so a failure refuses the publication.
        let layout = core
            .driver
            .memory_diff_layout(directory)
            .map_err(|error| unavailable(format!("the diff of {artifact}: {error}")))?
            .ok_or_else(|| unavailable(format!("{artifact} holds no diff over its rounds")))?;
        let chain = core
            .publication
            .encode_stop(&crate::subsystems::StopEncode {
                artifact,
                dir: directory,
                layout: &layout,
                cpu_template: &checkpoint.cpu_template,
                parent,
            })
            .map_err(|error| {
                unavailable(format!(
                    "the memory of {artifact} over its rounds' chain {parent}: {error}"
                ))
            })?;
        tracing::info!(%artifact, %parent, %chain, "a held capture's diff is encoded over its rounds");
        // A restore of the capture here, the last attempt of a handoff whose targets fail, maps
        // an image of this chain and never the diff: the build makes it from now, so that the
        // fallback finds it at once rather than a refusal that ends the move.
        core.flat_builds
            .note_whole(chain, checkpoint.sandbox_id.tenant(), directory);
        Ok(Some((
            agentrun_publication::MemoryPlan::Sealed {
                file: layout.image,
                chain,
                referenced: Vec::new(),
            },
            chain,
        )))
    }

    /// Ensures the publication of a checkpoint the node holds: the first ensure writes the job's
    /// row, every later one finds it. Never refused for want of a turn: the schedule turns the
    /// oldest owed jobs as turns free.
    pub fn ensure_publication(&self, order: PublicationOrder) -> Result<PublicationStatus> {
        let core = &self.core;
        core.check_alive()?;
        if order.encode.artifact_id != order.artifact_id {
            return Err(EngineError::invalid(
                "the encode order names another artifact than the publication",
            ));
        }
        if let Some(job) = read_job(core, &order.artifact_id)? {
            return Ok(job.status());
        }
        let checkpoint = load_checkpoint(core, &order.artifact_id)?;
        let mut order = order;
        if order.encode.artifact.is_none() {
            order.encode.artifact = Some(closure_row(core, &checkpoint)?);
        }
        // A startup build's image-reads document goes with the checkpoint, its root naming it.
        if let Some(row) = order.encode.artifact.as_mut()
            && row.image_reads.is_none()
        {
            row.image_reads = image_reads_of(core, order.artifact_id);
        }
        // A checkpoint whose layers lie over a served closure is sent as extensions of the
        // closure's chains, never as the holes the seal stood in their place, which no plan over a
        // local base may take. A peer reads those chains from this node, which holds them first;
        // a closure at the origin names there what the origin holds.
        let beneath = if is_for_peers(core, order.kind, order.encode.class)
            || core.settings.durable_origin.is_none()
        {
            Beneath::Carried
        } else {
            Beneath::Named
        };
        let served = served_closure(core, &checkpoint, order.artifact_id, beneath)?;
        if order.encode.disk.is_none()
            && let Some(row) = order.encode.artifact.as_ref()
        {
            match crate::entry::disk_plan::plan(core, &checkpoint, row, served.as_ref()) {
                Ok(disks) => {
                    order.encode.disk = disks.plan;
                    order.encode.written_drives = disks.written;
                }
                // No later ask finds another disk. An owner that is told of a failed job ends
                // what the job was for; one that is refused would ask again.
                Err(
                    error @ (EngineError::Unsupported { .. }
                    | EngineError::ArtifactUnavailable { .. }),
                ) => {
                    order.encode.artifact = None;
                    let mut job = Job::ordered(order, checkpoint);
                    job.phase = JobPhase::Failed;
                    job.ended_at_ms = Some(core.now_ms());
                    job.record.reason = Some(error.to_string());
                    return insert_job(core, &job);
                }
                Err(error) => return Err(error),
            }
        }
        // A capture owed over a running handoff's rounds holds only the pages written since the
        // last round: it is encoded over their chain before any plan that takes its file whole.
        if order.encode.memory.is_none()
            && let Some((plan, chain)) = self.over_rounds_plan(&checkpoint, order.artifact_id)?
        {
            if let Some(artifact) = order.encode.artifact.as_mut() {
                artifact.memory_chain = Some(chain);
            }
            order.encode.memory = Some(plan);
        }
        // A closure may serve the disks alone: the guest booted over them, and its memory is its own.
        let beneath = served.as_ref().and_then(|held| held.memory.clone());
        if order.encode.memory.is_none() && beneath.is_none() {
            let plan = memory_plan(core, &checkpoint, order.artifact_id)?;
            // A recorded chain stands for the image: the row names it, as the encode checks.
            if let Some(agentrun_publication::MemoryPlan::Sealed { chain, .. }) = &plan
                && let Some(artifact) = order.encode.artifact.as_mut()
            {
                artifact.memory_chain = Some(*chain);
            }
            order.encode.memory = plan;
        }
        // What an encode here writes, and what it finds in the store, no job names yet: no reclaim
        // of the store runs until this one's row does.
        let mut _encoding = None;
        if order.encode.memory.is_none() {
            let store = crate::entry::maintenance::publication_store(&core.settings)?;
            _encoding = Some(encoding(&store).map_err(store_error::<D>("wait for its reclaim"))?);
            // A layered checkpoint's memory is encoded here, once per artifact; a second caller
            // waits and finds the job the first wrote.
            let flight = core.encodes.enter(order.artifact_id);
            let running = flight.lock();
            let found = read_job(core, &order.artifact_id);
            let lineage = match (&found, beneath) {
                (Ok(Some(_)) | Err(_), _) => Ok(None),
                (Ok(None), Some(parent)) => {
                    served_memory_plan(core, &checkpoint, order.artifact_id, parent)
                }
                (Ok(None), None) => lineage_plan(core, &checkpoint, order.artifact_id),
            };
            drop(running);
            core.encodes.leave(order.artifact_id, &flight);
            if let Some(job) = found? {
                return Ok(job.status());
            }
            if let Some((plan, chain)) = lineage? {
                if let Some(artifact) = order.encode.artifact.as_mut() {
                    artifact.memory_chain = Some(chain);
                }
                order.encode.memory = Some(plan);
            }
        }
        // A diff alone is no memory: whoever took it could restore nothing from it, and a move
        // would have ended its guest for that.
        if order.encode.memory.is_none()
            && crate::entry::rounds::is_diff_over_rounds(
                core,
                std::path::Path::new(&checkpoint.directory),
            )
        {
            return Err(EngineError::ArtifactUnavailable {
                what: format!(
                    "the memory of {} is a diff over its rounds, and no encode over their chain \
                     is owed",
                    order.artifact_id
                ),
                location: snafu::location!(),
            });
        }
        // Memory over a served chain that no plan extends would be sent without the pages the
        // guest wrote over it.
        if served.as_ref().is_some_and(|held| held.memory.is_some())
            && order.encode.memory.is_none()
        {
            return Err(EngineError::ArtifactUnavailable {
                what: format!(
                    "the memory of {} lies over a served chain and no plan extends it",
                    order.artifact_id
                ),
                location: snafu::location!(),
            });
        }
        insert_job(core, &Job::ordered(order, checkpoint))
    }

    /// The job of a checkpoint's publication, ended jobs included while they are kept.
    pub fn publication_status(&self, artifact: ArtifactId) -> Result<Option<PublicationStatus>> {
        self.core.check_alive()?;
        Ok(read_job(&self.core, &artifact)?.map(|job| job.status()))
    }

    /// Every job the node still owes work, oldest first.
    pub fn owed_publications(&self) -> Result<Vec<PublicationStatus>> {
        Ok(owed(&self.core)?
            .into_iter()
            .map(|(_, job)| job.status())
            .collect())
    }

    /// Turns one job: runs its owed steps until it ends, waits out a retry or blocks. A job that
    /// turns already, or finds no free turn, is answered as it stands.
    pub fn turn_publication(&self, artifact: ArtifactId) -> Result<PublicationStatus> {
        let core = &self.core;
        core.check_alive()?;
        let job = read_job(core, &artifact)?.ok_or_else(|| no_job(artifact))?;
        let class = job.record.encode.class;
        let Some(turn) = core
            .jobs
            .claim(artifact, class, core.settings.publication_jobs)
        else {
            return Ok(job.status());
        };
        self.run_turn(&turn)
    }

    /// The schedule: takes a turn for each due job, a handoff's first and then the oldest owed,
    /// while turns of its class are free, and runs each on a thread of its own. Answers the jobs
    /// turned.
    pub fn publish_due(&self) -> usize {
        let core = &self.core;
        if core.check_alive().is_err() || core.gate.in_inventory() {
            return 0;
        }
        let jobs = match owed(core) {
            Ok(jobs) => jobs,
            Err(error) => {
                tracing::warn!(%error, "the publication jobs do not read");
                return 0;
            }
        };
        let now = core.now_ms();
        let mut turned = 0;
        for (moved_at, job) in jobs {
            if !job.due(now, core.started_ms) {
                continue;
            }
            let class = job.record.encode.class;
            let Some(turn) =
                core.jobs
                    .claim(job.artifact_id, class, core.settings.publication_jobs)
            else {
                continue;
            };
            let due_at = moved_at.max(job.record.next_at_ms);
            let waited = u64::try_from(now.saturating_sub(due_at)).unwrap_or(0);
            (METRICS.publication_turn_wait_seconds)
                .observe_duration(std::time::Duration::from_millis(waited));
            let engine = self.clone();
            let spawned = std::thread::Builder::new()
                .name("engine-publication".to_owned())
                .spawn(move || {
                    if let Err(error) = engine.run_turn(&turn) {
                        tracing::warn!(artifact = %turn.artifact, %error, "a publication turn failed");
                    }
                });
            match spawned {
                Ok(_) => turned += 1,
                Err(error) => {
                    tracing::warn!(%error, "a publication turn did not start");
                    break;
                }
            }
        }
        turned
    }

    /// Cancels a job: it ends `cancelled`, the step in flight is stopped, and what its sends left
    /// open at the origin is aborted once nothing sends to it.
    pub fn cancel_publication(&self, artifact: ArtifactId) -> Result<Option<PublicationStatus>> {
        let core = &self.core;
        core.check_alive()?;
        loop {
            let Some(mut job) = read_job(core, &artifact)? else {
                return Ok(None);
            };
            if job.phase.is_ended() {
                return Ok(Some(job.status()));
            }
            let from = job.phase;
            let fence = job.record.fence;
            job.phase = JobPhase::Cancelled;
            job.ended_at_ms = Some(core.now_ms());
            job.record.fence = fence.saturating_add(1);
            if swap(core, from, &job)? {
                match core.publication.cancel(artifact, fence) {
                    Ok(()) => abort_left(core, artifact, &job.record.uploads),
                    // The origin would keep a part that comes after the abort of its upload.
                    Err(error) => {
                        tracing::warn!(%artifact, %error, uploads = ?job.record.uploads.keys(), "a cancelled publication's step did not stop: its uploads stay open until the origin's own rule ends them");
                    }
                }
                return Ok(Some(job.status()));
            }
        }
    }

    /// Starts an ended job of `artifact` again under `operation`, as a fresh attempt: its steps
    /// run anew from `encode`, under a fence above every fence the job used, so the remote
    /// process answers no outcome of the earlier attempt. Answers false where no ended job is
    /// known. A job refused before it was planned has no steps to run: it goes, and the caller
    /// orders the publication anew.
    pub(crate) fn restart_publication(
        &self,
        artifact: ArtifactId,
        operation: OperationId,
    ) -> Result<bool> {
        let core = &self.core;
        let Some(mut job) = read_job(core, &artifact)? else {
            return Ok(false);
        };
        if !job.phase.is_ended() {
            return Ok(false);
        }
        if job.record.encode.artifact.is_none() {
            write_job(core, &operation, |txn| {
                txn.delete_publication_intent(&artifact)
            })?;
            return Ok(false);
        }
        let from = job.phase;
        job.phase = JobPhase::Encoding;
        job.ended_at_ms = None;
        let record = &mut job.record;
        record.operation_id = operation;
        record.fence = record.fence.saturating_add(1);
        record.attempt = 0;
        record.next_at_ms = 0;
        record.step = StepKind::Encode;
        record.encoded = None;
        let left = std::mem::take(&mut record.uploads);
        record.location = None;
        record.copies.clear();
        record.reason = None;
        record.blocked_at_ms = None;
        record.repair = None;
        record.repairs = 0;
        record.lost.clear();
        let started = swap(core, from, &job)?;
        if started {
            // Its sends store under a new plan's keys: nothing goes on with these.
            abort_left(core, artifact, &left);
        }
        Ok(started)
    }

    /// The commit of a published root was refused: a condemnation took the copies it names of
    /// the objects `stale`, or the root's own where none is named. The job owes its send again,
    /// which stores a new copy of each and of the root, and no other object goes up. Answers
    /// whether a send is owed, by this refusal or an earlier one: a root no origin holds has no
    /// copy to replace, an ended job sends nothing, and one refused after its last repair ends
    /// failed.
    pub fn publication_stale(
        &self,
        artifact: ArtifactId,
        stale: &[agentrun_artifact_format::ObjectName],
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let mut job = read_job(core, &artifact)?.ok_or_else(|| no_job(artifact))?;
        if job.phase != JobPhase::Published {
            return Ok(!job.phase.is_ended());
        }
        let record = &mut job.record;
        if record.held_root.is_some() {
            return Ok(false);
        }
        let Some(location) = record.location.take() else {
            return Ok(false);
        };
        METRICS.publication_stale_copies_total.inc();
        if record.repairs >= MAX_REPAIRS {
            let named: Vec<String> = stale.iter().map(ToString::to_string).collect();
            let reason = format!(
                "condemnations took copies of its root {MAX_REPAIRS} times and once more, of: [{}]",
                named.join(", ")
            );
            tracing::warn!(%artifact, %reason, "a publication is given up");
            record.reason = Some(reason);
            job.phase = JobPhase::Failed;
            job.ended_at_ms = Some(core.now_ms());
            swap(core, JobPhase::Published, &job)?;
            return Ok(false);
        }
        tracing::info!(%artifact, objects = stale.len(), "a condemnation took copies a root names: the send stores new ones");
        record.repair = Some(CopyRepair {
            location,
            copies: record.copies.clone(),
            stale: stale.to_vec(),
        });
        record.step = StepKind::Send;
        record.repairs = record.repairs.saturating_add(1);
        record.next_at_ms = 0;
        job.phase = JobPhase::Sending;
        if swap(core, JobPhase::Published, &job)? {
            core.jobs.wake.nudge();
            return Ok(true);
        }
        let moved = read_job(core, &artifact)?;
        Ok(moved.is_some_and(|job| !job.phase.is_ended()))
    }

    /// The artifact is `ready` and its readiness acknowledged: the job ends, kept for the
    /// terminal retention. A job not yet published is refused.
    pub fn publication_readied(&self, artifact: ArtifactId) -> Result<PublicationStatus> {
        let core = &self.core;
        core.check_alive()?;
        let mut job = read_job(core, &artifact)?.ok_or_else(|| no_job(artifact))?;
        match job.phase {
            JobPhase::Ready => return Ok(job.status()),
            JobPhase::Published => {}
            other => {
                return Err(EngineError::invalid(format!(
                    "the publication of {artifact} is {} and has nothing to ready",
                    other.as_str()
                )));
            }
        }
        job.phase = JobPhase::Ready;
        job.ended_at_ms = Some(core.now_ms());
        if swap(core, JobPhase::Published, &job)? {
            Ok(job.status())
        } else {
            self.publication_status(artifact)?
                .ok_or_else(|| no_job(artifact))
        }
    }

    /// Runs the job a turn holds.
    fn run_turn(&self, turn: &Turn) -> Result<PublicationStatus> {
        let core = &self.core;
        let artifact = turn.artifact;
        loop {
            core.check_alive()?;
            let job = read_job(core, &artifact)?.ok_or_else(|| no_job(artifact))?;
            let now = core.now_ms();
            match job.phase {
                JobPhase::Encoding | JobPhase::Sending => {
                    if job.record.next_at_ms > now {
                        return Ok(job.status());
                    }
                    if !self.run_step(job)? {
                        // Another writer moved the job: read it again.
                        continue;
                    }
                }
                JobPhase::Blocked => {
                    if !job.due(now, core.started_ms) {
                        return Ok(job.status());
                    }
                    // The operator is asked again: the step owed runs under the next fence.
                    let mut asked = job.clone();
                    asked.phase = match job.record.step {
                        StepKind::Send => JobPhase::Sending,
                        // A job owes no handoff's generation: those steps belong to no job.
                        StepKind::Encode | StepKind::Round | StepKind::Stop => JobPhase::Encoding,
                    };
                    asked.record.next_at_ms = 0;
                    asked.record.blocked_at_ms = None;
                    swap(core, JobPhase::Blocked, &asked)?;
                }
                _ => return Ok(job.status()),
            }
        }
    }

    /// Orders the job's owed step and records its outcome. Answers false where the row moved
    /// on before the outcome was recorded.
    fn run_step(&self, mut job: Job) -> Result<bool> {
        let core = &self.core;
        if !job.record.lost.is_empty() {
            let (tenant, record) = (job.artifact_id.tenant(), &job.record);
            let held =
                crate::entry::served_hold::hold_lost(core, &record.directory, &record.lost, tenant);
            if let Err(error) = held {
                let from = job.phase;
                let next = Next::Unanswered {
                    retryable: agentrun_error::ErrorExt::is_retryable(&error),
                    reason: error.to_string(),
                };
                return swap(core, from, &self.settle_step(job, next));
            }
            job.record.lost.clear();
        }
        // Held until the row says what the encode left. A publication is what lets the node drop
        // its own copies, so it is admitted above the level that other work stops at, wherever the
        // filesystem can hold what it writes beside what every capture and job is about to.
        let _room = if job.phase == JobPhase::Encoding {
            let need = encode_need(&job.record);
            match core.ledger.relieving(&core.publication_dir(), &need) {
                Ok(room) => Some(room),
                Err(refused) => {
                    let from = job.phase;
                    let next = Next::Unanswered {
                        retryable: true,
                        reason: refused.to_string(),
                    };
                    return swap(core, from, &self.settle_step(job, next));
                }
            }
        } else {
            None
        };
        let artifact = job.artifact_id;
        let operation = job.record.operation_id;
        let step = match job.phase {
            JobPhase::Encoding => PublicationStep::Encode(Box::new(job.record.encode.clone())),
            _ => {
                let Some(content) = &job.record.encoded else {
                    let mut lost = job.clone();
                    lost.phase = JobPhase::Encoding;
                    lost.record.step = StepKind::Encode;
                    lost.record.fence = job.record.fence.saturating_add(1);
                    return swap(core, job.phase, &lost);
                };
                // A handoff moves no byte through the origin where its target imports the closure
                // from this node.
                let peers_only = job.record.is_for_peers(core);
                PublicationStep::Send(SendOrder {
                    artifact_id: artifact,
                    manifest_digest: content.manifest_digest,
                    uploads: job.record.uploads.clone(),
                    peers_only,
                    granted: if peers_only {
                        let mut granted =
                            crate::entry::served_hold::granted_copies::<D>(&job.record.directory)?;
                        granted.extend(job.record.referenced().copied());
                        granted
                    } else {
                        Vec::new()
                    },
                    repair: job.record.repair.clone(),
                })
            }
        };
        let value = serde_json::to_value(&step).context(RecordSnafu {
            what: "a publication step",
        })?;
        let fence = job.record.fence;
        kp::kp_pj1(&operation);
        let ordered = std::time::Instant::now();
        let answered = core
            .publication
            .publish(job.record.sandbox_id, artifact, fence, &value);
        kp::kp_pj2(&operation);
        let heard = answered.is_ok();
        let next = match answered {
            Ok(value) => outcome_of(value),
            Err(error) => {
                use agentrun_error::ErrorExt;
                Next::Unanswered {
                    retryable: error.is_retryable(),
                    reason: error.to_string(),
                }
            }
        };
        let from = job.phase;
        if job.record.encode.class == StepClass::Handoff {
            let phase = match from {
                JobPhase::Encoding => HandoffPhase::Encode,
                _ => HandoffPhase::Layout,
            };
            let phases = METRICS.handoff_phase_seconds.with(phase);
            phases.observe_duration(ordered.elapsed());
        }
        let moved = self.settle_step(job, next);
        let recorded = swap(core, from, &moved)?;
        kp::kp_pj3(&operation);
        // A chain encoded from the checkpoint's own image makes that image a flat memory image
        // at once: linked, no byte copied.
        if recorded
            && from == JobPhase::Encoding
            && let Some((chain, image)) = own_image(core, &moved)
        {
            crate::entry::flat_build::link_image(core, chain, &image);
        }
        // An outcome that nobody heard is not acknowledged: what a send stored is found by its plan,
        // which goes with a send that ended.
        if recorded
            && (heard || moved.phase == JobPhase::Failed)
            && let Err(error) = core.publication.acknowledge(artifact, fence)
        {
            tracing::debug!(%artifact, fence, %error, "a step's outcome was not forgotten");
        }
        // A job that failed for good releases what its sends left open: no step will finish
        // those uploads.
        if recorded && moved.phase == JobPhase::Failed {
            abort_left(core, artifact, &moved.record.uploads);
        }
        Ok(recorded)
    }

    /// The job after its step answered `next`.
    fn settle_step(&self, job: Job, next: Next) -> Job {
        let core = &self.core;
        let now = core.now_ms();
        let mut moved = job;
        let record = &mut moved.record;
        record.fence = record.fence.saturating_add(1);
        let policy = RetryPolicy::new(
            core.settings.publication_retry_after,
            core.settings.publication_reprobe_after,
        );
        let fail = |moved: &mut Job, class: FailureClass, reason: String| {
            if class != FailureClass::Retryable {
                // A job that waits for an operator, or ends, says why where the operator reads.
                tracing::warn!(artifact = %moved.artifact_id, step = ?moved.record.step, %class, %reason, "a publication step failed");
            } else {
                tracing::info!(artifact = %moved.artifact_id, step = ?moved.record.step, %reason, "a publication step is tried again");
            }
            let record = &mut moved.record;
            record.reason = Some(reason);
            match class {
                FailureClass::Retryable => {
                    record.attempt = record.attempt.saturating_add(1);
                    let wait = policy
                        .after(FailureClass::Retryable, core.jobs.draw())
                        .unwrap_or(policy.retry_after);
                    record.next_at_ms = now.saturating_add(millis(wait));
                }
                FailureClass::Blocked => {
                    moved.phase = JobPhase::Blocked;
                    record.blocked_at_ms = Some(now);
                    record.next_at_ms = now.saturating_add(millis(policy.reprobe_after));
                }
                FailureClass::Terminal => {
                    moved.phase = JobPhase::Failed;
                    moved.ended_at_ms = Some(now);
                }
            }
        };
        match next {
            Next::Unanswered { retryable, reason } => {
                let class = if retryable {
                    FailureClass::Retryable
                } else {
                    FailureClass::Blocked
                };
                fail(&mut moved, class, reason);
            }
            Next::Outcome(PublicationOutcome::Encoded { content })
                if moved.phase == JobPhase::Encoding =>
            {
                moved.phase = JobPhase::Sending;
                let record = &mut moved.record;
                record.step = StepKind::Send;
                record.encoded = Some(content);
                record.attempt = 0;
                record.next_at_ms = 0;
                record.reason = None;
            }
            Next::Outcome(PublicationOutcome::Sent {
                location, objects, ..
            }) if moved.phase == JobPhase::Sending => {
                moved.phase = JobPhase::Published;
                let record = &mut moved.record;
                record.location = Some(location);
                record.copies = objects;
                record.repair = None;
                record.uploads.clear();
                record.attempt = 0;
                record.next_at_ms = 0;
                record.reason = None;
                learn_held(core, record);
            }
            Next::Outcome(PublicationOutcome::Held { root, objects })
                if moved.phase == JobPhase::Sending =>
            {
                moved.phase = JobPhase::Published;
                let record = &mut moved.record;
                record.location = None;
                // The export's record: every object it holds in the store, and its root.
                record.copies = objects;
                record.held_root = Some(root);
                record.uploads.clear();
                record.attempt = 0;
                record.next_at_ms = 0;
                record.reason = None;
                learn_held(core, record);
            }
            // The origin holds no copy of an object that the closure names. The image of a
            // registered layer is encoded, and the closure carries it from now on; what a served
            // closure lies over is held here first, and the next send stores it.
            Next::Outcome(PublicationOutcome::Unreferenced { names })
                if moved.phase == JobPhase::Sending && moved.record.carry_base() =>
            {
                METRICS
                    .publication_bases_total
                    .with(PublishedBase::Lost)
                    .inc();
                tracing::warn!(artifact = %moved.artifact_id, layers = names.len(), first = ?names.first(), "the origin does not hold a registered layer that a publication named: the base is encoded");
                moved.phase = JobPhase::Encoding;
                moved.record.owe_encode();
            }
            Next::Outcome(PublicationOutcome::Unreferenced { names })
                if moved.phase == JobPhase::Sending
                    && (names.iter())
                        .all(|name| moved.record.referenced().any(|copy| copy.name == *name)) =>
            {
                tracing::warn!(artifact = %moved.artifact_id, objects = names.len(), first = ?names.first(), "the origin does not hold what a checkpoint over a served closure named: the node gets it and stores it");
                let record = &mut moved.record;
                record.lost = (record.referenced())
                    .filter(|copy| names.contains(&copy.name))
                    .copied()
                    .collect();
                // A repair stays owed: a copy it was refused for is never bound again.
                record.attempt = 0;
                record.next_at_ms = 0;
                record.reason = None;
            }
            // What the encode laid out is not here, or its record does not read, as after a host
            // that lost its power: the checkpoint is encoded once more. A checkpoint that is gone
            // too ends the job at that step.
            Next::Outcome(PublicationOutcome::Gone)
                if moved.phase == JobPhase::Sending && !moved.record.encoded_again =>
            {
                tracing::warn!(artifact = %moved.artifact_id, "a publication's send found nothing laid out: it is encoded once more");
                moved.phase = JobPhase::Encoding;
                let record = &mut moved.record;
                record.encoded_again = true;
                // The send after it stores the same objects, and goes on where this one stopped.
                let uploads = std::mem::take(&mut record.uploads);
                record.owe_encode();
                record.uploads = uploads;
            }
            Next::Outcome(PublicationOutcome::Gone) => fail(
                &mut moved,
                FailureClass::Terminal,
                "the publication's inputs left the node".to_owned(),
            ),
            Next::Outcome(PublicationOutcome::Failed {
                class,
                reason,
                open,
            }) => {
                if !open.is_empty() {
                    moved.record.uploads = open;
                }
                fail(&mut moved, class, reason);
            }
            Next::Outcome(other) => {
                let reason = format!(
                    "the {} step answered an outcome of another step: {other:?}",
                    moved.phase.as_str()
                );
                fail(&mut moved, FailureClass::Blocked, reason);
            }
        }
        moved
    }
}

/// What the encode of a job writes into the publication store at most: the written bytes of its
/// memory image and of its disk's deltas, or of its flat disk. The base of a disk is not counted:
/// the store holds its layer from the first publication over it on.
fn encode_need(record: &JobRecord) -> crate::ledger::Need {
    use agentrun_publication::MemoryPlan;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    let directory = Path::new(&record.directory);
    let written = |path: &Path| {
        std::fs::metadata(path).map_or(0u64, |meta| meta.blocks().saturating_mul(512))
    };
    let memory = match &record.encode.memory {
        Some(MemoryPlan::Encode { image, .. }) => written(&directory.join(&image.image)),
        _ => 0,
    };
    let disk = match &record.encode.disk {
        Some(DiskPlan::Local(local)) => local.deltas.iter().map(|delta| written(delta)).sum(),
        Some(DiskPlan::Cut(cut)) => cut.checkpoints.iter().map(|delta| written(delta)).sum(),
        Some(DiskPlan::Flat(flat)) => written(&directory.join(&flat.blob)),
        Some(DiskPlan::Blob) | None => 0u64,
    };
    crate::ledger::Need {
        output: memory.saturating_add(disk),
        ..crate::ledger::Need::default()
    }
}

/// Aborts the uploads that the sends of an ended job left open at the origin.
fn abort_left<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    uploads: &std::collections::BTreeMap<String, String>,
) {
    if !uploads.is_empty()
        && let Err(error) = core.publication.abort_uploads(uploads)
    {
        tracing::warn!(%artifact, %error, uploads = ?uploads.keys(), "an ended job's open uploads were not aborted");
    }
}

/// What a published job holds on the node: its manifest, the objects its root binds and the
/// manifest's canonical bytes. None before its encode.
fn held_of(
    record: &JobRecord,
) -> Option<(
    agentrun_identity::ObjectDigest,
    Vec<agentrun_identity::ObjectDigest>,
    &str,
)> {
    if record.reclaimed {
        return None;
    }
    let encoded = record.encoded.as_ref()?;
    let manifest = agentrun_identity::ObjectDigest::from_bytes(*encoded.manifest_digest.as_bytes());
    // An object that the closure references is at the origin, not here.
    let objects = record
        .copies
        .iter()
        .filter(|copy| copy.new || !record.referenced().any(|of| of.name == copy.name))
        .filter_map(|copy| match copy.name {
            agentrun_artifact_format::ObjectName::Content(digest) => Some(digest),
            agentrun_artifact_format::ObjectName::Assigned(_) => None,
        })
        .collect();
    Some((manifest, objects, encoded.manifest.as_str()))
}

/// Learns a published job's manifest as held.
fn learn_held<D: Driver + 'static>(core: &Core<D>, record: &JobRecord) {
    if let Some((manifest, objects, canonical)) = held_of(record) {
        core.held
            .learn(manifest, objects, Some(canonical.as_bytes()));
    }
}

/// Reclaims the export record of `artifact`, a handoff's publication held for the node's peers:
/// see [`reclaim_files`]. Answers what was taken; none where no export record is held. Refused
/// while the job owes work, while an encoder holds the store, or while the owners cannot be
/// gathered.
pub(crate) fn reclaim_export<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
) -> Result<Option<crate::entry::owners::Taken>> {
    let Some(job) = read_job(core, &artifact)? else {
        return Ok(None);
    };
    if job.record.held_root.is_none() {
        return Ok(None);
    }
    reclaim_files(core, job, "a handoff's export was reclaimed").map(Some)
}

/// Evicts the landed publication of `artifact`, one the origin holds and whose readiness was
/// acknowledged: see [`reclaim_files`]. Answers what was taken; none where the job is no landed
/// publication the node still holds.
pub(crate) fn evict_landed<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
) -> Result<Option<crate::entry::owners::Taken>> {
    let Some(job) = read_job(core, &artifact)? else {
        return Ok(None);
    };
    if !landed(&job) {
        return Ok(None);
    }
    reclaim_files(core, job, "a landed publication was evicted").map(Some)
}

/// Whether `job` is a landed publication the node still holds: ready, stored at the origin, no
/// handoff's export, not reclaimed.
fn landed(job: &Job) -> bool {
    job.phase == JobPhase::Ready
        && job.record.location.is_some()
        && job.record.held_root.is_none()
        && !job.record.reclaimed
}

/// Calls `each` with every publication row in `phases`, one in memory at a time, at one state of
/// the store; ends at the first error. Every ended publication keeps its row for a time, so there
/// are far more rows than any reader wants.
fn each_row<D: Driver + 'static>(
    core: &Core<D>,
    phases: &[JobPhase],
    mut each: impl FnMut(&NodeView<'_>, &PublicationIntentRow) -> Result<()>,
) -> Result<()> {
    let mut outcome = Ok(());
    let read = core.store.node().read(|view| {
        for phase in phases {
            view.each_publication_intent(phase.as_str(), |row| {
                outcome = each(view, &row);
                outcome.is_ok()
            })?;
        }
        Ok(())
    });
    outcome.and(read.context(StoreSnafu))
}

/// The landed publications the node holds, the one that ended first first, with when each ended.
pub(crate) fn landed_publications<D: Driver + 'static>(
    core: &Core<D>,
) -> Result<Vec<(i64, ArtifactId)>> {
    let mut landed_jobs = Vec::new();
    each_row(core, &[JobPhase::Ready], |_, row| {
        let job = Job::of(row)?;
        if landed(&job) {
            landed_jobs.push((job.ended_at_ms.unwrap_or(0), job.artifact_id));
        }
        Ok(())
    })?;
    landed_jobs.sort();
    Ok(landed_jobs)
}

/// Ends the published jobs nobody has touched since `before_ms`: the word that their artifact is
/// ready was lost, or never came. An archive and a replica round end theirs themselves. Answers
/// how many ended.
pub(crate) fn end_untold<D: Driver + 'static>(core: &Core<D>, before_ms: i64) -> usize {
    let rows = match core
        .store
        .node()
        .read(|view| view.publication_intents_in(JobPhase::Published.as_str()))
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "the published jobs were not read");
            return 0;
        }
    };
    let mut ended = 0;
    for row in rows.iter().filter(|row| row.updated_at_ms < before_ms) {
        // One that does not read is reported by the schedule.
        let Ok(mut job) = Job::of(row) else { continue };
        if matches!(
            job.record.kind,
            PublicationKind::Archive | PublicationKind::Replica
        ) {
            continue;
        }
        job.phase = JobPhase::Ready;
        job.ended_at_ms = Some(core.now_ms());
        match swap(core, JobPhase::Published, &job) {
            Ok(true) => {
                tracing::info!(artifact = %job.artifact_id, "a published job ends: nobody said that its artifact is ready");
                ended += 1;
            }
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(artifact = %job.artifact_id, %error, "a published job was not ended");
            }
        }
    }
    ended
}

/// Reclaims the files of every job that ended before `before_ms` and was not reclaimed, before
/// history retention drops its row: answers how many were. One refused is tried at the next
/// sweep.
pub(crate) fn reclaim_ended<D: Driver + 'static>(core: &Core<D>, before_ms: i64) -> usize {
    let mut due = Vec::new();
    let ended = [JobPhase::Ready, JobPhase::Failed, JobPhase::Cancelled];
    let read = each_row(core, &ended, |view, row| {
        if row.ended_at_ms.is_none_or(|ended| ended >= before_ms) {
            return Ok(());
        }
        let job = match Job::of(row) {
            Ok(job) if !job.record.reclaimed => job,
            Ok(_) => return Ok(()),
            Err(error) => {
                tracing::warn!(artifact = %row.artifact_id, %error, "an ended publication does not read");
                return Ok(());
            }
        };
        let artifact = job.artifact_id;
        // What other nodes were told to read goes with its kept copy.
        match view.kept_copy(&artifact) {
            Ok(copy) if copy.as_ref().is_none_or(|copy| copy.ask_at_ms.is_none()) => due.push(job),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%artifact, %error, "the kept copy of an ended publication does not read");
            }
        }
        Ok(())
    });
    if let Err(error) = read {
        tracing::warn!(%error, "the ended publications were not read");
        return 0;
    }
    let mut reclaimed = 0;
    for batch in due.chunks(RECLAIM_BATCH) {
        // One that is refused leaves the rest to the next sweep: they wait for the same owners.
        match reclaim_batch(core, batch) {
            Ok(files) => reclaimed += files,
            Err(error) => {
                tracing::info!(%error, "the files of ended publications wait for the next sweep");
                break;
            }
        }
    }
    reclaimed
}

/// The most ended publications whose files go under one hold of the store: an encode waits for it.
const RECLAIM_BATCH: usize = 32;

/// Takes the files of each of `jobs`, which ended, under one hold of the store and one gathering of
/// the owners. Answers how many were reclaimed; one that fails is tried at the next sweep.
fn reclaim_batch<D: Driver + 'static>(core: &Core<D>, jobs: &[Job]) -> Result<usize> {
    let artifacts = jobs.iter().map(|job| job.artifact_id).collect();
    let mut alone = StoreAlone::take(core, &artifacts)?;
    let published = core.publication_dir();
    let named: Vec<_> = (jobs.iter().map(|job| record_paths(&published, job))).collect();
    for paths in &named {
        alone.owners.await_turn(paths);
    }
    let mut reclaimed = 0;
    for (job, paths) in jobs.iter().zip(&named) {
        alone.owners.turn_of(paths);
        let done = "an ended publication's files were reclaimed";
        match take_files(core, &alone, job.clone(), done) {
            Ok(_) => reclaimed += 1,
            Err(error) => {
                // Its record names what it named: the rest of the batch leaves it.
                alone.owners.await_turn(paths);
                tracing::warn!(artifact = %job.artifact_id, %error, "an ended publication's files were not reclaimed");
            }
        }
    }
    Ok(reclaimed)
}

/// Takes the publication store's files of `job`: under the store's activity lock held exclusive,
/// each object its copies and its encoded record name and the root it keeps, where no other owner
/// names them; then the laid-out closure and the records the store keeps for the artifact. Its
/// manifest leaves the held index, and the record is emptied and marked reclaimed. Refused
/// while the job owes work, while an encoder holds the store, or while the owners cannot be
/// gathered.
fn reclaim_files<D: Driver + 'static>(
    core: &Core<D>,
    job: Job,
    done: &'static str,
) -> Result<crate::entry::owners::Taken> {
    let alone = StoreAlone::take(core, &std::iter::once(job.artifact_id).collect())?;
    take_files(core, &alone, job, done)
}

fn reclaim_refused(why: impl std::fmt::Display) -> EngineError {
    EngineError::Unsupported {
        what: format!("the reclaim of publication files now: {why}"),
        location: snafu::location!(),
    }
}

fn store_error<D: Driver + 'static>(
    what: &'static str,
) -> impl FnOnce(agentrun_publication::PublicationError) -> EngineError {
    move |error| {
        Core::<D>::subsystem(
            "publication store",
            what,
            agentrun_error::BoxError::new(error),
        )
    }
}

/// Holds the store for an encode, once a reclaim that runs ends.
fn encoding(
    store: &agentrun_publication::store::PublicationStore,
) -> agentrun_publication::Result<agentrun_publication::store::Activity> {
    use agentrun_publication::store::RECLAIM_WAIT;
    store
        .encoding_within(RECLAIM_WAIT, &agentrun_publication::Stop::new())?
        .ok_or_else(agentrun_publication::PublicationError::reclaiming)
}

/// The publication store held by its reclaim alone, with who owns its files beside the
/// publications that are reclaimed: those that still owe work among them.
struct StoreAlone {
    store: agentrun_publication::store::PublicationStore,
    owners: crate::entry::owners::Owners,
    _activity: agentrun_publication::store::Activity,
}

impl StoreAlone {
    /// Refused while an encoder holds the store, or while the owners cannot be gathered.
    fn take<D: Driver + 'static>(
        core: &Core<D>,
        reclaimed: &std::collections::BTreeSet<ArtifactId>,
    ) -> Result<StoreAlone> {
        let store = agentrun_publication::store::PublicationStore::open(&core.publication_dir())
            .map_err(store_error::<D>("open the publication store"))?;
        let Some(_activity) = store
            .reclaiming()
            .map_err(store_error::<D>("take the store's activity lock"))?
        else {
            return Err(reclaim_refused("an encoder holds the publication store"));
        };
        let except = crate::entry::owners::Except::Publications(reclaimed);
        match core.gather_owners(except)? {
            crate::entry::owners::Gathered::Owners(owners) => Ok(StoreAlone {
                store,
                owners,
                _activity,
            }),
            crate::entry::owners::Gathered::Waits(wait) => Err(reclaim_refused(wait.why)),
        }
    }
}

/// Takes the files of `job` that no owner of `alone` names, and marks its record reclaimed.
fn take_files<D: Driver + 'static>(
    core: &Core<D>,
    alone: &StoreAlone,
    mut job: Job,
    done: &'static str,
) -> Result<crate::entry::owners::Taken> {
    let artifact = job.artifact_id;
    let published = core.publication_dir();
    let store = &alone.store;
    let encoded = agentrun_publication::encode::EncodedPublication::read(store, &artifact)
        .ok()
        .flatten()
        .map(|encoded| encoded.objects())
        .unwrap_or_default();
    let mut paths = record_paths(&published, &job);
    paths.extend(
        encoded
            .iter()
            .map(|object| crate::entry::owners::object_path(&object.name)),
    );
    let taken = core.take_unowned(&published, paths, &alone.owners);
    store
        .release(&artifact)
        .map_err(store_error::<D>("release a publication's files"))?;
    if let Some((manifest, _, _)) = held_of(&job.record) {
        core.held.drop_entry(manifest);
    }
    // The record names nothing once its files went: a crash before this takes them again,
    // finding them gone.
    let from = job.phase;
    job.record.copies.clear();
    job.record.held_root = None;
    job.record.reclaimed = true;
    if !swap(core, from, &job)? {
        tracing::debug!(%artifact, "a publication's record moved on while its files were reclaimed");
    }
    tracing::info!(
        %artifact,
        removed = taken.removed.len(),
        bytes = taken.bytes,
        gone = taken.gone.len(),
        "{done}"
    );
    Ok(taken)
}

impl<D: Driver + 'static> Engine<D> {
    /// Evicts landed publications, the one that ended first first, while the publication store's
    /// filesystem is above `evict_above`, until it is back at `evict_to`: answers how many went and
    /// the bytes that freed. A pass stops at the first eviction refused: the next one would be too.
    pub(crate) fn guard_landed(&self) -> (usize, u64) {
        let core = &self.core;
        let Some(need) = core
            .disk
            .measure(&core.publication_dir())
            .and_then(|reading| crate::flat::eviction_need(reading, core.settings.disk_watermarks))
        else {
            return (0, 0);
        };
        let landed = match landed_publications(core) {
            Ok(landed) => landed,
            Err(error) => {
                tracing::warn!(%error, "the landed publications were not read");
                return (0, 0);
            }
        };
        let (mut evicted, mut bytes) = (0, 0u64);
        for (_, artifact) in landed {
            if bytes >= need {
                break;
            }
            match evict_landed(core, artifact) {
                Ok(Some(taken)) => {
                    evicted += 1;
                    bytes = bytes.saturating_add(taken.bytes);
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::info!(%artifact, %error, "a landed publication waits for the next pass of the guard");
                    break;
                }
            }
        }
        (evicted, bytes)
    }
}

/// The artifacts whose export record the node holds with no artifact row: the sweep reclaims
/// them.
pub(crate) fn orphan_exports<D: Driver + 'static>(core: &Core<D>) -> Result<Vec<ArtifactId>> {
    let ended = JobPhase::ALL.into_iter();
    let ended: Vec<JobPhase> = ended.filter(|p| !JobPhase::OWED.contains(p)).collect();
    let mut orphans = Vec::new();
    each_row(core, &ended, |view, row| {
        let artifact = view.artifact(&row.artifact_id).context(StoreSnafu)?;
        if artifact.is_none() && Job::of(row)?.record.held_root.is_some() {
            orphans.push(row.artifact_id);
        }
        Ok(())
    })?;
    Ok(orphans)
}

/// The paths, under the publication store, the node's publication records hold, but `skip`'s:
/// `objects/<name>` of every copy a root binds and `roots/<digest>` of the root the store keeps
/// for the artifact (a handoff's included), and of a job that still owes work what its encode
/// reads and what it wrote ([`owed_paths`]). A job that never ends holds its own files and
/// nothing else.
pub(crate) fn publication_owners<D: Driver + 'static>(
    core: &Core<D>,
    skip: Option<&std::collections::BTreeSet<ArtifactId>>,
) -> Result<std::collections::BTreeSet<String>> {
    use crate::entry::owners::unreadable;
    let mut names = std::collections::BTreeSet::new();
    // The files are read once the store's state is let go.
    let mut roots = Vec::new();
    let mut owing = Vec::new();
    let mut outcome = Ok(());
    let read = core.store.node().read(|view| {
        // Whatever its phase says: a row of a phase no build knows holds its files too.
        view.every_publication_intent(|row| {
            if skip.is_some_and(|skip| skip.contains(&row.artifact_id)) {
                return true;
            }
            let job = match Job::of(&row) {
                Ok(job) => job,
                Err(error) => {
                    let who = format!("the publication of {}", row.artifact_id);
                    outcome = Err(unreadable(who, &error));
                    return false;
                }
            };
            names.extend(stated_paths(&job));
            roots.push(job.artifact_id);
            if job.owes() {
                owing.push(job);
            }
            true
        })
    });
    read.context(StoreSnafu)?;
    outcome?;
    let published = core.publication_dir();
    names.extend(roots.iter().filter_map(|id| kept_root(&published, id)));
    for job in &owing {
        names.extend(owed_paths(&published, job)?);
    }
    Ok(names)
}

/// What the step that `job` still owes reads in the publication store at `published`: the chains
/// its encode stands on, and, once that encode committed its record there, every object it wrote
/// with the layers its chains stand on. An encode that has committed nothing yet holds the
/// store's activity lock while it writes, so no reclaim runs beside it.
fn owed_paths(
    published: &std::path::Path,
    job: &Job,
) -> Result<std::collections::BTreeSet<String>> {
    use crate::entry::owners::{chain_paths, object_path, unreadable};
    use agentrun_publication::{DiskBase, MemoryPlan};
    let who = || format!("the publication of {}", job.artifact_id);
    let mut paths = std::collections::BTreeSet::new();
    let mut documents = std::collections::BTreeSet::new();
    let mut chains = |of: [Option<agentrun_identity::ChainIdentity>; 2]| {
        documents.extend(of.into_iter().flatten().map(|chain| *chain.as_bytes()));
    };

    let order = &job.record.encode;
    let row = order.artifact.as_ref();
    let sealed = match &order.memory {
        Some(MemoryPlan::Sealed { chain, .. }) => Some(*chain),
        _ => None,
    };
    chains([sealed, row.and_then(|row| row.memory_chain)]);
    let image_reads = row.and_then(|row| row.image_reads.as_ref());
    paths.extend(image_reads.map(|object| object_path(&object.name)));
    let base = match &order.disk {
        Some(DiskPlan::Local(local)) => match &local.base {
            DiskBase::Chain(document) => Some(document),
            DiskBase::Registered(base) => Some(&base.document),
            DiskBase::Image(_) => None,
        },
        Some(DiskPlan::Cut(cut)) => Some(&cut.referenced),
        _ => None,
    };
    if let Some(base) = base {
        match std::fs::read_to_string(base) {
            Ok(text) => {
                let document = agentrun_identity::ObjectDigest::of_bytes(text.as_bytes());
                let named = chain_paths(&text, &document);
                paths.extend(named.ok_or_else(|| {
                    unreadable(who(), &format!("{} does not decode", base.display()))
                })?);
            }
            // The encode finds it gone too, and ends the job.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(unreadable(who(), &error)),
        }
    }

    if let Some(content) = &job.record.encoded {
        chains([content.memory_chain, content.rootfs_chain]);
    }
    let committed =
        agentrun_publication::encode::EncodedPublication::read_in(published, &job.artifact_id)
            .map_err(|error| unreadable(who(), &error))?;
    if let Some(encoded) = committed {
        let objects = encoded.objects();
        paths.extend(objects.iter().map(|object| object_path(&object.name)));
        let content = encoded.content();
        chains([content.memory_chain, content.rootfs_chain]);
    }
    for document in documents {
        let document = agentrun_identity::ObjectDigest::from_bytes(document);
        paths.extend(encoded_chain(published, job.artifact_id, &document)?);
    }
    Ok(paths)
}

/// What the record of `job` names in the publication store at `published`, whatever it still
/// owes: its copies, the root it holds and the root the store keeps for it.
fn record_paths(published: &std::path::Path, job: &Job) -> std::collections::BTreeSet<String> {
    stated_paths(job)
        .chain(kept_root(published, &job.artifact_id))
        .collect()
}

/// What the record of `job` states itself of those: its copies and the root it holds.
fn stated_paths(job: &Job) -> impl Iterator<Item = String> + '_ {
    let held = job
        .record
        .held_root
        .as_deref()
        .and_then(|root| agentrun_identity::ObjectDigest::parse(root).ok());
    (job.record.copies.iter().map(|copy| copy.name))
        .chain(
            job.record
                .toolkit_copies()
                .into_iter()
                .map(|copy| copy.name),
        )
        .map(|name| crate::entry::owners::object_path(&name))
        .chain(held.map(|root| crate::entry::owners::root_path(&root)))
}

/// The root that the publication store at `published` keeps for `artifact`.
fn kept_root(published: &std::path::Path, artifact: &ArtifactId) -> Option<String> {
    let text = std::fs::read_to_string(published.join(format!("{artifact}.root"))).ok()?;
    let root = agentrun_identity::ObjectDigest::parse(text.trim()).ok()?;
    Some(crate::entry::owners::root_path(&root))
}

/// What the chain document `document`, which the publication of `artifact` reads or wrote in the
/// store at `published`, names. A document that is gone went with its publication.
fn encoded_chain(
    published: &std::path::Path,
    artifact: ArtifactId,
    document: &agentrun_identity::ObjectDigest,
) -> Result<Vec<String>> {
    use crate::entry::owners::{chain_paths, object_path, unreadable};
    let path = published.join(object_path(&agentrun_artifact_format::ObjectName::Content(
        *document,
    )));
    let who = || format!("the publication of {artifact}");
    match std::fs::read_to_string(&path) {
        Ok(text) => chain_paths(&text, document)
            .ok_or_else(|| unreadable(who(), &format!("{document} does not decode"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(unreadable(who(), &error)),
    }
}

/// Learns the manifest of every row published, readied or not, as held; answers how many rows
/// it read.
pub(crate) fn learn_published<D: Driver + 'static>(core: &Core<D>) -> usize {
    let mut learned = 0;
    let read = each_row(core, &[JobPhase::Published, JobPhase::Ready], |_, row| {
        if let Ok(job) = Job::of(row) {
            learn_held(core, &job.record);
            learned += 1;
        }
        Ok(())
    });
    if let Err(error) = read {
        tracing::warn!(%error, "the published rows were not read for the held manifests");
    }
    learned
}

/// The jobs the node owes work: the handoffs', then the others', oldest change first.
fn owed<D: Driver + 'static>(core: &Core<D>) -> Result<Vec<(i64, Job)>> {
    let rows = core
        .store
        .node()
        .read(|view| {
            let mut rows = Vec::new();
            for phase in JobPhase::OWED {
                rows.extend(view.publication_intents_in(phase.as_str())?);
            }
            Ok(rows)
        })
        .context(StoreSnafu)?;
    let mut jobs = rows
        .iter()
        .map(|row| Ok((row.updated_at_ms, Job::of(row)?)))
        .collect::<Result<Vec<_>>>()?;
    jobs.sort_by_cached_key(|(updated, job)| {
        let background = job.record.encode.class != StepClass::Handoff;
        (background, *updated, job.artifact_id.to_string())
    });
    Ok(jobs)
}

/// The memory chain the node's publication of `artifact` encoded and its root names, whatever
/// became of the job since: none before its encode. Whether the store still holds the chain is
/// the caller's to ask.
pub(crate) fn published_memory_chain<D: Driver + 'static>(
    core: &Core<D>,
    artifact: &ArtifactId,
) -> Option<agentrun_identity::ChainIdentity> {
    let job = read_job(core, artifact).ok()??;
    job.record.encoded.as_ref()?.memory_chain
}

/// The memory chain of a checkpoint whose hold keeps memory layers over the served chain
/// `parent`, which the store holds whole: the layers encoded here as one generation over it, as the checkpoint's publication
/// encodes them. None where the hold keeps no memory layers.
pub(crate) fn layers_over_served<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &crate::engine::CheckpointRecord,
    artifact: ArtifactId,
    parent: agentrun_identity::ChainIdentity,
) -> Result<Option<agentrun_identity::ChainIdentity>> {
    let flight = core.encodes.enter(artifact);
    let running = flight.lock();
    let served = HeldMemory {
        chain: parent,
        referenced: Vec::new(),
    };
    let encoded = served_memory_plan(core, checkpoint, artifact, served);
    drop(running);
    core.encodes.leave(artifact, &flight);
    Ok(encoded?.map(|(_, chain)| chain))
}

/// The chain the node's publication of `artifact` took as sealed for its checkpoint's memory
/// file, as its job records it from the job's first write: for a held capture taken after
/// rounds, the rounds' chain with the capture's diff as its newest generation. None where no
/// job of it is written or its memory plan is not a sealed chain.
pub(crate) fn sealed_chain<D: Driver + 'static>(
    core: &Core<D>,
    artifact: &ArtifactId,
) -> Option<agentrun_identity::ChainIdentity> {
    let job = read_job(core, artifact).ok()??;
    match &job.record.encode.memory {
        Some(agentrun_publication::MemoryPlan::Sealed { chain, .. }) => Some(*chain),
        _ => None,
    }
}

/// The chain the node's publication of `artifact` made of its checkpoint's own memory image, as
/// [`own_image`] reads it: none for any other publication, and before its encode.
pub(crate) fn own_chain<D: Driver + 'static>(
    core: &Core<D>,
    artifact: &ArtifactId,
) -> Option<agentrun_identity::ChainIdentity> {
    let job = read_job(core, artifact).ok()??;
    own_image(core, &job).map(|(chain, _)| chain)
}

/// The chain a job encoded from its checkpoint's own memory image, and that image: a job past
/// its encode, of a checkpoint creates restore from, whose memory was a full image the encode
/// made a chain of, or the chain its startup build recorded over that image. No other sealed
/// chain: a diff over rounds or a layer over a served chain is not the image whole.
fn own_image<D: Driver + 'static>(
    core: &Core<D>,
    job: &Job,
) -> Option<(agentrun_identity::ChainIdentity, std::path::PathBuf)> {
    if !matches!(
        job.record.kind,
        PublicationKind::Snapshot | PublicationKind::Fork | PublicationKind::Template
    ) || !matches!(
        job.phase,
        JobPhase::Sending | JobPhase::Published | JobPhase::Ready
    ) {
        return None;
    }
    let directory = std::path::Path::new(&job.record.directory);
    let own = match &job.record.encode.memory {
        Some(agentrun_publication::MemoryPlan::Encode { image, .. }) => {
            let chain = job.record.encoded.as_ref()?.memory_chain?;
            Some((chain, directory.join(&image.image)))
        }
        Some(agentrun_publication::MemoryPlan::Sealed { file, chain, .. })
            if recorded_of(core, job.artifact_id) == Some(*chain) =>
        {
            Some((*chain, directory.join(file)))
        }
        _ => None,
    };
    // A job that ended keeps no checkpoint: its image may be gone with the checkpoint's row.
    own.filter(|(_, image)| job.phase != JobPhase::Ready || image.is_file())
}

/// Every chain a job encoded from its checkpoint's own image, with that image.
pub(crate) fn own_images<D: Driver + 'static>(
    core: &Core<D>,
) -> Vec<(agentrun_identity::ChainIdentity, std::path::PathBuf)> {
    let read = core.store.node().read(|view| {
        let mut rows = Vec::new();
        for phase in [JobPhase::Sending, JobPhase::Published, JobPhase::Ready] {
            rows.extend(view.publication_intents_in(phase.as_str())?);
        }
        Ok(rows)
    });
    match read {
        Ok(rows) => rows
            .iter()
            .filter_map(|row| Job::of(row).ok())
            .filter_map(|job| own_image(core, &job))
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "the publications' own images were not read");
            Vec::new()
        }
    }
}

/// Writes the row of a new job; where another caller's stands already, that job is the answer.
fn insert_job<D: Driver + 'static>(core: &Core<D>, job: &Job) -> Result<PublicationStatus> {
    let row = job.row(core.now_ms())?;
    let found = write_job(core, &job.record.operation_id, |txn| {
        if let Some(row) = txn.publication_intent(&job.artifact_id)? {
            return Ok(Some(row));
        }
        txn.insert_publication_intent(&row)?;
        Ok(None)
    })?;
    match found {
        Some(row) => Ok(Job::of(&row)?.status()),
        None => {
            core.jobs.wake.nudge();
            Ok(job.status())
        }
    }
}

fn no_job(artifact: ArtifactId) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: format!("no publication of {artifact} is known here"),
        location: snafu::location!(),
    }
}

fn millis(duration: std::time::Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "publish.test.rs"]
pub(crate) mod tests;
