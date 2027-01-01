//! The check of a whole copy of an object that only its format checks.
//!
//! The sparse cache keeps no checksum for the chunks of an object whose format checks every byte
//! itself: whoever decodes them finds the damaged ones. A copy of such an object into a file of
//! its own decodes nothing, and a file that is in place is trusted by every later read. So before
//! it goes in place, each block of the copy is checked against its own checksum; what fails is let
//! go from the cache, read again from one source at a time until its bytes differ from the damaged
//! ones, and written over.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_layer_codec::{ByteSource, ZFile};
use agentrun_remote_reads::{ObjectRef, RangeBroker, ReadKind};
use parking_lot::Mutex;

use crate::flatten::LocalReadError;

/// The times a copy is mended: its two records, its jump table and its blocks can each be found
/// damaged only once what comes before is sound.
const MENDS: usize = 3;

/// The bytes one read of a damaged range asks for at most.
const MEND_BYTES: u64 = 4 << 20;

/// A copied file, read to be checked: it notes the ranges that its format refuses.
struct Copy<'a> {
    file: &'a File,
    object: &'a ObjectRef,
    damaged: Mutex<Vec<(u64, u64)>>,
}

impl ByteSource for Copy<'_> {
    type Error = LocalReadError;

    fn len(&self) -> u64 {
        self.object.size
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), LocalReadError> {
        (self.file.read_exact_at(buf, offset)).map_err(|error| LocalReadError::Read {
            object: self.object.name.to_string(),
            error,
            location: snafu::location!(),
        })
    }

    fn withdraw(&self, offset: u64, length: u64) -> Result<(), LocalReadError> {
        self.damaged.lock().push((offset, length));
        Ok(())
    }
}

/// The ranges of `file`, a copy of `object`, that its format's checksums refuse, in order and with
/// the touching ones joined. An error where the file is refused and nothing of it can be named.
fn damaged(file: &File, object: &ObjectRef) -> Result<Vec<(u64, u64)>, String> {
    let copy = Copy {
        file,
        object,
        damaged: Mutex::new(Vec::new()),
    };
    let checked = ZFile::open(&copy).and_then(|zfile| zfile.check_frames(&copy));
    let mut damaged = copy.damaged.into_inner();
    if let Err(error) = checked
        && damaged.is_empty()
    {
        return Err(BoxError::new(error).to_string());
    }
    damaged.sort_unstable();
    let mut joined: Vec<(u64, u64)> = Vec::with_capacity(damaged.len());
    for (offset, length) in damaged {
        let end = offset + length;
        match joined.last_mut() {
            Some((from, held)) if offset <= *from + *held => *held = (*held).max(end - *from),
            _ => joined.push((offset, length)),
        }
    }
    Ok(joined)
}

/// Checks `file`, a whole copy of `object` that `broker` read, where only the object's format can
/// tell its damaged bytes: what fails is let go, read again as `kind` and written over. An
/// error where the copy stays damaged. Counts the chunks mended as corrupt ones of the cache.
pub(crate) async fn check_copy(
    broker: &RangeBroker,
    object: &ObjectRef,
    kind: ReadKind,
    file: &File,
) -> Result<(), String> {
    let file = Arc::new(file.try_clone().map_err(|error| error.to_string())?);
    for mend in 0..=MENDS {
        let (reads, copy, reference) = (broker.clone(), Arc::clone(&file), *object);
        let first = mend == 0;
        let found = blocking(move || {
            if first && !reads.answers_unchecked(&reference) {
                return Ok(Vec::new());
            }
            damaged(&copy, &reference)
        })
        .await??;
        if found.is_empty() {
            return Ok(());
        }
        if mend == MENDS {
            break;
        }
        for (offset, length) in found {
            let chunks = object.chunk_span(offset, length);
            broker.count_whole_copy(0, chunks.end - chunks.start);
            let end = offset + length;
            let mut at = offset;
            while at < end {
                let mut buf = vec![0u8; (end - at).min(MEND_BYTES) as usize];
                let (copy, from) = (Arc::clone(&file), at);
                let bad = blocking(move || {
                    let read = copy.read_exact_at(&mut buf, from);
                    read.map(|()| buf)
                })
                .await?
                .map_err(|error: io::Error| error.to_string())?;
                let mut buf = vec![0u8; bad.len()];
                let differs = |bytes: &[u8]| bytes != bad.as_slice();
                let is_other = broker
                    .read_again(object, at, &mut buf, kind, &differs)
                    .await
                    .map_err(|error| error.to_string())?;
                if !is_other {
                    return Err(stays_damaged(object));
                }
                let (copy, from) = (Arc::clone(&file), at);
                at += buf.len() as u64;
                blocking(move || copy.write_all_at(&buf, from))
                    .await?
                    .map_err(|error: io::Error| error.to_string())?;
            }
        }
    }
    Err(stays_damaged(object))
}

fn stays_damaged(object: &ObjectRef) -> String {
    format!("{} stays damaged after it was fetched again", object.name)
}

/// `work` on a blocking thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())
}
