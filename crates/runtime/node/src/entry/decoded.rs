//! The decoded store: the flat images that a template's chains are decoded into, each named by
//! what it reads as.
//!
//! An image is trusted by its name and its length, by every start after it. So whoever makes one
//! (a pull, a registration, a set held ahead of the starts) makes it whole under a name of its
//! own and links it into place, never over a file that stands there, and one image is made by
//! one caller at a time: the others wait for it, each until its own deadline, and then find it.

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use agentrun_artifact_format::DiskChainDocument;
use agentrun_chains::names::temporary_name;
use agentrun_error::BoxError;
use agentrun_launch::{Refusal, RefusalCode};
use agentrun_layer_codec::{ChainReader, PassBlocks, ReadScratch, SECTOR};
use agentrun_publication::ChainBase;
use agentrun_publication::store::FileSource;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::error::{EngineError, Result};
use crate::metrics::METRICS;
use crate::subsystems::chain_documents;

/// The bytes a decode reads at once.
const CHUNK: u64 = 1 << 20;

/// The threads that one image is decoded by at most.
const DECODERS: usize = 8;

/// The threads that decode beside their callers' own, for all images of the node together: a quarter
/// of its CPUs. The guests have the rest.
static HELPERS: LazyLock<AtomicUsize> = LazyLock::new(|| {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    AtomicUsize::new(cpus / 4)
});

/// A place among [`HELPERS`].
struct Helper;

impl Helper {
    /// A place, where one is free: nobody waits for one.
    fn take() -> Option<Helper> {
        HELPERS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |free| {
                free.checked_sub(1)
            })
            .ok()
            .map(|_| Helper)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        HELPERS.fetch_add(1, Ordering::AcqRel);
    }
}

/// The unit in which a decode leaves out what holds only zeros.
const HOLE: usize = 64 << 10;

static ZEROS: [u8; HOLE] = [0; HOLE];

/// The wait that a caller is advised whose deadline came before another's image did.
const RETRY_MS: u64 = 1_000;

/// The images that are being made in this process, each with who makes it.
static MAKING: LazyLock<Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);

fn io(what: &'static str, path: &Path) -> impl FnOnce(std::io::Error) -> EngineError {
    let path = path.to_path_buf();
    move |error| EngineError::Io {
        what,
        path,
        error,
        location: snafu::location!(),
    }
}

fn unread(what: &'static str) -> impl FnOnce(BoxError) -> EngineError {
    move |error| EngineError::Subsystem {
        subsystem: "template decode",
        what,
        error,
        location: snafu::location!(),
    }
}

/// Whether the store holds the image `path` of `size` bytes.
pub(super) fn stands(path: &Path, size: u64) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.len() == size)
}

/// Holds the image `path` of `size` bytes: one that stands is held, and so is one that another
/// caller makes meanwhile, waited for until `until`; else `make` makes it. A caller whose `make`
/// fails leaves the next one to try.
pub(super) fn hold(
    path: &Path,
    size: u64,
    until: Option<Instant>,
    make: impl FnOnce() -> Result<()>,
) -> Result<()> {
    super::image_uses::uses(path);
    if stands(path, size) {
        return Ok(());
    }
    let making = Arc::clone(MAKING.lock().entry(path.to_path_buf()).or_default());
    let held = {
        let turn = match until {
            Some(until) => making.try_lock_until(until),
            None => Some(making.lock()),
        };
        match turn {
            None => Err(EngineError::refused(Refusal::busy(
                format!("another start still makes the image {}", path.display()),
                RETRY_MS,
            ))),
            Some(_) if stands(path, size) => Ok(()),
            Some(_) => make(),
        }
    };
    let mut all = MAKING.lock();
    drop(making);
    if all
        .get(path)
        .is_some_and(|making| Arc::strong_count(making) == 1)
    {
        all.remove(path);
    }
    held
}

/// Holds the image that the layers `base` of `document` make, which a checkpoint's root names as its
/// template's: decoded once in `data_dir`, for every chain over them. `layers` brings their files,
/// where nobody made the image before. Answers the image and how many layers it is.
pub(super) fn hold_base(
    data_dir: &Path,
    document: &DiskChainDocument,
    base: &ChainBase,
    until: Instant,
    layers: impl FnOnce() -> Result<Vec<PathBuf>>,
) -> Result<(PathBuf, usize)> {
    let path = chain_documents::decoded_image(data_dir, base.image.as_bytes());
    let count = usize::try_from(base.layers).unwrap_or(usize::MAX);
    hold(&path, base.size, Some(until), || {
        let layers = layers()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io("create the decoded store", dir))?;
        }
        let mut lowest = document.clone();
        lowest.lowers.truncate(count);
        tracing::info!(image = %path.display(), layers = count, "a checkpoint's template is decoded for its disks");
        decode_chain(&lowest, &layers, &path)
    })?;
    Ok((path, count))
}

/// Gives the finished image `staged` its name `path`, and removes the name it was made under. An
/// image that stands there is kept, since a VM may read it already; a file of another size than
/// `size` was never held, and makes way.
pub(super) fn place(staged: &Path, path: &Path, size: u64) -> Result<()> {
    let link = || match fs::hard_link(staged, path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(stands(path, size)),
        linked => linked.map(|()| true),
    };
    let placed = link().and_then(|placed| match placed {
        true => Ok(true),
        false => fs::remove_file(path).and_then(|()| link()),
    });
    let _ = fs::remove_file(staged);
    match placed.map_err(io("place a decoded image", path))? {
        true => Ok(()),
        false => Err(EngineError::refused(Refusal::new(
            RefusalCode::NodeFault,
            format!("a file of another size stands at {}", path.display()),
        ))),
    }
}

/// Decodes the chain `document`, each layer a local file in `layers`, into the sparse flat image
/// `into`. Blocks of zeros that a layer stores are left out, as those are that no layer holds.
pub(crate) fn decode_chain(
    document: &DiskChainDocument,
    layers: &[PathBuf],
    into: &Path,
) -> Result<()> {
    let name = into.file_name().unwrap_or_default().to_string_lossy();
    let staged = into.with_file_name(temporary_name(&name, "decode"));
    let began = Instant::now();
    let decoded = decode_into(document, layers, &staged);
    if let Err(error) = decoded {
        let _ = fs::remove_file(&staged);
        return Err(error);
    }
    METRICS.images_decoded_total.inc();
    METRICS
        .image_decode_seconds
        .observe_duration(began.elapsed());
    place(&staged, into, document.virtual_size)
}

/// The pieces of the disk that hold data, in the disk's order, each of at most [`CHUNK`] bytes, in
/// batches of about [`CHUNK`]: pieces that lie side by side are one thread's, since the blocks they lie
/// in are often the same.
fn batches(data: impl Iterator<Item = std::ops::Range<u64>>) -> Vec<Vec<std::ops::Range<u64>>> {
    let mut batches: Vec<Vec<std::ops::Range<u64>>> = Vec::new();
    let mut bytes = CHUNK;
    for run in data {
        let mut at = run.start;
        while at < run.end {
            let end = run.end.min(at + CHUNK);
            if bytes >= CHUNK {
                batches.push(Vec::new());
                bytes = 0;
            }
            bytes += end - at;
            if let Some(batch) = batches.last_mut() {
                batch.push(at..end);
            }
            at = end;
        }
    }
    batches
}

/// Has `work` done for each of `batches`, each by one thread: the caller's, and as many helpers as
/// there are places for, up to [`DECODERS`] in all. The first failure ends the others after the batch
/// they are at.
fn share_out<T: Sync>(
    batches: &[T],
    threads: usize,
    work: impl Fn(&mut dyn Iterator<Item = &T>) -> Result<()> + Sync,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let run = || {
        let mut own = std::iter::from_fn(|| {
            if failed.load(Ordering::Acquire) {
                return None;
            }
            batches.get(next.fetch_add(1, Ordering::AcqRel))
        });
        work(&mut own).inspect_err(|_| failed.store(true, Ordering::Release))
    };
    std::thread::scope(|scope| {
        let helpers: Vec<_> = (1..threads)
            .map_while(|_| Helper::take())
            .map_while(|place| {
                let help = || {
                    let _place = place;
                    run()
                };
                // One that does not start leaves its share to the others.
                std::thread::Builder::new()
                    .name("image-decode".to_owned())
                    .spawn_scoped(scope, help)
                    .ok()
            })
            .collect();
        let mut ended = run();
        for helper in helpers {
            let helped = helper.join().unwrap_or_else(|_| {
                Err(EngineError::Io {
                    what: "decode an image",
                    path: PathBuf::new(),
                    error: std::io::Error::other("a decoding thread panicked"),
                    location: snafu::location!(),
                })
            });
            ended = ended.and(helped);
        }
        ended
    })
}

/// Writes what `document` reads as to the new file `staged`. Its parts are decoded by several threads
/// where the image has several and the node has places for them.
fn decode_into(document: &DiskChainDocument, layers: &[PathBuf], staged: &Path) -> Result<()> {
    let sources = layers
        .iter()
        .map(|path| FileSource::open(path).map_err(BoxError::new))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(unread("open a layer"))?;
    let reader = ChainReader::open_kept(document, sources, PassBlocks::for_a_pass_of(DECODERS))
        .map_err(|error| unread("open a chain")(BoxError::new(error)))?;
    let file = fs::File::create_new(staged).map_err(io("stage a decoded image", staged))?;
    file.set_len(document.virtual_size)
        .map_err(io("size a decoded image", staged))?;
    let data = (reader.view().iter())
        .filter(|mapping| !mapping.zeroed())
        .map(|mapping| {
            let end = mapping.end().saturating_mul(SECTOR);
            mapping.offset().saturating_mul(SECTOR)..end.min(document.virtual_size)
        });
    let batches = batches(data);
    share_out(&batches, DECODERS.min(batches.len()), |own| {
        let mut scratch = ReadScratch::new();
        let mut buffer = vec![0u8; usize::try_from(CHUNK).unwrap_or(1 << 20)];
        for piece in own.flatten() {
            let length = usize::try_from(piece.end - piece.start).unwrap_or(0);
            let bytes = buffer.get_mut(..length).unwrap_or_default();
            reader
                .read(piece.start, bytes, &mut scratch)
                .map_err(|error| unread("read a layer")(BoxError::new(error)))?;
            write_data(&file, bytes, piece.start).map_err(io("write a decoded image", staged))?;
        }
        Ok(())
    })
}

/// Writes `piece` at `at` in the new file `file`, but for its parts that hold only zeros.
fn write_data(file: &fs::File, piece: &[u8], at: u64) -> std::io::Result<()> {
    let zero = |part: &[u8]| ZEROS.get(..part.len()) == Some(part);
    let mut from = 0;
    while from < piece.len() {
        let rest = piece.get(from..).unwrap_or_default();
        let parts = rest.chunks(HOLE);
        let hole: usize = parts.take_while(|part| zero(part)).map(<[u8]>::len).sum();
        let rest = rest.get(hole..).unwrap_or_default();
        let parts = rest.chunks(HOLE);
        let data: usize = parts.take_while(|part| !zero(part)).map(<[u8]>::len).sum();
        let offset = at + u64::try_from(from + hole).unwrap_or(0);
        file.write_all_at(rest.get(..data).unwrap_or_default(), offset)?;
        from += hole + data;
    }
    Ok(())
}

#[cfg(test)]
#[path = "decoded.test.rs"]
mod tests;
