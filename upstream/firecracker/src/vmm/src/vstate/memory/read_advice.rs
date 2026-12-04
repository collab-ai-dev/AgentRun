// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! How the kernel reads guest memory in from its files.
//!
//! A restored guest faults its first touches in from its memory file, and the kernel reads a
//! window of the device's read-ahead around each: in a burst of restores from uncached files that
//! multiplies the disk's reads, while a guest restored alone is much slower reading a page at a
//! time. `PUT /memory-read-advice {"advice": "random" | "normal"}` chooses:
//!
//! - before a load, the advice is armed, and the next `File` load takes it: it advises each range
//!   it maps from a file (`MADV_RANDOM` or `MADV_NORMAL`), and the file each pmem device maps;
//! - after it, running or paused, all guest memory and every pmem device's file are advised at
//!   once.
//!
//! A failed advice fails the load; at run time the request answers 400.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use vm_memory::GuestMemoryBackend;

use crate::Vmm;
use crate::devices::virtio::device::VirtioDeviceType;
use crate::devices::virtio::pmem::device::{Pmem, PmemMmap};
use crate::utils::u64_to_usize;

/// The advice armed for the next load.
static ARMED: Mutex<Option<ReadAdvice>> = Mutex::new(None);
/// The advice of the load in progress.
static LOAD: Mutex<Option<ReadAdvice>> = Mutex::new(None);

/// How the kernel reads guest memory in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadAdvice {
    /// A page at a time (`MADV_RANDOM`).
    Random,
    /// With the read-ahead around each fault (`MADV_NORMAL`).
    Normal,
}

impl ReadAdvice {
    /// The `madvise` advice.
    pub fn flag(self) -> libc::c_int {
        match self {
            ReadAdvice::Random => libc::MADV_RANDOM,
            ReadAdvice::Normal => libc::MADV_NORMAL,
        }
    }
}

/// The body of `PUT /memory-read-advice`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadAdviceConfig {
    /// The advice.
    pub advice: ReadAdvice,
}

/// Errors of the read advice.
#[derive(Debug, thiserror::Error, displaydoc::Display)]
pub enum ReadAdviceError {
    /// madvise of guest memory: {0}
    Memory(std::io::Error),
    /// madvise of a pmem device's file: {0}
    Pmem(std::io::Error),
}

/// Advises `len` bytes at `addr`.
pub fn advise(addr: usize, len: usize, advice: ReadAdvice) -> std::io::Result<()> {
    if len == 0 {
        return Ok(());
    }
    // SAFETY: the caller names a range it mapped.
    if unsafe { libc::madvise(addr as *mut libc::c_void, len, advice.flag()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Advises the file a pmem device maps.
pub fn advise_pmem(mmap: &PmemMmap, advice: ReadAdvice) -> std::io::Result<()> {
    let page = crate::arch::host_page_size() as u64;
    let len = mmap.file_len.div_ceil(page) * page;
    advise(
        u64_to_usize(mmap.mmap_ptr),
        u64_to_usize(len.min(mmap.mmap_len)),
        advice,
    )
}

/// Arms the advice of the next load.
pub fn arm(advice: ReadAdvice) {
    *ARMED.lock().expect("Poisoned lock") = Some(advice);
}

/// At the start of a load: the advice armed becomes the load's; the load takes it.
pub fn begin_load() -> Option<ReadAdvice> {
    let advice = ARMED.lock().expect("Poisoned lock").take();
    *LOAD.lock().expect("Poisoned lock") = advice;
    advice
}

/// The advice of the load in progress.
pub fn load_advice() -> Option<ReadAdvice> {
    *LOAD.lock().expect("Poisoned lock")
}

/// Advises, while a load takes advice, the file a restored pmem device maps.
pub fn advise_pmem_at_load(mmap: &PmemMmap) -> std::io::Result<()> {
    match load_advice() {
        Some(advice) => advise_pmem(mmap, advice),
        None => Ok(()),
    }
}

/// `PUT /memory-read-advice` after boot: advises all guest memory and every pmem device's file.
pub fn advise_vm(vmm: &Vmm, advice: ReadAdvice) -> Result<(), ReadAdviceError> {
    if let Some(vm) = vmm.vm.as_kvm() {
        for region in vm.guest_memory().iter() {
            advise(region.as_ptr() as usize, region.size(), advice)
                .map_err(ReadAdviceError::Memory)?;
        }
    }
    let mut result = Ok(());
    vmm.device_manager.for_each_virtio_device(|kind, device| {
        if kind != VirtioDeviceType::Pmem || result.is_err() {
            return;
        }
        if let Some(pmem) = device.as_any().downcast_ref::<Pmem>() {
            result = advise_pmem(&pmem.mmap, advice).map_err(ReadAdviceError::Pmem);
        }
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_parse() {
        let config: ReadAdviceConfig = serde_json::from_str(r#"{"advice": "random"}"#).unwrap();
        assert_eq!(config.advice, ReadAdvice::Random);
        assert_eq!(config.advice.flag(), libc::MADV_RANDOM);
        let config: ReadAdviceConfig = serde_json::from_str(r#"{"advice": "normal"}"#).unwrap();
        assert_eq!(config.advice.flag(), libc::MADV_NORMAL);
        serde_json::from_str::<ReadAdviceConfig>(r#"{"advice": "sequential"}"#).unwrap_err();
        serde_json::from_str::<ReadAdviceConfig>(r#"{"advice": "random", "x": 1}"#).unwrap_err();
    }

    #[test]
    fn test_armed_advice_is_taken_by_one_load() {
        arm(ReadAdvice::Random);
        assert_eq!(begin_load(), Some(ReadAdvice::Random));
        assert_eq!(load_advice(), Some(ReadAdvice::Random));
        assert_eq!(begin_load(), None);
        assert_eq!(load_advice(), None);
    }

    #[test]
    fn test_advise_a_mapping() {
        let page = crate::arch::host_page_size();
        // SAFETY: a fresh anonymous mapping, unmapped below.
        let addr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                4 * page,
                libc::PROT_READ,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        assert_ne!(addr, libc::MAP_FAILED);
        advise(addr as usize, 4 * page, ReadAdvice::Random).unwrap();
        advise(addr as usize, 4 * page, ReadAdvice::Normal).unwrap();
        // SAFETY: the mapping made above.
        unsafe { libc::munmap(addr, 4 * page) };
        advise(addr as usize, page, ReadAdvice::Random).unwrap_err();
    }
}
