// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The memory file's layout: each saved range of guest memory at its offset
//! in the file, in order.

use std::io;
use std::ops::Range;

use vm_migration::protocol::MemoryRangeTable;

/// The saved ranges laid out in the memory file: each range's guest address,
/// length, and offset in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Layout(Vec<(u64, u64, u64)>);

impl Layout {
    pub(crate) fn of(table: &MemoryRangeTable) -> Self {
        let mut at = 0;
        Layout(
            table
                .ranges()
                .iter()
                .map(|r| {
                    let range = (r.gpa, r.length, at);
                    at += r.length;
                    range
                })
                .collect(),
        )
    }

    pub(crate) fn ranges(&self) -> &[(u64, u64, u64)] {
        &self.0
    }

    /// The memory file's length.
    pub(crate) fn total(&self) -> u64 {
        self.0.last().map_or(0, |(_, len, at)| at + len)
    }

    /// The file ranges of guest ranges; a guest range outside every saved
    /// range fails.
    pub(crate) fn to_file(&self, guest: &[Range<u64>]) -> io::Result<Vec<Range<u64>>> {
        let mut out = Vec::new();
        for range in guest {
            let mut at = range.start;
            while at < range.end {
                let Some((gpa, len, file)) = self
                    .0
                    .iter()
                    .find(|(gpa, len, _)| *gpa <= at && at < gpa + len)
                else {
                    return Err(io::Error::other(format!(
                        "the guest wrote pages outside the memory its restore saved (at {at:#x})"
                    )));
                };
                let end = range.end.min(gpa + len);
                out.push(file + (at - gpa)..file + (end - gpa));
                at = end;
            }
        }
        Ok(merged(out))
    }

    /// The guest ranges of file ranges; a file range past the file fails.
    pub(crate) fn to_guest(&self, file_ranges: &[Range<u64>]) -> io::Result<Vec<Range<u64>>> {
        let mut out = Vec::new();
        for range in file_ranges {
            let mut at = range.start;
            while at < range.end {
                let Some((gpa, len, file)) = self
                    .0
                    .iter()
                    .find(|(_, len, file)| *file <= at && at < file + len)
                else {
                    return Err(io::Error::other(format!("{at:#x} is past the memory file")));
                };
                let end = range.end.min(file + len);
                out.push(gpa + (at - file)..gpa + (end - file));
                at = end;
            }
        }
        Ok(out)
    }
}

/// Sorts ranges and joins those that touch or overlap.
pub(crate) fn merged(mut ranges: Vec<Range<u64>>) -> Vec<Range<u64>> {
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<Range<u64>> = Vec::with_capacity(ranges.len());
    for range in ranges.into_iter().filter(|r| r.end > r.start) {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// A piece of a file range in one saved range: its file offset, guest
/// address and length.
pub(crate) type Placed = (u64, u64, u64);

impl Layout {
    /// The pieces of file ranges, each in one saved range.
    pub(crate) fn place(&self, file_ranges: &[Range<u64>]) -> io::Result<Vec<Placed>> {
        let mut out = Vec::new();
        for range in file_ranges {
            let mut at = range.start;
            while at < range.end {
                let Some((gpa, len, file)) = self
                    .0
                    .iter()
                    .find(|(_, len, file)| *file <= at && at < file + len)
                else {
                    return Err(io::Error::other(format!("{at:#x} is past the memory file")));
                };
                let end = range.end.min(file + len);
                out.push((at, gpa + (at - file), end - at));
                at = end;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use vm_migration::protocol::MemoryRange;

    use super::*;

    pub(crate) fn table(ranges: &[(u64, u64)]) -> MemoryRangeTable {
        let mut table = MemoryRangeTable::default();
        for (gpa, length) in ranges {
            table.push(MemoryRange {
                gpa: *gpa,
                length: *length,
            });
        }
        table
    }

    #[test]
    fn guest_ranges_map_to_the_file_and_back() {
        let layout = Layout::of(&table(&[(0, 0x10000), (0x100000, 0x8000)]));
        assert_eq!(layout.total(), 0x18000);
        let file = layout
            .to_file(&[0x1000..0x2000, 0xf000..0x10000, 0x100000..0x101000])
            .unwrap();
        assert_eq!(file, vec![0x1000..0x2000, 0xf000..0x11000]);
        assert_eq!(
            layout.to_guest(&file).unwrap(),
            vec![0x1000..0x2000, 0xf000..0x10000, 0x100000..0x101000]
        );
        assert_eq!(
            layout.place(&[0xf000..0x11000]).unwrap(),
            vec![(0xf000, 0xf000, 0x1000), (0x10000, 0x100000, 0x1000)]
        );
        layout.to_file(&[0x20000..0x21000]).unwrap_err();
        layout.to_guest(&[0x18000..0x19000]).unwrap_err();
    }

    #[test]
    fn ranges_merge() {
        assert_eq!(merged(vec![5..6, 0..2, 2..3, 7..7, 1..4]), vec![0..4, 5..6]);
    }
}
