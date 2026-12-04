//! The draws, exactly: what a child and each of its threads draw, in which order, and what a draw
//! becomes. The same seed makes the same calls with the same arguments on every host, so one
//! plan serves the program that runs inside the sentry and any other driver of the same draws.

use crate::rng::Rng;

/// Call numbers are drawn uniform below this.
pub const CALL_RANGE: u64 = 470;
/// The threads of a child: its first and three it starts.
pub const THREADS: usize = 4;
/// The threads a child starts.
pub const STARTED_THREADS: usize = 3;
/// The draws of each thread.
pub const DRAWS: u32 = 4000;
/// The page size.
pub const PAGE: u64 = 4096;
/// The pool's pages; an inaccessible page follows them.
pub const POOL_PAGES: u64 = 32;
/// The pool's bytes.
pub const POOL_BYTES: u64 = POOL_PAGES * PAGE;
/// The pool's words, each drawn.
pub const POOL_WORDS: usize = (POOL_BYTES / 8) as usize;
/// The strings at the start of the pool's first six pages.
pub const PATH_PAGES: [&[u8]; 6] = [
    b"/",
    b"/tmp/fuzz",
    b"/proc/self/maps",
    b"..",
    b"/dev/null",
    b"/usr/bin/true",
];
/// The pool page that holds the timers' settings, in 16 slots of 64 bytes.
pub const TIMER_PAGE: u64 = 8;
/// A timer slot's bytes.
pub const TIMER_SLOT: u64 = 64;
/// The kernel and non-canonical addresses of bucket 6.
pub const KERNEL_ADDRESSES: [u64; 4] = [
    0xffff_ffff_8100_0000,
    0x0000_8000_0000_0000,
    0x1000,
    0xffff_8000_0000_0000,
];
/// The stack of each started thread.
pub const STACK_BYTES: u64 = 64 * 1024;
/// The fixed address of the tally's shared mapping: far from every address an argument names.
pub const TALLY_ADDRESS: u64 = 0x13_7654_3000;

/// Call numbers the draws name.
pub mod nr {
    pub const SETITIMER: u32 = 38;
    pub const CLONE: u32 = 56;
    pub const FORK: u32 = 57;
    pub const VFORK: u32 = 58;
    pub const KILL: u32 = 62;
    pub const PTRACE: u32 = 101;
    pub const RT_SIGQUEUEINFO: u32 = 129;
    pub const REBOOT: u32 = 169;
    pub const TKILL: u32 = 200;
    pub const TIMER_CREATE: u32 = 222;
    pub const TIMER_SETTIME: u32 = 223;
    pub const TIMER_GETTIME: u32 = 224;
    pub const TIMER_DELETE: u32 = 226;
    pub const TGKILL: u32 = 234;
    pub const RT_TGSIGQUEUEINFO: u32 = 297;
    pub const PRLIMIT64: u32 = 302;
    pub const PROCESS_VM_READV: u32 = 310;
    pub const PROCESS_VM_WRITEV: u32 = 311;
    pub const PIDFD_SEND_SIGNAL: u32 = 424;
    pub const CLONE3: u32 = 435;
}

/// Calls never made: they would queue a signal with a forged sender, make a process the fuzzer
/// does not kill, or stop the guest.
pub const SKIPPED: [u32; 7] = [
    nr::RT_SIGQUEUEINFO,
    nr::RT_TGSIGQUEUEINFO,
    nr::FORK,
    nr::VFORK,
    nr::CLONE,
    nr::CLONE3,
    nr::REBOOT,
];
/// Calls made one time in 16, re-aimed at the child.
pub const PINNED: [u32; 5] = [
    nr::KILL,
    nr::TKILL,
    nr::TGKILL,
    nr::PIDFD_SEND_SIGNAL,
    nr::PRLIMIT64,
];
/// The five timer calls, which get arguments the kernel takes one time in 2.
pub const TIMER_CALLS: [u32; 5] = [
    nr::SETITIMER,
    nr::TIMER_CREATE,
    nr::TIMER_SETTIME,
    nr::TIMER_GETTIME,
    nr::TIMER_DELETE,
];
/// The signals a timer of the draws sends; three children in four ignore them.
pub const TIMER_SIGNALS: [u32; 4] = [14, 26, 27, 10];
/// `ITIMER_PROF`.
pub const ITIMER_PROF: u64 = 2;

/// The flags every started thread takes: the child's kill ends it.
pub const THREAD_FLAGS: u64 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1_0000 | 0x4_0000;
/// The options a started thread takes one time in 2 each, in the order of their draws:
/// `CLONE_SETTLS`, `CLONE_PARENT_SETTID`, `CLONE_CHILD_SETTID`, `CLONE_CHILD_CLEARTID`,
/// `CLONE_DETACHED`.
pub const THREAD_OPTIONS: [u64; 5] = [0x8_0000, 0x10_0000, 0x100_0000, 0x20_0000, 0x40_0000];

/// The descriptors of a child's targets, in the order bucket 7 names them: `/proc/self/status`,
/// `/dev/null`, the `/tmp` directory, both ends of a pipe, both ends of a socket pair, an
/// eventfd, a UDP socket, an epoll. A target that could not be made holds its negative errno.
pub type TargetFds = [i64; 10];

/// What a child's draws aim at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bases {
    /// The pool's first byte.
    pub pool: u64,
    pub targets: TargetFds,
    /// The child's process ID.
    pub pid: i32,
    /// A pidfd of the child.
    pub pidfd: i32,
}

/// One argument: a bucket `below(12)` and the bucket's own draws.
pub fn argument(rng: &mut Rng, bases: &Bases) -> u64 {
    match rng.below(12) {
        0 => 0,
        1 => u64::MAX,
        2 => rng.below(64),
        3 => 1u64 << rng.below(64),
        4 => bases.pool.wrapping_add(rng.below(POOL_BYTES)),
        5 => bases
            .pool
            .wrapping_add(POOL_BYTES)
            .wrapping_sub(rng.below(32)),
        6 => KERNEL_ADDRESSES[rng.below(4) as usize % KERNEL_ADDRESSES.len()],
        7 => bases.targets[rng.below(10) as usize % bases.targets.len()] as u64,
        8 => rng.below(16) * PAGE,
        9 => bases.pool.wrapping_add(rng.below(6) * PAGE),
        _ => rng.word(),
    }
}

/// Bytes a call's settings need in a timer slot before the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotWrite {
    pub addr: u64,
    pub bytes: [u8; TIMER_SLOT as usize],
    pub len: usize,
}

impl SlotWrite {
    fn words(addr: u64, words: &[i64]) -> SlotWrite {
        let mut bytes = [0u8; TIMER_SLOT as usize];
        for (chunk, w) in bytes.chunks_exact_mut(8).zip(words) {
            chunk.copy_from_slice(&w.to_le_bytes());
        }
        SlotWrite {
            addr,
            bytes,
            len: words.len() * 8,
        }
    }

    /// The bytes to write.
    pub fn data(&self) -> &[u8] {
        &self.bytes[..self.len.min(self.bytes.len())]
    }
}

/// A timer's draws: a slot of page 8 and a time of 1 to 4,000 microseconds.
fn timer_slot(rng: &mut Rng, bases: &Bases) -> (u64, i64) {
    let slot = bases
        .pool
        .wrapping_add(TIMER_PAGE * PAGE)
        .wrapping_add(rng.below(16) * TIMER_SLOT);
    let micros = 1 + rng.below(4000) as i64;
    (slot, micros)
}

/// An `itimerval` of `micros` for both its interval and its value.
fn itimerval(slot: u64, micros: i64) -> SlotWrite {
    SlotWrite::words(slot, &[0, micros, 0, micros])
}

/// One draw of a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// A skipped call: nothing more was drawn.
    Skipped { nr: u32 },
    /// A pinned call that lost its odds: no call.
    Lost { nr: u32 },
    /// A call to make, after the slot write when it has one.
    Call(Call),
}

/// A call to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub nr: u32,
    pub args: [u64; 6],
    pub slot: Option<SlotWrite>,
}

/// The draws of one thread: its generator, the child's bases and the thread's own ID.
#[derive(Clone, Copy, Debug)]
pub struct CallMix {
    rng: Rng,
    bases: Bases,
    tid: i32,
}

impl CallMix {
    /// The draws of a thread seeded `seed`, whose thread ID is `tid`.
    pub fn new(seed: u64, bases: Bases, tid: i32) -> CallMix {
        CallMix {
            rng: Rng::new(seed),
            bases,
            tid,
        }
    }

    /// The next draw.
    pub fn next_draw(&mut self) -> Draw {
        let nr = self.rng.below(CALL_RANGE) as u32;
        if SKIPPED.contains(&nr) {
            return Draw::Skipped { nr };
        }
        let mut args = [0u64; 6];
        for a in &mut args {
            *a = argument(&mut self.rng, &self.bases);
        }
        if PINNED.contains(&nr) && self.rng.below(16) != 0 {
            return Draw::Lost { nr };
        }
        self.aim(nr, &mut args);
        let mut slot = None;
        if TIMER_CALLS.contains(&nr) && self.rng.below(2) == 0 {
            slot = self.timer(nr, &mut args);
        }
        Draw::Call(Call { nr, args, slot })
    }

    /// Re-aims a call at the child: drawn arguments are overwritten and nothing is drawn.
    fn aim(&self, nr: u32, args: &mut [u64; 6]) {
        let pid = self.bases.pid as i64 as u64;
        let tid = self.tid as i64 as u64;
        match nr {
            nr::KILL => args[0] = pid,
            nr::TKILL => args[0] = tid,
            nr::TGKILL => {
                args[0] = pid;
                args[1] = tid;
            }
            nr::PIDFD_SEND_SIGNAL => args[0] = self.bases.pidfd as i64 as u64,
            nr::PRLIMIT64 => args[0] = 0,
            nr::PTRACE => args[1] = tid,
            nr::PROCESS_VM_READV | nr::PROCESS_VM_WRITEV => args[0] = pid,
            _ => {}
        }
    }

    /// A timer call's arguments that the kernel takes, and the settings they point to.
    fn timer(&mut self, nr: u32, args: &mut [u64; 6]) -> Option<SlotWrite> {
        let (slot, micros) = timer_slot(&mut self.rng, &self.bases);
        match nr {
            nr::SETITIMER => {
                args[0] = self.rng.below(3);
                args[1] = slot;
                args[2] = 0;
                Some(itimerval(slot, micros))
            }
            nr::TIMER_CREATE => {
                let signo = TIMER_SIGNALS[self.rng.below(4) as usize % TIMER_SIGNALS.len()];
                let notify = self.rng.below(2) as i64;
                let null_event = self.rng.below(4) == 0;
                args[0] = self.rng.below(4);
                args[1] = if null_event { 0 } else { slot };
                // The new timer's ID lands in the slot's last word, past the event's fields.
                args[2] = slot + TIMER_SLOT - 4;
                // `struct sigevent`: the value, then the signal and the notification as two
                // 32-bit words.
                Some(SlotWrite::words(
                    slot,
                    &[0, (i64::from(signo) & 0xffff_ffff) | (notify << 32)],
                ))
            }
            nr::TIMER_SETTIME => {
                args[0] = self.rng.below(8);
                args[1] = 0;
                args[2] = slot;
                args[3] = 0;
                let ns = micros * 1000;
                Some(SlotWrite::words(slot, &[0, ns, 0, ns]))
            }
            nr::TIMER_GETTIME => {
                args[0] = self.rng.below(8);
                args[1] = slot;
                None
            }
            _ => {
                args[0] = self.rng.below(8);
                None
            }
        }
    }
}

/// How a child treats the four timer signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalPlan {
    /// The child ignores the four signals.
    pub ignore: bool,
    /// `setitimer(ITIMER_PROF, slot, 0)` with these settings (only beside `ignore`).
    pub prof_timer: Option<SlotWrite>,
}

/// One thread a child starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadPlan {
    /// [`THREAD_FLAGS`] and the options drawn.
    pub flags: u64,
    pub seed: u64,
    pub parent_tid: u64,
    pub child_tid: u64,
    pub tls: u64,
    /// `clone3` rather than `clone`.
    pub clone3: bool,
}

/// The draws of a child, in their order: [`ChildRng::pool`], [`ChildRng::signals`],
/// [`ChildRng::threads`], [`ChildRng::first_seed`].
#[derive(Clone, Copy, Debug)]
pub struct ChildRng {
    rng: Rng,
}

impl ChildRng {
    /// A child's generator, seeded `child_seed | 1`.
    pub fn new(child_seed: u64) -> ChildRng {
        ChildRng {
            rng: Rng::new(child_seed),
        }
    }

    /// The pool's 16,384 words; the path strings then overwrite the first six pages' starts.
    pub fn pool(&mut self, words: &mut [u64]) {
        for w in words.iter_mut().take(POOL_WORDS) {
            *w = self.rng.word();
        }
    }

    /// `below(4)`: not 0 ignores the timer signals and draws `below(3)`, whose 0 arms
    /// `ITIMER_PROF` with a timer's draws.
    pub fn signals(&mut self, bases: &Bases) -> SignalPlan {
        let ignore = self.rng.below(4) != 0;
        let prof_timer = if ignore && self.rng.below(3) == 0 {
            let (slot, micros) = timer_slot(&mut self.rng, bases);
            Some(itimerval(slot, micros))
        } else {
            None
        };
        SignalPlan { ignore, prof_timer }
    }

    /// For each started thread: the five option bits, the seed, the three addresses, `clone` or
    /// `clone3`.
    pub fn threads(&mut self, bases: &Bases) -> [ThreadPlan; STARTED_THREADS] {
        std::array::from_fn(|_| {
            let mut flags = THREAD_FLAGS;
            for option in THREAD_OPTIONS {
                if self.rng.below(2) == 0 {
                    flags |= option;
                }
            }
            let seed = self.rng.word();
            let parent_tid = argument(&mut self.rng, bases);
            let child_tid = argument(&mut self.rng, bases);
            let tls = argument(&mut self.rng, bases);
            let clone3 = self.rng.below(2) == 1;
            ThreadPlan {
                flags,
                seed,
                parent_tid,
                child_tid,
                tls,
                clone3,
            }
        })
    }

    /// The first thread's seed.
    pub fn first_seed(&mut self) -> u64 {
        self.rng.word()
    }
}

/// The parent's generator: seeded `seed | 1`, one word for each child.
#[derive(Clone, Copy, Debug)]
pub struct ParentRng {
    rng: Rng,
}

impl ParentRng {
    pub fn new(seed: u64) -> ParentRng {
        ParentRng {
            rng: Rng::new(seed),
        }
    }

    /// The next child's seed.
    pub fn child_seed(&mut self) -> u64 {
        self.rng.word()
    }
}

#[cfg(test)]
#[path = "mix.test.rs"]
mod tests;
