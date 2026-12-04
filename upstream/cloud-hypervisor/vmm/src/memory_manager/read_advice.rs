// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! How the kernel reads a restored guest's memory, and its pmem devices'
//! files, in from their files.
//!
//! A restored guest faults its first touches in from its memory file, and the
//! kernel reads a window of read-ahead around each: several times what the
//! guest touches. In a burst of restores from files that are not cached, the
//! windows multiply the reads; a guest restored alone reads faster with them.
//! `PUT vm.memory-read-advice {"advice": "random" | "normal"}` lets the
//! manager choose. With no VM the advice is kept: the next restore that maps
//! its memory file advises every guest RAM region after mapping it
//! (`MADV_RANDOM` or `MADV_NORMAL`), and each pmem device made later advises
//! the file it maps as the guest memory was last advised, or as the kept
//! advice says. With a VM, every guest RAM region and every pmem device's
//! mapping are advised at once. A failed advice fails the restore or the
//! device, and at run time answers 500.

use std::fs::File;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use log::info;
use serde::Deserialize;
use vm_memory::bitmap::AtomicBitmap;
use vm_memory::{GuestAddressSpace, GuestMemoryBackend, GuestMemoryRegion, MmapRegion};

use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{GuestMemory, VmOwnership, Vmm};

type PmemRegion = MmapRegion<AtomicBitmap>;

/// How the kernel reads memory in from its file.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Advice {
    Random,
    Normal,
}

impl Advice {
    fn madvise(self) -> i32 {
        match self {
            Advice::Random => libc::MADV_RANDOM,
            Advice::Normal => libc::MADV_NORMAL,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    advice: Advice,
}

struct State {
    /// Kept with no VM, for the next restore that maps its memory file.
    kept: Option<Advice>,
    /// How the guest memory was last advised.
    last: Option<Advice>,
    /// Every pmem device's mapping.
    pmem: Vec<Weak<PmemRegion>>,
}

static STATE: Mutex<State> = Mutex::new(State {
    kept: None,
    last: None,
    pmem: Vec::new(),
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

fn advise(host: *mut u8, len: usize, advice: Advice) -> io::Result<()> {
    // SAFETY: the range is a live mapping of guest memory or of a pmem file;
    // madvise reads and writes no memory.
    let ret = unsafe { libc::madvise(host.cast(), len, advice.madvise()) };
    if ret == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn advise_guest(guest_memory: &GuestMemory, advice: Advice) -> io::Result<()> {
    for region in guest_memory.iter() {
        advise(region.as_ptr(), region.len() as usize, advice)?;
    }
    Ok(())
}

/// Called by a restore once it mapped its memory file: takes the kept advice.
pub(super) fn restored(guest_memory: &GuestMemory) -> io::Result<()> {
    let mut state = state();
    let Some(advice) = state.kept.take() else {
        return Ok(());
    };
    info!("Restore: guest memory read advice {advice:?}");
    advise_guest(guest_memory, advice)?;
    state.last = Some(advice);
    Ok(())
}

/// Called by each pmem device once it mapped its file.
pub(crate) fn pmem_mapped(region: &Arc<PmemRegion>) -> io::Result<()> {
    let mut state = state();
    state.pmem.retain(|r| r.strong_count() > 0);
    state.pmem.push(Arc::downgrade(region));
    if let Some(advice) = state.last.or(state.kept) {
        advise(region.as_ptr(), region.size(), advice)?;
    }
    Ok(())
}

fn advise_vm(vmm: &Vmm, advice: Advice) -> anyhow::Result<()> {
    let VmOwnership::Owned(vm) = &vmm.vm else {
        state().kept = Some(advice);
        return Ok(());
    };
    advise_guest(&vm.guest_memory().memory(), advice)?;
    let mut state = state();
    state.last = Some(advice);
    for region in state.pmem.iter().filter_map(Weak::upgrade) {
        advise(region.as_ptr(), region.size(), advice)?;
    }
    Ok(())
}

/// `vm.memory-read-advice`.
pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let Body { advice } = json_body(body)?;
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        advise_vm(vmm, advice)?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_names_one_advice() {
        let Body { advice } = json_body(Some(br#"{"advice": "random"}"#)).unwrap();
        assert_eq!(advice, Advice::Random);
        json_body::<Body>(Some(br#"{"advice": "sequential"}"#)).unwrap_err();
        json_body::<Body>(Some(br#"{"advice": "normal", "x": 1}"#)).unwrap_err();
    }

    #[test]
    fn a_kept_advice_reaches_a_pmem_device_made_later() {
        let region = Arc::new(PmemRegion::new(2 << 20).unwrap());
        state().kept = Some(Advice::Random);
        pmem_mapped(&region).unwrap();
        assert_eq!(state().pmem.len(), 1);
        drop(region);
        state().kept = None;
    }
}
