//! The numbers of the namespaces processes made. One allocator serves every kind, as the guest
//! kernel's does: the smallest free number, given back when its namespace ends, so no two that
//! live show one number. A network namespace takes a second number of its own for the tag of its
//! abstract names, which has fewer bits.
//!
//! A number is taken when it is first asked for: most namespaces end before anybody looks.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use crate::lock::Lock;

/// The first number of a namespace a process made, after the numbers of the first namespaces.
pub const FIRST_MADE: u32 = 0xF000_0002;

/// The numbers of one use.
#[derive(Debug)]
struct Numbers {
    /// The lowest number never given.
    next: u32,
    /// The numbers below it that came back.
    free: BTreeSet<u32>,
}

impl Numbers {
    const fn from(first: u32) -> Lock<Numbers> {
        Lock::new(Numbers {
            next: first,
            free: BTreeSet::new(),
        })
    }

    fn take(&mut self) -> u32 {
        self.free.pop_first().unwrap_or_else(|| {
            let n = self.next;
            self.next += 1;
            n
        })
    }
}

/// The numbers `/proc/<pid>/ns` shows.
static SHOWN: Lock<Numbers> = Numbers::from(FIRST_MADE);
/// The numbers of the tags; 0 is the first namespace's.
static TAGS: Lock<Numbers> = Numbers::from(1);

/// A number that comes back when it drops.
struct Taken {
    of: &'static Lock<Numbers>,
    number: u32,
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.of.lock().free.insert(self.number);
    }
}

fn number(held: &OnceLock<Taken>, of: &'static Lock<Numbers>) -> u32 {
    held.get_or_init(|| Taken {
        of,
        number: of.lock().take(),
    })
    .number
}

/// The number a namespace a process made shows.
#[derive(Default)]
pub struct NsNumber(OnceLock<Taken>);

impl NsNumber {
    pub fn get(&self) -> u32 {
        number(&self.0, &SHOWN)
    }
}

impl std::fmt::Debug for NsNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("NsNumber")
            .field(&self.0.get().map(|t| t.number))
            .finish()
    }
}

/// The number of a made network namespace's tag: at least 1.
#[derive(Default)]
pub struct TagNumber(OnceLock<Taken>);

impl std::fmt::Debug for TagNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("TagNumber")
            .field(&self.0.get().map(|t| t.number))
            .finish()
    }
}

impl TagNumber {
    pub fn get(&self) -> u32 {
        number(&self.0, &TAGS)
    }
}

#[cfg(test)]
#[path = "nsnum.test.rs"]
mod tests;
