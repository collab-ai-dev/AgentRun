//! Where a remote part's device holds each page of the part: the part's packed ranges, each
//! maximal range of blocks the part owns (data or zero) that holds a block of data, laid one
//! after another in block order from the device's first block.

use std::ops::Range;

use super::map::{Ownership, OwnershipMap};

/// The name a remote part's device node takes beside the chain that maps it: `index` counts the
/// chain's parts from its newest, 0 first.
pub fn part_device_name(index: usize) -> String {
    format!("memory.part.{index}.dev")
}

/// The packing of a remote part: each packed range with the device block it starts at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packing {
    /// The ranges, in block order, each with the device block it starts at.
    ranges: Vec<(Range<u64>, u64)>,
}

impl Packing {
    /// The packing of a part whose map is `map`.
    pub fn of(map: &OwnershipMap) -> Packing {
        let mut ranges = Vec::new();
        let mut current: Option<(Range<u64>, bool)> = None;
        let mut placed = 0u64;
        let mut close = |current: &mut Option<(Range<u64>, bool)>| {
            if let Some((range, true)) = current.take() {
                let length = range.end - range.start;
                ranges.push((range, placed));
                placed += length;
            }
        };
        for (block, ownership) in map.owned() {
            let data = ownership == Ownership::Data;
            match current.as_mut() {
                Some((range, has_data)) if range.end == block => {
                    range.end = block + 1;
                    *has_data |= data;
                }
                _ => {
                    close(&mut current);
                    current = Some((block..block + 1, data));
                }
            }
        }
        close(&mut current);
        Packing { ranges }
    }

    /// The device block `block` of the image lies at, where the part holds it packed.
    pub fn device_block(&self, block: u64) -> Option<u64> {
        let at = self
            .ranges
            .partition_point(|(range, _)| range.start <= block)
            .checked_sub(1)?;
        let (range, start) = self.ranges.get(at)?;
        range
            .contains(&block)
            .then(|| start + (block - range.start))
    }

    /// The device's length in blocks: every packed range's.
    pub fn blocks(&self) -> u64 {
        self.ranges
            .last()
            .map_or(0, |(range, start)| start + (range.end - range.start))
    }
}

#[cfg(test)]
#[path = "packing.test.rs"]
mod tests;
