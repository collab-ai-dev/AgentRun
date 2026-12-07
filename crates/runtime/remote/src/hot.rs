//! Hot fills: the blocks of a disk chain its read record names, or the pages a restore of a
//! memory chain plays back, warmed into the sparse cache ahead of any guest.
//!
//! - **The chain** is opened with no guest, through the fill's broker: its bitmaps, frame
//!   indexes and layer indexes are read as any read is.
//! - **The plan** is a disk job's hint, else the chain's own prefetch list; a memory job's
//!   recorded order, else its newest generation's data runs. It is cut at the job's cap, in the
//!   plan's own bytes, its last piece truncated.
//! - **The requests**: each page is resolved to its generation's packed data (whole frames of a
//!   ZFile) and each block to its layer's object (whole frames of a ZFile layer). Each piece is
//!   widened to whole chunks; the pieces of one object are sorted by offset and joined only
//!   where they touch or overlap, up to 4 MiB, no gap joined. Each request is placed where its
//!   earliest piece stood in the plan.
//! - **The warm** reads each request through the broker, which fetches only the chunks the cache
//!   lacks, and ends once each run it brought in is written. The outcome names the ranges it
//!   warmed, the bytes the cache held of them already and the bytes it fetched.

use std::collections::HashMap;
use std::ops::Range;

use agentrun_artifact_format::{ObjectName, PAGE_SIZE};
use agentrun_pager::{Playback, plan_extents, playback_plan};
use agentrun_remote_reads::{CHUNK, ObjectRef, RangeBroker, ReadKind};
use tokio_util::sync::CancellationToken;

use crate::chains::{open_disk, open_memory};
use crate::driver::{copies, granted};
use crate::error::{RemoteError, Result};
use crate::fill::EXTENT_BYTES;
use crate::records::backing::LogicalExtent;
use crate::records::jobs::{HotJob, HotOutcome, HotRange, JobKind};

/// The most bytes of one request.
pub const MAX_REQUEST_BYTES: u64 = 4 << 20;

/// A piece of a plan: the object that holds it and the bytes of the object.
pub type Piece = (ObjectRef, Range<u64>);

/// A range of an object and the plan position of its earliest piece.
type Placed = (Range<u64>, usize);

/// The longest a warm waits for one run's cache write.
const WRITE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The pages of one MiB.
const PAGES_PER_MIB: u64 = (1 << 20) / PAGE_SIZE;

/// The pieces of `job`'s plan, in plan order, read through `broker`. Blocking.
pub fn resolve(job: &HotJob, broker: &RangeBroker) -> Result<Vec<Piece>> {
    match job {
        HotJob::Memory {
            manifest,
            grants,
            cap_bytes,
            ..
        } => {
            let copies = copies(grants);
            let opened = open_memory(manifest, |object| {
                broker.byte_source(granted(object, &copies), ReadKind::Fill)
            })?;
            let mut left = cap_bytes / PAGE_SIZE;
            let budget_mib = left.div_ceil(PAGES_PER_MIB).max(1);
            let mut plan = Vec::new();
            for run in playback_plan(
                Playback::RecordedOrNewest,
                &opened.chain,
                &opened.document.prefetch,
                budget_mib,
                true,
            ) {
                if left == 0 {
                    break;
                }
                let take = (run.end - run.start).min(left);
                plan.push(run.start..run.start + take);
                left -= take;
            }
            let extents = plan_extents(
                &opened.chain,
                |generation| opened.readers.get(generation).map(|(fetch, _)| fetch),
                &plan,
            );
            Ok(extents
                .into_iter()
                .filter_map(|(generation, range)| {
                    let (fetch, _) = opened.readers.get(generation)?;
                    Some((granted(*fetch.object()?, &copies), range))
                })
                .collect())
        }
        HotJob::Disk {
            manifest,
            grants,
            hint,
            cap_bytes,
            ..
        } => {
            let copies = copies(grants);
            let (document, reader) = open_disk(manifest, |object| {
                broker.byte_source(granted(object, &copies), ReadKind::Fill)
            })?;
            let plan: Vec<(u64, u64)> = if hint.is_empty() {
                document
                    .prefetch
                    .iter()
                    .map(|extent| (extent.offset, extent.length))
                    .collect()
            } else {
                hint.iter()
                    .map(|extent| (extent.offset, extent.length))
                    .collect()
            };
            let mut left = *cap_bytes;
            let mut pieces = Vec::new();
            for (offset, length) in plan {
                if left == 0 {
                    break;
                }
                let end = offset.saturating_add(length).min(reader.virtual_size());
                let length = end.saturating_sub(offset).min(left);
                if length == 0 {
                    continue;
                }
                left -= length;
                let extents =
                    reader
                        .object_extents(offset, length)
                        .map_err(|source| RemoteError::Layer {
                            source,
                            location: snafu::location!(),
                        })?;
                for (position, range) in extents {
                    let Some(layer) = document.lowers.get(position) else {
                        continue;
                    };
                    let object = ObjectRef::new(layer.name, layer.encoded_size);
                    pieces.push((granted(object, &copies), range));
                }
            }
            Ok(pieces)
        }
    }
}

/// The requests of `pieces`, given in plan order: each piece widened to whole chunks, the pieces
/// of one object sorted by offset and joined only where they touch or overlap, up to
/// [`MAX_REQUEST_BYTES`], with no gap joined; each request placed where its earliest piece stood.
pub fn requests(pieces: &[Piece]) -> Vec<Piece> {
    let mut by_object: HashMap<ObjectName, (ObjectRef, Vec<Placed>)> = HashMap::new();
    for (at, (object, range)) in pieces.iter().enumerate() {
        let end = range.end.min(object.size);
        if range.start >= end {
            continue;
        }
        let widened = (range.start / CHUNK) * CHUNK
            ..end.div_ceil(CHUNK).saturating_mul(CHUNK).min(object.size);
        by_object
            .entry(object.name)
            .or_insert_with(|| (*object, Vec::new()))
            .1
            .push((widened, at));
    }
    let mut out: Vec<(usize, ObjectRef, Range<u64>)> = Vec::new();
    for (object, mut ranges) in by_object.into_values() {
        ranges.sort_by_key(|(range, at)| (range.start, *at));
        let mut joined: Vec<Placed> = Vec::new();
        for (range, at) in ranges {
            match joined.last_mut() {
                Some((last, earliest)) if range.start <= last.end => {
                    if range.end <= last.end {
                        *earliest = (*earliest).min(at);
                    } else if range.end - last.start <= MAX_REQUEST_BYTES {
                        last.end = range.end;
                        *earliest = (*earliest).min(at);
                    } else {
                        let start = last.end;
                        joined.push((start..range.end, at));
                    }
                }
                _ => joined.push((range, at)),
            }
        }
        for (range, earliest) in joined {
            let mut start = range.start;
            while start < range.end {
                let end = range.end.min(start + MAX_REQUEST_BYTES);
                out.push((earliest, object, start..end));
                start = end;
            }
        }
    }
    out.sort_by_key(|(earliest, object, range)| (*earliest, object.name, range.start));
    out.into_iter()
        .map(|(_, object, range)| (object, range))
        .collect()
}

/// The ranges of `warmed`, one per object in the order each was first warmed; an object not
/// named by its content is left out.
fn ranges_of(kind: JobKind, source: &str, warmed: &[Piece]) -> Vec<HotRange> {
    let mut out: Vec<HotRange> = Vec::new();
    for (object, range) in warmed {
        let ObjectName::Content(digest) = object.name else {
            continue;
        };
        let extent = LogicalExtent {
            offset: range.start,
            length: range.end - range.start,
        };
        match out.iter_mut().find(|hot| hot.digest == digest) {
            Some(hot) => hot.extents.push(extent),
            None => out.push(HotRange {
                kind,
                source: source.to_owned(),
                blob: object.name.to_string(),
                digest,
                size: object.size,
                extents: vec![extent],
            }),
        }
    }
    for hot in &mut out {
        hot.extents.sort_by_key(|extent| extent.offset);
    }
    out
}

/// Warms `job`'s plan into the sparse cache through `broker`; a fill of `kind`.
pub async fn warm(
    broker: &RangeBroker,
    job: &HotJob,
    kind: JobKind,
    stop: &CancellationToken,
) -> HotOutcome {
    let source = match job {
        HotJob::Disk { source, .. } | HotJob::Memory { source, .. } => source.clone(),
    };
    let resolving = broker.clone();
    let owned = job.clone();
    let pieces = match tokio::task::spawn_blocking(move || resolve(&owned, &resolving)).await {
        Ok(Ok(pieces)) => pieces,
        Ok(Err(error)) => return failed(error.to_string()),
        Err(error) => return failed(error.to_string()),
    };
    let requests = requests(&pieces);
    let before = broker.stats().fetched_bytes;
    let mut warmed = Vec::with_capacity(requests.len());
    let mut bytes = 0u64;
    let mut failure = None;
    'requests: for (object, range) in requests {
        let mut at = range.start;
        while at < range.end {
            if stop.is_cancelled() {
                failure = Some("the fill was cancelled".to_owned());
                break 'requests;
            }
            let len = (range.end - at).min(EXTENT_BYTES);
            let mut buf = vec![0u8; len as usize];
            if let Err(error) = broker.read(&object, at, &mut buf, ReadKind::Fill).await {
                failure = Some(error.to_string());
                break 'requests;
            }
            at += len;
        }
        bytes += range.end - range.start;
        warmed.push((object, range));
    }
    // A fetch hands its bytes over before its run is written: the warm ends once every run it
    // brought in is in the cache, or will not be.
    let mut objects: Vec<ObjectRef> = Vec::new();
    for (object, _) in &warmed {
        if !objects.contains(object) {
            objects.push(*object);
        }
    }
    for object in &objects {
        for flight in broker.flights_of(object) {
            if tokio::time::timeout(WRITE_WAIT, flight.written())
                .await
                .is_err()
            {
                failure.get_or_insert_with(|| format!("a cache write of {object} did not end"));
            }
        }
    }
    let fetched = broker.stats().fetched_bytes.saturating_sub(before);
    HotOutcome {
        ranges: ranges_of(kind, &source, &warmed),
        held_bytes: bytes.saturating_sub(fetched),
        fetched_bytes: fetched,
        failure,
    }
}

fn failed(reason: String) -> HotOutcome {
    HotOutcome {
        failure: Some(reason),
        ..HotOutcome::default()
    }
}

#[cfg(test)]
#[path = "hot.test.rs"]
mod tests;
