//! The requests of a plan: the few large reads that bring the bytes that many small ones name.
//!
//! A plan names bytes in the order somebody will want them, which jumps about each object. Its
//! requests are whole chunks, as the cache and the broker work in chunks: no two of them meet
//! inside one. What touches in an object is one request however far apart the plan names it, and a
//! gap is never fetched. A request goes where the earliest of what it brings stood in the plan.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use crate::CHUNK;

/// Bytes that a plan names: a range of the object `of`, which is `size` bytes long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want<K> {
    /// The object.
    pub of: K,
    /// Its size.
    pub size: u64,
    /// The bytes of it; those past its end are not asked for.
    pub range: Range<u64>,
    /// Where the plan names them. Several wants may have one place.
    pub place: usize,
}

/// One request of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined<K> {
    /// The object.
    pub of: K,
    /// The bytes: whole chunks, but for the object's last.
    pub range: Range<u64>,
    /// The places of the wants it holds bytes of, each once, the earliest first.
    pub places: Vec<usize>,
}

/// The requests of `wants`, the earliest place first, none longer than `largest`, which is at
/// least a chunk. A want longer than that, or that would make its request longer, is in several.
pub fn join_wants<K: Copy + Eq + Hash + Ord>(
    wants: impl IntoIterator<Item = Want<K>>,
    largest: u64,
) -> Vec<Joined<K>> {
    let largest = (largest / CHUNK).max(1) * CHUNK;
    let mut by_object: HashMap<K, Vec<(Range<u64>, usize)>> = HashMap::new();
    for want in wants {
        let end = want.range.end.min(want.size);
        if want.range.start >= end {
            continue;
        }
        let start = (want.range.start / CHUNK) * CHUNK;
        let end = end.div_ceil(CHUNK).saturating_mul(CHUNK).min(want.size);
        (by_object.entry(want.of).or_default()).push((start..end, want.place));
    }
    let mut out = Vec::new();
    for (of, mut wants) in by_object {
        wants.sort_by_key(|(range, place)| (range.start, *place));
        let mut ranges: Vec<Range<u64>> = Vec::new();
        for (range, _) in &wants {
            let start = match ranges.last_mut() {
                Some(last) if range.end <= last.end => continue,
                Some(last) if range.start <= last.end && range.end - last.start <= largest => {
                    last.end = range.end;
                    continue;
                }
                Some(last) => range.start.max(last.end),
                None => range.start,
            };
            let mut at = start;
            while at < range.end {
                let end = range.end.min(at + largest);
                ranges.push(at..end);
                at = end;
            }
        }
        let mut places: Vec<Vec<usize>> = vec![Vec::new(); ranges.len()];
        for (range, place) in &wants {
            let first = ranges.partition_point(|request| request.end <= range.start);
            for (request, places) in ranges.iter().zip(&mut places).skip(first) {
                if request.start >= range.end {
                    break;
                }
                places.push(*place);
            }
        }
        for (range, mut places) in ranges.into_iter().zip(places) {
            places.sort_unstable();
            places.dedup();
            out.push(Joined { of, range, places });
        }
    }
    out.sort_by_key(|request| {
        (
            request.places.first().copied(),
            request.of,
            request.range.start,
        )
    });
    out
}

#[cfg(test)]
#[path = "requests.test.rs"]
mod tests;
