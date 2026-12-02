// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Rounds of a running guest's written pages.
//!
//! A handoff copies a running guest's memory to durable storage in rounds
//! before its stop, so that the stop moves only the last round's pages.
//! `PUT vm.memory-round {"verb": "take"}` lends one descriptor, the set
//! file: the VMM starts the dirty log on the first round, takes and clears
//! the log and the devices' bitmaps, adds on the first round the pages its
//! baseline's pagemap finds, fails where logged pages fall outside the saved
//! ranges, sorts and merges the runs and writes the set: pairs of a u64 LE
//! offset in the memory file and a u64 LE length. It answers 200 with each
//! saved range and the VMM's virtual address of it, `[{"gpa", "length",
//! "host"}]`; the VMM copies no page, its manager reads them from the VMM's
//! memory. A failure before the set is written gives the pages back; once
//! written, the set is the only record, and the manager gives it back with
//! `{"verb": "give_back"}` and the set file (204). The VM may be running or
//! paused.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;

use anyhow::anyhow;
use serde::{Deserialize, Serialize};
use vm_allocator::page_size::get_page_size;
use vm_memory::{GuestAddress, GuestAddressSpace, GuestMemoryBackend};

use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::memory_manager::MemoryManager;
use crate::memory_manager::file_layout::{Layout, merged};
use crate::memory_manager::written;
use crate::pagemap::PageMap;
use crate::pagemap::scan::Find;
use crate::{VmOwnership, Vmm};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Verb {
    Take,
    GiveBack,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    verb: Verb,
    /// A cold guest's first round: the pagemap is lent after the set.
    #[serde(default)]
    memory_zero_base: bool,
}

/// A saved range and where the VMM maps it.
#[derive(Debug, Serialize, PartialEq, Eq)]
struct Saved {
    gpa: u64,
    length: u64,
    host: u64,
}

fn encode(set: &[Range<u64>]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(set.len() * 16);
    for range in set {
        bytes.extend_from_slice(&range.start.to_le_bytes());
        bytes.extend_from_slice(&(range.end - range.start).to_le_bytes());
    }
    bytes
}

fn decode(bytes: &[u8]) -> io::Result<Vec<Range<u64>>> {
    if !bytes.len().is_multiple_of(16) {
        return Err(io::Error::other("a set's length is not a multiple of 16"));
    }
    Ok(bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|pair| {
            let (offset, length) = pair.split_at(8);
            let offset = u64::from_le_bytes(offset.try_into().unwrap_or_default());
            let length = u64::from_le_bytes(length.try_into().unwrap_or_default());
            offset..offset.saturating_add(length)
        })
        .collect())
}

fn write_set(file: &mut File, set: &[Range<u64>]) -> io::Result<()> {
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&encode(set))
}

/// The pages a first round adds: those the baseline's pagemap finds, or
/// for a cold guest every page present or swapped but the zero page.
fn first_found(
    mm: &MemoryManager,
    layout: &Layout,
    cold: Option<&PageMap>,
) -> io::Result<Vec<Range<u64>>> {
    match cold {
        Some(pagemap) => mm.found(pagemap, layout, Find::NotZero),
        None => mm.found_private(layout),
    }
}

fn take(
    mm: &mut MemoryManager,
    set_file: &mut File,
    cold: Option<File>,
) -> anyhow::Result<Vec<Saved>> {
    let cold = cold.map(PageMap::lent);
    if let Some(pagemap) = &cold {
        pagemap.check_own(get_page_size())?;
        if mm.baseline().is_none() {
            let ranges = mm.saved_ranges()?;
            mm.install_zero_baseline(ranges)?;
        }
    }
    let layout = mm
        .baseline()
        .ok_or_else(|| anyhow!("the guest has no copy-on-write or zero baseline"))?;
    let first = !written::dirty_log_runs();
    if first {
        // The log starts before the scan: a page written between them is
        // in one or the other.
        mm.start_written_log()?;
    }
    let taken = mm.take_written()?;
    let result = (|| {
        let mut set = layout.to_file(&taken)?;
        if first {
            set.extend(first_found(mm, &layout, cold.as_ref())?);
        }
        let set = merged(set);
        write_set(set_file, &set).inspect_err(|_| {
            // The pagemap's pages go back with the log's.
            if let Ok(guest) = layout.to_guest(&set) {
                mm.give_back(&guest);
            }
        })
    })();
    if let Err(e) = result {
        mm.give_back(&taken);
        return Err(e.into());
    }
    let memory = mm.guest_memory().memory();
    layout
        .ranges()
        .iter()
        .map(|(gpa, length, _)| {
            let host = memory
                .get_host_address(GuestAddress(*gpa))
                .map_err(|e| anyhow!("no host address of {gpa:#x}: {e}"))?;
            Ok(Saved {
                gpa: *gpa,
                length: *length,
                host: host as u64,
            })
        })
        .collect()
}

fn give_back(mm: &MemoryManager, set_file: &mut File) -> anyhow::Result<()> {
    let layout = mm
        .baseline()
        .ok_or_else(|| anyhow!("the guest has no baseline to give pages back to"))?;
    let mut bytes = Vec::new();
    set_file.seek(SeekFrom::Start(0))?;
    set_file.read_to_end(&mut bytes)?;
    let guest = layout.to_guest(&decode(&bytes)?)?;
    mm.give_back(&guest);
    Ok(())
}

pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    let body: Body = json_body(body)?;
    if body.memory_zero_base && body.verb != Verb::Take {
        return Err(Refused::new("`memory_zero_base` takes the verb `take`"));
    }
    let mut files = descriptors(files, 1 + usize::from(body.memory_zero_base))?;
    let cold = if body.memory_zero_base {
        files.pop()
    } else {
        None
    };
    let mut set_file = files.remove(0);
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        let VmOwnership::Owned(vm) = &vmm.vm else {
            return Err(anyhow!("the VMM has no VM"));
        };
        let mut mm = vm
            .memory_manager
            .lock()
            .map_err(|_| anyhow!("the memory manager is poisoned"))?;
        match body.verb {
            Verb::Take => {
                let saved = take(&mut mm, &mut set_file, cold)?;
                Ok(Some(serde_json::to_vec(&saved)?))
            }
            Verb::GiveBack => {
                give_back(&mm, &mut set_file)?;
                Ok(None)
            }
        }
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_is_pairs_of_offset_and_length() {
        let set = vec![0x1000..0x3000, 0x10000..0x11000];
        let bytes = encode(&set);
        assert_eq!(bytes.len(), 32);
        assert_eq!(
            &bytes[..16],
            &[0, 0x10, 0, 0, 0, 0, 0, 0, 0, 0x20, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(decode(&bytes).unwrap(), set);
        decode(&bytes[..15]).unwrap_err();
    }

    #[test]
    fn a_round_names_one_verb() {
        let body: Body = json_body(Some(br#"{"verb": "give_back"}"#)).unwrap();
        assert_eq!(body.verb, Verb::GiveBack);
        json_body::<Body>(Some(br#"{"verb": "keep"}"#)).unwrap_err();
        json_body::<Body>(Some(br#"{"verb": "take", "x": 1}"#)).unwrap_err();
        accept(Some(br#"{"verb": "take"}"#), Vec::new())
            .err()
            .unwrap();
    }
}
