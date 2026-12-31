//! Flattens: one memory chain this node holds whole, decoded into a new file, or the pages of
//! later generations placed onto a file (`onto`), or into an empty layer the node made (`into`).
//! Only the job's `roots` are read, and the node's sparse cache where the job says so (`chunks`), an
//! entry of which is kept while it is read; nothing is fetched.
//!
//! A flatten into a layer fills a sealed layer that copies a part of the chain: the generations
//! `onto` names (every generation where it names none), which must be consecutive. The layer is an
//! empty writer of the chain's size; each page whose newest owner is in the part is written to its
//! payload as data or marked zero, every other page is left to the layer's parent, and the layer
//! is sealed naming the part (the chain's identity, its first and last generation, counted from
//! the chain's base). The node names the chain it expects in `into.chain`.
//!
//! Each data object is checked against its digest before it is used, so a flatten never places a
//! page of an object that is not what its chain names.
//!
//! A flatten that makes its output takes a name that is free, and leaves nothing under it unless it
//! ends well. One that is given its output writes to a regular file of one name alone.
//!
//! A request for a key already running waits for it, if it names the same output. A cancel waits
//! 20 s, then answers a retryable refusal.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, ObjectName, PAGE_SIZE};
use agentrun_cow::delta::{PartKind, RemotePart};
use agentrun_cow::{DeltaHeader, Ownership, OwnershipMap, PositionalIo};
use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_layer_codec::{ByteSource, LayerError, ReadScratch};
use agentrun_pager::{PageSource, PagerError};
use agentrun_remote_reads::{
    CHUNK, ChunkStore, CompleteDirectory, CompleteObjects, Naming, ObjectRef,
};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use snafu::{Location, ResultExt, Snafu};
use tokio::sync::watch;

use crate::chains::open_memory;
use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;
use crate::records::RecordVersion;
use crate::records::jobs::{FlattenEnd, FlattenJob, FlattenOutcome, valid_key};

mod output;

use output::Output;

/// How long a cancel waits for the flattens it stops.
pub const CANCEL_WAIT: Duration = Duration::from_secs(20);

/// Pages read and written at once.
const RUN_PAGES: u64 = 256;

/// A read of a complete local object that failed.
#[stack_trace_debug]
#[derive(Snafu)]
pub enum LocalReadError {
    #[snafu(display("{object} is not held whole in the flatten's roots"))]
    NotHeld {
        object: String,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("cannot read {object}"))]
    Read {
        object: String,
        #[snafu(source)]
        error: io::Error,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for LocalReadError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// One object read from what the node holds alone: complete local directories, and the sparse cache
/// where one is given.
#[derive(Clone, Debug)]
pub struct LocalObject {
    dirs: Arc<Vec<CompleteDirectory>>,
    chunks: Option<Arc<dyn ChunkStore>>,
    object: ObjectRef,
}

impl LocalObject {
    /// `object` read from `dirs` alone.
    pub fn over(dirs: Arc<Vec<CompleteDirectory>>, object: ObjectRef) -> Self {
        LocalObject {
            dirs,
            chunks: None,
            object,
        }
    }

    /// Fills `buf` from the sparse cache; `false` where it lacks a chunk of the range.
    fn read_chunks(&self, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
        let Some(chunks) = &self.chunks else {
            return Ok(false);
        };
        let range = offset / CHUNK..(offset + buf.len() as u64).div_ceil(CHUNK);
        let is_held = || {
            let records = chunks.records(&self.object, range.clone())?;
            io::Result::Ok(records.iter().all(|record| record.is_present()))
        };
        if !is_held()? {
            return Ok(false);
        }
        chunks.read(&self.object, offset, buf)?;
        // A chunk that the cache let go meanwhile may have read as zeros: its record went first.
        is_held()
    }
}

impl ByteSource for LocalObject {
    type Error = LocalReadError;

    fn len(&self) -> u64 {
        self.object.size
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        for dir in self.dirs.iter() {
            match dir.read(&self.object, offset, buf) {
                Ok(true) => return Ok(()),
                Ok(false) => continue,
                Err(error) => {
                    return Err(error).context(ReadSnafu {
                        object: self.object.name.to_string(),
                    });
                }
            }
        }
        let object = || self.object.name.to_string();
        match self.read_chunks(offset, buf) {
            Ok(true) => Ok(()),
            Ok(false) => NotHeldSnafu { object: object() }.fail(),
            Err(error) => Err(error).context(ReadSnafu { object: object() }),
        }
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    /// What it writes to: an ask for the key that names another file is not answered by it.
    output: PathBuf,
    done: watch::Receiver<Option<FlattenOutcome>>,
}

/// The flattens of one process.
#[derive(Default)]
pub struct Flattens {
    running: Mutex<HashMap<String, Running>>,
    /// The node's sparse cache, for the jobs that read it.
    chunks: Option<Arc<dyn ChunkStore>>,
}

impl std::fmt::Debug for Flattens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flattens")
            .field("running", &self.running.lock().len())
            .finish()
    }
}

impl Flattens {
    /// No flatten running.
    pub fn new() -> Arc<Self> {
        Arc::new(Flattens::default())
    }

    /// No flatten running; a job may read the sparse cache `chunks`.
    pub fn over(chunks: Option<Arc<dyn ChunkStore>>) -> Arc<Self> {
        Arc::new(Flattens {
            chunks,
            ..Flattens::default()
        })
    }

    /// Runs `job`, or waits for the flatten of its key already running.
    pub async fn flatten(self: &Arc<Self>, job: FlattenJob) -> Result<FlattenOutcome> {
        if !valid_key(&job.key) {
            return Err(RemoteError::refused(
                format!("a flatten key {:?} is not valid", job.key),
                false,
            ));
        }
        let mut done = {
            let mut running = self.running.lock();
            match running.get(&job.key) {
                Some(run) if run.output != job.output => {
                    return Err(RemoteError::refused(
                        format!("the flatten {} runs, and writes to another file", job.key),
                        true,
                    ));
                }
                Some(run) => run.done.clone(),
                None => {
                    let stop = Arc::new(AtomicBool::new(false));
                    let (sender, receiver) = watch::channel(None);
                    running.insert(
                        job.key.clone(),
                        Running {
                            stop: Arc::clone(&stop),
                            output: job.output.clone(),
                            done: receiver.clone(),
                        },
                    );
                    let this = Arc::clone(self);
                    let chunks = self.chunks.clone();
                    tokio::spawn(async move {
                        let key = job.key.clone();
                        let ran =
                            tokio::task::spawn_blocking(move || run(&job, chunks, &stop)).await;
                        let end = ran.unwrap_or_else(|error| FlattenEnd::Failed {
                            reason: format!("the flatten panicked: {error}"),
                            retryable: true,
                            out_of_space: false,
                        });
                        if matches!(end, FlattenEnd::Flattened { .. }) {
                            METRICS.flattens_total.inc();
                        }
                        // Before its answer: an ask that comes after the end starts a flatten of
                        // its own.
                        this.running.lock().remove(&key);
                        sender.send_replace(Some(FlattenOutcome {
                            version: RecordVersion::CURRENT,
                            key,
                            end,
                        }));
                    });
                    receiver
                }
            }
        };
        loop {
            if let Some(outcome) = done.borrow_and_update().clone() {
                return Ok(outcome);
            }
            if done.changed().await.is_err() {
                return Err(RemoteError::refused(
                    "the flatten ended without an outcome",
                    true,
                ));
            }
        }
    }

    /// Stops the flatten of `key`, or every one, and waits up to `wait` for them to end.
    pub async fn cancel(&self, key: Option<&str>, wait: Duration) -> Result<()> {
        let waiting: Vec<watch::Receiver<Option<FlattenOutcome>>> = {
            let running = self.running.lock();
            running
                .iter()
                .filter(|(k, _)| key.is_none_or(|key| key == k.as_str()))
                .map(|(_, run)| {
                    run.stop.store(true, Ordering::Release);
                    run.done.clone()
                })
                .collect()
        };
        let all = async {
            for mut done in waiting {
                while done.borrow_and_update().is_none() {
                    if done.changed().await.is_err() {
                        break;
                    }
                }
            }
        };
        tokio::time::timeout(wait, all)
            .await
            .map_err(|_| RemoteError::refused("a flatten is still stopping", true))
    }
}

fn failed(error: &RemoteError) -> FlattenEnd {
    let (reason, retryable) = error.refusal();
    FlattenEnd::Failed {
        reason,
        retryable,
        out_of_space: false,
    }
}

fn io_failed(what: &str, error: &io::Error) -> FlattenEnd {
    FlattenEnd::Failed {
        reason: format!("{what}: {error}"),
        retryable: true,
        out_of_space: error.raw_os_error() == Some(28),
    }
}

/// Whether the bytes of a held object do not decode: they are the same at the next try.
fn is_damage(error: &PagerError) -> bool {
    let PagerError::Read { source, .. } = error else {
        return false;
    };
    (source.as_any().downcast_ref::<LayerError>()).is_some_and(|error| error.refusal().is_some())
}

/// Runs one flatten to its end. Blocking.
fn run(job: &FlattenJob, chunks: Option<Arc<dyn ChunkStore>>, stop: &AtomicBool) -> FlattenEnd {
    let dirs: Arc<Vec<CompleteDirectory>> = Arc::new(
        job.roots
            .iter()
            .map(|root| CompleteDirectory::new(root, Naming::Name))
            .collect(),
    );
    let chunks = chunks.filter(|_| job.chunks);
    let source = |object: ObjectRef| LocalObject {
        dirs: Arc::clone(&dirs),
        chunks: chunks.clone(),
        object,
    };
    let opened = match open_memory(&job.manifest, source) {
        Ok(opened) => opened,
        Err(error) => return failed(&error),
    };
    let onto: Option<BTreeSet<usize>> = job
        .onto
        .as_ref()
        .map(|o| o.generations.iter().map(|g| *g as usize).collect());
    let generations = opened.document.generations.len();
    if let Some(last) = onto.as_ref().and_then(|part| part.last())
        && *last >= generations
    {
        return FlattenEnd::Failed {
            reason: format!("the chain has {generations} generations, and the part ends at {last}"),
            retryable: false,
            out_of_space: false,
        };
    }
    let placed = |generation: usize| onto.as_ref().is_none_or(|g| g.contains(&generation));
    let mut verified = 0u64;
    let mut checked = BTreeSet::new();
    // A generation that is not placed gives the job no byte: a round of a move, which places one,
    // reads what that one holds and not the whole chain beneath it.
    let read = (opened.document.generations.iter().enumerate())
        .filter(|(generation, _)| placed(*generation));
    for (_, generation) in read {
        let object = match &generation.data {
            GenerationData::Empty => continue,
            GenerationData::Raw { object } | GenerationData::Zfile { object, .. } => object,
        };
        if !checked.insert(object.name) {
            continue;
        }
        match verify(&source(ObjectRef::new(object.name, object.size)), stop) {
            Ok(bytes) => verified += bytes,
            Err(end) => return end,
        }
    }
    let chain = &opened.chain;
    let image_bytes = chain.bytes();
    let mut layer = match &job.into {
        Some(into) => match Layer::open(job, into, image_bytes, generations, onto.as_ref()) {
            Ok(layer) => Some(layer),
            Err(end) => return end,
        },
        None => None,
    };
    let made = match &layer {
        Some(_) => None,
        None if onto.is_some() => match Output::existing(&job.output, Some(image_bytes)) {
            Ok(output) => Some(output),
            Err(end) => return end,
        },
        None => match Output::create(&job.output, image_bytes) {
            Ok(output) => Some(output),
            Err(end) => return end,
        },
    };
    let file = match (&layer, &made) {
        (Some(layer), _) => layer.output.file().try_clone(),
        (None, Some(output)) => output.file().try_clone(),
        (None, None) => Err(io::ErrorKind::NotFound.into()),
    };
    let file = match file {
        Ok(file) => file,
        Err(error) => return io_failed("cannot open the output", &error),
    };
    // Where a page of the image lies in the output: its place, or its block of a layer's payload.
    let payload = layer.as_ref().map(|layer| layer.header.layout());
    let at = |page: u64| match &payload {
        Some(layout) => layout.block_offset(page),
        None => page * PAGE_SIZE,
    };
    let mut scratch = ReadScratch::new();
    let mut buf = vec![0u8; (RUN_PAGES * PAGE_SIZE) as usize];
    let zeros = vec![0u8; (RUN_PAGES * PAGE_SIZE) as usize];
    let (mut data_pages, mut zero_pages, mut written) = (0u64, 0u64, 0u64);
    let mut page = 0;
    while page < chain.pages() {
        if stop.load(Ordering::Acquire) {
            return FlattenEnd::Cancelled;
        }
        let (source, n) = chain.run_from(page, RUN_PAGES);
        let bytes = (n * PAGE_SIZE) as usize;
        match source {
            PageSource::Unowned => {}
            PageSource::Zero { generation } => {
                if placed(generation) {
                    zero_pages += n;
                    if let Some(layer) = layer.as_mut() {
                        if let Err(error) = layer.own(page..page + n, Ownership::Zero) {
                            return error;
                        }
                    } else if onto.is_some()
                        && let Some(output) = &made
                    {
                        match output.zero(page * PAGE_SIZE, &zeros[..bytes]) {
                            Ok(bytes) => written += bytes,
                            Err(error) => return io_failed("cannot write the output", &error),
                        }
                    }
                }
            }
            PageSource::Data {
                generation,
                data_page,
            } => {
                if placed(generation) {
                    let Some((fetch, Some(object))) = opened.readers.get(generation) else {
                        return FlattenEnd::Failed {
                            reason: format!("generation {generation} has no data object"),
                            retryable: false,
                            out_of_space: false,
                        };
                    };
                    let out = &mut buf[..bytes];
                    if let Err(error) =
                        fetch.read_blocking(generation, object, data_page, out, &mut scratch)
                    {
                        return FlattenEnd::Failed {
                            reason: error.to_string(),
                            retryable: !is_damage(&error),
                            out_of_space: false,
                        };
                    }
                    if let Err(error) = file.write_all_at(out, at(page)) {
                        return io_failed("cannot write the output", &error);
                    }
                    if let Some(layer) = layer.as_mut()
                        && let Err(error) = layer.own(page..page + n, Ownership::Data)
                    {
                        return error;
                    }
                    data_pages += n;
                    written += bytes as u64;
                }
            }
        }
        page += n;
    }
    if let Some(layer) = layer
        && let Err(error) = layer.end()
    {
        return error;
    }
    if !job.keep_writable
        && let Err(error) = file.set_permissions(std::fs::Permissions::from_mode(0o444))
    {
        return io_failed("cannot seal the output", &error);
    }
    if let Some(output) = made {
        output.keep();
    }
    FlattenEnd::Flattened {
        image_bytes,
        data_pages,
        zero_pages,
        written_bytes: written,
        verified_bytes: verified,
    }
}

/// A flatten's empty layer: its file, its header, and the map its pages own.
struct Layer {
    output: Output,
    header: DeltaHeader,
    map: OwnershipMap,
    part: RemotePart,
    /// The flatten seals the layer; else it leaves its map written whole for the next step.
    seals: bool,
}

impl Layer {
    /// Opens the empty writer `into` names for the part of `job`'s chain that `onto` names.
    fn open(
        job: &FlattenJob,
        into: &crate::records::jobs::IntoLayer,
        image_bytes: u64,
        generations: usize,
        onto: Option<&BTreeSet<usize>>,
    ) -> std::result::Result<Self, FlattenEnd> {
        let refused = |reason: String| FlattenEnd::Failed {
            reason,
            retryable: false,
            out_of_space: false,
        };
        let identity = match MemoryChainDocument::decode(job.manifest.as_bytes()) {
            Ok(frozen) => frozen.identity(),
            Err(error) => return Err(refused(error.to_string())),
        };
        if into.chain != identity.to_string() {
            return Err(refused(format!(
                "the layer is of chain {}, and the job's chain is {identity}",
                into.chain
            )));
        }
        let (first, last) = match onto {
            Some(part) => match (part.first(), part.last()) {
                (Some(first), Some(last)) if last - first + 1 == part.len() => (*first, *last),
                _ => return Err(refused("a layer's part is consecutive generations".into())),
            },
            None if generations > 0 => (0, generations - 1),
            None => return Err(refused("a chain of no generation fills no layer".into())),
        };
        let (Ok(placed), Ok(last)) = (u32::try_from(first), u32::try_from(last)) else {
            return Err(refused("a part's generation is past u32".into()));
        };
        // A layer filled in steps is the part from the first step's first generation; a later
        // step places what comes after what the steps before it placed.
        let first = match into.steps {
            Some(steps) if steps.first > placed => {
                return Err(refused(format!(
                    "a step places generation {placed}, below the part's first, {}",
                    steps.first
                )));
            }
            Some(steps) => steps.first,
            None => placed,
        };
        let output = Output::existing(&into.payload, None)?;
        let file = output.file();
        let io = PositionalIo::new(
            file.try_clone()
                .map_err(|error| io_failed("cannot open the layer", &error))?,
        );
        let header = agentrun_cow::file::read_header(&io)
            .map_err(|error| refused(format!("the layer: {error}")))?;
        if header.sealed || header.remote.is_some() || header.part_kind != PartKind::Payload {
            return Err(refused("the layer is not an empty writer".into()));
        }
        if header.size != image_bytes {
            return Err(refused(format!(
                "the layer is of {} bytes, and the chain of {image_bytes}",
                header.size
            )));
        }
        agentrun_cow::file::check_length(file, &header)
            .map_err(|error| refused(format!("the layer: {error}")))?;
        let map = if placed > first {
            agentrun_cow::file::load_written_map(file, &io, &header)
                .map_err(|error| refused(format!("the layer's map: {error}")))?
        } else {
            OwnershipMap::new(header.size)
                .map_err(|error| refused(format!("the layer: {error}")))?
        };
        Ok(Layer {
            output,
            header,
            map,
            part: RemotePart {
                digest: *identity.as_bytes(),
                first,
                last,
            },
            seals: into.steps.is_none_or(|steps| steps.seal),
        })
    }

    /// Records that the layer owns `pages` as `ownership`.
    fn own(
        &mut self,
        pages: std::ops::Range<u64>,
        ownership: Ownership,
    ) -> std::result::Result<(), FlattenEnd> {
        self.map
            .set_range(pages, ownership)
            .map_err(|error| FlattenEnd::Failed {
                reason: format!("the layer's map: {error}"),
                retryable: false,
                out_of_space: false,
            })
    }

    /// Writes the layer's map; then, where the flatten seals it, its CRC table and its header
    /// sealed and naming its part.
    fn end(self) -> std::result::Result<(), FlattenEnd> {
        let io = PositionalIo::new(
            (self.output.file().try_clone())
                .map_err(|error| io_failed("cannot seal the layer", &error))?,
        );
        let layout = self.header.layout();
        let pages = (0..layout.map_pages()).filter(|page| !self.map.page_is_inherit(*page));
        let sealing = |error: agentrun_cow::EngineError| FlattenEnd::Failed {
            reason: format!("cannot seal the layer: {error}"),
            retryable: true,
            out_of_space: false,
        };
        agentrun_cow::file::write_map_pages(&io, &layout, pages, |page, out| {
            if let Some(bytes) = self.map.page(page) {
                out.copy_from_slice(bytes);
            }
        })
        .map_err(sealing)?;
        if !self.seals {
            return Ok(());
        }
        let mut header = self.header;
        header.remote = Some(self.part);
        agentrun_cow::file::write_seal_tail(&io, &header, &self.map.encode_crc_table())
            .map_err(sealing)?;
        Ok(())
    }
}

/// Hashes the object of `source` whole against its content name; answers its bytes.
fn verify(source: &LocalObject, stop: &AtomicBool) -> std::result::Result<u64, FlattenEnd> {
    let object = source.object;
    let ObjectName::Content(digest) = object.name else {
        return Ok(0);
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut at = 0;
    while at < object.size {
        if stop.load(Ordering::Acquire) {
            return Err(FlattenEnd::Cancelled);
        }
        let want = (object.size - at).min(buf.len() as u64) as usize;
        if let Err(error) = source.read_exact_at(at, &mut buf[..want]) {
            return Err(FlattenEnd::Failed {
                reason: error.to_string(),
                retryable: true,
                out_of_space: false,
            });
        }
        hasher.update(&buf[..want]);
        at += want as u64;
    }
    let hashed: [u8; 32] = hasher.finalize().into();
    if hashed != *digest.as_bytes() {
        return Err(FlattenEnd::Failed {
            reason: format!("{} does not hash to its digest", object.name),
            retryable: false,
            out_of_space: false,
        });
    }
    Ok(object.size)
}

#[cfg(test)]
#[path = "flatten.test.rs"]
mod tests;
