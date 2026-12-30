//! Hot fills: the blocks of a disk chain its read record names, or the pages a restore of a
//! memory chain plays back, warmed into the sparse cache ahead of any guest.
//!
//! - **The chain** is opened with no guest, through the fill's broker: its bitmaps, frame
//!   indexes and layer indexes are read as any read is.
//! - **The plan** is a disk job's hint, else the chain's own prefetch list; a memory job's
//!   recorded order, else its newest generation's data runs. It is cut at the job's cap, in the
//!   plan's own bytes, its last piece truncated; the outcome says how much of it was left out.
//! - **The requests**: each page is resolved to its generation's packed data (whole frames of a
//!   ZFile) and each block to its layer's object (whole frames of a ZFile layer). Each piece is
//!   widened to whole chunks; the pieces of one object are sorted by offset and joined only
//!   where they touch or overlap, up to 4 MiB, no gap joined. Each request is placed where its
//!   earliest piece stood in the plan.
//! - **The warm** asks for every request at once, [`WARMS_AT_ONCE`] at most: the scheduler's
//!   floor and budget decide how many of them are on the wire. The broker fetches only the
//!   chunks the cache lacks and hands no bytes over: a request ends once its chunks are in the
//!   cache. The outcome names the ranges warmed, the bytes the cache held of them already and
//!   the bytes fetched.

use std::collections::HashMap;
use std::ops::Range;

use agentrun_artifact_format::{ObjectName, PAGE_SIZE};
use agentrun_layer_codec::{ByteSource, ChainReader};
use agentrun_pager::{Playback, plan_extents, playback_plan};
use agentrun_remote_reads::{CHUNK, ObjectRef, RangeBroker, ReadKind};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::chains::{open_disk, open_memory};
use crate::driver::{copies, granted, layer_objects};
use crate::error::{RemoteError, Result};
use crate::records::backing::LogicalExtent;
use crate::records::jobs::{HotJob, HotOutcome, HotRange, JobKind};

/// The most bytes of one request.
pub const MAX_REQUEST_BYTES: u64 = 4 << 20;

/// A piece of a plan: the object that holds it and the bytes of the object.
pub type Piece = (ObjectRef, Range<u64>);

/// A range of an object and the plan position of its earliest piece.
type Placed = (Range<u64>, usize);

/// The requests of one warm that wait or run at once. None holds bytes; the bound is on tasks.
pub const WARMS_AT_ONCE: usize = 64;

/// A job's plan, resolved.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// The pieces within the cap, in plan order.
    pub pieces: Vec<Piece>,
    /// The bytes of the plan past the cap.
    pub cut_bytes: u64,
}

/// `job`'s plan, read through `broker`. Blocking.
pub fn resolve(job: &HotJob, broker: &RangeBroker) -> Result<Resolved> {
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
            let mut cut = 0u64;
            let mut plan = Vec::new();
            for run in playback_plan(
                Playback::RecordedOrNewest,
                &opened.chain,
                &opened.document.prefetch,
                // The whole plan: what the cap leaves out is counted here.
                u64::MAX,
                true,
            ) {
                let pages = run.end - run.start;
                let take = pages.min(left);
                if take > 0 {
                    plan.push(run.start..run.start + take);
                }
                left -= take;
                cut += pages - take;
            }
            let extents = plan_extents(
                &opened.chain,
                |generation| opened.readers.get(generation).map(|(fetch, _)| fetch),
                &plan,
            );
            let pieces = extents
                .into_iter()
                .filter_map(|(generation, range)| {
                    let (fetch, _) = opened.readers.get(generation)?;
                    Some((granted(*fetch.object()?, &copies), range))
                })
                .collect();
            Ok(Resolved {
                pieces,
                cut_bytes: cut * PAGE_SIZE,
            })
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
            let objects = layer_objects(&document, &copies);
            pieces_of(plan, reader.virtual_size(), *cap_bytes, &objects, &reader)
        }
    }
}

/// Where the bytes of a disk lie in the objects of its chain's layers.
pub(crate) trait DiskMap: Send + Sync {
    /// The layer's position and the range of its object behind each piece of `length` bytes at
    /// `offset` that a layer maps as data.
    fn extents(&self, offset: u64, length: u64) -> Result<Vec<(usize, Range<u64>)>>;
}

impl<S: ByteSource + Send + Sync> DiskMap for ChainReader<S> {
    fn extents(&self, offset: u64, length: u64) -> Result<Vec<(usize, Range<u64>)>> {
        self.object_extents(offset, length)
            .map_err(|source| RemoteError::Layer {
                source,
                location: snafu::location!(),
            })
    }
}

/// The pieces of `plan` (offsets and lengths of a disk of `size` bytes, in order) within `cap`
/// bytes of it, through `map`; `objects` are the disk's layers.
pub(crate) fn pieces_of(
    plan: impl IntoIterator<Item = (u64, u64)>,
    size: u64,
    cap: u64,
    objects: &[ObjectRef],
    map: &dyn DiskMap,
) -> Result<Resolved> {
    let mut left = cap;
    let mut resolved = Resolved::default();
    for (offset, length) in plan {
        let end = offset.saturating_add(length).min(size);
        let named = end.saturating_sub(offset);
        let length = named.min(left);
        resolved.cut_bytes += named - length;
        if length == 0 {
            continue;
        }
        left -= length;
        for (position, range) in map.extents(offset, length)? {
            if let Some(object) = objects.get(position) {
                resolved.pieces.push((*object, range));
            }
        }
    }
    Ok(resolved)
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

/// Warms `requests` into the sparse cache through `broker`, [`WARMS_AT_ONCE`] at once; the
/// requests now in it, in their order, and why the others are not. After a failure it starts no
/// other and waits for those that run; a cancel waits for none.
pub(crate) async fn warm_all(
    broker: &RangeBroker,
    requests: Vec<Piece>,
    stop: &CancellationToken,
) -> (Vec<Piece>, Option<String>) {
    let mut left = requests.into_iter().enumerate();
    let mut running = JoinSet::new();
    let mut warmed: Vec<(usize, Piece)> = Vec::new();
    let mut failure = None;
    loop {
        while failure.is_none() && running.len() < WARMS_AT_ONCE {
            let Some((at, (object, range))) = left.next() else {
                break;
            };
            let broker = broker.clone();
            running.spawn(async move {
                let length = range.end - range.start;
                let ended = broker
                    .warm_as(&object, range.start, length, ReadKind::Fill)
                    .await;
                (at, (object, range), ended)
            });
        }
        let ended = tokio::select! {
            biased;
            () = stop.cancelled() => {
                failure = Some("the fill was cancelled".to_owned());
                break;
            }
            ended = running.join_next() => ended,
        };
        match ended {
            None => break,
            Some(Ok((at, piece, Ok(())))) => warmed.push((at, piece)),
            Some(Ok((_, _, Err(error)))) => {
                failure.get_or_insert_with(|| error.to_string());
            }
            Some(Err(error)) => {
                failure.get_or_insert_with(|| error.to_string());
            }
        }
    }
    warmed.sort_by_key(|(at, _)| *at);
    (
        warmed.into_iter().map(|(_, piece)| piece).collect(),
        failure,
    )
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
    let resolved = match tokio::task::spawn_blocking(move || resolve(&owned, &resolving)).await {
        Ok(Ok(resolved)) => resolved,
        Ok(Err(error)) => return failed(error.to_string()),
        Err(error) => return failed(error.to_string()),
    };
    let before = broker.stats().fetched_bytes;
    let (warmed, failure) = warm_all(broker, requests(&resolved.pieces), stop).await;
    let bytes: u64 = warmed
        .iter()
        .map(|(_, range)| range.end - range.start)
        .sum();
    let fetched = broker.stats().fetched_bytes.saturating_sub(before);
    HotOutcome {
        ranges: ranges_of(kind, &source, &warmed),
        held_bytes: bytes.saturating_sub(fetched),
        fetched_bytes: fetched,
        cut_bytes: resolved.cut_bytes,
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
