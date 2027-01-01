//! The spawn of a VMM, shared by every backend: its plan as data ([`SpawnPlan`]), the spawn
//! block of low descriptor numbers a child is given descriptors from ([`SpawnBlock`]), and the
//! executor ([`execute`]), which runs only on Linux.
//!
//! Every VMM is started by `clone3(CLONE_VM | CLONE_VFORK | CLONE_FILES | CLONE_CLEAR_SIGHAND |
//! CLONE_PIDFD | CLONE_INTO_CGROUP)` into its cgroup leaf. The child shares the control process's
//! table only until it takes its own with `close_range(bound, ~0, CLOSE_RANGE_UNSHARE)`, which
//! copies only the spawn block's numbers: no other descriptor of the node (a held VM among them)
//! is ever the child's, so no close of the child's can be any file's last.
//!
//! The child:
//!
//! 1. enters the node's empty network namespace, makes `vmm/` its account's and the log file in
//!    it, sets `no_new_privs`, and restricts itself to its Landlock ruleset;
//! 2. takes a table of its own;
//! 3. sets its standard descriptors to `/dev/null` and gives each descriptor its number;
//! 4. closes every other number below the bound;
//! 5. sets its descriptor and core limits and its mask, enters its run directory, takes its
//!    account (base plus its own pid), checks it holds no capability, and calls `execve` with an
//!    empty environment.

#[cfg(target_os = "linux")]
mod linux;

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::time::Instant;

use parking_lot::Mutex;

use crate::jail::account::AccountConfig;
use crate::jail::descriptors::{
    CHILD_FIRST_FD, CHILD_LAST_FD, DescriptorPlan, FIRST_SLOT_FD, SHARED_DEVNULL_FD, SlotLease,
    SpawnSlots,
};
use crate::jail::ruleset::RulesetPlan;

#[cfg(target_os = "linux")]
pub use linux::{landlock_abi, prove_leaf, restrict_self, step_name};

/// One VMM's spawn: everything the child does between `clone3` and `execve`, fixed before the
/// clone so the child only replays it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnPlan {
    pub binary: PathBuf,
    /// The arguments, the program name first.
    pub argv: Vec<String>,
    /// The environment: always empty.
    pub env: Vec<String>,
    /// The run directory, the VMM's working directory.
    pub cwd: PathBuf,
    /// The cgroup leaf the clone creates the process in.
    pub cgroup: PathBuf,
    /// The network namespace the child enters.
    pub netns: PathBuf,
    pub ruleset: RulesetPlan,
    /// The account: the child takes `base + its pid`.
    pub account: AccountConfig,
    pub umask: u32,
    /// `RLIMIT_CORE`, where core dumps are off.
    pub core_limit: Option<u64>,
    /// The descriptors' moves, bound and `RLIMIT_NOFILE`.
    pub descriptors: DescriptorPlan,
    /// The number each standard descriptor is copied from.
    pub stdio_from: i32,
    /// The directory the VMM makes its socket and log in, relative to `cwd`.
    pub vmm_dir: String,
    /// The log file the child makes for the VMM, relative to `cwd`.
    pub log: String,
}

impl SpawnPlan {
    /// The numbers the child is given descriptors at.
    pub fn given(&self) -> Vec<i32> {
        self.descriptors.moves.iter().map(|(_, n)| *n).collect()
    }
}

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
///
/// A number from 3 to 34 the process inherited open (a lock its parent holds, say) is left as it
/// is: the child closes every number below its bound that it is not given, so the inherited
/// descriptor is never a VMM's.
#[derive(Debug)]
pub struct SpawnBlock {
    devnull: OwnedFd,
    _numbers: Vec<OwnedFd>,
    /// The numbers from 3 to 34 the process held before the block, left as they are.
    inherited: Vec<i32>,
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

    /// The block reserved at the process's start, else one reserved now, for `threads` threads.
    pub fn taken_or_reserved(threads: usize) -> io::Result<SpawnBlock> {
        match SpawnBlock::take_reserved(threads) {
            Some(block) => Ok(block),
            None => SpawnBlock::reserve(threads),
        }
    }

    /// Reserves the block for `threads` threads that can spawn at once (two slots each). The
    /// shared `/dev/null` and every slot must be free; a number from 3 to 34 already open is
    /// left as it is.
    pub fn reserve(threads: usize) -> io::Result<Self> {
        let leases = SpawnSlots::new(threads);
        let last = FIRST_SLOT_FD
            + i32::try_from(leases.total())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?
            - 1;
        // The open takes the lowest free number, maybe the block's first: the source is moved
        // above the block before any number is reserved.
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")?;
        let null = rustix::io::fcntl_dupfd_cloexec(&opened, last + 1)?;
        drop(opened);
        let mut numbers = Vec::new();
        let mut inherited = Vec::new();
        let mut devnull = None;
        let mut slots = Vec::new();
        for number in CHILD_FIRST_FD..=last {
            let held = rustix::io::fcntl_dupfd_cloexec(&null, number)?;
            if held.as_raw_fd() != number {
                // The copy went above: the number is open already.
                drop(held);
                if (CHILD_FIRST_FD..=CHILD_LAST_FD).contains(&number) {
                    inherited.push(number);
                    continue;
                }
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
        if !inherited.is_empty() {
            tracing::info!(
                ?inherited,
                "the spawn block leaves the descriptors the process inherited as they are"
            );
        }
        Ok(SpawnBlock {
            devnull,
            _numbers: numbers,
            inherited,
            slots,
            leases,
        })
    }

    /// The numbers from 3 to 34 the process held before the block, left as they are.
    pub fn inherited(&self) -> &[i32] {
        &self.inherited
    }

    /// Leases a slot for each descriptor of `gives` and copies each in, in order; the lease puts
    /// `/dev/null` back in each slot when dropped.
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

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
