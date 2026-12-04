//! Flattens: one memory chain this node holds whole, decoded into a new file, or the pages of
//! later generations placed onto a file (`onto`). Only the job's `roots` are read; nothing is
//! fetched. Each data object is checked against its digest before it is used, so a flatten
//! never places a page of an object that is not what its chain names.
//!
//! A request for a key already running waits for it. A cancel waits 20 s, then answers a
//! retryable refusal.

use std::collections::{BTreeSet, HashMap};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_artifact_format::{GenerationData, ObjectName, PAGE_SIZE};
use agentrun_error::{ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_layer_codec::{ByteSource, ReadScratch};
use agentrun_pager::PageSource;
use agentrun_remote_reads::{CompleteDirectory, CompleteObjects, Naming, ObjectRef};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use snafu::{Location, ResultExt, Snafu};
use tokio::sync::watch;

use crate::chains::open_memory;
use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;
use crate::records::RecordVersion;
use crate::records::jobs::{FlattenEnd, FlattenJob, FlattenOutcome, valid_key};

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

/// One object read from complete local directories alone.
#[derive(Clone, Debug)]
pub struct LocalObject {
    dirs: Arc<Vec<CompleteDirectory>>,
    object: ObjectRef,
}

impl LocalObject {
    /// `object` read from `dirs` alone.
    pub fn over(dirs: Arc<Vec<CompleteDirectory>>, object: ObjectRef) -> Self {
        LocalObject { dirs, object }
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
        NotHeldSnafu {
            object: self.object.name.to_string(),
        }
        .fail()
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    done: watch::Receiver<Option<FlattenOutcome>>,
}

/// The flattens of one process.
#[derive(Default)]
pub struct Flattens {
    running: Mutex<HashMap<String, Running>>,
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
                Some(run) => run.done.clone(),
                None => {
                    let stop = Arc::new(AtomicBool::new(false));
                    let (sender, receiver) = watch::channel(None);
                    running.insert(
                        job.key.clone(),
                        Running {
                            stop: Arc::clone(&stop),
                            done: receiver.clone(),
                        },
                    );
                    let this = Arc::clone(self);
                    tokio::spawn(async move {
                        let key = job.key.clone();
                        let ran = tokio::task::spawn_blocking(move || run(&job, &stop)).await;
                        let end = ran.unwrap_or_else(|error| FlattenEnd::Failed {
                            reason: format!("the flatten panicked: {error}"),
                            retryable: true,
                            out_of_space: false,
                        });
                        if matches!(end, FlattenEnd::Flattened { .. }) {
                            METRICS.flattens_total.inc();
                        }
                        sender.send_replace(Some(FlattenOutcome {
                            version: RecordVersion::CURRENT,
                            key: key.clone(),
                            end,
                        }));
                        this.running.lock().remove(&key);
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

/// Runs one flatten to its end. Blocking.
fn run(job: &FlattenJob, stop: &AtomicBool) -> FlattenEnd {
    if job.into.is_some() {
        return FlattenEnd::Failed {
            reason: "a flatten into a layer is not served by this remote process".into(),
            retryable: false,
            out_of_space: false,
        };
    }
    let dirs: Arc<Vec<CompleteDirectory>> = Arc::new(
        job.roots
            .iter()
            .map(|root| CompleteDirectory::new(root, Naming::Name))
            .collect(),
    );
    let source = |object: ObjectRef| LocalObject {
        dirs: Arc::clone(&dirs),
        object,
    };
    let opened = match open_memory(&job.manifest, source) {
        Ok(opened) => opened,
        Err(error) => return failed(&error),
    };
    let mut verified = 0u64;
    let mut checked = BTreeSet::new();
    for generation in &opened.document.generations {
        let object = match &generation.data {
            GenerationData::Empty => continue,
            GenerationData::Raw { object } | GenerationData::Zfile { object, .. } => object,
        };
        if !checked.insert(object.name) {
            continue;
        }
        match verify(&dirs, ObjectRef::new(object.name, object.size), stop) {
            Ok(bytes) => verified += bytes,
            Err(end) => return end,
        }
    }
    let onto: Option<BTreeSet<usize>> = job
        .onto
        .as_ref()
        .map(|o| o.generations.iter().map(|g| *g as usize).collect());
    let file = match open_output(job) {
        Ok(file) => file,
        Err(error) => return io_failed("cannot open the output", &error),
    };
    let chain = &opened.chain;
    let image_bytes = chain.bytes();
    if onto.is_none()
        && let Err(error) = file.set_len(image_bytes)
    {
        return io_failed("cannot size the output", &error);
    }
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
        let placed = |generation: usize| onto.as_ref().is_none_or(|g| g.contains(&generation));
        let bytes = (n * PAGE_SIZE) as usize;
        match source {
            PageSource::Unowned => {}
            PageSource::Zero { generation } => {
                if placed(generation) {
                    zero_pages += n;
                    if onto.is_some() {
                        if let Err(error) = file.write_all_at(&zeros[..bytes], page * PAGE_SIZE) {
                            return io_failed("cannot write the output", &error);
                        }
                        written += bytes as u64;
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
                            retryable: true,
                            out_of_space: false,
                        };
                    }
                    if let Err(error) = file.write_all_at(out, page * PAGE_SIZE) {
                        return io_failed("cannot write the output", &error);
                    }
                    data_pages += n;
                    written += bytes as u64;
                }
            }
        }
        page += n;
    }
    if !job.keep_writable
        && let Err(error) = file.set_permissions(std::fs::Permissions::from_mode(0o444))
    {
        return io_failed("cannot seal the output", &error);
    }
    FlattenEnd::Flattened {
        image_bytes,
        data_pages,
        zero_pages,
        written_bytes: written,
        verified_bytes: verified,
    }
}

fn open_output(job: &FlattenJob) -> io::Result<File> {
    if job.onto.is_some() {
        return OpenOptions::new().write(true).open(&job.output);
    }
    if let Some(parent) = job.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(&job.output);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&job.output)
}

/// Hashes `object` whole from `dirs` against its content name; answers its bytes.
fn verify(
    dirs: &Arc<Vec<CompleteDirectory>>,
    object: ObjectRef,
    stop: &AtomicBool,
) -> std::result::Result<u64, FlattenEnd> {
    let ObjectName::Content(digest) = object.name else {
        return Ok(0);
    };
    let source = LocalObject {
        dirs: Arc::clone(dirs),
        object,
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
