//! The spawn of a VMM: its plan as data ([`plan`]), the spawn block of low descriptor numbers a
//! child is given descriptors from ([`SpawnBlock`]), and the executor ([`execute`]), which runs
//! only on Linux.

pub mod plan;

#[cfg(target_os = "linux")]
mod linux;

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::time::Instant;

use agentrun_vmm_driver::jail::descriptors::{
    CHILD_FIRST_FD, FIRST_SLOT_FD, SHARED_DEVNULL_FD, SlotLease, SpawnSlots,
};
use parking_lot::Mutex;

pub use plan::{SpawnInputs, SpawnPlan};

/// A spawned VMM.
#[derive(Debug)]
pub struct Spawned {
    pub pid: u32,
    /// The pidfd the clone made, which no reused pid can match.
    pub pidfd: OwnedFd,
}

/// Runs a spawn plan: answers once the child executed the VMM.
#[cfg(target_os = "linux")]
pub fn execute(plan: &SpawnPlan) -> io::Result<Spawned> {
    linux::execute(plan)
}

/// Off Linux no VMM is spawned.
#[cfg(not(target_os = "linux"))]
pub fn execute(plan: &SpawnPlan) -> io::Result<Spawned> {
    let _ = plan;
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a VMM is spawned only on Linux",
    ))
}

/// The spawn block: numbers 3 to 34 (`/dev/null`, the numbers a child is given descriptors at),
/// 35 (the shared `/dev/null`, every standard descriptor's source), and the slots from 36 that a
/// spawn leases, one per descriptor it gives. Reserved once at the process's start, each number
/// close-on-exec and none empty.
#[derive(Debug)]
pub struct SpawnBlock {
    devnull: OwnedFd,
    _numbers: Vec<OwnedFd>,
    slots: Vec<Mutex<OwnedFd>>,
    leases: SpawnSlots,
}

/// The block a process reserved at its start, until its host takes it: the threads it serves
/// and the block.
static RESERVED: Mutex<Option<(usize, SpawnBlock)>> = Mutex::new(None);

impl SpawnBlock {
    /// Reserves the block for `threads` threads at the process's start, before it opens anything
    /// else, and keeps it until a host takes it ([`SpawnBlock::take_reserved`]).
    pub fn reserve_at_start(threads: usize) -> io::Result<()> {
        let block = SpawnBlock::reserve(threads)?;
        *RESERVED.lock() = Some((threads, block));
        Ok(())
    }

    /// The block reserved at the process's start, where it serves `threads` threads; once.
    pub fn take_reserved(threads: usize) -> Option<SpawnBlock> {
        let mut reserved = RESERVED.lock();
        match reserved.take() {
            Some((served, block)) if served >= threads => Some(block),
            other => {
                *reserved = other;
                None
            }
        }
    }

    /// Reserves the block for `threads` threads that can spawn at once (two slots each). Every
    /// number must be free: the control process reserves it before it opens anything else.
    pub fn reserve(threads: usize) -> io::Result<Self> {
        let leases = SpawnSlots::new(threads);
        let last = FIRST_SLOT_FD
            + i32::try_from(leases.total())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?
            - 1;
        // The open takes the lowest free number, the block's first: the source is moved above
        // the block before any number is reserved.
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")?;
        let null = rustix::io::fcntl_dupfd_cloexec(&opened, last + 1)?;
        drop(opened);
        let mut numbers = Vec::new();
        let mut devnull = None;
        let mut slots = Vec::new();
        for number in CHILD_FIRST_FD..=last {
            let held = rustix::io::fcntl_dupfd_cloexec(&null, number)?;
            if std::os::fd::AsRawFd::as_raw_fd(&held) != number {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!("descriptor {number} of the spawn block is taken"),
                ));
            }
            match number {
                SHARED_DEVNULL_FD => devnull = Some(held),
                n if n >= FIRST_SLOT_FD => slots.push(Mutex::new(held)),
                _ => numbers.push(held),
            }
        }
        let devnull = devnull.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(SpawnBlock {
            devnull,
            _numbers: numbers,
            slots,
            leases,
        })
    }

    /// Leases a slot for each descriptor of `gives` and copies each in, in order; the lease puts
    /// `/dev/null` back in each slot when dropped ([`Given::release`]).
    pub fn give(&self, gives: &[BorrowedFd<'_>], deadline: Instant) -> io::Result<Given<'_>> {
        let lease = self
            .leases
            .lease(gives.len(), deadline)
            .map_err(|error| io::Error::new(io::ErrorKind::WouldBlock, error.to_string()))?;
        let given = Given { block: self, lease };
        for (fd, slot) in gives.iter().zip(given.lease.slots()) {
            let index = usize::try_from(slot - FIRST_SLOT_FD)
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
            let target = self
                .slots
                .get(index)
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            copy_into(*fd, &mut target.lock())?;
        }
        Ok(given)
    }
}

#[cfg(target_os = "linux")]
fn copy_into(fd: BorrowedFd<'_>, slot: &mut OwnedFd) -> io::Result<()> {
    rustix::io::dup3(fd, slot, rustix::io::DupFlags::CLOEXEC).map_err(io::Error::from)
}

#[cfg(not(target_os = "linux"))]
fn copy_into(fd: BorrowedFd<'_>, slot: &mut OwnedFd) -> io::Result<()> {
    rustix::io::dup2(fd, slot)?;
    rustix::io::fcntl_setfd(&*slot, rustix::io::FdFlags::CLOEXEC).map_err(io::Error::from)
}

/// Descriptors copied into leased slots for one spawn.
#[derive(Debug)]
pub struct Given<'a> {
    block: &'a SpawnBlock,
    lease: SlotLease<'a>,
}

impl Given<'_> {
    /// The leased slots, in the order of the descriptors given.
    pub fn slots(&self) -> &[i32] {
        self.lease.slots()
    }
}

impl Drop for Given<'_> {
    fn drop(&mut self) {
        for slot in self.lease.slots() {
            if let Ok(index) = usize::try_from(slot - FIRST_SLOT_FD)
                && let Some(target) = self.block.slots.get(index)
            {
                let _ = copy_into(self.block.devnull.as_fd(), &mut target.lock());
            }
        }
    }
}
