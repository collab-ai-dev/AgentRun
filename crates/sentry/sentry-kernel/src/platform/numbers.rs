//! The pages of numbers of an address space: one 64-bit number slot for each descriptor number of
//! the application, which the sentry writes with a plain store (no request) and the switcher reads
//! for an answered file call or sink write.
//!
//! [`Numbers`] is what a descriptor table uses. [`NumberPages`] is the bookkeeping of the pages
//! that every platform shares: the first page, the cells of the later pages (made at the first
//! number above 511), the serials and the store orders. It works over any page that holds 512
//! atomic slots ([`SlotPage`]): the Linux platform maps each page from the space descriptor, the
//! test host keeps it on the heap ([`HeapPage`]).
//!
//! **Serials.** A slot's bits 20 to 63 hold a serial that no slot of any page of any space ever
//! holds twice, so two equal reads of a slot lie between one naming and its clearing. A thread
//! takes serials in blocks of 4,096 from one process-wide counter that starts at 1 (a relaxed
//! add), so a naming writes no line that another thread's naming writes. Once a block would start
//! at or above `2^44 - 4096`, nothing is named any more.

use std::cell::Cell;
use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agentrun_aspace_sys::numbers::{MAX_PAGES, MAX_SERIAL, NumberSlot, SLOTS_PER_PAGE, slot_of};

/// What naming a number answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    /// The slot names the file or the sink now.
    Named,
    /// The sentry has not mapped the page of this number: map it ([`Numbers::more`]) and name
    /// again.
    NoPage,
    /// No slot can hold the number or the descriptor, or the serials ran out.
    Refused,
}

/// The pages of numbers of one address space.
pub trait Numbers: Send + Sync + fmt::Debug {
    /// Names real descriptor `real` at number `fd`: a release store of a fresh serial.
    fn name_file(&self, fd: i32, real: i32) -> Naming;

    /// Names number `fd` a sink: a `write` of it answers its count and reads no byte.
    fn name_sink(&self, fd: i32) -> Naming;

    /// Clears the slot of `fd`: a store of zero that is a full barrier. A number with no page has
    /// nothing to clear.
    fn clear(&self, fd: i32);

    /// Maps the page of number `fd` where it has none yet; false where the mapping fails or the
    /// number has no slot.
    fn more(&self, fd: i32) -> bool;

    /// Whether the space of these pages ended: a table that recorded it lets the pages go.
    fn ended(&self) -> bool {
        false
    }
}

/// A page of 512 number slots.
pub trait SlotPage: Send + Sync + fmt::Debug {
    /// Slot `i` (below 512); `None` where the page cannot give it.
    fn slot(&self, i: usize) -> Option<&AtomicU64>;
}

/// Serials a thread takes from the counter at once.
pub const SERIAL_BLOCK: u64 = 4096;
/// A block that would start here or above is not taken: every serial of a block fits 44 bits.
pub const SERIAL_LIMIT: u64 = MAX_SERIAL + 1 - SERIAL_BLOCK;

/// The process-wide counter of serial blocks.
static NEXT_SERIAL: AtomicU64 = AtomicU64::new(1);

/// A thread's block of serials: the next one and the block's end; `(1, 0)` once the counter ran
/// out.
#[derive(Debug, Default)]
pub struct SerialBlock(Cell<(u64, u64)>);

const RAN_OUT: (u64, u64) = (1, 0);

impl SerialBlock {
    /// The next serial, from a new block of `counter` when this one is used up; `None` from the
    /// first block that would pass [`SERIAL_LIMIT`] on.
    pub fn take(&self, counter: &AtomicU64) -> Option<u64> {
        let (next, end) = self.0.get();
        if (next, end) == RAN_OUT {
            return None;
        }
        if next < end {
            self.0.set((next + 1, end));
            return Some(next);
        }
        let start = counter.fetch_add(SERIAL_BLOCK, Ordering::Relaxed);
        if start >= SERIAL_LIMIT {
            self.0.set(RAN_OUT);
            return None;
        }
        self.0.set((start + 1, start + SERIAL_BLOCK));
        Some(start)
    }
}

thread_local! {
    static SERIALS: SerialBlock = SerialBlock::default();
}

/// The calling thread's next serial.
fn next_serial() -> Option<u64> {
    SERIALS.with(|b| b.take(&NEXT_SERIAL))
}

/// The pages of one space and their slots.
pub struct NumberPages<P> {
    first: P,
    /// Pages 1 to 511, made at the first number above 511 that a table names.
    later: OnceLock<Box<[OnceLock<P>]>>,
}

impl<P: SlotPage> NumberPages<P> {
    /// The pages of a space whose first page is `first`.
    pub fn new(first: P) -> NumberPages<P> {
        NumberPages {
            first,
            later: OnceLock::new(),
        }
    }

    /// Page `k`, where it is mapped.
    fn page(&self, k: usize) -> Option<&P> {
        if k == 0 {
            return Some(&self.first);
        }
        self.later.get()?.get(k - 1)?.get()
    }

    /// The slot of `fd`: `Err` for a number that has none, `Ok(None)` while its page is not
    /// mapped.
    fn slot(&self, fd: i32) -> Result<Option<&AtomicU64>, ()> {
        let n = u64::try_from(fd).map_err(|_| ())?;
        let (k, i) = slot_of(n).ok_or(())?;
        Ok(self.page(k).and_then(|p| p.slot(i)))
    }

    /// Maps the page of `fd` with `make(k)` where it has none. Two threads that map one page race:
    /// the loser's page drops (and unmaps).
    pub fn more(&self, fd: i32, make: impl FnOnce(usize) -> Option<P>) -> bool {
        let Some((k, _)) = u64::try_from(fd).ok().and_then(slot_of) else {
            return false;
        };
        if k == 0 {
            return true;
        }
        let cells = self
            .later
            .get_or_init(|| (1..MAX_PAGES).map(|_| OnceLock::new()).collect());
        let Some(cell) = cells.get(k - 1) else {
            return false;
        };
        if cell.get().is_some() {
            return true;
        }
        let Some(page) = make(k) else {
            return false;
        };
        let _ = cell.set(page);
        true
    }

    fn name(&self, fd: i32, value: impl FnOnce(u64) -> Option<NumberSlot>) -> Naming {
        let slot = match self.slot(fd) {
            Err(()) => return Naming::Refused,
            Ok(None) => return Naming::NoPage,
            Ok(Some(slot)) => slot,
        };
        let Some(v) = next_serial().and_then(value) else {
            return Naming::Refused;
        };
        slot.store(v.0, Ordering::Release);
        Naming::Named
    }

    /// Names real descriptor `real` at `fd`.
    pub fn name_file(&self, fd: i32, real: i32) -> Naming {
        if NumberSlot::file(real, 0).is_none() {
            return Naming::Refused;
        }
        self.name(fd, |serial| NumberSlot::file(real, serial))
    }

    /// Names `fd` a sink.
    pub fn name_sink(&self, fd: i32) -> Naming {
        self.name(fd, NumberSlot::sink)
    }

    /// Clears the slot of `fd` with a sequentially consistent store.
    pub fn clear(&self, fd: i32) {
        if let Ok(Some(slot)) = self.slot(fd) {
            slot.store(0, Ordering::SeqCst);
        }
    }

    /// The slot of `fd` as the switcher reads it; `None` with no slot or no page.
    pub fn read(&self, fd: i32) -> Option<NumberSlot> {
        match self.slot(fd) {
            Ok(Some(slot)) => Some(NumberSlot(slot.load(Ordering::Acquire))),
            _ => None,
        }
    }

    /// The pages mapped: the first and every later one.
    pub fn mapped(&self) -> usize {
        1 + self
            .later
            .get()
            .map_or(0, |c| c.iter().filter(|p| p.get().is_some()).count())
    }
}

impl<P> fmt::Debug for NumberPages<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NumberPages")
            .field("later", &self.later.get().is_some())
            .finish_non_exhaustive()
    }
}

/// A page of number slots on the heap.
pub struct HeapPage(Box<[AtomicU64]>);

impl HeapPage {
    pub fn new() -> HeapPage {
        HeapPage((0..SLOTS_PER_PAGE).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Default for HeapPage {
    fn default() -> HeapPage {
        HeapPage::new()
    }
}

impl fmt::Debug for HeapPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeapPage").finish_non_exhaustive()
    }
}

impl SlotPage for HeapPage {
    fn slot(&self, i: usize) -> Option<&AtomicU64> {
        self.0.get(i)
    }
}

/// Pages of numbers on the heap, for a host whose pages are its own memory (the test host): every
/// page maps unless told to fail, and the space's end is a flag.
#[derive(Debug)]
pub struct HeapNumbers {
    pub pages: NumberPages<HeapPage>,
    ended: AtomicBool,
    fail_more: AtomicBool,
}

impl HeapNumbers {
    pub fn new() -> HeapNumbers {
        HeapNumbers {
            pages: NumberPages::new(HeapPage::new()),
            ended: AtomicBool::new(false),
            fail_more: AtomicBool::new(false),
        }
    }

    /// Marks the space ended.
    pub fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }

    /// Every later page fails to map.
    pub fn fail_more(&self) {
        self.fail_more.store(true, Ordering::SeqCst);
    }
}

impl Default for HeapNumbers {
    fn default() -> HeapNumbers {
        HeapNumbers::new()
    }
}

impl Numbers for HeapNumbers {
    fn name_file(&self, fd: i32, real: i32) -> Naming {
        self.pages.name_file(fd, real)
    }

    fn name_sink(&self, fd: i32) -> Naming {
        self.pages.name_sink(fd)
    }

    fn clear(&self, fd: i32) {
        self.pages.clear(fd);
    }

    fn more(&self, fd: i32) -> bool {
        let fail = self.fail_more.load(Ordering::SeqCst);
        self.pages.more(fd, |_| (!fail).then(HeapPage::new))
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
#[path = "numbers.test.rs"]
mod tests;
