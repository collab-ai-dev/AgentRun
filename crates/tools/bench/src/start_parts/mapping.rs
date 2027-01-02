//! Memory that the parts read page by page, as a guest's CPUs do.

use std::fs::File;

use agentrun_artifact_format::PAGE_SIZE;
use agentrun_bench::levels::error::Result;
use rustix::mm::{MapFlags, ProtFlags, mmap, mmap_anonymous, munmap};

use crate::cell::{Named, fail};

/// A mapping, kept as a number: every access goes through the methods below.
pub struct Mapping {
    addr: usize,
    len: usize,
}

impl Mapping {
    /// `len` bytes of no file.
    #[allow(unsafe_code)]
    pub fn anonymous(len: usize) -> Result<Self> {
        let prot = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a new anonymous private mapping at an address the kernel picks; nothing else
        // refers to it, and only `drop` unmaps it.
        let addr = unsafe { mmap_anonymous(std::ptr::null_mut(), len, prot, MapFlags::PRIVATE) }
            .named("the memory")?;
        Ok(Mapping {
            addr: addr as usize,
            len,
        })
    }

    /// The first `len` bytes of `file`, to be read. A page that the file's device cannot give ends
    /// the bench with a signal, as it ends a guest.
    #[allow(unsafe_code)]
    pub fn of(file: &File, len: usize) -> Result<Self> {
        // SAFETY: a new shared mapping at an address the kernel picks, never written through;
        // nothing else refers to it, and only `drop` unmaps it.
        let addr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                ProtFlags::READ,
                MapFlags::SHARED,
                file,
                0,
            )
        }
        .named("the device's mapping")?;
        Ok(Mapping {
            addr: addr as usize,
            len,
        })
    }

    pub fn addr(&self) -> u64 {
        self.addr as u64
    }

    pub fn len(&self) -> u64 {
        self.len as u64
    }

    /// Copies page `page` into `out`. A missing page holds the thread in the kernel until it is
    /// there.
    #[allow(unsafe_code)]
    pub fn read_page(&self, page: u64, out: &mut [u8; PAGE_SIZE as usize]) -> Result<()> {
        let at = (page * PAGE_SIZE) as usize;
        if at + out.len() > self.len {
            return fail("a page", format!("{page} is past the memory"));
        }
        // SAFETY: the page lies inside the live mapping (checked above), which is readable, and
        // `out` is another allocation of one page.
        unsafe {
            std::ptr::copy_nonoverlapping(
                (self.addr + at) as *const u8,
                out.as_mut_ptr(),
                out.len(),
            );
        }
        Ok(())
    }
}

impl Drop for Mapping {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the mapping that this value made, unmapped once; nothing holds a reference into
        // it.
        let _ = unsafe { munmap(self.addr as *mut std::ffi::c_void, self.len) };
    }
}
